#!/usr/bin/env python3
"""Comprehensive compiler test for ik.

Validates that a single program using every language feature — variables, arrays,
pointers, function pointers, arithmetic, bitwise operators, logic, loops,
switch, conditionals, register aliases, value constants, intrinsics, and ISRs —
compiles successfully with the real toolchain.
"""

from __future__ import annotations

import os
import sys

# Ensure parent directory is in path
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)

from ikmcp.lang.toolchain import compile_source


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


def test_all_features() -> int:
    print("Running comprehensive compiler check of all language features...")
    r = compile_source(source=COMPREHENSIVE_PROGRAM, emit="hex")
    
    if r["ok"]:
        print("[ok] Comprehensive compilation succeeded.")
        print(f"  Artifact lines: {len(r['artifact'].splitlines())}")
        return 0
    else:
        print("[FAIL] Comprehensive compilation failed!")
        print("Diagnostics:")
        for diag in r["diagnostics"]:
            print(f"  - {diag}")
        print("\nStderr:")
        print(r["stderr"])
        return 1


if __name__ == "__main__":
    sys.exit(test_all_features())
