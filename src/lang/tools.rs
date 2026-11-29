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

use crate::protocol::{Server, Resource};
use crate::lang::{knowledge as K, project as P, toolchain as T};

pub fn register(s: &mut Server) {
    // ik_overview
    s.register_tool(
        "ik_overview",
        "Curated cheat-sheet for the ik language: sigils ($ @ %), the left-to-right `value -> target` assignment, program shape, types, memory spaces, control flow, interrupts, and a minimal program. READ THIS FIRST before writing any ik code.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |_paths, _args| Ok(serde_json::Value::String(K::OVERVIEW.to_string())),
    );

    // ik_grammar
    s.register_tool(
        "ik_grammar",
        "The complete formal EBNF grammar of the ik language.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |paths, _args| {
            let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
            let content = std::fs::read_to_string(r.join("EBNF")).map_err(|e| format!("failed to read EBNF: {}", e))?;
            Ok(serde_json::Value::String(content))
        },
    );

    // ik_reference
    s.register_tool(
        "ik_reference",
        "Read a language-reference chapter as plain text. Topics: lexical, types, memory, expressions, statements, functions, interrupts, interrupt-vectors, intrinsics, conditional-compilation, grammar.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "topic": {
                    "type": "string",
                    "enum": K::REFERENCE_TOPICS
                }
            },
            "required": ["topic"]
        }),
        |paths, args| {
            let topic = args.get("topic").and_then(|t| t.as_str()).ok_or("Missing parameter 'topic'")?;
            if !K::REFERENCE_TOPICS.contains(&topic) {
                return Err(format!("Unknown reference topic '{}'", topic));
            }
            let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
            let rst = std::fs::read_to_string(r.join("docs").join("source").join("reference").join(format!("{}.rst", topic)))
                .map_err(|_| format!("RST file not found for topic '{}'", topic))?;
            Ok(serde_json::Value::String(K::rst_to_text(&rst)))
        },
    );

    // ik_intrinsics
    s.register_tool(
        "ik_intrinsics",
        "List the compiler intrinsics (@nop @sei @cli @wdr @sleep @break @burn @swap @movw @mul @goto @spm @swtch) with signatures and notes. These are the only built-in @-functions.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |_paths, _args| {
            let parsed: serde_json::Value = serde_json::from_str(K::INTRINSICS).unwrap();
            Ok(serde_json::json!({ "intrinsics": parsed }))
        },
    );

    // ik_vm_reference
    s.register_tool(
        "ik_vm_reference",
        "Deep reference for the ik8bvm AVR simulator: core classes, register file, SREG flags, memory map, the implemented instruction set, the peripherals/interrupts modeled, cycle counting, and the explicit limitations. Use this to reason about simulation behaviour.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |paths, _args| {
            let p1 = paths.ikmcp_root.join("data").join("lang").join("vm_reference.md");
            if p1.is_file() {
                let content = std::fs::read_to_string(p1).map_err(|e| e.to_string())?;
                return Ok(serde_json::Value::String(content));
            }
            let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
            let readme = r.join("tools").join("ik8bvm").join("README.md");
            let content = std::fs::read_to_string(readme).map_err(|e| format!("failed to read VM reference/README: {}", e))?;
            Ok(serde_json::Value::String(content))
        },
    );

    // ik_compiler_reference
    s.register_tool(
        "ik_compiler_reference",
        "Deep reference for the ik8b compiler internals: the lex->parse->IR->regalloc->AVR->HEX pipeline, the SSA IR shown by `--emit ir`, register allocation, the calling convention/ABI, ISR codegen, fixed-point (r8/r16) lowering, intrinsic lowering, and optimization passes. Use this to reason about the generated code.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |paths, _args| {
            let p1 = paths.ikmcp_root.join("data").join("lang").join("compiler_internals.md");
            if p1.is_file() {
                let content = std::fs::read_to_string(p1).map_err(|e| e.to_string())?;
                return Ok(serde_json::Value::String(content));
            }
            let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
            let readme = r.join("src").join("codegen").join("README.md");
            let content = std::fs::read_to_string(readme).map_err(|e| format!("failed to read Compiler internals/README: {}", e))?;
            Ok(serde_json::Value::String(content))
        },
    );

    // ik_tutorial
    s.register_tool(
        "ik_tutorial",
        "Read a tutorial page, or list pages when no argument is given. Pages: index, installing, firstprogram, tour, stdlib, interrupts.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "page": { "type": "string" }
            }
        }),
        |paths, args| {
            let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
            if let Some(page) = args.get("page").and_then(|p| p.as_str()) {
                if !K::TUTORIAL_PAGES.contains(&page) {
                    return Err(format!("Unknown tutorial page '{}'", page));
                }
                let rst = std::fs::read_to_string(r.join("docs").join("source").join("tutorial").join(format!("{}.rst", page)))
                    .map_err(|_| format!("Tutorial page '{}' not found", page))?;
                Ok(serde_json::Value::String(K::rst_to_text(&rst)))
            } else {
                Ok(serde_json::json!({ "pages": K::TUTORIAL_PAGES }))
            }
        },
    );

    // ik_stdlib_list
    s.register_tool(
        "ik_stdlib_list",
        "List every standard-library module with a one-line summary, whether it depends on the selected `target`, and its public function count.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |paths, _args| {
            let index = K::load_stdlib_index(&paths.ikmcp_root, paths.ik8b_root.as_deref());
            let modules = index.get("modules").and_then(|m| m.as_array()).cloned().unwrap_or_default();
            let mut mods = Vec::new();
            for m in modules {
                mods.push(serde_json::json!({
                    "name": m.get("name"),
                    "title": m.get("title"),
                    "summary": m.get("summary"),
                    "depends_on_target": m.get("depends_on_target"),
                    "imports": m.get("imports").cloned().unwrap_or_else(|| serde_json::json!([])),
                    "function_count": m.get("functions").and_then(|f| f.as_array()).map_or(0, |f| f.len())
                }));
            }
            Ok(serde_json::json!({
                "modules": mods,
                "import_syntax": "import std/<module>   # e.g. import std/gpio"
            }))
        },
    );

    // ik_stdlib_module
    s.register_tool(
        "ik_stdlib_module",
        "Full API for one stdlib module: every public function signature + summary, the rendered reference doc, and optionally the ik source. Accepts 'gpio' or 'std/gpio'.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" },
                "include_source": { "type": "boolean", "default": false }
            },
            "required": ["name"]
        }),
        |paths, args| {
            let name = args.get("name").and_then(|n| n.as_str()).ok_or("Missing parameter 'name'")?;
            let target_mod = K::norm_module(name);
            
            let index = K::load_stdlib_index(&paths.ikmcp_root, paths.ik8b_root.as_deref());
            let modules = index.get("modules").and_then(|m| m.as_array()).cloned().unwrap_or_default();
            let entry = modules.iter().find(|m| m.get("name").and_then(|n| n.as_str()) == Some(&target_mod));
            
            let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
            let short_name = target_mod.split('/').last().unwrap_or("");
            
            let rst_path = r.join("docs").join("source").join("library").join(format!("{}.rst", short_name));
            let doc_text = if rst_path.is_file() {
                std::fs::read_to_string(&rst_path).ok().map(|x| K::rst_to_text(&x))
            } else {
                None
            };
            
            if entry.is_none() && doc_text.is_none() {
                let known: Vec<&str> = modules.iter().filter_map(|m| m.get("name").and_then(|n| n.as_str())).collect();
                return Err(format!("Unknown stdlib module '{}'. Known: {:?}", name, known));
            }
            
            let mut out = serde_json::json!({
                "name": target_mod
            });
            let out_obj = out.as_object_mut().unwrap();
            
            if let Some(e) = entry {
                for field in &["title", "summary", "depends_on_target", "imports", "notes"] {
                    if let Some(val) = e.get(*field) {
                        out_obj.insert(field.to_string(), val.clone());
                    }
                }
                out_obj.insert("functions".to_string(), e.get("functions").cloned().unwrap_or_else(|| serde_json::json!([])));
            }
            if let Some(doc) = doc_text {
                out_obj.insert("doc".to_string(), serde_json::Value::String(doc));
            }
            
            if args.get("include_source").and_then(|x| x.as_bool()).unwrap_or(false) {
                let src_path = r.join("std").join(format!("{}.ik", short_name));
                if src_path.is_file() {
                    if let Ok(src) = std::fs::read_to_string(&src_path) {
                        out_obj.insert("source".to_string(), serde_json::Value::String(K::strip_license(&src)));
                    }
                }
            }
            Ok(out)
        },
    );

    // ik_examples
    s.register_tool(
        "ik_examples",
        "List bundled ik example programs, or return one example's source by name.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" }
            }
        }),
        |paths, args| {
            let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
            if let Some(name) = args.get("name").and_then(|n| n.as_str()) {
                let clean_name = name.trim_end_matches(".ik").split('/').last().unwrap_or("");
                let p = r.join("examples").join(format!("{}.ik", clean_name));
                if !p.is_file() {
                    let avail = K::list_examples_folders(r);
                    return Err(format!("Unknown example '{}'. Available: {:?}", name, avail));
                }
                let src = std::fs::read_to_string(p).map_err(|e| format!("failed to read example: {}", e))?;
                Ok(serde_json::Value::String(src))
            } else {
                let avail = K::list_examples_folders(r);
                Ok(serde_json::json!({ "examples": avail }))
            }
        },
    );

    // ik_search
    s.register_tool(
        "ik_search",
        "Full-text search across the language reference, stdlib docs, tutorial, toolchain docs, std/ sources, and examples. Returns matching lines with scope/file/line.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "query": { "type": "string" },
                "max_results": { "type": "integer", "default": 40 }
            },
            "required": ["query"]
        }),
        |paths, args| {
            let query = args.get("query").and_then(|q| q.as_str()).ok_or("Missing parameter 'query'")?;
            let max_results = args.get("max_results").and_then(|x| x.as_u64()).unwrap_or(40) as usize;
            let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
            let hits = K::search_ik(r, query, max_results);
            Ok(serde_json::json!({
                "query": query,
                "count": hits.len(),
                "hits": hits
            }))
        },
    );

    // ik_devices
    s.register_tool(
        "ik_devices",
        "List supported AVR target devices (name, core family, SRAM, FLASH, EEPROM, SRAM_START). Optional filter matches a device-name substring or an exact core family (AVRe, AVRePlus, AVRxm, AVRxt, AVRrc).",
        serde_json::json!({
            "type": "object",
            "properties": {
                "filter": { "type": "string" },
                "limit": { "type": "integer", "default": 100 }
            }
        }),
        |paths, args| {
            let filter = args.get("filter").and_then(|f| f.as_str());
            let limit = args.get("limit").and_then(|l| l.as_u64()).unwrap_or(100) as usize;
            let rows = T::run_devices(paths, filter)?;
            let count = rows.len();
            let shown = std::cmp::min(count, limit);
            Ok(serde_json::json!({
                "count": count,
                "shown": shown,
                "devices": &rows[..shown]
            }))
        },
    );

    // ik_device_info
    s.register_tool(
        "ik_device_info",
        "Memory layout and core family for one device (the value for `target <device>`).",
        serde_json::json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" }
            },
            "required": ["name"]
        }),
        |paths, args| {
            let name = args.get("name").and_then(|n| n.as_str()).ok_or("Missing parameter 'name'")?;
            let rows = T::run_devices(paths, None)?;
            let info = rows.iter().find(|r| r["name"].as_str().map(|x| x.to_lowercase()) == Some(name.to_lowercase()));
            match info {
                Some(i) => Ok(i.clone()),
                None => Err(format!("Unknown device '{}'. Use ik_devices to search.", name))
            }
        },
    );

    // ik_compile
    s.register_tool(
        "ik_compile",
        "Compile ik source (inline `source` or a `path`) with the real ik8b compiler. Returns success, diagnostics, and the artifact: Intel HEX (emit=hex, plus `eeprom_artifact` = the .eep EEPROM image when the program has initialized `eeprom` variables), the optimized SSA IR (emit=ir) or the AVR assembly listing (emit=asm). `opt_level` selects -O0..-O3 (default 2). `import std/...` resolves automatically. Use this to VERIFY any ik code you generate.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "source": { "type": "string", "description": "Inline ik source code." },
                "path": { "type": "string", "description": "Path to an .ik file (relative to the toolchain root or absolute)." },
                "target": { "type": "string", "description": "Device for `target <x>`; prepended only if the source omits one." },
                "emit": { "type": "string", "enum": ["hex", "ir", "asm"], "default": "hex" },
                "report": { "type": "boolean", "default": false },
                "opt_level": { "type": "integer", "minimum": 0, "maximum": 3, "description": "Optimization level (-O0..-O3); the compiler default is 2. 3 favours speed over size." }
            }
        }),
        |paths, args| {
            let source = args.get("source").and_then(|x| x.as_str());
            let path = args.get("path").and_then(|x| x.as_str());
            let target = args.get("target").and_then(|x| x.as_str());
            let emit = args.get("emit").and_then(|x| x.as_str()).unwrap_or("hex");
            let report = args.get("report").and_then(|x| x.as_bool()).unwrap_or(false);
            let opt_level = args.get("opt_level").and_then(|x| x.as_u64());
            T::compile_source(paths, source, path, target, emit, report, opt_level)
        },
    );

    // ik_check
    s.register_tool(
        "ik_check",
        "Fast syntax/semantic check: compile and return only ok + diagnostics (no artifact). The quickest write-compile-fix feedback loop.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "source": { "type": "string", "description": "Inline ik source code." },
                "path": { "type": "string", "description": "Path to an .ik file." },
                "target": { "type": "string", "description": "Device target." }
            }
        }),
        |paths, args| {
            let source = args.get("source").and_then(|x| x.as_str());
            let path = args.get("path").and_then(|x| x.as_str());
            let target = args.get("target").and_then(|x| x.as_str());
            let res = T::compile_source(paths, source, path, target, "hex", false, None)?;
            Ok(serde_json::json!({
                "ok": res["ok"],
                "returncode": res["returncode"],
                "diagnostics": res["diagnostics"],
                "stdout": res["stdout"],
                "stderr": res["stderr"]
            }))
        },
    );

    // ik_simulate
    s.register_tool(
        "ik_simulate",
        "Run code on the ik8bvm AVR core simulator. Provide ik `source`/`path` (compiled then run with the source's own target; the program's EEPROM image is loaded), OR a `hex_path` + `mcu` (optionally `eeprom_path` to a .eep image and `poke` presets). Returns the register/PC/SP/SREG dump, the --peek bytes, a `summary` (instructions, cycles, min_sp = lowest stack pointer in hex mode, r16, did_not_halt), and an optional instruction trace. Interrupts can be injected for testing.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "source": { "type": "string" },
                "path": { "type": "string" },
                "hex_path": { "type": "string" },
                "target": { "type": "string" },
                "mcu": { "type": "string" },
                "trace": { "type": "boolean", "default": false },
                "dump": { "type": "boolean", "default": true },
                "limit": { "type": "integer" },
                "peek": {
                    "description": "Data address(es) to print at exit (hex `0x..` or decimal); a string or an array of strings.",
                    "oneOf": [ { "type": "string" }, { "type": "array", "items": { "type": "string" } } ]
                },
                "peek_len": { "type": "integer", "description": "Bytes printed for each peek address (default 1)." },
                "poke": { "type": "array", "items": { "type": "string" }, "description": "hex_path mode: `ADDR=VAL` data bytes preset before running." },
                "eeprom_path": { "type": "string", "description": "hex_path mode: .eep EEPROM image to load before running." },
                "opt_level": { "type": "integer", "minimum": 0, "maximum": 3, "description": "Source mode: optimization level (-O0..-O3, default 2)." },
                "irq": { "type": "array", "items": { "type": "integer" } },
                "irq_at": { "type": "array", "items": { "type": "string" } },
                "irq_every": { "type": "array", "items": { "type": "string" } }
            }
        }),
        |paths, args| {
            let source = args.get("source").and_then(|x| x.as_str());
            let path = args.get("path").and_then(|x| x.as_str());
            let hex_path = args.get("hex_path").and_then(|x| x.as_str());
            let target = args.get("target").and_then(|x| x.as_str());
            let mcu = args.get("mcu").and_then(|x| x.as_str());
            let trace = args.get("trace").and_then(|x| x.as_bool()).unwrap_or(false);
            let dump = args.get("dump").and_then(|x| x.as_bool()).unwrap_or(true);
            let limit = args.get("limit").and_then(|x| x.as_u64());
            let strs = |key: &str| -> Vec<String> {
                match args.get(key) {
                    Some(serde_json::Value::String(s)) => vec![s.clone()],
                    Some(serde_json::Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect(),
                    _ => Vec::new(),
                }
            };
            let opts = T::SimOptions {
                trace,
                dump,
                limit,
                peek: strs("peek"),
                peek_len: args.get("peek_len").and_then(|x| x.as_u64()),
                poke: strs("poke"),
                eeprom_path: args.get("eeprom_path").and_then(|x| x.as_str()).map(|s| s.to_string()),
                opt_level: args.get("opt_level").and_then(|x| x.as_u64()),
                irq: args.get("irq").and_then(|x| x.as_array()).map(|arr| arr.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_default(),
                irq_at: strs("irq_at"),
                irq_every: strs("irq_every"),
            };
            T::simulate(paths, source, path, hex_path, target, mcu, opts)
        },
    );

    // ik_project_analyze
    s.register_tool(
        "ik_project_analyze",
        "Understand a multi-file ik project structurally (exact, parser-based — not fuzzy search). Returns the import graph, effective target, entry file, symbols, and cross-file diagnostics.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Project directory or a single .ik file." },
                "files": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string" },
                            "source": { "type": "string" }
                        },
                        "required": ["name", "source"]
                    }
                },
                "include_diagnostics": { "type": "boolean", "default": false }
            }
        }),
        |paths, args| {
            let path = args.get("path").and_then(|x| x.as_str());
            let files = args.get("files").and_then(|x| x.as_array());
            let include_diagnostics = args.get("include_diagnostics").and_then(|x| x.as_bool()).unwrap_or(false);
            P::analyze_project(paths, path, files.map(|x| x.as_slice()), include_diagnostics)
        },
    );

    // ik_status
    s.register_tool(
        "ik_status",
        "Diagnostics: resolved toolchain root, compiler/simulator binary paths, and whether documentation sources are available.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |paths, _args| {
            Ok(serde_json::json!({
                "ik8b_root": paths.ik8b_root.as_ref().map(|p| p.to_string_lossy()),
                "ik8b_binary": paths.ik8b_bin.as_ref().map(|p| p.to_string_lossy()),
                "have_sources": paths.ik8b_root.is_some()
            }))
        },
    );

    register_resources(s);
}

fn register_resources(s: &mut Server) {
    s.add_resource("ik://overview", "ik overview", "Curated ik language cheat-sheet.", "text/markdown", |_paths, _uri| {
        Ok(K::OVERVIEW.to_string())
    });

    s.add_resource("ik://grammar", "ik grammar (EBNF)", "Formal EBNF grammar.", "text/plain", |paths, _uri| {
        let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
        std::fs::read_to_string(r.join("EBNF")).map_err(|e| format!("failed to read EBNF: {}", e))
    });

    s.add_resource("ik://vm", "ik8bvm reference", "Deep AVR simulator reference.", "text/markdown", |paths, _uri| {
        let p1 = paths.ikmcp_root.join("data").join("lang").join("vm_reference.md");
        if p1.is_file() {
            return std::fs::read_to_string(p1).map_err(|e| e.to_string());
        }
        let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
        let readme = r.join("tools").join("ik8bvm").join("README.md");
        std::fs::read_to_string(readme).map_err(|e| format!("failed to read VM README: {}", e))
    });

    s.add_resource("ik://compiler", "ik8b internals", "Deep compiler internals reference.", "text/markdown", |paths, _uri| {
        let p1 = paths.ikmcp_root.join("data").join("lang").join("compiler_internals.md");
        if p1.is_file() {
            return std::fs::read_to_string(p1).map_err(|e| e.to_string());
        }
        let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
        let readme = r.join("src").join("codegen").join("README.md");
        std::fs::read_to_string(readme).map_err(|e| format!("failed to read compiler codegen README: {}", e))
    });

    s.register_resource_provider(|paths| {
        let mut out = Vec::new();
        let r_opt = &paths.ik8b_root;
        if let Some(r) = r_opt {
            for t in K::REFERENCE_TOPICS {
                out.push(Resource {
                    uri: format!("ik://reference/{}", t),
                    name: format!("reference: {}", t),
                    description: format!("Language reference chapter '{}'.", t),
                    mime_type: "text/plain".to_string(),
                    reader: |paths, uri| {
                        let topic = uri.strip_prefix("ik://reference/").ok_or("Invalid URI")?;
                        let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
                        let p = r.join("docs").join("source").join("reference").join(format!("{}.rst", topic));
                        let src = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
                        Ok(K::rst_to_text(&src))
                    }
                });
            }
            
            let index = K::load_stdlib_index(&paths.ikmcp_root, Some(r));
            if let Some(mods) = index.get("modules").and_then(|x| x.as_array()) {
                for m in mods {
                    if let Some(m_name) = m.get("name").and_then(|x| x.as_str()) {
                        let short = m_name.split('/').last().unwrap_or("");
                        out.push(Resource {
                            uri: format!("ik://library/{}", short),
                            name: format!("stdlib: {}", m_name),
                            description: m.get("summary").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            mime_type: "text/plain".to_string(),
                            reader: |paths, uri| {
                                let name = uri.strip_prefix("ik://library/").ok_or("Invalid URI")?;
                                let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
                                let p = r.join("docs").join("source").join("library").join(format!("{}.rst", name));
                                let src = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
                                Ok(K::rst_to_text(&src))
                            }
                        });
                    }
                }
            }

            for ex in K::list_examples_folders(r) {
                out.push(Resource {
                    uri: format!("ik://example/{}", ex),
                    name: format!("example: {}", ex),
                    description: format!("Example program {}.ik.", ex),
                    mime_type: "text/plain".to_string(),
                    reader: |paths, uri| {
                        let name = uri.strip_prefix("ik://example/").ok_or("Invalid URI")?;
                        let r = paths.ik8b_root.as_ref().ok_or("ik8b root not found")?;
                        let p = r.join("examples").join(format!("{}.ik", name));
                        std::fs::read_to_string(p).map_err(|e| e.to_string())
                    }
                });
            }
        }
        out
    });
}
