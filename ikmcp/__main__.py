"""`python -m ikmcp` — start the MCP server on stdio."""

from __future__ import annotations

import sys

from . import __version__
from .app import build_server


def main() -> int:
    server = build_server(version=__version__)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        return 0
    return 0


if __name__ == "__main__":
    sys.exit(main())
