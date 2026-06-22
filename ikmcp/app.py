"""Assemble the ikmcp server from its two domains.

* ``ikmcp.lang`` — the ik language, ik8b compiler, ik8bvm simulator.
* ``ikmcp.ide``  — the ikide test framework and virtual-device runtime.

Both register onto one MCP server so an agent gets a single, coherent toolset
for building a complete project (program + tests + peripherals); the domains
stay cleanly separated in code, tool names (``ik_`` / ``ide_``), and resource
schemes (``ik://`` / ``ikide://``).
"""

from __future__ import annotations

from . import prompts
from .ide import tools as ide_tools
from .lang import tools as lang_tools
from .protocol import Server


def build_server(name: str = "ikmcp", version: str = "0.1.0") -> Server:
    s = Server(name, version)
    lang_tools.register(s)
    ide_tools.register(s)
    prompts.register(s)
    return s
