# ik8b compiler internals

Deep reference for the ik8b AVR-8 backend: how `.ik` source becomes Intel HEX,
what `--emit ir` shows, the calling convention, register usage, and how the
notable constructs lower. Facts here are read from `src/codegen/*.rs`. Use this
to reason about generated AVR code.

---

## 1. Pipeline

`.ik` source flows through these stages (modules in parentheses):

1. **Lex** (`src/lexer.rs`) → tokens. Errors: `Lexical Error: …`.
2. **Parse** (`src/parser.rs`) → AST (`ASTNode`). The mandatory top-level
   `target <device>` selects the device; the parser exposes `active_target` and
   an optional `boot_origin`. Errors: `Syntax Error: …`.
3. **Lower AST → SSA** (`src/codegen/build_ast.rs`, building on
   `builder.rs`/`function.rs`/`types.rs`). Only functions reachable from `@main`
   plus all ISR bodies are lowered (`pipeline::reachable_functions`); `--emit ir`
   lowers everything when there is no `@main`.
4. **Optimize SSA** (`opt.rs`) — per-function constant folding, copy/trivial-phi
   propagation, dead-code elimination, run to a fixpoint.
5. **Register allocation** (`regalloc.rs` + `coloring.rs` + `spill.rs`) —
   graph-coloring with spill.
6. **AVR instruction selection / emit** (`emit_avr.rs`, helpers in `emitter.rs`)
   → a stream of symbolic `Pass1Inst` per function.
7. **Assemble** (`assembler.rs`) — peephole, label resolution, branch
   relaxation, then Intel HEX (`generate_intel_hex`).

`pipeline.rs` orchestrates: reset state, validate interrupt vectors, emit the
startup/vector table, compute the reachable set, lower + optimize each function,
lay out SRAM/EEPROM/flash strings, emit every reachable function (plus ISRs),
**fold identical functions (ICF)**, emit the fixed-point runtime if used, append
flash data, then validate hardware-constant aliases and check the SRAM budget
(needs ≥32 B headroom for the call stack). `main.rs` writes the HEX and can
hand it straight to the embedded ik8bvm simulator (`run`/`--simulate`).

The model lives in `model.rs`: `TargetCore` (`Generic`, `AVRe`, `AVRePlus`,
`AVRrc`, `AVRxm`, `AVRxt`), `Pass1Inst` (the symbolic instruction enum), and
`CodeGenerator` (backend state, including `warnings`).

---

## 2. The IR (`--emit ir`)

`ik_compile … --emit ir` (or `ik8b build f.ik --emit ir`) prints the optimized
SSA, one function at a time (`print.rs`). It is a dense-arena SSA in the
Cranelift/MLIR style: **block parameters instead of phi nodes** (a branch
supplies one argument per successor block parameter), so loop-carried values
appear as block parameters on the loop header.

Reading it:

* `vN` is an SSA value, `bbN` a basic block, `ssN` a stack slot.
* Types: `u8/u16/i8/i16`, `bool`, `void`, fixed-point `q4.4`/`q8.8`, and
  `ptr<Ram|Flash|Eeprom>`. 16-bit values occupy register pairs later.
* The function header is `fn NAME() -> RET {` (the printer always prints `()`;
  parameters appear as the entry block's block-params).

```
fn @s() -> u16 {
  ss0 = stack_slot 2 ; acc
bb0(v0: u16):              ; entry params = ABI arguments ($n)
  v1: u16 = iconst 0
  jump bb1(v1, v2)         ; pass loop-carried values to the header
bb1(v3: u16, v4: u16):     ; loop header phis (block params)
  v5: bool = icmp.Lt v4, v0
  branch v5, bb2(), bb3()
bb2:
  v6: u16 = Add v3, v4
  ...
  return v3
}
```

Instruction forms the printer emits: `iconst K`; `<UnOp> v` (`Neg`/`Bnot`/
`LogicalNot`); `<BinOp> a, b` (`Add Sub Mul Div Rem And Or Xor Shl Shr`);
`icmp.<Cond> a, b` (`Eq Ne Lt Le Gt Ge`, signedness from operand type);
`<CastOp> v` (`Trunc`/`Zext`/`Sext`); `load.<Space> addr` /
`store.<Space> addr, val`; `stack_addr ssN`; `load_slot ssN` /
`store_slot ssN, v` (spill forms); `symbol_addr NAME` (global / `$str:`/`$fstr:`
literal / function); `hw_read REG` / `hw_write REG, v` (named `%REG` hardware
access); `call NAME(args)` / `call_indirect vPtr(args)`; and the terminators
`jump bb(args)`, `branch vCond, bb(args), bb(args)`, `return [v]`.

---

## 3. Register allocation

`regalloc.rs` bridges SSA to the coloring engine; `coloring.rs` is a
target-independent **Chaitin–Briggs optimistic graph coloring** with
**Briggs-style conservative move coalescing** and Chaitin cost/degree spill
selection; `spill.rs` does the spill rewrite.

* One interference node per SSA value, **width 1** (8-bit) or **width 2** (a
  16-bit register pair). A width-2 node must be **even-aligned** (`c` even,
  `c` and `c+1` both in its class) — the allocator reasons at byte granularity.
* **Move coalescing** destructs out-of-SSA: each block parameter is copy-related
  to the value each predecessor passes for it; coalescing deletes the copy.
* **Allocatable pool** (`emit_avr.rs`, `ALLOC_POOL`): `r2–r15, r18–r25`. On the
  reduced core (`ALLOC_POOL_RC`): `r18–r28`.
* **Reserved (never allocated):** `r0`/`r1` (`r1` is the zero register),
  `r16`/`r17` (`SCR_LO`/`SCR_HI` immediate/store scratch and the 5th-arg slot),
  and `r26–r31` = X (`r26:r27`), Y (`r28:r29`), Z (`r30:r31`) addressing/mul/div
  scratch.
* **Call constraint:** any value live across a call is constrained to the
  callee-saved class (`CALLEE_SAVED` = `r2–r15`; `CALLEE_SAVED_RC` = `r26,r27,r28`)
  so the call's caller-saved clobber cannot destroy it.
* **Div/Rem constraint:** the quotient materializes in the dividend's register,
  so the result is forced to a different register from the divisor.

**Spilling** (`spill.rs`, "spill everywhere"): each uncolorable value gets a
fresh RAM stack slot — store right after its def, reload into a short-lived value
before each use (via `load_slot`/`store_slot`). The reloads color trivially, so
re-running allocation converges. Spill slots are created in sorted order for
reproducible layout. Spilled entry parameters keep their parameter (to receive
the ABI register) and are stored to their slot at function entry.

---

## 4. Calling convention / ABI

Uniform for `u8/i8/u16/i16/ptr` — only width differs. **Argument _i_ occupies
`r(24 − 2·i)`** as its low byte (a 16-bit/ptr arg also uses `+1`):

| Arg | 8-bit reg | 16-bit pair |
| :-- | :-- | :-- |
| 0 | r24 | r24:r25 |
| 1 | r22 | r22:r23 |
| 2 | r20 | r20:r21 |
| 3 | r18 | r18:r19 |
| 4 | r16 | r16:r17 (the reserved scratch pair) |

This matches avr-gcc's r25-descending scheme but is truncated. The descending
pairs stop at an `abi_floor` of **16** (normal) / **18** (AVRrc); args below the
floor are **stack-passed**: the caller pushes them in reverse (high byte first)
above the return address, and the callee reads them ascending with `LD Rd, Z+`
after pointing Z above the frame. The caller drops them post-call by popping the
pushed bytes into a junk register.

* **Return value:** `r24` (low) / `r24:r25` for 16-bit/ptr.
* **Callee-saved** (preserved across calls, pushed in the prologue only if the
  function uses them): `r2–r15` (`r26,r27,r28` on AVRrc). `@main` skips all
  callee-saved push/pop.
* **Caller-saved / scratch:** `r18–r25` plus `r0`, `r1`, `r16`, `r17`, X/Y/Z.
* **No frame pointer.** Y (`r28:r29`) is plain scratch. Locals, arrays, and spill
  slots get **fixed absolute SRAM addresses** at compile time and are addressed
  by absolute address (LDS/STS), not `Y+q`. The hardware SP is used only for call
  return addresses and stack-passed args/spills — it is **not** decremented to
  carve a frame.
* **Prologue (non-RC):** `CLR R1` (`EOR r1,r1`, keeps the `r1 == 0` invariant)
  then `PUSH` each used callee-saved register. **Epilogue:** `POP` them in
  reverse, then `RET` (`0x9508`).
* **Zero register:** `r1 == 0` on classic cores; relied on by codegen. AVRrc has
  no `r1` and skips the clear.

**Direct vs indirect calls.** `@name(...)` lowers to a symbolic `RCallL`
(relative `RCALL`), relaxed to `CALL` if out of range, and tail-call-optimized
to `RJMP` when immediately followed by `RET`. `@$fp(...)` loads the
function-pointer value into **Z (`r30:r31`)** (`movw_or_pair(30, …)`) then emits
**`ICALL` (`0x9509`)**. Function pointers are 16-bit **word** addresses.

---

## 5. Interrupts / ISR codegen

`isr <vector> { }` lowers to a function `__isr_<vector>`.
`collect_interrupt_bindings` maps the vector name (or numeric index) for the
device via `vectors.rs::device_vectors` (index 0 = reset, then sources in
datasheet order). Binding **RESET (0)** or a **duplicate vector** is an
`Interrupt Error`.

**Vector table** (`emit_startup`): slot 0 jumps to `__start`; every other slot
jumps to its bound `__isr_<vector>` or to `__default_isr` (a bare `RETI`,
`0x9518`). Each slot is an `RJMP` (1 word) on AVRrc or parts with ≤8 KB flash,
else a fixed 2-word `JMP` (`JmpAbsL`, never relaxed so the stride stays fixed).
`__start` does SP init (`LDI`/`OUT SPL`,`SPH`), zeroes SRAM (leaving `r1 == 0`),
`RCALL @main`, then `0xFFFF` (halt).

**ISR prologue** (non-RC, when the ISR has real work):

```
PUSH R0          ; 0x920F
IN   R0, SREG    ; 0xB60F  (SREG = I/O 0x3F)
PUSH R0          ; 0x920F  (saved SREG)
PUSH R1          ; 0x921F
CLR  R1          ; 0x2411
; then PUSH each saved reg ascending
```

The saved set is every register the allocator used (pairs counted as both bytes)
**plus the fixed scratch set `[16,17,26,27,28,29,30,31]`**. **Epilogue:** pop the
saved set in reverse, then `POP R1; POP R0 → OUT SREG,R0; POP R0`, then **`RETI`
(`0x9518`)**. On AVRrc, SREG is staged through R16 instead of r0/r1. A **trivial
ISR with no body** saves nothing and emits just the label + `RETI`.

---

## 6. Fixed-point (r8 = Q4.4, r16 = Q8.8)

`r8` is `Int{W8, signed, frac:4}` (Q4.4); `r16` is `Int{W16, signed, frac:8}`
(Q8.8). A fractional literal lowers to `iconst round(v · 2^frac)`.

* **Add / sub:** plain integer add/sub on the raw scaled values — no correction.
* **Mul / div correction applies only when _both_ operands are fixed-point.**
  Mixing a fixed-point value with a plain integer (`$q88 * 2`) is plain integer
  arithmetic on the raw value.
  * **r8 `*`:** widen to i16, `prod = lw*rw`, `result = prod >> 4` (arithmetic),
    truncate to W8. **r8 `/`:** `(lw << 4) / rw`, truncate to W8.
  * **r16 `*` / `/`:** call the runtime routines `@__fmul16` / `@__fdiv16`.
* **`@__fmul16`** (Q8.8, signed): ABI a=`r24:r25`, b=`r22:r23`, result
  `r24:r25`. Four `MUL`s build a 16×16→32 product; the **middle bytes are taken
  as the result (= `>>8`, ÷256)**, with sign fix-up. Needs a hardware multiplier.
* **`@__fdiv16`** (Q8.8, signed): `(a<<8)/b` via a 24-iteration restoring-division
  loop, with sign fix-up.

The runtime routines are emitted only if some function calls them
(`fixed_point_runtime()`); rejected on AVRrc, and `@__fmul16` rejected without a
hardware multiplier (`Memory Error`).

---

## 7. Intrinsics lowering

One line each (from `emit_intrinsic_call`; register operands are literal numbers):

* **`@nop`** → `0x0000`; **`@cli`** → `0x94F8`; **`@sei`** → `0x9478`;
  **`@sleep`** → `0x9588`; **`@wdr`** → `0x95A8`; **`@break`** → `0x9598`.
* **`@swap(reg)`** → `SWAP` (`0x9402 | reg<<4`).
* **`@movw(rd,rr)`** → `MOVW` (or two `MOV`s) via `movw_or_pair`.
* **`@mul(rd,rr)`** → `MUL rd,rr` (`0x9C00 | …`); result lands in `r1:r0` as on
  hardware; requires a hardware multiplier.
* **`@goto(word_addr)`** → 2-word absolute `JMP` to a literal word address (not
  boot-origin-adjusted).
* **`@spm(spmcsr, cmd, zaddr, word)`** → polls SPMCSR bit0 (SPMEN), writes `cmd`,
  then `SPM` (`0x95E8`); saves/restores r18,r19,r0,r1,r30,r31. Rejects
  `spmcsr == 0` (NVMCTRL parts) and non-SPM cores.
* **`@burn(n)`** — **constant** `n`: a cycle-accurate delay (`sbiw/brne` chunks,
  a `dec/brne` byte loop, then `rjmp .+0`/`nop` padding for the ≤6-cycle
  remainder); **runtime** (register) `n`: a decrement-to-zero loop on the value.
* **`@swtch(old_sp_ptr, new_sp)`** — cooperative context switch: pushes
  callee-saved `r2..r15`, pushes a resume word-address, stores the current SP
  through Z=`old_sp_ptr`, loads SP from `new_sp`, then `RET` (`0x9508`) into the
  target context (the resume label pops `r2..r15`). Must run with interrupts off;
  rejected on AVRrc.

---

## 8. Optimization passes

**SSA mid-end** (`opt.rs`), per function, to a fixpoint (≤32 rounds): constant
folding (`Add Sub Mul Div Rem And Or Xor Shl Shr`, unary, `icmp`, with
result-type wrapping via `fit`), copy/trivial-phi propagation (a block parameter
whose incoming args are all identical collapses to that value), and dead-code
elimination with block-parameter cleanup (the function is rebuilt in
reverse-postorder keeping only reachable blocks, side-effecting/needed
instructions, and live block parameters; dropped parameters lose their matching
predecessor args). Loads/stores/calls/hw-reads have side effects and are never
DCE'd.

**Symbolic-stream peephole** (`assembler.rs`, to a fixpoint): redundant `RJMP`
to the next label (except `__start`); `STS;LDS` / `OUT;IN` / `STD;LDD` to the
same address+register collapsed (to a `MOV` if registers differ); tail-call
`RCALL;RET` → `RJMP`; `MOV Rd,Rd` removed; dead double-`LDI` to the same
register removed. Plus **identical-code folding** in `pipeline.rs`: functions
whose emitted bodies are byte-identical (modulo their own labels) are merged and
callers redirected.

---

## 9. Memory spaces & storage

Pointer loads/stores route through **Z (`r30:r31`)** (`emit_load`/`emit_store`):

* **RAM:** `LD Rd,Z` (`0x8000`) / `ST Z,Rr` (`0x8200`), `LD Z+`/`ST Z+` for the
  low byte of a pair; stored values pass through `r16(:r17)` first. **Named
  hardware registers / `%const`** (`hw_read`/`hw_write`) instead use `IN`/`OUT`
  when the address is in the I/O window, else `LDS`/`STS` (2-word). I/O window is
  data `0x20–0x5F` on classic cores (`IN`/`OUT` after `−0x20`), `0x00–0x3F` on
  AVRrc/AVRxt/AVRxm. AVRrc has no `LDS`/`STS`, so higher addresses go through Z.
* **Flash** (read-only): `LPM Rd,Z` (`0x9004`), `LPM Z+`/`LPM Z` for a pair.
  Flash pointers/string handles use the **byte address = word_addr·2**
  (`FlashAddr16` doubles it; `FnAddr16` keeps the word address for ICALL/RET).
  Storing through a flash pointer is a hard error; flash access is unavailable on
  AVRrc.
* **EEPROM** (classic `EECR`/`EEDR`/`EEAR` at data `0x1C–0x22`): wait `EEWE`
  clear, set `EEARL`/`EEARH` from Z, then read (`SBI EERE; IN EEDR`) or write
  (`OUT EEDR; SBI EEMWE; SBI EEWE`). 16-bit values bump Z with `ADIW` between
  bytes. EEPROM is rejected on AVRxt/AVRxm/AVRrc (`Memory Error`).
* **`ptr` / `str`:** both are 16-bit addresses (`IrType::Ptr`) tagged with their
  space; `str` is a `ptr` to NUL-terminated data. RAM string literals (`$str:`)
  are placed in SRAM and initialized by `@main` at startup (via `STS`); flash
  strings (`$fstr:`) are emitted as `DataWord`s after all code (two bytes/word,
  little-endian, NUL-terminated) behind a label resolved by the LPM byte address.

---

## 10. Errors

Diagnostics are prefixed by phase, so an agent can classify them by prefix:

* `Lexical Error: …` (lexer), `Syntax Error: …` (parser).
* `Device Error: …` — missing/unknown `target`, or a bad `boot` address.
* `Compilation Error: …` — backend lowering/emit failure (the generic wrapper).
* `Interrupt Error: …` — unknown vector name, ISR bound to RESET, duplicate
  vector.
* `Memory Error: …` — program exceeds usable flash, static data exceeds SRAM,
  EEPROM data over capacity, too little stack headroom (<32 B), hardware-constant
  aliasing compiler SRAM, or an unsupported feature for the core (fixed-point on
  AVRrc, fixed-point multiply without a hardware multiplier, EEPROM on
  AVRxt/AVRxm/AVRrc, `@spm` on NVMCTRL/non-SPM parts).
* `Assembly Error: …` — label resolution / branch relaxation (e.g.
  `unresolved label '…'`).
* `IR Error: …` — `--emit ir` lowering failure. `CLI Error: …` — bad CLI options.

Non-fatal `Warning: …` lines (e.g. implicit narrowing) are collected in
`CodeGenerator.warnings` and printed to stderr; the compile still succeeds.

---

## 11. AST Structure (Abstract Syntax Tree)

The parser (`parser.rs`) outputs an AST consisting of top-level declarations (`ASTNode`), sequential statements (`Stmt`), and value expressions (`Expr`):

### Top-level Declarations (`ASTNode`)
* `Const { name: String, ty: String, value: i32 }`: A constant register or value declaration (e.g., `const %PORTB: u16 = 0x25`).
* `Func { name: String, params: Vec<(String, String)>, ret_ty: String, body: Vec<Stmt> }`: Subroutine declaration with parameters, return type, and body.
* `Isr { vector: String, body: Vec<Stmt> }`: Interrupt service routine bound to a device vector.

### Statements (`Stmt`)
* `VarDecl { name: String, ty: String, expr: Expr, is_mut: bool }`: Variable declaration (e.g., `ram mut $x: u8 = 10`).
* `Assign { expr: Expr, target: Expr, op: String }`: Assignment with optional compound operator (e.g., `->`, `->+`, `->-`).
* `LoopInfinite { body: Vec<Stmt> }`: Infinite loop block (`loop * { ... }`).
* `LoopRange { start: Expr, end: Expr, var_name: String, body: Vec<Stmt> }`: Half-open range loop (`loop start..end -> $i { ... }`).
* `Conditional { cond: Expr, then_block: Vec<Stmt>, else_block: Option<Vec<Stmt>> }`: Branching conditional (`? condition { ... } : { ... }`).
* `Switch { expr: Expr, cases: Vec<(Expr, Vec<Stmt>)>, default: Option<Vec<Stmt>> }`: Comparative jump table matching case expressions.
* `Return { val: Option<Expr> }`: Return statement.
* `ExprStmt { expr: Expr }`: Expression executed solely for side effects (e.g. a subroutine call).

### Expressions (`Expr`)
* `Literal(i32)`: Integer literal.
* `FloatLiteral(f64)`: Fractional literal (scaled to fixed-point integer in the backend).
* `StringLit(String)`: String literal (lowered to NUL-terminated byte data).
* `AddrOf(Box<Expr>)`: Address-of operand (prefix `&`).
* `Deref(Box<Expr>)`: Pointer dereference (prefix `*`).
* `VarRef(String)`: Variable or constant reference.
* `BinOp { left: Box<Expr>, op: String, right: Box<Expr> }`: Binary operation (e.g., `+`, `==`, `&&`).
* `UnaryOp { op: String, expr: Box<Expr> }`: Unary operation (e.g., `!`, `~`, `-`).
* `Call { name: String, args: Vec<Expr> }`: Call expression.

---

## 12. Deep Compiler Gotchas

These gotchas are extracted directly from the compiler's source:

1. **Semicolon Rejection:** Semicolons (`;`) are strictly forbidden by the lexer. A semicolon causes a `Lexical Error: Unexpected character ';'` immediately. Statements are separated solely by newlines.
2. **Binary Literal Illusion (`0b`):** The lexer only parses base-10 decimals or base-16 hexadecimals (`0x`). If you write a binary literal like `0b1010`, the lexer splits it into the number `0` (the prefix) and the identifier `b1010`. In assignment position, this parses as two separate statements: `0` (for the assignment) and `b1010` (as a standalone expression statement). This causes a `Semantic Error: undefined constant 'b1010'`. Always use hex or decimal values instead.
3. **Address-of Restrictions (`&`):**
   - You cannot take the address of an intrinsic function (e.g., `&@nop` yields a `Semantic Error: cannot take address of intrinsic function '@nop'`).
   - You cannot take the address of a register alias or constant (e.g., `&%PORTB` yields a `Semantic Error: cannot take address of '%PORTB'; constants and hardware registers have no data address`).
4. **Hardware Register Overlap Conflict:** When allocating hardware constants (e.g. `const %PORTB: u16 = 0x25`), their addresses are checked against the compiler's static SRAM variable space (`sram_start` to `sram_free_ptr`). Overlapping them causes a `Memory Error: Hardware conflict`.
5. **Call Stack Headroom Guard:** The compiler requires at least 32 bytes of SRAM headroom for the call stack (`const MIN_STACK_BYTES: u32 = 32`). If static SRAM variables (`ram mut/imut` or global variables) consume too much memory, leaving less than 32 bytes of headroom, a `Memory Error: static SRAM data leaves under 32 B for the call stack` is thrown.
6. **Identical Code Folding (ICF):** Reachable functions with byte-identical compile streams are folded into a single function. If you rely on function pointers having distinct addresses, be aware that identical functions share the same entry address.
7. **Pointer Arithmetic Is Byte-Scaled (not element-scaled):** `ptr + n` advances `n` **bytes**, regardless of the pointee type — the pointer type is erased and the add is plain integer arithmetic (`join_ty` in `build_ast.rs` collapses `ptr + int` to `u16 + u16`). This differs from C and from ik8b's own **array indexing**, where `arr[i]` *does* multiply `i` by the element size (`array_elem_addr`). So to walk a `ptr ram u16` word by word you must write `*($p + ($k * 2))`, not `*($p + $k)` — the latter reads overlapping 16-bit words that slide 1 byte per step, duplicating every byte after the first. The dereference width still follows the pointee type (a `u16` pointer always loads 2 bytes), so the bug is silent: it corrupts data, not types. (This caused a flash byte-doubling bug in the SPM page-write loop of `std/bootloader.ik`.)
```
