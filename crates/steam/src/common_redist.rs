//! Where the user's Steam keeps the Steamworks Common Redistributables
//! (D444 item 2, D859): the installers Steam downloads for games into
//! `steamapps/common/Steamworks Shared/_CommonRedist` of a library folder.
//! Also the files Valve's Proton builds carry in their `contrib` folder
//! (D1056). Only read: Steam's files are never changed.
//!
//! The Steam roots are the compatibility tool's
//! `STEAM_COMPAT_CLIENT_INSTALL_PATH`, then `~/.steam/root` (the link the
//! client keeps) and `~/.local/share/Steam`. A root is a library folder;
//! its `steamapps/libraryfolders.vdf` lists the others by their `"path"`.

use std::path::{Path, PathBuf};

/// The Visual C++ redistributables' folder below a library folder; one
/// folder per release year below it.
const VCREDIST: &str = "steamapps/common/Steamworks Shared/_CommonRedist/vcredist";
/// The x64 Visual C++ v14 bundle's name in a year folder (2019, 2022).
pub const VC_REDIST_X64: &str = "VC_redist.x64.exe";

/// The Steam roots that exist, links resolved, each once.
pub fn roots(compat_install: Option<&Path>, home: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(c) = compat_install.filter(|c| c.is_absolute()) {
        candidates.push(c.to_path_buf());
    }
    if let Some(h) = home.filter(|h| h.is_absolute()) {
        candidates.push(h.join(".steam/root"));
        candidates.push(h.join(".local/share/Steam"));
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for c in candidates {
        if let Ok(p) = c.canonicalize()
            && p.is_dir()
            && !out.contains(&p)
        {
            out.push(p);
        }
    }
    out
}

/// The `"path"` values of a `libraryfolders.vdf` text: the lines whose
/// first quoted string is `path`, with the VDF escape `\\` undone.
pub fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|l| {
            let q: Vec<&str> = l.split('"').skip(1).step_by(2).collect();
            match q.as_slice() {
                [k, v] if k.eq_ignore_ascii_case("path") && !v.is_empty() => {
                    Some(PathBuf::from(v.replace("\\\\", "\\")))
                }
                _ => None,
            }
        })
        .collect()
}

/// The library folders of `roots`: each root, then the folders its
/// `libraryfolders.vdf` lists, links resolved, each once.
pub fn library_folders(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut add = |p: &Path| {
        if let Ok(p) = p.canonicalize()
            && p.is_dir()
            && !out.contains(&p)
        {
            out.push(p);
        }
    };
    for root in roots {
        add(root);
        if let Ok(text) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
            for p in library_paths(&text) {
                add(&p);
            }
        }
    }
    out
}

/// The newest `VC_redist.x64.exe` of `libraries`: the highest year folder
/// that has it, the first library's on a tie. None without one.
pub fn vc_redist_x64(libraries: &[PathBuf]) -> Option<PathBuf> {
    let mut best: Option<(u32, PathBuf)> = None;
    for lib in libraries {
        let Ok(years) = std::fs::read_dir(lib.join(VCREDIST)) else { continue };
        for entry in years.flatten() {
            let name = entry.file_name();
            let Some(year) = name.to_str().filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) else {
                continue;
            };
            let Ok(year) = year.parse::<u32>() else { continue };
            let exe = entry.path().join(VC_REDIST_X64);
            if exe.is_file() && best.as_ref().is_none_or(|(y, _)| year > *y) {
                best = Some((year, exe));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// The user's newest `VC_redist.x64.exe`, from the environment's roots.
pub fn find_vc_redist_x64() -> Option<PathBuf> {
    let compat = std::env::var_os("STEAM_COMPAT_CLIENT_INSTALL_PATH").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    vc_redist_x64(&library_folders(&roots(compat.as_deref(), home.as_deref())))
}

/// `contrib/<file>` of every Proton Valve ships as a Steam tool
/// (`steamapps/common/Proton*`: Experimental, Hotfix and the numbered ones)
/// in `libraries`, by library and then by name (D1056).
pub fn proton_contrib(libraries: &[PathBuf], file: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for lib in libraries {
        let Ok(apps) = std::fs::read_dir(lib.join("steamapps/common")) else { continue };
        let mut found: Vec<PathBuf> = apps
            .flatten()
            .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("Proton")))
            .map(|e| e.path().join("contrib").join(file))
            .filter(|p| p.is_file())
            .collect();
        found.sort();
        out.append(&mut found);
    }
    out
}

/// [`proton_contrib`] in the libraries of the environment's roots.
pub fn find_proton_contrib(file: &str) -> Vec<PathBuf> {
    let compat = std::env::var_os("STEAM_COMPAT_CLIENT_INSTALL_PATH").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    proton_contrib(&library_folders(&roots(compat.as_deref(), home.as_deref())), file)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp(tag: &str) -> Temp {
        let p = std::env::temp_dir().join(format!("minwine-common-redist-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Temp(p.canonicalize().unwrap())
    }

    fn put(lib: &Path, year: &str, file: &str) -> PathBuf {
        let dir = lib.join(VCREDIST).join(year);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(file), b"bundle").unwrap();
        dir.join(file)
    }

    #[test]
    fn library_paths_reads_the_path_values() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/home/u/.local/share/Steam\"\n\t\t\"label\"\t\t\"\"\n\
                   \t\t\"apps\"\n\t\t{\n\t\t\t\"1888930\"\t\t\"84505638696\"\n\t\t}\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"/mnt/games/Steam\\\\Library\"\n\t}\n}\n";
        assert_eq!(
            library_paths(vdf),
            [PathBuf::from("/home/u/.local/share/Steam"), PathBuf::from("/mnt/games/Steam\\Library")]
        );
        assert!(library_paths("\"path\"\t\"\"\n").is_empty());
    }

    /// D1056: only a Proton folder's own `contrib` file counts.
    #[test]
    fn proton_contrib_files_of_every_library() {
        let t = temp("contrib");
        let (a, b) = (t.0.join("a"), t.0.join("b"));
        let put = |lib: &Path, app: &str, file: &str| {
            let p = lib.join("steamapps/common").join(app).join(file);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"x").unwrap();
            p
        };
        let libs = [a.clone(), t.0.join("absent"), b.clone()];
        assert!(proton_contrib(&libs, "x.dll").is_empty());
        put(&a, "Some Game", "contrib/x.dll");
        put(&a, "Proton 11.0", "files/x.dll");
        put(&a, "Proton 11.0", "contrib/y.dll");
        let hotfix = put(&a, "Proton Hotfix", "contrib/x.dll");
        let experimental = put(&a, "Proton - Experimental", "contrib/x.dll");
        let other = put(&b, "Proton 12.0", "contrib/x.dll");
        assert_eq!(proton_contrib(&libs, "x.dll"), [experimental, hotfix, other]);
    }

    #[test]
    fn the_newest_year_of_any_library_wins() {
        let t = temp("find");
        let (home, other) = (t.0.join("home"), t.0.join("other"));
        let root = home.join(".local/share/Steam");
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(
            root.join("steamapps/libraryfolders.vdf"),
            format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n", root.display(), other.display()),
        )
        .unwrap();
        // ~/.steam/root links to the same root: listed once.
        std::fs::create_dir_all(home.join(".steam")).unwrap();
        std::os::unix::fs::symlink(&root, home.join(".steam/root")).unwrap();
        let roots = roots(None, Some(&home));
        assert_eq!(roots, std::slice::from_ref(&root));
        let libs = library_folders(&roots);
        assert_eq!(libs, [root.clone(), other.clone()]);
        // Nothing yet; then 2019 here, 2022 in the other library, and a
        // 2015 folder without the bundle, an older name and a non-year.
        assert_eq!(vc_redist_x64(&libs), None);
        put(&root, "2019", VC_REDIST_X64);
        std::fs::create_dir_all(root.join(VCREDIST).join("2015")).unwrap();
        put(&root, "2013", "vcredist_x64.exe");
        put(&root, "latest", VC_REDIST_X64);
        assert_eq!(vc_redist_x64(&libs), Some(root.join(VCREDIST).join("2019").join(VC_REDIST_X64)));
        let newest = put(&other, "2022", VC_REDIST_X64);
        assert_eq!(vc_redist_x64(&libs), Some(newest.clone()));
        // A tie goes to the first library.
        let first = put(&root, "2022", VC_REDIST_X64);
        assert_eq!(vc_redist_x64(&libs), Some(first));
        // The compatibility tool's root comes first.
        assert_eq!(super::roots(Some(&other), Some(&home)), [other.clone(), root.clone()]);
        // Without a home or a root: nothing.
        assert!(super::roots(None, None).is_empty());
        assert!(super::roots(Some(Path::new("relative")), Some(&t.0.join("no-home"))).is_empty());
    }
}
