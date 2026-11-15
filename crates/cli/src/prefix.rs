//! Persistent prefix initialization and host/DOS path translation (D97).
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub struct Prefix {
    pub drive_c: PathBuf,
    pub user: String,
    system32: PathBuf,
}

pub fn default_path(home: Option<PathBuf>) -> io::Result<PathBuf> {
    let home =
        home.filter(|p| p.is_absolute()).ok_or_else(|| io::Error::other("cannot resolve HOME; pass --prefix DIR"))?;
    Ok(home.join(".local/share/minwine/prefix"))
}

fn valid_component(name: &str) -> bool {
    let device = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let numbered =
        |p: &str| device.len() == 4 && device.starts_with(p) && (b'1'..=b'9').contains(&device.as_bytes()[3]);
    !name.is_empty()
        && !matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !numbered("COM")
        && !numbered("LPT")
        && name != "."
        && name != ".."
        && !name.ends_with(['.', ' '])
        && name.encode_utf16().count() <= 255
        && !name.chars().any(|c| c < ' ' || r#"<>:"/\|?*"#.contains(c))
}

/// Reuse existing Windows-spelled directories, including case variants.
fn ensure_dir(base: &Path, relative: &str) -> io::Result<PathBuf> {
    let mut dir = base.to_path_buf();
    for part in relative.split('/') {
        let mut names = fs::read_dir(&dir)?.map(|e| e.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>()?;
        names.sort();
        let name = names
            .iter()
            .find(|n| n.to_str() == Some(part))
            .or_else(|| names.iter().find(|n| n.to_str().is_some_and(|n| n.eq_ignore_ascii_case(part))));
        dir.push(name.map_or_else(|| part.into(), |n| n.clone()));
        fs::create_dir_all(&dir)?;
    }
    Ok(dir)
}

/// Is there a file `name` in `dir`, in any case?
fn present(dir: &Path, name: &str) -> io::Result<bool> {
    Ok(fs::read_dir(dir)?
        .any(|e| e.is_ok_and(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))))
}

/// Publish `bytes` as `dir/name` completely or not at all: a temporary
/// file linked into place, so concurrent launchers never see a partial
/// file and an existing one stays.
fn publish(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stamp =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
    let temp =
        dir.join(format!(".minwine-install-{}-{stamp}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        match fs::hard_link(&temp, dir.join(name)) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            other => other,
        }
    })();
    let _ = fs::remove_file(&temp);
    result
}

/// The built-in assembly store's manifests (D316), where missing. A
/// failure does not stop the run: the resolver falls back to the same
/// built-in text.
fn write_store(drive_c: &Path) -> io::Result<()> {
    let dir = ensure_dir(drive_c, "Windows/WinSxS/Manifests")?;
    for (name, text) in manifest::store::FILES {
        if !present(&dir, name)? {
            publish(&dir, name, text.as_bytes())?;
        }
    }
    Ok(())
}

impl Prefix {
    pub fn new(path: &Path, user: Option<&str>) -> io::Result<Self> {
        let user = user.filter(|u| valid_component(u)).unwrap_or("minwine").to_string();
        let drive_c = path.join("drive_c");
        fs::create_dir_all(&drive_c)?;
        let system32 = ensure_dir(&drive_c, "Windows/System32")?;
        for dir in ["Windows/Temp", "ProgramData", "Program Files", "work"] {
            ensure_dir(&drive_c, dir)?;
        }
        ensure_dir(&drive_c, &format!("Users/{user}/AppData/Local/Temp"))?;
        // The registry store with its user identity (D304). A failure here
        // does not stop the run: the first registry access opens the store
        // again and reports the error to the program.
        let _ = registry::Store::create_if_missing(path, &user);
        let _ = write_store(&drive_c);
        Ok(Self { drive_c: drive_c.canonicalize()?, user, system32 })
    }

    /// Install complete copies only when the name is absent. Atomic link
    /// publication tolerates concurrent launchers; existing DLLs stay intact.
    pub fn install(&self, source: &Path) -> io::Result<()> {
        for name in ["ntdll.dll", "kernelbase.dll", "kernel32.dll", "user32.dll", "ucrtbase.dll", "msvcrt.dll"] {
            if present(&self.system32, name)? {
                continue;
            }
            let bytes = match fs::read(source.join(name)) {
                Ok(b) => b,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            publish(&self.system32, name, &bytes)?;
        }
        Ok(())
    }

    pub fn dos_path(&self, path: &Path) -> io::Result<String> {
        let path = path.canonicalize()?;
        let (drive, rest) = match path.strip_prefix(&self.drive_c) {
            Ok(rest) => ("C:", rest),
            Err(_) => ("Z:", path.strip_prefix("/").map_err(io::Error::other)?),
        };
        let mut out = drive.to_string();
        out.push('\\');
        let mut first = true;
        for part in rest {
            let name = part
                .to_str()
                .filter(|s| valid_component(s))
                .ok_or_else(|| io::Error::other("host path cannot be represented as a Windows path"))?;
            if !first {
                out.push('\\');
            }
            first = false;
            out.push_str(name);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_prefix_has_the_assembly_store_and_keeps_edited_files() {
        let base = std::env::temp_dir().join(format!("minwine-prefix-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let p = Prefix::new(&base, Some("tester")).unwrap();
        let dir = p.drive_c.join("Windows/WinSxS/Manifests");
        for (name, text) in manifest::store::FILES {
            assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), *text);
        }
        let first = dir.join(manifest::store::FILES[0].0);
        fs::write(&first, "edited").unwrap();
        Prefix::new(&base, Some("tester")).unwrap();
        assert_eq!(fs::read_to_string(&first).unwrap(), "edited", "an existing file stays");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn home_contract() {
        assert!(default_path(None).is_err());
        assert!(default_path(Some("".into())).is_err());
        assert!(default_path(Some("relative".into())).is_err());
        assert_eq!(
            default_path(Some("/home/test".into())).unwrap(),
            Path::new("/home/test/.local/share/minwine/prefix")
        );
    }

    #[test]
    fn existing_case_variants_and_unrepresentable_paths() {
        use std::os::unix::ffi::OsStringExt;
        let base = std::env::temp_dir().join(format!("minwine-prefix-case-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let system = base.join("drive_c/windows/system32");
        fs::create_dir_all(&system).unwrap();
        fs::write(system.join("NTDLL.DLL"), b"user version").unwrap();
        let p = Prefix::new(&base, Some("CON")).unwrap();
        p.install(&base.join("absent-source")).unwrap();
        assert_eq!(p.user, "minwine");
        assert!(!base.join("drive_c/Windows").exists());
        assert_eq!(fs::read(system.join("NTDLL.DLL")).unwrap(), b"user version");
        for name in [std::ffi::OsString::from("bad:name"), std::ffi::OsString::from_vec(vec![0xff])] {
            let path = base.join(name);
            fs::create_dir(&path).unwrap();
            assert!(p.dos_path(&path).is_err());
        }
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn concurrent_initialization_preserves_files_and_installs_complete_dlls() {
        let base = std::env::temp_dir().join(format!("minwine-prefix-unit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let source = base.join("source");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("ntdll.dll"), vec![0x42; 65536]).unwrap();
        let prefix = base.join("prefix");
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let p = Prefix::new(&prefix, Some("test")).unwrap();
                    p.install(&source).unwrap();
                    assert_eq!(fs::read(p.drive_c.join("Windows/System32/ntdll.dll")).unwrap(), vec![0x42; 65536]);
                });
            }
        });
        let p = Prefix::new(&prefix, Some("test")).unwrap();
        fs::write(p.drive_c.join("Windows/System32/USER32.DLL"), b"user").unwrap();
        fs::write(source.join("ntdll.dll"), b"new build").unwrap();
        fs::write(source.join("user32.dll"), b"build").unwrap();
        p.install(&source).unwrap();
        assert_eq!(fs::read(p.drive_c.join("Windows/System32/ntdll.dll")).unwrap(), vec![0x42; 65536]);
        assert!(!p.drive_c.join("Windows/System32/user32.dll").exists());
        assert_eq!(p.dos_path(&p.drive_c.join("Users/test")).unwrap(), r"C:\Users\test");
        assert!(p.dos_path(&source).unwrap().starts_with(r"Z:\"));
        assert_eq!(p.dos_path(Path::new("/")).unwrap(), r"Z:\");
        assert_eq!(Prefix::new(&prefix, Some("../invalid")).unwrap().user, "minwine");
        // One registry store, made once by the concurrent set-ups.
        let store = registry::Store::open(&prefix, "ignored").unwrap();
        assert!(store.sid().starts_with("S-1-5-21-"));
        let profile = format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{}", store.sid());
        let comps: Vec<Vec<u16>> = profile.split('\\').map(registry::utf16).collect();
        let refs: Vec<&[u16]> = comps.iter().map(Vec::as_slice).collect();
        let image = store
            .hive(registry::HiveKind::Machine)
            .read(|t| {
                let id = t.lookup(registry::ROOT, &refs)?;
                t.key(id)?.value(&registry::utf16("ProfileImagePath")).map(|v| v.data.clone())
            })
            .unwrap();
        assert_eq!(image, Some(registry::seed::sz(r"C:\Users\test")));
        drop(store);
        fs::remove_dir_all(base).unwrap();
    }
}
