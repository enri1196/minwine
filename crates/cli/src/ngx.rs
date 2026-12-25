//! NVIDIA NGX host-driver DLLs (`_nvngx.dll`, `nvngx.dll`): linked into the
//! prefix's `System32` when the host NVIDIA driver provides them, matching
//! `fsr::link_into` (D1022). The runtime hides them on hosts without an NVIDIA
//! card under NVIDIA's kernel driver (D848) and in a run with DLSS turned off
//! (D1269).

use std::fs;
use std::io;
use std::path::Path;

/// The NGX libraries the host NVIDIA Linux driver installs for Windows PE
/// guests.
pub const DLLS: [&str; 2] = ["_nvngx.dll", "nvngx.dll"];

/// Keep each prefix `system32/<dll>` a link to `ngx_dir/<dll>` when present,
/// or remove minwine's stale link when absent. Any regular file of that name
/// in the prefix is the user's own and stays untouched.
pub fn link_into(system32: &Path, ngx_dir: Option<&Path>) -> io::Result<Vec<String>> {
    let mut notes = Vec::new();
    for dll in DLLS {
        let source = ngx_dir.map(|d| d.join(dll)).filter(|p| p.is_file());
        if let Some(line) = link_one(system32, dll, source.as_deref())? {
            notes.push(line);
        }
    }
    Ok(notes)
}

fn link_one(system32: &Path, dll: &str, source: Option<&Path>) -> io::Result<Option<String>> {
    let entry =
        fs::read_dir(system32)?.flatten().find(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(dll)));
    let link = entry.as_ref().map(|e| e.path());
    let is_link = entry.as_ref().is_some_and(|e| e.file_type().is_ok_and(|t| t.is_symlink()));
    match (link, source) {
        (Some(path), _) if !is_link => Ok(source.map(|_| format!("ngx: kept the prefix's own {}", path.display()))),
        (Some(path), Some(p)) if fs::read_link(&path).is_ok_and(|t| t == p) => Ok(None),
        (Some(path), Some(p)) => {
            fs::remove_file(&path)?;
            std::os::unix::fs::symlink(p, system32.join(dll))?;
            Ok(Some(format!("ngx: System32\\{dll} now links to {}", p.display())))
        }
        (None, Some(p)) => {
            std::os::unix::fs::symlink(p, system32.join(dll))?;
            Ok(Some(format!("ngx: System32\\{dll} links to {}", p.display())))
        }
        (Some(path), None) => {
            fs::remove_file(&path)?;
            Ok(Some(format!("ngx: removed System32\\{dll}: host driver provides none")))
        }
        (None, None) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("minwine-ngx-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn links_updates_keeps_user_files_and_cleans_up() {
        let root = tmp("links");
        let sys32 = root.join("system32");
        let drv1 = root.join("drv1");
        let drv2 = root.join("drv2");
        fs::create_dir_all(&sys32).unwrap();
        fs::create_dir_all(&drv1).unwrap();
        fs::create_dir_all(&drv2).unwrap();
        fs::write(drv1.join("_nvngx.dll"), b"MZ1").unwrap();
        fs::write(drv1.join("nvngx.dll"), b"MZ1").unwrap();
        fs::write(drv2.join("_nvngx.dll"), b"MZ2").unwrap();

        // First link creates both symlinks.
        let notes = link_into(&sys32, Some(&drv1)).unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!(fs::read_link(sys32.join("_nvngx.dll")).unwrap(), drv1.join("_nvngx.dll"));
        assert_eq!(fs::read_link(sys32.join("nvngx.dll")).unwrap(), drv1.join("nvngx.dll"));

        // Second link with same targets is a quiet no-op.
        assert!(link_into(&sys32, Some(&drv1)).unwrap().is_empty());

        // Switching driver folder updates _nvngx.dll and removes stale nvngx.dll.
        let notes = link_into(&sys32, Some(&drv2)).unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!(fs::read_link(sys32.join("_nvngx.dll")).unwrap(), drv2.join("_nvngx.dll"));
        assert!(!sys32.join("nvngx.dll").exists());

        // User-placed regular file is preserved.
        fs::write(sys32.join("nvngx.dll"), b"USER").unwrap();
        let notes = link_into(&sys32, Some(&drv1)).unwrap();
        assert!(notes.iter().any(|l| l.contains("kept the prefix's own")));
        assert_eq!(fs::read(sys32.join("nvngx.dll")).unwrap(), b"USER");

        // Removing host driver removes minwine's symlink but leaves the user file.
        let notes = link_into(&sys32, None).unwrap();
        assert_eq!(notes.len(), 1);
        assert!(!sys32.join("_nvngx.dll").exists());
        assert_eq!(fs::read(sys32.join("nvngx.dll")).unwrap(), b"USER");

        let _ = fs::remove_dir_all(&root);
    }
}
