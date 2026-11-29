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

fn truncate_str(s: &str, limit: usize) -> String {
    if s.len() <= limit {
        s.to_string()
    } else {
        format!("{}\n... [truncated {} more chars]", &s[..limit], s.len() - limit)
    }
}

fn extract_diagnostics(stdout: &str, stderr: &str) -> Vec<String> {
    let mut msgs = Vec::new();
    for stream in &[stderr, stdout] {
        for line in stream.lines() {
            let s = line.trim();
            if s.is_empty() {
                continue;
            }
            let s_lower = s.to_lowercase();
            let keywords = [
                "error", "warning", "expected", "unexpected", "unknown",
                "undefined", "mismatch", "cannot", "invalid", "unsupported",
                "not found", "panic",
            ];
            if keywords.iter().any(|k| s_lower.contains(k)) {
                msgs.push(s.to_string());
            }
        }
    }
    if msgs.len() > 200 {
        msgs.truncate(200);
    }
    msgs
}

fn tempfile_dir(work_dir: &Path) -> Result<PathBuf, String> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = work_dir.join(format!("ikmcp_{}", now));
    std::fs::create_dir_all(&dir).map_err(|e| format!("failed to create temp dir: {}", e))?;
    Ok(dir)
}

/// `-O<n>` flag for an optimization level, validated to 0..=3.
fn opt_flag(level: Option<u64>) -> Result<Option<String>, String> {
    match level {
        None => Ok(None),
        Some(l) if l <= 3 => Ok(Some(format!("-O{}", l))),
        Some(l) => Err(format!("opt_level must be 0..3, got {}", l)),
    }
}

pub fn compile_source(
    paths: &Paths,
    source: Option<&str>,
    path: Option<&str>,
    target: Option<&str>,
    emit: &str,
    report: bool,
    opt_level: Option<u64>,
) -> Result<serde_json::Value, String> {
    if !matches!(emit, "hex" | "ir" | "asm") {
        return Err(format!("emit must be 'hex', 'ir' or 'asm', got '{}'", emit));
    }
    let opt = opt_flag(opt_level)?;
    let ik8b_bin = paths.ik8b_bin.as_ref().ok_or("ik8b binary not found")?;
    let work_dir = paths.ik8b_root.as_ref().cloned().unwrap_or_else(std::env::temp_dir);
    
    let mut is_temp = false;
    let mut temp_dir_path = None;
    let src_file_path = if let Some(p) = path {
        let mut p_buf = PathBuf::from(p);
        if !p_buf.is_absolute() {
            p_buf = work_dir.join(p_buf);
        }
        if !p_buf.is_file() {
            return Err(format!("source file not found: {}", p));
        }
        p_buf
    } else if let Some(src) = source {
        let mut full_src = src.to_string();
        let target_re = Regex::new(r"(?m)^\s*target\s+\S+").unwrap();
        if let Some(t) = target {
            if !target_re.is_match(src) {
                full_src = format!("target {}\n{}", t, src);
            }
        }
        
        let temp_dir = tempfile_dir(&work_dir)?;
        let f_path = temp_dir.join("prog.ik");
        std::fs::write(&f_path, full_src).map_err(|e| format!("failed to write temp source: {}", e))?;
        temp_dir_path = Some(temp_dir);
        is_temp = true;
        f_path
    } else {
        return Err("either `source` or `path` is required".to_string());
    };
    
    let out_file_path = src_file_path.with_extension("hex");
    let eep_file_path = src_file_path.with_extension("eep");

    let mut args = vec![
        "build".to_string(),
        src_file_path.to_string_lossy().into_owned(),
        "-o".to_string(),
        out_file_path.to_string_lossy().into_owned(),
        "--emit".to_string(),
        emit.to_string(),
    ];
    if report {
        args.push("--report".to_string());
    }
    if let Some(o) = opt {
        args.push(o);
    }

    let output = Command::new(ik8b_bin)
        .args(&args)
        .current_dir(&work_dir)
        .output()
        .map_err(|e| format!("failed to execute ik8b: {}", e))?;
        
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    
    // `--emit ir` / `--emit asm` print the artifact to stdout; only `hex`
    // writes a file (plus the `.eep` EEPROM image when the program has
    // initialized `eeprom` variables).
    let artifact = if emit != "hex" {
        if output.status.success() { stdout.clone() } else { String::new() }
    } else if out_file_path.is_file() {
        std::fs::read_to_string(&out_file_path).unwrap_or_default()
    } else {
        String::new()
    };
    let eeprom_artifact = if emit == "hex" && eep_file_path.is_file() {
        std::fs::read_to_string(&eep_file_path).ok()
    } else {
        None
    };
    
    let diagnostics = extract_diagnostics(&stdout, &stderr);
    
    if is_temp {
        if let Some(td) = temp_dir_path {
            let _ = std::fs::remove_dir_all(td);
        }
    }
    
    Ok(serde_json::json!({
        "ok": output.status.success(),
        "returncode": output.status.code().unwrap_or(-1),
        "emit": emit,
        "stdout": truncate_str(&stdout, 60000),
        "stderr": truncate_str(&stderr, 60000),
        "artifact": truncate_str(&artifact, 60000),
        "eeprom_artifact": eeprom_artifact,
        "diagnostics": diagnostics,
    }))
}

pub fn check_source(paths: &Paths, source: Option<&str>, path: Option<&str>) -> Result<serde_json::Value, String> {
    let r = compile_source(paths, source, path, None, "hex", false, None)?;
    Ok(serde_json::json!({
        "ok": r["ok"],
        "returncode": r["returncode"],
        "diagnostics": r["diagnostics"],
        "stdout": r["stdout"],
        "stderr": r["stderr"]
    }))
}

/// Options of one simulator run (`ik_simulate`).
#[derive(Default)]
pub struct SimOptions {
    pub trace: bool,
    pub dump: bool,
    pub limit: Option<u64>,
    /// Data addresses to print at exit (each `--peek`).
    pub peek: Vec<String>,
    pub peek_len: Option<u64>,
    /// `ADDR=VAL` data bytes preset before running (hex-image mode only).
    pub poke: Vec<String>,
    /// EEPROM image (`.eep`) to load before running (hex-image mode only).
    pub eeprom_path: Option<String>,
    /// Optimization level for source mode.
    pub opt_level: Option<u64>,
    pub irq: Vec<u64>,
    pub irq_at: Vec<String>,
    pub irq_every: Vec<String>,
}

/// The machine-readable summary lines of a run: instructions, cycles, the
/// lowest stack pointer (`MinSP`, hex-image mode) and R16.
fn run_summary(stdout: &str) -> serde_json::Value {
    let grab = |re: &str| Regex::new(re).unwrap().captures(stdout).map(|c| c[1].to_string());
    let num = |s: Option<String>| s.and_then(|v| v.parse::<u64>().ok());
    let hex = |s: Option<String>| s.and_then(|v| u64::from_str_radix(&v, 16).ok());
    let instructions = num(grab(r"(?m)^Instructions = (\d+)"))
        .or_else(|| num(grab(r"\((\d+) instructions executed\)")));
    let cycles = num(grab(r"(?m)^Cycles = (\d+)"))
        .or_else(|| num(grab(r"completed after (\d+) cycles")));
    serde_json::json!({
        "instructions": instructions,
        "cycles": cycles,
        "min_sp": hex(grab(r"(?m)^MinSP = 0x([0-9A-Fa-f]+)")),
        "r16": hex(grab(r"(?m)^R16 = 0x([0-9A-Fa-f]+)")),
        "did_not_halt": stdout.contains("SIMULATION DID NOT HALT"),
    })
}

pub fn simulate(
    paths: &Paths,
    source: Option<&str>,
    path: Option<&str>,
    hex_path: Option<&str>,
    target: Option<&str>,
    mcu: Option<&str>,
    opts: SimOptions,
) -> Result<serde_json::Value, String> {
    let ik8b_bin = paths.ik8b_bin.as_ref().ok_or("ik8b binary not found")?;
    let work_dir = paths.ik8b_root.as_ref().cloned().unwrap_or_else(std::env::temp_dir);
    let SimOptions { trace, dump, limit, peek, peek_len, poke, eeprom_path, opt_level, irq, irq_at, irq_every } = opts;
    let opt = opt_flag(opt_level)?;

    let mut sim_opts = Vec::new();
    if trace {
        sim_opts.push("--trace".to_string());
    }
    if dump {
        sim_opts.push("--dump".to_string());
    }
    if let Some(l) = limit {
        sim_opts.push("--limit".to_string());
        sim_opts.push(l.to_string());
    }
    for p in &peek {
        sim_opts.push("--peek".to_string());
        sim_opts.push(p.to_string());
    }
    if let Some(pl) = peek_len {
        sim_opts.push("--peek-len".to_string());
        sim_opts.push(pl.to_string());
    }
    for v in &irq {
        sim_opts.push("--irq".to_string());
        sim_opts.push(v.to_string());
    }
    for v in &irq_at {
        sim_opts.push("--irq-at".to_string());
        sim_opts.push(v.clone());
    }
    for v in &irq_every {
        sim_opts.push("--irq-every".to_string());
        sim_opts.push(v.clone());
    }
    
    if let Some(hp) = hex_path {
        let mut hp_buf = PathBuf::from(hp);
        if !hp_buf.is_absolute() {
            hp_buf = work_dir.join(hp_buf);
        }
        if !hp_buf.is_file() {
            return Err(format!("hex file not found: {}", hp));
        }
        let mcu_val = mcu.ok_or("`mcu` is required when simulating a .hex image")?;
        
        let mut args = vec![
            "sim".to_string(),
            hp_buf.to_string_lossy().into_owned(),
            "--mcu".to_string(),
            mcu_val.to_string(),
        ];
        args.extend(sim_opts);
        for p in &poke {
            args.push("--poke".to_string());
            args.push(p.clone());
        }
        if let Some(e) = &eeprom_path {
            let mut e_buf = PathBuf::from(e);
            if !e_buf.is_absolute() {
                e_buf = work_dir.join(e_buf);
            }
            if !e_buf.is_file() {
                return Err(format!("EEPROM image not found: {}", e));
            }
            args.push("--eeprom".to_string());
            args.push(e_buf.to_string_lossy().into_owned());
        }
        
        let output = Command::new(ik8b_bin)
            .args(&args)
            .current_dir(&work_dir)
            .output()
            .map_err(|e| format!("failed to execute simulator: {}", e))?;
            
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        
        return Ok(serde_json::json!({
            "ok": output.status.success(),
            "returncode": output.status.code().unwrap_or(-1),
            "mode": "sim",
            "halted_illegal_opcode": output.status.code() == Some(2),
            "summary": run_summary(&stdout),
            "stdout": truncate_str(&stdout, 60000),
            "stderr": truncate_str(&stderr, 60000),
            "diagnostics": extract_diagnostics(&stdout, &stderr),
        }));
    }
    
    let mut is_temp = false;
    let mut temp_dir_path = None;
    let src_file_path = if let Some(p) = path {
        let mut p_buf = PathBuf::from(p);
        if !p_buf.is_absolute() {
            p_buf = work_dir.join(p_buf);
        }
        if !p_buf.is_file() {
            return Err(format!("source file not found: {}", p));
        }
        p_buf
    } else if let Some(src) = source {
        let mut full_src = src.to_string();
        let target_re = Regex::new(r"(?m)^\s*target\s+\S+").unwrap();
        if let Some(t) = target {
            if !target_re.is_match(src) {
                full_src = format!("target {}\n{}", t, src);
            }
        }
        
        let temp_dir = tempfile_dir(&work_dir)?;
        let f_path = temp_dir.join("prog.ik");
        std::fs::write(&f_path, full_src).map_err(|e| format!("failed to write temp source: {}", e))?;
        temp_dir_path = Some(temp_dir);
        is_temp = true;
        f_path
    } else {
        return Err("either `source` or `path` is required".to_string());
    };
    
    if !poke.is_empty() || eeprom_path.is_some() {
        return Err("`poke` and `eeprom_path` apply to a `hex_path` run; a source run loads the program's own EEPROM image".to_string());
    }
    let mut args = vec![
        "run".to_string(),
        src_file_path.to_string_lossy().into_owned(),
    ];
    if let Some(o) = opt {
        args.push(o);
    }
    args.extend(sim_opts);
    
    let output = Command::new(ik8b_bin)
        .args(&args)
        .current_dir(&work_dir)
        .output()
        .map_err(|e| format!("failed to execute simulator: {}", e))?;
        
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    
    if is_temp {
        if let Some(td) = temp_dir_path {
            let _ = std::fs::remove_dir_all(td);
        }
    }
    
    Ok(serde_json::json!({
        "ok": output.status.success(),
        "returncode": output.status.code().unwrap_or(-1),
        "mode": "run",
        "halted_illegal_opcode": output.status.code() == Some(2),
        "summary": run_summary(&stdout),
        "stdout": truncate_str(&stdout, 60000),
        "stderr": truncate_str(&stderr, 60000),
        "diagnostics": extract_diagnostics(&stdout, &stderr),
    }))
}

pub fn run_devices(paths: &Paths, filter_str: Option<&str>) -> Result<Vec<serde_json::Value>, String> {
    let ik8b_bin = paths.ik8b_bin.as_ref().ok_or("ik8b binary not found")?;
    let work_dir = paths.ik8b_root.as_ref().cloned().unwrap_or_else(std::env::temp_dir);
    
    let output = Command::new(ik8b_bin)
        .arg("devices")
        .current_dir(&work_dir)
        .output()
        .map_err(|e| format!("failed to execute ik8b devices: {}", e))?;
        
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut rows = Vec::new();
    let dev_re = Regex::new(r"^(\S+)\s+(\S+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(0x[0-9A-Fa-f]+)\s*$").unwrap();
    
    for line in stdout.lines() {
        if let Some(caps) = dev_re.captures(line) {
            let core = caps[1].to_string();
            let name = caps[2].to_string();
            let sram: u64 = caps[3].parse().unwrap_or(0);
            let flash: u64 = caps[4].parse().unwrap_or(0);
            let eeprom: u64 = caps[5].parse().unwrap_or(0);
            let sram_start = caps[6].to_string();
            
            rows.push(serde_json::json!({
                "core": core,
                "name": name,
                "sram": sram,
                "flash": flash,
                "eeprom": eeprom,
                "sram_start": sram_start,
            }));
        }
    }
    
    if let Some(f) = filter_str {
        let f_lower = f.to_lowercase();
        rows.retain(|r| {
            let name = r["name"].as_str().unwrap_or("").to_lowercase();
            let core = r["core"].as_str().unwrap_or("").to_lowercase();
            name.contains(&f_lower) || core == f_lower
        });
    }
    
    Ok(rows)
}
