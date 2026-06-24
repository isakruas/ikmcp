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
use crate::ide::{knowledge as K, runner as R};

pub fn register(s: &mut Server) {
    // ide_overview
    s.register_tool(
        "ide_overview",
        "How to build a complete ikide project: the program (.ik), the test bench (tests/*.rhai), and virtual devices/peripherals (devices/*.rhai), and how they fit together. READ THIS before writing tests or devices.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |_paths, _args| Ok(serde_json::Value::String(K::IDE_OVERVIEW.to_string())),
    );

    // ide_test_api
    s.register_tool(
        "ide_test_api",
        "The complete test-bench (Bench) API for tests/*.rhai: every function to drive and observe the simulated core (program, run, UART, SPI, I2C, ADC, GPIO, SRAM/IO, EEPROM, interrupts, core) plus assertions, grouped by area, with how-to-run notes and examples.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |paths, _args| {
            let path = paths.ikmcp_root.join("data").join("ide").join("test_api.json");
            let content = std::fs::read_to_string(path).map_err(|e| format!("Failed to read test_api.json: {}", e))?;
            let val: serde_json::Value = serde_json::from_str(&content).map_err(|e| format!("Bad JSON in test_api.json: {}", e))?;
            Ok(val)
        },
    );

    // ide_test_template
    s.register_tool(
        "ide_test_template",
        "A starter tests/*.rhai bench script to adapt.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |_paths, _args| Ok(serde_json::Value::String(K::TEST_TEMPLATE.to_string())),
    );

    // ide_run_tests
    s.register_tool(
        "ide_run_tests",
        "Run the headless `ikide test` runner and return the real PASS/FAIL verdict. Provide an existing `workspace` (with tests/*.rhai), OR inline `program` + `test` (assembled into a throwaway workspace). Optionally attach custom `devices` and pick an `mcu` for load_hex tests.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "workspace": { "type": "string" },
                "program": { "type": "string" },
                "program_name": { "type": "string", "default": "main.ik" },
                "test": { "type": "string" },
                "test_name": { "type": "string", "default": "test.rhai" },
                "devices": {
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
                "mcu": { "type": "string" }
            }
        }),
        |paths, args| {
            let workspace = args.get("workspace").and_then(|x| x.as_str());
            let program = args.get("program").and_then(|x| x.as_str());
            let program_name = args.get("program_name").and_then(|x| x.as_str()).unwrap_or("main.ik");
            let test = args.get("test").and_then(|x| x.as_str());
            let test_name = args.get("test_name").and_then(|x| x.as_str()).unwrap_or("test.rhai");
            let devices = args.get("devices").and_then(|x| x.as_array()).cloned();
            let mcu = args.get("mcu").and_then(|x| x.as_str());

            R::run_tests(paths, workspace, program, program_name, test, test_name, devices, mcu)
        },
    );

    // ide_device_api
    s.register_tool(
        "ide_device_api",
        "The complete virtual-device authoring contract for devices/*.rhai: meta() fields, pin/terminal modes, view element kinds, every behaviour handler (pin_set, on_view, spi_transfer, i2c_*, uart_tx/poll, tick), the framebuffer/display API, helpers, and the execution model & limits.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |paths, _args| {
            let path = paths.ikmcp_root.join("data").join("ide").join("device_api.json");
            let content = std::fs::read_to_string(path).map_err(|e| format!("Failed to read device_api.json: {}", e))?;
            let val: serde_json::Value = serde_json::from_str(&content).map_err(|e| format!("Bad JSON in device_api.json: {}", e))?;
            Ok(val)
        },
    );

    // ide_device_template
    s.register_tool(
        "ide_device_template",
        "A starter devices/*.rhai virtual-device script to adapt.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |_paths, _args| Ok(serde_json::Value::String(K::DEVICE_TEMPLATE.to_string())),
    );

    // ide_devices
    s.register_tool(
        "ide_devices",
        "List the virtual-device models the IDE ships (name, bus, address, display, pins, purpose). Optional filter matches name or bus (none/uart/spi/i2c). Read one model's source with ide_device_script.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "filter": { "type": "string" }
            }
        }),
        |paths, args| {
            let path = paths.ikmcp_root.join("data").join("ide").join("device_catalog.json");
            let cat: serde_json::Value = if path.is_file() {
                serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap_or_else(|_| serde_json::json!({"devices": []}))
            } else {
                let mut list = Vec::new();
                if let Some(ref r) = paths.ikide_root {
                    let dev_dir = r.join("assets").join("devices");
                    if dev_dir.is_dir() {
                        if let Ok(entries) = std::fs::read_dir(dev_dir) {
                            for e in entries.flatten() {
                                if e.path().extension().map_or(false, |ext| ext == "rhai") {
                                    list.push(serde_json::json!({
                                        "file": e.file_name().to_string_lossy(),
                                        "name": e.path().file_stem().unwrap().to_string_lossy()
                                    }));
                                }
                            }
                        }
                    }
                }
                serde_json::json!({"devices": list})
            };
            let mut list = cat.get("devices").and_then(|d| d.as_array()).cloned().unwrap_or_default();
            if let Some(f) = args.get("filter").and_then(|x| x.as_str()) {
                let f_lower = f.to_lowercase();
                list.retain(|d| {
                    let name = d.get("name").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
                    let file = d.get("file").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
                    let bus = d.get("bus").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
                    name.contains(&f_lower) || file.contains(&f_lower) || bus == f_lower
                });
            }
            Ok(serde_json::json!({
                "count": list.len(),
                "devices": list
            }))
        },
    );

    // ide_device_script
    s.register_tool(
        "ide_device_script",
        "Return the full Rhai source of a shipped device model (e.g. 'ssd1306', 'max7219', 'led') — a worked reference for authoring your own.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" }
            },
            "required": ["name"]
        }),
        |paths, args| {
            let name = args.get("name").and_then(|x| x.as_str()).ok_or("Missing parameter 'name'")?;
            let r = paths.ikide_root.as_ref().ok_or("ikide root not found")?;
            let clean_name = name.trim_end_matches(".rhai").split('/').last().unwrap_or("");
            let p = r.join("assets").join("devices").join(format!("{}.rhai", clean_name));
            if !p.is_file() {
                return Err(format!("unknown device script '{}'", name));
            }
            let src = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
            Ok(serde_json::Value::String(src))
        },
    );

    // ide_examples
    s.register_tool(
        "ide_examples",
        "List the IDE's bundled breadboard example projects (program + wiring + often tests/devices), with title and description.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |paths, _args| {
            let list = K::list_ide_examples(paths)?;
            Ok(serde_json::json!({ "examples": list }))
        },
    );

    // ide_example
    s.register_tool(
        "ide_example",
        "Return all files of one example project (main.ik, tests/*.rhai, devices/*.rhai, info.json, README) — a complete worked reference.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" }
            },
            "required": ["name"]
        }),
        |paths, args| {
            let name = args.get("name").and_then(|x| x.as_str()).ok_or("Missing parameter 'name'")?;
            let r = paths.ikide_root.as_ref().ok_or("ikide root not found")?;
            let clean_name = name.split('/').last().unwrap_or("");
            let d = r.join("assets").join("examples").join(clean_name);
            if !d.is_dir() {
                let avail = K::list_ide_examples(paths)?;
                let list_names: Vec<String> = avail.iter().filter_map(|x| x["name"].as_str().map(|s| s.to_string())).collect();
                return Err(format!("Unknown example '{}'. Available: {:?}", name, list_names));
            }

            let mut files_map = serde_json::Map::new();
            for entry in walkdir::WalkDir::new(&d) {
                let entry = match entry {
                    Ok(e) => e,
                    Err(_) => continue,
                };
                let path = entry.path();
                if path.is_file() {
                    let ext = path.extension().map_or("", |x| x.to_str().unwrap_or(""));
                    if (ext == "ik" || ext == "rhai" || ext == "json" || ext == "md") && path.metadata().map_or(0, |m| m.len()) < 60000 {
                        if let Ok(src) = std::fs::read_to_string(path) {
                            if let Ok(rel) = path.strip_prefix(&d) {
                                files_map.insert(rel.to_string_lossy().into_owned(), serde_json::Value::String(src));
                            }
                        }
                    }
                }
            }
            Ok(serde_json::json!({
                "name": clean_name,
                "files": files_map
            }))
        },
    );

    // ide_search
    s.register_tool(
        "ide_search",
        "Full-text search across the IDE's device scripts, the device-authoring guide, and example projects' programs/tests.",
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
            let r = paths.ikide_root.as_ref().ok_or("ikide root not found")?;

            let hits = K::search_ide(r, query, max_results);
            Ok(serde_json::json!({
                "query": query,
                "count": hits.len(),
                "hits": hits
            }))
        },
    );

    // ide_status
    s.register_tool(
        "ide_status",
        "Diagnostics: resolved ikide root, ikide binary path, and whether the IDE checkout is available.",
        serde_json::json!({ "type": "object", "properties": {} }),
        |paths, _args| {
            Ok(serde_json::json!({
                "ikide_root": paths.ikide_root.as_ref().map(|p| p.to_string_lossy()),
                "ikide_binary": paths.ikide_bin.as_ref().map(|p| p.to_string_lossy()),
                "have_ide": paths.ikide_root.is_some()
            }))
        },
    );

    register_resources(s);
}

fn register_resources(s: &mut Server) {
    s.add_resource(
        "ikide://overview",
        "ikide project overview",
        "How program + tests + devices fit together.",
        "text/markdown",
        |_paths, _uri| Ok(K::IDE_OVERVIEW.to_string()),
    );

    s.add_resource(
        "ikide://test-api",
        "ikide test API",
        "The test-bench (Bench) scripting API.",
        "application/json",
        |paths, _uri| {
            let path = paths.ikmcp_root.join("data").join("ide").join("test_api.json");
            std::fs::read_to_string(path).map_err(|e| format!("Failed to read test_api.json: {}", e))
        },
    );

    s.add_resource(
        "ikide://device-api",
        "ikide device API",
        "The virtual-device authoring contract.",
        "application/json",
        |paths, _uri| {
            let path = paths.ikmcp_root.join("data").join("ide").join("device_api.json");
            std::fs::read_to_string(path).map_err(|e| format!("Failed to read device_api.json: {}", e))
        },
    );

    s.register_resource_provider(|paths| {
        let mut out = Vec::new();
        if let Some(ref r) = paths.ikide_root {
            let dev_dir = r.join("assets").join("devices");
            if dev_dir.is_dir() {
                if let Ok(entries) = std::fs::read_dir(dev_dir) {
                    let mut names: Vec<_> = entries
                        .filter_map(|e| e.ok().map(|x| x.path().file_stem().unwrap().to_string_lossy().into_owned()))
                        .collect();
                    names.sort();
                    for name in names {
                        out.push(Resource {
                            uri: format!("ikide://device/{}", name),
                            name: format!("device: {}", name),
                            description: format!("Shipped device model {}.rhai.", name),
                            mime_type: "text/plain".to_string(),
                            reader: |paths, uri| {
                                let name = uri.strip_prefix("ikide://device/").ok_or("Invalid URI")?;
                                let r = paths.ikide_root.as_ref().ok_or("ikide root not found")?;
                                let p = r.join("assets").join("devices").join(format!("{}.rhai", name));
                                std::fs::read_to_string(p).map_err(|e| e.to_string())
                            },
                        });
                    }
                }
            }
            if let Ok(examples) = K::list_ide_examples(paths) {
                for ex in examples {
                    if let Some(nm) = ex.get("name").and_then(|x| x.as_str()) {
                        let nm_string = nm.to_string();
                        let desc = ex.get("description").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        out.push(Resource {
                            uri: format!("ikide://example/{}", nm_string),
                            name: format!("example: {}", nm_string),
                            description: desc,
                            mime_type: "application/json".to_string(),
                            reader: |paths, uri| {
                                let name = uri.strip_prefix("ikide://example/").ok_or("Invalid URI")?;
                                let r = paths.ikide_root.as_ref().ok_or("ikide root not found")?;
                                let clean_name = name.split('/').last().unwrap_or("");
                                let d = r.join("assets").join("examples").join(clean_name);
                                if !d.is_dir() {
                                    return Err(format!("example directory not found: {}", clean_name));
                                }
                                let mut files_map = serde_json::Map::new();
                                for entry in walkdir::WalkDir::new(&d) {
                                    let entry = match entry {
                                        Ok(e) => e,
                                        Err(_) => continue,
                                    };
                                    let path = entry.path();
                                    if path.is_file() {
                                        let ext = path.extension().map_or("", |x| x.to_str().unwrap_or(""));
                                        if (ext == "ik" || ext == "rhai" || ext == "json" || ext == "md") && path.metadata().map_or(0, |m| m.len()) < 60000 {
                                            if let Ok(src) = std::fs::read_to_string(path) {
                                                if let Ok(rel) = path.strip_prefix(&d) {
                                                    files_map.insert(rel.to_string_lossy().into_owned(), serde_json::Value::String(src));
                                                }
                                            }
                                        }
                                    }
                                }
                                serde_json::to_string_pretty(&serde_json::json!({
                                    "name": clean_name,
                                    "files": files_map
                                })).map_err(|e| e.to_string())
                            },
                        });
                    }
                }
            }
        }
        out
    });
}
