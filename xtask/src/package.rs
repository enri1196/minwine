//! `cargo xtask package [--allow-dirty] [--label NAME]` and `cargo xtask package-check
//! [TARBALL]` (D823): minwine as a tarball for outside testers.
//!
//! `package` builds the release host binaries and a release guest DLL set
//! in its own target folders, with build-machine paths remapped and debug
//! information (host) or symbols (guest) stripped, and lays them out as
//! `compat-tool install`'s folder (D812, through [`compattool::stage`]),
//! with the pinned DXVK, vkd3d-proton, DXVK-NVAPI and Mesa (D1088) and Wine
//! Mono (D1620), plus:
//! - `bin/minwine`, a launcher that refuses an older glibc in words, in
//!   front of the binary, now `bin/minwine-bin`;
//! - `README.txt` for testers, `NOTICE.txt` (minwine's licence, D1123), and
//!   `minwine-build.txt`, the build's record;
//! - `licenses/`: every third-party licence and notice, the Rust crates'
//!   from `cargo metadata` and the registry sources (offline).
//!
//! Every shipped file is then scanned for the build user's home, name and
//! host name, the git identity, the machine's Steam IDs and account names,
//! and its minwine prefixes' SIDs and system UUIDs; any match stops the
//! package. The tarball, `minwine-<commit>[-dirty]-x86_64.tar.xz`, and
//! `SHA256SUMS` go to `target/package/`. Nothing is uploaded.
//!
//! `package-check` extracts a tarball under `target/package-work/check/`
//! and runs its `bin/minwine` from there: `--version`, the hello program
//! (HOME a scratch folder), a 32-bit program that loads the 32-bit Direct3D
//! DLLs (D1170), Steam's `getcompatpath` and `getnativepath`
//! verbs from a scratch `compatibilitytools.d`, and the launcher's
//! refusal of an older glibc. Then a Vulkan and an OpenGL program (D1088), the
//! second on a headless sway of its own, never on the user's desktop. What the
//! host cannot show is printed as SKIPPED, and again in the last line.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::compattool;
use crate::deps::{self, Deps, Pin};
use crate::m9check::{self, Json};
use crate::util::{self, Result};
use crate::{dxvk, ffmpeg, gamepad_db, guest, m9, mesa, mono, nvapi, sway, vkd3d};

/// The package build's own folders: target dirs, the guest set, the
/// staged tree and the checks.
const WORK: &str = "target/package-work";
/// Where the tarballs and `SHA256SUMS` go.
const OUT: &str = "target/package";
const ARCH: &str = "x86_64";

/// The libraries the host binaries may name in `NEEDED`: glibc's and
/// libgcc's (D812: libc, libm and libgcc_s), and PipeWire's client library,
/// which the `pipewire` crate links (D1600). Vulkan, Wayland and the rest
/// are opened at run time. The FFmpeg libraries (D1004) ship in
/// `lib/` and are allowed by [`shipped_lib`].
const ALLOWED_NEEDED: [&str; 8] = [
    "libc.so.6",
    "libm.so.6",
    "libgcc_s.so.1",
    "ld-linux-x86-64.so.2",
    "libdl.so.2",
    "libpthread.so.0",
    "librt.so.1",
    "libpipewire-0.3.so.0",
];

/// The host binaries' RUNPATH in the package: `lib/` beside `bin/` (D1008).
const PACKAGE_RUNPATH: &str = "$ORIGIN/../lib";

/// Whether `soname` is one of the FFmpeg libraries the package ships in
/// `lib/` (`libavcodec_minwine.so.63`, D1004).
fn shipped_lib(soname: &str) -> bool {
    ffmpeg::is_shipped(soname)
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let mut allow_dirty = false;
    let mut named: Option<String> = None;
    let mut release: Option<String> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--allow-dirty" => allow_dirty = true,
            "--label" => {
                let n = it.next().ok_or("package: --label needs a name")?;
                named = Some(label_name(n)?.to_string());
            }
            "--version" => {
                let v = it.next().ok_or("package: --version needs a version")?;
                release = Some(release_version(v)?.to_string());
            }
            other => {
                return Err(format!(
                    "usage: package [--allow-dirty] [--label NAME | --version VERSION], not {other:?}"
                ));
            }
        }
    }
    if named.is_some() && release.is_some() {
        return Err("package: --label and --version exclude each other".into());
    }
    let src = Source::of(root)?;
    if src.dirty && !allow_dirty {
        return Err(format!(
            "package: the working tree differs from {} (git status shows changes or untracked files), so the package \
             would not be that commit's build; commit first, or pass --allow-dirty to stamp it `-dirty` (D823)",
            src.short
        ));
    }
    let deps = deps::load(root)?;
    let work = root.join(WORK);
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("package: no HOME")?);
    // D877: the label is the workspace version and this build's count; D899:
    // or the name given with --label; D1055: or a release's --version. Those
    // two leave the count alone.
    let version = workspace_version(root)?;
    let count = read_count(&home, &version) + 1;
    let label = match (&release, &named) {
        (Some(v), _) => release_label(v, src.dirty),
        (None, Some(n)) => named_label(&version, n, src.dirty),
        (None, None) => package_label(&version, count, src.dirty),
    };
    let name = format!("minwine-{label}-{ARCH}");
    let cargo_home = std::env::var_os("CARGO_HOME").map_or_else(|| home.join(".cargo"), PathBuf::from);
    let sysroot =
        PathBuf::from(util::output(Command::new("rustc").args(["--print", "sysroot"]).current_dir(root))?.trim());
    let ffmpeg_lib = root.join(&deps.ffmpeg.prefix).join("lib");
    for (p, what) in [
        (ffmpeg_lib.join(format!("libavutil{}.so", ffmpeg::FFMPEG_SUFFIX)), "cargo xtask ffmpeg-build"),
        (root.join(&deps.sdl3.prefix).join("lib/libSDL3.a"), "cargo xtask sdl-build"),
    ] {
        if !p.is_file() {
            return Err(format!("package: {} is missing; run `{what}` first", p.display()));
        }
    }
    // The private values are gathered first, so a package is never built
    // without them.
    let private = Private::gather(root, &home)?;
    println!("package: {} private values to scan for ({})", private.tokens.len(), private.summary());

    let maps = remaps(&home, &cargo_home, &sysroot, root);
    if let Some((p, _)) = maps.iter().find(|(p, _)| p.to_string_lossy().chars().any(char::is_whitespace)) {
        return Err(format!("package: {} has white space, which CFLAGS cannot carry", p.display()));
    }
    let rustflags = encoded_rustflags(&maps);
    let cflags = cflags(&maps);

    // The host binaries: release, paths remapped, debug information stripped.
    let host_target = work.join("host-target");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    // CARGO_ENCODED_RUSTFLAGS replaces `.cargo/config.toml`'s rustflags, so
    // the RUNPATH to `lib/` (D1008) is given again here, alone: the build
    // tree's entries have no place in a package.
    let host_rustflags = format!("{rustflags}\x1f-C\x1flink-arg=-Wl,-rpath,{PACKAGE_RUNPATH}");
    let mut cmd = Command::new(&cargo);
    cmd.current_dir(root)
        .args(["build", "--release", "--locked", "-p", "cli", "--target-dir"])
        .arg(&host_target)
        .args(["--config", "profile.release.strip=\"debuginfo\""])
        .env_remove("RUSTFLAGS")
        .env("CARGO_ENCODED_RUSTFLAGS", &host_rustflags)
        .env("CFLAGS", &cflags)
        .env("CXXFLAGS", &cflags);
    util::run(&mut cmd)?;
    let bin = host_target.join("release");

    // The guest DLLs: a release set, paths remapped, symbols stripped (the
    // import libraries' symbol names carry their build path), into the
    // package's own System32 folder; then DXVK, vkd3d-proton, DXVK-NVAPI
    // and Mesa's OpenGL (D1088), verified, and Wine Mono beside it (D1620).
    let guest_dir = work.join("guest");
    let _ = std::fs::remove_dir_all(&guest_dir);
    let sys32 = guest_dir.join("system32");
    guest::build_dlls_into(root, true, &sys32, Some(&work.join("guest-target")), &|c: &mut Command| {
        c.args(["--locked", "--config", "profile.release.strip=\"symbols\""])
            .env_remove("RUSTFLAGS")
            .env("CARGO_ENCODED_RUSTFLAGS", &rustflags)
            .env("CFLAGS", &cflags);
    })?;
    // D821: the set just built is the release set its marker names.
    let set = guest::require_release(&sys32, "package")?;
    let set32 = guest::require_release(&guest::syswow64(&sys32), "package")?;
    dxvk::stage_into(root, &deps.dxvk, &sys32, &guest_dir.join("licenses/dxvk"))?;
    vkd3d::stage_into(root, &deps.vkd3d_proton, &sys32, &guest_dir.join("licenses/vkd3d-proton"))?;
    nvapi::stage_into(root, &deps.dxvk_nvapi, &sys32, &guest_dir.join("licenses/dxvk-nvapi"))?;
    mesa::stage_into(root, &deps, &sys32, &guest_dir.join("licenses/mesa"))?;
    mono::stage_into(root, &deps.wine_mono, &guest_dir.join("mono"), &guest_dir.join("licenses/wine-mono"))?;

    // The FFmpeg libraries `lib/` ships (D1004): each by its SONAME, the
    // name the binaries' NEEDED and their `$ORIGIN/../lib` RUNPATH find.
    let mut libs = Vec::new();
    for n in ffmpeg::FFMPEG_LIBS {
        let link = ffmpeg_lib.join(format!("lib{n}{}.so", ffmpeg::FFMPEG_SUFFIX));
        let d = util::output(Command::new("readelf").args(["-W", "-d"]).arg(&link))?;
        let soname = d
            .lines()
            .find(|l| l.contains("(SONAME)"))
            .and_then(|l| l.split('[').nth(1)?.split(']').next())
            .filter(|s| shipped_lib(s))
            .ok_or_else(|| format!("package: {} has no suffixed SONAME", link.display()))?
            .to_string();
        libs.push((ffmpeg_lib.join(&soname), soname));
    }

    // The ELF binaries' and libraries' host requirements.
    let mut floor = (0, 0);
    let mut needed = BTreeSet::new();
    let elves =
        ["minwine", "minwine-child"].map(|b| bin.join(b)).into_iter().chain(libs.iter().map(|(p, _)| p.clone()));
    for path in elves {
        let v = util::output(Command::new("readelf").args(["-W", "--version-info"]).arg(&path))?;
        let d = util::output(Command::new("readelf").args(["-W", "-d"]).arg(&path))?;
        if !path.starts_with(&ffmpeg_lib) && !d.contains(&format!("[{PACKAGE_RUNPATH}]")) {
            return Err(format!("package: {} has no RUNPATH {PACKAGE_RUNPATH} alone (D1008)", path.display()));
        }
        floor =
            floor.max(glibc_floor(&v).ok_or_else(|| format!("package: {} needs no GLIBC_ version", path.display()))?);
        needed.extend(needed_libs(&d));
    }
    if let Some(bad) = needed.iter().find(|n| !ALLOWED_NEEDED.contains(&n.as_str()) && !shipped_lib(n)) {
        return Err(format!(
            "package: the host binaries need {bad}, which is not glibc's, libgcc's or PipeWire's; a tester's system may lack it"
        ));
    }
    let needed: Vec<String> = needed.into_iter().collect();

    // The tool folder, as `compat-tool install` lays it out, then the
    // launcher in front of the binary.
    let stage_root = work.join("stage");
    let _ = std::fs::remove_dir_all(&stage_root);
    let dest = stage_root.join(compattool::NAME);
    let build = compattool::Build {
        bin: bin.clone(),
        guest: guest_dir.clone(),
        libs: libs.iter().map(|(p, _)| p.clone()).collect(),
    };
    compattool::stage(&build, &dest, &compattool::commit(root))?;
    std::fs::rename(dest.join("bin/minwine"), dest.join("bin/minwine-bin")).map_err(|e| format!("bin/minwine: {e}"))?;
    write_exec(&dest.join("bin/minwine"), &launcher(floor))?;

    let date = util::output(Command::new("date").args(["-u", "+%Y-%m-%dT%H:%M:%SZ"]))?.trim().to_string();
    let gaps = write_licences(root, &deps, &dest, &sysroot)?;
    util::write(&dest.join("README.txt"), &readme(&label, floor))?;
    util::write(&dest.join("NOTICE.txt"), NOTICE)?;
    util::write(
        &dest.join("minwine-build.txt"),
        &build_record(root, &deps, &src, &name, &date, floor, &needed, [&set, &set32], allow_dirty && src.dirty)?,
    )?;

    // The privacy scan of every file that ships.
    let (files, bytes, hits) = scan_tree(&dest, &dest, &private.tokens)?;
    if !hits.is_empty() {
        for h in &hits {
            eprintln!("package: private value in {h}");
        }
        return Err(format!("package: {} private value(s) in the staged tree; nothing packed (D823)", hits.len()));
    }
    println!("package: privacy scan of {files} files ({bytes} bytes): no private value found");

    // The tarball: reproducible order, owner and times; xz.
    let out = root.join(OUT);
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let tarball = out.join(format!("{name}.tar.xz"));
    let partial = out.join(format!(".{name}.tar.xz.partial"));
    let _ = std::fs::remove_file(&partial);
    util::run(
        Command::new("tar")
            .args(["--sort=name", "--owner=0", "--group=0", "--numeric-owner", "--format=posix"])
            .arg("--pax-option=exthdr.name=%d/PaxHeaders/%f,delete=atime,delete=ctime")
            .arg(format!("--mtime=@{}", src.time))
            .args(["-I", "xz -T0 -9", "-cf"])
            .arg(&partial)
            .arg("-C")
            .arg(&stage_root)
            .arg(compattool::NAME),
    )?;
    std::fs::rename(&partial, &tarball).map_err(|e| format!("{}: {e}", tarball.display()))?;
    // D877: the count goes up only for a package that was written, and
    // only for a counted one (D899, D1055).
    if named.is_none() && release.is_none() {
        util::write(&count_path(&home), &format!("{version} {count}\n"))?;
    }
    let sums = write_sums(&out)?;
    let packed = std::fs::metadata(&tarball).map_err(|e| e.to_string())?.len();
    let report = format!(
        "package: {}\n  {packed} bytes compressed, {bytes} bytes in {files} files extracted\n  glibc floor {}.{}; NEEDED {}\n  \
         SHA256SUMS: {}\n  licence gaps: {}\n",
        tarball.display(),
        floor.0,
        floor.1,
        needed.join(" "),
        sums.display(),
        if gaps.is_empty() { "none".to_string() } else { gaps.len().to_string() }
    );
    print!("{report}");
    for g in &gaps {
        println!("  gap: {g}");
    }
    util::write(
        &work.join("package-report.txt"),
        &format!("{report}{}", gaps.iter().map(|g| format!("  gap: {g}\n")).collect::<String>()),
    )?;
    Ok(())
}

/// The checkout's commit and whether the working tree differs from it.
#[derive(Debug)]
struct Source {
    hash: String,
    short: String,
    /// Tracked changes or untracked files (`git status --porcelain`).
    dirty: bool,
    /// The commit's time, seconds since the epoch: the tarball's mtimes.
    time: i64,
    /// The commit's date, ISO 8601.
    date: String,
}

impl Source {
    fn of(root: &Path) -> Result<Source> {
        let git = |args: &[&str]| util::output(Command::new("git").arg("-C").arg(root).args(args));
        let hash = git(&["rev-parse", "HEAD"])?.trim().to_string();
        let short = hash.get(..12).ok_or("package: git printed a short commit hash")?.to_string();
        let dirty = !git(&["status", "--porcelain"])?.trim().is_empty();
        let time = git(&["log", "-1", "--format=%ct"])?.trim().parse().map_err(|e| format!("git log: {e}"))?;
        let date = git(&["log", "-1", "--format=%cI"])?.trim().to_string();
        Ok(Source { hash, short, dirty, time, date })
    }
}

/// The workspace's version (`[workspace.package] version`).
fn workspace_version(root: &Path) -> Result<String> {
    let text = util::read(&root.join("Cargo.toml"))?;
    let mut in_workspace_package = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_workspace_package = t == "[workspace.package]";
        } else if in_workspace_package
            && let Some(v) = t.strip_prefix("version").and_then(|r| r.trim_start().strip_prefix('='))
        {
            return Ok(v.trim().trim_matches('"').to_string());
        }
    }
    Err("package: Cargo.toml names no [workspace.package] version".into())
}

/// The package count file (D877), outside the repository: `<version> <N>`.
fn count_path(home: &Path) -> PathBuf {
    home.join(".local/share/minwine/package-count")
}

/// How many packages were built at `version`: 0 when none, or when the file
/// names another version.
fn read_count(home: &Path, version: &str) -> u32 {
    let Ok(text) = std::fs::read_to_string(count_path(home)) else { return 0 };
    let mut it = text.split_whitespace();
    match (it.next(), it.next().and_then(|n| n.parse::<u32>().ok())) {
        (Some(v), Some(n)) if v == version => n,
        _ => 0,
    }
}

/// `<version>-<count>`, with D823's `-dirty` stamp for a tree that differs
/// from its commit.
fn package_label(version: &str, count: u32, dirty: bool) -> String {
    if dirty { format!("{version}-{count}-dirty") } else { format!("{version}-{count}") }
}

/// A `--label` name (D899): lowercase ASCII letters, digits and inner
/// hyphens, starting with a letter so that it never reads as a count, and
/// not `dirty`.
fn label_name(name: &str) -> Result<&str> {
    let ok = name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && !name.ends_with('-')
        && !name.contains("--")
        && name != "dirty"
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok {
        Ok(name)
    } else {
        Err(format!(
            "package: --label {name:?} is not a label name: up to 32 lowercase letters, digits and hyphens, starting \
             with a letter, not `dirty` (D899)"
        ))
    }
}

/// `<version>-<name>`, with D823's `-dirty` stamp (D899).
fn named_label(version: &str, name: &str, dirty: bool) -> String {
    if dirty { format!("{version}-{name}-dirty") } else { format!("{version}-{name}") }
}

/// A `--version` (D1055): `X.Y.Z`, or `X.Y.Z-PRE` with PRE of lowercase ASCII
/// letters, digits, dots and hyphens, not ending in `dirty`. It becomes the
/// whole label.
fn release_version(v: &str) -> Result<&str> {
    let (core, pre) = v.split_once('-').map_or((v, None), |(c, p)| (c, Some(p)));
    let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    let ok = v.len() <= 32
        && core.split('.').count() == 3
        && core.split('.').all(number)
        && pre.is_none_or(|p| {
            !p.ends_with("dirty")
                && p.split(['.', '-'])
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
        });
    if ok {
        Ok(v)
    } else {
        Err(format!(
            "package: --version {v:?} is not a release version: X.Y.Z or X.Y.Z-PRE, up to 32 characters, PRE of \
             lowercase letters, digits, dots and hyphens, not ending in `dirty` (D1055)"
        ))
    }
}

/// A release's version, with D823's `-dirty` stamp (D1055).
fn release_label(version: &str, dirty: bool) -> String {
    if dirty { format!("{version}-dirty") } else { version.to_string() }
}

/// The one package tarball of the latest count (D877).
fn latest_tarball(root: &Path, home: &Path) -> Result<PathBuf> {
    let version = workspace_version(root)?;
    let count = read_count(home, &version);
    if count == 0 {
        return Err(format!("package-check: no package at {version} yet; run `cargo xtask package` first"));
    }
    let prefix = format!("minwine-{version}-{count}-");
    let out = root.join(OUT);
    let found: Vec<PathBuf> = std::fs::read_dir(&out)
        .map_err(|e| format!("{}: {e}", out.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|f| f.to_str())
                .is_some_and(|f| f.starts_with(&prefix) && f.ends_with(&format!("-{ARCH}.tar.xz")))
        })
        .collect();
    match found.as_slice() {
        [one] => Ok(one.clone()),
        _ => Err(format!("package-check: expected one package named {prefix}*, found {}", found.len())),
    }
}

/// `--remap-path-prefix` pairs, the most general first: rustc takes the
/// last match, so the checkout wins over the home it sits in.
fn remaps(home: &Path, cargo_home: &Path, sysroot: &Path, root: &Path) -> Vec<(PathBuf, &'static str)> {
    vec![
        (home.to_path_buf(), "/build"),
        (sysroot.to_path_buf(), "/rust"),
        (cargo_home.to_path_buf(), "/cargo"),
        (root.to_path_buf(), "/minwine"),
    ]
}

/// `CARGO_ENCODED_RUSTFLAGS`: the remaps, separated by 0x1f.
fn encoded_rustflags(maps: &[(PathBuf, &str)]) -> String {
    maps.iter().map(|(p, to)| format!("--remap-path-prefix={}={to}", p.display())).collect::<Vec<_>>().join("\x1f")
}

/// The same remaps for C compilers (`cc` and CMake read `CFLAGS`). GCC and
/// clang apply the last match too.
fn cflags(maps: &[(PathBuf, &str)]) -> String {
    maps.iter().map(|(p, to)| format!("-ffile-prefix-map={}={to}", p.display())).collect::<Vec<_>>().join(" ")
}

/// The highest `GLIBC_x.y` a `readelf --version-info` listing needs.
fn glibc_floor(readelf: &str) -> Option<(u32, u32)> {
    readelf
        .lines()
        .filter(|l| l.contains("Name:"))
        .flat_map(|l| l.split_whitespace())
        .filter_map(|w| w.strip_prefix("GLIBC_"))
        .filter_map(|v| {
            let mut it = v.split('.');
            Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
        })
        .max()
}

/// The `NEEDED` libraries of a `readelf -d` listing.
fn needed_libs(readelf: &str) -> Vec<String> {
    readelf
        .lines()
        .filter(|l| l.contains("(NEEDED)"))
        .filter_map(|l| Some(l.split_once('[')?.1.split_once(']')?.0.to_string()))
        .collect()
}

fn write_exec(path: &Path, text: &str) -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    util::write(path, text)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// `bin/minwine`: the binary needs glibc `floor` or newer, and on an older
/// one the dynamic loader stops it before `main` with "version
/// `GLIBC_2.43' not found". The launcher asks `getconf` first and says so
/// in words. Without `getconf` it cannot tell, and runs the binary.
fn launcher(floor: (u32, u32)) -> String {
    let (major, minor) = floor;
    format!(
        r#"#!/bin/sh
# minwine's launcher (D823): checks that this system's GNU C library is
# new enough for minwine-bin beside it, then runs it with the same arguments.
need_major={major}
need_minor={minor}
if command -v getconf >/dev/null 2>&1; then
    have=$(getconf GNU_LIBC_VERSION 2>/dev/null)
    case $have in
    "glibc "*)
        v=${{have#glibc }}
        major=${{v%%.*}}
        rest=${{v#*.}}
        minor=${{rest%%[!0-9]*}}
        if [ "$major" -lt "$need_major" ] 2>/dev/null ||
            {{ [ "$major" -eq "$need_major" ] && [ "${{minor:-0}}" -lt "$need_minor" ]; }} 2>/dev/null; then
            echo "minwine: this build needs the GNU C library (glibc) $need_major.$need_minor or newer, and this system has $v." >&2
            echo "minwine: it cannot run here; see README.txt, \"Requirements\"." >&2
            exit 1
        fi
        ;;
    *)
        echo "minwine: this build needs the GNU C library (glibc) $need_major.$need_minor or newer, and this system does not use glibc." >&2
        echo "minwine: it cannot run here; see README.txt, \"Requirements\"." >&2
        exit 1
        ;;
    esac
fi
self=$(readlink -f -- "$0" 2>/dev/null) || self=$0
exec "${{self%/*}}/minwine-bin" "$@"
"#
    )
}

/// `NOTICE.txt`: minwine's licence, the repository's `LICENSE` (D1123), and
/// what it does not cover.
const NOTICE: &str = concat!(
    include_str!("../../LICENSE"),
    "
The licence above covers minwine's own code. The third-party components in
this build, and the tables made from third-party data, keep their own
licences, listed in licenses/THIRD-PARTY.txt; the licence above neither
replaces nor limits them. In particular, vkd3d-proton
(guest/system32/d3d12.dll and d3d12core.dll) is under the GNU Lesser General
Public License, version 2.1 or later; its licence and where to get its exact
source are in guest/licenses/vkd3d-proton/. Parts of Wine Mono (guest/mono/)
are under the same licence: a debug-output helper from Wine in monodx.dll,
FNAMF.dll, PresentationNative_cor3.dll and wpfgfx_cor3.dll, and
support/dotnetfakedlls.inf. Other parts are under the Microsoft Public License.
Their licences and where to get the exact source are in
guest/licenses/wine-mono/.
"
);

fn readme(label: &str, floor: (u32, u32)) -> String {
    let (major, minor) = floor;
    format!(
        "\
minwine test build {label}

minwine runs Windows games and programs, 64-bit and 32-bit ones, on Linux. It
is an independent alternative to Wine and Proton, written mostly in Rust.

This is early test software. Many games will not start, will crash or will
look wrong. Back up your saves before you try a game you care about.

minwine is free software under the MIT licence. The components it ships keep
their own licences (see NOTICE.txt).


Requirements
------------

- A 64-bit x86 PC (x86-64). minwine runs 64-bit and 32-bit Windows programs.
  32-bit ones can use Direct3D 8 to 11 and OpenGL, but not Direct3D 12, and
  need no 32-bit libraries or drivers on your system. Support for
  programs made for the .NET Framework is new: console programs and simple
  windows run, with the Wine Mono that comes with minwine, and others can stop
  at a function that is missing. .NET 5 and newer are not tested.
- A recent desktop Linux distribution with:
  - glibc {major}.{minor} or newer (`ldd --version` shows yours). bin/minwine
    checks this and stops with a message on an older one;
  - Linux kernel 7.3 or newer, with io_uring enabled (`uname -r`).
- A Wayland desktop session (GNOME, KDE Plasma and most others run on
  Wayland). minwine has no X11 support.
- A Vulkan driver for your GPU (Mesa's RADV, ANV or NVK, or NVIDIA's own
  driver) and the Vulkan loader, libvulkan.so.1. OpenGL games need it too:
  minwine's OpenGL is Mesa's Zink, which draws through Vulkan. Without such a
  driver OpenGL is drawn by the processor, slowly, and minwine says so.
- PipeWire for sound. Its client library, libpipewire-0.3.so.0, must be
  installed even if you want no sound: minwine does not start without it.
- For Steam games: the Steam client from your distribution or from Valve,
  not the Flatpak or Snap one.

Not supported yet: SteamOS and the Steam Deck, Flatpak Steam, and running
inside containers.

`bin/minwine doctor` prints what minwine finds on your system.


Install and use it with Steam
-----------------------------

1. Quit Steam.
2. Extract the archive into Steam's compatibilitytools.d folder, making the
   folder first if it does not exist:

     mkdir -p ~/.steam/root/compatibilitytools.d
     tar -xf minwine-{label}-x86_64.tar.xz -C ~/.steam/root/compatibilitytools.d

   That makes the folder compatibilitytools.d/minwine. ~/.steam/root
   normally points to ~/.local/share/Steam; if it does not exist on your
   system, use ~/.local/share/Steam/compatibilitytools.d instead.
3. Start Steam.
4. In a game's Properties, under Compatibility, tick \"Force the use of a
   specific Steam Play compatibility tool\" and choose \"minwine\".
5. Press Play.

Before a game starts, Steam may run the installers it ships, for the Visual C++
runtimes or DirectX. One of them can open a window with a question, such as a
licence to accept, or with a message. Answer it: the game starts after the last
one. Microsoft's DirectX setup does not work yet and says so; close its message.

Before a game starts, Steam may run the installers it ships, for the Visual C++
runtimes or DirectX. One of them can open a window with a question, such as a
licence to accept, or with a message. Answer it: the game starts after the last
one. Microsoft's DirectX setup does not work yet and says so; close its message.

To go back to Proton, choose a Proton version in the same list.

To update to a newer test build, quit Steam, delete the old
compatibilitytools.d/minwine folder, and extract the new archive as above.


Run it from the command line
----------------------------

Extract the archive anywhere, for example in your home folder:

  tar -xf minwine-{label}-x86_64.tar.xz -C ~

and run a Windows program with it:

  ~/minwine/bin/minwine run /path/to/program.exe [arguments]

minwine keeps its Windows folder, the prefix (drive C: and the registry),
in ~/.local/share/minwine/prefix and makes it on the first run. --prefix DIR
uses another folder. `~/minwine/bin/minwine --help` lists the options.


Steam games and Proton's prefix
-------------------------------

Steam keeps a folder for each game, steamapps/compatdata/<appid>, in which
Proton keeps its prefix, pfx/. The <appid> is the number in the game's
Steam store address (store.steampowered.com/app/<appid>/).

minwine keeps its own prefix beside Proton's, in

  steamapps/compatdata/<appid>/minwine

and leaves Proton's prefix alone, with one exception: your Windows user
folder. So that a game finds the saves and settings it made under Proton,
minwine uses Proton's user folder, pfx/drive_c/users/steamuser, as its own.
Saves made under minwine are therefore also there for Proton, and the other
way round. Before a game's first launch under minwine, minwine copies that
folder once, to

  steamapps/compatdata/<appid>/minwine/backup/steamuser-<date>/

Keep that copy until you are sure you no longer need it.

Steam Cloud saves work as under Proton: Steam reads and writes them in
that same user folder, pfx/drive_c/users/steamuser. If you used an older
minwine test build with a game, choose minwine again in the game's
Properties, under Compatibility: Steam lists this build as a new tool.


FSR 4 on AMD cards
------------------

On an AMD card, Direct3D 12 games with FSR 3.1 or later can use FSR 4. That
needs a file of AMD's, amdxcffx64.dll, which minwine may not include. Valve
includes it in Proton Experimental, and minwine takes it from there:

1. In your Steam library, under Tools, install \"Proton Experimental\". You
   may have it already. Keep minwine as the game's compatibility tool.
2. Start the game with minwine. The first start copies the file for you.

Without Steam's Proton, `bin/minwine fsr4 install` downloads the same file.
The game's log says whether the file was found. To turn FSR 4 off for a game,
set its launch options to: MINWINE_FSR_UPGRADE=0 %command%


NVIDIA cards
------------

With NVIDIA's own driver, games find DXVK-NVAPI, NVIDIA's NVAPI on top of
DXVK and vkd3d-proton: nvapi64.dll in a 64-bit game, nvapi.dll in a 32-bit
one. minwine's makers have no NVIDIA card to test on, so reports from one
are especially welcome. With the nouveau driver (NVK), games find neither DLL.

DLSS uses the files that NVIDIA's driver installs for Proton, which minwine
finds by itself. One tester reports it working. To turn DLSS off for a game,
set its launch options to: MINWINE_DLSS=0 %command%

If a game goes wrong on an NVIDIA card, set its launch options to
DXVK_NVAPI_LOG_LEVEL=info %command%, start it again, and send
logs/nvapi64.log (logs/nvapi.log for a 32-bit game) with the logs named below.
DXVK_ENABLE_NVAPI=0 %command% makes DXVK report the card as another maker's,
which tells whether NVAPI is the cause.


Logs
----

For a game started from Steam, minwine keeps its logs in the game's folder

  steamapps/compatdata/<appid>/minwine/

in the Steam library folder that holds the game, for example
~/.local/share/Steam/steamapps/compatdata/<appid>/minwine/. There:

- logs/minwine-<date>T<time>Z.log holds everything minwine printed during
  one launch, its messages, warnings and crash reports included. Each launch
  makes a new file, named after its date and time in UTC; the 10 newest are
  kept. This is the main file to send;
- steam-compat.log lists each launch, the name of its log file, and how it
  ended;
- logs/vkd3d-proton.log (Direct3D 12 games) and the DXVK logs in the same
  folder, named after the game's program (Direct3D 8 to 11 games), are
  written again by each launch.

DXVK's, DXVK-NVAPI's and vkd3d-proton's own settings, the variables that begin
with DXVK_ or VKD3D_, work as launch options, as under Proton. So do Mesa's,
for OpenGL games: GALLIUM_, MESA_, LIBGL_, ZINK_ and WGL_. If an OpenGL game
looks wrong, GALLIUM_DRIVER=llvmpipe %command% draws it on the processor, which
tells whether the graphics driver is the cause. From the command line, use
`minwine run --env NAME=VALUE` instead.

You do not need to start Steam from a terminal to get them; if you do,
minwine's messages also show there. From the command line, minwine writes
its messages to the terminal.


Reporting a problem
-------------------

Please send:

- the log of the launch that went wrong, logs/minwine-<date>T<time>Z.log
  (the newest one, if you have not started the game since), together with
  steam-compat.log and, for that launch, the vkd3d-proton and DXVK logs in
  the logs folder; or, from the command line, what minwine printed;
- the game's name and its appid;
- your distribution and its version, your GPU, and your graphics driver and
  its version (`vulkaninfo --summary` shows the GPU and the driver);
- what you did and what happened: a crash, a black screen, no sound, ...;
- this build's name, {label} (also in minwine-build.txt).

Never send your Steam account name, your Steam ID, passwords, or anything
from Steam's own folders other than the files above. Read the logs before
you send them: they name files and folders on your computer, which can
include your user name. Remove anything you do not want to share.


Remove it
---------

- The Steam tool: quit Steam, delete compatibilitytools.d/minwine, and
  start Steam. Games that used minwine need another tool chosen.
- The command-line copy: delete the folder you extracted, and
  ~/.local/share/minwine if you no longer want its prefix.
- A game's minwine prefix: delete steamapps/compatdata/<appid>/minwine.
  That deletes minwine's data for the game and the backup copy in it, not
  Proton's pfx/ folder: the user folder minwine shared stays in pfx/.
"
    )
}

#[allow(clippy::too_many_arguments)]
fn build_record(
    root: &Path,
    deps: &Deps,
    src: &Source,
    name: &str,
    date: &str,
    floor: (u32, u32),
    needed: &[String],
    [set, set32]: [&guest::Marker; 2],
    dirty: bool,
) -> Result<String> {
    let rustc = util::output(Command::new("rustc").arg("-vV").current_dir(root))?;
    let field = |key: &str| rustc.lines().find_map(|l| l.strip_prefix(key)).unwrap_or("unknown").trim().to_string();
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let cargo = util::output(Command::new(cargo).arg("--version").current_dir(root))?.trim().to_string();
    // Only clang's first line: the rest names its install folder.
    let clang = util::output(Command::new("x86_64-w64-mingw32-clang").arg("--version"))?
        .lines()
        .next()
        .unwrap_or("unknown")
        .trim()
        .to_string();
    let patches: Vec<String> = m9::SDL_PATCHES.iter().map(|(p, h)| format!("{p} (SHA-256 {h})")).collect();
    let archive = |p: &Pin| format!("{}, {} SHA-256 {}", p.version, p.file, p.sha256);
    Ok(format!(
        "\
# The build record of this minwine package (D823).
package          {name}
commit           {hash}{state}
commit date      {commit_date}
build date       {date}
rustc            {release} (commit {rustc_commit}), host {host}
cargo            {cargo}
llvm-mingw       {clang}
host binaries    release profile (fat LTO), debug information stripped, build paths remapped to /minwine, /cargo, /rust and /build
guest DLLs       release profile, symbols stripped, build paths remapped the same way
guest DLL set    {profile}, commit {set_commit}, set-sha256 {set_sha} (guest/system32.profile, D821)
32-bit DLL set   {profile32}, commit {set32_commit}, set-sha256 {set32_sha} (guest/syswow64.profile, D821, D1149)
DXVK             {dxvk} (D762)
vkd3d-proton     {vkd3d} (D765)
DXVK-NVAPI       {nvapi} (D1080)
Mesa             {mesa} (D1087)
Wine Mono        {mono}, tree SHA-256 {mono_tree} (D1620)
SDL              {sdl}, with {patches} (D497)
FAudio           {faudio} (D1601)
gamecontrollerdb {gamepad} (D455)
glibc floor      {major}.{minor} (the highest GLIBC_ version bin/minwine-bin and bin/minwine-child need)
NEEDED           {needed}
",
        hash = src.hash,
        state = if dirty { " with uncommitted changes (--allow-dirty)" } else { "" },
        commit_date = src.date,
        release = field("release:"),
        rustc_commit = field("commit-hash:"),
        host = field("host:"),
        profile = set.profile.name(),
        set_commit = set.commit,
        set_sha = set.set_sha256,
        profile32 = set32.profile.name(),
        set32_commit = set32.commit,
        set32_sha = set32.set_sha256,
        dxvk = archive(&deps.dxvk.archive),
        vkd3d = archive(&deps.vkd3d_proton.archive),
        nvapi = archive(&deps.dxvk_nvapi.archive),
        mesa = archive(&deps.mesa.archive),
        mono = archive(&deps.wine_mono.archive),
        mono_tree = deps.wine_mono.tree_sha256,
        sdl = archive(&deps.sdl3.archive),
        patches = patches.join(", "),
        faudio = archive(&deps.faudio.archive),
        gamepad = gamepad_db::COMMIT,
        major = floor.0,
        minor = floor.1,
        needed = needed.join(" "),
    ))
}

/// `SHA256SUMS` for every tarball in `out`.
fn write_sums(out: &Path) -> Result<PathBuf> {
    let mut names: Vec<String> = std::fs::read_dir(out)
        .map_err(|e| format!("{}: {e}", out.display()))?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("minwine-") && n.ends_with(".tar.xz"))
        .collect();
    names.sort();
    let mut text = String::new();
    for n in &names {
        text.push_str(&format!("{}  {n}\n", m9::sha256_of(&out.join(n))?));
    }
    let path = out.join("SHA256SUMS");
    util::write(&path, &text)?;
    Ok(path)
}

// ---------------------------------------------------------------- licences

/// Write `licenses/` into the tool folder `dest`; returns the gaps: what
/// has no licence text to ship, or no known licence.
fn write_licences(root: &Path, deps: &Deps, dest: &Path, sysroot: &Path) -> Result<Vec<String>> {
    let lic = dest.join("licenses");
    let mut gaps = Vec::new();
    let copy = |from: &Path, to: &Path| -> Result<()> {
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        std::fs::copy(from, to).map(|_| ()).map_err(|e| format!("{} -> {}: {e}", from.display(), to.display()))
    };

    // SDL: its licence, the licences of the code it bundles, the notices
    // in the sources compiled into libSDL3.a, and minwine's patch.
    let sdl_src = root.join(m9::SDL_PATCHED_DIR).join(deps.sdl3.archive.source_dir());
    let sdl_build = root.join("target/deps/sdl3-build");
    if !sdl_src.is_dir() || !sdl_build.is_dir() {
        return Err(format!(
            "package: {} or {} is missing; run `cargo xtask sdl-build` first",
            sdl_src.display(),
            sdl_build.display()
        ));
    }
    for f in [
        "LICENSE.txt",
        "src/hidapi/LICENSE.txt",
        "src/hidapi/LICENSE-bsd.txt",
        "src/hidapi/LICENSE-orig.txt",
        "src/video/yuv2rgb/LICENSE",
    ] {
        copy(&sdl_src.join(f), &lic.join("sdl3").join(f.replace('/', "_")))?;
    }
    // Sources are in the patched tree, or generated in the build folder
    // (the Wayland protocols, which keep their protocols' notices).
    let (notices, sources) = sdl_notices(&[&sdl_src, &sdl_build], &sdl_build.join("CMakeFiles/SDL3-static.dir"))?;
    util::write(
        &lic.join("sdl3/NOTICES-IN-SOURCES.txt"),
        &format!(
            "The copyright and licence comments in the {sources} {} source files compiled into libSDL3.a,\n\
             which is linked statically into bin/minwine-bin and bin/minwine-child (D823). SDL's own zlib\n\
             header (Sam Lantinga) is in LICENSE.txt and not repeated here.\n\n{notices}",
            deps.sdl3.archive.label()
        ),
    )?;
    for (p, _) in m9::SDL_PATCHES {
        let name = Path::new(p).file_name().unwrap_or_default();
        copy(&root.join(p), &lic.join("sdl3").join(name))?;
    }
    copy(&root.join(crate::faudio::LICENSE_COPY), &lic.join("faudio/LICENSE"))?;
    // FFmpeg (D1004), LGPL 2.1 or later, built unmodified as `lib/`'s
    // shared libraries: its licence texts and the configure line.
    let ffmpeg_src = deps.ffmpeg.archive.source(root);
    for f in ["LICENSE.md", "COPYING.LGPLv2.1", "CREDITS"] {
        copy(&ffmpeg_src.join(f), &lic.join("ffmpeg").join(f))?;
    }
    util::write(&lic.join("ffmpeg/BUILD.txt"), &ffmpeg_build_note(&deps.ffmpeg.archive))?;
    copy(&root.join("crates/sys/data/gamecontrollerdb-LICENSE.txt"), &lic.join("sdl-gamecontrollerdb/LICENSE"))?;
    copy(&root.join("tools/nls/LICENSE-UNICODE.txt"), &lic.join("unicode/LICENSE-UNICODE.txt"))?;
    util::write(&lic.join("khronos-vulkan-registry/NOTICE.txt"), KHRONOS)?;

    // The Rust standard library, linked into every binary and DLL.
    let doc = sysroot.join("share/doc/rust");
    let rust = lic.join("rust-toolchain");
    if doc.join("COPYRIGHT-library.html").is_file() {
        copy(&doc.join("COPYRIGHT-library.html"), &rust.join("COPYRIGHT-library.html"))?;
        if let Ok(rd) = std::fs::read_dir(doc.join("licenses")) {
            for e in rd.flatten() {
                copy(&e.path(), &rust.join("licenses").join(e.file_name()))?;
            }
        }
    } else {
        gaps.push(format!(
            "the Rust standard library's COPYRIGHT-library.html is not in {} (rustup's rust-docs or the toolchain's \
             share/doc); its notices are not shipped",
            doc.display()
        ));
    }

    // The Rust crates of the host binaries and the guest DLLs.
    let host = cargo_metadata(root, &root.join("Cargo.toml"), "x86_64-unknown-linux-gnu")?;
    let guest_meta = cargo_metadata(root, &root.join("guest-dlls/Cargo.toml"), guest::GUEST_TARGET)?;
    let mut crates: BTreeMap<(String, String), (Crate, BTreeSet<&str>)> = BTreeMap::new();
    for (meta, scope, roots) in [(&host, "host", Roots::Named("cli")), (&guest_meta, "guest", Roots::Workspace)] {
        for c in shipped_crates(meta, roots)? {
            crates.entry((c.name.clone(), c.version.clone())).or_insert_with(|| (c, BTreeSet::new())).1.insert(scope);
        }
    }
    let list: Vec<(Crate, Vec<&str>)> = crates.into_values().map(|(c, s)| (c, s.into_iter().collect())).collect();
    let (text, crate_gaps) = crate_notices(&list, &lic)?;
    util::write(&lic.join("RUST-CRATES.txt"), &text)?;
    gaps.extend(crate_gaps);

    util::write(&lic.join("THIRD-PARTY.txt"), &third_party(deps, list.len(), &gaps))?;
    Ok(gaps)
}

/// How `lib/`'s FFmpeg was built, for its LGPL notice.
fn ffmpeg_build_note(ffmpeg: &Pin) -> String {
    format!(
        "lib/ holds {}'s shared libraries, unmodified, from\n{} (sha256 {}),\n\
         built by `cargo xtask ffmpeg-build` (D1004) under the LGPL 2.1 or later, with no GPL or nonfree\n\
         part. You may replace them with your own build of the same sonames. Configure options:\n\n  {}\n",
        ffmpeg.label(),
        ffmpeg.url,
        ffmpeg.sha256,
        ffmpeg::FFMPEG_CONFIGURE.join("\n  ")
    )
}

const KHRONOS: &str = "\
The Vulkan command table compiled into minwine (crates/nt-types, generated by
`cargo xtask vk-gen`, D754, D763) is derived from the Vulkan API Registry,
vk.xml 1.4.363, whose header reads:

  Copyright 2015-2026 The Khronos Group Inc.
  SPDX-License-Identifier: Apache-2.0 OR MIT

minwine uses it under the MIT licence:

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
";

fn third_party(deps: &Deps, crates: usize, gaps: &[String]) -> String {
    let mut s = format!(
        "\
Third-party components in this minwine build (D823)

minwine's own code is under the MIT licence, in NOTICE.txt. The components
below keep their own licences; NOTICE.txt neither replaces nor limits them.

{dxvk}
  Licence: zlib/libpng. Shipped: d3d8.dll, d3d9.dll, d3d10core.dll,
  d3d11.dll and dxgi.dll in guest/system32 and guest/syswow64, unmodified
  (D762, D1170).
  Texts: guest/licenses/dxvk/ (LICENSE and SOURCE.txt).

{vkd3d}
  Licence: GNU LGPL 2.1 or later. Shipped: d3d12.dll and d3d12core.dll in
  guest/system32, unmodified, as separate DLLs that can be replaced (D765).
  Texts: guest/licenses/vkd3d-proton/: COPYING, LICENSE, and SOURCE.txt,
  which names the exact upstream source (tag v{vkd3d_version}, commit
  {vkd3d_commit}).

{nvapi}
  Licence: MIT. Shipped: nvapi64.dll and nvofapi64.dll in guest/system32 and
  nvapi.dll in guest/syswow64, unmodified (D1080, D1170, D1269).
  Texts: guest/licenses/dxvk-nvapi/ (LICENSE and SOURCE.txt).

{mesa}
  Licence: MIT for most of it, with parts under other terms, and with LLVM
  (Apache-2.0 with the LLVM exception), zlib and Microsoft's DirectX-Headers
  (MIT) linked in. Shipped: opengl32.dll and libgallium_wgl.dll in
  guest/system32 and guest/syswow64, as the mesa-dist-win project built them,
  unmodified (D1087, D1149).
  Texts: guest/licenses/mesa/. SOURCE.txt there names the exact sources and
  says which text belongs to what.

{mono}
  Licence: many projects under their own. Most of it (Mono, Windows Forms, WPF,
  monoDX) is MIT; FNA, FNA.NetStub and part of Mono's tools are under the
  Microsoft Public License; others are Apache-2.0, BSD, zlib and OpenSSL. This
  product includes software developed by the OpenSSL Project for use in the
  OpenSSL Toolkit (http://www.openssl.org/).
  GNU LGPL 2.1 or later: Wine's debug-output helper, compiled into monodx.dll,
  FNAMF.dll, PresentationNative_cor3.dll and wpfgfx_cor3.dll (lib/x86 and
  lib/x86_64), and support/dotnetfakedlls.inf.
  Shipped: guest/mono/, unmodified, as separate files that can be replaced. The
  release's {left_out} files under the GPL or without a licence are left out (D1620).
  Not used by minwine yet.
  Texts: guest/licenses/wine-mono/. SOURCE.txt there names the exact upstream
  source (tag wine-mono-{mono_version}, commit
  {mono_commit}), its source archive, the files left
  out, and which text belongs to what.

Windows system message texts, from Microsoft's documentation
  (https://github.com/MicrosoftDocs/win32, Microsoft and contributors)
  Licence: CC BY 4.0. Shipped: a table generated from them, changed as
  SOURCE.txt says, in guest/system32/kernelbase.dll (D1115). Microsoft does
  not endorse minwine.
  Texts: guest/licenses/win32-messages/ (LICENSE, ThirdPartyNotices and
  SOURCE.txt).

Unicode Character Database {unicode} and the tables of RFC 3454
  Licence: Unicode License v3; the RFC's own copyright statement. Shipped:
  tables generated from them, in guest/system32/ntdll.dll (D1116).
  Texts: guest/licenses/unicode-text/ (LICENSE-UNICODE,
  RFC3454-COPYRIGHT.txt and SOURCE.txt).

{sdl}
  Licence: zlib, with bundled code under its own terms (hidapi, used here
  under its BSD licence; yuv2rgb, BSD-3-Clause; libm from FreeBSD/Sun; and
  others). Shipped: linked statically into bin/minwine-bin and
  bin/minwine-child, built with minwine's patch (D497), so this is an
  altered version of SDL. Texts: licenses/sdl3/ (LICENSE.txt, the bundled
  code's licences, NOTICES-IN-SOURCES.txt and the patch).

{faudio}
  Licence: zlib. Shipped: its 14 core sources, unmodified, compiled into our
  xaudio2_9.dll (D1601). Text: licenses/faudio/LICENSE.

SDL_GameControllerDB
  Licence: zlib. Shipped: its Linux mappings, compiled into the host
  binaries (D455). Text: licenses/sdl-gamecontrollerdb/LICENSE.

Unicode Character Database and DUCET 16.0.0
  Licence: Unicode License v3. Shipped: tables generated from them,
  compiled in (tools/nls, D177, D185). Text:
  licenses/unicode/LICENSE-UNICODE.txt.

Vulkan API Registry (vk.xml 1.4.363)
  Licence: Apache-2.0 OR MIT. Shipped: a command table generated from it
  (D754, D763). Text: licenses/khronos-vulkan-registry/NOTICE.txt.

The Rust standard library (rustc 1.100.1)
  Licence: MIT OR Apache-2.0, with its own dependencies as listed in
  COPYRIGHT-library.html. Shipped: linked into every binary and DLL.
  Texts: licenses/rust-toolchain/.

",
        dxvk = deps.dxvk.archive.label(),
        vkd3d = deps.vkd3d_proton.archive.label(),
        vkd3d_version = deps.vkd3d_proton.archive.version,
        vkd3d_commit = deps.vkd3d_proton.commit,
        nvapi = deps.dxvk_nvapi.archive.label(),
        mesa = deps.mesa.archive.label(),
        mono = deps.wine_mono.archive.label(),
        mono_version = deps.wine_mono.archive.version,
        mono_commit = deps.wine_mono.commit,
        left_out = deps.wine_mono.exclude.len(),
        sdl = deps.sdl3.archive.label(),
        faudio = deps.faudio.archive.label(),
        unicode = crate::unicode::version(),
    );
    s.push_str(&format!(
        "Rust crates ({crates} crates)\n  Licences: as each crate declares. Shipped: compiled into the host binaries\n  \
         and the guest DLLs. Texts: licenses/RUST-CRATES.txt and licenses/rust-crates/.\n\n"
    ));
    if gaps.is_empty() {
        s.push_str("Open gaps: none found.\n");
    } else {
        s.push_str("Open gaps (licence texts this package does not carry yet):\n");
        for g in gaps {
            s.push_str(&format!("  - {g}\n"));
        }
    }
    s
}

/// The comment blocks of the SDL sources compiled into the static
/// library (`<objects>/<rel>.c.o` is `<rel>.c` in the first of `roots`
/// that has it) that carry a copyright
/// or licence notice other than SDL's own; identical blocks once, with
/// their files. Returns the text and the number of sources read.
fn sdl_notices(roots: &[&Path], objects: &Path) -> Result<(String, usize)> {
    let mut sources = Vec::new();
    for o in util::walk(objects) {
        let rel = o.strip_prefix(objects).map_err(|e| e.to_string())?.to_string_lossy().into_owned();
        if let Some(c) = rel.strip_suffix(".o") {
            sources.push(c.to_string());
        }
    }
    sources.sort();
    let mut blocks: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut order = Vec::new();
    for rel in &sources {
        let path = roots
            .iter()
            .map(|r| r.join(rel))
            .find(|p| p.is_file())
            .ok_or_else(|| format!("package: no source for the SDL object {rel}.o in {roots:?}"))?;
        let text = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        for b in notice_blocks(&String::from_utf8_lossy(&text)) {
            let files = blocks.entry(b.clone()).or_default();
            if files.is_empty() {
                order.push(b);
            }
            files.push(rel.clone());
        }
    }
    let mut out = String::new();
    for b in order {
        out.push_str(&format!("== {}\n\n{b}\n\n", blocks[&b].join(", ")));
    }
    Ok((out, sources.len()))
}

/// The comments of a C source (`/* */` blocks from a line that starts
/// one, and runs of `//` lines) that hold a copyright or licence notice,
/// except SDL's own header.
fn notice_blocks(text: &str) -> Vec<String> {
    let mut comments = Vec::new();
    let mut run: Vec<&str> = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let t = line.trim_start();
        if t.starts_with("//") {
            run.push(line);
            continue;
        }
        if !run.is_empty() {
            comments.push(run.join("\n"));
            run.clear();
        }
        if let Some(after) = t.strip_prefix("/*") {
            let mut block = vec![line];
            let mut closed = after.contains("*/");
            while !closed {
                let Some(l) = lines.next() else { break };
                block.push(l);
                closed = l.contains("*/");
            }
            comments.push(block.join("\n"));
        }
    }
    if !run.is_empty() {
        comments.push(run.join("\n"));
    }
    comments
        .into_iter()
        .filter(|c| {
            let l = c.to_ascii_lowercase();
            (l.contains("copyright") || l.contains("public domain") || l.contains("spdx-license-identifier"))
                && !c.contains("Sam Lantinga")
        })
        .collect()
}

/// One third-party crate.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Crate {
    name: String,
    version: String,
    license: Option<String>,
    license_file: Option<String>,
    repository: Option<String>,
    /// The crate's source folder (its manifest's).
    dir: PathBuf,
}

#[derive(Clone, Copy, Debug)]
enum Roots {
    /// The workspace member of this name.
    Named(&'static str),
    /// Every workspace member.
    Workspace,
}

fn cargo_metadata(root: &Path, manifest: &Path, target: &str) -> Result<Json> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let text = util::output(
        Command::new(cargo)
            .current_dir(root)
            .args(["metadata", "--format-version", "1", "--offline", "--locked", "--filter-platform", target])
            .arg("--manifest-path")
            .arg(manifest),
    )?;
    parse_json(&text)
}

pub(crate) fn get<'a>(j: &'a Json, key: &str) -> Option<&'a Json> {
    match j {
        Json::Obj(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

pub(crate) fn get_str<'a>(j: &'a Json, key: &str) -> Option<&'a str> {
    match get(j, key) {
        Some(Json::Str(s)) => Some(s),
        _ => None,
    }
}

pub(crate) fn arr(j: Option<&Json>) -> &[Json] {
    match j {
        Some(Json::Arr(a)) => a,
        _ => &[],
    }
}

/// The third-party crates (those with a `source`) that `roots` reach
/// through normal dependencies: what is compiled into the shipped
/// binaries. Dev- and build-dependencies are left out; proc macros, which
/// are normal dependencies, are kept.
fn shipped_crates(meta: &Json, roots: Roots) -> Result<Vec<Crate>> {
    let packages = arr(get(meta, "packages"));
    let members: Vec<&str> = arr(get(meta, "workspace_members"))
        .iter()
        .filter_map(|j| if let Json::Str(s) = j { Some(s.as_str()) } else { None })
        .collect();
    let by_id: BTreeMap<&str, &Json> = packages.iter().filter_map(|p| Some((get_str(p, "id")?, p))).collect();
    let mut queue: Vec<&str> = match roots {
        Roots::Workspace => members.clone(),
        Roots::Named(n) => {
            members.iter().copied().filter(|id| by_id.get(id).and_then(|p| get_str(p, "name")) == Some(n)).collect()
        }
    };
    if queue.is_empty() {
        return Err(format!("cargo metadata: no workspace member for {roots:?}"));
    }
    let nodes: BTreeMap<&str, &Json> = arr(get(get(meta, "resolve").ok_or("cargo metadata: no resolve")?, "nodes"))
        .iter()
        .filter_map(|n| Some((get_str(n, "id")?, n)))
        .collect();
    let mut seen: BTreeSet<&str> = queue.iter().copied().collect();
    while let Some(id) = queue.pop() {
        let Some(node) = nodes.get(id) else { continue };
        for dep in arr(get(node, "deps")) {
            let normal = arr(get(dep, "dep_kinds")).iter().any(|k| matches!(get(k, "kind"), Some(Json::Null) | None));
            if let Some(pkg) = get_str(dep, "pkg")
                && normal
                && seen.insert(pkg)
            {
                queue.push(pkg);
            }
        }
    }
    let mut out = Vec::new();
    for id in seen {
        let Some(p) = by_id.get(id) else { continue };
        if matches!(get(p, "source"), None | Some(Json::Null)) {
            continue; // minwine's own crates
        }
        let manifest = get_str(p, "manifest_path").ok_or("cargo metadata: a package without manifest_path")?;
        out.push(Crate {
            name: get_str(p, "name").unwrap_or_default().to_string(),
            version: get_str(p, "version").unwrap_or_default().to_string(),
            license: get_str(p, "license").map(str::to_string),
            license_file: get_str(p, "license_file").map(str::to_string),
            repository: get_str(p, "repository").map(str::to_string),
            dir: Path::new(manifest).parent().unwrap_or(Path::new("/")).to_path_buf(),
        });
    }
    out.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(out)
}

fn is_licence_name(name: &str) -> bool {
    let u = name.to_ascii_uppercase();
    ["LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE"].iter().any(|p| u.starts_with(p))
}

/// A crate's licence texts, relative to its folder: the top-level files
/// named LICENSE*, LICENCE*, COPYING*, COPYRIGHT*, NOTICE* or UNLICENSE*,
/// the files of a top-level LICENSES folder, and its `license-file`.
fn licence_texts(c: &Crate) -> Vec<PathBuf> {
    let mut out = BTreeSet::new();
    if let Ok(rd) = std::fs::read_dir(&c.dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let p = e.path();
            if p.is_file() && is_licence_name(&n) {
                out.insert(PathBuf::from(&n));
            } else if p.is_dir() && matches!(n.to_ascii_uppercase().as_str(), "LICENSES" | "LICENCES") {
                for f in std::fs::read_dir(&p).into_iter().flatten().flatten() {
                    if f.path().is_file() {
                        out.insert(Path::new(&n).join(f.file_name()));
                    }
                }
            }
        }
    }
    if let Some(f) = &c.license_file
        && c.dir.join(f).is_file()
        && !Path::new(f).components().any(|c| matches!(c, std::path::Component::ParentDir))
    {
        out.insert(PathBuf::from(f));
    }
    out.into_iter().collect()
}

/// Copy each crate's licence texts to `lic/rust-crates/<name>-<version>/`
/// and render `RUST-CRATES.txt`; returns it and the gaps.
fn crate_notices(list: &[(Crate, Vec<&str>)], lic: &Path) -> Result<(String, Vec<String>)> {
    let mut text = String::from(
        "\
Rust crates compiled into minwine's binaries and DLLs (D823)

Generated by `cargo xtask package` from `cargo metadata --offline` (the
`license` and `license_file` fields) for the crates the host binary
(package `cli`) and the guest DLLs (the guest-dlls workspace) reach through
normal dependencies. Each crate's licence texts are copied from its source
as Cargo downloaded it, into rust-crates/<name>-<version>/.

",
    );
    let mut gaps = Vec::new();
    for (c, scopes) in list {
        let id = format!("{}-{}", c.name, c.version);
        let texts = licence_texts(c);
        for t in &texts {
            let to = lic.join("rust-crates").join(&id).join(t);
            if let Some(p) = to.parent() {
                std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
            }
            std::fs::copy(c.dir.join(t), &to).map_err(|e| format!("{}: {e}", c.dir.join(t).display()))?;
        }
        let licence = match (&c.license, &c.license_file) {
            (Some(l), _) => l.clone(),
            (None, Some(f)) => format!("see {f}"),
            (None, None) => "unknown".to_string(),
        };
        text.push_str(&format!(
            "{} {}\n  licence: {licence}\n  used by: {}\n  source: {}\n  texts: {}\n\n",
            c.name,
            c.version,
            scopes.join(", "),
            c.repository.as_deref().unwrap_or("crates.io"),
            if texts.is_empty() {
                "none in the crate's source".to_string()
            } else {
                texts.iter().map(|t| format!("rust-crates/{id}/{}", t.display())).collect::<Vec<_>>().join(", ")
            }
        ));
        if c.license.is_none() && c.license_file.is_none() {
            gaps.push(format!("crate {id}: no licence declared and none determined"));
        } else if texts.is_empty() {
            gaps.push(format!("crate {id} ({licence}): no licence text in the crate's source"));
        }
    }
    Ok((text, gaps))
}

/// A small JSON reader for `cargo metadata`: integers as `Num`, any
/// other number as its text.
pub(crate) fn parse_json(text: &str) -> Result<Json> {
    let mut p = Reader { b: text.as_bytes(), i: 0 };
    let v = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err(format!("json: trailing data at byte {}", p.i));
    }
    Ok(v)
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl Reader<'_> {
    fn ws(&mut self) {
        while matches!(self.b.get(self.i), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.b.get(self.i) == Some(&c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: u8) -> Result<()> {
        if self.eat(c) { Ok(()) } else { Err(format!("json: expected {:?} at byte {}", c as char, self.i)) }
    }

    fn value(&mut self) -> Result<Json> {
        self.ws();
        match self.b.get(self.i) {
            Some(b'{') => {
                self.i += 1;
                let mut fields = Vec::new();
                if self.eat(b'}') {
                    return Ok(Json::Obj(fields));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    self.expect(b':')?;
                    fields.push((k, self.value()?));
                    if !self.eat(b',') {
                        self.expect(b'}')?;
                        return Ok(Json::Obj(fields));
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut items = Vec::new();
                if self.eat(b']') {
                    return Ok(Json::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    if !self.eat(b',') {
                        self.expect(b']')?;
                        return Ok(Json::Arr(items));
                    }
                }
            }
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => self.word("true", Json::Bool(true)),
            Some(b'f') => self.word("false", Json::Bool(false)),
            Some(b'n') => self.word("null", Json::Null),
            Some(c) if *c == b'-' || c.is_ascii_digit() => {
                let start = self.i;
                while matches!(self.b.get(self.i), Some(c) if c.is_ascii_digit() || b"+-.eE".contains(c)) {
                    self.i += 1;
                }
                let s = std::str::from_utf8(&self.b[start..self.i]).map_err(|e| e.to_string())?;
                Ok(s.parse().map_or_else(|_| Json::Str(s.to_string()), Json::Num))
            }
            _ => Err(format!("json: unexpected input at byte {}", self.i)),
        }
    }

    fn word(&mut self, w: &str, v: Json) -> Result<Json> {
        if self.b[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Ok(v)
        } else {
            Err(format!("json: bad literal at byte {}", self.i))
        }
    }

    fn hex4(&mut self) -> Result<u32> {
        let h = self.b.get(self.i..self.i + 4).ok_or("json: short \\u escape")?;
        self.i += 4;
        u32::from_str_radix(std::str::from_utf8(h).map_err(|e| e.to_string())?, 16).map_err(|e| e.to_string())
    }

    fn string(&mut self) -> Result<String> {
        if self.b.get(self.i) != Some(&b'"') {
            return Err(format!("json: expected a string at byte {}", self.i));
        }
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.b.get(self.i).ok_or("json: unterminated string")?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).map_err(|e| e.to_string()),
                b'\\' => {
                    let e = *self.b.get(self.i).ok_or("json: unterminated escape")?;
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let mut u = self.hex4()?;
                            if (0xD800..0xDC00).contains(&u) && self.b[self.i..].starts_with(b"\\u") {
                                self.i += 2;
                                let lo = self.hex4()?;
                                u = 0x10000 + ((u - 0xD800) << 10) + (lo.wrapping_sub(0xDC00) & 0x3FF);
                            }
                            char::from_u32(u).unwrap_or('\u{FFFD}')
                        }
                        _ => return Err(format!("json: bad escape at byte {}", self.i)),
                    };
                    let mut buf = [0; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                _ => out.push(c),
            }
        }
    }
}

// ---------------------------------------------------------------- privacy

/// One private value, in one encoding.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Token {
    /// What it is, for the report; the value itself is never printed.
    what: String,
    bytes: Vec<u8>,
    /// Code unit size: 1 (UTF-8, or raw bytes) or 2 (UTF-16LE).
    unit: usize,
    /// A number: it matches only between non-digits.
    numeric: bool,
}

/// `value` as UTF-8 and as UTF-16LE (PE files keep strings in both).
/// Values too short to be told from ordinary text are left out: under 4
/// characters, or under 6 digits for numbers.
fn tokens(what: &str, value: &str, numeric: bool) -> Vec<Token> {
    let v = value.trim();
    if v.chars().count() < if numeric { 6 } else { 4 } {
        return Vec::new();
    }
    let utf16: Vec<u8> = v.encode_utf16().flat_map(u16::to_le_bytes).collect();
    vec![
        Token { what: what.to_string(), bytes: v.as_bytes().to_vec(), unit: 1, numeric },
        Token { what: what.to_string(), bytes: utf16, unit: 2, numeric },
    ]
}

/// What the scan calls `git config user.name`, the one value that
/// [`signature`] lets a package hold.
const GIT_NAME: &str = "the git user name";

/// The copyright line of the repository's `LICENSE`, which `NOTICE.txt` has
/// (D1123). It names the copyright holder, who may be who builds the package.
fn copyright_line() -> Option<&'static str> {
    include_str!("../../LICENSE").lines().find(|l| l.starts_with("Copyright (c) "))
}

/// Where in `NOTICE.txt`'s `data` the git user name may stand (D1174): each
/// line that is [`copyright_line`] exactly.
fn signature(data: &[u8]) -> Vec<Range<usize>> {
    let Some(want) = copyright_line() else { return Vec::new() };
    let mut at = 0;
    data.split(|&b| b == b'\n')
        .filter_map(|line| {
            let start = at;
            at += line.len() + 1;
            (line == want.as_bytes()).then_some(start..start + line.len())
        })
        .collect()
}

/// The private values of this machine that must never ship.
#[derive(Debug, Default)]
struct Private {
    tokens: Vec<Token>,
}

impl Private {
    fn add(&mut self, t: Vec<Token>) {
        for t in t {
            if !self.tokens.contains(&t) {
                self.tokens.push(t);
            }
        }
    }

    /// How many values of each kind, never the values.
    fn summary(&self) -> String {
        let mut by: BTreeMap<&str, usize> = BTreeMap::new();
        for t in self.tokens.iter().filter(|t| t.unit == 1) {
            *by.entry(t.what.as_str()).or_default() += 1;
        }
        by.iter().map(|(k, n)| format!("{k}: {n}")).collect::<Vec<_>>().join(", ")
    }

    fn gather(root: &Path, home: &Path) -> Result<Private> {
        let mut p = Private::default();
        p.add(tokens("the build user's home path", &home.to_string_lossy(), false));
        if let Ok(real) = home.canonicalize() {
            p.add(tokens("the build user's home path", &real.to_string_lossy(), false));
        }
        let user = std::env::var("USER")
            .ok()
            .or_else(|| home.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        p.add(tokens("the build user's name", &user, false));
        let host = std::fs::read_to_string("/proc/sys/kernel/hostname")
            .or_else(|_| std::fs::read_to_string("/etc/hostname"))
            .unwrap_or_default();
        p.add(tokens("the host name", &host, false));
        for (key, what) in [("user.name", GIT_NAME), ("user.email", "the git email address")] {
            if let Ok(v) = util::output(Command::new("git").arg("-C").arg(root).args(["config", key])) {
                p.add(tokens(what, &v, false));
            }
        }
        // Steam: read only. The users Steam remembers, its per-account
        // folders and its libraries' minwine prefixes.
        let mut prefixes = vec![home.join(".local/share/minwine/prefix")];
        if let Ok(steam) = compattool::steam_root(None) {
            if let Ok(text) = std::fs::read_to_string(steam.join("config/loginusers.vdf")) {
                for (what, v, numeric) in login_users(&text) {
                    p.add(tokens(what, &v, numeric));
                }
            }
            for e in std::fs::read_dir(steam.join("userdata")).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.bytes().all(|b| b.is_ascii_digit()) && n != "0" {
                    p.add(tokens("a Steam account ID", &n, true));
                }
            }
            let mut libraries = vec![steam.clone()];
            if let Ok(text) = std::fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")) {
                libraries.extend(library_paths(&text));
            }
            for lib in libraries {
                for e in std::fs::read_dir(lib.join("steamapps/compatdata")).into_iter().flatten().flatten() {
                    prefixes.push(e.path().join("minwine"));
                }
            }
        }
        for prefix in prefixes {
            let reg = prefix.join("registry");
            for e in std::fs::read_dir(&reg).into_iter().flatten().flatten() {
                let Ok(bytes) = std::fs::read(e.path()) else { continue };
                if e.file_name() == "system.uuid" {
                    if let Ok(u) = <[u8; 16]>::try_from(bytes.as_slice()) {
                        p.add(uuid_tokens(&u));
                    }
                    continue;
                }
                for sid in sids(&bytes) {
                    p.add(tokens("a prefix user's SID", &sid, false));
                }
            }
        }
        Ok(p)
    }
}

/// The SteamID64s, account names and persona names of `loginusers.vdf`.
fn login_users(text: &str) -> Vec<(&'static str, String, bool)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let quoted: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
        match quoted.as_slice() {
            [id] if id.len() == 17 && id.bytes().all(|b| b.is_ascii_digit()) => {
                out.push(("a Steam ID", id.to_string(), true));
                if let Ok(n) = id.parse::<u64>() {
                    out.push(("a Steam account ID", (n & 0xFFFF_FFFF).to_string(), true));
                }
            }
            [k, v] if k.eq_ignore_ascii_case("AccountName") => out.push(("a Steam account name", v.to_string(), false)),
            [k, v] if k.eq_ignore_ascii_case("PersonaName") => out.push(("a Steam persona name", v.to_string(), false)),
            _ => {}
        }
    }
    out
}

/// The `"path"` values of `libraryfolders.vdf`.
fn library_paths(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|l| {
            let q: Vec<&str> = l.split('"').skip(1).step_by(2).collect();
            match q.as_slice() {
                [k, v] if *k == "path" => Some(PathBuf::from(v.replace("\\\\", "\\"))),
                _ => None,
            }
        })
        .collect()
}

/// The `S-1-5-21-...` SIDs in a registry file, as UTF-8 or UTF-16LE text
/// at either byte alignment.
fn sids(bytes: &[u8]) -> BTreeSet<String> {
    let mut texts = vec![String::from_utf8_lossy(bytes).into_owned()];
    for off in [0, 1] {
        let units: Vec<u16> =
            bytes.get(off..).unwrap_or_default().as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        texts.push(String::from_utf16_lossy(&units));
    }
    let mut out = BTreeSet::new();
    for t in texts {
        let mut rest = t.as_str();
        while let Some(i) = rest.find("S-1-5-21-") {
            let tail = &rest[i..];
            let end = tail.find(|c: char| !(c.is_ascii_digit() || c == '-' || c == 'S')).unwrap_or(tail.len());
            let sid = tail[..end].trim_end_matches('-');
            if sid.len() > "S-1-5-21-".len() {
                out.insert(sid.to_string());
            }
            rest = &tail["S-1-5-21-".len()..];
        }
    }
    out
}

/// A prefix's system UUID (D797): its 16 bytes, and its text in RFC order
/// and in Windows' GUID order (the first three fields little-endian), in
/// either case.
fn uuid_tokens(u: &[u8; 16]) -> Vec<Token> {
    let what = "a prefix's system UUID";
    let text = |b: &[u8]| {
        let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
        format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
    };
    let mut guid = *u;
    guid[..4].reverse();
    guid[4..6].reverse();
    guid[6..8].reverse();
    let mut out = vec![Token { what: what.to_string(), bytes: u.to_vec(), unit: 1, numeric: false }];
    for t in [text(u), text(&guid)] {
        out.extend(tokens(what, &t, false));
        out.extend(tokens(what, &t.to_ascii_uppercase(), false));
    }
    out
}

/// The tokens found in `data`, each once, with its first offset. The git user
/// name does not count inside `signed`; anywhere else it does.
fn find_tokens(data: &[u8], tokens: &[Token], signed: &[Range<usize>]) -> Vec<(usize, usize)> {
    let mut first: Vec<Vec<usize>> = vec![Vec::new(); 256];
    for (i, t) in tokens.iter().enumerate() {
        if let Some(&b) = t.bytes.first() {
            first[usize::from(b)].push(i);
        }
    }
    let digit_at = |unit: usize, at: usize| -> bool {
        data.get(at).is_some_and(u8::is_ascii_digit) && (unit == 1 || data.get(at + 1) == Some(&0))
    };
    let mut found: Vec<Option<usize>> = vec![None; tokens.len()];
    for (pos, &b) in data.iter().enumerate() {
        for &ti in &first[usize::from(b)] {
            let t = &tokens[ti];
            if found[ti].is_some() || !data[pos..].starts_with(&t.bytes) {
                continue;
            }
            if t.numeric && ((pos >= t.unit && digit_at(t.unit, pos - t.unit)) || digit_at(t.unit, pos + t.bytes.len()))
            {
                continue;
            }
            let end = pos + t.bytes.len();
            if t.what == GIT_NAME && signed.iter().any(|s| s.start <= pos && end <= s.end) {
                continue;
            }
            found[ti] = Some(pos);
        }
    }
    found.into_iter().enumerate().filter_map(|(i, f)| Some((i, f?))).collect()
}

/// Scan every file under `dir`, which is or holds the package's folder
/// `package`; returns (files, bytes, hits as
/// `<relative path>: <what> at byte N`). Links are reported, not followed.
/// Only `package`'s own `NOTICE.txt` may have a [`signature`].
fn scan_tree(dir: &Path, package: &Path, tokens: &[Token]) -> Result<(usize, u64, Vec<String>)> {
    let notice = package.join("NOTICE.txt");
    let (mut files, mut bytes, mut hits) = (0, 0, Vec::new());
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?.flatten() {
            let p = e.path();
            let ft = e.file_type().map_err(|e| e.to_string())?;
            let rel = p.strip_prefix(dir).unwrap_or(&p).display().to_string();
            if ft.is_symlink() {
                hits.push(format!("{rel}: a link, which a package must not hold"));
            } else if ft.is_dir() {
                stack.push(p);
            } else {
                let data = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                files += 1;
                bytes += data.len() as u64;
                let signed = if p == notice { signature(&data) } else { Vec::new() };
                for (ti, at) in find_tokens(&data, tokens, &signed) {
                    let t = &tokens[ti];
                    hits.push(format!(
                        "{rel}: {} ({}) at byte {at}",
                        t.what,
                        if t.unit == 2 { "UTF-16" } else { "UTF-8" }
                    ));
                }
            }
        }
    }
    hits.sort();
    Ok((files, bytes, hits))
}

// ---------------------------------------------------------------- check

/// `cargo xtask package-check [TARBALL]`: the end-to-end check of a
/// package, from an extracted copy only.
pub fn check(root: &Path, args: &[String]) -> Result<()> {
    let tarball = match args {
        [] => {
            let home = PathBuf::from(std::env::var_os("HOME").ok_or("package-check: no HOME")?);
            latest_tarball(root, &home)?
        }
        [t] if !t.starts_with('-') => PathBuf::from(t),
        _ => return Err(format!("usage: package-check [TARBALL], not {args:?}")),
    };
    let tarball = tarball.canonicalize().map_err(|e| format!("{}: {e}", tarball.display()))?;
    let name = tarball.file_name().unwrap_or_default().to_string_lossy().into_owned();
    // The tarball is the one SHA256SUMS names.
    let sums = util::read(&tarball.with_file_name("SHA256SUMS"))?;
    let want = sums
        .lines()
        .find_map(|l| l.strip_suffix(&format!("  {name}")))
        .ok_or_else(|| format!("package-check: SHA256SUMS does not list {name}"))?;
    let got = m9::sha256_of(&tarball)?;
    if want != got {
        return Err(format!("package-check: {name} hashes to {got}, SHA256SUMS says {want}"));
    }
    println!("package-check: {name} matches SHA256SUMS");

    let scratch = root.join(WORK).join("check");
    let _ = std::fs::remove_dir_all(&scratch);
    let (cli_dir, home, tools, data) = (
        scratch.join("cli"),
        scratch.join("home"),
        scratch.join("steam/compatibilitytools.d"),
        scratch.join("steam/steamapps/compatdata/4000000"),
    );
    for d in [&cli_dir, &home, &tools, &data] {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    for into in [&cli_dir, &tools] {
        util::run(Command::new("tar").arg("-xf").arg(&tarball).arg("-C").arg(into))?;
    }
    let minwine = cli_dir.join("minwine/bin/minwine");
    // A run as a tester's: HOME a scratch folder, nothing from the checkout
    // but the program it runs, and no display but one of `extra`.
    let run = |exe: &Path, args: &[&str], extra: &[(&str, &Path)]| -> Result<(i32, String, String)> {
        let mut cmd = Command::new("timeout");
        cmd.arg("120").arg(exe).args(args).env("HOME", &home).env("USER", "tester").current_dir(&scratch);
        for v in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "STEAM_COMPAT_DATA_PATH"]
            .into_iter()
            .chain(m9check::DISPLAY_VARS)
        {
            cmd.env_remove(v);
        }
        for (k, v) in extra {
            cmd.env(k, v);
        }
        let out = cmd.output().map_err(|e| format!("{}: {e}", exe.display()))?;
        Ok((
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ))
    };

    let (code, out, err) = run(&minwine, &["--version"], &[])?;
    if code != 0 || !out.starts_with("minwine ") {
        return Err(format!("package-check: bin/minwine --version: status {code}, {out:?} {err:?}"));
    }
    println!("package-check: bin/minwine --version: {}", out.trim());

    let hello = root.join("target/guest-progs/hello.exe");
    if !hello.is_file() {
        return Err(format!("package-check: {} is missing; run `cargo xtask guest-progs` first", hello.display()));
    }
    let want = util::read(&root.join("tests/conformance/hello/expected/stdout"))?;
    let (code, out, err) = run(&minwine, &["run", "--console=none", &hello.to_string_lossy()], &[])?;
    if code != 0 || out != want {
        return Err(format!("package-check: bin/minwine run hello.exe: status {code}, stdout {out:?}, stderr {err:?}"));
    }
    let prefix = home.join(".local/share/minwine/prefix");
    if !prefix.join("drive_c").is_dir() {
        return Err(format!("package-check: the default prefix {} was not made", prefix.display()));
    }
    println!("package-check: bin/minwine run hello.exe printed {:?}, in the default prefix under HOME", out.trim());

    // The 32-bit Direct3D DLLs load in a 32-bit program (D1170). It makes no
    // device: no Vulkan driver or display.
    let load = root.join("target/guest-progs/m11_wow64_d3d_load.exe");
    if !load.is_file() {
        return Err(format!("package-check: {} is missing; run `cargo xtask guest-progs` first", load.display()));
    }
    let (code, out, err) = run(&minwine, &["run", "--console=none", &load.to_string_lossy()], &[])?;
    if code != 0 {
        return Err(format!(
            "package-check: bin/minwine run m11_wow64_d3d_load.exe: status {code}, stdout {out:?}, stderr {err:?}"
        ));
    }
    println!("package-check: a 32-bit program loads the Direct3D DLLs of guest/syswow64");

    let shown = graphics(root, software_only(&err), &|args, extra| run(&minwine, args, extra))?;
    let mut skipped = Vec::new();
    for (what, shown) in &shown {
        match shown {
            Shown::Passed(how) => println!("package-check: {what}: passed, {how}"),
            Shown::Skipped(why) => {
                println!("package-check: {what}: SKIPPED, {why}");
                skipped.push(what.as_str());
            }
        }
    }

    // The Steam layout: the tool folder, its marker, and Steam's path verbs.
    let tool = tools.join(compattool::NAME);
    for f in [
        "compatibilitytool.vdf",
        "toolmanifest.vdf",
        compattool::MARKER,
        "guest/system32.profile",
        "guest/syswow64.profile",
    ] {
        if !tool.join(f).is_file() {
            return Err(format!("package-check: {f} is missing from the tool folder"));
        }
    }
    // The staged components, each at its pin, with its licence texts and its
    // lines in the package's two lists.
    let deps = deps::load(root)?;
    for s in compattool::staged(&deps) {
        if let Some(why) = compattool::unstaged(&tool.join("guest"), &s)? {
            return Err(format!("package-check: {why}, for this checkout's xtask/deps.toml"));
        }
    }
    for (file, wants) in [
        ("minwine-build.txt", staged_archives(&deps).map(|a| a.sha256.clone())),
        ("licenses/THIRD-PARTY.txt", staged_archives(&deps).map(Pin::label)),
    ] {
        let text = util::read(&tool.join(file))?;
        if let Some(want) = wants.iter().find(|w| !text.contains(w.as_str())) {
            return Err(format!("package-check: {file} does not name {want}"));
        }
    }
    println!(
        "package-check: {} are in guest/system32, guest/syswow64 and guest/mono at their pinned hashes, with their licences",
        staged_archives(&deps).map(Pin::label).join(", ")
    );
    // D980: Steam resolves the Windows Steam Cloud roots only for a tool
    // whose internal name holds "proton".
    let vdf = util::read(&tool.join("compatibilitytool.vdf"))?;
    if !vdf.contains(&format!("\"{}\"", compattool::internal_name(compattool::NAME))) {
        return Err("package-check: compatibilitytool.vdf does not give the tool its -proton-paths name (D980)".into());
    }
    let manifest = util::read(&tool.join("toolmanifest.vdf"))?;
    if !manifest.contains("\"/bin/minwine steam-compat %verb%\"") {
        return Err("package-check: toolmanifest.vdf does not name bin/minwine".into());
    }
    let steam_minwine = tool.join("bin/minwine");
    let game = scratch.join("steam/steamapps/common/Game/game.exe");
    let (code, out, err) = run(
        &steam_minwine,
        &["steam-compat", "getcompatpath", &game.to_string_lossy()],
        &[("STEAM_COMPAT_DATA_PATH", data.as_path())],
    )?;
    let want = format!("Z:{}", game.to_string_lossy().replace('/', "\\"));
    if code != 0 || out.trim() != want {
        return Err(format!("package-check: steam-compat getcompatpath: status {code}, {out:?} {err:?}, not {want:?}"));
    }
    println!("package-check: steam-compat getcompatpath from compatibilitytools.d/minwine: {}", out.trim());
    let (code, out, err) = run(
        &steam_minwine,
        &["steam-compat", "getnativepath", "C:\\users"],
        &[("STEAM_COMPAT_DATA_PATH", data.as_path())],
    )?;
    let want = data.join("minwine/drive_c/users");
    if code != 0 || Path::new(out.trim()) != want {
        return Err(format!("package-check: steam-compat getnativepath: status {code}, {out:?} {err:?}"));
    }
    println!("package-check: steam-compat getnativepath C:\\users: <compatdata>/minwine/drive_c/users");

    // The launcher refuses an older glibc in words.
    let fake = scratch.join("old-glibc");
    write_exec(&fake.join("getconf"), "#!/bin/sh\necho 'glibc 2.31'\n")?;
    let path = format!("{}:{}", fake.display(), std::env::var("PATH").unwrap_or_default());
    let mut cmd = Command::new(&minwine);
    let out = cmd.arg("--version").env("PATH", path).output().map_err(|e| e.to_string())?;
    let err = String::from_utf8_lossy(&out.stderr);
    if out.status.code() != Some(1) || !err.contains("needs the GNU C library (glibc)") || !err.contains("2.31") {
        return Err(format!("package-check: the launcher on glibc 2.31: {:?}, {err:?}", out.status));
    }
    println!("package-check: on glibc 2.31 the launcher says: {}", err.lines().next().unwrap_or_default());

    // The extracted copy holds no private value either.
    let private = Private::gather(root, &PathBuf::from(std::env::var_os("HOME").unwrap_or_default()))?;
    let (files, bytes, hits) = scan_tree(&cli_dir, &cli_dir.join(compattool::NAME), &private.tokens)?;
    if !hits.is_empty() {
        return Err(format!("package-check: private values in the extracted copy: {hits:?}"));
    }
    println!("package-check: privacy scan of the extracted copy, {files} files ({bytes} bytes): none found");
    println!("package-check: {}", conclusion(&skipped));
    Ok(())
}

/// The archives of the components [`compattool::staged`] has.
fn staged_archives(deps: &Deps) -> [&Pin; 5] {
    [
        &deps.dxvk.archive,
        &deps.vkd3d_proton.archive,
        &deps.dxvk_nvapi.archive,
        &deps.mesa.archive,
        &deps.wine_mono.archive,
    ]
}

/// The last line: "ok" alone only when nothing was skipped.
fn conclusion(skipped: &[&str]) -> String {
    match skipped {
        [] => "ok".into(),
        _ => format!("ok, but {} SKIPPED, not shown on this host: {}", skipped.len(), skipped.join("; ")),
    }
}

/// A graphics check's end.
#[derive(Debug, PartialEq)]
enum Shown {
    Passed(String),
    /// Not run, or without a meaning on this host, and why.
    Skipped(String),
}

/// Why this host has no hardware Vulkan driver, from the line minwine prints
/// then for every program (D1087); `None` when it may have one.
fn software_only(stderr: &str) -> Option<&str> {
    stderr.lines().find_map(|l| {
        l.strip_prefix("minwine: OpenGL: this host has no hardware Vulkan (")?.split_once(')').map(|(why, _)| why)
    })
}

/// `minwine` with arguments and more host variables: status, standard output
/// and standard error.
type RunPackage<'a> = dyn Fn(&[&str], &[(&str, &Path)]) -> Result<(i32, String, String)> + 'a;

/// A Vulkan program without a window, and an OpenGL one on an owned headless
/// sway, each with plain `minwine run`. `software` is why the host has no
/// hardware Vulkan driver.
fn graphics(root: &Path, software: Option<&str>, run: &RunPackage) -> Result<Vec<(String, Shown)>> {
    let program = |name: &str| {
        let p = root.join("target/guest-progs").join(name);
        match p.is_file() {
            true => Ok(p.to_string_lossy().into_owned()),
            false => Err(format!("package-check: {} is missing; run `cargo xtask guest-progs` first", p.display())),
        }
    };
    let (vulkan_exe, opengl_exe) = (program("m10_vulkan_headless.exe")?, program("m10_gl_zink.exe")?);
    let mut all = Vec::new();

    let (code, out, err) = run(&["run", "--console=none", &vulkan_exe], &[])?;
    let shown = vulkan_shown(software, code, &out, &err)?;
    let has_vulkan = matches!(shown, Shown::Passed(_));
    all.push(("a Vulkan program without a window".to_string(), shown));
    if let Some(why) = software {
        let shown = Shown::Skipped(format!("this host has no hardware Vulkan driver ({why})"));
        all.push(("Vulkan and OpenGL on a graphics card".into(), shown));
    }

    // Each OpenGL run: what it shows, minwine's options, and the argument
    // that makes the program expect llvmpipe.
    let (zink, llvmpipe) = ("OpenGL through Zink", "OpenGL through llvmpipe, on the processor");
    let on_cpu: &[&str] = &["--env", "GALLIUM_DRIVER=zink", "--env", "LIBGL_ALWAYS_SOFTWARE=1"];
    let runs: [(&str, &[&str], &[&str]); 2] = match software {
        None => [(zink, &[], &[]), (llvmpipe, &["--env", "GALLIUM_DRIVER=llvmpipe"], &["llvmpipe"])],
        Some(_) => [(zink, on_cpu, &[]), (llvmpipe, &[], &["llvmpipe"])],
    };
    // A Unix socket's path has at most 107 bytes, so sway gets a short folder.
    let dir = std::env::temp_dir().join(format!("minwine-package-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let result = (|| -> Result<()> {
        let display = headless_sway(&dir, software.is_none());
        for (what, options, args) in runs {
            let shown = match &display {
                Err(why) => Shown::Skipped(why.clone()),
                Ok(_) if what == zink && !has_vulkan => Shown::Skipped("Zink needs a Vulkan driver".into()),
                Ok(sway) => {
                    let args = [&["run", "--console=none"], options, &[opengl_exe.as_str()], args].concat();
                    let env = sway.client_env();
                    let env: Vec<_> = env.iter().map(|(k, v)| (k.as_str(), Path::new(v))).collect();
                    let (code, out, err) = run(&args, &env)?;
                    opengl_shown(&options.join(" "), code, &out, &err)
                        .map_err(|e| format!("package-check: {what}: {e}"))?
                }
            };
            all.push((what.to_string(), shown));
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result.map(|()| all)
}

/// A headless sway in `dir`: on the graphics card, so that a hardware
/// driver's swapchain can be shown, or on the processor. `Err` is why there is
/// none here.
fn headless_sway(dir: &Path, card: bool) -> std::result::Result<sway::Sway, String> {
    let why = "an OpenGL program needs a window, and package-check opens none on your desktop: ";
    let (Some(program), Some(swaymsg)) = (m9check::on_path("sway"), m9check::on_path("swaymsg")) else {
        return Err(format!("{why}it needs sway and swaymsg on PATH, for a display of its own"));
    };
    let renderer = if card { "gles2" } else { sway::RENDERER };
    let options = sway::Options { renderer: renderer.into(), floating: true, ..sway::Options::default() };
    sway::start(&program, &swaymsg, dir, &options, sway::START).map_err(|e| format!("{why}its own sway failed: {e}"))
}

/// The end of `m10_vulkan_headless.exe`.
fn vulkan_shown(software: Option<&str>, code: i32, out: &str, err: &str) -> Result<Shown> {
    let none = out.lines().any(|l| l == "observe no Vulkan driver on the host");
    match software {
        _ if code == 0 => Ok(Shown::Passed(match software {
            None => "on the host's hardware driver".into(),
            Some(_) => "on a software driver".into(),
        })),
        Some(why) if none => Ok(Shown::Skipped(format!("no Vulkan driver works on this host ({why})"))),
        _ => Err(format!("package-check: bin/minwine run m10_vulkan_headless.exe: status {code}, {out:?} {err:?}")),
    }
}

/// The end of `m10_gl_zink.exe`, run with `options`.
fn opengl_shown(options: &str, code: i32, out: &str, err: &str) -> Result<Shown> {
    match out.lines().find_map(|l| l.strip_prefix("observe gl-renderer ")) {
        Some(renderer) if code == 0 => Ok(Shown::Passed(match options {
            "" => format!("with nothing set: {renderer}"),
            _ => format!("with {options}: {renderer}"),
        })),
        _ => Err(format!("bin/minwine run {options} m10_gl_zink.exe: status {code}, {out:?} {err:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_named_and_counted() {
        assert_eq!(package_label("0.0.0", 3, false), "0.0.0-3");
        assert_eq!(named_label("0.0.0", label_name("nvidia").unwrap(), false), "0.0.0-nvidia");
        assert_eq!(named_label("0.0.0", "nvidia", true), "0.0.0-nvidia-dirty");
        assert_eq!(label_name("rtx-4090"), Ok("rtx-4090"));
        for bad in ["", "1", "7nvidia", "NVIDIA", "nv_idia", "nv.idia", "nvidia-", "nv--idia", "dirty", "-nvidia"] {
            assert!(label_name(bad).is_err(), "{bad:?}");
        }
        assert!(label_name(&"a".repeat(33)).is_err());
    }

    #[test]
    fn a_release_version_is_the_whole_label() {
        for ok in ["0.1.0", "1.20.3", "0.1.0-alpha.1", "0.1.0-rc-2"] {
            assert_eq!(release_version(ok), Ok(ok));
        }
        assert_eq!(release_label("0.1.0", false), "0.1.0");
        assert_eq!(release_label("0.1.0", true), "0.1.0-dirty");
        for bad in [
            "",
            "v0.1.0",
            "0.1",
            "0.1.0.0",
            "0..1",
            "0.1.0-",
            "0.1.0-RC1",
            "0.1.0-a..b",
            "0.1.0-dirty",
            "0.1.0+b",
            "0.1.0/x",
        ] {
            assert!(release_version(bad).is_err(), "{bad:?}");
        }
        assert!(release_version(&format!("0.1.0-{}", "a".repeat(27))).is_err());
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("minwine-package-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn json_reads_cargo_metadata_shapes() {
        let j = parse_json(r#"{"a": [1, -2, 1.5, "x\"\u00e9\ud83d\ude00"], "b": {"c": null, "d": true}, "e": []}"#)
            .unwrap();
        assert_eq!(
            get(&j, "a"),
            Some(&Json::Arr(vec![
                Json::Num(1),
                Json::Num(-2),
                Json::Str("1.5".into()),
                Json::Str("x\"\u{e9}\u{1f600}".into())
            ]))
        );
        assert_eq!(get(get(&j, "b").unwrap(), "c"), Some(&Json::Null));
        assert!(parse_json("{\"a\": 1} x").is_err() && parse_json("[1,").is_err());
    }

    /// A workspace member `cli` with a normal dependency `a` (which has a
    /// normal dependency `d` and a build dependency `c`) and a dev
    /// dependency `b`: only `a` and `d` ship.
    #[test]
    fn notices_cover_the_normal_closure_and_list_gaps() {
        let base = temp("notices");
        let crate_dir = |n: &str| base.join(format!("registry/{n}"));
        for n in ["a-1.0.0", "b-1.0.0", "c-1.0.0", "d-0.1.0", "cli"] {
            std::fs::create_dir_all(crate_dir(n)).unwrap();
        }
        std::fs::write(crate_dir("a-1.0.0").join("LICENSE-MIT"), "MIT text of a").unwrap();
        std::fs::create_dir_all(crate_dir("a-1.0.0").join("LICENSES")).unwrap();
        std::fs::write(crate_dir("a-1.0.0").join("LICENSES/Apache-2.0.txt"), "Apache text").unwrap();
        std::fs::write(crate_dir("a-1.0.0").join("README.md"), "not a licence").unwrap();
        let pkg = |id: &str, name: &str, ver: &str, lic: &str, dir: &str, source: bool| {
            format!(
                r#"{{"id":"{id}","name":"{name}","version":"{ver}","license":{lic},"license_file":null,"repository":null,
                   "source":{},"manifest_path":"{}"}}"#,
                if source { "\"registry+https://github.com/rust-lang/crates.io-index\"" } else { "null" },
                crate_dir(dir).join("Cargo.toml").display()
            )
        };
        let dep = |id: &str, kind: &str| format!(r#"{{"pkg":"{id}","dep_kinds":[{{"kind":{kind},"target":null}}]}}"#);
        let meta = format!(
            r#"{{"packages":[{},{},{},{},{}],"workspace_members":["cli#0"],
               "resolve":{{"nodes":[
                 {{"id":"cli#0","deps":[{},{}]}},
                 {{"id":"a#1","deps":[{},{}]}},
                 {{"id":"b#1","deps":[]}},{{"id":"c#1","deps":[]}},{{"id":"d#0","deps":[]}}]}}}}"#,
            pkg("cli#0", "cli", "0.0.0", "null", "cli", false),
            pkg("a#1", "a", "1.0.0", "\"MIT OR Apache-2.0\"", "a-1.0.0", true),
            pkg("b#1", "b", "1.0.0", "\"MIT\"", "b-1.0.0", true),
            pkg("c#1", "c", "1.0.0", "\"MIT\"", "c-1.0.0", true),
            pkg("d#0", "d", "0.1.0", "null", "d-0.1.0", true),
            dep("a#1", "null"),
            dep("b#1", "\"dev\""),
            dep("c#1", "\"build\""),
            dep("d#0", "null"),
        );
        let meta = parse_json(&meta).unwrap();
        let shipped = shipped_crates(&meta, Roots::Named("cli")).unwrap();
        assert_eq!(shipped.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["a", "d"]);
        let lic = base.join("out");
        let list: Vec<(Crate, Vec<&str>)> = shipped.into_iter().map(|c| (c, vec!["host"])).collect();
        let (text, gaps) = crate_notices(&list, &lic).unwrap();
        assert_eq!(std::fs::read_to_string(lic.join("rust-crates/a-1.0.0/LICENSE-MIT")).unwrap(), "MIT text of a");
        assert!(lic.join("rust-crates/a-1.0.0/LICENSES/Apache-2.0.txt").is_file());
        assert!(!lic.join("rust-crates/a-1.0.0/README.md").exists());
        assert!(text.contains("a 1.0.0\n  licence: MIT OR Apache-2.0\n  used by: host"), "{text}");
        assert!(text.contains("d 0.1.0\n  licence: unknown"), "{text}");
        assert!(!text.contains("\nb 1.0.0") && !text.contains("\nc 1.0.0") && !text.contains("\ncli "));
        assert_eq!(gaps, ["crate d-0.1.0: no licence declared and none determined"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sdl_notices_keep_foreign_notices_once() {
        let base = temp("sdl");
        let (src, objs) = (base.join("src"), base.join("objs"));
        std::fs::create_dir_all(src.join("src/libm")).unwrap();
        std::fs::create_dir_all(objs.join("src/libm")).unwrap();
        let own = "/*\n  Simple DirectMedia Layer\n  Copyright (C) 1997-2025 Sam Lantinga\n*/\n";
        let sun = "/*\n * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.\n */\n";
        std::fs::write(src.join("src/libm/e_a.c"), format!("{own}{sun}int a;\n/* not a notice */\n")).unwrap();
        std::fs::write(src.join("src/libm/e_b.c"), format!("{own}{sun}// Public domain helper\n// by someone\nint b;"))
            .unwrap();
        std::fs::write(src.join("src/libm/unused.c"), "/* Copyright other */").unwrap();
        std::fs::write(objs.join("src/libm/e_a.c.o"), "").unwrap();
        std::fs::write(objs.join("src/libm/e_b.c.o"), "").unwrap();
        // A generated source, found in the second root.
        std::fs::create_dir_all(base.join("gen/proto")).unwrap();
        std::fs::create_dir_all(objs.join("proto")).unwrap();
        std::fs::write(base.join("gen/proto/p.c"), "/*\n * Copyright 2020 Protocol Authors\n */\n").unwrap();
        std::fs::write(objs.join("proto/p.c.o"), "").unwrap();
        let (text, n) = sdl_notices(&[&src, &base.join("gen")], &objs).unwrap();
        assert_eq!(n, 3);
        assert!(text.contains("== proto/p.c\n\n/*\n * Copyright 2020 Protocol Authors"), "{text}");
        assert_eq!(text.matches("Sun Microsystems").count(), 1, "{text}");
        assert!(text.contains("== src/libm/e_a.c, src/libm/e_b.c\n"), "{text}");
        assert!(text.contains("// Public domain helper\n// by someone"), "{text}");
        assert!(!text.contains("Sam Lantinga") && !text.contains("not a notice") && !text.contains("other"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn elf_floor_and_needed_come_from_readelf() {
        let v = "Version needs section '.gnu.version_r' contains 2 entries:\n \
                 000000: Version: 1  File: libm.so.6  Cnt: 2\n  0x0010:   Name: GLIBC_2.43  Flags: none  Version: 5\n  \
                 0x0020:   Name: GLIBC_2.2.5  Flags: none  Version: 2\n  000030: Version: 1  File: libc.so.6  Cnt: 2\n  \
                 0x0040:   Name: GLIBC_2.39  Flags: none  Version: 7\n  0x0050:   Name: GLIBC_PRIVATE  Flags: none\n";
        assert_eq!(glibc_floor(v), Some((2, 43)));
        assert_eq!(glibc_floor("nothing"), None);
        let d = " 0x0000000000000001 (NEEDED)             Shared library: [libm.so.6]\n \
                 0x0000000000000001 (NEEDED)             Shared library: [libc.so.6]\n 0x000000000000000c (INIT) 0x1000\n";
        assert_eq!(needed_libs(d), ["libm.so.6", "libc.so.6"]);
    }

    #[test]
    fn only_the_suffixed_ffmpeg_sonames_ship() {
        assert!(shipped_lib("libavcodec_minwine.so.63"));
        assert!(shipped_lib("libswresample_minwine.so.7"));
        assert!(!shipped_lib("libavcodec.so.63"), "a host FFmpeg is never named");
        assert!(!shipped_lib("libavcodec_minwine.so"));
        assert!(!shipped_lib("libavfilter_minwine.so.11"));
    }

    #[test]
    fn remaps_put_the_most_specific_last() {
        let m =
            remaps(Path::new("/h/u"), Path::new("/h/u/.cargo"), Path::new("/h/u/.rustup/tc"), Path::new("/h/u/p/mw"));
        assert_eq!(m.first().unwrap().0, Path::new("/h/u"));
        assert_eq!(m.last().unwrap(), &(PathBuf::from("/h/u/p/mw"), "/minwine"));
        assert_eq!(
            encoded_rustflags(&m[..2]),
            "--remap-path-prefix=/h/u=/build\x1f--remap-path-prefix=/h/u/.rustup/tc=/rust"
        );
        assert_eq!(cflags(&m[3..]), "-ffile-prefix-map=/h/u/p/mw=/minwine");
    }

    #[test]
    fn the_scan_finds_values_in_both_encodings_and_numbers_only_whole() {
        let mut toks = tokens("a name", "alice", false);
        toks.extend(tokens("an id", "1234567", true));
        assert!(tokens("short", "bob", false).is_empty() && tokens("short", "12345", true).is_empty());
        let utf16: Vec<u8> = "x/home/alice/y".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let hits = find_tokens(&utf16, &toks, &[]);
        assert_eq!(hits.len(), 1);
        assert_eq!(toks[hits[0].0].unit, 2);
        assert_eq!(find_tokens(b"path /home/alice/x", &toks, &[]), [(0, 11)]);
        // A number inside a longer number is not the value.
        assert!(find_tokens(b"91234567 12345678", &toks, &[]).is_empty());
        assert_eq!(find_tokens(b"[U:1:1234567]", &toks, &[]), [(2, 5)]);
        let w: Vec<u8> = "71234567".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(find_tokens(&w, &toks, &[]).is_empty());
        assert!(find_tokens(b"nothing private here", &toks, &[]).is_empty());

        let base = temp("scan");
        std::fs::create_dir_all(base.join("bin")).unwrap();
        std::fs::write(base.join("bin/a"), b"clean").unwrap();
        std::fs::write(base.join("b.txt"), b"by alice").unwrap();
        std::os::unix::fs::symlink("b.txt", base.join("link")).unwrap();
        let (files, bytes, hits) = scan_tree(&base, &base, &toks).unwrap();
        assert_eq!((files, bytes), (2, 13));
        assert_eq!(hits, ["b.txt: a name (UTF-8) at byte 3", "link: a link, which a package must not hold"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// D1174. The build user here is the copyright holder of `LICENSE`.
    #[test]
    fn the_git_user_name_may_stand_only_in_the_copyright_line_of_the_notice() {
        let line = copyright_line().unwrap();
        let name = line.split(' ').nth(3).unwrap();
        let email = format!("{name}@example.org");
        let mut toks = tokens(GIT_NAME, name, false);
        toks.extend(tokens("the git email address", &email, false));
        let base = temp("signature");
        let package = base.join("minwine");
        std::fs::create_dir_all(package.join("licenses")).unwrap();
        // What the scan finds with `text` in `file`, over the package alone
        // and over the folder that holds it, as `check` scans.
        let hits = |file: &Path, text: &[u8]| {
            std::fs::write(file, text).unwrap();
            let alone = scan_tree(&package, &package, &toks).unwrap().2;
            let above = scan_tree(&base, &package, &toks).unwrap().2;
            std::fs::remove_file(file).unwrap();
            assert_eq!(above.len(), alone.len() + usize::from(!file.starts_with(&package)));
            above.into_iter().map(|h| h.split_once(": ").unwrap().1.to_string()).collect::<Vec<_>>()
        };
        let notice = package.join("NOTICE.txt");
        let found = |at: usize| vec![format!("{GIT_NAME} (UTF-8) at byte {at}")];

        // The line passes, in the text that ships.
        assert!(NOTICE.lines().any(|l| l == line));
        assert!(hits(&notice, NOTICE.as_bytes()).is_empty());
        // The name on another line does not, before or after the line.
        assert_eq!(hits(&notice, format!("{name}\n{line}\n").as_bytes()), found(0));
        let text = format!("{line}\nby {name}\n");
        assert_eq!(hits(&notice, text.as_bytes()), found(line.len() + 4));
        // Nor a line that only holds it, or is not quite it.
        for (before, after) in [("", "."), (" ", ""), ("", "\r")] {
            let text = format!("{before}{line}{after}\n");
            assert_eq!(hits(&notice, text.as_bytes()), found(text.find(name).unwrap()), "{text:?}");
        }
        let utf16: Vec<u8> = line.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(hits(&notice, &utf16).len(), 1);
        // Nor the line in another file, one of the same name included.
        for other in [
            package.join("README.txt"),
            package.join("licenses/NOTICE.txt"),
            package.join("notice.txt"),
            base.join("NOTICE.txt"),
        ] {
            assert_eq!(hits(&other, line.as_bytes()), found(line.find(name).unwrap()), "{}", other.display());
        }
        // The email address never passes, nor another private value that
        // reads as the name.
        let text = format!("{line}\n{email}\n");
        assert_eq!(hits(&notice, text.as_bytes()).len(), 2);
        assert_eq!(
            find_tokens(line.as_bytes(), &tokens("a Steam account name", name, false), &signature(line.as_bytes())),
            [(0, line.find(name).unwrap())]
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn private_values_come_from_steam_and_prefix_files() {
        let vdf = "\"users\"\n{\n\t\"76561197960287930\"\n\t{\n\t\t\"AccountName\"\t\t\"someone\"\n\t\t\
                   \"PersonaName\"\t\t\"Some One\"\n\t\t\"MostRecent\"\t\t\"1\"\n\t}\n}\n";
        let users = login_users(vdf);
        assert_eq!(
            users,
            [
                ("a Steam ID", "76561197960287930".to_string(), true),
                ("a Steam account ID", "22202".to_string(), true),
                ("a Steam account name", "someone".to_string(), false),
                ("a Steam persona name", "Some One".to_string(), false),
            ]
        );
        let lf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/data/SteamLibrary\"\n\t}\n}\n";
        assert_eq!(library_paths(lf), [PathBuf::from("/data/SteamLibrary")]);
        let mut hive = vec![7u8];
        hive.extend("\\REGISTRY\\USER\\S-1-5-21-11-22-33-1001".encode_utf16().flat_map(u16::to_le_bytes));
        hive.extend(b"..S-1-5-21-44-55-66-1001\0");
        assert_eq!(sids(&hive).into_iter().collect::<Vec<_>>(), ["S-1-5-21-11-22-33-1001", "S-1-5-21-44-55-66-1001"]);
        let u = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x47, 0x08, 0x89, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10];
        let t = uuid_tokens(&u);
        let has = |s: &str| t.iter().any(|t| t.unit == 1 && t.bytes == s.as_bytes());
        assert!(has("01020304-0506-4708-890a-0b0c0d0e0f10") && has("04030201-0605-0847-890A-0B0C0D0E0F10"));
        assert!(t.iter().any(|t| t.bytes == u));
    }

    /// D1088: each staged component is in the licence list, with its own DLLs
    /// and the folder of its texts.
    #[test]
    fn the_licence_list_names_every_staged_component() {
        let deps = deps::load(&util::root()).unwrap();
        let text = third_party(&deps, 7, &["a gap".into()]);
        let entries: Vec<&str> = text.split("\n\n").collect();
        let folders = ["dxvk", "vkd3d-proton", "dxvk-nvapi", "mesa", "wine-mono"];
        let dlls = [&deps.dxvk.dlls, &deps.vkd3d_proton.dlls, &deps.dxvk_nvapi.dlls, &deps.mesa.dlls, &Vec::new()];
        for ((archive, folder), dlls) in staged_archives(&deps).iter().zip(folders).zip(dlls) {
            let entry = entries.iter().find(|e| e.starts_with(&archive.label())).unwrap_or_else(|| panic!("{folder}"));
            assert!(entry.contains(&format!("guest/licenses/{folder}/")), "{entry}");
            assert!(entry.contains("unmodified"), "{entry}");
            for dll in dlls {
                assert!(entry.contains(&dll.name), "{}: {entry}", dll.name);
            }
        }
        for part in ["LLVM", "zlib", "DirectX-Headers"] {
            assert!(entries.iter().any(|e| e.starts_with(&deps.mesa.archive.label()) && e.contains(part)), "{part}");
        }
        // D1620: what is under the LGPL, and where the exact source is.
        let mono = entries.iter().find(|e| e.starts_with(&deps.wine_mono.archive.label())).unwrap();
        for part in ["LGPL 2.1", "monodx.dll", "Microsoft Public License", "SOURCE.txt", &deps.wine_mono.commit] {
            assert!(mono.contains(part), "{part}: {mono}");
        }
        for (folder, t) in crate::texts::all(&deps) {
            let entry = entries.iter().find(|e| e.contains(&format!("guest/licenses/{folder}/"))).unwrap();
            assert!(entry.contains("SOURCE.txt"), "{entry}");
            assert!(t.licenses.iter().all(|f| entry.contains(&f.name)), "{entry}");
        }
        assert!(text.contains("Rust crates (7 crates)") && text.contains("  - a gap\n"));
    }

    /// A check the host cannot make is skipped with the reason, never passed,
    /// and a program that fails is an error.
    #[test]
    fn graphics_checks_pass_fail_or_say_that_they_were_skipped() {
        let line = "minwine: OpenGL: this host has no hardware Vulkan (no graphics card in /dev/dri): \
                    GALLIUM_DRIVER=llvmpipe, on the processor";
        let why = software_only(line);
        assert_eq!(why, Some("no graphics card in /dev/dri"));
        assert_eq!(software_only("minwine: something else"), None);

        let none = "FAIL V-instance\nobserve no Vulkan driver on the host\n";
        assert_eq!(vulkan_shown(None, 0, "ok", "").unwrap(), Shown::Passed("on the host's hardware driver".into()));
        assert_eq!(vulkan_shown(why, 0, "ok", "").unwrap(), Shown::Passed("on a software driver".into()));
        assert!(matches!(vulkan_shown(why, 1, none, "").unwrap(), Shown::Skipped(w) if w.contains("/dev/dri")));
        // A host with a driver, and a program that fails for another reason.
        assert!(vulkan_shown(None, 1, none, "").is_err() && vulkan_shown(why, 2, "FAIL V-dispatch", "").is_err());

        let gl = "observe gl-renderer zink Vulkan 1.4(x)\nm10 gl zink: pass\n";
        assert_eq!(opengl_shown("", 0, gl, "").unwrap(), Shown::Passed("with nothing set: zink Vulkan 1.4(x)".into()));
        assert!(opengl_shown("", 3, gl, "").is_err() && opengl_shown("", 0, "", "").is_err());

        assert_eq!(conclusion(&[]), "ok");
        assert_eq!(conclusion(&["a", "b"]), "ok, but 2 SKIPPED, not shown on this host: a; b");
    }

    /// The launcher's glibc check, with a stand-in `getconf` and binary.
    #[test]
    fn the_launcher_refuses_an_older_glibc_in_words() {
        let base = temp("launcher");
        let bin = base.join("minwine/bin");
        write_exec(&bin.join("minwine"), &launcher((2, 43))).unwrap();
        write_exec(&bin.join("minwine-bin"), "#!/bin/sh\necho \"ran $*\"\n").unwrap();
        let path = std::env::var("PATH").unwrap_or_default();
        let try_with = |answer: &str| {
            let fake = base.join(format!("fake-{}", answer.replace(' ', "_")));
            write_exec(&fake.join("getconf"), &format!("#!/bin/sh\necho '{answer}'\n")).unwrap();
            let out = Command::new(bin.join("minwine"))
                .args(["run", "x y"])
                .env("PATH", format!("{}:{path}", fake.display()))
                .output()
                .unwrap();
            (
                out.status.code(),
                String::from_utf8_lossy(&out.stdout).into_owned(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            )
        };
        for old in ["glibc 2.31", "glibc 1.99", "glibc 2.42.9000"] {
            let (code, out, err) = try_with(old);
            assert_eq!(code, Some(1), "{old}");
            assert!(out.is_empty() && err.contains("needs the GNU C library (glibc) 2.43 or newer"), "{old}: {err}");
            assert!(err.contains(old.trim_start_matches("glibc ")), "{err}");
        }
        for ok in ["glibc 2.43", "glibc 2.44", "glibc 3.0"] {
            assert_eq!(try_with(ok), (Some(0), "ran run x y\n".to_string(), String::new()), "{ok}");
        }
        let (code, _, err) = try_with("musl");
        assert_eq!(code, Some(1));
        assert!(err.contains("does not use glibc"), "{err}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_readme_and_notice_say_what_the_task_asks() {
        let r = readme("abc123", (2, 43));
        for s in [
            "early test software",
            "glibc 2.43 or newer",
            "Vulkan",
            "libpipewire-0.3.so.0, must be",
            "compatibilitytools.d",
            "bin/minwine run",
            "steamapps/compatdata/<appid>/minwine/",
            "logs/minwine-<date>T<time>Z.log",
            "the main file to send",
            "logs/vkd3d-proton.log",
            "steam-compat.log",
            "Read the logs before",
            "pfx/drive_c/users/steamuser",
            "backup/steamuser-<date>",
            "Never send your Steam account name, your Steam ID",
            "MINWINE_FSR_UPGRADE=0 %command%",
            "MINWINE_DLSS=0 %command%",
            "Remove it",
            "minwine-abc123-x86_64.tar.xz",
            "minwine's OpenGL is Mesa's Zink",
            "64-bit and 32-bit Windows programs",
            "Direct3D 8 to 11 and OpenGL, but not Direct3D 12",
            "nvapi.dll in a 32-bit",
            "GALLIUM_DRIVER=llvmpipe %command%",
        ] {
            assert!(r.contains(s), "{s}");
        }
        assert!(r.lines().all(|l| l.len() <= 80));
        assert!(NOTICE.starts_with("MIT License\n") && NOTICE.contains("WITHOUT WARRANTY"));
        assert!(NOTICE.contains("guest/licenses/vkd3d-proton/") && NOTICE.contains("guest/licenses/wine-mono/"));
        assert!(NOTICE.contains("Lesser General") && !NOTICE.contains("testing only"));
    }
}
