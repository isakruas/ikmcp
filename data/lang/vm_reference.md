# ik8bvm — AVR-8 simulator reference

`ik8bvm` is the software emulator of the 8-bit AVR CPU core used by the ik8b
toolchain. It decodes and executes AVR-8 machine code from Intel `.hex` files,
models the register file, status flags, instruction cycle counts, and a small
set of peripherals. This document is a condensed but complete reference for
agents reasoning about how compiled code runs.

Sources: `tools/ik8bvm/README.md` (primary), confirmed against
`src/{core,decode,devices,hw,disasm}.rs`.

---

## 1. Core classes

`AvrCoreClass` (`src/devices.rs`) selects per-core encoding/timing behaviour:

| Variant | Class | Notes |
| :--- | :--- | :--- |
| `RC` | AVRrc (reduced) | 1-word `LDS`/`STS`; generally no hardware multiply, no `SPM`. |
| `E`  | AVRe (classic)  | No hardware multiply on the base classic parts. |
| `EP` | AVRe+           | Classic + hardware multiply (`MUL` family). |
| `XT` | AVRxt (megaAVR-0/tinyAVR-1) | VPORTs/GPIO in low data space `[0x00,0x40)` (`lowio`). |
| `XM` | AVRxm (XMEGA)   | Atomic RMW (`XCH`/`LAS`/`LAC`/`LAT`), `DES`, NVM controller. |
| `Unknown` | fallback    | Generic decode. |

The decode path differs by class in a few places; the most important is the
**1-word `LDS`/`STS` on AVRrc** versus the **2-word forms** everywhere else, so
simulating with the wrong core mis-decodes correct code. Each device preset in
`AVR_DEVICE_TABLE` pins `name`, `core`, `flash_bytes`, `sram_bytes`,
`eeprom_bytes`, `sram_start`, and `ram_end`.

---

## 2. Register file, PC, SP, extended pointers

* **GP registers:** 32 × 8-bit, `R0`–`R31` (`vm.r[0..32]`). The X/Y/Z pointer
  pairs are `R26:R27` (X), `R28:R29` (Y), `R30:R31` (Z).
* **PC:** byte address into flash, held as `u32`; instructions are 16-bit words
  so the PC is always even. On parts with more than 128 KB of flash the PC is
  22 bits wide and `CALL`/`RCALL`/`ICALL`/`EICALL` push (and `RET`/`RETI` pop)
  3-byte return addresses; other parts use 2 bytes.
* **SP:** 16-bit, initialised to the top of SRAM (`ram_end`). Push
  post-decrements; pop pre-increments.
* **SREG:** 8 flag bits (`vm.sreg`).
* **Extended addressing registers:** `RAMPX`, `RAMPY`, `RAMPZ`, `RAMPD`, `EIND`
  (`vm.rampx/rampy/rampz/rampd/eind`). `RAMPZ` extends `ELPM`; `EIND` extends
  `EICALL`/`EIJMP`; `RAMPX`/`RAMPY`/`RAMPZ`/`RAMPD` extend the data-space
  accesses that use them on parts with more than 64 KB of data space.
* **Erased memories:** flash and EEPROM read `0xFF` where nothing was loaded.

---

## 3. Status register (SREG)

```
Bit:   7   6   5   4   3   2   1   0
Flag:  I   T   H   S   V   N   Z   C
```

* **I** – global interrupt enable
* **T** – bit copy storage (`BST`/`BLD`)
* **H** – half-carry
* **S** – sign, `N ⊕ V`
* **V** – two's-complement overflow
* **N** – negative
* **Z** – zero
* **C** – carry

The SREG semantics of every flag-affecting ALU instruction are validated against
the AVR Instruction Set Manual's boolean formulas by an **exhaustive conformance
suite** (`tests/conformance.rs`) across the full operand space.

---

## 4. Data memory map

All data access (everything except program flash) goes through
`read_data` / `write_data` over one unified address space. Boundaries are
preset-dependent:

| Address range | Size | Description |
| :--- | :--- | :--- |
| `0x0000 – 0x001F` | 32 B | Register file (R0–R31) |
| `0x0020 – RAMSTART-1` | device-dependent | I/O register space |
| `RAMSTART – RAMEND` | device-dependent | Internal SRAM |

* `IN`/`OUT` and the unified data map both reach the I/O window.
* For AVRxt/AVRxm, the low data space `[0x00,0x40)` is a separate `lowio` backing
  store where VPORTs/GPIO sit below the CPU registers.
* I/O space outside the modeled peripheral registers is a plain byte array.
* SPI/TWI/UART **status reads return their "ready" bits set**, so simple polling
  loops make progress without an attached device.

EEPROM is reachable from emulated code through the classic `EECR`/`EEDR`/`EEAR`
registers and the modern (XMEGA / megaAVR-0) NVM controller; programming-cycle
timing is modeled (`eeprom_write_cycles_left`, `eempe_timer`).

---

## 5. Implemented instruction set

### Arithmetic and logic
`ADD`/`ADC`, `ADIW` (R24/26/28/30), `SUB`/`SBC`, `SUBI`/`SBCI`, `SBIW`,
`AND`/`ANDI`, `OR`/`ORI`, `EOR`, `COM`, `NEG`, `INC`/`DEC`,
`MUL`/`MULS`/`MULSU` (8×8: unsigned / signed / signed·unsigned),
`FMUL`/`FMULS`/`FMULSU` (fractional multiply variants).

### Branch, jump, call
`RJMP`/`IJMP`/`EIJMP`, `JMP` (absolute 22-bit), `RCALL`/`ICALL`/`EICALL`,
`CALL` (absolute 22-bit), `RET`/`RETI`, `CP`/`CPC`/`CPI`, `CPSE`,
`SBRC`/`SBRS`, `SBIC`/`SBIS`,
`BRBS`/`BRBC` (covers `BREQ`, `BRNE`, `BRCS`, … all SREG-bit branches).

### Data transfer
`MOV`/`MOVW`, `LDI` (R16–R31), `LD`/`ST` (via X/Y/Z, with post-inc / pre-dec),
`LDD`/`STD` (displacement, `Y+q` / `Z+q`), `LDS`/`STS` (direct 16-bit address),
`LPM`/`ELPM` (program memory via Z, extended via RAMPZ), `SPM` (store to program
memory), `IN`/`OUT`, `PUSH`/`POP`,
`XCH`/`LAS`/`LAC`/`LAT` (XMEGA atomic read-modify-write on (Z)).

### Bit / bit-test
`LSR`/`ROR`/`ASR`, `SWAP`, `SBI`/`CBI`, `BST`/`BLD`,
`BSET`/`BCLR` (covers `SEC`/`CLC`, `SEI`/`CLI`, `SET`/`CLT`, …).

### MCU control
`NOP`; `SLEEP`, `WDR`, `BREAK` are accepted and advance the PC but have **no
architectural side effects** (no sleep modes, no watchdog; `BREAK` does not
halt); `DES` is **fully implemented** (one DES round on R0–R7 with key R8–R15;
the H flag selects encrypt/decrypt).

An unknown/illegal opcode for the selected core halts the core and sets
`vm.unknown_opcode` (CLI exit code `2`).

---

## 6. Peripherals & interrupts modeled

Register addresses, vectors, enable bits, and trigger pins are taken **per
device** from the toolchain's own data (std register maps + Microchip ATDF
pinouts), via `hw.rs` (`TimerHw`, `PeriphIrqs`, `ExtIrq`, `PcIntGroup`,
`AdcHw`).

**Auto-raised from peripheral events (no host intervention required):**

* **Timer0 / Timer1** — count at their prescaler and raise overflow and
  output-compare A/B interrupts (`timers`, `timer_accs`).
* **USART-RX** — fires when the host has fed bytes to `uart_rx`; RXC reads set
  while non-empty, reading the data register pops the next byte.
* **ADC-complete** — a conversion latches the selected channel's 10-bit value
  (`adc_inputs`, 0..1023) into ADCH:ADCL and raises the interrupt.
* **SPI-STC**, **TWI** completion.
* **External INT0 / INT1** and **pin-change (PCINT)** — fire from watched-pin
  level/edge changes (`ext_irqs`/`ext_prev`, `pc_ints`/`pcint_prev`).

Every source is gated by its enable bit **and** the global I flag, exactly as on
the part. `SEI`/`CLI`/`RETI` manage the I flag; delivery is **priority-dispatched
lowest-vector-first**. As on silicon, after `SEI` (when I was clear) and after
`RETI` one more instruction executes before a pending interrupt is served. A
self-loop (`RJMP .-2`) with interrupts enabled is
treated as an idle wait, not a halt.

**Manual injection (pending-vector queue):** `--irq <V>`, `--irq-at <V:STEP>`,
`--irq-every <V:N>` (and `vm.raise_interrupt(v)` in the library) queue any other
vector. `irq_pending` is a `[bool; 256]` set.

---

## 7. Cycle modeling

`vm.step()` decodes one instruction, executes it, and advances `vm.cycles` by
that instruction's cycle cost. Costs follow the AVR Instruction Set Manual and
vary by core class (e.g. branches taken vs not taken, 2-cycle `LD`/`ST`,
multi-cycle `CALL`/`RET`, `LPM`). The device's real core class drives the
per-core timing, so an image compiled for a given part is timed as on that part.
`Instructions` (count) and `Cycles` are reported separately at exit.

---

## 8. Limitations (what is NOT modeled)

1. **Partial peripherals.** EEPROM, Timer0/Timer1 (overflow + compare A/B), ADC
   conversion, and the SPI/TWI/UART data paths are modeled. **Not** modeled:
   Timer input-capture / COMPC, analog comparator, watchdog timer; I/O space
   outside the modeled registers is a plain byte array.
2. **Interrupts not yet auto-raised:** INT2–7, UART UDRE / TX-complete, timer
   input-capture, analog-comparator, EE-ready / SPM-ready, watchdog. Use the
   `--irq*` queue for these.
3. **`SLEEP`, `WDR`, `BREAK`** advance the PC but have no architectural side
   effects. `DES` is fully implemented.

---

## 9. CLI quick reference

```
ik8bvm run <file.hex> --mcu <device> [options]
ik8bvm devices            # list device presets
ik8bvm version | help
ik8bvm <file.hex> [opts]  # shorthand for `run`
```

| Option | Effect |
| :--- | :--- |
| `--mcu <device>` | Device preset (core class + memory layout). |
| `--trace`, `-t` | Print each instruction (with disassembly) as it executes. |
| `--limit <N>`, `-n <N>` | Stop after N instructions (default: run to halt). |
| `--dump`, `-d` | Dump the register file and SREG at exit. |
| `--peek <ADDR>` / `--peek-len <N>` | Read N data-space bytes at ADDR at exit. |
| `--eeprom <file.eep>` | Preload the EEPROM from an Intel HEX image. |
| `--write-trace` | Print every SRAM write (address, value, PC) as it happens. |
| `--state-trace` | Print the architectural state after every instruction. |
| `--irq <V>` | Queue interrupt vector index V (repeatable; 1..255). |
| `--irq-at <V:STEP>` | Queue V when the executed-instruction count reaches STEP. |
| `--irq-every <V:N>` | Queue V every N executed instructions. |

Exit code is `0` on normal completion, `2` if the core halted on an
unknown/illegal opcode. The same simulation vocabulary is shared by `ik8b run`
and `ik8b sim`.
```
