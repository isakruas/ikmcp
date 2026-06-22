"""IDE domain: register the ikide test-framework and virtual-device tools.

Everything here is IDE-specific — authoring and running ``tests/*.rhai`` and
``devices/*.rhai``. Tools are prefixed ``ide_`` and resources use the
``ikide://`` scheme, keeping them cleanly separate from the language domain.
"""

from __future__ import annotations

from ..protocol import Resource, Server
from . import knowledge as K
from . import runner as R


def register(s: Server) -> None:
    # ---- Orientation ----------------------------------------------------- #

    @s.tool("ide_overview",
            "How to build a complete ikide project: the program (.ik), the test "
            "bench (tests/*.rhai), and virtual devices/peripherals (devices/*.rhai), "
            "and how they fit together. READ THIS before writing tests or devices.",
            {"type": "object", "properties": {}})
    def _overview(_a):
        return K.IDE_OVERVIEW

    # ---- Test framework -------------------------------------------------- #

    @s.tool("ide_test_api",
            "The complete test-bench (Bench) API for tests/*.rhai: every function "
            "to drive and observe the simulated core (program, run, UART, SPI, I2C, "
            "ADC, GPIO, SRAM/IO, EEPROM, interrupts, core) plus assertions, grouped "
            "by area, with how-to-run notes and examples.",
            {"type": "object", "properties": {}})
    def _test_api(_a):
        api = K.test_api()
        if not api:
            raise ValueError("test API index unavailable (data/ide/test_api.json missing).")
        return api

    @s.tool("ide_test_template",
            "A starter tests/*.rhai bench script to adapt.",
            {"type": "object", "properties": {}})
    def _test_template(_a):
        return K.TEST_TEMPLATE

    @s.tool("ide_run_tests",
            "Run the headless `ikide test` runner and return the real PASS/FAIL "
            "verdict. Provide an existing `workspace` (with tests/*.rhai), OR inline "
            "`program` + `test` (assembled into a throwaway workspace). Optionally "
            "attach custom `devices` and pick an `mcu` for load_hex tests.",
            {"type": "object",
             "properties": {
                 "workspace": {"type": "string", "description": "Path to a workspace containing tests/*.rhai."},
                 "program": {"type": "string", "description": "Inline ik program (used with `test`)."},
                 "program_name": {"type": "string", "default": "main.ik", "description": "Filename for the inline program."},
                 "test": {"type": "string", "description": "Inline tests/*.rhai script (used with `program`)."},
                 "test_name": {"type": "string", "default": "test.rhai"},
                 "devices": {"type": "array", "description": "Custom device scripts to attach.",
                             "items": {"type": "object",
                                       "properties": {"name": {"type": "string"}, "source": {"type": "string"}},
                                       "required": ["name", "source"]}},
                 "mcu": {"type": "string", "description": "Device for load_hex tests (default atmega328p)."},
             }})
    def _run_tests(a):
        return R.run_tests(
            workspace=a.get("workspace"), program=a.get("program"),
            program_name=a.get("program_name", "main.ik"), test=a.get("test"),
            test_name=a.get("test_name", "test.rhai"), devices=a.get("devices"), mcu=a.get("mcu"))

    # ---- Virtual devices ------------------------------------------------- #

    @s.tool("ide_device_api",
            "The complete virtual-device authoring contract for devices/*.rhai: "
            "meta() fields, pin/terminal modes, view element kinds, every behaviour "
            "handler (pin_set, on_view, spi_transfer, i2c_*, uart_tx/poll, tick), the "
            "framebuffer/display API, helpers, and the execution model & limits.",
            {"type": "object", "properties": {}})
    def _device_api(_a):
        api = K.device_api()
        if not api:
            raise ValueError("device API index unavailable (data/ide/device_api.json missing).")
        return api

    @s.tool("ide_device_template",
            "A starter devices/*.rhai virtual-device script to adapt.",
            {"type": "object", "properties": {}})
    def _device_template(_a):
        return K.DEVICE_TEMPLATE

    @s.tool("ide_devices",
            "List the virtual-device models the IDE ships (name, bus, address, "
            "display, pins, purpose). Optional filter matches name or bus "
            "(none/uart/spi/i2c). Read one model's source with ide_device_script.",
            {"type": "object", "properties": {"filter": {"type": "string"}}})
    def _devices(a):
        cat = K.device_catalog().get("devices", [])
        f = (a.get("filter") or "").lower()
        if f:
            cat = [d for d in cat if f in str(d.get("name", "")).lower()
                   or f in str(d.get("file", "")).lower() or f == str(d.get("bus", "")).lower()]
        return {"count": len(cat), "devices": cat}

    @s.tool("ide_device_script",
            "Return the full Rhai source of a shipped device model (e.g. 'ssd1306', "
            "'max7219', 'led') — a worked reference for authoring your own.",
            {"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]})
    def _device_script(a):
        return K.read_device_script(a["name"])

    # ---- Example projects ------------------------------------------------ #

    @s.tool("ide_examples",
            "List the IDE's bundled breadboard example projects (program + wiring "
            "+ often tests/devices), with title and description.",
            {"type": "object", "properties": {}})
    def _examples(_a):
        return {"examples": K.list_examples()}

    @s.tool("ide_example",
            "Return all files of one example project (main.ik, tests/*.rhai, "
            "devices/*.rhai, info.json, README) — a complete worked reference.",
            {"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]})
    def _example(a):
        return K.read_example(a["name"])

    @s.tool("ide_search",
            "Full-text search across the IDE's device scripts, the device-authoring "
            "guide, and example projects' programs/tests.",
            {"type": "object",
             "properties": {"query": {"type": "string"}, "max_results": {"type": "integer", "default": 40}},
             "required": ["query"]})
    def _search(a):
        hits = K.search_ide(a["query"], int(a.get("max_results", 40)))
        return {"query": a["query"], "count": len(hits), "hits": hits}

    @s.tool("ide_status",
            "Diagnostics: resolved ikide root, ikide binary path, and whether the "
            "IDE checkout is available.",
            {"type": "object", "properties": {}})
    def _status(_a):
        return R.ide_status()

    _register_resources(s)


def _register_resources(s: Server) -> None:
    s.add_resource("ikide://overview", "ikide project overview",
                   "How program + tests + devices fit together.", lambda _u: K.IDE_OVERVIEW, "text/markdown")

    @s.resource_provider
    def _ide_res() -> list[Resource]:
        import json
        out: list[Resource] = [
            Resource("ikide://test-api", "ikide test API",
                     "The test-bench (Bench) scripting API.", "application/json",
                     lambda _u: json.dumps(K.test_api(), indent=2, ensure_ascii=False)),
            Resource("ikide://device-api", "ikide device API",
                     "The virtual-device authoring contract.", "application/json",
                     lambda _u: json.dumps(K.device_api(), indent=2, ensure_ascii=False)),
        ]
        for name in K.list_device_scripts():
            out.append(Resource(f"ikide://device/{name}", f"device: {name}",
                                f"Shipped device model {name}.rhai.", "text/plain",
                                (lambda n: (lambda _u: K.read_device_script(n)))(name)))
        for ex in K.list_examples():
            nm = ex["name"]
            out.append(Resource(f"ikide://example/{nm}", f"example: {nm}",
                                ex.get("description", "") or f"Example project {nm}.", "application/json",
                                (lambda n: (lambda _u: json.dumps(K.read_example(n), indent=2, ensure_ascii=False)))(nm)))
        return out
