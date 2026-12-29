//! `cargo xtask compat-tool install|uninstall|status [--steam-root DIR]`:
//! minwine as a Steam compatibility tool (D812).
//!
//! `install` writes `<steam root>/compatibilitytools.d/minwine/`, a
//! self-contained copy of the release build, so that rebuilding or
//! cleaning the checkout never changes what a running game uses:
//! - `bin/minwine` and `bin/minwine-child` (from `target/release/`);
//! - `lib/`, the FFmpeg libraries both need (from `target/deps/`), each under
//!   its SONAME (D1082);
//! - `guest/system32` and `guest/licenses` (from `target/guest/`: the
//!   guest DLLs, DXVK, vkd3d-proton, DXVK-NVAPI and Mesa with their
//!   licences); install takes the four components' DLLs and licence texts only
//!   at their pinned hashes (D1080, D1087, D1088);
//! - `guest/mono`, Wine Mono's files (from `target/guest/mono`), taken only as
//!   the pinned tree, with its licences (D1620);
//! - `guest/system32.profile`, the guest DLL set's profile marker (D821):
//!   install takes only a release set whose files still match it;
//! - `compatibilitytool.vdf` (display name "minwine", internal name
//!   `minwine-proton-paths` (D980), from windows to linux) and
//!   `toolmanifest.vdf` (the entry point
//!   `/bin/minwine steam-compat %verb%`, no Steam Linux Runtime: minwine
//!   is built against the host's libraries);
//! - `minwine-tool.txt`, the marker naming the commit it was built from.
//!
//! `install-package <tarball>` installs a package (`cargo xtask package`)
//! as its own folder, `minwine-<label>`, shown in Steam as `minwine
//! <label>`, beside `minwine` (D877). Its internal name
//! (`minwine-<label>-proton-paths`, D980) and display name are written for
//! that folder; `minwine` is left alone.
//!
//! `uninstall` removes that folder only, and only when the marker is in
//! it. Nothing else under the Steam root is written; Steam's own
//! configuration (`config.vdf`, `localconfig.vdf`) is never touched.
//! Steam sees the tool after a restart; choosing it for a game is the
//! user's click (Properties, Compatibility).

use std::path::{Path, PathBuf};

use crate::deps::{self, Deps, PinnedFile, WineMono};
use crate::util::{self, Result};
use crate::{ffmpeg, guest, m9, mono};

/// The tool's folder name and its display name in Steam.
pub const NAME: &str = "minwine";
pub(crate) const MARKER: &str = "minwine-tool.txt";

/// Steam's internal name for the tool in folder `folder` (D980): the
/// folder's name and `-proton-paths`. Steam's client gives a compatibility
/// tool the Windows Steam Cloud roots (`WinMyDocuments`, `WinAppDataLocal`,
/// `WinSavedGames` and the others), under
/// `compatdata/<appid>/pfx/drive_c/users/steamuser`, only when the tool's
/// internal name contains "proton"; for any other tool those roots do not
/// resolve and Auto-Cloud skips the game's saves. minwine's
/// `C:\Users\steamuser` is that folder (D816).
pub(crate) fn internal_name(folder: &str) -> String {
    format!("{folder}-proton-paths")
}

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
    /// The folder of `system32` and `syswow64`, their markers, `mono` and
    /// `licenses`.
    pub guest: PathBuf,
    /// The FFmpeg libraries, each named by its SONAME, for `lib/`, where the
    /// binaries' RUNPATH `$ORIGIN/../lib` finds them (D1008).
    pub libs: Vec<PathBuf>,
}

impl Build {
    pub fn checkout(root: &Path, deps: &Deps) -> Result<Build> {
        let libs = ffmpeg::built_libs(root, &deps.ffmpeg).map_err(|e| format!("compat-tool: {e}"))?;
        Ok(Build { bin: root.join("target/release"), guest: root.join("target/guest"), libs })
    }
}

/// The files `install` copies: (source, destination under the tool
/// folder).
fn sources(build: &Build) -> Vec<(PathBuf, PathBuf)> {
    let sys32 = build.guest.join("system32");
    let syswow64 = guest::syswow64(&sys32);
    let fixed = [
        (build.bin.join("minwine"), "bin/minwine"),
        (build.bin.join("minwine-child"), "bin/minwine-child"),
        (guest::marker_path(&sys32), "guest/system32.profile"),
        (guest::marker_path(&syswow64), "guest/syswow64.profile"),
        (sys32, "guest/system32"),
        (syswow64, "guest/syswow64"),
        (build.guest.join("mono"), "guest/mono"),
        (build.guest.join("licenses"), "guest/licenses"),
    ];
    let libs = build.libs.iter().filter_map(|p| Some((p.clone(), Path::new("lib").join(p.file_name()?))));
    fixed.into_iter().map(|(src, rel)| (src, PathBuf::from(rel))).chain(libs).collect()
}

/// AMD's FSR 4 provider, which minwine never ships (D1022): under AMD's
/// driver licence, installed by each user with `minwine fsr4 install`.
const NEVER_SHIPPED: &[&str] = &["amdxcffx64.dll"];

/// A staged component: the command that stages it, its DLLs in `system32`
/// and its 32-bit ones in `syswow64` (D1149), and its licence texts in `licenses/<folder>`, each with its pinned SHA-256,
/// or, for Wine Mono, the whole of `mono` (D1620).
#[derive(Clone, Copy)]
pub(crate) struct Staged<'a> {
    pub command: &'a str,
    dlls: &'a [PinnedFile],
    dlls32: &'a [PinnedFile],
    folder: &'a str,
    licenses: &'a [PinnedFile],
    mono: Option<&'a WineMono>,
}

/// The components `guest-dlls` does not build, which `install` and a package
/// must hold (D1080, D1087, D1088, D1620), and the notices of the tables in
/// minwine's DLLs that keep their own licence (D1115, D1116).
pub(crate) fn staged(deps: &Deps) -> [Staged<'_>; 7] {
    let (d, v, n, m) = (&deps.dxvk, &deps.vkd3d_proton, &deps.dxvk_nvapi, &deps.mesa);
    let wine_mono = &deps.wine_mono;
    let [(messages, w), (unicode, u)] = crate::texts::all(deps);
    [
        ("dxvk-stage", &d.dlls[..], &d.dlls32[..], "dxvk", &d.licenses, None),
        ("vkd3d-stage", &v.dlls[..], &[], "vkd3d-proton", &v.licenses, None),
        ("nvapi-stage", &n.dlls[..], &n.dlls32, "dxvk-nvapi", &n.licenses, None),
        ("mesa-stage", &m.dlls[..], &m.dlls32, "mesa", &m.licenses, None),
        ("mono-stage", &[][..], &[], "wine-mono", &wine_mono.licenses, Some(wine_mono)),
        // Tables in minwine's own DLLs: only their notices are staged.
        ("guest-dlls --release", &[][..], &[], messages, &w.licenses, None),
        ("guest-dlls --release", &[][..], &[], unicode, &u.licenses, None),
    ]
    .map(|(command, dlls, dlls32, folder, licenses, mono)| Staged {
        command,
        dlls,
        dlls32,
        folder,
        licenses,
        mono,
    })
}

/// What `tree` (a folder of `system32`, `syswow64`, `mono` and `licenses`) lacks of the component
/// `s`: a DLL or a licence text that is missing or is another file of that
/// name (an older build's), the source pointer, or Wine Mono's pinned tree.
pub(crate) fn unstaged(tree: &Path, s: &Staged) -> Result<Option<String>> {
    let licenses = tree.join("licenses").join(s.folder);
    let source = licenses.join("SOURCE.txt");
    let sys32 = tree.join("system32");
    for (dir, files) in [(&sys32, s.dlls), (&guest::syswow64(&sys32), s.dlls32), (&licenses, s.licenses)] {
        for PinnedFile { name, sha256: want } in files {
            let path = dir.join(name);
            if !path.is_file() {
                return Ok(Some(format!("{} is missing", path.display())));
            }
            if m9::sha256_of(&path)? != *want {
                return Ok(Some(format!("{} is not the pinned one", path.display())));
            }
        }
    }
    if !source.is_file() {
        return Ok(Some(format!("{} is missing", source.display())));
    }
    s.mono.map_or(Ok(None), |m| mono::unlike(&tree.join("mono"), m))
}

/// `guest` holds every component of `staged`; what it lacks is refused with
/// the command that stages it.
fn require_staged(guest: &Path, staged: &[Staged]) -> Result<()> {
    for s in staged {
        if let Some(why) = unstaged(guest, s)? {
            return Err(format!("compat-tool: {why}; run `cargo xtask {}` first", s.command));
        }
    }
    Ok(())
}

fn copy_tree(src: &Path, dst: &Path) -> Result<u64> {
    let meta = std::fs::metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
    let name = src.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if NEVER_SHIPPED.iter().any(|n| n.eq_ignore_ascii_case(name)) {
        return Err(format!(
            "{}: AMD's FSR 4 provider is never part of minwine's package or compatibility tool (D1022); remove it",
            src.display()
        ));
    }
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
fn same_build(root: &Path, deps: &Deps, dest: &Path) -> bool {
    Build::checkout(root, deps).is_ok_and(|b| sources(&b).iter().all(|(src, rel)| same_tree(src, &dest.join(rel))))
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
pub fn install(root: &Path, deps: &Deps, tools: &Path) -> Result<PathBuf> {
    install_with(root, deps, tools, &staged(deps))
}

/// [`install`], with the staged components to look for (the tests' trees
/// have none).
fn install_with(root: &Path, deps: &Deps, tools: &Path, staged: &[Staged]) -> Result<PathBuf> {
    // D821: only a release guest DLL set whose files match its marker.
    let sys32 = root.join(guest::SYSTEM32);
    guest::require_release(&sys32, "compat-tool install")?;
    guest::require_release(&guest::syswow64(&sys32), "compat-tool install")?;
    let build = Build::checkout(root, deps)?;
    for (src, _) in sources(&build) {
        if !src.exists() {
            return Err(format!(
                "compat-tool: {} is missing; run `cargo build --release -p cli`, `{}`, `cargo xtask dxvk-stage`, `cargo xtask vkd3d-stage`, `cargo xtask nvapi-stage`, `cargo xtask mesa-stage` and `cargo xtask mono-stage` first",
                src.display(),
                guest::REBUILD
            ));
        }
    }
    require_staged(&build.guest, staged)?;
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
    write("compatibilitytool.vdf", &compatibilitytool_vdf(&internal_name(NAME), NAME))?;
    write("toolmanifest.vdf", TOOLMANIFEST_VDF)?;
    write(MARKER, &format!("minwine compatibility tool (D812)\ncommit {commit}\nbytes {bytes}\n"))?;
    Ok(bytes)
}

/// `compatibilitytool.vdf` for a tool whose internal name is `name` and
/// whose display name is `display` (D877).
fn compatibilitytool_vdf(name: &str, display: &str) -> String {
    format!(
        "\"compatibilitytools\"\n{{\n  \"compat_tools\"\n  {{\n    \"{name}\"\n    {{\n      \"install_path\" \".\"\n      \
         \"display_name\" \"{display}\"\n      \"from_oslist\"  \"windows\"\n      \"to_oslist\"    \"linux\"\n    }}\n  }}\n}}\n"
    )
}

/// The label a package's file name carries: `minwine-<label>-x86_64.tar.xz`.
fn package_label(tarball: &Path) -> Result<String> {
    let name = tarball.file_name().and_then(|f| f.to_str()).unwrap_or_default();
    name.strip_prefix("minwine-")
        .and_then(|s| s.strip_suffix("-x86_64.tar.xz"))
        .filter(|l| {
            l.starts_with(|c: char| c.is_ascii_digit())
                && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        })
        .map(str::to_string)
        .ok_or_else(|| format!("compat-tool: {name} is not a package name (minwine-<label>-x86_64.tar.xz)"))
}

/// Install a package as `tools/minwine-<label>` (D877). It is extracted
/// beside its destination and renamed into place, so a failed extraction
/// leaves the installed tools as they were. A folder of that name that is
/// not minwine's is refused.
pub fn install_package(tarball: &Path, tools: &Path) -> Result<PathBuf> {
    let label = package_label(tarball)?;
    if !tarball.is_file() {
        return Err(format!("compat-tool: {} is not a file", tarball.display()));
    }
    let folder = format!("{NAME}-{label}");
    let display = format!("minwine {label}");
    std::fs::create_dir_all(tools).map_err(|e| format!("{}: {e}", tools.display()))?;
    let dest = tools.join(&folder);
    if dest.exists() && !dest.join(MARKER).is_file() {
        return Err(format!("compat-tool: {} exists and is not minwine's; leaving it", dest.display()));
    }
    let staging = tools.join(format!(".{folder}-install-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| format!("{}: {e}", staging.display()))?;
    let placed = (|| -> Result<()> {
        util::run(std::process::Command::new("tar").arg("-xf").arg(tarball).arg("-C").arg(&staging))?;
        let extracted = staging.join(NAME);
        if !extracted.join(MARKER).is_file() {
            return Err(format!("compat-tool: {} holds no {MARKER}; not a minwine package", tarball.display()));
        }
        let target = staging.join(&folder);
        std::fs::rename(&extracted, &target).map_err(|e| format!("{}: {e}", target.display()))?;
        let vdf = target.join("compatibilitytool.vdf");
        std::fs::write(&vdf, compatibilitytool_vdf(&internal_name(&folder), &display))
            .map_err(|e| format!("{}: {e}", vdf.display()))?;
        if dest.exists() {
            std::fs::remove_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        }
        std::fs::rename(&target, &dest).map_err(|e| format!("{} -> {}: {e}", target.display(), dest.display()))
    })();
    let _ = std::fs::remove_dir_all(&staging);
    placed?;
    Ok(dest)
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
    let mut tarball = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--steam-root" => given = Some(PathBuf::from(it.next().ok_or("--steam-root needs a directory")?)),
            "install" | "uninstall" | "status" | "install-package" if verb.is_none() => verb = Some(a.clone()),
            other if verb.as_deref() == Some("install-package") && tarball.is_none() => {
                tarball = Some(PathBuf::from(other));
            }
            other => {
                return Err(format!("usage: compat-tool install|uninstall|status [--steam-root DIR], not {other:?}"));
            }
        }
    }
    let tools = steam_root(given)?.join("compatibilitytools.d");
    match verb.as_deref() {
        Some("install") => {
            let dest = install(root, &deps::load(root)?, &tools)?;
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
        Some("install-package") => {
            let t = tarball.ok_or("usage: compat-tool install-package <tarball> [--steam-root DIR]")?;
            let label = package_label(&t)?;
            let dest = install_package(&t, &tools)?;
            println!(
                "compat-tool: installed {}; restart Steam, then choose \"minwine {label}\" in a game's Properties > Compatibility",
                dest.display()
            );
        }
        Some("status") => println!("{}", status(root, &deps::load(root)?, &tools)),
        _ => return Err("usage: compat-tool install|uninstall|status [--steam-root DIR]".into()),
    }
    Ok(())
}

/// `status`'s report: the installed tool's commit, its guest DLL set's
/// profile and commit (D821), and whether it is the checkout's build.
fn status(root: &Path, deps: &Deps, tools: &Path) -> String {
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
        if same_build(root, deps, &dest) {
            "it is the checkout's current build"
        } else {
            "the checkout's build differs (reinstall to update)"
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stand-ins for the five FFmpeg libraries, as `ffmpeg-build` leaves them:
    /// the versioned file, the SONAME link and the link names.
    fn write_libs(root: &Path, deps: &Deps) {
        let dir = root.join(&deps.ffmpeg.prefix).join("lib");
        std::fs::create_dir_all(&dir).unwrap();
        for n in ffmpeg::FFMPEG_LIBS {
            let file = format!("lib{n}_minwine.so.63.1.100");
            std::fs::write(dir.join(&file), n).unwrap();
            std::os::unix::fs::symlink(&file, dir.join(format!("lib{n}_minwine.so.63"))).unwrap();
            std::os::unix::fs::symlink(&file, dir.join(format!("lib{n}_minwine.so"))).unwrap();
            std::fs::write(dir.join(format!("lib{n}.so")), "INPUT()").unwrap();
        }
    }

    /// A 32-bit set beside `sys32`, as `guest-dlls --release` leaves one.
    fn write_wow64(sys32: &Path) {
        let dir = guest::syswow64(sys32);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ntdll.dll"), "n32").unwrap();
        guest::write_marker(&dir, guest::Profile::Release, "abc", vec!["ntdll.dll".into()]).unwrap();
    }

    /// D1022: staging refuses AMD's FSR 4 provider, in any case, wherever
    /// it is in the copied tree.
    #[test]
    fn staging_refuses_the_fsr_provider() {
        let base = std::env::temp_dir().join(format!("minwine-compat-fsr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src = base.join("system32");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("d3d12.dll"), b"d").unwrap();
        assert_eq!(copy_tree(&src, &base.join("ok")).unwrap(), 1);
        std::fs::write(src.join("AmdXcFfx64.dll"), b"amd").unwrap();
        let e = copy_tree(&src, &base.join("refused")).unwrap_err();
        assert!(e.contains("D1022"), "{e}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A stand-in for the staged Wine Mono.
    fn write_mono(root: &Path) {
        std::fs::create_dir_all(root.join("target/guest/mono/bin")).unwrap();
        std::fs::write(root.join("target/guest/mono/bin/libmono.dll"), "mono").unwrap();
    }

    #[test]
    fn install_copies_the_build_and_uninstall_removes_only_its_folder() {
        let deps = deps::load(&util::root()).unwrap();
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
        write_libs(&root, &deps);
        write_mono(&root);
        let sys32 = root.join(guest::SYSTEM32);
        guest::write_marker(&sys32, guest::Profile::Release, "abc", vec!["d3d11.dll".into()]).unwrap();
        write_wow64(&sys32);
        let tools = base.join("Steam/compatibilitytools.d");
        let other = tools.join("Proton-x");
        std::fs::create_dir_all(&other).unwrap();
        assert!(status(&root, &deps, &tools).contains("not installed"));
        let dest = install_with(&root, &deps, &tools, &[]).unwrap();
        assert!(dest.join("guest/system32.profile").is_file());
        assert!(dest.join("guest/syswow64.profile").is_file());
        assert_eq!(std::fs::read_to_string(dest.join("guest/syswow64/ntdll.dll")).unwrap(), "n32");
        assert_eq!(std::fs::read_to_string(dest.join("guest/mono/bin/libmono.dll")).unwrap(), "mono");
        let s = status(&root, &deps, &tools);
        assert!(s.contains("a release guest DLL set from commit abc") && s.contains("current build"), "{s}");
        assert_eq!(std::fs::read_to_string(dest.join("bin/minwine")).unwrap(), "m");
        assert_eq!(std::fs::read_to_string(dest.join("guest/system32/d3d11.dll")).unwrap(), "d");
        let manifest = std::fs::read_to_string(dest.join("toolmanifest.vdf")).unwrap();
        assert!(manifest.contains("\"/bin/minwine steam-compat %verb%\""));
        assert!(!manifest.contains("require_tool_appid"));
        let vdf = std::fs::read_to_string(dest.join("compatibilitytool.vdf")).unwrap();
        assert!(vdf.contains("\"display_name\" \"minwine\""), "{vdf}");
        // D980: the internal name holds "proton", so Steam resolves the
        // Windows Steam Cloud roots for the tool.
        assert!(vdf.contains("    \"minwine-proton-paths\"\n"), "{vdf}");
        // D1082: the FFmpeg libraries, as files under their SONAMEs alone.
        let mut libs: Vec<_> = std::fs::read_dir(dest.join("lib")).unwrap().flatten().collect();
        libs.sort_by_key(|e| e.file_name());
        let names: Vec<_> = libs.iter().map(|e| e.file_name().into_string().unwrap()).collect();
        assert_eq!(
            names,
            ["avcodec", "avformat", "avutil", "swresample", "swscale"].map(|n| format!("lib{n}_minwine.so.63"))
        );
        assert!(libs.iter().all(|e| e.file_type().unwrap().is_file()));
        assert_eq!(std::fs::read_to_string(dest.join("lib/libavutil_minwine.so.63")).unwrap(), "avutil");
        std::fs::remove_file(dest.join("lib/libavutil_minwine.so.63")).unwrap();
        assert!(!same_build(&root, &deps, &dest), "a tool without a library is not the build");
        // Without a built library nothing is installed over the tool.
        let built = root.join(&deps.ffmpeg.prefix).join("lib/libavutil_minwine.so.63");
        std::fs::rename(&built, base.join("kept")).unwrap();
        let e = install_with(&root, &deps, &tools, &[]).unwrap_err();
        assert!(e.contains("libavutil_minwine.so.N; run `cargo xtask ffmpeg-build` first") && dest.is_dir(), "{e}");
        std::fs::rename(base.join("kept"), &built).unwrap();
        // A reinstall replaces it; a rebuild does not change the copy.
        std::fs::write(root.join("target/release/minwine"), "m2").unwrap();
        assert_eq!(std::fs::read_to_string(dest.join("bin/minwine")).unwrap(), "m");
        assert!(!same_build(&root, &deps, &dest));
        install_with(&root, &deps, &tools, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(dest.join("bin/minwine")).unwrap(), "m2");
        assert!(same_build(&root, &deps, &dest));
        assert!(uninstall(&tools).unwrap());
        assert!(!dest.exists() && other.is_dir());
        assert!(!uninstall(&tools).unwrap());
        // A folder named minwine that is not the tool is left alone.
        std::fs::create_dir_all(tools.join(NAME)).unwrap();
        assert!(uninstall(&tools).is_err() && install_with(&root, &deps, &tools, &[]).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// D1080, D1088: install wants every staged DLL and licence text at its
    /// pinned hash, and names the command that stages the one it does not find.
    #[test]
    fn install_refuses_a_missing_or_stale_staged_dll() {
        let deps = deps::load(&util::root()).unwrap();
        let base = std::env::temp_dir().join(format!("minwine-compat-tool-staged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("repo");
        for f in ["target/release/minwine", "target/release/minwine-child", "target/guest/licenses/l.txt"] {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        write_libs(&root, &deps);
        write_mono(&root);
        let sys32 = root.join(guest::SYSTEM32);
        std::fs::create_dir_all(&sys32).unwrap();
        std::fs::write(sys32.join("ntdll.dll"), "n").unwrap();
        guest::write_marker(&sys32, guest::Profile::Release, "abc", vec!["ntdll.dll".into()]).unwrap();
        write_wow64(&sys32);
        let steam = base.join("Steam");
        let tools = steam.join("compatibilitytools.d");
        let e = install(&root, &deps, &tools).unwrap_err();
        assert!(e.contains(".dll is missing; run `cargo xtask dxvk-stage` first"), "{e}");
        // SHA-256 of "abc" (FIPS 180-4's example).
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let one = [PinnedFile { name: "nvapi64.dll".into(), sha256: sha.into() }];
        let text = [PinnedFile { name: "LICENSE".into(), sha256: sha.into() }];
        let staged = [Staged {
            command: "nvapi-stage",
            dlls: &one,
            dlls32: &[],
            folder: "dxvk-nvapi",
            licenses: &text,
            mono: None,
        }];
        std::fs::write(sys32.join("nvapi64.dll"), "an older build").unwrap();
        let e = install_with(&root, &deps, &tools, &staged).unwrap_err();
        assert!(e.contains("nvapi64.dll is not the pinned one; run `cargo xtask nvapi-stage` first"), "{e}");
        std::fs::write(sys32.join("nvapi64.dll"), "abc").unwrap();
        // Its licence texts and source pointer, in the build and in the tool.
        let licenses = root.join("target/guest/licenses/dxvk-nvapi");
        std::fs::create_dir_all(&licenses).unwrap();
        for (file, wrong) in [("LICENSE", Some("another text")), ("SOURCE.txt", None)] {
            let e = install_with(&root, &deps, &tools, &staged).unwrap_err();
            assert!(e.contains(&format!("{file} is missing; run `cargo xtask nvapi-stage` first")), "{e}");
            if let Some(wrong) = wrong {
                std::fs::write(licenses.join(file), wrong).unwrap();
                let e = install_with(&root, &deps, &tools, &staged).unwrap_err();
                assert!(e.contains(&format!("{file} is not the pinned one")), "{e}");
            }
            std::fs::write(licenses.join(file), "abc").unwrap();
        }
        assert!(!steam.exists(), "nothing written under the Steam root");
        let dest = install_with(&root, &deps, &tools, &staged).unwrap();
        assert!(dest.join("guest/licenses/dxvk-nvapi/LICENSE").is_file());
        assert!(dest.join("guest/licenses/dxvk-nvapi/SOURCE.txt").is_file());

        // D1620: Wine Mono's tree as a whole; without one the build has no
        // place to copy it from.
        let mut pin = deps::load(&util::root()).unwrap().wine_mono;
        pin.licenses.clear();
        std::fs::create_dir_all(root.join("target/guest/licenses/wine-mono")).unwrap();
        std::fs::write(root.join("target/guest/licenses/wine-mono/SOURCE.txt"), "s").unwrap();
        let mono = super::staged(&deps).into_iter().find(|s| s.folder == "wine-mono").unwrap();
        let mono = [Staged { licenses: &[], mono: Some(&pin), ..mono }];
        let e = install_with(&root, &deps, &tools, &mono).unwrap_err();
        assert!(e.contains("mono is not the pinned tree") && e.contains("run `cargo xtask mono-stage` first"), "{e}");
        std::fs::remove_dir_all(root.join("target/guest/mono")).unwrap();
        let e = install_with(&root, &deps, &tools, &mono).unwrap_err();
        assert!(e.contains("mono is missing") && e.contains("`cargo xtask mono-stage` first"), "{e}");
        write_mono(&root);

        // D1087, D1170: a tree without one of a component's DLLs, and one with
        // another of its name (Mesa's own build of another version, say), in
        // each width.
        std::fs::remove_file(sys32.join("nvapi64.dll")).unwrap();
        for folder in ["mesa", "dxvk", "dxvk-nvapi"] {
            let component = super::staged(&deps).into_iter().find(|s| s.folder == folder).unwrap();
            assert!(!component.dlls.is_empty() && !component.dlls32.is_empty(), "{folder} has DLLs of both widths");
            let native = component.dlls.iter().map(|d| (d, std::slice::from_ref(d), &[][..], sys32.clone()));
            let wow64 = component.dlls32.iter().map(|d| (d, &[][..], std::slice::from_ref(d), guest::syswow64(&sys32)));
            for (dll, dlls, dlls32, dir) in native.chain(wow64) {
                let (path, alone) = (dir.join(&dll.name), [Staged { dlls, dlls32, ..component }]);
                for stale in [false, true] {
                    if stale {
                        std::fs::write(&path, "another version").unwrap();
                    }
                    let e = install_with(&root, &deps, &tools, &alone).unwrap_err();
                    let why = if stale { "is not the pinned one" } else { "is missing" };
                    let want = format!("{} {why}; run `cargo xtask {}` first", path.display(), component.command);
                    assert!(e.contains(&want), "{e}");
                }
            }
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_package_installs_as_its_own_labelled_tool_beside_minwine() {
        let base = std::env::temp_dir().join(format!("minwine-install-package-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let pkg = base.join("pkg").join(NAME);
        std::fs::create_dir_all(pkg.join("bin")).unwrap();
        std::fs::write(pkg.join(MARKER), "minwine compatibility tool (D812)\n").unwrap();
        std::fs::write(pkg.join("compatibilitytool.vdf"), compatibilitytool_vdf(&internal_name(NAME), NAME)).unwrap();
        std::fs::write(pkg.join("bin/minwine"), "m").unwrap();
        let tarball = base.join("minwine-0.0.0-1-x86_64.tar.xz");
        util::run(
            std::process::Command::new("tar").arg("-cJf").arg(&tarball).arg("-C").arg(base.join("pkg")).arg(NAME),
        )
        .unwrap();
        let tools = base.join("Steam/compatibilitytools.d");
        let existing = tools.join(NAME);
        std::fs::create_dir_all(existing.join("bin")).unwrap();
        std::fs::write(existing.join(MARKER), "older minwine").unwrap();
        let dest = install_package(&tarball, &tools).unwrap();
        assert_eq!(dest, tools.join("minwine-0.0.0-1"));
        let vdf = std::fs::read_to_string(dest.join("compatibilitytool.vdf")).unwrap();
        assert!(
            vdf.contains("\"minwine-0.0.0-1-proton-paths\"") && vdf.contains("\"display_name\" \"minwine 0.0.0-1\""),
            "{vdf}"
        );
        assert_eq!(std::fs::read_to_string(dest.join("bin/minwine")).unwrap(), "m");
        assert!(existing.join(MARKER).is_file(), "the minwine tool stays");
        // Installing the same package again replaces its own folder.
        install_package(&tarball, &tools).unwrap();
        assert!(dest.join("bin/minwine").is_file());
        // A folder of the label that is not minwine's is refused, and kept.
        let other = tools.join("minwine-0.0.0-2");
        std::fs::create_dir_all(&other).unwrap();
        let tarball2 = base.join("minwine-0.0.0-2-x86_64.tar.xz");
        std::fs::copy(&tarball, &tarball2).unwrap();
        assert!(install_package(&tarball2, &tools).is_err() && other.is_dir());
        // Names that are not packages are refused.
        assert!(package_label(Path::new("minwine-x.tar.xz")).is_err());
        assert_eq!(package_label(Path::new("/p/minwine-0.0.0-1-dirty-x86_64.tar.xz")).unwrap(), "0.0.0-1-dirty");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// D821: install takes only a release set whose files match its
    /// marker, and refuses before writing anything under the Steam root.
    #[test]
    fn install_refuses_a_debug_unmarked_or_changed_guest_set() {
        let deps = deps::load(&util::root()).unwrap();
        let base = std::env::temp_dir().join(format!("minwine-compat-tool-set-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("repo");
        for f in ["target/release/minwine", "target/release/minwine-child", "target/guest/licenses/l.txt"] {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        write_libs(&root, &deps);
        write_mono(&root);
        let sys32 = root.join(guest::SYSTEM32);
        std::fs::create_dir_all(&sys32).unwrap();
        std::fs::write(sys32.join("ntdll.dll"), "n").unwrap();
        let steam = base.join("Steam");
        let tools = steam.join("compatibilitytools.d");
        let refused = |want: &str| {
            let e = install(&root, &deps, &tools).unwrap_err();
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
        refused("syswow64 has no profile marker");
        write_wow64(&sys32);
        assert!(install_with(&root, &deps, &tools, &[]).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }
}
