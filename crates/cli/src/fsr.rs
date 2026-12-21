//! `minwine fsr4 install`: AMD's FSR 4 provider, `amdxcffx64.dll` 4.1.1,
//! pinned (D1022), behind our `amdxc64.dll`'s `IAmdExtFfxApi` (D1021).
//!
//! The DLL is AMD's, under AMD's driver licence, which grants no
//! redistribution: minwine never ships it. The user installs it into
//! minwine's per-user data directory, outside every prefix, and each run
//! links it into the prefix's `System32`; the runtime shows it there only
//! on a host with an AMD card, and hides it when a run turns the upgrade
//! off (`MINWINE_FSR_UPGRADE=0`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::Digest;

/// The provider's file name, in the data directory and in `System32`.
pub const DLL: &str = "amdxcffx64.dll";
/// The pinned version.
pub const VERSION: &str = "4.1.1";
/// The DLL's size and SHA-256 (D1022).
pub const DLL_SIZE: u64 = 65_657_608;
pub const DLL_SHA256: &str = "4e7dc37aebea3a90e3d3cc43e24cb2b54176b2535315f20dbe63b3b7cfc56b1e";
/// The download: an xz file of the DLL, its size and SHA-256 (D1022).
pub const XZ_URL: &str =
    "https://loathingKernel.github.io/proton-upscalers/amdxcffx64_v4.1.1_398EA93C15D554EFB7ECE1F4CD057554.xz";
pub const XZ_SIZE: u64 = 14_104_760;
pub const XZ_SHA256: &str = "5de9b6d9f5475a0f2622e4cbce88cde46c68929d9bd0bbc353c70056997bb771";

/// What the command says before it installs anything (D1022): the file,
/// its source, its size and AMD's licence.
pub fn notice(from: Option<&Path>) -> String {
    let source = match from {
        Some(p) => format!("the local file {}", p.display()),
        None => format!("{XZ_URL} (xz, {XZ_SIZE} bytes, SHA-256 {XZ_SHA256})"),
    };
    format!(
        "AMD FSR 4 provider {DLL} {VERSION} ({DLL_SIZE} bytes, SHA-256 {DLL_SHA256})\n\
         source: {source}\n\
         licence: a component of AMD's Windows display driver, under AMD's driver licence; minwine does not \
         redistribute it and installs it for this user only (D1022)"
    )
}

/// The installed provider's directory: `$HOME/.local/share/minwine/fsr4`.
pub fn data_dir(home: Option<PathBuf>) -> io::Result<PathBuf> {
    let home = home.filter(|p| p.is_absolute()).ok_or_else(|| io::Error::other("cannot resolve HOME"))?;
    Ok(home.join(".local/share/minwine/fsr4"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `bytes` are the pinned DLL: its size, then its SHA-256.
pub fn check_dll(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 != DLL_SIZE {
        return Err(format!("{} bytes, where the pinned {DLL} {VERSION} has {DLL_SIZE}", bytes.len()));
    }
    let sum = sha256_hex(bytes);
    if sum != DLL_SHA256 {
        return Err(format!("SHA-256 {sum}, where the pinned {DLL} {VERSION} has {DLL_SHA256}"));
    }
    Ok(())
}

/// Install `bytes`, checked against the pin, as `dir/amdxcffx64.dll`:
/// written to a temporary file and renamed into place. Returns its path.
pub fn install_bytes(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    check_dll(bytes).map_err(io::Error::other)?;
    fs::create_dir_all(dir)?;
    let target = dir.join(DLL);
    let temp = dir.join(format!(".{DLL}.{}", std::process::id()));
    let result = fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, &target));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map(|()| target)
}

/// The installed provider in `dir`, when there is a file of the pinned
/// size (the full hash was checked when it was installed).
pub fn installed(dir: &Path) -> Option<PathBuf> {
    let path = dir.join(DLL);
    fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == DLL_SIZE).then_some(path)
}

/// Keep the prefix's `system32/amdxcffx64.dll` a link to the installed
/// provider: made or corrected when one is installed, removed when none is
/// and the name is a link (minwine's). A regular file of that name is the
/// user's own and stays. Returns a line for the user when something
/// changed or was kept.
pub fn link_into(system32: &Path, provider: Option<&Path>) -> io::Result<Option<String>> {
    let entry =
        fs::read_dir(system32)?.flatten().find(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(DLL)));
    let link = entry.as_ref().map(|e| e.path());
    let is_link = entry.as_ref().is_some_and(|e| e.file_type().is_ok_and(|t| t.is_symlink()));
    match (link, provider) {
        (Some(path), _) if !is_link => {
            Ok(provider.map(|_| format!("fsr4: kept the prefix's own {} (D1022)", path.display())))
        }
        (Some(path), Some(p)) if fs::read_link(&path).is_ok_and(|t| t == p) => Ok(None),
        (Some(path), Some(p)) => {
            fs::remove_file(&path)?;
            std::os::unix::fs::symlink(p, system32.join(DLL))?;
            Ok(Some(format!("fsr4: System32\\{DLL} now links to {}", p.display())))
        }
        (None, Some(p)) => {
            std::os::unix::fs::symlink(p, system32.join(DLL))?;
            Ok(Some(format!("fsr4: System32\\{DLL} links to {} (D1021)", p.display())))
        }
        (Some(path), None) => {
            fs::remove_file(&path)?;
            Ok(Some(format!("fsr4: removed System32\\{DLL}: no provider is installed")))
        }
        (None, None) => Ok(None),
    }
}

/// `minwine fsr4 install [--from FILE]`.
pub fn install(from: Option<&Path>) -> std::process::ExitCode {
    use std::process::ExitCode;
    println!("{}", notice(from));
    let dir = match data_dir(std::env::var_os("HOME").map(PathBuf::from)) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("minwine: fsr4: {e}");
            return ExitCode::FAILURE;
        }
    };
    let Some(from) = from else {
        // D1022's download needs an xz decoder, and none is among minwine's
        // dependencies yet: that is a dependency decision still to make.
        eprintln!(
            "minwine: fsr4: downloading is not implemented yet: unpacking the xz file needs a decoder minwine does \
             not have. Install a copy you have with --from FILE (for example one unpacked with `xz -dk`); its \
             SHA-256 must be {DLL_SHA256}"
        );
        return ExitCode::from(3);
    };
    let bytes = match fs::read(from) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("minwine: fsr4: {}: {e}", from.display());
            return ExitCode::FAILURE;
        }
    };
    match install_bytes(&dir, &bytes) {
        Ok(path) => {
            println!("installed {}", path.display());
            println!(
                "each run on an AMD card shows it in the prefix's System32; MINWINE_FSR_UPGRADE=0 turns it off for a run"
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("minwine: fsr4: {}: {e}; nothing installed", from.display());
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("minwine-fsr-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// D1022: the notice names the file, the source, the size and AMD's
    /// licence, and the pin is the decision's.
    #[test]
    fn the_notice_and_the_pin() {
        let n = notice(None);
        for part in
            [DLL, VERSION, "65657608 bytes", DLL_SHA256, XZ_URL, "14104760 bytes", XZ_SHA256, "AMD's driver licence"]
        {
            assert!(n.contains(part), "{part}: {n}");
        }
        assert!(notice(Some(Path::new("/x/amdxcffx64.dll"))).contains("the local file /x/amdxcffx64.dll"));
        assert_eq!((DLL_SHA256.len(), XZ_SHA256.len()), (64, 64));
        assert_eq!(data_dir(Some("/home/u".into())).unwrap(), Path::new("/home/u/.local/share/minwine/fsr4"));
        assert!(data_dir(Some("relative".into())).is_err() && data_dir(None).is_err());
    }

    /// Only the pinned bytes are installed: another size, or the size with
    /// other bytes, is refused and leaves nothing.
    #[test]
    fn only_the_pinned_dll_is_installed() {
        let d = tmp("pin");
        assert!(check_dll(b"MZ").unwrap_err().contains("2 bytes"));
        let same_size = vec![0u8; DLL_SIZE as usize];
        assert!(check_dll(&same_size).unwrap_err().contains("SHA-256"));
        assert!(install_bytes(&d.join("fsr4"), &same_size).is_err());
        assert!(!d.join("fsr4").exists(), "nothing made for a refused copy");
        assert_eq!(installed(&d.join("fsr4")), None);
        let _ = fs::remove_dir_all(&d);
    }

    /// The real provider, when the machine has the verified copy (set
    /// MINWINE_TEST_FSR_DLL to its path): installed, and found.
    #[test]
    #[ignore = "needs AMD's amdxcffx64.dll 4.1.1"]
    fn the_pinned_dll_installs() {
        let src = std::env::var_os("MINWINE_TEST_FSR_DLL").expect("MINWINE_TEST_FSR_DLL");
        let d = tmp("real");
        let path = install_bytes(&d, &fs::read(src).unwrap()).unwrap();
        assert_eq!(installed(&d), Some(path));
        let _ = fs::remove_dir_all(&d);
    }

    /// D1022: the prefix's System32 links to the installed provider, the
    /// link follows it and goes when it is gone; the user's own file stays.
    #[test]
    fn the_prefix_links_to_the_installed_provider() {
        let d = tmp("link");
        let sys = d.join("System32");
        fs::create_dir_all(&sys).unwrap();
        let (a, b) = (d.join("a.dll"), d.join("b.dll"));
        assert_eq!(link_into(&sys, None).unwrap(), None);
        assert!(link_into(&sys, Some(&a)).unwrap().unwrap().contains("links to"));
        assert_eq!(fs::read_link(sys.join(DLL)).unwrap(), a);
        assert_eq!(link_into(&sys, Some(&a)).unwrap(), None, "unchanged");
        assert!(link_into(&sys, Some(&b)).unwrap().unwrap().contains("now links to"));
        assert_eq!(fs::read_link(sys.join(DLL)).unwrap(), b);
        assert!(link_into(&sys, None).unwrap().unwrap().contains("removed"));
        assert!(fs::symlink_metadata(sys.join(DLL)).is_err());
        fs::write(sys.join("AMDXCFFX64.DLL"), b"the user's").unwrap();
        assert!(link_into(&sys, Some(&a)).unwrap().unwrap().contains("kept"));
        assert_eq!(link_into(&sys, None).unwrap(), None);
        assert_eq!(fs::read(sys.join("AMDXCFFX64.DLL")).unwrap(), b"the user's");
        let _ = fs::remove_dir_all(&d);
    }
}
