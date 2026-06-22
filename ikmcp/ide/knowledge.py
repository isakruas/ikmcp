"""IDE domain knowledge: the ikide test framework and virtual-device runtime.

Sourced from the vendored ikide checkout (its README, ``assets/devices`` and
``assets/examples``) plus the extracted JSON in ``data/ide/``. Everything here
is IDE-specific — authoring ``tests/*.rhai`` benches and ``devices/*.rhai``
peripheral models. Pure language concerns live in ``ikmcp.lang``.
"""

from __future__ import annotations

import json
from functools import lru_cache
from pathlib import Path

from ..paths import DATA_DIR, find_ikide_root, have_ide

__all__ = [
    "have_ide", "IDE_OVERVIEW", "test_api", "device_api", "device_catalog",
    "list_device_scripts", "read_device_script", "list_examples", "read_example",
    "search_ide", "TEST_TEMPLATE", "DEVICE_TEMPLATE",
]

IDE_OVERVIEW = """\
# ikide — building a complete project (program + tests + virtual devices)

The ikide IDE turns one ik program into a full bench: compile it, run it on the
simulated AVR core, wire virtual peripherals to its pins, and assert on its
behaviour — all without hardware. Three authoring surfaces work together:

## 1. The program — `*.ik`
Your firmware, written in ik (see the language tools: ik_overview, ik_compile,
ik_simulate). Everything else drives or observes THIS program.

## 2. Tests — `tests/*.rhai`
Rhai scripts that drive the simulated core and assert on it. Put them in a
`tests/` folder at the workspace root. Each file runs against a fresh, isolated
bench. Run from the GUI (Run -> Run Tests) or headless:

    ikide test                 # run ./tests/*.rhai
    ikide test path/to/project # a specific workspace
    ikide test --mcu atmega32  # device for load_hex tests (default atmega328p)

A test has full control of the core through the **Bench API** — every peripheral
is controllable from both sides (what the program reads, and what it writes):
`build("p.ik")` / `load_hex(...)` / `load_device(...)`, `step(n)`,
`uart_send/uart_text`, `set_pin/pin/peek/poke`, `set_adc`, `spi_mosi`,
`twi_data`, `irq(vec)`, and asserts `check`, `check_eq`, `check_contains`.
Use the `ide_test_api` tool for the full list, and `ide_test_template` to start.

```rhai
// tests/blinky.rhai
build("blinky.ik");
step(100000);
check("PB0 driven high", pin(0x25, 0));   // 0x25 = PORTB on atmega328p
```

## 3. Virtual devices / peripherals — `devices/*.rhai`
When the part you need isn't built in, model it as a Rhai device script: a
`meta()` (bus none/uart/spi/i2c, pins, on-card view, optional framebuffer),
optional `init()` state in `this`, and behaviour handlers (`pin_set`,
`spi_transfer`, `i2c_*`, `uart_tx`/`uart_poll`, `tick`, `on_view`). Drop it in a
`devices/` folder; it appears in the board catalog and is attachable from tests
via `load_device("name" or "path.rhai")`. The IDE ships 19 models (LED, SSD1306,
MPU6050, MAX7219, ST7789, ...). Use `ide_device_api` for the contract,
`ide_devices` to list the shipped models, `ide_device_script` to read one, and
`ide_device_template` to start a new one.

Bus handlers run synchronously inside the driving instruction, so request/response
protocols (SPI/I2C/UART) are exact. Device-driven pin transitions with
microsecond timing (single-wire sensor handshakes) cannot be modeled.

## Gotchas (verified against ikide)
Tests and devices are written in **Rhai, not ik** — a different language
(`let`, `for x in 0..n`, `#{ ... }` maps, `||` closures, `;` statements).

Test bench (`tests/*.rhai`):
- **`peek` / `pin` / `set_pin` / `clear_pin` / `poke` take DATA-space addresses,
  not I/O addresses.** On the atmega328p: PINB=0x23, DDRB=0x24, PORTB=0x25,
  PINC=0x26, PORTC=0x28 (the I/O address 0x05 is the CPU register R5, not PORTB).
- **Program startup zeroes all SRAM before `@main`** (~4 instructions/byte;
  thousands on a 2 KB part). Asserting after `step(2000)` sees nothing — step
  generously (tens of thousands) or `step_until_uart(...)` first.
- **The simulator models no pull-ups / electrical pin state.** An input pin
  (PINx) reads what you write to it (default 0), NOT what the program's PORTx
  pull-up implies. Present an idle (high) input with `set_pin(<PINx>, bit, true)`
  and a press with `clear_pin(...)` — inject via the PIN register, not PORT/DDR.
- **A test file with no `check()` is vacuously green** (zero checks, never
  fails). Always assert something.
- **Drain-on-read:** `spi_mosi()`, `twi_data()`, `uart_recv()` consume what they
  return; `uart_text()` is the full accumulated output.

Devices (`devices/*.rhai`):
- **`default` is a reserved word** — the terminal default key must be quoted:
  `pins: #{ cs: #{ "default": "PB2" } }` (or use the string shorthand
  `cs: "PB2"`). Unquoted `default:` is a runtime error and the device won't load.
- **Bus handlers** (`spi_transfer`, `i2c_*`, `uart_tx`) run synchronously inside
  the driving instruction, so request/response protocols are exact; device-driven
  outputs (`this.drive`, `uart_poll`, `tick`) are serviced once per frame, so
  microsecond device-driven pin timing (single-wire sensors) cannot be modeled.
- A handler runtime error aborts just that call (logged), not the whole simulation.

## Typical flow for an agent building an application
1. Write the ik program; verify with `ik_compile` / `ik_simulate`.
2. Write `tests/*.rhai` asserting the behaviour; if a peripheral is involved,
   `load_device` a shipped model or author a `devices/*.rhai` for it.
3. Run `ide_run_tests` to get the real PASS/FAIL verdict.
"""

# A starter test bench.
TEST_TEMPLATE = """\
// tests/example.rhai — a starting bench. Each tests/*.rhai runs in isolation.
// Compile and load the program (target comes from its own `target` directive).
build("main.ik");

// Advance the simulated core. NOTE: program startup first zeroes all of SRAM
// (~4 instructions per byte, so thousands of instructions on a 2 KB part)
// BEFORE @main runs. Step generously (tens of thousands) or use
// step_until_uart(...) so @main's effects have actually happened before you assert.
step(200000);

// Observe and assert. 0x25 = PORTB on the atmega328p; bit 5 is the Uno LED.
check("PB5 is driven high", pin(0x25, 5));

// Drive an input, then react to output:
//   set_adc(0, 512);            // ADC channel 0
//   uart_send("ping\\n");        // feed the UART RX
//   step_until_uart("pong", 1000000);
//   check_contains("reply", uart_text(), "pong");
"""

# A starter virtual device.
DEVICE_TEMPLATE = """\
// devices/example.rhai — a minimal I2C device that ACKs and echoes.
// Drop this in a `devices/` folder; press the refresh button to load it.

fn meta() {
    #{
        name: "Example I2C Echo",
        bus: "i2c",            // none | uart | spi | i2c
        address: 0x42,         // 7-bit address this device ACKs
        pins: #{
            led: #{ },          // watch: observe an MCU output (notified via pin_set)
        },
        view: [
            #{ kind: "led", pin: "led", color: 0x00FF00 },
        ],
    }
}

fn init() { #{ last: 0 } }     // state persists in `this`

fn i2c_address(addr, read) { addr == 0x42 }   // ACK our address
fn i2c_write(byte)  { this.last = byte; true } // store; true = ACK
fn i2c_read(last)   { this.last }              // return last byte on master read
fn pin_set(name, level) { }                    // a watched pin changed (0/1)
"""


# --------------------------------------------------------------------------- #
# Extracted JSON references (with light fallbacks).
# --------------------------------------------------------------------------- #

def _load_json(name: str) -> dict:
    f = DATA_DIR / "ide" / name
    if f.is_file():
        try:
            return json.loads(f.read_text(encoding="utf-8"))
        except (json.JSONDecodeError, OSError):
            pass
    return {}


@lru_cache(maxsize=1)
def test_api() -> dict:
    return _load_json("test_api.json")


@lru_cache(maxsize=1)
def device_api() -> dict:
    return _load_json("device_api.json")


@lru_cache(maxsize=1)
def device_catalog() -> dict:
    cat = _load_json("device_catalog.json")
    if cat.get("devices"):
        return cat
    # Fallback: scan the shipped scripts if the index is missing.
    return {"devices": [{"file": p.name, "name": p.stem} for p in _device_dir_scripts()]}


# --------------------------------------------------------------------------- #
# Live access to the ikide checkout.
# --------------------------------------------------------------------------- #

def _ide() -> Path:
    root = find_ikide_root()
    if root is None:
        raise FileNotFoundError(
            "ikide not found. Initialise the submodule (`git submodule update "
            "--init --recursive`) or set IKIDE_ROOT. IDE tools need the ikide checkout."
        )
    return root


def _device_dir_scripts() -> list[Path]:
    root = find_ikide_root()
    if root is None:
        return []
    d = root / "assets" / "devices"
    return sorted(d.glob("*.rhai")) if d.is_dir() else []


def list_device_scripts() -> list[str]:
    return [p.stem for p in _device_dir_scripts()]


def read_device_script(name: str) -> str:
    name = name.removesuffix(".rhai").split("/")[-1]
    p = _ide() / "assets" / "devices" / f"{name}.rhai"
    if not p.is_file():
        raise FileNotFoundError(f"unknown device '{name}'. Available: {', '.join(list_device_scripts())}")
    return p.read_text(encoding="utf-8", errors="replace")


def list_examples() -> list[dict]:
    root = find_ikide_root()
    if root is None:
        return []
    base = root / "assets" / "examples"
    if not base.is_dir():
        return []
    out = []
    for d in sorted(p for p in base.iterdir() if p.is_dir()):
        info = {}
        info_f = d / "info.json"
        if info_f.is_file():
            try:
                info = json.loads(info_f.read_text(encoding="utf-8"))
            except (json.JSONDecodeError, OSError):
                info = {}
        out.append({
            "name": d.name,
            "title": info.get("title", d.name),
            "description": info.get("description", ""),
            "has_tests": (d / "tests").is_dir(),
            "has_devices": (d / "devices").is_dir(),
        })
    return out


def read_example(name: str) -> dict:
    name = name.split("/")[-1]
    d = _ide() / "assets" / "examples" / name
    if not d.is_dir():
        avail = ", ".join(e["name"] for e in list_examples())
        raise FileNotFoundError(f"unknown example '{name}'. Available: {avail}")
    out: dict = {"name": name, "files": {}}
    for f in sorted(d.rglob("*")):
        if f.is_file() and f.suffix in (".ik", ".rhai", ".json", ".md") and f.stat().st_size < 60_000:
            out["files"][str(f.relative_to(d))] = f.read_text(encoding="utf-8", errors="replace")
    return out


def search_ide(query: str, max_hits: int = 40) -> list[dict]:
    import re
    rx = re.compile(re.escape(query), re.IGNORECASE)
    root = find_ikide_root()
    if root is None:
        return []
    scopes = [
        ("device", root / "assets" / "devices", "*.rhai"),
        ("device-doc", root / "assets" / "devices", "README.md"),
        ("example", root / "assets" / "examples", "**/*.ik"),
        ("example-test", root / "assets" / "examples", "**/*.rhai"),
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
                    hits.append({"scope": scope, "file": f.name, "line": i, "text": line.strip()[:200]})
                    if len(hits) >= max_hits:
                        return hits
    return hits
