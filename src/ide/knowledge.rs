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
use crate::paths::Paths;

pub const IDE_OVERVIEW: &str = r#"# ikide — building a complete project (program + tests + virtual devices)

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
"#;

pub const TEST_TEMPLATE: &str = r#"// tests/example.rhai — a starting bench. Each tests/*.rhai runs in isolation.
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
//   uart_send("ping\n");        // feed the UART RX
//   step_until_uart("pong", 1000000);
//   check_contains("reply", uart_text(), "pong");
"#;

pub const DEVICE_TEMPLATE: &str = r#"// devices/example.rhai — a minimal I2C device that ACKs and echoes.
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
"#;

pub fn list_ide_examples(paths: &Paths) -> Result<Vec<serde_json::Value>, String> {
    let r = paths.ikide_root.as_ref().ok_or("ikide root not found")?;
    let base = r.join("assets").join("examples");
    let mut list = Vec::new();
    if base.is_dir() {
        if let Ok(entries) = std::fs::read_dir(base) {
            let mut paths: Vec<_> = entries.filter_map(|x| x.ok().map(|e| e.path())).collect();
            paths.sort();
            for p in paths {
                if p.is_dir() {
                    let mut info = serde_json::json!({});
                    let info_f = p.join("info.json");
                    if info_f.is_file() {
                        if let Ok(c) = std::fs::read_to_string(info_f) {
                            info = serde_json::from_str(&c).unwrap_or_else(|_| serde_json::json!({}));
                        }
                    }
                    let folder_name = p.file_name().unwrap().to_string_lossy().into_owned();
                    list.push(serde_json::json!({
                        "name": folder_name.clone(),
                        "title": info.get("title").and_then(|t| t.as_str()).unwrap_or(&folder_name),
                        "description": info.get("description").and_then(|d| d.as_str()).unwrap_or(""),
                        "has_tests": p.join("tests").is_dir(),
                        "has_devices": p.join("devices").is_dir()
                    }));
                }
            }
        }
    }
    Ok(list)
}

pub fn search_ide(ikide_root: &Path, query: &str, max_hits: usize) -> Vec<serde_json::Value> {
    let mut hits = Vec::new();
    let query_lower = query.to_lowercase();
    let devices_dir = ikide_root.join("assets").join("devices");
    let examples_dir = ikide_root.join("assets").join("examples");
    
    if devices_dir.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&devices_dir) {
            let mut paths: Vec<_> = entries.filter_map(|e| e.ok().map(|x| x.path())).collect();
            paths.sort();
            for path in paths {
                let file_name = path.file_name().unwrap().to_string_lossy().into_owned();
                let is_rhai = path.extension().map_or(false, |ext| ext == "rhai");
                let is_readme = file_name == "README.md";
                if !is_rhai && !is_readme {
                    continue;
                }
                let scope = if is_rhai { "device" } else { "device-doc" };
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
    }
    
    if examples_dir.is_dir() {
        for entry in walkdir::WalkDir::new(&examples_dir).sort_by_file_name() {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };
            let path = entry.path();
            if path.is_file() {
                let file_name = path.file_name().unwrap().to_string_lossy().into_owned();
                let is_ik = path.extension().map_or(false, |ext| ext == "ik");
                let is_rhai = path.extension().map_or(false, |ext| ext == "rhai");
                if !is_ik && !is_rhai {
                    continue;
                }
                let scope = if is_ik { "example" } else { "example-test" };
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
    }
    
    hits
}
