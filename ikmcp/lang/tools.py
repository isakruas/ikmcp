"""Language domain: register the ik / ik8b / ik8bvm tools and resources.

Everything here concerns the *language* and its toolchain — writing, compiling,
and simulating ik. IDE concepts (tests, virtual devices) live in ``ikmcp.ide``.
Tools are prefixed ``ik_`` and resources use the ``ik://`` scheme.
"""

from __future__ import annotations

from ..protocol import Resource, Server
from . import knowledge as K
from . import project as P
from . import toolchain as T


def _norm_module(name: str) -> str:
    name = name.strip().removesuffix(".ik")
    return name if name.startswith("std/") else f"std/{name.split('/')[-1]}"


def _find_module(name: str) -> dict | None:
    target = _norm_module(name)
    for m in K.stdlib_index().get("modules", []):
        if m.get("name") == target:
            return m
    return None


def register(s: Server) -> None:
    # ---- Language knowledge ---------------------------------------------- #

    @s.tool("ik_overview",
            "Curated cheat-sheet for the ik language: sigils ($ @ %), the "
            "left-to-right `value -> target` assignment, program shape, types, "
            "memory spaces, control flow, interrupts, and a minimal program. "
            "READ THIS FIRST before writing any ik code.",
            {"type": "object", "properties": {}})
    def _overview(_a):
        return K.OVERVIEW

    @s.tool("ik_grammar",
            "The complete formal EBNF grammar of the ik language.",
            {"type": "object", "properties": {}})
    def _grammar(_a):
        return K.read_grammar()

    @s.tool("ik_reference",
            "Read a language-reference chapter as plain text. Topics: "
            + ", ".join(K.REFERENCE_TOPICS) + ".",
            {"type": "object",
             "properties": {"topic": {"type": "string", "enum": K.REFERENCE_TOPICS}},
             "required": ["topic"]})
    def _reference(a):
        return K.read_reference(a["topic"])

    @s.tool("ik_intrinsics",
            "List the compiler intrinsics (@nop @sei @cli @wdr @sleep @break "
            "@burn @swap @movw @mul @goto @spm @swtch) with signatures and notes. "
            "These are the only built-in @-functions.",
            {"type": "object", "properties": {}})
    def _intrinsics(_a):
        return {"intrinsics": K.INTRINSICS}

    @s.tool("ik_vm_reference",
            "Deep reference for the ik8bvm AVR simulator: core classes, register "
            "file, SREG flags, memory map, the implemented instruction set, the "
            "peripherals/interrupts modeled, cycle counting, and the explicit "
            "limitations. Use this to reason about simulation behaviour.",
            {"type": "object", "properties": {}})
    def _vm_ref(_a):
        return K.read_vm_reference()

    @s.tool("ik_compiler_reference",
            "Deep reference for the ik8b compiler internals: the lex->parse->IR->"
            "regalloc->AVR->HEX pipeline, the SSA IR shown by `--emit ir`, register "
            "allocation, the calling convention/ABI, ISR codegen, fixed-point "
            "(r8/r16) lowering, intrinsic lowering, and optimization passes. Use "
            "this to reason about the generated code.",
            {"type": "object", "properties": {}})
    def _cc_ref(_a):
        return K.read_compiler_internals()

    @s.tool("ik_tutorial",
            "Read a tutorial page, or list pages when no argument is given. "
            "Pages: " + ", ".join(K.TUTORIAL_PAGES) + ".",
            {"type": "object", "properties": {"page": {"type": "string"}}})
    def _tutorial(a):
        page = a.get("page")
        return K.read_tutorial(page) if page else {"pages": K.TUTORIAL_PAGES}

    # ---- Standard library ------------------------------------------------ #

    @s.tool("ik_stdlib_list",
            "List every standard-library module with a one-line summary, whether "
            "it depends on the selected `target`, and its public function count.",
            {"type": "object", "properties": {}})
    def _stdlib_list(_a):
        mods = []
        for m in K.stdlib_index().get("modules", []):
            mods.append({
                "name": m.get("name"), "title": m.get("title"), "summary": m.get("summary"),
                "depends_on_target": m.get("depends_on_target"), "imports": m.get("imports", []),
                "function_count": len(m.get("functions", [])),
            })
        return {"modules": mods, "import_syntax": "import std/<module>   # e.g. import std/gpio"}

    @s.tool("ik_stdlib_module",
            "Full API for one stdlib module: every public function signature + "
            "summary, the rendered reference doc, and optionally the ik source. "
            "Accepts 'gpio' or 'std/gpio'.",
            {"type": "object",
             "properties": {
                 "name": {"type": "string"},
                 "include_source": {"type": "boolean", "default": False},
             },
             "required": ["name"]})
    def _stdlib_module(a):
        name = a["name"]
        entry = _find_module(name)
        doc = K.read_library_doc(name)
        if entry is None and doc is None:
            known = [m["name"] for m in K.stdlib_index().get("modules", [])]
            raise ValueError(f"unknown module '{name}'. Known: {', '.join(known)}")
        out: dict = {"name": _norm_module(name)}
        if entry:
            out.update({k: entry.get(k) for k in ("title", "summary", "depends_on_target", "imports", "notes")})
            out["functions"] = entry.get("functions", [])
        if doc:
            out["doc"] = doc
        if a.get("include_source"):
            src = K.read_module_source(name)
            if src:
                out["source"] = src
        return out

    # ---- Examples + search ----------------------------------------------- #

    @s.tool("ik_examples",
            "List bundled ik example programs, or return one example's source by name.",
            {"type": "object", "properties": {"name": {"type": "string"}}})
    def _examples(a):
        name = a.get("name")
        if not name:
            return {"examples": K.list_examples()}
        src = K.read_example(name)
        if src is None:
            raise ValueError(f"unknown example '{name}'. Available: {', '.join(K.list_examples())}")
        return src

    @s.tool("ik_search",
            "Full-text search across the language reference, stdlib docs, tutorial, "
            "toolchain docs, std/ sources, and examples. Returns matching lines with "
            "scope/file/line.",
            {"type": "object",
             "properties": {"query": {"type": "string"}, "max_results": {"type": "integer", "default": 40}},
             "required": ["query"]})
    def _search(a):
        hits = K.search(a["query"], int(a.get("max_results", 40)))
        return {"query": a["query"], "count": len(hits), "hits": hits}

    # ---- Devices --------------------------------------------------------- #

    @s.tool("ik_devices",
            "List supported AVR target devices (name, core family, SRAM, FLASH, "
            "EEPROM, SRAM_START). Optional filter matches a device-name substring "
            "or an exact core family (AVRe, AVRePlus, AVRxm, AVRxt, AVRrc).",
            {"type": "object",
             "properties": {"filter": {"type": "string"}, "limit": {"type": "integer", "default": 100}}})
    def _devices(a):
        rows = T.devices(a.get("filter"))
        limit = int(a.get("limit", 100))
        return {"count": len(rows), "shown": min(len(rows), limit), "devices": rows[:limit]}

    @s.tool("ik_device_info",
            "Memory layout and core family for one device (the value for `target <device>`).",
            {"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]})
    def _device_info(a):
        info = T.device_info(a["name"])
        if info is None:
            raise ValueError(f"unknown device '{a['name']}'. Use ik_devices to search.")
        return info

    # ---- Live toolchain -------------------------------------------------- #

    src_props = {
        "source": {"type": "string", "description": "Inline ik source code."},
        "path": {"type": "string", "description": "Path to an .ik file (relative to the toolchain root or absolute)."},
        "target": {"type": "string", "description": "Device for `target <x>`; prepended only if the source omits one."},
    }

    @s.tool("ik_compile",
            "Compile ik source (inline `source` or a `path`) with the real ik8b "
            "compiler. Returns success, diagnostics, and the Intel HEX (emit=hex) or "
            "SSA IR (emit=ir) artifact. `import std/...` resolves automatically. Use "
            "this to VERIFY any ik code you generate.",
            {"type": "object",
             "properties": {**src_props,
                            "emit": {"type": "string", "enum": ["hex", "ir"], "default": "hex"},
                            "report": {"type": "boolean", "default": False}}})
    def _compile(a):
        return T.compile_source(source=a.get("source"), path=a.get("path"), target=a.get("target"),
                                emit=a.get("emit", "hex"), report=bool(a.get("report", False)))

    @s.tool("ik_check",
            "Fast syntax/semantic check: compile and return only ok + diagnostics "
            "(no artifact). The quickest write-compile-fix feedback loop.",
            {"type": "object", "properties": src_props})
    def _check(a):
        return T.check_source(source=a.get("source"), path=a.get("path"), target=a.get("target"))

    @s.tool("ik_simulate",
            "Run code on the ik8bvm AVR core simulator. Provide ik `source`/`path` "
            "(compiled then run with the source's own target), OR a `hex_path` + "
            "`mcu`. Returns the register/PC/SP/SREG dump, any --peek bytes, and an "
            "optional instruction trace. Interrupts can be injected for testing.",
            {"type": "object",
             "properties": {
                 **src_props,
                 "hex_path": {"type": "string"}, "mcu": {"type": "string"},
                 "trace": {"type": "boolean", "default": False}, "dump": {"type": "boolean", "default": True},
                 "limit": {"type": "integer"}, "peek": {"type": "string"}, "peek_len": {"type": "integer"},
                 "irq": {"type": "array", "items": {"type": "integer"}},
                 "irq_at": {"type": "array", "items": {"type": "string"}},
                 "irq_every": {"type": "array", "items": {"type": "string"}},
             }})
    def _simulate(a):
        return T.simulate(
            source=a.get("source"), path=a.get("path"), hex_path=a.get("hex_path"),
            target=a.get("target"), mcu=a.get("mcu"),
            trace=bool(a.get("trace", False)), dump=bool(a.get("dump", True)),
            limit=a.get("limit"), peek=a.get("peek"), peek_len=a.get("peek_len"),
            irq=a.get("irq"), irq_at=a.get("irq_at"), irq_every=a.get("irq_every"))

    @s.tool("ik_project_analyze",
            "Understand a multi-file ik project structurally (exact, parser-based — "
            "not fuzzy search). Returns the import graph, the effective `target` and "
            "where it is declared, the `@main` entry file, the symbols each file "
            "exports (functions/isrs/consts), and cross-file problems (no/conflicting "
            "target, missing/duplicate @main, unresolved imports). Use this BEFORE "
            "editing an existing project so you write in the right context (e.g. don't "
            "re-declare `target` in imported files — they inherit it). Give a directory "
            "`path`, a single-file `path`, or inline `files`. Set include_diagnostics to "
            "also compile the entry point for authoritative errors.",
            {"type": "object",
             "properties": {
                 "path": {"type": "string", "description": "Project directory or a single .ik file."},
                 "files": {"type": "array", "description": "Inline files instead of a path.",
                           "items": {"type": "object",
                                     "properties": {"name": {"type": "string"}, "source": {"type": "string"}},
                                     "required": ["name", "source"]}},
                 "include_diagnostics": {"type": "boolean", "default": False,
                                         "description": "Also run the real compiler on the entry file."},
             }})
    def _project(a):
        return P.analyze(path=a.get("path"), files=a.get("files"),
                         include_diagnostics=bool(a.get("include_diagnostics", False)))

    @s.tool("ik_status",
            "Diagnostics: resolved toolchain root, compiler/simulator binary paths, "
            "and whether documentation sources are available.",
            {"type": "object", "properties": {}})
    def _status(_a):
        return T.toolchain_status()

    _register_resources(s)


def _register_resources(s: Server) -> None:
    s.add_resource("ik://overview", "ik overview", "Curated ik language cheat-sheet.",
                   lambda _u: K.OVERVIEW, "text/markdown")
    s.add_resource("ik://grammar", "ik grammar (EBNF)", "Formal EBNF grammar.", lambda _u: K.read_grammar())
    s.add_resource("ik://vm", "ik8bvm reference", "Deep AVR simulator reference.",
                   lambda _u: K.read_vm_reference(), "text/markdown")
    s.add_resource("ik://compiler", "ik8b internals", "Deep compiler internals reference.",
                   lambda _u: K.read_compiler_internals(), "text/markdown")

    @s.resource_provider
    def _docs() -> list[Resource]:
        out: list[Resource] = []
        for topic in K.REFERENCE_TOPICS:
            out.append(Resource(f"ik://reference/{topic}", f"reference: {topic}",
                                f"Language reference chapter '{topic}'.", "text/plain",
                                (lambda t: (lambda _u: K.read_reference(t)))(topic)))
        for m in K.stdlib_index().get("modules", []):
            name = m.get("name", "")
            short = name.split("/")[-1]
            out.append(Resource(f"ik://library/{short}", f"stdlib: {name}",
                                m.get("summary", "") or f"Standard library module {name}.", "text/plain",
                                (lambda n: (lambda _u: K.read_library_doc(n) or ""))(name)))
        for ex in K.list_examples():
            out.append(Resource(f"ik://example/{ex}", f"example: {ex}",
                                f"Example program {ex}.ik.", "text/plain",
                                (lambda e: (lambda _u: K.read_example(e) or ""))(ex)))
        return out
