//! Persistent prefix initialization and host/DOS path translation (D97).
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use shell::known::{self, Fixed};
use steam_abi::{BRIDGE_DLL, CLIENT_DLL, HELPER_EXE};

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

pub fn valid_component(name: &str) -> bool {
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

/// The built-in assembly store's manifests (D316), where missing, and
/// where a file still holds an older minwine's text (D605). A failure does
/// not stop the run: the resolver falls back to the same built-in text.
fn write_store(drive_c: &Path) -> io::Result<()> {
    let dir = ensure_dir(drive_c, "Windows/WinSxS/Manifests")?;
    for (name, text) in manifest::store::FILES {
        if !present(&dir, name)? {
            publish(&dir, name, text.as_bytes())?;
        } else if let Ok(old) = fs::read(dir.join(name))
            && manifest::store::SUPERSEDED.iter().any(|(n, t)| n == name && t.as_bytes() == old)
        {
            replace(&dir, name, text.as_bytes())?;
        }
    }
    Ok(())
}

/// Replace `dir/name` with `bytes` completely or not at all: a temporary
/// file renamed over it.
/// `dir/name` (any case) holding exactly `bytes`: published where missing,
/// replaced when it differs.
fn keep_equal(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let existing = fs::read_dir(dir)?
        .flatten()
        .find(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
        .map(|e| e.file_name());
    match existing {
        None => publish(dir, name, bytes),
        Some(n) if fs::read(dir.join(&n))? == bytes => Ok(()),
        Some(n) => replace(dir, n.to_str().unwrap_or(name), bytes),
    }
}

/// Whether `bytes` are a PE32+ x64 DLL, the user's Valve client library as
/// the loader will map it (D790).
pub fn is_pe32plus_dll(bytes: &[u8]) -> bool {
    pe::parse(bytes).is_ok_and(|image| image.is_dll && image.pe32plus && image.machine == pe::MACHINE_AMD64)
}

fn replace(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let temp = dir.join(format!(".minwine-replace-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let result = (|| {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, dir.join(name))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Where a fixed known folder lives below `drive_c`, for `user` (D326).
fn fixed_dir(f: Fixed, user: &str) -> Option<String> {
    Some(match f {
        Fixed::Profile => format!("Users/{user}"),
        Fixed::Public => "Users/Public".into(),
        Fixed::ProgramData => "ProgramData".into(),
        Fixed::UserProfiles => "Users".into(),
        Fixed::Windows => "Windows".into(),
        Fixed::System => "Windows/System32".into(),
        Fixed::SystemX86 => "Windows/SysWOW64".into(),
        Fixed::Fonts => "Windows/Fonts".into(),
        Fixed::Resources => "Windows/resources".into(),
        Fixed::LocalizedResources => "Windows/resources/0409".into(),
        Fixed::ProgramFiles => "Program Files".into(),
        Fixed::ProgramFilesX86 => "Program Files (x86)".into(),
        Fixed::CommonFiles => "Program Files/Common Files".into(),
        Fixed::CommonFilesX86 => "Program Files (x86)/Common Files".into(),
        Fixed::None => return None,
    })
}

/// The known folders a new Windows profile has (D326: the folders native
/// run r2's profile had), for `user` and the default user, made where
/// missing. Done once per prefix and user, then remembered by a marker
/// beside `drive_c`, so an existing prefix gains them on its next start.
fn known_folders(path: &Path, drive_c: &Path, user: &str) -> io::Result<()> {
    let marker = path.join(format!(".known-folders-1-{user}"));
    if marker.exists() {
        return Ok(());
    }
    // A profile the prefix links to (Proton's, D816) was made by its own
    // installation: it keeps the folders it has, and only the default
    // user's are made here.
    let linked = ensure_dir(drive_c, "Users")?
        .read_dir()?
        .filter_map(Result::ok)
        .find(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(user)))
        .is_some_and(|e| e.file_type().is_ok_and(|t| t.is_symlink()));
    let profiles: &[&str] = if linked { &["Default"] } else { &[user, "Default"] };
    // The User Shell Folders paths first, in their spelling (`Startup`,
    // where the folder table's default says `StartUp`); the table's
    // folders then reuse them, whatever their case.
    for (_, rel) in registry::seed::USER_SHELL_FOLDERS {
        for u in profiles {
            ensure_dir(drive_c, &format!("Users/{u}/{}", rel.replace('\\', "/")))?;
        }
    }
    for (_, var, rel) in registry::seed::COMMON_SHELL_FOLDERS {
        let base = if var == "PUBLIC" { "Users/Public" } else { "ProgramData" };
        let rel = rel.replace('\\', "/");
        ensure_dir(drive_c, &if rel.is_empty() { base.to_string() } else { format!("{base}/{rel}") })?;
    }
    for i in known::new_profile_folders() {
        let mut parts: Vec<&str> = Vec::new();
        let base = known::default_rel(i, |r| parts.push(r));
        // Only a profile folder depends on the user.
        let users: &[&str] = if base == Fixed::Profile { profiles } else { &[user] };
        for u in users {
            let Some(mut rel) = fixed_dir(base, u) else { continue };
            for p in &parts {
                rel.push('/');
                rel.push_str(&p.replace('\\', "/"));
            }
            ensure_dir(drive_c, &rel)?;
        }
    }
    fs::write(marker, b"")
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
        known_folders(path, &drive_c, &user)?;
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

    /// The Steam client bridge's DLLs and the `steam.exe` helper (D837) in
    /// `C:\Program Files (x86)\Steam`, Steam's default Windows folder
    /// (D787, D790). With `valve`, the
    /// bytes of the user's own Valve-signed `steamclient64.dll` (a PE32+
    /// x64 DLL), the folder gets a copy of it as `steamclient64.dll` and
    /// the bridge as `minwine_steamclient64.dll`: the loader maps Valve's
    /// image without running it and points its exports at the bridge.
    /// Without, the bridge is `steamclient64.dll` (D787). Each file is
    /// written where missing and replaced when it differs, so a Steam
    /// update or a new build is taken at the next launch. Returns whether
    /// Valve's copy is in place.
    pub fn install_steam_client(&self, source: &Path, valve: Option<&[u8]>) -> io::Result<bool> {
        const BRIDGE: &str = "steamclient64.dll";
        let bridge = fs::read(source.join(BRIDGE)).map_err(|e| {
            io::Error::other(format!("{}: {e} (run `cargo xtask guest-dlls`)", source.join(BRIDGE).display()))
        })?;
        let helper = fs::read(source.join(HELPER_EXE)).map_err(|e| {
            io::Error::other(format!("{}: {e} (run `cargo xtask guest-dlls`)", source.join(HELPER_EXE).display()))
        })?;
        let dir = ensure_dir(&self.drive_c, "Program Files (x86)/Steam")?;
        keep_equal(&dir, HELPER_EXE, &helper)?;
        match valve {
            Some(valve) => {
                keep_equal(&dir, CLIENT_DLL, valve)?;
                keep_equal(&dir, BRIDGE_DLL, &bridge)?;
                Ok(true)
            }
            None => {
                keep_equal(&dir, CLIENT_DLL, &bridge)?;
                Ok(false)
            }
        }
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
        // A file still holding an older minwine's text is rewritten (D605).
        let (old_name, old_text) = manifest::store::SUPERSEDED[0];
        fs::write(dir.join(old_name), old_text).unwrap();
        Prefix::new(&base, Some("tester")).unwrap();
        let now = manifest::store::FILES.iter().find(|(n, _)| *n == old_name).unwrap().1;
        assert_eq!(fs::read_to_string(dir.join(old_name)).unwrap(), now);
        assert!(now.contains("version=\"6.0.26100.8037\"") && old_text.contains("version=\"6.0.19041.1\""));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_new_prefix_has_the_known_folders_of_a_new_profile() {
        let base = std::env::temp_dir().join(format!("minwine-prefix-known-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        // An existing prefix made before them: no known folders yet.
        fs::create_dir_all(base.join("drive_c/Users/tester/Documents")).unwrap();
        Prefix::new(&base, Some("tester")).unwrap();
        let c = base.join("drive_c");
        for d in [
            "Users/tester/AppData/Roaming/Microsoft/Windows/SendTo",
            "Users/tester/AppData/LocalLow",
            "Users/tester/Downloads",
            "Users/tester/Saved Games",
            "Users/Default/Desktop",
            "Users/Public/Music",
            "ProgramData/Microsoft/Windows/Start Menu/Programs/Startup",
            "Program Files (x86)/Common Files",
            "Windows/Fonts",
        ] {
            assert!(c.join(d).is_dir(), "{d}");
        }
        // Not made: library files, the localized resources, Sample Music.
        assert!(!c.join("Users/tester/AppData/Roaming/Microsoft/Windows/Libraries/Documents.library-ms").exists());
        assert!(!c.join("Windows/resources/0409").exists());
        // A folder the user removed stays removed.
        fs::remove_dir(c.join("Users/tester/Downloads")).unwrap();
        Prefix::new(&base, Some("tester")).unwrap();
        assert!(!c.join("Users/tester/Downloads").exists());
        fs::remove_dir_all(&base).unwrap();
        // A profile the prefix links to (D816) gains only its Temp folder;
        // the default user's folders and the common ones are made.
        let other = base.with_extension("linked-profile");
        let _ = fs::remove_dir_all(&other);
        fs::create_dir_all(other.join("steamuser")).unwrap();
        fs::create_dir_all(base.join("drive_c/Users")).unwrap();
        std::os::unix::fs::symlink(other.join("steamuser"), base.join("drive_c/Users/steamuser")).unwrap();
        Prefix::new(&base, Some("steamuser")).unwrap();
        let mut made: Vec<_> = walk(&other.join("steamuser"));
        made.sort();
        assert_eq!(made, ["AppData", "AppData/Local", "AppData/Local/Temp"]);
        assert!(c.join("Users/Default/Saved Games").is_dir() && c.join("Users/Public/Documents").is_dir());
        assert!(c.join("ProgramData/Microsoft/Windows/Start Menu/Programs/Startup").is_dir());
        let _ = [&base, &other].map(fs::remove_dir_all);
    }

    fn walk(d: &Path) -> Vec<String> {
        let mut out = Vec::new();
        for e in fs::read_dir(d).unwrap().map(Result::unwrap) {
            out.push(e.file_name().to_string_lossy().into_owned());
            if e.file_type().unwrap().is_dir() {
                let sub = e.file_name().to_string_lossy().into_owned();
                out.extend(walk(&e.path()).into_iter().map(|n| format!("{sub}/{n}")));
            }
        }
        out
    }

    #[test]
    fn the_steam_client_dll_follows_the_build() {
        let base = std::env::temp_dir().join(format!("minwine-prefix-steam-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let p = Prefix::new(&base, Some("tester")).unwrap();
        let source = base.join("build");
        fs::create_dir_all(&source).unwrap();
        assert!(p.install_steam_client(&source, None).is_err(), "a missing build is an error");
        fs::write(source.join("steamclient64.dll"), b"one").unwrap();
        assert!(p.install_steam_client(&source, None).is_err(), "so is a build without the helper");
        fs::write(source.join("steam.exe"), b"helper").unwrap();
        assert!(!p.install_steam_client(&source, None).unwrap());
        let dir = p.drive_c.join("Program Files (x86)/Steam");
        let dll = dir.join("steamclient64.dll");
        assert_eq!(fs::read(&dll).unwrap(), b"one");
        assert_eq!(fs::read(dir.join("steam.exe")).unwrap(), b"helper", "D837: the helper beside the client");
        fs::write(source.join("steamclient64.dll"), b"two").unwrap();
        p.install_steam_client(&source, None).unwrap();
        assert_eq!(fs::read(&dll).unwrap(), b"two", "a newer build replaces it");
        // D790: Valve's copy at the client path, the bridge beside it.
        assert!(p.install_steam_client(&source, Some(b"valve")).unwrap());
        assert_eq!(fs::read(&dll).unwrap(), b"valve");
        assert_eq!(fs::read(dir.join("minwine_steamclient64.dll")).unwrap(), b"two");
        assert!(p.install_steam_client(&source, Some(b"valve 2")).unwrap());
        assert_eq!(fs::read(&dll).unwrap(), b"valve 2", "a Steam update is taken at the next launch");
        assert!(!is_pe32plus_dll(b"valve"));
        fs::remove_dir_all(base).unwrap();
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
