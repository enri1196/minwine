//! `cargo xtask nasm-build` and `cargo xtask ffmpeg-build` (D945, D1004):
//! the pinned FFmpeg 9.1 that `crates/media` decodes with, built by us as
//! shared libraries with the `_minwine` suffix and a `$ORIGIN` RUNPATH, and
//! the pinned NASM that assembles its x86 code.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::m9::{Pin, fetch};
use crate::util::{self, Result};

/// NASM 3.02, FFmpeg's x86 assembler (D1004). Release archive, hashed locally
/// (upstream publishes no digest for it).
pub const NASM: Pin = Pin {
    name: "NASM 3.02",
    url: "https://www.nasm.us/pub/nasm/releasebuilds/3.02/nasm-3.02.tar.gz",
    sha256: "f504227b2f529e658d41629075f0503b38d67d790af345f34eba4af60c6a5998",
    file: "nasm-3.02.tar.gz",
    unpack_dir: "target/deps",
    check_path: "nasm-3.02/configure",
};

/// FFmpeg 9.1 (D1004). Release archive; its detached signature checked once
/// against FFmpeg's release signing key (FCF986EA15E6E293A5644F10B4322F04D67658D8)
/// when the pin was taken, then hashed.
pub const FFMPEG: Pin = Pin {
    name: "FFmpeg 9.1",
    url: "https://ffmpeg.org/releases/ffmpeg-9.1.tar.gz",
    sha256: "a7a5c7219a9232e2017f7584922b50e96c1d6d7b55737184f94e394a229d13c7",
    file: "ffmpeg-9.1.tar.gz",
    unpack_dir: "target/deps",
    check_path: "ffmpeg-9.1/configure",
};

/// Where `nasm-build` installs NASM.
pub const NASM_PREFIX: &str = "target/deps/nasm-3.02-install";

/// Where `ffmpeg-build` installs FFmpeg; `FFMPEG_DIR` for `ffmpeg-sys-next`
/// (`.cargo/config.toml`).
pub const FFMPEG_PREFIX: &str = "target/deps/ffmpeg-9.1-install";

/// The libraries built, without `lib` and the suffix: what `ffmpeg-sys-next`
/// links (`-lavcodec` and so on) and what minwine ships.
pub const FFMPEG_LIBS: [&str; 5] = ["avutil", "avcodec", "avformat", "swscale", "swresample"];

/// The suffix of every shipped library (`libavcodec_minwine.so.62`), so a
/// host FFmpeg loaded into the same process never resolves to ours (D1004).
pub const FFMPEG_SUFFIX: &str = "_minwine";

/// Whether `soname` is one of the libraries minwine ships in `lib/`, by its
/// SONAME (`libavcodec_minwine.so.63`, D1004).
pub fn is_shipped(soname: &str) -> bool {
    FFMPEG_LIBS.iter().any(|n| {
        soname
            .strip_prefix(&format!("lib{n}{FFMPEG_SUFFIX}.so."))
            .is_some_and(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()))
    })
}

/// The built libraries under their SONAMEs, the names a binary's NEEDED asks
/// for: exactly one for each of [`FFMPEG_LIBS`].
pub fn built_libs(root: &Path) -> Result<Vec<PathBuf>> {
    let dir = root.join(FFMPEG_PREFIX).join("lib");
    let mut libs: Vec<PathBuf> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(is_shipped))
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    libs.sort();
    for n in FFMPEG_LIBS {
        let prefix = format!("lib{n}{FFMPEG_SUFFIX}.so.");
        let found = libs.iter().filter(|p| p.file_name().is_some_and(|f| f.to_string_lossy().starts_with(&prefix)));
        match found.count() {
            1 => {}
            0 => return Err(format!("{}: no {prefix}N; run `cargo xtask ffmpeg-build` first", dir.display())),
            n => return Err(format!("{}: {n} versions of {prefix}N, not one", dir.display())),
        }
    }
    Ok(libs)
}

/// The prefix configure sees (D1008); the libraries embed it, so it names no
/// host folder.
const NEUTRAL_PREFIX: &str = "/opt/minwine-ffmpeg";

/// FFmpeg's configure options (D1004): shared libraries only, nothing found
/// on the host, and only the containers and codecs the target games use:
/// ASF with WMV2 and WMA v2 (NieR Replicant, D1002), MP4 with H.264 and AAC
/// (Clair Obscur, D945).
pub const FFMPEG_CONFIGURE: [&str; 26] = [
    "--disable-static",
    "--enable-shared",
    "--enable-pic",
    "--build-suffix=_minwine",
    "--disable-autodetect",
    "--disable-everything",
    "--disable-programs",
    "--disable-doc",
    "--disable-network",
    "--disable-avdevice",
    "--disable-avfilter",
    "--disable-debug",
    "--enable-avcodec",
    "--enable-avformat",
    "--enable-swscale",
    "--enable-swresample",
    "--enable-demuxer=asf",
    "--enable-demuxer=mov",
    "--enable-decoder=wmv2",
    "--enable-decoder=wmav2",
    "--enable-decoder=h264",
    "--enable-decoder=aac",
    "--enable-parser=h264",
    "--enable-parser=aac",
    "--enable-bsf=h264_mp4toannexb",
    // configure evaluates it once into `\$$$$ORIGIN` in config.mak; make
    // expands the link line twice (`\$ORIGIN`), and the shell gives
    // `$ORIGIN`: the RUNPATH.
    r"--extra-ldflags=-Wl,-rpath,\\\$\$\$\$ORIGIN -Wl,-z,origin",
];

fn nasm_bin(root: &Path) -> PathBuf {
    root.join(NASM_PREFIX).join("bin/nasm")
}

/// `cargo xtask nasm-build`: build and install the pinned NASM.
pub fn nasm_build(root: &Path) -> Result<()> {
    let configure = fetch(root, &NASM)?;
    let source = configure.parent().ok_or("NASM configure has no parent directory")?.to_path_buf();
    let prefix = root.join(NASM_PREFIX);
    util::run(
        Command::new("sh").arg("./configure").arg(format!("--prefix={}", prefix.display())).current_dir(&source),
    )?;
    util::run(Command::new("make").arg(format!("-j{}", jobs())).current_dir(&source))?;
    util::run(Command::new("make").arg("install").current_dir(&source))?;
    let version = util::output(Command::new(nasm_bin(root)).arg("-v"))?;
    if !version.contains("version 3.02") {
        return Err(format!("{} reports {version:?}, not the pinned 3.02", nasm_bin(root).display()));
    }
    println!("NASM 3.02 installed to {}", prefix.display());
    Ok(())
}

fn jobs() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// `cargo xtask ffmpeg-build`: build and install the pinned FFmpeg with
/// [`FFMPEG_CONFIGURE`], then write the link names `ffmpeg-sys-next` asks for
/// (`libavcodec.so`, a one-line linker script naming the suffixed library),
/// and check each library's RUNPATH and suffixed SONAME.
pub fn ffmpeg_build(root: &Path) -> Result<()> {
    let nasm = nasm_bin(root);
    if !nasm.is_file() {
        return Err(format!("{} is missing: run `cargo xtask nasm-build` first", nasm.display()));
    }
    let configure = fetch(root, &FFMPEG)?;
    let source = configure.parent().ok_or("FFmpeg configure has no parent directory")?.to_path_buf();
    let prefix = root.join(FFMPEG_PREFIX);
    let build = root.join("target/deps/ffmpeg-9.1-build");
    let _ = std::fs::remove_dir_all(&build);
    std::fs::create_dir_all(&build).map_err(|e| format!("{}: {e}", build.display()))?;
    // D1008: the libraries carry the configure line and data paths, so no
    // host path goes into them: a neutral prefix and `nasm` found on PATH; the
    // real prefix is given at install time.
    let nasm_dir = nasm.parent().ok_or("nasm has no parent directory")?;
    let path = format!("{}:{}", nasm_dir.display(), std::env::var("PATH").unwrap_or_default());
    util::run(
        Command::new(source.join("configure"))
            .current_dir(&build)
            .env_remove("PKG_CONFIG_LIBDIR")
            .env("PATH", &path)
            .arg(format!("--prefix={NEUTRAL_PREFIX}"))
            .arg("--x86asmexe=nasm")
            .args(FFMPEG_CONFIGURE),
    )?;
    util::run(Command::new("make").arg(format!("-j{}", jobs())).env("PATH", &path).current_dir(&build))?;
    util::run(
        Command::new("make")
            .arg("install")
            .arg(format!("prefix={}", prefix.display()))
            .env("PATH", &path)
            .current_dir(&build),
    )?;
    let lib = prefix.join("lib");
    for name in FFMPEG_LIBS {
        let so = lib.join(format!("lib{name}{FFMPEG_SUFFIX}.so"));
        if !so.exists() {
            return Err(format!("{} is missing after the install", so.display()));
        }
        let bytes = std::fs::read(&so).map_err(|e| format!("{}: {e}", so.display()))?;
        let host = root.to_string_lossy();
        if bytes.windows(host.len()).any(|w| w == host.as_bytes()) {
            return Err(format!("{} names the checkout's path (D1008)", so.display()));
        }
        let dynamic = util::output(Command::new("readelf").arg("-d").arg(&so))?;
        if !dynamic.contains("[$ORIGIN]") {
            return Err(format!("{} has no $ORIGIN RUNPATH", so.display()));
        }
        if !dynamic.lines().any(|l| l.contains("(SONAME)") && l.contains(&format!("lib{name}{FFMPEG_SUFFIX}.so."))) {
            return Err(format!("{} has no suffixed SONAME", so.display()));
        }
        util::write(&lib.join(format!("lib{name}.so")), &format!("INPUT(lib{name}{FFMPEG_SUFFIX}.so)\n"))?;
    }
    println!("FFmpeg 9.1 installed to {}", prefix.display());
    Ok(())
}
