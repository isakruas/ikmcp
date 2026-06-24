#!/usr/bin/env python3
"""Comprehensive compiler test for ik.

Validates that a single program using every language feature — variables, arrays,
pointers, function pointers, arithmetic, bitwise operators, logic, loops,
switch, conditionals, register aliases, value constants, intrinsics, and ISRs —
compiles successfully with the real toolchain.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

COMPREHENSIVE_PROGRAM = """target atmega328p

const %DDRB: u8 = 0x24
const %PORTB: u8 = 0x25
const MY_CONST: u8 = 0x20

@double($x: u8) -> u8 {
    return $x * 2
}

@main {
    # 1. Variables and types
    ram mut $x: u8 = 10
    ram imut $y: u8 = 20
    flash imut $arr: u8[4] = 0
    
    # 2. Arithmetic, Bitwise, Unary
    $x + $y -> $x
    $x - $y -> $x
    $x * 5 -> $x
    $x / 2 -> $x
    $x % 3 -> $x
    $x & $y -> $x
    $x | $y -> $x
    $x ^ $y -> $x
    ~$x -> $x
    !($x == 0) -> $x
    
    # 3. Relational, Logical
    ram mut $b: bool = true
    ($x < $y) && ($x > 5) -> $b
    ($x <= $y) || ($x >= 100) -> $b
    ($x != $y) -> $b
    
    # 4. Control flow
    ? $b {
        1 ->+ $x
    } : {
        1 ->- $x
    }
    
    loop 0..5 -> $i {
        $i ->+ $x
    }
    
    switch $x {
        10 -> { 0x01 -> %PORTB }
        20 -> { 0x02 -> %PORTB }
        * -> { 0x00 -> %PORTB }
    }
    
    # 5. Pointers & Address-of
    ram ptr u8 $p = &$x
    *$p -> $x
    MY_CONST -> *$p
    
    # 6. Function pointer & indirect call
    ram imut $fp: fn(u8) -> u8 = &@double
    ram mut $res: u8 = @$fp(10)
    
    # 7. Intrinsics
    @nop()
    @sei()
    @cli()
    @burn(100)
}

isr INT0 {
    # ISR bound to vector INT0
}
"""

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

def test_all_features() -> int:
    print("Running comprehensive compiler check of all language features...")
    c = Client()
    try:
        c.call("initialize", {"protocolVersion": "2024-11-05", "capabilities": {},
                              "clientInfo": {"name": "test-all", "version": "0"}})
        c.call("notifications/initialized")
        err, txt = c.tool("ik_compile", {"source": COMPREHENSIVE_PROGRAM, "emit": "hex"})
        if err:
            print(f"[FAIL] Tool call failed: {txt}")
            return 1
        r = json.loads(txt)
        if r.get("ok"):
            print("[ok] Comprehensive compilation succeeded.")
            print(f"  Artifact lines: {len(r.get('artifact', '').splitlines())}")
            return 0
        else:
            print("[FAIL] Comprehensive compilation failed!")
            print("Diagnostics:")
            for diag in r.get("diagnostics", []):
                print(f"  - {diag}")
            print("\nStderr:")
            print(r.get("stderr"))
            return 1
    finally:
        c.close()

if __name__ == "__main__":
    sys.exit(test_all_features())
