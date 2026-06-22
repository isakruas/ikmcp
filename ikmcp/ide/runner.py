"""Drive the headless ``ikide test`` runner.

Runs a workspace's ``tests/*.rhai`` suite, or an inline program+test assembled
into a throwaway workspace, and returns the real PASS/FAIL verdict.
"""

from __future__ import annotations

import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from .. import paths

_MAX_OUT = 60_000


class RunnerError(RuntimeError):
    pass


def _ikide() -> str:
    b = paths.find_ikide_binary()
    if not b:
        raise RunnerError(
            "ikide binary not found. Build it (`make build` in tools/ikide) or set "
            "IKIDE_BIN to an ikide executable."
        )
    return b


def _truncate(s: str) -> str:
    return s if len(s) <= _MAX_OUT else s[:_MAX_OUT] + f"\n... [truncated {len(s) - _MAX_OUT} more chars]"


# Match a trailing summary like "3 passed, 1 failed" or per-line PASS/FAIL.
_SUMMARY_RE = re.compile(r"(\d+)\s+pass(?:ed)?.*?(\d+)\s+fail(?:ed)?", re.IGNORECASE)


def _parse(stdout: str, stderr: str) -> dict:
    text = stdout + "\n" + stderr
    passed = len(re.findall(r"\bPASS\b", text))
    failed = len(re.findall(r"\bFAIL\b", text))
    m = _SUMMARY_RE.search(text)
    if m:
        return {"passed": int(m.group(1)), "failed": int(m.group(2))}
    return {"passed": passed, "failed": failed}


def run_tests(
    workspace: str | None = None,
    program: str | None = None,
    program_name: str = "main.ik",
    test: str | None = None,
    test_name: str = "test.rhai",
    devices: list[dict] | None = None,
    mcu: str | None = None,
    timeout: float = 120.0,
) -> dict:
    """Run a tests/*.rhai suite. Provide an existing `workspace`, or inline
    `program` + `test` (optionally extra `devices`: [{name, source}, ...])."""
    tmp: Path | None = None
    try:
        if workspace:
            ws = Path(workspace).expanduser()
            if not ws.is_dir():
                raise RunnerError(f"workspace not found: {workspace}")
            if not (ws / "tests").is_dir():
                raise RunnerError(f"workspace has no tests/ directory: {workspace}")
        else:
            if not (program and test):
                raise RunnerError("provide a `workspace`, or both `program` and `test`")
            tmp = Path(tempfile.mkdtemp(prefix="ikmcp_ws_"))
            ws = tmp
            (ws / program_name).write_text(program, encoding="utf-8")
            (ws / "tests").mkdir()
            (ws / "tests" / test_name).write_text(test, encoding="utf-8")
            if devices:
                (ws / "devices").mkdir(exist_ok=True)
                for d in devices:
                    dn = d["name"].removesuffix(".rhai")
                    (ws / "devices" / f"{dn}.rhai").write_text(d["source"], encoding="utf-8")

        args = [_ikide(), "test", str(ws)]
        if mcu:
            args += ["--mcu", mcu]
        try:
            cp = subprocess.run(args, capture_output=True, text=True, timeout=timeout)
        except subprocess.TimeoutExpired as e:
            raise RunnerError(f"ikide test timed out after {timeout:g}s") from e
        except OSError as e:
            raise RunnerError(f"failed to launch ikide: {e}") from e

        counts = _parse(cp.stdout, cp.stderr)
        return {
            "ok": cp.returncode == 0,
            "returncode": cp.returncode,
            "passed": counts["passed"],
            "failed": counts["failed"],
            "report": _truncate(cp.stdout),
            "stderr": _truncate(cp.stderr),
        }
    finally:
        if tmp is not None:
            shutil.rmtree(tmp, ignore_errors=True)


def ide_status() -> dict:
    root = paths.find_ikide_root()
    return {
        "ikide_root": str(root) if root else None,
        "ikide_binary": paths.find_ikide_binary(),
        "have_ide": paths.have_ide(),
    }
