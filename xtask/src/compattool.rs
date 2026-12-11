//! `cargo xtask compat-tool install|uninstall|status [--steam-root DIR]`:
//! minwine as a Steam compatibility tool (D812).
//!
//! `install` writes `<steam root>/compatibilitytools.d/minwine/`, a
//! self-contained copy of the release build, so that rebuilding or
//! cleaning the checkout never changes what a running game uses:
//! - `bin/minwine` and `bin/minwine-child` (from `target/release/`);
//! - `guest/system32` and `guest/licenses` (from `target/guest/`: the
//!   guest DLLs, DXVK and vkd3d-proton with their licences);
//! - `guest/system32.profile`, the guest DLL set's profile marker (D821):
//!   install takes only a release set whose files still match it;
//! - `compatibilitytool.vdf` (display name "minwine", from windows to
//!   linux) and `toolmanifest.vdf` (the entry point
//!   `/bin/minwine steam-compat %verb%`, no Steam Linux Runtime: minwine
//!   is built against the host's libraries);
//! - `minwine-tool.txt`, the marker naming the commit it was built from.
//!
//! `uninstall` removes that folder only, and only when the marker is in
//! it. Nothing else under the Steam root is written; Steam's own
//! configuration (`config.vdf`, `localconfig.vdf`) is never touched.
//! Steam sees the tool after a restart; choosing it for a game is the
//! user's click (Properties, Compatibility).

use std::path::{Path, PathBuf};

use crate::guest;
use crate::util::{self, Result};

/// The tool's folder name and Steam's internal name for it.
pub const NAME: &str = "minwine";
pub(crate) const MARKER: &str = "minwine-tool.txt";

const COMPATIBILITYTOOL_VDF: &str = r#""compatibilitytools"
{
  "compat_tools"
  {
    "minwine"
    {
      "install_path" "."
      "display_name" "minwine"
      "from_oslist"  "windows"
      "to_oslist"    "linux"
    }
  }
}
"#;

const TOOLMANIFEST_VDF: &str = r#""manifest"
{
  "version" "2"
  "commandline" "/bin/minwine steam-compat %verb%"
}
"#;

/// The Steam root: `--steam-root DIR`, else `~/.local/share/Steam`, else
/// where `~/.steam/root` points.
pub(crate) fn steam_root(given: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(g) = given {
        return Ok(g);
    }
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("compat-tool: no HOME")?);
    let local = home.join(".local/share/Steam");
    if local.is_dir() {
        return Ok(local);
    }
    home.join(".steam/root").canonicalize().map_err(|e| format!("compat-tool: no Steam root ({e})"))
}

/// Where the tool's files are built: the checkout's `target/release` and
/// `target/guest` for `install`, or the package build's own folders
/// (`cargo xtask package`, D823).
#[derive(Debug)]
pub(crate) struct Build {
    /// The folder of `minwine` and `minwine-child`.
    pub bin: PathBuf,
    /// The folder of `system32`, its marker and `licenses`.
    pub guest: PathBuf,
}

impl Build {
    pub fn checkout(root: &Path) -> Build {
        Build { bin: root.join("target/release"), guest: root.join("target/guest") }
    }
}

/// The files `install` copies: (source, destination under the tool
/// folder).
fn sources(build: &Build) -> [(PathBuf, &'static str); 5] {
    let sys32 = build.guest.join("system32");
    [
        (build.bin.join("minwine"), "bin/minwine"),
        (build.bin.join("minwine-child"), "bin/minwine-child"),
        (guest::marker_path(&sys32), "guest/system32.profile"),
        (sys32, "guest/system32"),
        (build.guest.join("licenses"), "guest/licenses"),
    ]
}

fn copy_tree(src: &Path, dst: &Path) -> Result<u64> {
    let meta = std::fs::metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
    if meta.is_file() {
        if let Some(p) = dst.parent() {
            std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        return std::fs::copy(src, dst).map_err(|e| format!("{} -> {}: {e}", src.display(), dst.display()));
    }
    std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    let mut n = 0;
    let mut entries: Vec<_> =
        std::fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        n += copy_tree(&e.path(), &dst.join(e.file_name()))?;
    }
    Ok(n)
}

/// The commit the checkout is at, for the marker, with `+changes` when the
/// working tree differs from it.
pub(crate) fn commit(root: &Path) -> String {
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let Some(head) = git(&["rev-parse", "--short=12", "HEAD"]) else { return "unknown".into() };
    match git(&["status", "--porcelain", "--untracked-files=no"]) {
        Some(s) if s.is_empty() => head,
        _ => format!("{head}+changes"),
    }
}

/// Whether the installed copy's files are the checkout's build's, byte for
/// byte.
fn same_build(root: &Path, dest: &Path) -> bool {
    sources(&Build::checkout(root)).iter().all(|(src, rel)| same_tree(src, &dest.join(rel)))
}

fn same_tree(a: &Path, b: &Path) -> bool {
    if a.is_file() {
        return std::fs::read(a).ok().is_some_and(|x| std::fs::read(b).ok().is_some_and(|y| x == y));
    }
    let names = |d: &Path| -> Option<Vec<_>> {
        let mut v: Vec<_> = std::fs::read_dir(d).ok()?.flatten().map(|e| e.file_name()).collect();
        v.sort();
        Some(v)
    };
    match (names(a), names(b)) {
        (Some(x), Some(y)) if x == y => x.iter().all(|n| same_tree(&a.join(n), &b.join(n))),
        _ => false,
    }
}

/// Write the tool into `tools/minwine`: built beside it first, then put in
/// place, so a failed copy leaves the installed tool as it was.
pub fn install(root: &Path, tools: &Path) -> Result<PathBuf> {
    // D821: only a release guest DLL set whose files match its marker.
    guest::require_release(&root.join(guest::SYSTEM32), "compat-tool install")?;
    let build = Build::checkout(root);
    for (src, _) in sources(&build) {
        if !src.exists() {
            return Err(format!(
                "compat-tool: {} is missing; run `cargo build --release -p cli`, `{}`, `cargo xtask dxvk-stage` and `cargo xtask vkd3d-stage` first",
                src.display(),
                guest::REBUILD
            ));
        }
    }
    std::fs::create_dir_all(tools).map_err(|e| format!("{}: {e}", tools.display()))?;
    let dest = tools.join(NAME);
    if dest.exists() && !dest.join(MARKER).is_file() {
        return Err(format!("compat-tool: {} exists and is not minwine's; leaving it", dest.display()));
    }
    let staging = tools.join(format!(".{NAME}-install-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    stage(&build, &staging, &commit(root))?;
    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    std::fs::rename(&staging, &dest).map_err(|e| format!("{} -> {}: {e}", staging.display(), dest.display()))?;
    Ok(dest)
}

/// Write the tool folder into `dest` (made fresh): the build's files, the
/// two VDF files and the marker naming `commit`. Returns the bytes copied.
/// `install` and `cargo xtask package` (D823) both lay the folder out here.
pub(crate) fn stage(build: &Build, dest: &Path, commit: &str) -> Result<u64> {
    let mut bytes = 0;
    for (src, rel) in sources(build) {
        bytes += copy_tree(&src, &dest.join(rel))?;
    }
    let write = |name: &str, text: &str| {
        std::fs::write(dest.join(name), text).map_err(|e| format!("{}: {e}", dest.join(name).display()))
    };
    write("compatibilitytool.vdf", COMPATIBILITYTOOL_VDF)?;
    write("toolmanifest.vdf", TOOLMANIFEST_VDF)?;
    write(MARKER, &format!("minwine compatibility tool (D812)\ncommit {commit}\nbytes {bytes}\n"))?;
    Ok(bytes)
}

/// Remove `tools/minwine` when it is minwine's; false when absent.
pub fn uninstall(tools: &Path) -> Result<bool> {
    let dest = tools.join(NAME);
    if !dest.exists() {
        return Ok(false);
    }
    if !dest.join(MARKER).is_file() {
        return Err(format!("compat-tool: {} is not minwine's (no {MARKER}); leaving it", dest.display()));
    }
    std::fs::remove_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    Ok(true)
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let mut given = None;
    let mut verb = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--steam-root" => given = Some(PathBuf::from(it.next().ok_or("--steam-root needs a directory")?)),
            "install" | "uninstall" | "status" if verb.is_none() => verb = Some(a.clone()),
            other => {
                return Err(format!("usage: compat-tool install|uninstall|status [--steam-root DIR], not {other:?}"));
            }
        }
    }
    let tools = steam_root(given)?.join("compatibilitytools.d");
    match verb.as_deref() {
        Some("install") => {
            let dest = install(root, &tools)?;
            println!(
                "compat-tool: installed {}; restart Steam, then choose \"minwine\" in a game's Properties > Compatibility",
                dest.display()
            );
        }
        Some("uninstall") => {
            if uninstall(&tools)? {
                println!("compat-tool: removed {}", tools.join(NAME).display());
            } else {
                println!("compat-tool: not installed in {}", tools.display());
            }
        }
        Some("status") => println!("{}", status(root, &tools)),
        _ => return Err("usage: compat-tool install|uninstall|status [--steam-root DIR]".into()),
    }
    Ok(())
}

/// `status`'s report: the installed tool's commit, its guest DLL set's
/// profile and commit (D821), and whether it is the checkout's build.
fn status(root: &Path, tools: &Path) -> String {
    let dest = tools.join(NAME);
    let Ok(m) = util::read(&dest.join(MARKER)) else {
        return format!("compat-tool: not installed in {}", tools.display());
    };
    let installed = m.lines().find_map(|l| l.strip_prefix("commit ")).unwrap_or("unknown").to_string();
    let set = match guest::inspect(&dest.join("guest/system32")) {
        guest::SetState::Matches(g) => format!("a {} guest DLL set from commit {}", g.profile.name(), g.commit),
        guest::SetState::Changed(g, why) => format!(
            "a {} guest DLL set from commit {} that no longer matches its marker ({why})",
            g.profile.name(),
            g.commit
        ),
        guest::SetState::Unmarked => "a guest DLL set of unknown profile (no marker: installed before D821)".into(),
        guest::SetState::Unreadable(e) => format!("a guest DLL set whose marker cannot be read ({e})"),
    };
    format!(
        "compat-tool: installed at {} from commit {installed}, with {set}; {}",
        dest.display(),
        if same_build(root, &dest) {
            "it is the checkout's current build"
        } else {
            "the checkout's build differs (reinstall to update)"
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_copies_the_build_and_uninstall_removes_only_its_folder() {
        let base = std::env::temp_dir().join(format!("minwine-compat-tool-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("repo");
        for (f, body) in [
            ("target/release/minwine", "m"),
            ("target/release/minwine-child", "c"),
            ("target/guest/system32/d3d11.dll", "d"),
            ("target/guest/licenses/dxvk.txt", "l"),
        ] {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
        let sys32 = root.join(guest::SYSTEM32);
        guest::write_marker(&sys32, guest::Profile::Release, "abc", vec!["d3d11.dll".into()]).unwrap();
        let tools = base.join("Steam/compatibilitytools.d");
        let other = tools.join("Proton-x");
        std::fs::create_dir_all(&other).unwrap();
        assert!(status(&root, &tools).contains("not installed"));
        let dest = install(&root, &tools).unwrap();
        assert!(dest.join("guest/system32.profile").is_file());
        let s = status(&root, &tools);
        assert!(s.contains("a release guest DLL set from commit abc") && s.contains("current build"), "{s}");
        assert_eq!(std::fs::read_to_string(dest.join("bin/minwine")).unwrap(), "m");
        assert_eq!(std::fs::read_to_string(dest.join("guest/system32/d3d11.dll")).unwrap(), "d");
        let manifest = std::fs::read_to_string(dest.join("toolmanifest.vdf")).unwrap();
        assert!(manifest.contains("\"/bin/minwine steam-compat %verb%\""));
        assert!(!manifest.contains("require_tool_appid"));
        assert!(
            std::fs::read_to_string(dest.join("compatibilitytool.vdf"))
                .unwrap()
                .contains("\"display_name\" \"minwine\"")
        );
        // A reinstall replaces it; a rebuild does not change the copy.
        std::fs::write(root.join("target/release/minwine"), "m2").unwrap();
        assert_eq!(std::fs::read_to_string(dest.join("bin/minwine")).unwrap(), "m");
        assert!(!same_build(&root, &dest));
        install(&root, &tools).unwrap();
        assert_eq!(std::fs::read_to_string(dest.join("bin/minwine")).unwrap(), "m2");
        assert!(same_build(&root, &dest));
        assert!(uninstall(&tools).unwrap());
        assert!(!dest.exists() && other.is_dir());
        assert!(!uninstall(&tools).unwrap());
        // A folder named minwine that is not the tool is left alone.
        std::fs::create_dir_all(tools.join(NAME)).unwrap();
        assert!(uninstall(&tools).is_err() && install(&root, &tools).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// D821: install takes only a release set whose files match its
    /// marker, and refuses before writing anything under the Steam root.
    #[test]
    fn install_refuses_a_debug_unmarked_or_changed_guest_set() {
        let base = std::env::temp_dir().join(format!("minwine-compat-tool-set-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("repo");
        for f in ["target/release/minwine", "target/release/minwine-child", "target/guest/licenses/l.txt"] {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        let sys32 = root.join(guest::SYSTEM32);
        std::fs::create_dir_all(&sys32).unwrap();
        std::fs::write(sys32.join("ntdll.dll"), "n").unwrap();
        let steam = base.join("Steam");
        let tools = steam.join("compatibilitytools.d");
        let refused = |want: &str| {
            let e = install(&root, &tools).unwrap_err();
            assert!(e.starts_with("compat-tool install: ") && e.contains(want), "{e}");
            assert!(e.contains("Run `cargo xtask guest-dlls --release` first"), "{e}");
            assert!(!steam.exists(), "nothing written under the Steam root");
        };
        refused("has no profile marker");
        guest::write_marker(&sys32, guest::Profile::Debug, "abc", vec!["ntdll.dll".into()]).unwrap();
        refused("holds a debug guest DLL set");
        guest::write_marker(&sys32, guest::Profile::Release, "abc", vec!["ntdll.dll".into()]).unwrap();
        std::fs::write(sys32.join("ntdll.dll"), "debug build").unwrap();
        refused("no longer matches its marker");
        guest::write_marker(&sys32, guest::Profile::Release, "abc", vec!["ntdll.dll".into()]).unwrap();
        assert!(install(&root, &tools).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }
}
