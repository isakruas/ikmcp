"""Drive the real ik8b compiler and ik8bvm simulator as subprocesses.

These give an agent a live build/run feedback loop: write ik, get genuine
compiler diagnostics, the HEX/IR artifact, and simulation results — not a
guess. ``import std/...`` resolves because compiles run with the toolchain
root as the working directory.
"""

from __future__ import annotations

import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from .. import paths

_MAX_OUT = 60_000  # cap any captured stream so a runaway trace can't flood.


class ToolchainError(RuntimeError):
    pass


def _truncate(s: str, limit: int = _MAX_OUT) -> str:
    if len(s) <= limit:
        return s
    return s[:limit] + f"\n... [truncated {len(s) - limit} more chars]"


def _ik8b() -> str:
    b = paths.find_ik8b_binary()
    if not b:
        raise ToolchainError(
            "ik8b binary not found. Build it (`make build` in tools/ik8b) or set "
            "IK8B_BIN to an ik8b executable."
        )
    return b


def _workdir() -> Path:
    """Directory to run the compiler from, so `import std/...` resolves."""
    if paths.have_sources():
        return paths.find_ik8b_root()
    return Path(tempfile.gettempdir())


_TARGET_RE = re.compile(r"^\s*target\s+\S+", re.MULTILINE)


def _materialize(source: str | None, path: str | None, target: str | None) -> tuple[Path, Path, bool]:
    """Return (workdir, source_file, is_temp). Injects a `target` line if asked."""
    work = _workdir()
    if path:
        p = Path(path)
        if not p.is_absolute():
            p = (work / p)
        if not p.is_file():
            raise ToolchainError(f"source file not found: {path}")
        return work, p, False
    if source is None:
        raise ToolchainError("either `source` or `path` is required")
    if target and not _TARGET_RE.search(source):
        source = f"target {target}\n{source}"
    tmp = Path(tempfile.mkdtemp(prefix="ikmcp_", dir=work))
    f = tmp / "prog.ik"
    f.write_text(source, encoding="utf-8")
    return work, f, True


def _run(args: list[str], cwd: Path, timeout: float) -> subprocess.CompletedProcess:
    try:
        return subprocess.run(
            args, cwd=str(cwd), capture_output=True, text=True, timeout=timeout
        )
    except subprocess.TimeoutExpired as e:
        raise ToolchainError(f"command timed out after {timeout:g}s: {' '.join(args)}") from e
    except OSError as e:
        raise ToolchainError(f"failed to launch {args[0]}: {e}") from e


# --------------------------------------------------------------------------- #
# build / check
# --------------------------------------------------------------------------- #

def compile_source(
    source: str | None = None,
    path: str | None = None,
    target: str | None = None,
    emit: str = "hex",
    report: bool = False,
    timeout: float = 60.0,
) -> dict:
    if emit not in ("hex", "ir"):
        raise ToolchainError("emit must be 'hex' or 'ir'")
    work, src, is_temp = _materialize(source, path, target)
    out = src.with_suffix(".hex" if emit == "hex" else ".ir")
    try:
        args = [_ik8b(), "build", str(src), "-o", str(out), "--emit", emit]
        if report:
            args.append("--report")
        cp = _run(args, work, timeout)
        artifact = ""
        if out.is_file():
            artifact = out.read_text(encoding="utf-8", errors="replace")
        return {
            "ok": cp.returncode == 0,
            "returncode": cp.returncode,
            "emit": emit,
            "stdout": _truncate(cp.stdout),
            "stderr": _truncate(cp.stderr),
            "artifact": _truncate(artifact),
            "diagnostics": _diagnostics(cp),
        }
    finally:
        if is_temp:
            shutil.rmtree(src.parent, ignore_errors=True)


def check_source(source: str | None = None, path: str | None = None, target: str | None = None,
                 timeout: float = 60.0) -> dict:
    """Compile and report only success + diagnostics (fast feedback loop)."""
    r = compile_source(source=source, path=path, target=target, emit="hex", timeout=timeout)
    return {
        "ok": r["ok"],
        "returncode": r["returncode"],
        "diagnostics": r["diagnostics"],
        "stdout": r["stdout"],
        "stderr": r["stderr"],
    }


def _diagnostics(cp: subprocess.CompletedProcess) -> list[str]:
    msgs: list[str] = []
    for stream in (cp.stderr, cp.stdout):
        for line in (stream or "").splitlines():
            s = line.strip()
            if not s:
                continue
            low = s.lower()
            if any(k in low for k in ("error", "warning", "expected", "unexpected",
                                      "unknown", "undefined", "mismatch", "cannot", "invalid",
                                      "unsupported", "not found", "panic")):
                msgs.append(s)
    return msgs[:200]


# --------------------------------------------------------------------------- #
# simulate
# --------------------------------------------------------------------------- #

def simulate(
    source: str | None = None,
    path: str | None = None,
    hex_path: str | None = None,
    target: str | None = None,
    mcu: str | None = None,
    trace: bool = False,
    dump: bool = True,
    limit: int | None = None,
    peek: str | None = None,
    peek_len: int | None = None,
    irq: list[int] | None = None,
    irq_at: list[str] | None = None,
    irq_every: list[str] | None = None,
    timeout: float = 60.0,
) -> dict:
    """Simulate ik source (compile+run) or an existing HEX image (sim)."""
    sim_opts: list[str] = []
    if trace:
        sim_opts.append("--trace")
    if dump:
        sim_opts.append("--dump")
    if limit is not None:
        sim_opts += ["--limit", str(limit)]
    if peek is not None:
        sim_opts += ["--peek", str(peek)]
    if peek_len is not None:
        sim_opts += ["--peek-len", str(peek_len)]
    for v in (irq or []):
        sim_opts += ["--irq", str(v)]
    for v in (irq_at or []):
        sim_opts += ["--irq-at", str(v)]
    for v in (irq_every or []):
        sim_opts += ["--irq-every", str(v)]

    if hex_path:
        hp = Path(hex_path)
        if not hp.is_absolute():
            hp = _workdir() / hp
        if not hp.is_file():
            raise ToolchainError(f"hex file not found: {hex_path}")
        if not mcu:
            raise ToolchainError("`mcu` is required when simulating a .hex image")
        args = [_ik8b(), "sim", str(hp), "--mcu", mcu] + sim_opts
        cp = _run(args, _workdir(), timeout)
        return _sim_result(cp, mode="sim")

    # Compile-and-run from source: `run` uses the source's own target.
    work, src, is_temp = _materialize(source, path, target)
    try:
        args = [_ik8b(), "run", str(src)] + sim_opts
        cp = _run(args, work, timeout)
        return _sim_result(cp, mode="run")
    finally:
        if is_temp:
            shutil.rmtree(src.parent, ignore_errors=True)


def _sim_result(cp: subprocess.CompletedProcess, mode: str) -> dict:
    return {
        "ok": cp.returncode == 0,
        "returncode": cp.returncode,
        "mode": mode,
        "halted_illegal_opcode": cp.returncode == 2,
        "stdout": _truncate(cp.stdout),
        "stderr": _truncate(cp.stderr),
        "diagnostics": _diagnostics(cp),
    }


# --------------------------------------------------------------------------- #
# devices
# --------------------------------------------------------------------------- #

_DEV_RE = re.compile(
    r"^(?P<core>\S+)\s+(?P<name>\S+)\s+(?P<sram>\d+)\s+(?P<flash>\d+)\s+"
    r"(?P<eeprom>\d+)\s+(?P<sram_start>0x[0-9A-Fa-f]+)\s*$"
)


def devices(filter_str: str | None = None, timeout: float = 20.0) -> list[dict]:
    cp = _run([_ik8b(), "devices"], _workdir(), timeout)
    rows: list[dict] = []
    for line in cp.stdout.splitlines():
        m = _DEV_RE.match(line)
        if not m:
            continue
        rows.append({
            "name": m["name"],
            "core": m["core"],
            "sram": int(m["sram"]),
            "flash": int(m["flash"]),
            "eeprom": int(m["eeprom"]),
            "sram_start": m["sram_start"],
        })
    if filter_str:
        f = filter_str.lower()
        rows = [r for r in rows if f in r["name"].lower() or f == r["core"].lower()]
    return rows


def device_info(name: str) -> dict | None:
    name = name.lower()
    for r in devices():
        if r["name"].lower() == name:
            return r
    return None


def toolchain_status() -> dict:
    return {
        "ik8b_root": str(paths.find_ik8b_root()) if paths.have_sources() else None,
        "ik8b_binary": paths.find_ik8b_binary(),
        "ik8bvm_binary": paths.find_ik8bvm_binary(),
        "have_sources": paths.have_sources(),
    }
