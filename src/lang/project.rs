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

use std::path::{Path, PathBuf};
use regex::Regex;
use crate::paths::Paths;
use crate::lang::toolchain::check_source;

struct ParseResult {
    targets: Vec<String>,
    imports: Vec<String>,
    functions: Vec<serde_json::Value>,
    isrs: Vec<String>,
    consts: Vec<serde_json::Value>,
    has_main: bool,
}

fn strip_comment(line: &str) -> String {
    let mut out = String::new();
    let mut in_str = false;
    let mut esc = false;
    for ch in line.chars() {
        if in_str {
            out.push(ch);
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        if ch == '#' {
            break;
        }
        if ch == '"' {
            in_str = true;
        }
        out.push(ch);
    }
    out
}

fn depth_delta(line: &str) -> i32 {
    let mut in_str = false;
    let mut esc = false;
    let mut delta = 0;
    for ch in line.chars() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        if ch == '"' {
            in_str = true;
        } else if ch == '{' {
            delta += 1;
        } else if ch == '}' {
            delta -= 1;
        }
    }
    delta
}

fn parse_file(text: &str) -> ParseResult {
    let re_target = Regex::new(r"^\s*target\s+([A-Za-z_][\w./]*)\s*$").unwrap();
    let re_import = Regex::new(r"^\s*import\s+([A-Za-z_][\w./]*)\s*$").unwrap();
    let re_tcond = Regex::new(r"^\s*\?\s*target\s*==\s*([A-Za-z_][\w./]*)\s*\{").unwrap();
    let re_func = Regex::new(r"^@([A-Za-z_][\w./]*)\s*(\([^)]*\))?\s*(->\s*[^{]+?)?\s*\{").unwrap();
    let re_isr = Regex::new(r"^isr\s+([A-Za-z_]\w*)\s*\{").unwrap();
    let re_const = Regex::new(r"^const\s+(%?[A-Za-z_]\w*)\s*:\s*([A-Za-z_]\w*)\s*=\s*(.+?)\s*$").unwrap();
    
    let mut targets = Vec::new();
    let mut imports = Vec::new();
    let mut functions = Vec::new();
    let mut isrs = Vec::new();
    let mut consts = Vec::new();
    let mut has_main = false;
    
    let mut depth = 0;
    let mut tcond: Vec<(i32, String)> = Vec::new();
    
    for raw in text.lines() {
        let line = strip_comment(raw);
        let stripped = line.trim();
        if !stripped.is_empty() {
            let cur_target = tcond.last().map(|x| x.1.clone());
            
            if let Some(cap) = re_target.captures(&line) {
                targets.push(cap[1].to_string());
            } else if let Some(cap) = re_import.captures(&line) {
                imports.push(cap[1].to_string());
            } else if let Some(cap) = re_tcond.captures(&line) {
                let target_name = cap[1].to_string();
                if !targets.contains(&target_name) {
                    targets.push(target_name);
                }
            } else if depth == 0 {
                if let Some(cap) = re_func.captures(stripped) {
                    let name = cap[1].to_string();
                    let sig = format!("@{}{}{}", name, cap.get(2).map_or("()", |m| m.as_str()), cap.get(3).map_or("", |m| m.as_str()));
                    functions.push(serde_json::json!({
                        "name": format!("@{}", name),
                        "signature": sig.trim().to_string()
                    }));
                    if name == "main" {
                        has_main = true;
                    }
                } else if let Some(cap) = re_isr.captures(stripped) {
                    isrs.push(cap[1].to_string());
                }
            }
            
            if let Some(cap) = re_const.captures(stripped) {
                if depth == 0 || cur_target.is_some() {
                    let mut entry = serde_json::json!({
                        "name": cap[1].to_string(),
                        "type": cap[2].to_string(),
                        "value": cap[3].to_string(),
                    });
                    if let Some(t) = cur_target {
                        entry.as_object_mut().unwrap().insert("target".to_string(), serde_json::Value::String(t));
                    }
                    consts.push(entry);
                }
            }
        }
        
        let before = depth;
        depth += depth_delta(&line);
        if re_tcond.captures(&line).is_some() {
            if let Some(cap) = re_tcond.captures(&line) {
                tcond.push((before, cap[1].to_string()));
            }
        }
        while !tcond.is_empty() && depth <= tcond.last().unwrap().0 {
            tcond.pop();
        }
    }
    
    ParseResult {
        targets,
        imports,
        functions,
        isrs,
        consts,
        has_main,
    }
}

fn resolve_import(imp: &str, project_files: &std::collections::HashMap<String, ParseResult>, base: Option<&Path>, ik8b_root: Option<&Path>) -> serde_json::Value {
    let cand = format!("{}.ik", imp);
    if project_files.contains_key(&cand) || project_files.contains_key(imp) {
        return serde_json::json!({"path": imp, "resolved_as": "project", "file": cand});
    }
    let base_name = imp.split('/').last().unwrap_or("");
    for fname in project_files.keys() {
        let path_stem = Path::new(fname).file_stem().unwrap_or_default().to_string_lossy();
        if path_stem == base_name {
            return serde_json::json!({"path": imp, "resolved_as": "project", "file": fname.clone()});
        }
    }
    if let Some(b) = base {
        if b.join(&cand).is_file() {
            return serde_json::json!({"path": imp, "resolved_as": "project", "file": cand});
        }
    }
    if let Some(r) = ik8b_root {
        if r.join(&cand).is_file() {
            return serde_json::json!({"path": imp, "resolved_as": "stdlib"});
        }
    }
    serde_json::json!({"path": imp, "resolved_as": "unresolved"})
}

fn collect_sources(path: Option<&str>, files: Option<&[serde_json::Value]>) -> Result<(std::collections::HashMap<String, String>, Option<PathBuf>), String> {
    if let Some(inline_files) = files {
        let mut out = std::collections::HashMap::new();
        for f in inline_files {
            if let (Some(name), Some(src)) = (f.get("name").and_then(|x| x.as_str()), f.get("source").and_then(|x| x.as_str())) {
                out.insert(name.to_string(), src.to_string());
            }
        }
        return Ok((out, None));
    }
    let p_str = path.ok_or("provide `path` (a directory or .ik file) or inline `files`".to_string())?;
    let p = PathBuf::from(p_str);
    if p.is_file() {
        let src = std::fs::read_to_string(&p).map_err(|e| format!("failed to read file: {}", e))?;
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let mut out = std::collections::HashMap::new();
        out.insert(name, src);
        return Ok((out, p.parent().map(|x| x.to_path_buf())));
    }
    if p.is_dir() {
        let mut out = std::collections::HashMap::new();
        for entry in walkdir::WalkDir::new(&p) {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };
            let path = entry.path();
            if path.is_file() && path.extension().map_or(false, |ext| ext == "ik") {
                if let Ok(src) = std::fs::read_to_string(path) {
                    if let Ok(rel) = path.strip_prefix(&p) {
                        out.insert(rel.to_string_lossy().into_owned(), src);
                    }
                }
            }
        }
        if out.is_empty() {
            return Err(format!("no .ik files under {}", p_str));
        }
        return Ok((out, Some(p)));
    }
    Err(format!("path not found: {}", p_str))
}

pub fn analyze_project(
    paths: &Paths,
    path: Option<&str>,
    files: Option<&[serde_json::Value]>,
    include_diagnostics: bool,
) -> Result<serde_json::Value, String> {
    let (sources, base) = collect_sources(path, files)?;
    let parsed: std::collections::HashMap<String, ParseResult> = sources.iter()
        .map(|(k, v)| (k.clone(), parse_file(v)))
        .collect();
        
    let mut file_views = Vec::new();
    let mut import_graph = serde_json::Map::new();
    let mut all_targets = std::collections::HashSet::new();
    let mut declared_targets = Vec::new();
    let mut main_files = Vec::new();
    
    let re_target = Regex::new(r"^\s*target\s+([A-Za-z_][\w./]*)").unwrap();
    
    for (name, info) in &parsed {
        let edges: Vec<serde_json::Value> = info.imports.iter()
            .map(|imp| resolve_import(imp, &parsed, base.as_deref(), paths.ik8b_root.as_deref()))
            .collect();
            
        import_graph.insert(name.clone(), serde_json::Value::Array(edges));
        
        for t in &info.targets {
            all_targets.insert(t.clone());
        }
        
        if let Some(src) = sources.get(name) {
            for line in src.lines() {
                let stripped = strip_comment(line);
                if let Some(cap) = re_target.captures(&stripped) {
                    declared_targets.push(serde_json::json!({
                        "file": name.clone(),
                        "target": cap[1].to_string()
                    }));
                }
            }
        }
        
        if info.has_main {
            main_files.push(name.clone());
        }
    }
    
    for (name, info) in &parsed {
        let mut file_decl_targets = Vec::new();
        for dt in &declared_targets {
            if dt["file"].as_str() == Some(name) {
                file_decl_targets.push(dt["target"].as_str().unwrap().to_string());
            }
        }
        
        file_views.push(serde_json::json!({
            "file": name.clone(),
            "declares_target": file_decl_targets,
            "imports": info.imports.clone(),
            "functions": info.functions.clone(),
            "isrs": info.isrs.clone(),
            "const_count": info.consts.len(),
            "has_main": info.has_main
        }));
    }
    
    let mut diagnostics = Vec::new();
    let distinct_decl: std::collections::BTreeSet<String> = declared_targets.iter()
        .map(|dt| dt["target"].as_str().unwrap().to_string())
        .collect();
        
    if declared_targets.is_empty() {
        diagnostics.push(serde_json::json!({
            "severity": "error",
            "kind": "no-target",
            "message": "No file declares `target <device>`; the entry file must."
        }));
    }
    if distinct_decl.len() > 1 {
        let list: Vec<String> = distinct_decl.iter().cloned().collect();
        diagnostics.push(serde_json::json!({
            "severity": "error",
            "kind": "conflicting-target",
            "message": format!("Multiple distinct targets declared: {:?}. Exactly one effective target per program; imported files inherit it.", list)
        }));
    }
    if declared_targets.len() > 1 && distinct_decl.len() == 1 {
        let files: std::collections::BTreeSet<String> = declared_targets.iter()
            .map(|dt| dt["file"].as_str().unwrap().to_string())
            .collect();
        let list: Vec<String> = files.into_iter().collect();
        diagnostics.push(serde_json::json!({
            "severity": "warning",
            "kind": "redundant-target",
            "message": format!("`target` declared in more than one file {:?}. Declare it once, in the entry file with @main; imports inherit it.", list)
        }));
    }
    if main_files.is_empty() {
        diagnostics.push(serde_json::json!({
            "severity": "warning",
            "kind": "no-main",
            "message": "No `@main` found. A program needs one entry point (modules/libraries may legitimately have none)."
        }));
    }
    if main_files.len() > 1 {
        diagnostics.push(serde_json::json!({
            "severity": "error",
            "kind": "multiple-main",
            "message": format!("Multiple `@main` definitions: {:?}", main_files)
        }));
    }
    
    for (name, edges) in &import_graph {
        if let Some(arr) = edges.as_array() {
            for e in arr {
                if e["resolved_as"].as_str() == Some("unresolved") {
                    diagnostics.push(serde_json::json!({
                        "severity": "error",
                        "kind": "unresolved-import",
                        "message": format!("{}: cannot resolve `import {}`.", name, e["path"].as_str().unwrap_or(""))
                    }));
                }
            }
        }
    }
    
    let entry = main_files.first().cloned();
    let effective_target = if distinct_decl.len() == 1 { distinct_decl.into_iter().next() } else { None };
    
    let mut result = serde_json::json!({
        "file_count": sources.len(),
        "entry": entry.clone().unwrap_or_default(),
        "effective_target": effective_target,
        "targets_declared": declared_targets,
        "files": file_views,
        "import_graph": import_graph,
        "diagnostics": diagnostics
    });
    
    if include_diagnostics && entry.is_some() {
        let entry_name = entry.unwrap();
        let comp = if let Some(ref b) = base {
            let p_abs = b.join(&entry_name).canonicalize().unwrap_or_else(|_| b.join(&entry_name));
            check_source(paths, None, Some(&p_abs.to_string_lossy()))
        } else {
            check_source(paths, sources.get(&entry_name).map(|x| x.as_str()), None)
        };
        
        match comp {
            Ok(comp_res) => {
                result.as_object_mut().unwrap().insert("compile".to_string(), serde_json::json!({
                    "ok": comp_res["ok"],
                    "diagnostics": comp_res["diagnostics"]
                }));
            }
            Err(e) => {
                result.as_object_mut().unwrap().insert("compile".to_string(), serde_json::json!({
                    "ok": serde_json::Value::Null,
                    "error": e
                }));
            }
        }
    }
    
    Ok(result)
}
