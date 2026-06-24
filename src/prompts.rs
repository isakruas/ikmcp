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

use crate::paths::Paths;
use crate::protocol::Server;

const VERIFY: &str = "Always finish by VERIFYING with the real toolchain — never hand back unverified ik. Use ik_check/ik_compile for code and ide_run_tests for tests.";

fn arg(name: &str, description: &str, required: bool) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "description": description,
        "required": required
    })
}

pub fn register(s: &mut Server) {
    s.register_prompt(
        "ik_new_project",
        "Scaffold a new ik program from a plain-language goal: pick the target, write idiomatic ik, and verify it compiles and simulates.",
        vec![
            arg("goal", "What the program should do.", true),
            arg("target", "Target device (e.g. atmega328p). Omit to choose one.", false),
            arg("peripherals", "Peripherals involved (gpio, uart, spi, i2c/twi, adc, pwm, timer).", false),
        ],
        prompt_new_project,
    );

    s.register_prompt(
        "ik_write_tests",
        "Write a tests/*.rhai bench for an ik program and run it headless for a real PASS/FAIL verdict.",
        vec![
            arg("program", "The ik program: inline source or a path.", true),
            arg("behaviors", "What to assert (e.g. 'PB5 toggles', 'echoes UART').", false),
        ],
        prompt_write_tests,
    );

    s.register_prompt(
        "ik_model_device",
        "Author a devices/*.rhai virtual peripheral so a program can be tested against a part you don't have on the bench.",
        vec![
            arg("part", "The peripheral to model (e.g. 'SSD1306 OLED', 'a push button on PD2').", true),
            arg("bus", "Bus: none | uart | spi | i2c.", false),
        ],
        prompt_model_device,
    );

    s.register_prompt(
        "ik_port_target",
        "Port an ik program to a different AVR target, adjusting register addresses and guarding device-specific code.",
        vec![
            arg("program", "The ik program: inline source or a path.", true),
            arg("to_target", "The device to port to (e.g. atmega32a).", true),
        ],
        prompt_port_target,
    );

    s.register_prompt(
        "ik_debug",
        "Diagnose and fix an ik compile or simulation failure using the real compiler and the language reference.",
        vec![
            arg("program", "The failing ik program: inline source or a path.", true),
            arg("error", "The error or wrong behaviour you saw, if any.", false),
        ],
        prompt_debug,
    );

    s.register_prompt(
        "ik_review",
        "Review an ik program or project for correctness, idiom, and resource use.",
        vec![
            arg("program", "The ik program or project: inline source, a file, or a directory path.", true),
        ],
        prompt_review,
    );
}

fn prompt_new_project(_paths: &Paths, args: serde_json::Value) -> Result<serde_json::Value, String> {
    let goal = args.get("goal").and_then(|x| x.as_str()).unwrap_or("(describe the program)");
    let target = args.get("target").and_then(|x| x.as_str());
    let periph = args.get("peripherals").and_then(|x| x.as_str());
    
    let mut steps = Vec::new();
    steps.push(format!("Build a new ik program. Goal: {}.", goal));
    steps.push(String::new());
    steps.push("Work this way:".to_string());
    steps.push("1. Call `ik_overview` first — note the sigils ($ @ %), that assignment flows LEFT->RIGHT (`value -> target`), and that the entry point is `@main`.".to_string());
    
    if let Some(t) = target {
        steps.push(format!("2. Target is `{}`. Confirm its memory with `ik_device_info`.", t));
    } else {
        steps.push("2. Choose a target with `ik_devices` and confirm it with `ik_device_info`; put it in a single `target <device>` line.".to_string());
    }
    if let Some(p) = periph {
        steps.push(format!("3. For {}: read the relevant module(s) with `ik_stdlib_module` and `import std/<module>`. Peripheral modules resolve registers per target.", p));
    } else {
        steps.push("3. If you need a peripheral, find the module with `ik_stdlib_list` and read its API with `ik_stdlib_module` before using it.".to_string());
    }
    steps.push("4. Write the program. For exact delays use `@burn`; prefer `std/delay` for time-based waits.".to_string());
    steps.push("5. Compile with `ik_compile`. Fix every diagnostic. Then `ik_simulate` to sanity-check behaviour (remember: startup zeroes SRAM first, so step generously before observing).".to_string());
    steps.push(String::new());
    steps.push(VERIFY.to_string());

    Ok(serde_json::json!({
        "description": "Scaffold a new ik program from a plain-language goal.",
        "messages": [{
            "role": "user",
            "content": { "type": "text", "text": steps.join("\n") }
        }]
    }))
}

fn prompt_write_tests(_paths: &Paths, args: serde_json::Value) -> Result<serde_json::Value, String> {
    let program = args.get("program").and_then(|x| x.as_str()).unwrap_or("(the program under test)");
    let behaviors = args.get("behaviors").and_then(|x| x.as_str()).unwrap_or("its observable behaviour");
    
    let mut steps = Vec::new();
    steps.push(format!("Write a test bench for this ik program and prove it works.\nProgram: {}", program));
    steps.push(format!("Assert: {}", behaviors));
    steps.push(String::new());
    steps.push("Work this way:".to_string());
    steps.push("1. Call `ide_test_api` for the Bench API (build/load, step, drive/observe every peripheral, and the check/check_eq/check_contains assertions). `ide_test_template` is a start.".to_string());
    steps.push("2. Write `tests/*.rhai`. Drive inputs (set_pin/set_adc/uart_send), step the core, assert outputs.".to_string());
    steps.push("   GOTCHA: program startup zeroes all SRAM (~thousands of instructions) BEFORE @main runs — step generously (tens of thousands) or use step_until_uart(...) before asserting.".to_string());
    steps.push("3. If a serial peripheral is involved, attach a model with `load_device(...)` (see `ide_devices`) or author one (see the ik_model_device skill).".to_string());
    steps.push("4. Run `ide_run_tests` (inline program+test, or a workspace). Iterate until it is green.".to_string());
    steps.push(String::new());
    steps.push("Report the real PASS/FAIL counts from ide_run_tests, not a guess.".to_string());

    Ok(serde_json::json!({
        "description": "Write a tests/*.rhai bench for an ik program.",
        "messages": [{
            "role": "user",
            "content": { "type": "text", "text": steps.join("\n") }
        }]
    }))
}

fn prompt_model_device(_paths: &Paths, args: serde_json::Value) -> Result<serde_json::Value, String> {
    let part = args.get("part").and_then(|x| x.as_str()).unwrap_or("(the peripheral)");
    let bus = args.get("bus").and_then(|x| x.as_str());
    let bus_line = bus.map_or("Pick the bus (none/uart/spi/i2c) that matches the real part.".to_string(),
                            |b| format!("It is a {} device.", b));
                            
    let mut steps = Vec::new();
    steps.push(format!("Model a virtual peripheral as a devices/*.rhai script: {}. {}", part, bus_line));
    steps.push(String::new());
    steps.push("Work this way:".to_string());
    steps.push("1. Call `ide_device_api` for the contract: meta() (bus, pins, view, optional framebuffer), init() state in `this`, and the handlers (pin_set, spi_transfer, i2c_*, uart_tx/poll, tick, on_view).".to_string());
    steps.push("2. Read a CLOSE shipped model with `ide_device_script` (browse them via `ide_devices`) — e.g. an I2C device, an SPI display, or a button — and adapt it. `ide_device_template` is a bare start.".to_string());
    steps.push("3. Implement only the handlers the part needs. Bus handlers run synchronously inside the driving instruction, so request/response protocols are exact; device-driven microsecond pin timing (single-wire sensors) cannot be modeled.".to_string());
    steps.push("4. Validate it: write a small program + a tests/*.rhai that attaches the device with `load_device(...)` and asserts the interaction, then run `ide_run_tests`.".to_string());
    steps.push(String::new());
    steps.push(VERIFY.to_string());

    Ok(serde_json::json!({
        "description": "Author a devices/*.rhai virtual peripheral.",
        "messages": [{
            "role": "user",
            "content": { "type": "text", "text": steps.join("\n") }
        }]
    }))
}

fn prompt_port_target(_paths: &Paths, args: serde_json::Value) -> Result<serde_json::Value, String> {
    let program = args.get("program").and_then(|x| x.as_str()).unwrap_or("(the program)");
    let to = args.get("to_target").and_then(|x| x.as_str()).unwrap_or("(the new device)");
    
    let mut steps = Vec::new();
    steps.push(format!("Port this ik program to `{}`.\nProgram: {}", to, program));
    steps.push(String::new());
    steps.push("Work this way:".to_string());
    steps.push("1. Call `ik_project_analyze` to see the current target, the register aliases (`const %REG`), and where they live. Confirm the new device with `ik_device_info`.".to_string());
    steps.push("2. Read `ik_reference` topic `conditional-compilation`: there is exactly ONE effective target; declare it once in the entry file (imports inherit it). Use `? target == <dev> { ... }` blocks to give per-device register addresses; non-matching blocks are dropped at compile time.".to_string());
    steps.push(format!("3. Change the `target` line to `{}` and fix every device-specific register address. Find the correct addresses (stdlib peripheral modules already do this per target — prefer them).", to));
    steps.push("4. Compile for the new target with `ik_compile` and simulate with `ik_simulate`.".to_string());
    steps.push(String::new());
    steps.push(VERIFY.to_string());

    Ok(serde_json::json!({
        "description": "Port an ik program to a different AVR target.",
        "messages": [{
            "role": "user",
            "content": { "type": "text", "text": steps.join("\n") }
        }]
    }))
}

fn prompt_debug(_paths: &Paths, args: serde_json::Value) -> Result<serde_json::Value, String> {
    let program = args.get("program").and_then(|x| x.as_str()).unwrap_or("(the failing program)");
    let error = args.get("error").and_then(|x| x.as_str());
    let err_line = error.map_or("Reproduce the failure first.".to_string(), |e| format!("Observed: {}", e));
    
    let mut steps = Vec::new();
    steps.push(format!("Debug this ik program.\nProgram: {}\n{}", program, err_line));
    steps.push(String::new());
    steps.push("Work this way:".to_string());
    steps.push("1. Reproduce with `ik_check` (fast) or `ik_compile`; read the exact diagnostics. For a runtime issue, `ik_simulate` with a step `limit`, `--peek`/trace, and check the register/SREG dump.".to_string());
    steps.push("2. Look up the construct in `ik_reference` / `ik_search`. Common traps: assignment is `value -> target` (source on the LEFT); `%REG` must be a declared register const; intrinsics like @mul/@movw/@swap take LITERAL register indices; @mul/@swtch are rejected on AVRrc.".to_string());
    steps.push("3. For codegen/ABI questions (how args/returns are passed, ISR context save, fixed-point), consult `ik_compiler_reference`; for instruction/peripheral behaviour, `ik_vm_reference`. NOTE: the simulator's SPI/TWI/UART status reads always return 'ready', which can mask a hang that would occur on real silicon.".to_string());
    steps.push("4. Apply the smallest fix and re-run the same check until it is clean.".to_string());
    steps.push(String::new());
    steps.push(VERIFY.to_string());

    Ok(serde_json::json!({
        "description": "Diagnose and fix an ik compile or simulation failure.",
        "messages": [{
            "role": "user",
            "content": { "type": "text", "text": steps.join("\n") }
        }]
    }))
}

fn prompt_review(_paths: &Paths, args: serde_json::Value) -> Result<serde_json::Value, String> {
    let program = args.get("program").and_then(|x| x.as_str()).unwrap_or("(the program/project)");
    
    let mut steps = Vec::new();
    steps.push(format!("Review this ik code.\nTarget: {}", program));
    steps.push(String::new());
    steps.push("Work this way:".to_string());
    steps.push("1. For a multi-file project, run `ik_project_analyze` (with include_diagnostics) for the import graph, the effective target, the @main entry, and cross-file problems (no/duplicate target, missing @main, unresolved imports).".to_string());
    steps.push("2. Compile with `ik_compile --report` to get the SRAM usage; flag anything that won't fit the target's memory (cross-check `ik_device_info`).".to_string());
    steps.push("3. Check idiom against `ik_overview` and the reference: correct assignment direction, registers declared as `const %REG`, peripheral access via stdlib where possible, ISRs as `isr` decls, device-specific code guarded by `? target ==`.".to_string());
    steps.push("4. Where behaviour matters, back the review with `ik_simulate` or a quick `ide_run_tests` bench rather than asserting from reading alone.".to_string());
    steps.push(String::new());
    steps.push("Give concrete, file/line-anchored findings, each with a fix.".to_string());

    Ok(serde_json::json!({
        "description": "Review an ik program or project for correctness, idiom, and resource use.",
        "messages": [{
            "role": "user",
            "content": { "type": "text", "text": steps.join("\n") }
        }]
    }))
}
