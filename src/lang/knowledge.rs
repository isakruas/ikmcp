// Copyright 2026 The IKMCP Authors.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use std::path::Path;
use regex::Regex;

pub const OVERVIEW: &str = r#"# ik — language cheat-sheet

ik is a small, strongly typed, bare-metal systems language for 8-bit AVR
microcontrollers. It compiles (via the `ik8b` compiler) straight to an Intel
HEX image of AVR machine code. No heap, no hidden allocations, no runtime:
every construct maps to a predictable sequence of AVR instructions.

## Sigils (a leading symbol tags every name)
- `$name`  — a variable            (`$counter`, `$buf`)
- `@name`  — a function or intrinsic(`@main`, `@delay_ms`, `@burn`)
- `%name`  — a hardware register alias (`%PORTB`, `%DDRB`)
- `name`   — a bare identifier is a value-constant or a type/keyword

## Assignment flows LEFT -> RIGHT (this is the #1 gotcha)
`value -> target`  means "store value into target". The source is on the LEFT.
    0x20 -> %DDRB        # write 0x20 into DDRB
    $x   -> $y           # copy $x into $y
Compound stores combine an op with the store:
    ->+  ->-  ->&  ->|  ->^   (e.g. `1 ->+ $count` adds 1 into $count)

## Program shape
- Entry point is `@main`. Every program needs `target <device>` at top level.
- Top level holds: `import`, `target`, `boot <addr>`, `const`, file-scope
  `ram`/`flash` variables, function decls, `isr` decls, and
  `? target == <dev> { ... }` compile-time blocks.
- Functions: `@name($a: u8, $b: u16) -> u16 { ... }`. Call with `@name(1, 2)`.
- Indirect call through a function pointer variable: `@$fp(args)`; through an
  element of a function-pointer array: `@$table[i](args)`.

## Minimal program (blink PB5)
    target atmega328p
    const %DDRB:  u8 = 0x24
    const %PORTB: u8 = 0x25
    @main {
        0x20 -> %DDRB              # PB5 output
        loop * {                   # infinite loop
            0x20 -> %PORTB         # LED on
            @burn(800000)          # busy-wait ~800k cycles
            0x00 -> %PORTB         # LED off
            @burn(800000)
        }
    }

## Constants (two kinds, by sigil)
- `const %NAME: u16 = 0x0025`  — a register/memory-mapped address; `%NAME`
  reads/writes that location.
- `const NAME: u8 = 0x20`      — a plain value constant; `NAME` folds to the
  immediate.

## Types
Primitives: `u8 u16 i8 i16 bool char r8 r16 void`.
`r8`/`r16` are fixed-point reals: a fractional literal like `1.5` lowers to a
scaled fixed-point integer. `bool`/`char` literals (`true`,`false`,`'A'`) are
numeric. Aggregate/typed forms: arrays `T[N]`, pointers `ptr <space> T`,
strings `str ram` / `str flash`, function pointers `fn(T,...) -> T`.

## Memory spaces are part of the type system
The space keyword leads a declaration: `ram` | `eeprom` | `flash`.
    ram  mut  $x: u8 = 0          # mutable SRAM scalar
    ram  imut $k: u8 = 5          # immutable
    flash str $msg = "hi"         # string in flash
    ram  ptr u8 $p = &$x          # pointer (the pointer lives in SRAM;
                                  #   the space names where it points)
Pointers: `&x` takes an address, `*p` dereferences. Pointer arithmetic counts
ELEMENTS of the pointee type: on a `ptr ram u16`, `$p + 1` is 2 bytes further
(same as `$a[1]`).

File-scope variables (outside any function) are one static object shared by
every function and ISR:
    ram mut   $ticks: u16 = 0           # written by an ISR, read by @main
    flash imut $gamma: u8[4] = 0x40
Only `ram` and `flash` (no `eeprom`, no `str`) at file scope; the initializer
must be a compile-time constant or `&@function`; every read/write is a real
memory access (like a C `volatile`).

`eeprom` variables (inside functions) are static: the initializer is the value
programmed with the chip (the `.eep` image written next to the HEX), and
running the declaration stores nothing.

## Control flow
- `? cond { ... }` / `? cond { ... } : { ... }`  — runtime if / if-else.
- `loop * { ... }`                               — infinite loop.
- `loop A..B -> $i { ... }`                      — range loop, $i from A to B.
- `switch expr { v -> { } ... * -> { } }`        — switch with `*` default.
- `return [expr]` — the value must start on the same line as `return`; a bare
  `return` followed by a newline returns no value.

## Interrupts
`isr <vector_name> { ... }` binds an ISR to a device vector; the backend emits
the vector-table jump, full context save/restore, and `reti`. Enable globally
with the `@sei()` intrinsic; `@cli()` disables.

## Compile-time target conditionals
`? target == atmega328p { ... }` includes its body only for that device. Used
heavily by std/ peripheral modules to pick per-device register addresses. A
non-matching block is dropped entirely (costs nothing, need not be valid).

## Standard library
Written in ik, under `std/`. Import by path without `.ik`:
    import std/gpio
    import std/delay
Peripheral modules (gpio, uart, spi, twi, adc, pwm, timer, eeprom, ...) resolve
registers per `target`. Use `ik_stdlib_list` / `ik_stdlib_module` for the API.

## Intrinsics
`@`-names recognised by the codegen and emitted inline (no call overhead):
@nop @sei @cli @wdr @sleep @break @burn @swap @movw @mul @goto @spm @swtch.
Use `ik_intrinsics` for full signatures.

## Lexical
- Comments start with `#` to end of line.
- Numbers: decimal `123`, hex `0x1F`, fixed-point `1.5`. A literal never
  carries a sign: `-5` is unary minus on `5`, and `$a -5` is a subtraction.
- Bare names may contain `/` and `.` (so module paths like `std/gpio` lex as
  one identifier). After a sigil (`$ @ %`) they end the name: `$x/2` is a
  division and `$lo..$hi` a range.

## Gotchas — verified against the compiler (trust this over the reference docs)
Operators
- **No shift operators.** No `<<` or `>>` (`$x >> 1` fails to parse). Use `* 2`
  / `/ 2` for power-of-two shifts. Bitwise `& | ^ ~` DO exist. (An example in the
  `types` reference erroneously shows `>>`; it does not compile.)
- **No `++` / `--`.** The only compound stores are `->+ ->- ->& ->| ->^`. There
  is NO `->*`, `->/`, or `->%`. Danger: `2 ->* $x` does NOT multiply-assign — it
  silently parses as `2 -> *$x` (store through a pointer). Write `$x * 2 -> $x`.

Numbers & types
- **Integer arithmetic WRAPS (mod 2^n), it does not saturate**, with no
  automatic promotion: `u8 + u8` stays `u8` (200 + 100 -> 44, not 255). Use
  `u16` / `i16` when you need the range; truncate deliberately with `& 0xFF`.
- **Mixed-width assignment truncates** (assigning a `u16` to a `u8` keeps the
  low byte). The compiler accepts it with a `Warning: implicit narrowing from
  u16 to u8 ...`; state the intent with a typed declaration, a mask `& 0xFF`
  or a division `/ 256` to silence it.
- **No floating point.** `f32` / `float` do not exist. `r8` / `r16` are
  fixed-point reals (a literal like `1.5` lowers to fixed-point).
- **Number literals are decimal or `0x` hex only** — there is no `0b` binary.
- **Division/modulo by zero is silent and defined, not a fault.** `x / 0` yields
  all-ones (`0xFF` / `0xFFFF`) and `x % 0` yields `x`; nothing traps or hangs, so
  a divide-by-zero bug passes unnoticed. Integer division truncates toward zero
  (`-7 / 2 == -3`).

Control flow
- **No `if` / `while` / `for` / `break` / `continue` keywords.** Branch with
  `? cond { } : { }` and `switch`; loop with `loop *` and `loop A..B -> $i`.
  Leave a loop early via a state flag or `return` (there is no break).
- **`loop A..B -> $i` is half-open and ascending.** It runs `A..B-1` (so
  `loop 0..N` iterates N times), and a descending range (A > B) runs ZERO times.
- **`switch` cases do NOT fall through.** Each `value -> { ... }` branch is
  isolated; `*` is the default. There is no fallthrough and no `break` needed.

Declarations
- **File-scope variables: `ram` and `flash` only.** `ram mut $x: u8 = 0` at top
  level is shared by all functions and ISRs; `eeprom` and `str` declarations
  are rejected at file scope (declare them inside a function). The initializer
  must be a compile-time constant (literal, negated literal, value `const`) or
  `&@function`. A local or parameter cannot reuse a file-scope name.
- **Pointer arithmetic is element-scaled**, like indexing: `*($p + $k)` on a
  `ptr ram u16` reads element `$k`. Code that multiplied the offset by the
  element size (written for releases that scaled in bytes) now skips elements.
- **An effect-free infinite loop is optimized to a self-jump**, which the
  simulator reports as a halt when interrupts are disabled. Give a busy loop an
  observable effect (a hardware-register or file-scope store) if a test needs
  it to keep executing.
- **Assignment source is on the LEFT.** `$a -> $b` copies `$a` into `$b`.
"#;

pub const INTRINSICS: &str = r#"[
  {"signature": "@nop()", "summary": "Emit one NOP (one wasted cycle)."},
  {"signature": "@sei()", "summary": "Set the global interrupt-enable (I) bit; interrupts can fire."},
  {"signature": "@cli()", "summary": "Clear the global interrupt-enable bit; disable all interrupts."},
  {"signature": "@wdr()", "summary": "Reset (kick) the watchdog timer."},
  {"signature": "@sleep()", "summary": "Enter the sleep mode selected in the sleep-control register."},
  {"signature": "@break()", "summary": "On-chip debug breakpoint; acts as NOP with no debugger attached."},
  {"signature": "@burn($n)", "summary": "Busy-wait. A LITERAL $n burns exactly $n CPU cycles. Any other operand (variable, expression) runs $n iterations of a 4-cycle loop (4*$n cycles), also when the optimizer folds it to a constant. std/delay is built on the iteration form."},
  {"signature": "@swap($reg)", "summary": "SWAP nibbles of a LITERAL register index (0-31)."},
  {"signature": "@movw($rd, $rr)", "summary": "16-bit register-pair move; both args are LITERAL register indices (0-31)."},
  {"signature": "@mul($rd, $rr)", "summary": "Hardware MUL of two LITERAL registers (result in R1:R0). Requires a hardware multiplier (rejected on AVRrc)."},
  {"signature": "@goto($word_addr)", "summary": "Unconditional JMP to an absolute Flash WORD address (never adjusted by a boot origin). Used by bootloaders, e.g. @goto(0)."},
  {"signature": "@spm($spmcsr, $cmd, $zaddr, $word)", "summary": "Timed Store-Program-Memory sequence for flash self-programming. Requires a core with SPM (not AVRrc)."},
  {"signature": "@swtch($old_sp_ptr, $new_sp)", "summary": "Context switch primitive for schedulers: saves r2-r15 + resume addr, stores SP via $old_sp_ptr, loads $new_sp and RETs into it. Must run with interrupts disabled; rejected on AVRrc."}
]"#;

pub const REFERENCE_TOPICS: &[&str] = &[
    "lexical", "types", "memory", "expressions", "statements",
    "functions", "interrupts", "interrupt-vectors", "intrinsics",
    "conditional-compilation", "grammar",
];

pub const TUTORIAL_PAGES: &[&str] = &[
    "index", "installing", "firstprogram", "tour", "stdlib", "interrupts",
];

pub fn rst_to_text(src: &str) -> String {
    let re_role = Regex::new(r":[a-z:]+:`~?([^`<]+?)(?:\s*<[^>]+>)?`").unwrap();
    let re_inline = Regex::new(r"``([^`]+)``").unwrap();
    let re_emph = Regex::new(r"\*\*([^*]+)\*\*").unwrap();
    
    let mut out = Vec::new();
    let lines: Vec<&str> = src.lines().collect();
    let mut i = 0;
    let n = lines.len();
    while i < n {
        let line = lines[i];
        let stripped = line.trim();
        if stripped.starts_with(".. function::") {
            out.push(stripped[".. function::".len()..].trim().to_string());
            i += 1;
            continue;
        }
        if stripped.starts_with(".. code-block::") || stripped.starts_with("::") {
            let mut block = Vec::new();
            i += 1;
            while i < n && (lines[i].trim().is_empty() || lines[i].starts_with(' ') || lines[i].starts_with('\t')) {
                block.push(lines[i]);
                i += 1;
            }
            while !block.is_empty() && block[0].trim().is_empty() {
                block.remove(0);
            }
            while !block.is_empty() && block[block.len() - 1].trim().is_empty() {
                block.pop();
            }
            if !block.is_empty() {
                let indent = block.iter()
                    .filter(|b| !b.trim().is_empty())
                    .map(|b| b.len() - b.trim_start().len())
                    .min()
                    .unwrap_or(0);
                out.push(String::new());
                for b in block {
                    if b.trim().is_empty() {
                        out.push(String::new());
                    } else {
                        out.push(format!("    {}", &b[indent..]));
                    }
                }
                out.push(String::new());
            }
            continue;
        }
        if stripped.starts_with(".. ") && stripped.ends_with("::") {
            i += 1;
            continue;
        }
        if stripped.starts_with(".. rubric::") {
            out.push(stripped[".. rubric::".len()..].trim().to_string());
            i += 1;
            continue;
        }
        if stripped.starts_with(".. toctree::") || stripped.starts_with(".. rst-class::") || stripped.starts_with(".. _") || stripped.starts_with(".. |") {
            i += 1;
            while i < n && (lines[i].trim().is_empty() || lines[i].starts_with(' ') || lines[i].starts_with('\t')) {
                i += 1;
            }
            continue;
        }
        if !stripped.is_empty() && stripped.chars().all(|c| "=-~^\"'#*+`".contains(c)) && stripped.len() >= 3 {
            i += 1;
            continue;
        }
        
        let cleaned = re_role.replace_all(line, "$1");
        let cleaned = re_inline.replace_all(&cleaned, "`$1`");
        let cleaned = re_emph.replace_all(&cleaned, "$1");
        out.push(cleaned.into_owned());
        i += 1;
    }
    let res = out.join("\n");
    let re_newlines = Regex::new(r"\n{3,}").unwrap();
    let cleaned = re_newlines.replace_all(&res, "\n\n");
    cleaned.trim().to_string() + "\n"
}

pub fn strip_license(src: &str) -> String {
    let mut out = Vec::new();
    let mut skipping = true;
    for line in src.lines() {
        if skipping && (line.trim().starts_with('#') || line.trim().is_empty()) {
            let l = line.trim();
            if l.contains("Copyright") || l.contains("License") || l.contains("http") || l.contains("WITHOUT WARRANTIES")
               || l.contains("you may") || l.contains("distributed") || l.contains("See the License")
               || l.contains("limitations") || l == "#" || l.is_empty() {
                continue;
            }
        }
        skipping = false;
        out.push(line);
    }
    out.join("\n").trim().to_string() + "\n"
}

pub fn norm_module(name: &str) -> String {
    let name_clean = name.trim().trim_end_matches(".ik");
    if name_clean.starts_with("std/") {
        name_clean.to_string()
    } else {
        let short = name_clean.split('/').last().unwrap_or("");
        format!("std/{}", short)
    }
}

pub fn load_stdlib_index(ikmcp_root: &Path, ik8b_root: Option<&Path>) -> serde_json::Value {
    let index_path = ikmcp_root.join("data").join("lang").join("stdlib_index.json");
    if index_path.is_file() {
        if let Ok(content) = std::fs::read_to_string(index_path) {
            if let Ok(v) = serde_json::from_str(&content) {
                return v;
            }
        }
    }
    scan_stdlib(ik8b_root)
}

fn scan_stdlib(ik8b_root: Option<&Path>) -> serde_json::Value {
    let mut mods = Vec::new();
    if let Some(r) = ik8b_root {
        let std_dir = r.join("std");
        if std_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(std_dir) {
                let mut paths: Vec<_> = entries.filter_map(|e| e.ok().map(|x| x.path())).collect();
                paths.sort();
                for p in paths {
                    if p.extension().map_or(false, |ext| ext == "ik") {
                        let stem = p.file_stem().unwrap().to_string_lossy().into_owned();
                        let mut summary = String::new();
                        if let Ok(src) = std::fs::read_to_string(&p) {
                            for line in src.lines() {
                                let l = line.trim();
                                if l.starts_with('#') && !l.contains("Copyright") && !l.contains("License") && !l.contains("http") && l.len() > 3 {
                                    summary = l.trim_start_matches('#').trim().to_string();
                                    break;
                                }
                            }
                        }
                        mods.push(serde_json::json!({
                            "name": format!("std/{}", stem),
                            "title": stem.clone(),
                            "summary": summary,
                            "functions": []
                        }));
                    }
                }
            }
        }
    }
    serde_json::json!({ "modules": mods })
}

pub fn list_examples_folders(ik8b_root: &Path) -> Vec<String> {
    let d = ik8b_root.join("examples");
    let mut out = Vec::new();
    if d.is_dir() {
        if let Ok(entries) = std::fs::read_dir(d) {
            for e in entries.flatten() {
                if e.path().extension().map_or(false, |x| x == "ik") {
                    out.push(e.path().file_stem().unwrap().to_string_lossy().into_owned());
                }
            }
        }
    }
    out.sort();
    out
}

pub fn search_ik(ik8b_root: &Path, query: &str, max_hits: usize) -> Vec<serde_json::Value> {
    let mut hits = Vec::new();
    let query_lower = query.to_lowercase();
    let scopes = [
        ("reference", ik8b_root.join("docs").join("source").join("reference"), "*.rst"),
        ("library", ik8b_root.join("docs").join("source").join("library"), "*.rst"),
        ("tutorial", ik8b_root.join("docs").join("source").join("tutorial"), "*.rst"),
        ("toolchain", ik8b_root.join("docs").join("source").join("toolchain"), "*.rst"),
        ("std", ik8b_root.join("std"), "*.ik"),
        ("examples", ik8b_root.join("examples"), "*.ik"),
    ];
    for &(scope, ref dir, pat) in &scopes {
        if !dir.is_dir() {
            continue;
        }
        let files = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        let mut paths: Vec<_> = files.filter_map(|e| e.ok().map(|x| x.path())).collect();
        paths.sort();
        for path in paths {
            let matches_pat = if pat == "*.rst" {
                path.extension().map_or(false, |ext| ext == "rst")
            } else if pat == "*.ik" {
                path.extension().map_or(false, |ext| ext == "ik")
            } else {
                true
            };
            if !matches_pat {
                continue;
            }
            let file_name = path.file_name().unwrap().to_string_lossy().into_owned();
            if let Ok(content) = std::fs::read_to_string(&path) {
                for (idx, line) in content.lines().enumerate() {
                    if line.to_lowercase().contains(&query_lower) {
                        hits.push(serde_json::json!({
                            "scope": scope,
                            "file": file_name.clone(),
                            "line": idx + 1,
                            "text": line.trim().chars().take(200).collect::<String>()
                        }));
                        if hits.len() >= max_hits {
                            return hits;
                        }
                    }
                }
            }
        }
    }
    hits
}
