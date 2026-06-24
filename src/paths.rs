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

pub struct Paths {
    pub ikmcp_root: PathBuf,
    pub ikide_root: Option<PathBuf>,
    pub ik8b_root: Option<PathBuf>,
    pub ik8b_bin: Option<PathBuf>,
    pub ikide_bin: Option<PathBuf>,
}

fn find_ikmcp_root() -> PathBuf {
    if let Ok(p) = std::env::var("IKMCP_ROOT") {
        return PathBuf::from(p);
    }
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("Cargo.toml").exists() {
            return cwd;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut p = exe.as_path();
        while let Some(parent) = p.parent() {
            if parent.join("Cargo.toml").exists() {
                return parent.to_path_buf();
            }
            p = parent;
        }
    }
    PathBuf::from(".")
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = path.metadata() {
        meta.permissions().mode() & 0o111 != 0
    } else {
        false
    }
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    true
}

fn which(name: &str) -> Option<PathBuf> {
    let path_val = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_val) {
        let p = dir.join(name);
        if p.is_file() && is_executable(&p) {
            return Some(p);
        }
    }
    None
}

pub fn resolve_paths() -> Paths {
    let ikmcp_root = find_ikmcp_root();
    
    let ikide_root = if let Ok(val) = std::env::var("IKIDE_ROOT") {
        let p = PathBuf::from(val);
        if p.exists() { Some(p) } else { None }
    } else {
        let p = ikmcp_root.join("tools").join("ikide");
        if p.exists() { Some(p) } else { None }
    };
    
    let ik8b_root = if let Ok(val) = std::env::var("IK8B_ROOT") {
        let p = PathBuf::from(val);
        if p.exists() { Some(p) } else if let Some(ref r) = ikide_root {
            let p2 = r.join("tools").join("ik8b");
            if p2.exists() { Some(p2) } else { None }
        } else {
            None
        }
    } else if let Some(ref r) = ikide_root {
        let p = r.join("tools").join("ik8b");
        if p.exists() { Some(p) } else { None }
    } else {
        None
    };

    let ik8b_bin = if let Ok(val) = std::env::var("IK8B_BIN") {
        Some(PathBuf::from(val))
    } else if let Some(ref r) = ik8b_root {
        let candidates = [
            r.join("ik8b"),
            r.join("target").join("release").join("ik8b"),
            r.join("target").join("debug").join("ik8b"),
        ];
        candidates.into_iter().find(|p| p.is_file() && is_executable(p))
            .or_else(|| which("ik8b"))
    } else {
        which("ik8b")
    };

    let ikide_bin = if let Ok(val) = std::env::var("IKIDE_BIN") {
        Some(PathBuf::from(val))
    } else if let Some(ref r) = ikide_root {
        let candidates = [
            r.join("ikide"),
            r.join("target").join("release").join("ikide"),
            r.join("target").join("debug").join("ikide"),
        ];
        candidates.into_iter().find(|p| p.is_file() && is_executable(p))
            .or_else(|| which("ikide"))
    } else {
        which("ikide")
    };

    Paths {
        ikmcp_root,
        ikide_root,
        ik8b_root,
        ik8b_bin,
        ikide_bin,
    }
}
