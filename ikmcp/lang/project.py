"""Project intelligence for multi-file ik codebases.

Gives an agent the *structure* of a project so it writes in the right context:
the import graph, where `target` and `@main` live, the symbols each file
exports, and cross-file problems (no/duplicate target, missing/duplicate
`@main`, unresolved imports). This is exact, parser-style analysis — not fuzzy
retrieval. The real compiler stays the final oracle: pass include_diagnostics to
also compile the entry point for authoritative errors.
"""

from __future__ import annotations

import re
import tempfile
from pathlib import Path

from . import knowledge as K

# Top-level construct patterns (applied to comment/string-stripped lines).
_RE_TARGET = re.compile(r"^\s*target\s+([A-Za-z_][\w./]*)\s*$")
_RE_IMPORT = re.compile(r"^\s*import\s+([A-Za-z_][\w./]*)\s*$")
_RE_TCOND = re.compile(r"^\s*\?\s*target\s*==\s*([A-Za-z_][\w./]*)\s*\{")
_RE_FUNC = re.compile(r"^@([A-Za-z_][\w./]*)\s*(\([^)]*\))?\s*(->\s*[^\{]+?)?\s*\{")
_RE_ISR = re.compile(r"^isr\s+([A-Za-z_]\w*)\s*\{")
_RE_CONST = re.compile(r"^const\s+(%?[A-Za-z_]\w*)\s*:\s*([A-Za-z_]\w*)\s*=\s*(.+?)\s*$")


def _strip_comment(line: str) -> str:
    """Drop a `#` comment, ignoring `#` inside a double-quoted string."""
    out = []
    in_str = False
    esc = False
    for ch in line:
        if in_str:
            out.append(ch)
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
            continue
        if ch == "#":
            break
        if ch == '"':
            in_str = True
        out.append(ch)
    return "".join(out)


def _depth_delta(line: str) -> int:
    """Net brace change on a comment/string-stripped line."""
    in_str = False
    esc = False
    delta = 0
    for ch in line:
        if in_str:
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
            continue
        if ch == '"':
            in_str = True
        elif ch == "{":
            delta += 1
        elif ch == "}":
            delta -= 1
    return delta


def _parse_file(text: str) -> dict:
    """Extract targets, imports, and symbols from one ik source."""
    targets: list[str] = []
    imports: list[str] = []
    functions: list[dict] = []
    isrs: list[str] = []
    consts: list[dict] = []
    has_main = False

    depth = 0
    # Stack of (depth_at_open, target) for `? target == X { ... }` frames.
    tcond: list[tuple[int, str]] = []

    for raw in text.splitlines():
        line = _strip_comment(raw)
        stripped = line.strip()
        if stripped:
            cur_target = tcond[-1][1] if tcond else None

            mt = _RE_TARGET.match(line)
            mi = _RE_IMPORT.match(line)
            mc = _RE_TCOND.match(line)
            if mt:
                targets.append(mt.group(1))
            elif mi:
                imports.append(mi.group(1))
            elif mc:
                if mc.group(1) not in targets:
                    targets.append(mc.group(1))
            elif depth == 0:
                mf = _RE_FUNC.match(stripped)
                mis = _RE_ISR.match(stripped)
                if mf:
                    name = mf.group(1)
                    sig = f"@{name}{mf.group(2) or '()'}{(' ' + mf.group(3).strip()) if mf.group(3) else ''}"
                    functions.append({"name": f"@{name}", "signature": sig.strip()})
                    if name == "main":
                        has_main = True
                elif mis:
                    isrs.append(mis.group(1))
            # `const` may appear at top level or inside a target-conditional.
            mk = _RE_CONST.match(stripped)
            if mk and (depth == 0 or cur_target is not None):
                entry = {"name": mk.group(1), "type": mk.group(2), "value": mk.group(3)}
                if cur_target:
                    entry["target"] = cur_target
                consts.append(entry)

        # Update nesting; open a target-conditional frame if this line started one.
        before = depth
        depth += _depth_delta(line)
        if _RE_TCOND.match(line):
            tcond.append((before, _RE_TCOND.match(line).group(1)))
        while tcond and depth <= tcond[-1][0]:
            tcond.pop()

    return {
        "targets": targets,
        "imports": imports,
        "functions": functions,
        "isrs": isrs,
        "consts": consts,
        "has_main": has_main,
    }


def _resolve_import(imp: str, project_files: dict[str, dict], base: Path | None) -> dict:
    """Classify an import as project-local, stdlib, or unresolved."""
    cand = f"{imp}.ik"
    # 1) another file in this project (by relative path or basename)
    if cand in project_files or imp in project_files:
        return {"path": imp, "resolved_as": "project", "file": cand}
    base_name = imp.split("/")[-1]
    for fname in project_files:
        if Path(fname).stem == base_name:
            return {"path": imp, "resolved_as": "project", "file": fname}
    # 2) on disk, relative to the project base
    if base is not None and (base / cand).is_file():
        return {"path": imp, "resolved_as": "project", "file": cand}
    # 3) the toolchain standard library / examples
    if K.have_ik8b_sources_for_import(imp):
        return {"path": imp, "resolved_as": "stdlib"}
    return {"path": imp, "resolved_as": "unresolved"}


def _collect(path: str | None, files: list[dict] | None) -> tuple[dict[str, str], Path | None]:
    """Return {relative_name: source} and an on-disk base dir if any."""
    if files:
        return {f["name"]: f["source"] for f in files}, None
    if not path:
        raise ValueError("provide `path` (a directory or .ik file) or inline `files`")
    p = Path(path).expanduser()
    if p.is_file():
        return {p.name: p.read_text(encoding="utf-8", errors="replace")}, p.parent
    if p.is_dir():
        out: dict[str, str] = {}
        for f in sorted(p.rglob("*.ik")):
            try:
                out[str(f.relative_to(p))] = f.read_text(encoding="utf-8", errors="replace")
            except OSError:
                continue
        if not out:
            raise ValueError(f"no .ik files under {path}")
        return out, p
    raise ValueError(f"path not found: {path}")


def analyze(path: str | None = None, files: list[dict] | None = None,
            include_diagnostics: bool = False) -> dict:
    sources, base = _collect(path, files)
    parsed = {name: _parse_file(text) for name, text in sources.items()}

    # Per-file view + cross-file aggregation.
    file_views = []
    import_graph = {}
    all_targets: set[str] = set()
    declared_targets: list[dict] = []   # only literal `target X` declarations
    main_files: list[str] = []

    for name, info in parsed.items():
        edges = [_resolve_import(i, parsed, base) for i in info["imports"]]
        import_graph[name] = edges
        for t in info["targets"]:
            all_targets.add(t)
        # Distinguish literal `target X` (re-parse cheaply: present in targets and
        # not only via `? target ==`). We re-scan for the literal form to be exact.
        for line in sources[name].splitlines():
            m = _RE_TARGET.match(_strip_comment(line))
            if m:
                declared_targets.append({"file": name, "target": m.group(1)})
        if info["has_main"]:
            main_files.append(name)
        file_views.append({
            "file": name,
            "declares_target": [d["target"] for d in declared_targets if d["file"] == name],
            "imports": info["imports"],
            "functions": info["functions"],
            "isrs": info["isrs"],
            "const_count": len(info["consts"]),
            "has_main": info["has_main"],
        })

    diagnostics: list[dict] = []
    distinct_decl = sorted({d["target"] for d in declared_targets})
    if not declared_targets:
        diagnostics.append({"severity": "error", "kind": "no-target",
                            "message": "No file declares `target <device>`; the entry file must."})
    if len(distinct_decl) > 1:
        diagnostics.append({"severity": "error", "kind": "conflicting-target",
                            "message": f"Multiple distinct targets declared: {distinct_decl}. "
                                       "Exactly one effective target per program; imported files inherit it."})
    if len(declared_targets) > 1 and len(distinct_decl) == 1:
        extra = [d["file"] for d in declared_targets if d["file"] not in main_files]
        diagnostics.append({"severity": "warning", "kind": "redundant-target",
                            "message": f"`target` declared in more than one file ({sorted(set(d['file'] for d in declared_targets))}). "
                                       "Declare it once, in the entry file with @main; imports inherit it."})
    if not main_files:
        diagnostics.append({"severity": "warning", "kind": "no-main",
                            "message": "No `@main` found. A program needs one entry point (modules/libraries may legitimately have none)."})
    if len(main_files) > 1:
        diagnostics.append({"severity": "error", "kind": "multiple-main",
                            "message": f"Multiple `@main` definitions: {main_files}."})
    for name, edges in import_graph.items():
        for e in edges:
            if e["resolved_as"] == "unresolved":
                diagnostics.append({"severity": "error", "kind": "unresolved-import",
                                    "message": f"{name}: cannot resolve `import {e['path']}`."})

    entry = main_files[0] if main_files else None
    result = {
        "file_count": len(sources),
        "entry": entry,
        "effective_target": distinct_decl[0] if len(distinct_decl) == 1 else None,
        "targets_declared": declared_targets,
        "files": file_views,
        "import_graph": import_graph,
        "diagnostics": diagnostics,
    }

    # Authoritative compiler pass on the entry, on request.
    if include_diagnostics and entry is not None:
        from . import toolchain as T
        try:
            if base is not None and (base / entry).is_file():
                comp = T.check_source(path=str((base / entry).resolve()))
            else:
                comp = T.check_source(source=sources[entry])
            result["compile"] = {"ok": comp["ok"], "diagnostics": comp["diagnostics"]}
        except Exception as e:  # noqa: BLE001 - report, don't crash analysis
            result["compile"] = {"ok": None, "error": str(e)}

    return result
