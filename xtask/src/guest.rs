//! Building the guest DLLs (plan §3.1) and the guest test programs (§3.2).

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::m9check::Json;
use crate::util::{self, Result};

pub const GUEST_TARGET: &str = "x86_64-pc-windows-gnu";

/// Guest DLLs whose file name is not a Rust library name: (the library's
/// file, the DLL's).
const DLL_FILE_NAMES: [(&str, &str); 1] = [("vulkan_1.dll", "vulkan-1.dll")];

/// Those whose 32-bit DLL has a name of its own (D1180).
const WOW64_FILE_NAMES: [(&str, &str); 1] = [("steamclient64.dll", "steamclient.dll")];

/// The guest programs the guest workspace builds, copied beside the DLLs
/// (D837; msiexec.exe, D927; icacls.exe, D951; regsvr32.exe, D1139).
const GUEST_EXES: [&str; 4] = ["steam.exe", "msiexec.exe", "icacls.exe", "regsvr32.exe"];

/// Those of them that SysWOW64 has too, built for i686 (D1139, D1151).
const WOW64_EXES: [&str; 2] = ["regsvr32", "msiexec"];

/// The guest crate whose RustCrypto closure turns on `alloc` features
/// (`zeroize/alloc` through rsa, dsa and der; `hybrid-array/alloc` through
/// ml-dsa). The guest packages that reach it build apart from the rest
/// (D976).
const ALLOC_ROOT: &str = "cng";

/// The variable ntdll's build script reads (D1406). Only
/// [`build_filled_dlls`] sets it: one in the caller's environment reaches no
/// other build.
const FILL_FREED: &str = "MINWINE_FILL_FREED";

fn cargo() -> Command {
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.env_remove(FILL_FREED);
    cmd
}

/// The guest workspace's `cargo metadata` for the guest target, with
/// `adjust` applied (the package build's `--locked`).
fn guest_metadata(ws: &Path, adjust: &dyn Fn(&mut Command)) -> Result<Json> {
    let mut cmd = cargo();
    cmd.current_dir(ws).args(["metadata", "--format-version", "1", "--filter-platform", GUEST_TARGET]);
    adjust(&mut cmd);
    crate::package::parse_json(&util::output(&mut cmd)?)
}

/// The guest workspace members whose normal dependencies reach
/// [`ALLOC_ROOT`], by name and sorted: the DLLs that get its `alloc`
/// features (D976). Read from the resolve graph, so a DLL that starts to
/// use cng joins the group by itself.
fn alloc_group(meta: &Json) -> Result<Vec<String>> {
    use crate::package::{arr, get, get_str};
    use std::collections::{BTreeMap, BTreeSet};
    let names: BTreeMap<&str, &str> =
        arr(get(meta, "packages")).iter().filter_map(|p| Some((get_str(p, "id")?, get_str(p, "name")?))).collect();
    let root = names
        .iter()
        .find(|(_, n)| **n == ALLOC_ROOT)
        .map(|(id, _)| *id)
        .ok_or_else(|| format!("cargo metadata: no package {ALLOC_ROOT} in the guest workspace (D976)"))?;
    let nodes: BTreeMap<&str, &Json> = arr(get(get(meta, "resolve").ok_or("cargo metadata: no resolve")?, "nodes"))
        .iter()
        .filter_map(|n| Some((get_str(n, "id")?, n)))
        .collect();
    let mut group = Vec::new();
    for member in arr(get(meta, "workspace_members")) {
        let Json::Str(member) = member else { continue };
        let mut seen = BTreeSet::from([member.as_str()]);
        let mut queue = vec![member.as_str()];
        while let Some(id) = queue.pop() {
            for dep in nodes.get(id).map_or(&[][..], |n| arr(get(n, "deps"))) {
                let normal =
                    arr(get(dep, "dep_kinds")).iter().any(|k| matches!(get(k, "kind"), Some(Json::Null) | None));
                if let Some(pkg) = get_str(dep, "pkg")
                    && normal
                    && seen.insert(pkg)
                {
                    queue.push(pkg);
                }
            }
        }
        if seen.contains(root)
            && let Some(name) = names.get(member.as_str())
        {
            group.push((*name).to_string());
        }
    }
    group.sort();
    Ok(group)
}

/// The DLL files cargo makes for the guest workspace's members, by their
/// names in its output folder and sorted. The folder also keeps the DLLs of
/// crates that are gone, which must not reach System32.
fn member_dlls(meta: &Json) -> Vec<String> {
    use crate::package::{arr, get, get_str};
    let is = |j: &Json, s: &str| matches!(j, Json::Str(v) if v == s);
    let members = arr(get(meta, "workspace_members"));
    let mut out: Vec<String> = arr(get(meta, "packages"))
        .iter()
        .filter(|p| get_str(p, "id").is_some_and(|id| members.iter().any(|m| is(m, id))))
        .flat_map(|p| arr(get(p, "targets")))
        .filter(|t| arr(get(t, "crate_types")).iter().any(|k| is(k, "cdylib")))
        .filter_map(|t| Some(format!("{}.dll", get_str(t, "name")?.replace('-', "_"))))
        .collect();
    out.sort();
    out
}

/// Copy the built `dlls` from cargo's output folder into `sys32`, under
/// their names there: one of `named`, else of [`DLL_FILE_NAMES`]. Returns those
/// names; every other file of the output folder stays behind.
fn copy_dlls(ws: &Path, out_dir: &Path, sys32: &Path, dlls: &[String], named: &[(&str, &str)]) -> Result<Vec<String>> {
    let mut written = Vec::new();
    for file in dlls {
        let built = out_dir.join(file);
        let name = match named.iter().chain(&DLL_FILE_NAMES).find(|(lib, _)| lib == file) {
            Some((_, dll)) => std::ffi::OsString::from(*dll),
            None => installed_name(ws, &built),
        };
        util::copy_new(&built, &sys32.join(&name))?;
        written.push(name.to_string_lossy().into_owned());
    }
    Ok(written)
}

/// The package selections of the guest build, in order (D976): the
/// [`alloc_group`] first (none if it is empty), then the rest of the
/// workspace, so cargo unifies the group's `alloc` features only among the
/// group's own DLLs. [`WOW64_ONLY`] is not in the 64-bit set.
fn selections(group: &[String]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    if !group.is_empty() {
        out.push(group.iter().flat_map(|p| ["-p".to_string(), p.clone()]).collect());
    }
    let mut rest = vec!["--workspace".to_string()];
    rest.extend(group.iter().map(String::as_str).chain(WOW64_ONLY).flat_map(|p| ["--exclude".into(), p.to_string()]));
    out.push(rest);
    out
}

/// The packages `cargo tree -f '{p} [{f}]'` output lists with an `alloc`
/// feature turned on, each once.
fn with_alloc(tree: &str) -> Vec<String> {
    let mut out: Vec<String> = tree
        .lines()
        .filter_map(|l| {
            let (pkg, rest) = l.rsplit_once(" [")?;
            let (features, _) = rest.split_once(']')?;
            features.split(',').any(|f| f == "alloc").then(|| pkg.trim().to_string())
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `check-guest-binaries`' check of the split build (D976): the guest
/// packages outside the [`alloc_group`], resolved together as the second
/// build resolves them, turn on no `alloc` feature of any crate. One that
/// did would put `alloc` into every DLL that links `rtl` (its `md-5`), and
/// those without an allocator would stop linking.
pub fn alloc_outside_group(root: &Path) -> Result<Vec<String>> {
    let ws = root.join("guest-dlls");
    let group = alloc_group(&guest_metadata(&ws, &|_| {})?)?;
    let rest = selections(&group).pop().unwrap_or_default();
    let tree = util::output(
        cargo()
            .current_dir(&ws)
            .args(["tree", "--target", GUEST_TARGET, "-e", "normal", "--prefix", "none", "-f", "{p} [{f}]"])
            .args(&rest),
    )?;
    Ok(with_alloc(&tree)
        .into_iter()
        .map(|p| {
            format!(
                "{p} has its `alloc` feature in the guest build of the DLLs outside {group:?} (the {ALLOC_ROOT} \
                 group); only that group may turn `alloc` on (D976)"
            )
        })
        .collect())
}

/// `cargo xtask guest-clippy [--target TRIPLE]`: `cargo clippy -- -D
/// warnings` over the guest workspace for `target`, in the build's two
/// selections (D976). rustc asks for a global allocator when it checks a
/// DLL that links `alloc`, so one run over the whole workspace fails on the
/// DLLs that have none, as the build would. For [`GUEST_TARGET32`] it takes
/// [`WOW64_DLLS`] only.
pub fn clippy(root: &Path, target: &str) -> Result<()> {
    let ws = root.join("guest-dlls");
    let group = alloc_group(&guest_metadata(&ws, &|_| {})?)?;
    for selection in if target == GUEST_TARGET32 { wow64_selections(&group) } else { selections(&group) } {
        util::run(
            cargo()
                .current_dir(&ws)
                .args(["clippy", "--target", target])
                .args(&selection)
                .args(["--", "-D", "warnings"]),
        )?;
    }
    Ok(())
}

/// `cargo xtask guest-dlls [--release]`: build the separate guest workspace
/// and copy the DLLs to `target/guest/system32/`.
pub fn build_dlls(root: &Path, release: bool) -> Result<()> {
    build_dlls_into(root, release, &root.join(SYSTEM32), None, &|_| {})
}

/// `cargo xtask guest-dlls --fill-freed [--release]`: [`build_dlls`] with an
/// ntdll whose heap overwrites what is freed (D1406). The set is for tests: it
/// gets no marker, so no release run, install or package takes it (D821).
pub fn build_filled_dlls(root: &Path, release: bool) -> Result<()> {
    let sys32 = root.join(SYSTEM32);
    build_dlls_into(root, release, &sys32, None, &|cmd| {
        cmd.env(FILL_FREED, "1");
    })?;
    unmark(&sys32)?;
    unmark(&syswow64(&sys32))?;
    println!("a test set, not marked: its heap overwrites freed memory (D1406); `{REBUILD}` makes a normal one");
    Ok(())
}

/// The Rust target of the 32-bit guest DLLs (D1125, D1126).
pub const GUEST_TARGET32: &str = "i686-pc-windows-gnu";

/// Where `guest-dlls` puts the 32-bit DLLs, the prefix's SysWOW64 (D1126):
/// beside the System32 folder `sys32`, where the runtime looks (D1140).
pub fn syswow64(sys32: &Path) -> PathBuf {
    sys32.with_file_name("syswow64")
}

/// The guest DLLs built for i686 so far: WoW64 slice 1's set (D1127, D1129)
/// and slice 4's (D1133), then D1137's, D1144's, D1146's, D1147's, D1148's,
/// D1150's, D1151's, D1165's, D1171's and D1175's. The others follow as their modules are ported.
pub const WOW64_DLLS: [&str; 90] = [
    "ntdll",
    "kernelbase",
    "kernel32",
    "bcryptprimitives",
    "advapi32",
    "gdi32",
    "user32",
    "combase",
    "ole32",
    "oleaut32",
    "shell32",
    "shfolder",
    "comctl32",
    "comdlg32",
    "shcore",
    "winspool",
    "msimg32",
    "version",
    "mpr",
    "riched20",
    "msftedit",
    "shlwapi",
    "uxtheme",
    "dwmapi",
    "imm32",
    "bcrypt",
    "crypt32",
    "wintrust",
    "sensapi",
    "wininet",
    "dbghelp",
    "faultrep",
    "gameux",
    "ws2_32",
    "wsock32",
    "iphlpapi",
    "psapi",
    "powrprof",
    "userenv",
    "wtsapi32",
    "secur32",
    "ncrypt",
    "imagehlp",
    "cfgmgr32",
    "cryptsp",
    "winmm",
    "mmdevapi",
    "usp10",
    "setupapi",
    "winhttp",
    "gdiplus",
    "rpcrt4",
    "msvcrt",
    "ucrtbase",
    "vcruntime140",
    "msvcp140",
    "msvcp140_2",
    "avrt",
    "tbs",
    "ntdsapi",
    "hid",
    "xinput1_1",
    "xinput1_2",
    "xinput1_3",
    "xinput1_4",
    "xinput9_1_0",
    "dinput",
    "dinput8",
    "dsound",
    "msi",
    "d3dcompiler_47",
    "vulkan-1",
    "xaudio2_9",
    "mfplat",
    "mfreadwrite",
    "mfmediaengine",
    "wmadmod",
    "mscoree",
    "oleacc",
    "cabinet",
    "urlmon",
    "advpack",
    "sfc",
    "fusion",
    "msvcr80",
    "msvcp80",
    "pdh",
    "uiautomationcore",
    "steamclient64",
    "msacm32",
];

/// Those of them that only a 32-bit process has: the Visual C++ 2005 runtime
/// (D1637).
pub const WOW64_ONLY: [&str; 2] = ["msvcr80", "msvcp80"];

/// The cargo package of one of [`WOW64_DLLS`]: the DLL's name, except
/// where a host crate has it (`crates/winmm`, the logic of our winmm.dll).
fn wow64_package(dll: &'static str) -> &'static str {
    match dll {
        "winmm" => "winmm-dll",
        "dsound" => "dsound-dll",
        _ => dll,
    }
}

/// The package selections of the 32-bit build: [`WOW64_DLLS`] and
/// [`WOW64_EXES`] split as
/// [`selections`] splits the workspace (D976).
fn wow64_selections(group: &[String]) -> Vec<Vec<String>> {
    let all = WOW64_DLLS.into_iter().map(wow64_package).chain(WOW64_EXES);
    let (alloc, rest): (Vec<&str>, Vec<&str>) = all.partition(|d| group.iter().any(|g| g == d));
    [alloc, rest]
        .into_iter()
        .filter(|s| !s.is_empty())
        .map(|s| s.iter().flat_map(|p| ["-p".to_string(), p.to_string()]).collect())
        .collect()
}

/// Build [`WOW64_DLLS`] for [`GUEST_TARGET32`] into the folder `dst_dir`,
/// otherwise as [`build_dlls_into`] builds the 64-bit set, with a marker of
/// its own (D821, D1149).
fn build_wow64_dlls(
    root: &Path,
    profile: Profile,
    dst_dir: &Path,
    group: &[String],
    target_dir: Option<&Path>,
    adjust: &dyn Fn(&mut Command),
) -> Result<()> {
    let ws = root.join("guest-dlls");
    let release = profile == Profile::Release;
    for selection in wow64_selections(group) {
        let mut cmd = cargo();
        cmd.current_dir(&ws).args(["build", "--target", GUEST_TARGET32]).args(&selection);
        if release {
            cmd.arg("--release");
        }
        if let Some(t) = target_dir {
            cmd.arg("--target-dir").arg(t);
        }
        adjust(&mut cmd);
        util::run(&mut cmd)?;
    }
    let out_dir = target_dir.map_or_else(|| ws.join("target"), Path::to_path_buf);
    let out_dir = out_dir.join(GUEST_TARGET32).join(profile.name());
    std::fs::create_dir_all(dst_dir).map_err(|e| format!("{}: {e}", dst_dir.display()))?;
    unmark(dst_dir)?;
    // The packages' names; cargo names a library's file with underscores.
    let files = WOW64_DLLS.map(|d| format!("{}.dll", d.replace('-', "_")));
    let mut written = copy_dlls(&ws, &out_dir, dst_dir, &files, &WOW64_FILE_NAMES)?;
    println!("copied {} 32-bit DLLs to {}", written.len(), dst_dir.display());
    for exe in WOW64_EXES.map(|e| format!("{e}.exe")) {
        util::copy_new(&out_dir.join(&exe), &dst_dir.join(&exe))?;
        written.push(exe);
    }
    let m = write_marker(dst_dir, profile, &crate::compattool::commit(root), written)?;
    println!("wrote {} ({} set of {} files, D821)", marker_path(dst_dir).display(), m.profile.name(), m.files.len());
    Ok(())
}

/// [`build_dlls`] into the System32 folder `sys32`, and the 32-bit set into
/// the folder `syswow64` beside it, with the guest
/// workspace's own target directory unless `target_dir` names another, and
/// `adjust` applied to each cargo command (D823's package build: its own
/// target directory, remapped paths and stripped symbols). The workspace
/// builds in two cargo invocations on the same target directory (D976):
/// the DLLs that reach cng, then the rest, so cng's `alloc` features stay
/// out of ntdll and every other DLL.
pub fn build_dlls_into(
    root: &Path,
    release: bool,
    sys32: &Path,
    target_dir: Option<&Path>,
    adjust: &dyn Fn(&mut Command),
) -> Result<()> {
    // Both widths of xaudio2_9.dll link it (D1601).
    crate::faudio::build(root)?;
    let ws = root.join("guest-dlls");
    let meta = guest_metadata(&ws, adjust)?;
    let group = alloc_group(&meta)?;
    for selection in selections(&group) {
        let mut cmd = cargo();
        cmd.current_dir(&ws).args(["build", "--target", GUEST_TARGET]).args(&selection);
        if release {
            cmd.arg("--release");
        }
        if let Some(t) = target_dir {
            cmd.arg("--target-dir").arg(t);
        }
        adjust(&mut cmd);
        util::run(&mut cmd)?;
    }
    let profile = if release { "release" } else { "debug" };
    let out_dir = target_dir.map_or_else(|| ws.join("target"), Path::to_path_buf).join(GUEST_TARGET).join(profile);
    let sys32 = sys32.to_path_buf();
    std::fs::create_dir_all(&sys32).map_err(|e| e.to_string())?;
    let marker = marker_path(&sys32);
    unmark(&sys32)?;
    let mut dlls = member_dlls(&meta);
    dlls.retain(|file| !WOW64_ONLY.iter().any(|only| file.strip_suffix(".dll") == Some(only)));
    let mut written = copy_dlls(&ws, &out_dir, &sys32, &dlls, &[])?;
    println!("copied {} DLLs to {}", written.len(), sys32.display());
    // The notices of the texts the DLLs' tables are generated from (D1115,
    // D1116), where the staged components keep theirs.
    if let Some(guest) = sys32.parent() {
        crate::texts::stage_notices(root, &crate::deps::load(root)?, guest)?;
    }
    // The guest programs minwine installs (D837's `steam.exe`, which the CLI
    // copies into the prefix under `--steam`): beside the DLLs, so a build
    // or a package carries them as one set.
    for exe in GUEST_EXES {
        let (src, dst) = (out_dir.join(exe), sys32.join(exe));
        util::copy_new(&src, &dst)?;
        written.push((*exe).to_string());
    }
    for name in stale_absent_dlls(&sys32)? {
        let path = sys32.join(&name);
        std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("removed {} (an absent DLL no longer in docs/absent-dlls.txt)", path.display());
    }
    let absent = write_absent_dlls(&sys32)?;
    println!("wrote {} absent DLLs (docs/absent-dlls.txt, D735) to {}", absent.len(), sys32.display());
    written.extend(absent);
    let profile = if release { Profile::Release } else { Profile::Debug };
    let m = write_marker(&sys32, profile, &crate::compattool::commit(root), written)?;
    println!(
        "wrote {} ({} set of {} files, commit {}, D821)",
        marker.display(),
        m.profile.name(),
        m.files.len(),
        m.commit
    );
    build_wow64_dlls(root, profile, &syswow64(&sys32), &group, target_dir, adjust)
}

/// D821: the old marker of the set in `dir` goes before a copy, so one that
/// fails part way leaves an unmarked folder, which no release run or install
/// takes.
fn unmark(dir: &Path) -> Result<()> {
    let marker = marker_path(dir);
    match std::fs::remove_file(&marker) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", marker.display())),
        _ => Ok(()),
    }
}

/// Where `guest-dlls` puts the guest DLLs, relative to the checkout.
pub const SYSTEM32: &str = "target/guest/system32";

/// The command that makes a set every release run takes (D821).
pub const REBUILD: &str = "cargo xtask guest-dlls --release";

/// The profile a guest DLL set was built in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Debug,
    Release,
}

impl Profile {
    pub fn name(self) -> &'static str {
        match self {
            Profile::Debug => "debug",
            Profile::Release => "release",
        }
    }
}

/// D821: what `guest-dlls` wrote into a System32 folder, kept beside it
/// in `<folder>.profile` (`target/guest/system32.profile`), never inside
/// it: the folder is the guest's `C:\Windows\System32`, where Windows has
/// no such file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    pub profile: Profile,
    /// The checkout's commit (`compattool::commit`: `+changes` when the
    /// working tree differed from it).
    pub commit: String,
    /// [`set_sha256`] of `files`.
    pub set_sha256: String,
    /// The files `guest-dlls` wrote, sorted: the built DLLs and D735's
    /// absent ones. Staged DLLs (DXVK, vkd3d-proton, DXVK-NVAPI, Mesa) are
    /// not in it.
    pub files: Vec<String>,
}

impl Marker {
    pub fn render(&self) -> String {
        format!(
            "# The guest DLL set `cargo xtask guest-dlls` wrote into the folder beside this file (D821).\n\
             # set-sha256 is the SHA-256 of `sha256sum <files>` run in that folder.\n\
             profile = {}\ncommit = {}\nset-sha256 = {}\nfiles = {}\n",
            self.profile.name(),
            self.commit,
            self.set_sha256,
            self.files.join(" ")
        )
    }

    pub fn parse(text: &str) -> Result<Marker> {
        let mut fields = std::collections::BTreeMap::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let (k, v) = line.split_once('=').ok_or_else(|| format!("not `key = value`: {line:?}"))?;
            if fields.insert(k.trim(), v.trim()).is_some() {
                return Err(format!("{} given twice", k.trim()));
            }
        }
        let field = |k: &str| fields.get(k).copied().ok_or_else(|| format!("no {k}"));
        let profile = match field("profile")? {
            "debug" => Profile::Debug,
            "release" => Profile::Release,
            o => return Err(format!("profile {o:?} is neither debug nor release")),
        };
        let commit = field("commit")?.to_string();
        let set_sha256 = field("set-sha256")?.to_string();
        if set_sha256.len() != 64 || !set_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("set-sha256 {set_sha256:?} is not a SHA-256"));
        }
        let files: Vec<String> = field("files")?.split_whitespace().map(str::to_string).collect();
        if files.is_empty() {
            return Err("files is empty".into());
        }
        if let Some(bad) = files.iter().find(|f| f.contains(['/', '\\']) || f.starts_with('.')) {
            return Err(format!("file name {bad:?} is not a name in the folder"));
        }
        Ok(Marker { profile, commit, set_sha256, files })
    }
}

/// The marker of the System32 folder `sys32`: `<sys32>.profile`, beside it.
pub fn marker_path(sys32: &Path) -> PathBuf {
    let mut name = sys32.file_name().unwrap_or_default().to_os_string();
    name.push(".profile");
    sys32.with_file_name(name)
}

/// The SHA-256 of `sha256sum <files>`'s output, run in `sys32`: one
/// `<sha256>  <name>` line per file, in the order given.
pub fn set_sha256(sys32: &Path, files: &[String]) -> Result<String> {
    if let Some(gone) = files.iter().find(|f| !sys32.join(f).is_file()) {
        return Err(format!("{gone} is missing"));
    }
    let sums = util::output(Command::new("sha256sum").arg("--").args(files).current_dir(sys32))?;
    sha256_of_text(&sums)
}

fn sha256_of_text(text: &str) -> Result<String> {
    use std::io::Write as _;
    use std::process::Stdio;
    let mut child = Command::new("sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("sha256sum: {e}"))?;
    child.stdin.take().expect("piped").write_all(text.as_bytes()).map_err(|e| format!("sha256sum: {e}"))?;
    let out = child.wait_with_output().map_err(|e| format!("sha256sum: {e}"))?;
    if !out.status.success() {
        return Err(format!("sha256sum: {}", out.status));
    }
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .map(str::to_string)
        .ok_or_else(|| "sha256sum printed nothing".into())
}

/// Write `sys32`'s marker for `files` (sorted here), hashing them as they
/// are now.
pub fn write_marker(sys32: &Path, profile: Profile, commit: &str, mut files: Vec<String>) -> Result<Marker> {
    files.sort();
    files.dedup();
    let m = Marker { profile, commit: commit.to_string(), set_sha256: set_sha256(sys32, &files)?, files };
    util::write(&marker_path(sys32), &m.render())?;
    Ok(m)
}

/// What a System32 folder's marker says about the folder.
#[derive(Debug, PartialEq, Eq)]
pub enum SetState {
    /// No marker beside it.
    Unmarked,
    /// A marker that cannot be read.
    Unreadable(String),
    /// The marked files are as `guest-dlls` wrote them.
    Matches(Marker),
    /// A marked file was changed, replaced or removed since (why).
    Changed(Marker, String),
}

pub fn inspect(sys32: &Path) -> SetState {
    let path = marker_path(sys32);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return SetState::Unmarked,
        Err(e) => return SetState::Unreadable(e.to_string()),
    };
    let m = match Marker::parse(&text) {
        Ok(m) => m,
        Err(e) => return SetState::Unreadable(e),
    };
    match set_sha256(sys32, &m.files) {
        Ok(h) if h == m.set_sha256 => SetState::Matches(m),
        Ok(h) => SetState::Changed(m, format!("its files now hash to {h}")),
        Err(e) => SetState::Changed(m, e),
    }
}

/// D821: refuse (for `what`, e.g. `targets run`) anything but a release
/// set whose files still match its marker.
pub fn require_release(sys32: &Path, what: &str) -> Result<Marker> {
    let (dir, marker) = (sys32.display(), marker_path(sys32));
    let marker = marker.display();
    Err(match inspect(sys32) {
        SetState::Matches(m) if m.profile == Profile::Release => return Ok(m),
        SetState::Matches(m) => format!(
            "{what}: {dir} holds a debug guest DLL set ({marker}: commit {}); a release run takes only release \
             guest DLLs (D821, D820). Run `{REBUILD}` first",
            m.commit
        ),
        SetState::Unmarked => format!(
            "{what}: {dir} has no profile marker ({marker} is missing), so its guest DLLs may be a debug or an \
             older build (D821). Run `{REBUILD}` first"
        ),
        SetState::Unreadable(e) => {
            format!(
                "{what}: {marker} cannot be read ({e}), so {dir}'s profile is unknown (D821). Run `{REBUILD}` first"
            )
        }
        SetState::Changed(m, why) => format!(
            "{what}: {dir} no longer matches its marker ({marker}: a {} set of commit {}; {why}), so it is a \
             stale or mixed set (D821). Run `{REBUILD}` first",
            m.profile.name(),
            m.commit
        ),
    })
}

/// The set's record for a run's metadata: (key, value), `None` when the
/// marker does not say. `profile` is `debug`, `release`, `unmarked` or
/// `unreadable`; `matches` whether the files still hash to the marker's
/// `set-sha256`.
pub fn record(sys32: &Path) -> [(&'static str, Option<String>); 4] {
    let (profile, m, matches) = match inspect(sys32) {
        SetState::Unmarked => ("unmarked".to_string(), None, None),
        SetState::Unreadable(_) => ("unreadable".to_string(), None, None),
        SetState::Matches(m) => (m.profile.name().to_string(), Some(m), Some(true)),
        SetState::Changed(m, _) => (m.profile.name().to_string(), Some(m), Some(false)),
    };
    [
        ("profile", Some(profile)),
        ("commit", m.as_ref().map(|m| m.commit.clone())),
        ("set_sha256", m.map(|m| m.set_sha256)),
        ("matches", matches.map(|b| if b { "yes" } else { "no" }.to_string())),
    ]
}

/// [`record`] as a JSON object, for `targets run`'s `metadata.json`.
pub fn record_json(sys32: &Path) -> crate::m9check::Json {
    use crate::m9check::Json;
    Json::Obj(record(sys32).into_iter().map(|(k, v)| (k.to_string(), v.map_or(Json::Null, Json::Str))).collect())
}

/// The file name in SysWOW64 of `lib`, one of [`WOW64_DLLS`].
pub(crate) fn wow64_name(root: &Path, lib: &str) -> String {
    let file = format!("{lib}.dll");
    match WOW64_FILE_NAMES.iter().chain(&DLL_FILE_NAMES).find(|(built, _)| *built == file) {
        Some((_, name)) => (*name).to_string(),
        None => installed_name(&root.join("guest-dlls"), Path::new(&file)).to_string_lossy().into_owned(),
    }
}

/// The name a built DLL takes in System32: its `exports.def`'s `LIBRARY`
/// when that is not a `.dll` (winspool.drv, D753), else the file's name.
pub(crate) fn installed_name(ws: &Path, built: &Path) -> std::ffi::OsString {
    let stem = built.file_stem().unwrap_or_default();
    let def = ws.join(stem).join("exports.def");
    if let Ok(text) = std::fs::read_to_string(&def)
        && let Some(lib) = crate::defs::parse(&text).library
        && !lib.ends_with(".dll")
    {
        return lib.into();
    }
    built.file_name().unwrap_or_default().to_os_string()
}

/// D735: each DLL of `docs/absent-dlls.txt` as a PE with no exports, so a
/// program importing it loads and its imports fail closed by name.
fn write_absent_dlls(sys32: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for name in loader::thunks::absent_dlls() {
        let dst = sys32.join(name);
        util::replace_file(&dst, |new| std::fs::write(new, pe::absent_dll_image(name)))?;
        names.push(name.to_string());
    }
    Ok(names)
}

/// The absent DLLs (D735) an earlier `guest-dlls` left in `sys32` whose names
/// have since left `docs/absent-dlls.txt`, sorted. One would hide that the DLL
/// which took its place is missing (`opengl32.dll`, now Mesa's: D1087). Only a
/// file that is byte for byte the absent image of its own name counts, so a
/// staged DLL never does.
pub fn stale_absent_dlls(sys32: &Path) -> Result<Vec<String>> {
    let mut stale = Vec::new();
    for entry in std::fs::read_dir(sys32).map_err(|e| format!("{}: {e}", sys32.display()))?.flatten() {
        let Ok(name) = entry.file_name().into_string() else { continue };
        if !name.ends_with(".dll") || loader::thunks::is_absent_dll(&name) {
            continue;
        }
        let image = pe::absent_dll_image(&name);
        let same_size = entry.metadata().is_ok_and(|m| m.is_file() && m.len() == image.len() as u64);
        if same_size && std::fs::read(entry.path()).is_ok_and(|b| b == image) {
            stale.push(name);
        }
    }
    stale.sort();
    Ok(stale)
}

/// Build level declared in a test program's header (plan §3.2):
/// `// level: freestanding | ntdll-only | kernel32-only | crt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// No libraries and no imports at all (M2, D30). The program reports
    /// through its exit code.
    Freestanding,
    NtdllOnly,
    Kernel32Only,
    Crt,
}

fn header_value<'a>(src: &'a str, key: &str) -> Option<&'a str> {
    src.lines()
        .take(20)
        .find_map(|l| l.trim().strip_prefix("//")?.trim().strip_prefix(key)?.strip_prefix(':').map(str::trim))
}

pub fn level_of(src: &str) -> Result<Level> {
    match header_value(src, "level") {
        Some("freestanding") => Ok(Level::Freestanding),
        Some("ntdll-only") => Ok(Level::NtdllOnly),
        Some("kernel32-only") => Ok(Level::Kernel32Only),
        Some("crt") => Ok(Level::Crt),
        Some(o) => Err(format!("unknown level {o:?}")),
        None => Err("missing `// level: ...` header".into()),
    }
}

/// `cargo xtask guest-progs`: compile `tests/guest-progs/*.c` and `*.cpp`
/// with the pinned llvm-mingw clang (`$MINGW_CC`, default
/// `x86_64-w64-mingw32-clang`; `$MINGW_CXX`, `...-clang++`, for C++) into
/// `target/guest-progs/`. Header lines: `// level:` (required),
/// `// output: dll` (a DLL with entry `DllMain` and an import library
/// `lib<name>.a`; DLLs are built first), `// link: <libs>` (libraries,
/// e.g. a test DLL's, searched in `target/guest-progs/`), `// cflags:` and
/// `// rc: <file>.rc` (a resource script in `tests/guest-progs/`, compiled
/// with the toolchain's windres, `$WINDRES` overrides, without the
/// preprocessor, and linked in: D441's PNG icon resources).
/// Each `tests/guest-progs/<name>.def` becomes an import library
/// `lib<name>.a` first, for exports mingw's own libraries lack (D82), with
/// the toolchain's own dlltool (`$DLLTOOL` overrides).
///
/// `// abi: msvc` builds the program for the Microsoft C++ ABI instead
/// (D167): see [`build_msvc`].
///
/// `// arch: x86` builds a 32-bit (i386) program with the toolchain's
/// `i686-w64-mingw32-clang` (`$MINGW_CC_X86` overrides) and its own import
/// libraries (D1126); no header, or `// arch: x64`, is the default x86-64.
/// Its import libraries, of the `.def` files and of 32-bit test DLLs, are
/// in `x86/` below the output directory; a `.def` name is a cdecl function
/// or data there, as the CRT's are (D1150), and a C++ name is the x86 one of
/// the same function (D1175).
pub fn build_progs(root: &Path, only: &[String]) -> Result<Vec<PathBuf>> {
    let cc = std::env::var("MINGW_CC").unwrap_or_else(|_| "x86_64-w64-mingw32-clang".into());
    let cxx = std::env::var("MINGW_CXX").unwrap_or_else(|_| "x86_64-w64-mingw32-clang++".into());
    // The dlltool beside `$MINGW_CC`, not the first on PATH: GNU binutils'
    // (mingw-w64-binutils in /usr/bin) writes long-format import libraries,
    // and lld then orders a program's import descriptors differently, which
    // changes DLL initialization and detach order (msvcrt_flush_detach).
    let dlltool = match std::env::var_os("DLLTOOL") {
        Some(d) => PathBuf::from(d),
        None => toolchain_bin(&cc)?.join("x86_64-w64-mingw32-dlltool"),
    };
    let out = root.join("target/guest-progs");
    let lib32 = out.join("x86");
    std::fs::create_dir_all(&lib32).map_err(|e| e.to_string())?;
    let mut built = Vec::new();
    let mut defs: Vec<PathBuf> = std::fs::read_dir(root.join("tests/guest-progs"))
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "def"))
        .collect();
    defs.sort();
    for def in defs {
        let lib = out.join(format!("lib{}.a", def.file_stem().unwrap().to_string_lossy()));
        util::run(Command::new(&dlltool).args(["-m", "i386:x86-64", "-d"]).arg(&def).arg("-l").arg(&lib))?;
        println!("built {}", lib.display());
        let lib = lib32.join(lib.file_name().unwrap());
        let def32 = lib32.join(def.file_name().unwrap());
        let text = x86_def(&util::read(&def)?).map_err(|e| format!("{}: {e}", def.display()))?;
        std::fs::write(&def32, text).map_err(|e| format!("{}: {e}", def32.display()))?;
        util::run(Command::new(&dlltool).args(["-m", "i386", "-d"]).arg(&def32).arg("-l").arg(&lib))?;
    }
    let mut srcs: Vec<PathBuf> = std::fs::read_dir(root.join("tests/guest-progs"))
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "c" || e == "cpp" || e == "cs"))
        .collect();
    srcs.sort();
    let is = |p: &PathBuf, name: &String| p.file_stem().is_some_and(|s| s.to_str() == Some(name));
    if let Some(unknown) = only.iter().find(|n| !srcs.iter().any(|p| is(p, n))) {
        return Err(format!("no program {unknown} in tests/guest-progs"));
    }
    srcs.retain(|p| only.is_empty() || only.iter().any(|n| is(p, n)));
    let (dotnet, srcs): (Vec<_>, Vec<_>) = srcs.into_iter().partition(|p| p.extension().is_some_and(|e| e == "cs"));
    let mut progs = Vec::new();
    for src in srcs {
        let text = util::read(&src)?;
        progs.push((header_value(&text, "output") == Some("dll"), src, text));
    }
    // DLLs first: programs link their import libraries.
    progs.sort_by_key(|(dll, _, _)| !*dll);
    for (dll, src, text) in progs {
        let level = level_of(&text).map_err(|e| format!("{}: {e}", src.display()))?;
        let x86 = arch_is_x86(&text).map_err(|e| format!("{}: {e}", src.display()))?;
        let exe = out.join(src.with_extension(if dll { "dll" } else { "exe" }).file_name().unwrap());
        if x86 {
            build_x86(&cc, &out, &src, &text, &exe, dll, level).map_err(|e| format!("{}: {e}", src.display()))?;
            println!("built {}", exe.display());
            built.push(exe);
            continue;
        }
        match header_value(&text, "abi") {
            None => {}
            Some("msvc") => {
                build_msvc(&cc, &out, &src, &text, &exe, dll, level, false)
                    .map_err(|e| format!("{}: {e}", src.display()))?;
                println!("built {}", exe.display());
                built.push(exe);
                continue;
            }
            Some(o) => return Err(format!("{}: unknown abi {o:?}", src.display())),
        }
        let mut cmd = Command::new(if src.extension().is_some_and(|e| e == "cpp") { &cxx } else { &cc });
        cmd.args(["-O1", "-Wall", "-Werror", "-o"]).arg(&exe).arg(&src);
        if dll {
            let implib = out.join(format!("lib{}.a", src.file_stem().unwrap().to_string_lossy()));
            cmd.args(["-shared", "-Wl,--entry,DllMain"]).arg(format!("-Wl,--out-implib,{}", implib.display()));
        } else if level != Level::Crt {
            cmd.args(["-e", "entry", "-Wl,--subsystem,console"]);
        }
        if level != Level::Crt {
            cmd.arg("-nostdlib");
        }
        if let Some(libs) = header_value(&text, "link") {
            cmd.arg(format!("-L{}", out.display()));
            cmd.args(libs.split_whitespace().map(|l| format!("-l{l}")));
        }
        match level {
            Level::NtdllOnly => {
                cmd.arg("-lntdll");
            }
            Level::Kernel32Only => {
                cmd.arg("-lkernel32");
            }
            Level::Freestanding | Level::Crt => {}
        }
        if let Some(extra) = header_value(&text, "cflags") {
            cmd.args(extra.split_whitespace());
        }
        if let Some(rc) = header_value(&text, "rc") {
            cmd.arg(resources(&cc, &out, &src, rc, false)?);
        }
        util::run(&mut cmd)?;
        println!("built {}", exe.display());
        built.push(exe);
    }
    build_dotnet(root, &out, dotnet, !only.is_empty(), &mut built)?;
    Ok(built)
}

/// The .NET Framework programs (`*.cs`, D1621), compiled by Wine Mono's `mcs`
/// under minwine itself, so they need no other toolchain. `asked` is whether
/// they were named: without minwine's mscoree.dll and the staged Wine Mono
/// they are left out with a line that says so, and one named is an error.
///
/// Their headers: `// output: dll`, `// reference:` with assemblies of the
/// framework, `// library:` with other programs' stems, `// keyfile:` with a file
/// beside the source that has the key of a strong name, `// sdk:` with the version of
/// the framework to compile for if not the newest, and `// x86:` with the name of a second program from the same source, for x86. A
/// `<stem>.exe.config` beside the source goes with both.
fn build_dotnet(root: &Path, out: &Path, srcs: Vec<PathBuf>, asked: bool, built: &mut Vec<PathBuf>) -> Result<()> {
    if srcs.is_empty() {
        return Ok(());
    }
    let compiler = root.join("target/guest/mono/lib/mono/4.5/mcs.exe");
    let sys32 = root.join(SYSTEM32);
    if let Some(gone) = [&compiler, &sys32.join("mscoree.dll")].into_iter().find(|p| !p.is_file()) {
        let why = format!(
            "{} .NET program(s) not built: {} is missing (`cargo xtask mono-stage`, `cargo xtask guest-dlls`)",
            srcs.len(),
            gone.display()
        );
        if asked {
            return Err(why);
        }
        println!("{why}");
        return Ok(());
    }
    util::run(cargo().current_dir(root).args(["build", "-q", "-p", "cli"]))?;
    let mut progs = Vec::new();
    for src in srcs {
        let text = util::read(&src)?;
        progs.push((header_value(&text, "output") == Some("dll"), src, text));
    }
    // DLLs first: programs refer to them.
    progs.sort_by_key(|(dll, _, _)| !*dll);
    let host = |p: &Path| format!("Z:{}", p.display().to_string().replace('/', "\\"));
    for (dll, src, text) in progs {
        let stem = src.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let config = src.with_extension("exe.config");
        let names = |key| header_value(&text, key).unwrap_or_default().split_whitespace();
        let x86 = names("x86").map(|name| (name.to_string(), "x86"));
        for (name, platform) in std::iter::once((stem, "anycpu")).chain(x86) {
            let image = out.join(format!("{name}.{}", if dll { "dll" } else { "exe" }));
            let mut cmd = Command::new(root.join("target/debug/minwine"));
            cmd.args(["run", "--console=none", "--prefix"]).arg(out.join("mcs-prefix"));
            cmd.arg("--system32").arg(&sys32).arg(&compiler).args(["-nologo", "-warnaserror"]);
            cmd.arg(format!("-target:{}", if dll { "library" } else { "exe" }));
            cmd.arg(format!("-platform:{platform}"));
            cmd.args(names("reference").map(|r| format!("-r:{r}.dll")));
            // By its path: with `-sdk:`, mcs still takes the mscorlib.dll it
            // runs on, and the image's version of the runtime from that.
            for core in names("sdk").map(|v| root.join(format!("target/guest/mono/lib/mono/{v}-api/mscorlib.dll"))) {
                cmd.arg("-nostdlib").arg(format!("-r:{}", host(&core)));
            }
            cmd.args(names("keyfile").map(|k| format!("-keyfile:{}", host(&src.with_file_name(k)))));
            cmd.args(names("library").map(|r| format!("-r:{}", host(&out.join(format!("{r}.dll"))))));
            cmd.arg(format!("-out:{}", host(&image))).arg(host(&src));
            util::run(&mut cmd)?;
            if config.is_file() {
                let to = out.join(format!("{name}.exe.config"));
                std::fs::copy(&config, &to).map_err(|e| format!("{}: {e}", to.display()))?;
            }
            println!("built {}", image.display());
            built.push(image);
        }
    }
    Ok(())
}

/// A `.def` file of x64 names for x86: its C++ names translated (D1175).
fn x86_def(def: &str) -> Result<String> {
    let mut out = String::new();
    for line in def.lines() {
        match line.split_whitespace().next().filter(|n| n.starts_with('?')) {
            Some(name) => out += &line.replacen(name, &crate::cxxnames::export(name)?.x86, 1),
            None => out += line,
        }
        out.push('\n');
    }
    Ok(out)
}

/// Whether a program's `// arch:` header asks for a 32-bit build (D1126).
fn arch_is_x86(src: &str) -> Result<bool> {
    match header_value(src, "arch") {
        None | Some("x64") => Ok(false),
        Some("x86") => Ok(true),
        Some(o) => Err(format!("unknown arch {o:?}")),
    }
}

/// Build one `// arch: x86` program with the toolchain's i686 clang, next
/// to `$MINGW_CC` (`$MINGW_CC_X86` overrides), the same way as an x86-64
/// one: the same levels, `// link:` (searched in `x86/` below `out` first),
/// `// cflags:`, `// rc:`, entry point `entry` for the levels below `crt`, and DLLs
/// (`// output: dll`, D1139) entered at `DllMain`.
fn build_x86(cc: &str, out: &Path, src: &Path, text: &str, image: &Path, dll: bool, level: Level) -> Result<()> {
    match header_value(text, "abi") {
        None => {}
        Some("msvc") => return build_msvc(cc, out, src, text, image, dll, level, true),
        Some(o) => return Err(format!("unknown abi {o:?}")),
    }
    let cpp = src.extension().is_some_and(|e| e == "cpp");
    let var = if cpp { "MINGW_CXX_X86" } else { "MINGW_CC_X86" };
    let compiler = match std::env::var_os(var) {
        Some(c) => PathBuf::from(c),
        None => toolchain_bin(cc)?.join(if cpp { "i686-w64-mingw32-clang++" } else { "i686-w64-mingw32-clang" }),
    };
    let lib32 = out.join("x86");
    let mut cmd = Command::new(compiler);
    cmd.args(["-O1", "-Wall", "-Werror", "-o"]).arg(image).arg(src);
    if level != Level::Crt {
        cmd.arg("-nostdlib");
    }
    if dll {
        let implib = lib32.join(format!("lib{}.a", src.file_stem().unwrap().to_string_lossy()));
        cmd.args(["-shared", "-Wl,--entry,DllMain"]).arg(format!("-Wl,--out-implib,{}", implib.display()));
    } else if level != Level::Crt {
        cmd.args(["-e", "entry", "-Wl,--subsystem,console"]);
    }
    if let Some(libs) = header_value(text, "link") {
        cmd.arg(format!("-L{}", lib32.display()));
        cmd.args(libs.split_whitespace().map(|l| format!("-l{l}")));
    }
    match level {
        Level::NtdllOnly => {
            cmd.arg("-lntdll");
        }
        Level::Kernel32Only => {
            cmd.arg("-lkernel32");
        }
        Level::Freestanding | Level::Crt => {}
    }
    if let Some(extra) = header_value(text, "cflags") {
        cmd.args(extra.split_whitespace());
    }
    if let Some(rc) = header_value(text, "rc") {
        cmd.arg(resources(cc, out, src, rc, true)?);
    }
    util::run(&mut cmd)
}

/// Compile the `// rc:` script `rc`, next to the program `src`, with the
/// toolchain's windres of the program's width (`$WINDRES`, or
/// `$WINDRES_X86` for a 32-bit one, overrides): the object to link in.
fn resources(cc: &str, out: &Path, src: &Path, rc: &str, x86: bool) -> Result<PathBuf> {
    let (var, name) =
        if x86 { ("WINDRES_X86", "i686-w64-mingw32-windres") } else { ("WINDRES", "x86_64-w64-mingw32-windres") };
    let windres = match std::env::var_os(var) {
        Some(w) => PathBuf::from(w),
        None => toolchain_bin(cc)?.join(name),
    };
    let dir = src.parent().ok_or_else(|| format!("{} has no directory", src.display()))?;
    let stem = src.file_stem().ok_or_else(|| format!("{} has no name", src.display()))?;
    let obj = out.join(format!("{}.res.o", stem.to_string_lossy()));
    util::run(
        Command::new(&windres)
            .args(["--no-preprocess", "-O", "coff", "-I"])
            .arg(dir)
            .arg(dir.join(rc))
            .arg("-o")
            .arg(&obj),
    )?;
    Ok(obj)
}

/// The directory of the pinned llvm-mingw toolchain: the one that holds
/// `$MINGW_CC`, found on `PATH` when it is a bare name.
pub(crate) fn toolchain_bin(cc: &str) -> Result<PathBuf> {
    let p = Path::new(cc);
    let found = if p.components().count() > 1 {
        Some(p.to_path_buf())
    } else {
        std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|d| d.join(cc)).find(|c| c.is_file()))
    };
    let found = found.ok_or_else(|| format!("{cc} not found on PATH"))?;
    let found = std::fs::canonicalize(&found).unwrap_or(found);
    found.parent().map(Path::to_path_buf).ok_or_else(|| format!("{cc} has no directory"))
}

/// Build one `// abi: msvc` program or DLL for the Microsoft C++ ABI (D167):
/// clang with `--target=x86_64-pc-windows-msvc` (i686 for `x86`), which emits FH3 metadata
/// (`__CxxFrameHandler3`, `_CxxThrowException`), then lld-link. Both come
/// from the pinned llvm-mingw toolchain next to `$MINGW_CC` (override with
/// `$MSVC_CC` and `$LLD_LINK`). There are no MSVC headers, libraries or
/// startup code: the source declares what it uses, `-nostdlibinc` keeps
/// only clang's own freestanding headers, and `/nodefaultlib` links only
/// the `// link:` import libraries and, for `kernel32-only` and
/// `ntdll-only`, llvm-mingw's import library of that DLL. The level `crt`
/// is refused. lld-link writes `<name>.map` next to the image (the
/// ThrowInfo symbols `tools/cxxeh/inspect.py --map` reads) and `/brepro`
/// makes the image reproducible. clang cannot emit FH4 metadata at all.
///
/// With `x86` it is a 32-bit image (D1150), its handlers in no SafeSEH table:
/// the import libraries' objects have none to go with.
#[allow(clippy::too_many_arguments)]
fn build_msvc(
    cc: &str,
    out: &Path,
    src: &Path,
    text: &str,
    image: &Path,
    dll: bool,
    level: Level,
    x86: bool,
) -> Result<()> {
    let arch = if x86 { "i686" } else { "x86_64" };
    let libs_dir = if x86 { out.join("x86") } else { out.to_path_buf() };
    let bin = toolchain_bin(cc)?;
    let clang = std::env::var_os("MSVC_CC").map(PathBuf::from).unwrap_or_else(|| bin.join("clang"));
    let lld = std::env::var_os("LLD_LINK").map(PathBuf::from).unwrap_or_else(|| bin.join("lld-link"));
    let stem = src.file_stem().unwrap().to_string_lossy().into_owned();
    let obj = out.join(format!("{stem}.obj"));
    let mut cmd = Command::new(&clang);
    cmd.arg(format!("--target={arch}-pc-windows-msvc"));
    cmd.args(["-fms-compatibility", "-fms-extensions", "-ffreestanding", "-nostdlibinc"]);
    if src.extension().is_some_and(|e| e == "cpp") {
        cmd.args(["-fexceptions", "-fcxx-exceptions"]);
    }
    cmd.args(["-O1", "-Wall", "-Werror", "-c", "-o"]).arg(&obj).arg(src);
    if let Some(extra) = header_value(text, "cflags") {
        cmd.args(extra.split_whitespace());
    }
    util::run(&mut cmd)?;
    let mut link = Command::new(&lld);
    link.args(["/nologo", "/nodefaultlib", "/brepro", "/subsystem:console"]);
    if x86 {
        link.arg("/safeseh:no");
    }
    link.arg(format!("/out:{}", image.display())).arg(format!("/map:{}", image.with_extension("map").display()));
    if dll {
        link.args(["/dll", "/entry:DllMain"])
            .arg(format!("/implib:{}", libs_dir.join(format!("lib{stem}.a")).display()));
    } else {
        link.arg("/entry:entry");
    }
    link.arg(&obj);
    if let Some(libs) = header_value(text, "link") {
        link.args(libs.split_whitespace().map(|l| libs_dir.join(format!("lib{l}.a"))));
    }
    let sysroot_lib =
        bin.parent().map(|p| p.join(format!("{arch}-w64-mingw32/lib"))).ok_or("toolchain has no sysroot")?;
    match level {
        Level::Kernel32Only => {
            link.arg(sysroot_lib.join("libkernel32.a"));
        }
        Level::NtdllOnly => {
            link.arg(sysroot_lib.join("libntdll.a"));
        }
        Level::Freestanding => {}
        Level::Crt => return Err("`level: crt` has no MSVC-ABI startup code (D167)".into()),
    }
    if let Some(rc) = header_value(text, "rc") {
        link.arg(resources(cc, out, src, rc, x86)?);
    }
    util::run(&mut link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_level_header() {
        assert_eq!(level_of("/* x */\n// level: kernel32-only\nint x;").unwrap(), Level::Kernel32Only);
        assert_eq!(level_of("// level: freestanding\n").unwrap(), Level::Freestanding);
        assert!(level_of("int x;").is_err());
        assert!(level_of("// level: bogus").is_err());
        assert_eq!(header_value("// cflags: -DFOO -O2\n", "cflags"), Some("-DFOO -O2"));
    }

    #[test]
    fn a_def_file_takes_the_x86_cxx_names() {
        let def = "; ?x\nLIBRARY a.dll\nEXPORTS\n_Mtx_lock\n?_Xbad_alloc@std@@YAXXZ\n?good@ios_base@std@@QEBA_NXZ\n";
        let x86 = "; ?x\nLIBRARY a.dll\nEXPORTS\n_Mtx_lock\n?_Xbad_alloc@std@@YAXXZ\n?good@ios_base@std@@QBE_NXZ\n";
        assert_eq!(x86_def(def).unwrap(), x86);
        assert!(x86_def("?nonsense").is_err());
    }

    /// `cargo metadata` of members `ntdll` (`rtl` normal), `bcrypt` (`cng`
    /// normal), `advapi32` (`bcrypt` normal) and `tool` (`cng` only as a
    /// build and a dev dependency): the group is the two that reach cng
    /// through normal dependencies (D976).
    #[test]
    fn the_alloc_group_is_the_members_that_reach_cng() {
        let dep = |pkg: &str, kind: &str| format!(r#"{{"pkg": "{pkg}", "dep_kinds": [{{"kind": {kind}}}]}}"#);
        let node = |id: &str, deps: &[String]| format!(r#"{{"id": "{id}", "deps": [{}]}}"#, deps.join(","));
        let pkg = |id: &str| format!(r#"{{"id": "{id}#0", "name": "{id}"}}"#);
        let names = ["ntdll", "rtl", "bcrypt", "advapi32", "cng", "tool"];
        let meta = format!(
            r#"{{"packages": [{}], "workspace_members": ["ntdll#0", "bcrypt#0", "advapi32#0", "tool#0"],
                "resolve": {{"nodes": [{}, {}, {}, {}, {}, {}]}}}}"#,
            names.map(pkg).join(","),
            node("ntdll#0", &[dep("rtl#0", "null")]),
            node("rtl#0", &[]),
            node("bcrypt#0", &[dep("cng#0", "null")]),
            node("advapi32#0", &[dep("bcrypt#0", "null")]),
            node("cng#0", &[]),
            node("tool#0", &[dep("cng#0", "\"build\""), dep("cng#0", "\"dev\"")]),
        );
        let meta = crate::package::parse_json(&meta).unwrap();
        assert_eq!(alloc_group(&meta).unwrap(), ["advapi32", "bcrypt"]);
        let without = crate::package::parse_json(r#"{"packages": [], "resolve": {"nodes": []}}"#).unwrap();
        assert!(alloc_group(&without).unwrap_err().contains("no package cng"));
    }

    /// A crate that was removed leaves its DLL in cargo's output folder: it
    /// is not copied, so it cannot replace a staged DLL of the same name.
    #[test]
    fn only_the_dlls_of_current_members_are_copied() {
        let pkg = |id: &str, name: &str, kind: &str| {
            format!(
                r#"{{"id": "{id}", "targets": [{{"name": "{name}", "crate_types": ["{kind}"]}}, {{"name": "build-script-build", "crate_types": ["bin"]}}]}}"#
            )
        };
        let meta = format!(
            r#"{{"packages": [{}, {}, {}, {}], "workspace_members": ["v#0", "n#0", "c#0"]}}"#,
            pkg("v#0", "vulkan-1", "cdylib"),
            pkg("n#0", "ntdll", "cdylib"),
            pkg("c#0", "guest_common", "lib"),
            pkg("x#1", "elsewhere", "cdylib"),
        );
        let dlls = member_dlls(&crate::package::parse_json(&meta).unwrap());
        assert_eq!(dlls, ["ntdll.dll", "vulkan_1.dll"]);

        let sys32 = temp_sys32("leftover");
        let base = sys32.parent().unwrap();
        let out = base.join("out");
        std::fs::create_dir_all(&out).unwrap();
        for f in ["ntdll.dll", "vulkan_1.dll", "nvapi64.dll", "ntdll.pdb"] {
            std::fs::write(out.join(f), "built").unwrap();
        }
        std::fs::write(sys32.join("nvapi64.dll"), "staged").unwrap();
        assert_eq!(copy_dlls(base, &out, &sys32, &dlls, &[]).unwrap(), ["ntdll.dll", "vulkan-1.dll"]);
        assert_eq!(std::fs::read_to_string(sys32.join("nvapi64.dll")).unwrap(), "staged");
        assert!(sys32.join("vulkan-1.dll").is_file() && !sys32.join("ntdll.pdb").exists());
        // A member's DLL that was not built is an error, not a gap.
        assert!(copy_dlls(base, &out, &sys32, &["user32.dll".to_string()], &[]).is_err());
        // One whose name differs in this folder gets that one (D1180).
        let named = [("vulkan_1.dll", "other.dll")];
        assert_eq!(copy_dlls(base, &out, &sys32, &dlls, &named).unwrap(), ["ntdll.dll", "other.dll"]);
        let _ = std::fs::remove_dir_all(base);
    }

    /// An absent DLL that left the list is found, while a listed one and the
    /// real DLL staged in its place are not (D1087).
    #[test]
    fn only_a_former_absent_dll_is_stale() {
        let sys32 = temp_sys32("stale-absent");
        write_absent_dlls(&sys32).unwrap();
        std::fs::write(sys32.join("ntdll.dll"), "built").unwrap();
        assert!(stale_absent_dlls(&sys32).unwrap().is_empty());
        std::fs::write(sys32.join("opengl32.dll"), pe::absent_dll_image("opengl32.dll")).unwrap();
        assert_eq!(stale_absent_dlls(&sys32).unwrap(), ["opengl32.dll"]);
        // Of the same size, but not the image of that name.
        let mut other = pe::absent_dll_image("opengl32.dll");
        *other.last_mut().unwrap() ^= 1;
        std::fs::write(sys32.join("opengl32.dll"), other).unwrap();
        assert!(stale_absent_dlls(&sys32).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(sys32.parent().unwrap());
    }

    #[test]
    fn the_build_selects_the_group_then_the_rest() {
        let group = ["advapi32".to_string(), "bcrypt".to_string()];
        // The 32-bit DLLs without a 64-bit build are never among them (D1637).
        let mut rest = vec!["--workspace", "--exclude", "advapi32", "--exclude", "bcrypt"];
        rest.extend(WOW64_ONLY.iter().flat_map(|dll| ["--exclude", dll]));
        assert_eq!(selections(&group), [vec!["-p", "advapi32", "-p", "bcrypt"], rest]);
        // No group: one build of the whole workspace, never a bare `cargo
        // build` of the default members.
        let all: Vec<&str> =
            ["--workspace"].into_iter().chain(WOW64_ONLY.iter().flat_map(|dll| ["--exclude", dll])).collect();
        assert_eq!(selections(&[]), [all]);
    }

    #[test]
    fn the_tree_check_finds_alloc_features() {
        let tree = "ntdll v0.0.0 (/w/guest-dlls/ntdll) [default]\n\
                    zeroize v1.9.2 [alloc,default]\n\
                    hybrid-array v0.4.15 [zeroize]\n\
                    zeroize v1.9.2 [alloc,default] (*)\n\
                    allocator-api2 v0.2.0 [allocx]\n\
                    rtl v0.0.0 (/w/crates/rtl) []\n";
        assert_eq!(with_alloc(tree), ["zeroize v1.9.2"]);
        assert!(with_alloc("hybrid-array v0.4.15 [zeroize]\n").is_empty());
    }

    #[test]
    fn reads_arch_header() {
        assert!(!arch_is_x86("// level: crt\n").unwrap());
        assert!(!arch_is_x86("// arch: x64\n").unwrap());
        assert!(arch_is_x86("// level: crt\n// arch: x86\n").unwrap());
        assert!(arch_is_x86("// arch: arm64").is_err());
    }

    fn temp_sys32(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("minwine-guest-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sys32 = dir.join("system32");
        std::fs::create_dir_all(&sys32).unwrap();
        sys32
    }

    #[test]
    fn the_marker_sits_beside_the_folder_and_round_trips() {
        assert_eq!(marker_path(Path::new("/r/target/guest/system32")), Path::new("/r/target/guest/system32.profile"));
        assert_eq!(marker_path(Path::new("/t/minwine/guest/system32")), Path::new("/t/minwine/guest/system32.profile"));
        let m = Marker {
            profile: Profile::Release,
            commit: "3b471dc4abcd+changes".into(),
            set_sha256: "a".repeat(64),
            files: vec!["kernel32.dll".into(), "ntdll.dll".into(), "winspool.drv".into()],
        };
        let text = m.render();
        assert!(text.contains("\nprofile = release\ncommit = 3b471dc4abcd+changes\n"), "{text}");
        assert!(text.contains("\nfiles = kernel32.dll ntdll.dll winspool.drv\n"), "{text}");
        assert_eq!(Marker::parse(&text).unwrap(), m);
        let debug = Marker { profile: Profile::Debug, ..m.clone() };
        assert_eq!(Marker::parse(&debug.render()).unwrap().profile, Profile::Debug);
        // Unknown keys are ignored; anything malformed is refused.
        assert_eq!(Marker::parse(&format!("{text}future = x\n")).unwrap(), m);
        for bad in [
            text.replace("profile = release", "profile = fast"),
            text.replace("profile = release\n", ""),
            text.replace(&"a".repeat(64), "abc"),
            text.replace("files = kernel32.dll", "files = ../kernel32.dll"),
            text.replace("files = kernel32.dll ntdll.dll winspool.drv", "files ="),
            format!("{text}commit = again\n"),
            format!("{text}no equals sign\n"),
        ] {
            assert!(Marker::parse(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_set_hash_is_sha256sum_of_the_listed_files() {
        let sys32 = temp_sys32("hash");
        std::fs::write(sys32.join("a.dll"), "a").unwrap();
        std::fs::write(sys32.join("b.dll"), "b").unwrap();
        std::fs::write(sys32.join("d3d11.dll"), "staged, not listed").unwrap();
        let files = vec!["a.dll".to_string(), "b.dll".to_string()];
        // sha256("a"), sha256("b"), then the hash of those two lines.
        let sums = "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb  a.dll\n\
                    3e23e8160039594a33894f6564e1b1348bbd7a0088d42c4acb73eeaed59c009d  b.dll\n";
        assert_eq!(set_sha256(&sys32, &files).unwrap(), sha256_of_text(sums).unwrap());
        assert_eq!(
            sha256_of_text("").unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "sha256sum of stdin"
        );
        // The order is the marker's (sorted), and a missing file is named.
        assert_ne!(set_sha256(&sys32, &files).unwrap(), set_sha256(&sys32, &["b.dll".into(), "a.dll".into()]).unwrap());
        assert_eq!(set_sha256(&sys32, &["c.dll".into()]).unwrap_err(), "c.dll is missing");
        let _ = std::fs::remove_dir_all(sys32.parent().unwrap());
    }

    #[test]
    fn inspect_tells_unmarked_matching_changed_and_unreadable_sets_apart() {
        let sys32 = temp_sys32("inspect");
        std::fs::write(sys32.join("ntdll.dll"), "n").unwrap();
        std::fs::write(sys32.join("kernel32.dll"), "k").unwrap();
        assert_eq!(inspect(&sys32), SetState::Unmarked);
        assert_eq!(record(&sys32)[0], ("profile", Some("unmarked".into())));
        let m = write_marker(&sys32, Profile::Release, "abc", vec!["ntdll.dll".into(), "kernel32.dll".into()]).unwrap();
        assert_eq!(m.files, ["kernel32.dll", "ntdll.dll"], "sorted");
        assert_eq!(inspect(&sys32), SetState::Matches(m.clone()));
        assert_eq!(require_release(&sys32, "x").unwrap(), m);
        assert_eq!(
            record(&sys32),
            [
                ("profile", Some("release".into())),
                ("commit", Some("abc".into())),
                ("set_sha256", Some(m.set_sha256.clone())),
                ("matches", Some("yes".into())),
            ]
        );
        // A file outside the list (a staged DLL) does not change the set.
        std::fs::write(sys32.join("dxgi.dll"), "dxvk").unwrap();
        assert_eq!(inspect(&sys32), SetState::Matches(m.clone()));
        // One listed DLL replaced: a mixed set.
        std::fs::write(sys32.join("ntdll.dll"), "another build").unwrap();
        assert!(matches!(inspect(&sys32), SetState::Changed(ref c, _) if *c == m));
        assert_eq!(record(&sys32)[3], ("matches", Some("no".into())));
        std::fs::write(marker_path(&sys32), "profile = release\n").unwrap();
        assert!(matches!(inspect(&sys32), SetState::Unreadable(_)));
        let e = require_release(&sys32, "x").unwrap_err();
        assert!(e.contains("cannot be read") && e.ends_with("Run `cargo xtask guest-dlls --release` first"), "{e}");
        let _ = std::fs::remove_dir_all(sys32.parent().unwrap());
    }
}
