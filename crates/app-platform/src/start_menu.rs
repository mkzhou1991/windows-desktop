//! Scan the per-user and all-users Start Menu folders for `.lnk` shortcuts
//! that can be shown in the Launchpad.

use std::fs;
use std::path::{Path, PathBuf};

/// A raw Start Menu shortcut (filtering/deduplication is done in app-core).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub name: String,
    pub path: String,
}

const MAX_DEPTH: usize = 5;
const MAX_SCAN: usize = 600;

/// Scan both Start Menu program folders. Missing directories are ignored.
pub fn scan_start_menu() -> Vec<Shortcut> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(program_data) = std::env::var_os("PROGRAMDATA") {
        roots.push(
            PathBuf::from(program_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }

    let mut out = Vec::new();
    for root in roots {
        collect_dir(&root, 0, &mut out);
        if out.len() >= MAX_SCAN {
            break;
        }
    }
    out
}

fn collect_dir(dir: &Path, depth: usize, out: &mut Vec<Shortcut>) {
    if depth > MAX_DEPTH || out.len() >= MAX_SCAN {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_SCAN {
            return;
        }
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_dir(&path, depth + 1, out);
        } else if file_type.is_file() && is_lnk(&path) {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some(full) = path.to_str() else {
                continue;
            };
            out.push(Shortcut {
                name: stem.trim().to_string(),
                path: full.to_string(),
            });
        }
    }
}

fn is_lnk(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("lnk"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lnk_extension_is_case_insensitive() {
        assert!(is_lnk(Path::new("App.lnk")));
        assert!(is_lnk(Path::new("App.LNK")));
        assert!(!is_lnk(Path::new("App.exe")));
        assert!(!is_lnk(Path::new("App")));
    }

    #[test]
    fn collect_dir_finds_shortcuts_recursively() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("One.lnk"), b"x").unwrap();
        fs::write(dir.path().join("ignore.txt"), b"x").unwrap();
        let sub = dir.path().join("Nested");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("Two.lnk"), b"x").unwrap();

        let mut out = Vec::new();
        collect_dir(dir.path(), 0, &mut out);
        let names: Vec<_> = out.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"One"));
        assert!(names.contains(&"Two"));
        assert!(!names.contains(&"ignore"));
    }
}
