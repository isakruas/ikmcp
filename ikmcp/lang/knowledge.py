"""Curated and on-disk knowledge about the ik language.

Curated constants (OVERVIEW, INTRINSICS, SIGILS) encode the non-obvious
semantics an agent must know up front. Everything else is read live from the
ik8b checkout (docs/, std/, examples/, EBNF) so it never drifts from the
toolchain.
"""

from __future__ import annotations

import json
import re
from functools import lru_cache
from pathlib import Path

from ..paths import DATA_DIR, find_ik8b_root

# --------------------------------------------------------------------------- #
# Curated cheat-sheet. The gotchas an agent gets wrong without being told.
# --------------------------------------------------------------------------- #

OVERVIEW = """\
# ik — language cheat-sheet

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
- Top level holds: `import`, `target`, `const`, function decls, `isr` decls,
  and `? target == <dev> { ... }` compile-time blocks.
- Functions: `@name($a: u8, $b: u16) -> u16 { ... }`. Call with `@name(1, 2)`.
- Indirect call through a function pointer variable: `@$fp(args)`.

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
Storage space keyword leads a declaration: `ram` | `eeprom` | `flash`.
    ram  mut  $x: u8 = 0          # mutable SRAM scalar
    ram  imut $k: u8 = 5          # immutable
    flash str $msg = "hi"         # string in flash
    ram  ptr u8 $p = &$x          # pointer (the pointer lives in SRAM;
                                  #   the space names where it points)
Pointers: `&x` takes an address, `*p` dereferences.

## Control flow
- `? cond { ... }` / `? cond { ... } : { ... }`  — runtime if / if-else.
- `loop * { ... }`                               — infinite loop.
- `loop A..B -> $i { ... }`                      — range loop, $i from A to B.
- `switch expr { v -> { } ... * -> { } }`        — switch with `*` default.
- `return [expr]`.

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
- Numbers: decimal `123`, hex `0x1F`, fixed-point `1.5`.
- Identifiers may contain `/` and `.` (so module paths like `std/gpio` lex as
  one identifier).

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
- **Mixed-width assignment truncates silently** (assigning a `u16` to a `u8`
  keeps the low byte, no error). Be explicit about widths.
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
- **No top-level variables.** `ram mut` / `ram imut` are statements *inside a
  function*; they are rejected at top level. Share state across functions/ISRs
  by aliasing a fixed SRAM address with `const %NAME: u16 = <addr>` (the idiom
  the IDE examples use), or pass pointers. Top level holds only `target`,
  `import`, `const`, function, and `isr` declarations.
- **Assignment source is on the LEFT.** `$a -> $b` copies `$a` into `$b`.
"""

SIGILS = {
    "$": "variable (e.g. $counter)",
    "@": "function or intrinsic (e.g. @main, @burn)",
    "%": "hardware register alias (e.g. %PORTB)",
    "(none)": "bare identifier: a value-constant, type, or keyword",
}

# Compiler intrinsics — built-ins recognised by the codegen, emitted inline.
INTRINSICS = [
    {"signature": "@nop()", "summary": "Emit one NOP (one wasted cycle)."},
    {"signature": "@sei()", "summary": "Set the global interrupt-enable (I) bit; interrupts can fire."},
    {"signature": "@cli()", "summary": "Clear the global interrupt-enable bit; disable all interrupts."},
    {"signature": "@wdr()", "summary": "Reset (kick) the watchdog timer."},
    {"signature": "@sleep()", "summary": "Enter the sleep mode selected in the sleep-control register."},
    {"signature": "@break()", "summary": "On-chip debug breakpoint; acts as NOP with no debugger attached."},
    {"signature": "@burn($cycles)", "summary": "Calibrated busy-wait of $cycles CPU cycles (unrolled if constant, counted loop if runtime). The primitive std/delay is built on."},
    {"signature": "@swap($reg)", "summary": "SWAP nibbles of a LITERAL register index (0-31)."},
    {"signature": "@movw($rd, $rr)", "summary": "16-bit register-pair move; both args are LITERAL register indices (0-31)."},
    {"signature": "@mul($rd, $rr)", "summary": "Hardware MUL of two LITERAL registers (result in R1:R0). Requires a hardware multiplier (rejected on AVRrc)."},
    {"signature": "@goto($word_addr)", "summary": "Unconditional JMP to an absolute Flash WORD address (never adjusted by a boot origin). Used by bootloaders, e.g. @goto(0)."},
    {"signature": "@spm($spmcsr, $cmd, $zaddr, $word)", "summary": "Timed Store-Program-Memory sequence for flash self-programming. Requires a core with SPM (not AVRrc)."},
    {"signature": "@swtch($old_sp_ptr, $new_sp)", "summary": "Context switch primitive for schedulers: saves r2-r15 + resume addr, stores SP via $old_sp_ptr, loads $new_sp and RETs into it. Must run with interrupts disabled; rejected on AVRrc."},
]

# Reference doc topics (docs/source/reference/<topic>.rst).
REFERENCE_TOPICS = [
    "lexical", "types", "memory", "expressions", "statements",
    "functions", "interrupts", "interrupt-vectors", "intrinsics",
    "conditional-compilation", "grammar",
]

# Tutorial pages (docs/source/tutorial/<page>.rst).
TUTORIAL_PAGES = [
    "index", "installing", "firstprogram", "tour", "stdlib", "interrupts",
]


# --------------------------------------------------------------------------- #
# On-disk access helpers.
# --------------------------------------------------------------------------- #

def root() -> Path:
    return find_ik8b_root()


def read_grammar() -> str:
    return (root() / "EBNF").read_text(encoding="utf-8", errors="replace")


def have_ik8b_sources_for_import(imp: str) -> bool:
    """True if an `import <path>` resolves to a toolchain file (e.g. std/gpio)."""
    try:
        r = root()
    except FileNotFoundError:
        return False
    return (r / f"{imp}.ik").is_file()


def read_vm_reference() -> str:
    """Deep ik8bvm reference (curated), falling back to the VM's own README."""
    f = DATA_DIR / "lang" / "vm_reference.md"
    if f.is_file():
        return f.read_text(encoding="utf-8", errors="replace")
    readme = root() / "tools" / "ik8bvm" / "README.md"
    if readme.is_file():
        return readme.read_text(encoding="utf-8", errors="replace")
    raise FileNotFoundError("VM reference unavailable (no curated doc and no ik8bvm README).")


def read_compiler_internals() -> str:
    """Deep ik8b codegen reference (curated), falling back to codegen/README."""
    f = DATA_DIR / "lang" / "compiler_internals.md"
    if f.is_file():
        return f.read_text(encoding="utf-8", errors="replace")
    readme = root() / "src" / "codegen" / "README.md"
    if readme.is_file():
        return readme.read_text(encoding="utf-8", errors="replace")
    raise FileNotFoundError("Compiler-internals reference unavailable.")


def read_reference(topic: str) -> str:
    p = root() / "docs" / "source" / "reference" / f"{topic}.rst"
    if not p.is_file():
        raise FileNotFoundError(f"No reference topic '{topic}'. Known: {', '.join(REFERENCE_TOPICS)}")
    return rst_to_text(p.read_text(encoding="utf-8", errors="replace"))


def read_tutorial(page: str) -> str:
    p = root() / "docs" / "source" / "tutorial" / f"{page}.rst"
    if not p.is_file():
        raise FileNotFoundError(f"No tutorial page '{page}'. Known: {', '.join(TUTORIAL_PAGES)}")
    return rst_to_text(p.read_text(encoding="utf-8", errors="replace"))


def read_library_doc(module: str) -> str | None:
    name = module.split("/")[-1]
    p = root() / "docs" / "source" / "library" / f"{name}.rst"
    if not p.is_file():
        return None
    return rst_to_text(p.read_text(encoding="utf-8", errors="replace"))


def read_module_source(module: str) -> str | None:
    name = module.split("/")[-1]
    p = root() / "std" / f"{name}.ik"
    if not p.is_file():
        return None
    return _strip_license(p.read_text(encoding="utf-8", errors="replace"))


def list_examples() -> list[str]:
    d = root() / "examples"
    if not d.is_dir():
        return []
    return sorted(p.stem for p in d.glob("*.ik"))


def read_example(name: str) -> str | None:
    name = name.removesuffix(".ik").split("/")[-1]
    p = root() / "examples" / f"{name}.ik"
    if not p.is_file():
        return None
    return p.read_text(encoding="utf-8", errors="replace")


@lru_cache(maxsize=1)
def stdlib_index() -> dict:
    """Load the generated stdlib index; fall back to scanning std/ + docs."""
    f = DATA_DIR / "lang" / "stdlib_index.json"
    if f.is_file():
        try:
            return json.loads(f.read_text(encoding="utf-8"))
        except (json.JSONDecodeError, OSError):
            pass
    return _scan_stdlib()


def _scan_stdlib() -> dict:
    mods = []
    std = root() / "std"
    if std.is_dir():
        for p in sorted(std.glob("*.ik")):
            name = f"std/{p.stem}"
            summary = ""
            for line in p.read_text(encoding="utf-8", errors="replace").splitlines():
                s = line.strip()
                if s.startswith("#") and "Copyright" not in s and "License" not in s and "http" not in s and len(s) > 3:
                    summary = s.lstrip("# ").strip()
                    break
            mods.append({"name": name, "title": p.stem, "summary": summary, "functions": []})
    return {"modules": mods}


# --------------------------------------------------------------------------- #
# Full-text search across docs + std + examples.
# --------------------------------------------------------------------------- #

def search(query: str, max_hits: int = 40) -> list[dict]:
    rx = re.compile(re.escape(query), re.IGNORECASE)
    r = root()
    scopes = [
        ("reference", r / "docs" / "source" / "reference", "*.rst"),
        ("library", r / "docs" / "source" / "library", "*.rst"),
        ("tutorial", r / "docs" / "source" / "tutorial", "*.rst"),
        ("toolchain", r / "docs" / "source" / "toolchain", "*.rst"),
        ("std", r / "std", "*.ik"),
        ("examples", r / "examples", "*.ik"),
    ]
    hits: list[dict] = []
    for scope, d, pat in scopes:
        if not d.is_dir():
            continue
        for f in sorted(d.glob(pat)):
            try:
                lines = f.read_text(encoding="utf-8", errors="replace").splitlines()
            except OSError:
                continue
            for i, line in enumerate(lines, 1):
                if rx.search(line):
                    hits.append({
                        "scope": scope,
                        "file": f.name,
                        "line": i,
                        "text": line.strip()[:200],
                    })
                    if len(hits) >= max_hits:
                        return hits
    return hits


# --------------------------------------------------------------------------- #
# Lightweight reStructuredText -> readable text.
# --------------------------------------------------------------------------- #

_RST_ROLE = re.compile(r":[a-z:]+:`~?([^`<]+?)(?:\s*<[^>]+>)?`")
_RST_INLINE = re.compile(r"``([^`]+)``")
_RST_EMPH = re.compile(r"(?<!\*)\*\*([^*]+)\*\*")


def rst_to_text(src: str) -> str:
    out: list[str] = []
    lines = src.splitlines()
    i = 0
    n = len(lines)
    while i < n:
        line = lines[i]
        stripped = line.strip()

        # Directives.
        if stripped.startswith(".. function::"):
            out.append(stripped[len(".. function::"):].strip())
            i += 1
            continue
        if stripped.startswith(".. code-block::") or stripped.startswith("::"):
            # Capture the indented literal block that follows.
            block = []
            i += 1
            while i < n and (lines[i].strip() == "" or lines[i].startswith((" ", "\t"))):
                block.append(lines[i])
                i += 1
            # Trim leading/trailing blank lines, keep relative indentation.
            while block and block[0].strip() == "":
                block.pop(0)
            while block and block[-1].strip() == "":
                block.pop()
            if block:
                indent = min((len(b) - len(b.lstrip()) for b in block if b.strip()), default=0)
                out.append("")
                for b in block:
                    out.append("    " + b[indent:] if b.strip() else "")
                out.append("")
            continue
        if stripped.startswith(".. ") and stripped.endswith("::"):
            i += 1
            continue
        if stripped.startswith(".. rubric::"):
            out.append(stripped[len(".. rubric::"):].strip())
            i += 1
            continue
        if stripped.startswith((".. toctree::", ".. rst-class::", ".. _", ".. |")):
            i += 1
            # Skip the directive's indented options/content.
            while i < n and (lines[i].strip() == "" or lines[i].startswith((" ", "\t"))):
                i += 1
            continue
        # Section underlines/overlines (=== --- ~~~) — keep the title, drop the rule.
        if stripped and set(stripped) <= set("=-~^\"'#*+`") and len(stripped) >= 3:
            i += 1
            continue

        out.append(_clean_inline(line))
        i += 1

    text = "\n".join(out)
    text = re.sub(r"\n{3,}", "\n\n", text)
    return text.strip() + "\n"


def _clean_inline(line: str) -> str:
    line = _RST_ROLE.sub(r"\1", line)
    line = _RST_INLINE.sub(r"`\1`", line)
    line = _RST_EMPH.sub(r"\1", line)
    return line


def _strip_license(src: str) -> str:
    lines = src.splitlines()
    out = []
    skipping = True
    for line in lines:
        if skipping and (line.strip().startswith("#") or line.strip() == ""):
            if "Copyright" in line or "License" in line or "http" in line or "WITHOUT WARRANTIES" in line \
                    or "you may" in line or "distributed" in line or "See the License" in line \
                    or "limitations" in line or line.strip() in ("#", ""):
                continue
        skipping = False
        out.append(line)
    return "\n".join(out).strip() + "\n"
