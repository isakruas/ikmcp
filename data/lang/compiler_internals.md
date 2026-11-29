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
3. **Lower AST → SSA** (`build_ast.rs`, on `builder.rs`/`function.rs`/
   `types.rs`). Every function is lowered with its parameters as entry-block
   parameters; file-scope variables get fixed SRAM homes (or flash data).
4. **Whole-program mid-end** (`mid.rs::run_program`, cleanup in `opt.rs`) —
   per-function scalar cleanup, bottom-up inlining, then the loop optimizer on
   what remains; functions left without callers are dropped. The pass set
   depends on the optimization level (`-O0`..`-O3`, default `-O2`; §8).
5. **Instruction selection** (`isel.rs`) → machine IR (`mir.rs`) over virtual
   registers, followed by machine-level rewrites (`mopt.rs`).
6. **Register allocation** (`mra.rs`) over machine IR.
7. **Finishing** (`mfin.rs`) — apply the coloring, expand pseudo instructions,
   insert exactly the saves each function needs (prologue/epilogue, ISR frame,
   Y frame), run the machine peephole optimizer (`mpeep.rs`) and lay out
   branches. Runtime routines (division, software multiply, Q8.8 helpers) come
   from `mrt.rs`, emitted once and only when called.
8. **Assemble** (`assembler.rs`) — label resolution, branch relaxation, then
   Intel HEX (`generate_intel_hex`, `generate_intel_hex_at` for a `boot` origin,
   `generate_intel_hex_bytes` for the EEPROM image).

`backend.rs` drives stages 5–7 over the whole program: functions are compiled
callees first, each publishes exactly which registers it overwrites, and
callers keep values in any other register across the call without
save/restore (§4). `pipeline.rs` orchestrates the rest: reset state, validate
interrupt vectors, emit the startup/vector table, lay out SRAM/EEPROM/flash
data, **fold identical functions (ICF)**, append flash data, then validate
hardware-constant aliases and the SRAM budget (≥32 B headroom for the call
stack). `CodeGenerator::listing` holds the assembly listing printed by
`--emit asm`; `CodeGenerator::eeprom_image` holds the initial EEPROM bytes
written to the `.eep` file next to the HEX.

Translation validation: with `IK8B_TV=1` the mid-end runs the program through
the SSA interpreter (`interp.rs`) before optimization and after every pass, and
compares the sequence of hardware-register writes; a difference names the pass
and function that changed behaviour. `IK8B_SKIP=pass,...` disables individual
mid-end passes.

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

`mra.rs` allocates registers on the machine IR. Byte-precise liveness feeds a
**Chaitin–Briggs graph-coloring allocator with conservative coalescing and
affinity-biased selection**.

* An allocation **unit** is a physical register, a physical even-aligned pair,
  or a virtual register (8-bit `Byte` or 16-bit `Word`; a `Word` always gets an
  even-aligned adjacent pair).
* Each unit carries the set of physical registers it may use, derived from the
  instructions that touch it (immediate operations need r16–r31, pointers need
  X/Y/Z, …) and from the physical registers live or clobbered while it is
  alive. Call clobbers, fixed-register instructions and the calling convention
  are all expressed this way.
* **Constants are rematerialized** instead of spilled.
* Locals and spill slots live at a **fixed SRAM address** in a non-reentrant
  function, or at an offset from the **frame pointer Y** in a reentrant one
  (`SlotLoc::Static` / `SlotLoc::Frame` in `isel.rs`).
* `r1` is the zero register on cores that have r0–r15; the reduced `AVRrc` core
  has no r0–r15.

---

## 4. Calling convention / ABI

**Argument registers** (`isel.rs::ARG_REGS`): argument *i* has its low byte in
`r24`, `r22`, `r20`, `r18`, `r16` (a 16-bit/pointer argument also uses the next
register). Cores with r0–r15 use five register arguments, `AVRrc` four. Further
arguments are **pushed on the stack** by the caller in reverse order, high byte
first, and the callee reads them in ascending byte order above the return
address. **Return value:** `r24` / `r24:r25`.

Which registers a call preserves depends on the callee's convention
(`mfin.rs::Conv`):

* **`Main`** (`@main`) — never returns, saves nothing.
* **`Precise`** (the default, whole-program convention) — the function saves
  nothing; every caller knows exactly which registers it overwrites and keeps
  its own values in the others across the call.
* **`Standard`** — for functions that can be re-entered: recursive functions,
  functions whose address is taken (called through `@$fp(...)`), and code
  shared between `@main` and an interrupt. `r2`–`r15` and `Y` are preserved,
  the rest is call-clobbered (`isel.rs::std_clobbers`: r18–r27, r30, r31, the
  scratch register, and r16/r17 where they are an argument slot). A reentrant
  function that owns memory gets a **stack frame addressed through Y**.
* **`Isr`** — preserves every register it touches, plus SREG.

**Direct vs indirect calls.** `@name(...)` is a relative `RCALL`, relaxed to
`CALL` when out of range, and a tail call becomes a jump. `@$fp(...)` and
`@$table[i](...)` move the function pointer to **Z (`r30:r31`)** and emit
**`ICALL`**. Function pointers are 16-bit **word** addresses.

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

**ISR frame**: an ISR uses the `Isr` convention (§4): it saves SREG and every
register its body (including the callees it uses) overwrites, and returns with
**`RETI` (`0x9518`)**. An ISR with no body emits just the label and `RETI`.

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

One line each (from `isel.rs::lower_intrinsic`; register operands are literal numbers):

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
* **`@burn(n)`** — the form is chosen by the **source** operand. A **literal**
  `n` is a cycle count: a cycle-accurate delay (`sbiw/brne` chunks, a
  `dec/brne` byte loop, then `rjmp .+0`/`nop` padding). **Any other operand** is
  an iteration count of a loop of exactly 4 cycles per iteration (16-bit:
  `sbiw/brne` on Z; 8-bit: `dec/brne`), also when the optimizer folds the
  operand to a constant (it is lowered to the internal `@burn_loop` before any
  pass runs). `std/delay` relies on the iteration form.
* **`@swtch(old_sp_ptr, new_sp)`** — cooperative context switch: pushes
  callee-saved `r2..r15`, pushes a resume word-address, stores the current SP
  through Z=`old_sp_ptr`, loads SP from `new_sp`, then `RET` (`0x9508`) into the
  target context (the resume label pops `r2..r15`). Must run with interrupts off;
  rejected on AVRrc.

---

## 8. Optimization passes

Selected with `-O0`..`-O3` (default `-O2`; `mid.rs::OPT_LEVEL`):

* **-O0** — SSA cleanup only (`opt.rs`: constant folding, copy and trivial
  block-parameter propagation, dead-code and unreachable-block removal).
* **-O1** — adds the inliner (functions called once, small functions) and the
  loop optimizer. In `mid.rs`' words: "-O1 runs promotion, rotation,
  induction-variable optimization, narrowing, invariant motion and increment
  sinking (with the inliner, path threading and the scalar cleanup)". The
  passes: `instcombine` (algebraic identities, constant-branch folding,
  narrowing of 16-bit arithmetic whose upper byte is never observed), `gvn`
  (dominator-scoped value numbering), `rotate_loops` (while → guarded
  do-while), `strength_reduce` (induction variables; counted loops become
  `dec`/`brne` down-counters or one-byte counters), `narrow_phis`, `licm`.
* **-O2** — adds constant hoisting and larger threading budgets.
* **-O3** — adds loop unrolling and a larger inliner (favours speed over size).

Machine level, at every level: `mopt.rs` rewrites on virtual registers before
allocation (e.g. a branch on bit 0 of `x` after `x >> 1` becomes a branch on
carry), and `mpeep.rs` runs a peephole optimizer on allocated code whose
rewrites are justified by exact register and flag liveness. `pipeline.rs`
folds functions whose emitted bodies are identical (modulo their own labels).

Every read and write of a file-scope variable, an EEPROM variable or a
hardware register is performed as written (the guarantee C gives a `volatile`
object); the optimizer does not keep such a value in a register across
statements.

---

## 9. Memory spaces & storage

Instruction selection turns address computations into AVR addressing modes
(`X`, `Y`, `Z`, displacement and post-increment forms) and keeps a value in a
register only when a consumer needs one:

* **RAM:** `LD`/`ST` through X/Y/Z, `LDD`/`STD` with displacement, or
  `LDS`/`STS` for a fixed address. **Named hardware registers / `%const`**
  (`hw_read`/`hw_write`) use `IN`/`OUT` (and `SBI`/`CBI` for a single-bit
  read-modify-write) when the address is in the I/O window, else `LDS`/`STS`.
  The I/O window is data `0x20–0x5F` on classic cores, `0x00–0x3F` on
  AVRrc/AVRxt/AVRxm. AVRrc has no `LDD`/`STD`.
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
* `Global { decl: Stmt, line: usize }`: A file-scope variable (`ram`/`flash` declaration outside any function); `decl` is a `Stmt::VarDecl`.

### Statements (`Stmt`)
* `VarDecl { name: String, ty: String, expr: Expr, is_mut: bool }`: Variable declaration (e.g., `ram mut $x: u8 = 10`).
* `Assign { expr: Expr, target: Expr, op: String }`: Assignment with optional compound operator (e.g., `->`, `->+`, `->-`).
* `LoopInfinite { body: Vec<Stmt> }`: Infinite loop block (`loop * { ... }`).
* `LoopRange { start: Expr, end: Expr, var_name: String, body: Vec<Stmt> }`: Half-open range loop (`loop start..end -> $i { ... }`).
* `Conditional { cond: Expr, then_block: Vec<Stmt>, else_block: Option<Vec<Stmt>> }`: Branching conditional (`? condition { ... } : { ... }`).
* `Switch { expr: Expr, cases: Vec<(Expr, Vec<Stmt>)>, default: Option<Vec<Stmt>> }`: Comparative jump table matching case expressions.
* `Return { val: Option<Expr> }`: Return statement.
* `ExprStmt { expr: Expr }`: Expression executed solely for side effects (e.g. a subroutine call).
* `Line(usize)`: Source line of the statement that follows (diagnostics only; emits nothing).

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
7. **Pointer arithmetic is element-scaled.** `ptr + n` advances `n` **elements** of the pointee type: on a `ptr ram u16`, `$p + 1` is two bytes further. This matches array indexing (`$a[i]`). (Releases before the new backend scaled pointer arithmetic in bytes; code written for them, e.g. `*($p + ($k * 2))` to walk `u16` words, now skips every other element.)
8. **`@burn` form follows the source operand.** A literal is a cycle count; anything else is an iteration count of a 4-cycle loop, even when it folds to a constant (§7).
9. **Optimization removes effect-free loops.** A `loop *` whose body has no observable effect (no store to a file-scope variable, hardware register, EEPROM or call with effects) becomes a self-jump (`rjmp .`); with interrupts disabled the simulator treats that as a halt.
