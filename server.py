#!/usr/bin/env python3
"""Convenience launcher: `python3 server.py` runs the ikmcp MCP server on stdio.

Works from a plain checkout with no install step (stdlib only). Equivalent to
`python3 -m ikmcp` when the package directory is importable.
"""

from __future__ import annotations

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from ikmcp.__main__ import main  # noqa: E402

if __name__ == "__main__":
    raise SystemExit(main())
