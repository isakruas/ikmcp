#!/usr/bin/env python3
"""End-to-end smoke test for ikmcp.

Spawns the server over stdio as an MCP client would, then exercises both
domains: the language tools (knowledge + live compile/simulate) and the IDE
tools (test framework + virtual devices + the real `ikide test` runner).
Exits non-zero on the first failure.

Run: python3 tests/smoke.py   (or: make test)
"""

from __future__ import annotations

import json
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

_failures = 0


def check(label: str, cond: bool, extra: str = "") -> None:
    global _failures
    if not cond:
        _failures += 1
    print(f"[{'ok  ' if cond else 'FAIL'}] {label}" + (f"  {extra}" if extra else ""))


class Client:
    def __init__(self) -> None:
        bin_path = os.path.join(ROOT, "target", "release", "ikmcp")
        if not os.path.exists(bin_path):
            bin_path = os.path.join(ROOT, "target", "debug", "ikmcp")
        self.p = subprocess.Popen(
            [bin_path], cwd=ROOT,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            text=True, bufsize=1)
        self._id = 0

    def call(self, method: str, params: dict | None = None) -> dict:
        self._id += 1
        msg = {"jsonrpc": "2.0", "id": self._id, "method": method}
        if params is not None:
            msg["params"] = params
        self.p.stdin.write(json.dumps(msg) + "\n")
        self.p.stdin.flush()
        return json.loads(self.p.stdout.readline())

    def tool(self, name: str, args: dict) -> tuple[bool, str]:
        r = self.call("tools/call", {"name": name, "arguments": args})
        res = r.get("result", {})
        return bool(res.get("isError")), res.get("content", [{}])[0].get("text", "")

    def close(self) -> None:
        self.p.stdin.close()
        self.p.wait(timeout=5)


# A program that drives PB5 high, then spins. Tests must step past SRAM init.
PROGRAM = """target atmega328p
const %DDRB:  u8 = 0x24
const %PORTB: u8 = 0x25
@main {
    0x20 -> %DDRB
    0x20 -> %PORTB
    loop * { }
}
"""

TEST_PASS = """build("main.ik");
step(20000);                                  // past the SRAM-zeroing startup
check("PB5 driven high", pin(0x25, 5));
check_eq("PORTB latch", peek(0x25), 0x20);
"""


def main() -> int:
    c = Client()
    try:
        r = c.call("initialize", {"protocolVersion": "2024-11-05", "capabilities": {},
                                  "clientInfo": {"name": "smoke", "version": "0"}})
        check("initialize", r.get("result", {}).get("serverInfo", {}).get("name") == "ikmcp")
        c.call("notifications/initialized")

        tools = [t["name"] for t in c.call("tools/list")["result"]["tools"]]
        lang = [t for t in tools if t.startswith("ik_")]
        ide = [t for t in tools if t.startswith("ide_")]
        check("language tools", len(lang) >= 15, f"{len(lang)}")
        check("IDE tools", len(ide) >= 10, f"{len(ide)}")
        check("resources/list", len(c.call("resources/list")["result"]["resources"]) > 0)

        # --- language domain ---
        err, txt = c.tool("ik_overview", {})
        low = txt.lower()
        check("ik_overview", not err and "sigil" in low)
        check("ik_overview lists gotchas", "no shift" in low and "wraps" in low
              and "break" in low and "file-scope variables" in low
              and "element-scaled" in low)
        err, txt = c.tool("ik_vm_reference", {})
        check("ik_vm_reference", not err and len(txt) > 500)
        err, txt = c.tool("ik_compiler_reference", {})
        check("ik_compiler_reference", not err and len(txt) > 500)
        err, txt = c.tool("ik_stdlib_module", {"name": "gpio"})
        check("ik_stdlib_module gpio", not err and json.loads(txt).get("functions"))
        err, txt = c.tool("ik_compile", {"source": "target atmega328p\nimport std/gpio\n@main { @toggle_b(5) }\n"})
        check("ik_compile std/gpio", not err and json.loads(txt)["ok"])
        eep_src = ("target atmega328p\n@cfg() -> u8 {\n    eeprom mut $c: u8 = 0x5A\n    return $c\n}\n"
                   "@main {\n    @cfg() -> $r\n}\n").replace("-> $r", "-> %GPIOR0")
        eep_src = eep_src.replace("target atmega328p\n", "target atmega328p\nconst %GPIOR0: u8 = 0x003E\n")
        err, txt = c.tool("ik_compile", {"source": eep_src, "opt_level": 0})
        d = json.loads(txt)
        check("ik_compile -O0 writes the EEPROM image", not err and d["ok"]
              and (d.get("eeprom_artifact") or "").startswith(":010000005A"), str(d.get("eeprom_artifact")))
        err, txt = c.tool("ik_compile", {"source": eep_src, "emit": "asm"})
        d = json.loads(txt)
        check("ik_compile emit=asm", not err and d["ok"] and "@main:" in d["artifact"])
        err, txt = c.tool("ik_compile", {"source": eep_src, "opt_level": 7})
        check("ik_compile rejects opt_level 7", err)
        err, txt = c.tool("ik_simulate", {"source": eep_src, "peek": ["0x3E"]})
        d = json.loads(txt)
        check("ik_simulate loads the EEPROM image", not err and "MEM[0x003E] = 0x5A" in d["stdout"]
              and d["summary"]["cycles"], d.get("stdout", "")[-300:])
        err, txt = c.tool("ik_check", {"source": "target atmega328p\n@main { 0x1 -> %NOPE }\n"})
        d = json.loads(txt)
        check("ik_check rejects bad register", not err and not d["ok"] and d["diagnostics"])
        err, txt = c.tool("ik_project_analyze", {"files": [
            {"name": "main.ik", "source": "target atmega328p\nimport mylib\n@main { @blink() }\n"},
            {"name": "mylib.ik", "source": "target atmega328p\n@blink() { }\n"}]})
        d = json.loads(txt)
        check("ik_project_analyze structure", not err and d["entry"] == "main.ik"
              and d["effective_target"] == "atmega328p"
              and any(x["kind"] == "redundant-target" for x in d["diagnostics"]))

        # --- IDE domain ---
        err, txt = c.tool("ide_overview", {})
        low = txt.lower()
        check("ide_overview lists gotchas", not err and "data-space addresses" in low
              and "no pull-ups" in low and "reserved word" in low and "rhai, not ik" in low)
        err, txt = c.tool("ide_test_api", {})
        check("ide_test_api", not err and json.loads(txt).get("categories"))
        err, txt = c.tool("ide_device_api", {})
        check("ide_device_api", not err and json.loads(txt).get("handlers"))
        err, txt = c.tool("ide_devices", {})
        check("ide_devices catalog", not err and json.loads(txt)["count"] >= 15)
        err, txt = c.tool("ide_device_script", {"name": "ssd1306"})
        check("ide_device_script ssd1306", not err and "fn meta" in txt)
        err, txt = c.tool("ide_example", {"name": "breadboard_timer_blink"})
        check("ide_example project", not err and json.loads(txt).get("files"))

        # --- the real headless test runner: a passing suite ---
        err, txt = c.tool("ide_run_tests", {"program": PROGRAM, "test": TEST_PASS})
        d = json.loads(txt)
        check("ide_run_tests PASS", not err and d["ok"] and d["passed"] == 2 and d["failed"] == 0,
              f"passed={d.get('passed')} failed={d.get('failed')}")
        # --- and a failing suite is reported as failing ---
        err, txt = c.tool("ide_run_tests", {"program": PROGRAM,
                                            "test": 'build("main.ik"); step(20000); check("wrong", pin(0x25,0));'})
        d = json.loads(txt)
        check("ide_run_tests detects FAIL", not err and not d["ok"] and d["failed"] >= 1)

        # --- prompts (MCP "skills") ---
        prompts = c.call("prompts/list").get("result", {}).get("prompts", [])
        names = {p["name"] for p in prompts}
        check("prompts/list", len(prompts) >= 6, f"{len(prompts)}: {sorted(names)}")
        g = c.call("prompts/get", {"name": "ik_new_project",
                                   "arguments": {"goal": "blink an LED on PB5", "target": "atmega328p"}})
        msgs = g.get("result", {}).get("messages", [])
        text = msgs[0]["content"]["text"] if msgs else ""
        check("prompts/get ik_new_project", "atmega328p" in text and "ik_compile" in text)
    finally:
        c.close()

    print()
    if _failures:
        print(f"{_failures} check(s) FAILED")
        return 1
    print("all checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
