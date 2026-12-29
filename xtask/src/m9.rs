//! M9 Task 02 commands: pinned tool and source fetch, and the host check.
//!
//! The pins are documented in `docs/dependencies.md`; the constants here are
//! the same values. Nothing is downloaded by a build or at application start:
//! only `cargo xtask fetch-tools` downloads, and each archive is verified
//! against its SHA-256 before it is extracted.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::deps::{self, Deps, Pin};
use crate::mesa;
use crate::util::{self, Result};

/// The tar archives `cargo xtask fetch-tools` fetches with [`fetch`]: all but
/// FFmpeg's and NASM's, which their build commands fetch. Mesa's .7z is not one
/// of them (`mesa::fetch`).
pub fn fetched(deps: &Deps) -> [&Pin; 7] {
    [
        &deps.cmake.archive,
        &deps.sdl3.archive,
        &deps.faudio.archive,
        &deps.dxvk.archive,
        &deps.vkd3d_proton.archive,
        &deps.dxvk_nvapi.archive,
        &deps.wine_mono.archive,
    ]
}

/// The CMake options of the pinned SDL3 build (docs/dependencies.md §5): static
/// library, X11 off, Wayland on, no audio driver but SDL's dummy and disk ones
/// (D1600: minwine's sound is its own PipeWire client; FAudio's own tests use
/// the dummy driver), no other video backend, and no OpenGL or OpenGL ES (D1033: GDI frames go through
/// minwine's wl_shm presenter, D1031).
pub const SDL_CMAKE_OPTIONS: [&str; 24] = [
    "-DCMAKE_BUILD_TYPE=Release",
    "-DCMAKE_INSTALL_LIBDIR=lib",
    "-DBUILD_SHARED_LIBS=OFF",
    "-DSDL_STATIC=ON",
    "-DSDL_SHARED=OFF",
    "-DSDL_TEST_LIBRARY=OFF",
    "-DSDL_TESTS=OFF",
    "-DSDL_EXAMPLES=OFF",
    "-DSDL_INSTALL=ON",
    "-DSDL_X11=OFF",
    "-DSDL_WAYLAND=ON",
    "-DSDL_WAYLAND_LIBDECOR=ON",
    "-DSDL_WAYLAND_LIBDECOR_SHARED=ON",
    "-DSDL_PIPEWIRE=OFF",
    "-DSDL_PULSEAUDIO=OFF",
    "-DSDL_ALSA=OFF",
    "-DSDL_JACK=OFF",
    "-DSDL_VULKAN=OFF",
    "-DSDL_OPENGL=OFF",
    "-DSDL_OPENGLES=OFF",
    "-DSDL_KMSDRM=OFF",
    "-DSDL_SNDIO=OFF",
    "-DSDL_OSS=OFF",
    "-DSDL_RPATH=OFF",
];

/// minwine's patches to the pinned SDL source (D1100, D1105; D497's was dropped by D1600), applied in this order
/// by `sdl-build`: the path under the repository and the file's SHA-256.
pub const SDL_PATCHES: [(&str, &str); 2] = [
    (
        "xtask/patches/sdl-3.4.20-wayland-released-output.patch",
        "6cde329a039c024c376b184274579fb5e34d1e3230b67fd4ee5c79224e017702",
    ),
    (
        "xtask/patches/sdl-3.4.20-wayland-hidden-tile.patch",
        "30e5e02a345e04d9d41335de97025277b3f57ff4064d35d7f692edb62aebdeee",
    ),
];

/// Where `sdl-build` unpacks the verified SDL archive afresh and applies
/// [`SDL_PATCHES`]; the tree `fetch` unpacks stays as upstream ships it.
pub(crate) const SDL_PATCHED_DIR: &str = "target/deps/sdl3-patched";

/// The stamp naming the archive and the patches a patched tree was made from.
const SDL_PATCHED_STAMP: &str = ".minwine-patched";

/// Check each patch against its pin.
fn verify_sdl_patches(root: &Path) -> Result<()> {
    for (rel, pin) in SDL_PATCHES {
        let got = sha256_of(&root.join(rel))?;
        if got != pin {
            return Err(format!("{rel}: sha256 {got} does not match the pin {pin}"));
        }
    }
    Ok(())
}

/// The SDL source `sdl-build` configures (D497): the verified archive unpacked
/// into [`SDL_PATCHED_DIR`] with the verified patches applied, reused while its
/// stamp matches the pins. `true` when the tree was made now.
fn patched_sdl_source(root: &Path, sdl: &Pin) -> Result<(PathBuf, bool)> {
    fetch(root, sdl)?;
    verify_sdl_patches(root)?;
    let dir = root.join(SDL_PATCHED_DIR);
    let source = dir.join(sdl.source_dir());
    let stamp_path = dir.join(SDL_PATCHED_STAMP);
    let stamp =
        std::iter::once(sdl.sha256.as_str()).chain(SDL_PATCHES.iter().map(|p| p.1)).collect::<Vec<_>>().join("\n")
            + "\n";
    if source.join("CMakeLists.txt").is_file() && std::fs::read_to_string(&stamp_path).is_ok_and(|s| s == stamp) {
        return Ok((source, false));
    }
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let archive = root.join("target/downloads").join(&sdl.file);
    util::run(Command::new("tar").arg("-xzf").arg(&archive).arg("-C").arg(&dir))?;
    for (rel, _) in SDL_PATCHES {
        // No fuzz and no prompt: a patch that does not apply exactly stops the build.
        util::run(
            Command::new("patch")
                .args(["-p1", "--batch", "--fuzz=0", "--no-backup-if-mismatch", "-d"])
                .arg(&source)
                .arg("-i")
                .arg(root.join(rel)),
        )?;
    }
    util::write(&stamp_path, &stamp)?;
    println!("{}: unpacked to {} with {} patch(es) applied", sdl.label(), source.display(), SDL_PATCHES.len());
    Ok((source, true))
}

/// `cargo xtask sdl-build`: fetch the pinned SDL3 source, apply minwine's
/// verified patches (D497), configure, build and install it into
/// its pinned prefix with the pinned CMake, then check that the installed
/// `SDL3.pc` names the pinned version. Downloads only what `fetch-tools` also
/// downloads. When the patched tree is new, the old CMake build directory is
/// removed and `sdl3-sys` is cleaned, so every binary relinks the new library.
pub fn sdl_build(root: &Path) -> Result<()> {
    let deps = deps::load(root)?;
    let sdl = &deps.sdl3.archive;
    let cmake = fetch(root, &deps.cmake.archive)?;
    let (source, fresh) = patched_sdl_source(root, sdl)?;
    let build = root.join("target/deps/sdl3-build");
    if fresh && build.exists() {
        std::fs::remove_dir_all(&build).map_err(|e| format!("{}: {e}", build.display()))?;
    }
    let prefix = root.join(&deps.sdl3.prefix);
    let prefix_arg = format!("-DCMAKE_INSTALL_PREFIX={}", prefix.display());
    // `.cargo/config.toml` sets PKG_CONFIG_LIBDIR for every process cargo starts,
    // including this one. That path is the prefix this build has not made yet, so
    // SDL's configure would see no Wayland modules. The SDL build
    // must use the host's pkg-config for its dependencies; `sdl3-sys` reads the
    // pinned prefix later, through the same variable, in its own build.
    util::run(
        Command::new(&cmake)
            .env_remove("PKG_CONFIG_LIBDIR")
            .arg("-S")
            .arg(&source)
            .arg("-B")
            .arg(&build)
            .args(["-G", "Ninja"])
            .arg(&prefix_arg)
            .args(SDL_CMAKE_OPTIONS),
    )?;
    util::run(Command::new(&cmake).env_remove("PKG_CONFIG_LIBDIR").arg("--build").arg(&build))?;
    util::run(Command::new(&cmake).env_remove("PKG_CONFIG_LIBDIR").arg("--install").arg(&build))?;
    let pc = prefix.join("lib/pkgconfig/sdl3.pc");
    let text = util::read(&pc)?;
    let version = text.lines().find_map(|l| l.strip_prefix("Version:")).map(str::trim).unwrap_or("");
    if version != sdl.version {
        return Err(format!("{} names version {version:?}, not the pinned {}", pc.display(), sdl.version));
    }
    if fresh {
        // `sdl3-sys`'s build script does not watch the static library, so
        // cargo would keep linking the old one.
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        for profile in [&[][..], &["--release"][..]] {
            util::run(Command::new(&cargo).current_dir(root).args(["clean", "-p", "sdl3-sys"]).args(profile))?;
        }
    }
    println!("{} installed to {}", sdl.label(), prefix.display());
    Ok(())
}

/// Where the host report of `m9-host-check` is written.
pub const HOST_CHECK_JSON: &str = "target/m9/task-02/host-check.json";

/// The SHA-256 of a file, computed by the system `sha256sum`.
pub fn sha256_of(path: &Path) -> Result<String> {
    let out = util::output(Command::new("sha256sum").arg(path))?;
    out.split_whitespace()
        .next()
        .map(str::to_owned)
        .ok_or_else(|| format!("sha256sum printed nothing for {}", path.display()))
}

/// Download (if needed), verify and unpack one tar pin. A file already present
/// with the right hash is reused without a download.
pub fn fetch(root: &Path, pin: &Pin) -> Result<PathBuf> {
    let archive = download(root, pin)?;
    // gzip, or zstd for vkd3d-proton's release (D765), which needs `zstd`, or
    // xz for Wine Mono's (D1620).
    let mode = match pin.file.as_str() {
        f if f.ends_with(".tar.zst") => "--zstd",
        f if f.ends_with(".tar.xz") => "-J",
        _ => "-z",
    };
    unpack(root, pin, &[&pin.check_path], |dest| {
        util::run(Command::new("tar").arg(mode).arg("-xf").arg(&archive).arg("-C").arg(dest))
    })
}

/// [`fetch`] for a .7z pin, of which only `files` (as the archive names them)
/// are unpacked: with the pinned CMake `cmake`, whose `-E tar` reads the
/// format, so the host needs no 7z program (D1087).
pub fn fetch_7z(root: &Path, pin: &Pin, cmake: &Pin, files: &[String]) -> Result<PathBuf> {
    let archive = download(root, pin)?;
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let cmake = fetch(root, cmake)?;
    unpack(root, pin, &files, |dest| {
        // It unpacks into its working directory.
        util::run(Command::new(&cmake).current_dir(dest).args(["-E", "tar", "xf"]).arg(&archive).arg("--").args(&files))
    })
}

/// The pin's archive in `target/downloads`, downloaded unless a good copy is
/// there, and checked against its SHA-256.
fn download(root: &Path, pin: &Pin) -> Result<PathBuf> {
    let downloads = root.join("target/downloads");
    std::fs::create_dir_all(&downloads).map_err(|e| format!("{}: {e}", downloads.display()))?;
    let archive = downloads.join(&pin.file);
    let have_good_copy = archive.exists() && sha256_of(&archive)? == pin.sha256;
    if !have_good_copy {
        util::run(Command::new("curl").args(["-fsSL", "-o"]).arg(&archive).arg(&pin.url))?;
        let got = sha256_of(&archive)?;
        if got != pin.sha256 {
            let _ = std::fs::remove_file(&archive);
            return Err(format!("{}: sha256 {got} does not match the pin {}", pin.label(), pin.sha256));
        }
    }
    Ok(archive)
}

/// Unpack a verified pin into its folder with `extract`, unless every one of
/// `files` is there. Returns the path of the pin's `check_path`.
fn unpack(root: &Path, pin: &Pin, files: &[&str], extract: impl Fn(&Path) -> Result<()>) -> Result<PathBuf> {
    let dest = root.join(&pin.unpack_dir);
    std::fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    if !files.iter().all(|f| dest.join(f).exists()) {
        extract(&dest)?;
    }
    let unpacked = dest.join(&pin.check_path);
    if !unpacked.exists() {
        return Err(format!("{}: {} is missing after unpacking", pin.label(), unpacked.display()));
    }
    println!("{}: verified {} and unpacked to {}", pin.label(), pin.sha256, dest.display());
    Ok(unpacked)
}

/// `cargo xtask fetch-tools`: fetch and verify the archives of [`fetched`] and
/// Mesa's.
pub fn fetch_tools(root: &Path) -> Result<()> {
    let deps = deps::load(root)?;
    for pin in fetched(&deps) {
        fetch(root, pin)?;
    }
    mesa::fetch(root, &deps).map(|_| ())
}

/// `cargo xtask m9-host-check [--probe-display] [--probe-audio]`: build
/// the `minwine` binary (SDL is always linked, D228), run
/// `minwine doctor`, write the JSON report to [`HOST_CHECK_JSON`] and print the
/// text report. Fails when the linux-core profile is not supported.
pub fn host_check(root: &Path, args: &[String]) -> Result<()> {
    let mut flags = Vec::new();
    for a in args {
        match a.as_str() {
            "--probe-display" | "--probe-audio" => flags.push(a.as_str()),
            other => return Err(format!("m9-host-check: unknown option {other}")),
        }
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    util::run(Command::new(&cargo).current_dir(root).args(["build", "-q", "-p", "cli"]))?;
    let bin = root.join("target/debug/minwine");

    let json = Command::new(&bin)
        .args(["doctor", "--json"])
        .args(&flags)
        .output()
        .map_err(|e| format!("{}: {e}", bin.display()))?;
    let text = String::from_utf8_lossy(&json.stdout).into_owned();
    if !text.contains("\"schema\": \"minwine-doctor/1\"") {
        return Err(format!("doctor --json printed no report: {}", String::from_utf8_lossy(&json.stderr)));
    }
    util::write(&root.join(HOST_CHECK_JSON), &text)?;

    let status =
        Command::new(&bin).arg("doctor").args(&flags).status().map_err(|e| format!("{}: {e}", bin.display()))?;
    println!("report written to {HOST_CHECK_JSON}");
    if status.success() {
        Ok(())
    } else {
        Err("linux-core profile is not supported on this host (see the report above)".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `fetch` from a `file://` URL into a scratch root: an archive with no
    /// folder of its own lands in the pin's, a second fetch needs no
    /// download, and an archive with another hash is refused before it is
    /// unpacked.
    #[test]
    fn fetch_unpacks_a_verified_archive_once_and_refuses_another() {
        let root = std::env::temp_dir().join(format!("minwine-fetch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src/x64")).unwrap();
        std::fs::write(root.join("src/x64/a.dll"), "a").unwrap();
        let tar = root.join("a.tar.gz");
        util::run(Command::new("tar").arg("-czf").arg(&tar).arg("-C").arg(root.join("src")).arg(".")).unwrap();
        let pin = |sha256: String, dir: &str| Pin {
            name: "a".into(),
            version: "1".into(),
            url: format!("file://{}", tar.display()),
            sha256,
            file: "got.tar.gz".into(),
            unpack_dir: dir.into(),
            check_path: "x64/a.dll".into(),
        };
        let good = pin(sha256_of(&tar).unwrap(), "deps/a");
        assert_eq!(fetch(&root, &good).unwrap(), root.join("deps/a/x64/a.dll"));
        // Changed upstream: the good copy is kept and used; without it, the
        // new file is refused and removed.
        std::fs::write(&tar, "changed").unwrap();
        fetch(&root, &good).unwrap();
        let bad = pin("0".repeat(64), "deps/b");
        assert!(fetch(&root, &bad).unwrap_err().contains("does not match the pin"));
        assert!(!root.join("target/downloads/got.tar.gz").exists() && !root.join("deps/b").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `fetch_7z` asks the pinned CMake, here a script that makes the files it
    /// is asked for, for the named files alone; it runs again when one of them
    /// is missing, and never on an archive with another hash.
    #[test]
    fn a_7z_pin_unpacks_only_the_named_files_with_the_pinned_cmake() {
        let root = std::env::temp_dir().join(format!("minwine-fetch-7z-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src/bin")).unwrap();
        let script = "#!/bin/sh\n[ \"$1 $2 $3 $5\" = \"-E tar xf --\" ] || exit 9\nshift 5\nmkdir -p x64\n\
                      for f in \"$@\"; do echo made > \"$f\"; done\n";
        std::fs::write(root.join("src/bin/cmake"), script).unwrap();
        util::run(Command::new("chmod").arg("+x").arg(root.join("src/bin/cmake"))).unwrap();
        let tar = root.join("cmake.tar.gz");
        util::run(Command::new("tar").arg("-czf").arg(&tar).arg("-C").arg(root.join("src")).arg(".")).unwrap();
        let archive = root.join("m.7z");
        std::fs::write(&archive, "7z").unwrap();
        let pin = |from: &Path, sha256: String, dir: &str, check: &str| Pin {
            name: dir.into(),
            version: "1".into(),
            url: format!("file://{}", from.display()),
            sha256,
            file: format!("got-{}", from.file_name().unwrap().to_str().unwrap()),
            unpack_dir: dir.into(),
            check_path: check.into(),
        };
        let cmake = pin(&tar, sha256_of(&tar).unwrap(), "tools", "bin/cmake");
        let mesa = pin(&archive, sha256_of(&archive).unwrap(), "deps/m", "x64/b.dll");
        let files = ["x64/a.dll".to_string(), "x64/b.dll".to_string()];
        assert_eq!(fetch_7z(&root, &mesa, &cmake, &files).unwrap(), root.join("deps/m/x64/b.dll"));
        std::fs::remove_file(root.join("deps/m/x64/a.dll")).unwrap();
        fetch_7z(&root, &mesa, &cmake, &files).unwrap();
        assert!(root.join("deps/m/x64/a.dll").is_file());
        let bad = pin(&archive, "0".repeat(64), "deps/bad", "x64/b.dll");
        assert!(fetch_7z(&root, &bad, &cmake, &files).unwrap_err().contains("does not match the pin"));
        assert!(!root.join("deps/bad").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_sdl_patches_match_their_pins() {
        verify_sdl_patches(&util::root()).unwrap();
        for (rel, _) in SDL_PATCHES {
            let text = util::read(&util::root().join(rel)).unwrap();
            assert!(text.contains("\n--- a/") && text.contains("\n+++ b/"), "{rel}: a -p1 unified diff");
        }
    }
}
