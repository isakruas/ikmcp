"""Locate the toolchain ikmcp drives.

ikmcp is a standalone, decoupled project. Its single vendored dependency is the
**ikide** IDE (git submodule at ``tools/ikide``), which itself carries the
``ik8b`` compiler and ``ik8bvm`` simulator as nested submodules. So one submodule
gives the whole stack: language + compiler + VM + the IDE's test/device runtime.

Two domains, resolved independently so each degrades on its own:

* **Language** (ik / ik8b / ik8bvm) — the ik8b checkout (``EBNF`` + ``std/``).
  Resolution: ``$IK8B_ROOT`` -> ``<ikide>/tools/ik8b`` -> ``ik8b`` on PATH.
* **IDE** (ikide tests + virtual devices) — the ikide checkout (``assets/devices``
  + ``src/core/testbed.rs``). Resolution: ``$IKIDE_ROOT`` -> ``<ikmcp>/tools/ikide``.
  Absent when ikmcp runs without its submodule: IDE tools report so and the
  language tools keep working.
"""

from __future__ import annotations

import os
import shutil
from pathlib import Path

# <ikmcp_root>/ikmcp/paths.py  ->  parents[1] is the ikmcp project root.
IKMCP_ROOT = Path(__file__).resolve().parents[1]
DATA_DIR = IKMCP_ROOT / "data"
VENDORED_IKIDE = IKMCP_ROOT / "tools" / "ikide"


def _exe(p: Path) -> bool:
    return p.is_file() and os.access(p, os.X_OK)


# --------------------------------------------------------------------------- #
# IDE (ikide) resolution
# --------------------------------------------------------------------------- #

def _is_ikide_root(p: Path) -> bool:
    return (p / "assets" / "devices").is_dir() and (p / "src" / "core" / "testbed.rs").is_file()


def find_ikide_root() -> Path | None:
    env = os.environ.get("IKIDE_ROOT")
    if env:
        p = Path(env).expanduser().resolve()
        return p if _is_ikide_root(p) else None
    if _is_ikide_root(VENDORED_IKIDE):
        return VENDORED_IKIDE
    return None


def have_ide() -> bool:
    return find_ikide_root() is not None


def find_ikide_binary() -> str | None:
    """The ikide binary — drives the headless `ikide test` runner."""
    env = os.environ.get("IKIDE_BIN")
    if env and _exe(Path(env)):
        return env
    root = find_ikide_root()
    if root:
        for c in (root / "ikide", root / "target" / "release" / "ikide", root / "target" / "debug" / "ikide"):
            if _exe(c):
                return str(c)
    return shutil.which("ikide")


# --------------------------------------------------------------------------- #
# Language (ik8b / ik8bvm) resolution
# --------------------------------------------------------------------------- #

def _is_ik8b_root(p: Path) -> bool:
    return (p / "EBNF").is_file() and (p / "std").is_dir()


def find_ik8b_root() -> Path:
    env = os.environ.get("IK8B_ROOT")
    if env:
        p = Path(env).expanduser().resolve()
        if _is_ik8b_root(p):
            return p
        raise FileNotFoundError(f"IK8B_ROOT={env!r} is not an ik8b checkout (needs EBNF and std/).")

    ide = find_ikide_root()
    if ide and _is_ik8b_root(ide / "tools" / "ik8b"):
        return ide / "tools" / "ik8b"

    raise FileNotFoundError(
        "Could not locate the ik8b toolchain sources. Initialise the submodule "
        "(`git submodule update --init --recursive`) or set IK8B_ROOT / IKIDE_ROOT."
    )


def have_sources() -> bool:
    try:
        find_ik8b_root()
        return True
    except FileNotFoundError:
        return False


def find_ik8b_binary() -> str | None:
    """The ik8b compiler/driver binary (also drives `run`/`sim`/`devices`)."""
    env = os.environ.get("IK8B_BIN")
    if env and _exe(Path(env)):
        return env
    if have_sources():
        root = find_ik8b_root()
        for c in (root / "ik8b", root / "target" / "release" / "ik8b", root / "target" / "debug" / "ik8b"):
            if _exe(c):
                return str(c)
    return shutil.which("ik8b")


def find_ik8bvm_binary() -> str | None:
    """The standalone ik8bvm simulator (optional; ik8b also simulates)."""
    env = os.environ.get("IK8BVM_BIN")
    if env and _exe(Path(env)):
        return env
    if have_sources():
        base = find_ik8b_root() / "tools" / "ik8bvm"
        for c in (base / "target" / "release" / "ik8bvm", base / "target" / "debug" / "ik8bvm"):
            if _exe(c):
                return str(c)
    return shutil.which("ik8bvm")
