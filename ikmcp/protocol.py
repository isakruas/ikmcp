"""A tiny, dependency-free MCP server over stdio (JSON-RPC 2.0).

Implements just the slice of the Model Context Protocol that a tool/resource
server needs: ``initialize``, ``tools/list``, ``tools/call``, ``resources/list``,
``resources/read``, plus ``ping`` and empty ``prompts/list``. Messages are
newline-delimited JSON on stdin/stdout; all logging goes to stderr so it never
corrupts the protocol stream.
"""

from __future__ import annotations

import json
import sys
from dataclasses import dataclass, field
from typing import Any, Callable

PROTOCOL_VERSION = "2024-11-05"

ToolHandler = Callable[[dict], Any]
ResourceReader = Callable[[str], str]


@dataclass
class Tool:
    name: str
    description: str
    input_schema: dict
    handler: ToolHandler


@dataclass
class Resource:
    uri: str
    name: str
    description: str
    mime_type: str
    reader: ResourceReader


# A prompt handler returns either a plain string (wrapped as one user message)
# or a list of {role, text} message dicts.
PromptHandler = Callable[[dict], Any]


@dataclass
class Prompt:
    name: str
    description: str
    arguments: list[dict]  # [{name, description, required}]
    handler: PromptHandler


def _log(*a: Any) -> None:
    print("[ikmcp]", *a, file=sys.stderr, flush=True)


class Server:
    def __init__(self, name: str, version: str):
        self.name = name
        self.version = version
        self._tools: dict[str, Tool] = {}
        self._resources: list[Resource] = []
        self._resource_providers: list[Callable[[], list[Resource]]] = []
        self._prompts: dict[str, Prompt] = {}

    # -- registration ------------------------------------------------------- #

    def tool(self, name: str, description: str, input_schema: dict) -> Callable[[ToolHandler], ToolHandler]:
        def deco(fn: ToolHandler) -> ToolHandler:
            self._tools[name] = Tool(name, description, input_schema, fn)
            return fn
        return deco

    def prompt(self, name: str, description: str,
               arguments: list[dict] | None = None) -> Callable[[PromptHandler], PromptHandler]:
        def deco(fn: PromptHandler) -> PromptHandler:
            self._prompts[name] = Prompt(name, description, arguments or [], fn)
            return fn
        return deco

    def add_resource(self, uri: str, name: str, description: str, reader: ResourceReader,
                     mime_type: str = "text/plain") -> None:
        self._resources.append(Resource(uri, name, description, mime_type, reader))

    def resource_provider(self, fn: Callable[[], list[Resource]]) -> None:
        self._resource_providers.append(fn)

    def _all_resources(self) -> list[Resource]:
        out = list(self._resources)
        for p in self._resource_providers:
            try:
                out.extend(p())
            except Exception as e:  # noqa: BLE001 - a bad provider must not kill listing
                _log("resource provider failed:", e)
        return out

    # -- dispatch ----------------------------------------------------------- #

    def _handle(self, method: str, params: dict) -> Any:
        if method == "initialize":
            client_ver = params.get("protocolVersion") or PROTOCOL_VERSION
            return {
                "protocolVersion": client_ver,
                "capabilities": {"tools": {}, "resources": {}, "prompts": {}},
                "serverInfo": {"name": self.name, "version": self.version},
                "instructions": (
                    "Expert knowledge and a live build/simulate loop for the ik "
                    "language (ik8b/ik8bvm AVR toolchain). Start with ik_overview, "
                    "then ik_stdlib_list / ik_reference, and use ik_compile / "
                    "ik_simulate to verify generated code against the real compiler."
                ),
            }
        if method == "ping":
            return {}
        if method == "tools/list":
            return {"tools": [
                {"name": t.name, "description": t.description, "inputSchema": t.input_schema}
                for t in self._tools.values()
            ]}
        if method == "tools/call":
            return self._call_tool(params)
        if method == "resources/list":
            return {"resources": [
                {"uri": r.uri, "name": r.name, "description": r.description, "mimeType": r.mime_type}
                for r in self._all_resources()
            ]}
        if method == "resources/templates/list":
            return {"resourceTemplates": []}
        if method == "resources/read":
            return self._read_resource(params)
        if method == "prompts/list":
            return {"prompts": [
                {"name": p.name, "description": p.description, "arguments": p.arguments}
                for p in self._prompts.values()
            ]}
        if method == "prompts/get":
            return self._get_prompt(params)
        raise _RpcError(-32601, f"method not found: {method}")

    def _call_tool(self, params: dict) -> dict:
        name = params.get("name")
        args = params.get("arguments") or {}
        tool = self._tools.get(name)
        if tool is None:
            raise _RpcError(-32602, f"unknown tool: {name}")
        try:
            result = tool.handler(args)
        except Exception as e:  # noqa: BLE001 - surface as a tool error, not a crash
            _log("tool error:", name, repr(e))
            return {"content": [{"type": "text", "text": f"Error: {e}"}], "isError": True}
        if isinstance(result, str):
            text = result
        else:
            text = json.dumps(result, indent=2, ensure_ascii=False)
        return {"content": [{"type": "text", "text": text}], "isError": False}

    def _read_resource(self, params: dict) -> dict:
        uri = params.get("uri")
        for r in self._all_resources():
            if r.uri == uri:
                try:
                    text = r.reader(uri)
                except Exception as e:  # noqa: BLE001
                    raise _RpcError(-32603, f"failed to read {uri}: {e}")
                return {"contents": [{"uri": uri, "mimeType": r.mime_type, "text": text}]}
        raise _RpcError(-32602, f"unknown resource: {uri}")

    def _get_prompt(self, params: dict) -> dict:
        name = params.get("name")
        args = params.get("arguments") or {}
        prompt = self._prompts.get(name)
        if prompt is None:
            raise _RpcError(-32602, f"unknown prompt: {name}")
        try:
            result = prompt.handler(args)
        except Exception as e:  # noqa: BLE001
            raise _RpcError(-32603, f"prompt '{name}' failed: {e}")
        if isinstance(result, str):
            msgs = [{"role": "user", "text": result}]
        else:
            msgs = result
        return {
            "description": prompt.description,
            "messages": [
                {"role": m.get("role", "user"),
                 "content": {"type": "text", "text": m["text"]}}
                for m in msgs
            ],
        }

    # -- transport ---------------------------------------------------------- #

    def serve_forever(self) -> None:
        _log(f"{self.name} {self.version} ready on stdio")
        for raw in sys.stdin:
            raw = raw.strip()
            if not raw:
                continue
            try:
                msg = json.loads(raw)
            except json.JSONDecodeError as e:
                _log("bad JSON:", e)
                continue
            self._dispatch(msg)

    def _dispatch(self, msg: dict) -> None:
        mid = msg.get("id")
        method = msg.get("method", "")
        params = msg.get("params") or {}
        is_notification = "id" not in msg
        try:
            result = self._handle(method, params)
        except _RpcError as e:
            if not is_notification:
                self._send({"jsonrpc": "2.0", "id": mid, "error": {"code": e.code, "message": e.message}})
            return
        except Exception as e:  # noqa: BLE001
            _log("internal error:", repr(e))
            if not is_notification:
                self._send({"jsonrpc": "2.0", "id": mid, "error": {"code": -32603, "message": str(e)}})
            return
        if not is_notification:
            self._send({"jsonrpc": "2.0", "id": mid, "result": result})

    def _send(self, obj: dict) -> None:
        sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
        sys.stdout.flush()


class _RpcError(Exception):
    def __init__(self, code: int, message: str):
        super().__init__(message)
        self.code = code
        self.message = message
