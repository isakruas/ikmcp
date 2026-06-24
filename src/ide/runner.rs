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
use std::process::Command;
use regex::Regex;
use crate::paths::Paths;

fn tempfile_dir(work_dir: &Path) -> Result<PathBuf, String> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = work_dir.join(format!("ikmcp_{}", now));
    std::fs::create_dir_all(&dir).map_err(|e| format!("failed to create temp dir: {}", e))?;
    Ok(dir)
}

fn truncate_str(s: &str, limit: usize) -> String {
    if s.len() <= limit {
        s.to_string()
    } else {
        format!("{}\n... [truncated {} more chars]", &s[..limit], s.len() - limit)
    }
}

pub fn run_tests(
    paths: &Paths,
    workspace: Option<&str>,
    program: Option<&str>,
    program_name: &str,
    test: Option<&str>,
    test_name: &str,
    devices: Option<Vec<serde_json::Value>>,
    mcu: Option<&str>,
) -> Result<serde_json::Value, String> {
    let ikide_bin = paths.ikide_bin.as_ref().ok_or("ikide binary not found")?;
    let work_dir = paths.ikide_root.as_ref().cloned().unwrap_or_else(std::env::temp_dir);
    
    let mut is_temp = false;
    let mut temp_dir_path = None;
    
    let ws_path = if let Some(ws) = workspace {
        let mut p = PathBuf::from(ws);
        if !p.is_absolute() {
            p = std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(p);
        }
        if !p.is_dir() {
            return Err(format!("workspace not found: {}", ws));
        }
        if !p.join("tests").is_dir() {
            return Err(format!("workspace has no tests/ directory: {}", ws));
        }
        p
    } else {
        let prog_val = program.ok_or("provide a `workspace`, or both `program` and `test`")?;
        let test_val = test.ok_or("provide a `workspace`, or both `program` and `test`")?;
        
        let temp_dir = tempfile_dir(&std::env::temp_dir())?;
        
        std::fs::write(temp_dir.join(program_name), prog_val)
            .map_err(|e| format!("failed to write temp program: {}", e))?;
            
        let tests_dir = temp_dir.join("tests");
        std::fs::create_dir_all(&tests_dir).map_err(|e| format!("failed to create temp tests dir: {}", e))?;
        std::fs::write(tests_dir.join(test_name), test_val)
            .map_err(|e| format!("failed to write temp test: {}", e))?;
            
        if let Some(devs) = devices {
            let devices_dir = temp_dir.join("devices");
            std::fs::create_dir_all(&devices_dir).map_err(|e| format!("failed to create temp devices dir: {}", e))?;
            for d in devs {
                if let (Some(name), Some(source)) = (d.get("name").and_then(|n| n.as_str()), d.get("source").and_then(|s| s.as_str())) {
                    let name_clean = name.trim_end_matches(".rhai");
                    std::fs::write(devices_dir.join(format!("{}.rhai", name_clean)), source)
                        .map_err(|e| format!("failed to write temp device {}: {}", name, e))?;
                }
            }
        }
        
        temp_dir_path = Some(temp_dir.clone());
        is_temp = true;
        temp_dir
    };
    
    let mut args = vec![
        "test".to_string(),
        ws_path.to_string_lossy().into_owned(),
    ];
    if let Some(m) = mcu {
        args.push("--mcu".to_string());
        args.push(m.to_string());
    }
    
    let output = Command::new(ikide_bin)
        .args(&args)
        .current_dir(&work_dir)
        .output()
        .map_err(|e| format!("failed to execute ikide test: {}", e))?;
        
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    
    let text = format!("{}\n{}", stdout, stderr);
    
    let re_pass_word = Regex::new(r"\bPASS\b").unwrap();
    let re_fail_word = Regex::new(r"\bFAIL\b").unwrap();
    let mut passed = re_pass_word.find_iter(&text).count();
    let mut failed = re_fail_word.find_iter(&text).count();
    
    let re_summary = Regex::new(r"(?i)(\d+)\s+pass(?:ed)?.*?(\d+)\s+fail(?:ed)?").unwrap();
    if let Some(caps) = re_summary.captures(&text) {
        passed = caps[1].parse().unwrap_or(passed);
        failed = caps[2].parse().unwrap_or(failed);
    }
    
    if is_temp {
        if let Some(td) = temp_dir_path {
            let _ = std::fs::remove_dir_all(td);
        }
    }
    
    Ok(serde_json::json!({
        "ok": output.status.success(),
        "returncode": output.status.code().unwrap_or(-1),
        "passed": passed,
        "failed": failed,
        "report": truncate_str(&stdout, 60000),
        "stderr": truncate_str(&stderr, 60000),
    }))
}
