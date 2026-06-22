"""MCP prompts — reusable, guided workflows ("skills") for building ik projects.

Prompts are the MCP primitive a host surfaces as user-invokable slash-commands.
Each one expands into a directive playbook that orchestrates ikmcp's own tools
(``ik_*`` / ``ide_*``) and bakes in the gotchas an agent gets wrong unaided
(assignment direction, target inheritance, SRAM-init stepping, ABI). They span
both domains, so they live at the top level rather than under lang/ or ide/.
"""

from __future__ import annotations

from .protocol import Server

_VERIFY = ("Always finish by VERIFYING with the real toolchain — never hand back "
           "unverified ik. Use ik_check/ik_compile for code and ide_run_tests for tests.")


def _arg(name: str, description: str, required: bool = False) -> dict:
    return {"name": name, "description": description, "required": required}


def register(s: Server) -> None:

    @s.prompt("ik_new_project",
              "Scaffold a new ik program from a plain-language goal: pick the target, "
              "write idiomatic ik, and verify it compiles and simulates.",
              [_arg("goal", "What the program should do.", True),
               _arg("target", "Target device (e.g. atmega328p). Omit to choose one."),
               _arg("peripherals", "Peripherals involved (gpio, uart, spi, i2c/twi, adc, pwm, timer).")])
    def _new_project(a):
        goal = a.get("goal", "(describe the program)")
        target = a.get("target")
        periph = a.get("peripherals")
        steps = [
            f"Build a new ik program. Goal: {goal}.",
            "",
            "Work this way:",
            "1. Call `ik_overview` first — note the sigils ($ @ %), that assignment flows "
            "LEFT->RIGHT (`value -> target`), and that the entry point is `@main`.",
        ]
        if target:
            steps.append(f"2. Target is `{target}`. Confirm its memory with `ik_device_info`.")
        else:
            steps.append("2. Choose a target with `ik_devices` and confirm it with `ik_device_info`; "
                         "put it in a single `target <device>` line.")
        if periph:
            steps.append(f"3. For {periph}: read the relevant module(s) with `ik_stdlib_module` and "
                         "`import std/<module>`. Peripheral modules resolve registers per target.")
        else:
            steps.append("3. If you need a peripheral, find the module with `ik_stdlib_list` and read "
                         "its API with `ik_stdlib_module` before using it.")
        steps += [
            "4. Write the program. For exact delays use `@burn`; prefer `std/delay` for time-based waits.",
            "5. Compile with `ik_compile`. Fix every diagnostic. Then `ik_simulate` to sanity-check "
            "behaviour (remember: startup zeroes SRAM first, so step generously before observing).",
            "",
            _VERIFY,
        ]
        return "\n".join(steps)

    @s.prompt("ik_write_tests",
              "Write a tests/*.rhai bench for an ik program and run it headless for a real "
              "PASS/FAIL verdict.",
              [_arg("program", "The ik program: inline source or a path.", True),
               _arg("behaviors", "What to assert (e.g. 'PB5 toggles', 'echoes UART').")])
    def _write_tests(a):
        program = a.get("program", "(the program under test)")
        behaviors = a.get("behaviors", "its observable behaviour")
        return "\n".join([
            f"Write a test bench for this ik program and prove it works.\nProgram: {program}",
            f"Assert: {behaviors}",
            "",
            "Work this way:",
            "1. Call `ide_test_api` for the Bench API (build/load, step, drive/observe every "
            "peripheral, and the check/check_eq/check_contains assertions). `ide_test_template` is a start.",
            "2. Write `tests/*.rhai`. Drive inputs (set_pin/set_adc/uart_send), step the core, assert outputs.",
            "   GOTCHA: program startup zeroes all SRAM (~thousands of instructions) BEFORE @main runs — "
            "step generously (tens of thousands) or use step_until_uart(...) before asserting.",
            "3. If a serial peripheral is involved, attach a model with `load_device(...)` "
            "(see `ide_devices`) or author one (see the ik_model_device skill).",
            "4. Run `ide_run_tests` (inline program+test, or a workspace). Iterate until it is green.",
            "",
            "Report the real PASS/FAIL counts from ide_run_tests, not a guess.",
        ])

    @s.prompt("ik_model_device",
              "Author a devices/*.rhai virtual peripheral so a program can be tested against a "
              "part you don't have on the bench.",
              [_arg("part", "The peripheral to model (e.g. 'SSD1306 OLED', 'a push button on PD2').", True),
               _arg("bus", "Bus: none | uart | spi | i2c.")])
    def _model_device(a):
        part = a.get("part", "(the peripheral)")
        bus = a.get("bus")
        bus_line = (f"It is a {bus} device." if bus else
                    "Pick the bus (none/uart/spi/i2c) that matches the real part.")
        return "\n".join([
            f"Model a virtual peripheral as a devices/*.rhai script: {part}. {bus_line}",
            "",
            "Work this way:",
            "1. Call `ide_device_api` for the contract: meta() (bus, pins, view, optional framebuffer), "
            "init() state in `this`, and the handlers (pin_set, spi_transfer, i2c_*, uart_tx/poll, tick, on_view).",
            "2. Read a CLOSE shipped model with `ide_device_script` (browse them via `ide_devices`) — "
            "e.g. an I2C device, an SPI display, or a button — and adapt it. `ide_device_template` is a bare start.",
            "3. Implement only the handlers the part needs. Bus handlers run synchronously inside the "
            "driving instruction, so request/response protocols are exact; device-driven microsecond pin "
            "timing (single-wire sensors) cannot be modeled.",
            "4. Validate it: write a small program + a tests/*.rhai that attaches the device with "
            "`load_device(...)` and asserts the interaction, then run `ide_run_tests`.",
            "",
            _VERIFY,
        ])

    @s.prompt("ik_port_target",
              "Port an ik program to a different AVR target, adjusting register addresses and "
              "guarding device-specific code.",
              [_arg("program", "The ik program: inline source or a path.", True),
               _arg("to_target", "The device to port to (e.g. atmega32a).", True)])
    def _port_target(a):
        program = a.get("program", "(the program)")
        to = a.get("to_target", "(the new device)")
        return "\n".join([
            f"Port this ik program to `{to}`.\nProgram: {program}",
            "",
            "Work this way:",
            "1. Call `ik_project_analyze` to see the current target, the register aliases (`const %REG`), "
            "and where they live. Confirm the new device with `ik_device_info`.",
            "2. Read `ik_reference` topic `conditional-compilation`: there is exactly ONE effective target; "
            "declare it once in the entry file (imports inherit it). Use `? target == <dev> { ... }` blocks "
            "to give per-device register addresses; non-matching blocks are dropped at compile time.",
            f"3. Change the `target` line to `{to}` and fix every device-specific register address. Find the "
            "correct addresses (stdlib peripheral modules already do this per target — prefer them).",
            "4. Compile for the new target with `ik_compile` and simulate with `ik_simulate`.",
            "",
            _VERIFY,
        ])

    @s.prompt("ik_debug",
              "Diagnose and fix an ik compile or simulation failure using the real compiler and the "
              "language reference.",
              [_arg("program", "The failing ik program: inline source or a path.", True),
               _arg("error", "The error or wrong behaviour you saw, if any.")])
    def _debug(a):
        program = a.get("program", "(the failing program)")
        error = a.get("error")
        err_line = f"Observed: {error}" if error else "Reproduce the failure first."
        return "\n".join([
            f"Debug this ik program.\nProgram: {program}\n{err_line}",
            "",
            "Work this way:",
            "1. Reproduce with `ik_check` (fast) or `ik_compile`; read the exact diagnostics. For a runtime "
            "issue, `ik_simulate` with a step `limit`, `--peek`/trace, and check the register/SREG dump.",
            "2. Look up the construct in `ik_reference` / `ik_search`. Common traps: assignment is "
            "`value -> target` (source on the LEFT); `%REG` must be a declared register const; intrinsics like "
            "@mul/@movw/@swap take LITERAL register indices; @mul/@swtch are rejected on AVRrc.",
            "3. For codegen/ABI questions (how args/returns are passed, ISR context save, fixed-point), "
            "consult `ik_compiler_reference`; for instruction/peripheral behaviour, `ik_vm_reference`. "
            "NOTE: the simulator's SPI/TWI/UART status reads always return 'ready', which can mask a hang "
            "that would occur on real silicon.",
            "4. Apply the smallest fix and re-run the same check until it is clean.",
            "",
            _VERIFY,
        ])

    @s.prompt("ik_review",
              "Review an ik program or project for correctness, idiom, and resource use.",
              [_arg("program", "The ik program or project: inline source, a file, or a directory path.", True)])
    def _review(a):
        program = a.get("program", "(the program/project)")
        return "\n".join([
            f"Review this ik code.\nTarget: {program}",
            "",
            "Work this way:",
            "1. For a multi-file project, run `ik_project_analyze` (with include_diagnostics) for the import "
            "graph, the effective target, the @main entry, and cross-file problems (no/duplicate target, "
            "missing @main, unresolved imports).",
            "2. Compile with `ik_compile --report` to get the SRAM usage; flag anything that won't fit the "
            "target's memory (cross-check `ik_device_info`).",
            "3. Check idiom against `ik_overview` and the reference: correct assignment direction, registers "
            "declared as `const %REG`, peripheral access via stdlib where possible, ISRs as `isr` decls, "
            "device-specific code guarded by `? target ==`.",
            "4. Where behaviour matters, back the review with `ik_simulate` or a quick `ide_run_tests` bench "
            "rather than asserting from reading alone.",
            "",
            "Give concrete, file/line-anchored findings, each with a fix.",
        ])
