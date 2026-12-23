//! M9 Task 02 commands: pinned tool and source fetch, and the host check.
//!
//! The pins are documented in `docs/dependencies.md`; the constants here are
//! the same values. Nothing is downloaded by a build or at application start:
//! only `cargo xtask fetch-tools` downloads, and each archive is verified
//! against its SHA-256 before it is extracted.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util::{self, Result};

/// A pinned archive: where it comes from, its hash, and where it is unpacked.
pub struct Pin {
    pub name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub file: &'static str,
    pub unpack_dir: &'static str,
    /// Path inside `unpack_dir` that must exist after extraction.
    pub check_path: &'static str,
}

/// CMake 4.4.5, the pinned build tool for SDL3 and FAudio (D225). Hash from the upstream `cmake-4.4.5-SHA-256.txt`.
pub const CMAKE: Pin = Pin {
    name: "CMake 4.4.5",
    url: "https://github.com/Kitware/CMake/releases/download/v4.4.5/cmake-4.4.5-linux-x86_64.tar.gz",
    sha256: "ed85135c5a5135b45e50423cb406dea04ca3338da0b8ef3c9ede963559680be0",
    file: "cmake-4.4.5-linux-x86_64.tar.gz",
    unpack_dir: "target/tools",
    check_path: "cmake-4.4.5-linux-x86_64/bin/cmake",
};

/// FAudio 26.11, the native XAudio2 implementation behind the PE facade
/// (D221). Source archive of the upstream tag, hashed locally.
pub const FAUDIO: Pin = Pin {
    name: "FAudio 26.11",
    url: "https://github.com/FNA-XNA/FAudio/archive/refs/tags/26.11.tar.gz",
    sha256: "8fcd197678ad1ab5c95f0901c3770d8d76c1d8b1da819f6873db599807ad7d03",
    file: "faudio-26.11.tar.gz",
    unpack_dir: "target/deps",
    check_path: "FAudio-26.11/CMakeLists.txt",
};

/// SDL 3.4.20, the pinned SDL3 release (D225). The archive of the upstream
/// tag; the `sdl3-src` crate carries the same tree (checked file for file).
pub const SDL: Pin = Pin {
    name: "SDL 3.4.20",
    url: "https://github.com/libsdl-org/SDL/archive/refs/tags/release-3.4.20.tar.gz",
    sha256: "5cb56d4223a41283f3c2baf6f1263fba171692409ae405a50417a7c8e7e28deb",
    file: "sdl-3.4.20.tar.gz",
    unpack_dir: "target/deps",
    check_path: "SDL-release-3.4.20/CMakeLists.txt",
};

/// DXVK 3.2.1, minwine's Direct3D 8 to 11 and DXGI, loaded unmodified
/// (D762). The release asset; the hash equals GitHub's published digest.
pub const DXVK: Pin = Pin {
    name: "DXVK 3.2.1",
    url: "https://github.com/doitsujin/dxvk/releases/download/v3.2.1/dxvk-3.2.1.tar.gz",
    sha256: "18798917339c189a6b310f7f72a52fb85bbffc3b2c947b7934b5d271e522405c",
    file: "dxvk-3.2.1.tar.gz",
    unpack_dir: "target/deps",
    check_path: "dxvk-3.2.1/x64/d3d11.dll",
};

/// vkd3d-proton 3.2, minwine's Direct3D 12, loaded unmodified (D765). The
/// release asset, a zstd tarball; the hash equals GitHub's published digest.
pub const VKD3D_PROTON: Pin = Pin {
    name: "vkd3d-proton 3.2",
    url: "https://github.com/HansKristian-Work/vkd3d-proton/releases/download/v3.2/vkd3d-proton-3.2.tar.zst",
    sha256: "48c7bec7ce0846d045d97998a66a9d1a34bc7643ef6dae75a3cb81e810d08d9b",
    file: "vkd3d-proton-3.2.tar.zst",
    unpack_dir: "target/deps",
    check_path: "vkd3d-proton-3.2/x64/d3d12core.dll",
};

/// DXVK-NVAPI 0.9.3, NVIDIA's NVAPI over DXVK and vkd3d-proton, loaded
/// unmodified. The release asset; the hash equals GitHub's published digest.
/// The archive has no folder of its own (`./x64/...`), so it gets one here.
pub const DXVK_NVAPI: Pin = Pin {
    name: "DXVK-NVAPI 0.9.3",
    url: "https://github.com/jp7677/dxvk-nvapi/releases/download/v0.9.3/dxvk-nvapi-v0.9.3.tar.gz",
    sha256: "284033c38e463ba31d40466d650d0c411df6f64bbf8ed3d19c9ca0cadf31dfd3",
    file: "dxvk-nvapi-v0.9.3.tar.gz",
    unpack_dir: "target/deps/dxvk-nvapi-v0.9.3",
    check_path: "x64/nvapi64.dll",
};

/// The pins fetched by `cargo xtask fetch-tools`.
pub const PINS: [&Pin; 6] = [&CMAKE, &SDL, &FAUDIO, &DXVK, &VKD3D_PROTON, &DXVK_NVAPI];

/// The SDL3 install prefix that `sdl-build` produces and `sdl3-sys` reads
/// through `PKG_CONFIG_PATH` (`.cargo/config.toml`).
pub const SDL_PREFIX: &str = "target/deps/sdl3-3.4.20";

/// The CMake options of the pinned SDL3 build (docs/dependencies.md §5): static
/// library, X11 off, Wayland on, PipeWire loaded at runtime, no other audio or
/// video backend, and no OpenGL or OpenGL ES (D1033: GDI frames go through
/// minwine's wl_shm presenter, D1031).
pub const SDL_CMAKE_OPTIONS: [&str; 25] = [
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
    "-DSDL_PIPEWIRE=ON",
    "-DSDL_PIPEWIRE_SHARED=ON",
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

/// minwine's patches to the pinned SDL source (D497), applied in this order by
/// `sdl-build`: the path under the repository and the file's SHA-256.
pub const SDL_PATCHES: [(&str, &str); 1] = [(
    "xtask/patches/sdl-3.4.20-pipewire-dont-reconnect.patch",
    "1aa61209be761c64eee00e8aadff7ece846f4071d51163e6dcd55d65eece759b",
)];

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
fn patched_sdl_source(root: &Path) -> Result<(PathBuf, bool)> {
    fetch(root, &SDL)?;
    verify_sdl_patches(root)?;
    let dir = root.join(SDL_PATCHED_DIR);
    let source = dir.join("SDL-release-3.4.20");
    let stamp_path = dir.join(SDL_PATCHED_STAMP);
    let stamp =
        std::iter::once(SDL.sha256).chain(SDL_PATCHES.iter().map(|p| p.1)).collect::<Vec<_>>().join("\n") + "\n";
    if source.join("CMakeLists.txt").is_file() && std::fs::read_to_string(&stamp_path).is_ok_and(|s| s == stamp) {
        return Ok((source, false));
    }
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let archive = root.join("target/downloads").join(SDL.file);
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
    println!("SDL 3.4.20: unpacked to {} with {} patch(es) applied", source.display(), SDL_PATCHES.len());
    Ok((source, true))
}

/// `cargo xtask sdl-build`: fetch the pinned SDL3 source, apply minwine's
/// verified patches (D497), configure, build and install it into
/// [`SDL_PREFIX`] with the pinned CMake, then check that the installed
/// `SDL3.pc` names the pinned version. Downloads only what `fetch-tools` also
/// downloads. When the patched tree is new, the old CMake build directory is
/// removed and `sdl3-sys` is cleaned, so every binary relinks the new library.
pub fn sdl_build(root: &Path) -> Result<()> {
    fetch(root, &CMAKE)?;
    let (source, fresh) = patched_sdl_source(root)?;
    let cmake = root.join(CMAKE.unpack_dir).join("cmake-4.4.5-linux-x86_64/bin/cmake");
    let build = root.join("target/deps/sdl3-build");
    if fresh && build.exists() {
        std::fs::remove_dir_all(&build).map_err(|e| format!("{}: {e}", build.display()))?;
    }
    let prefix = root.join(SDL_PREFIX);
    let prefix_arg = format!("-DCMAKE_INSTALL_PREFIX={}", prefix.display());
    // `.cargo/config.toml` sets PKG_CONFIG_LIBDIR for every process cargo starts,
    // including this one. That path is the prefix this build has not made yet, so
    // SDL's configure would see no Wayland, PipeWire or X11 modules. The SDL build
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
    if version != "3.4.20" {
        return Err(format!("{} names version {version:?}, not the pinned 3.4.20", pc.display()));
    }
    if fresh {
        // `sdl3-sys`'s build script does not watch the static library, so
        // cargo would keep linking the old one.
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        for profile in [&[][..], &["--release"][..]] {
            util::run(Command::new(&cargo).current_dir(root).args(["clean", "-p", "sdl3-sys"]).args(profile))?;
        }
    }
    println!("SDL 3.4.20 installed to {}", prefix.display());
    Ok(())
}

/// The FAudio install prefix that `faudio-build` produces (D221, D225).
pub const FAUDIO_PREFIX: &str = "target/deps/faudio-26.11";

/// The CMake options of the pinned FAudio build (docs/dependencies.md §5): a
/// static library linked against the pinned static SDL3, and no tests or tools.
pub const FAUDIO_CMAKE_OPTIONS: [&str; 6] = [
    "-DBUILD_SHARED_LIBS=OFF",
    "-DBUILD_SDL3=ON",
    "-DBUILD_TESTS=OFF",
    "-DBUILD_UTILS=OFF",
    "-DFAUDIO_INSTALL=ON",
    "-DCMAKE_BUILD_TYPE=Release",
];

/// FAudio's CMake build directory (`faudio-build`), whose objects the core
/// archive is made from.
pub const FAUDIO_BUILD: &str = "target/deps/faudio-build";

/// Where FAudio's CMake writes the static library's objects, under [`FAUDIO_BUILD`].
pub const FAUDIO_OBJECT_DIR: &str = "CMakeFiles/FAudio-static.dir/src";

/// The archive minwine links (D550 item 3), under `FAUDIO_PREFIX/lib`.
pub const FAUDIO_CORE_LIB: &str = "libFAudio-core.a";

/// The 14 core sources of FAudio 26.11 whose objects make [`FAUDIO_CORE_LIB`]
/// (D550 item 3), in the archive's member order. Left out: the four platform
/// files, `FACT.c`, `FACT3D.c`, `FACT_internal.c` and `XNA_Song.c`.
pub const FAUDIO_CORE_SOURCES: [&str; 14] = [
    "F3DAudio.c",
    "FAPOBase.c",
    "FAPOFX.c",
    "FAPOFX_echo.c",
    "FAPOFX_eq.c",
    "FAPOFX_masteringlimiter.c",
    "FAPOFX_reverb.c",
    "FAudio.c",
    "FAudioFX_collector.c",
    "FAudioFX_reverb.c",
    "FAudioFX_volumemeter.c",
    "FAudio_internal.c",
    "FAudio_internal_simd.c",
    "FAudio_operationset.c",
];

/// The value of `key` in a CMake cache (`KEY:TYPE=value`).
pub fn cmake_cache_value(build: &Path, key: &str) -> Result<String> {
    let cache = build.join("CMakeCache.txt");
    util::read(&cache)?
        .lines()
        .find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix(':')).and_then(|r| r.split_once('=')))
        .map(|(_, v)| v.to_string())
        .ok_or_else(|| format!("{}: no {key}", cache.display()))
}

/// Make [`FAUDIO_CORE_LIB`] from the CMake build's objects of
/// [`FAUDIO_CORE_SOURCES`] (D550 item 3), with the archiver FAudio's own
/// build used (`CMAKE_AR` of its cache) in deterministic mode (`D`: zero
/// timestamps, owners and modes), so the same objects give the same bytes.
fn faudio_core_archive(build: &Path, lib: &Path) -> Result<PathBuf> {
    let ar = cmake_cache_value(build, "CMAKE_AR")?;
    let out = lib.join(FAUDIO_CORE_LIB);
    if out.exists() {
        std::fs::remove_file(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    let objects: Vec<PathBuf> =
        FAUDIO_CORE_SOURCES.iter().map(|s| build.join(FAUDIO_OBJECT_DIR).join(format!("{s}.o"))).collect();
    if let Some(missing) = objects.iter().find(|o| !o.is_file()) {
        return Err(format!("{} is missing: FAudio's CMake build did not make it", missing.display()));
    }
    util::run(Command::new(&ar).arg("rcsD").arg(&out).args(&objects))?;
    println!("{} made from {} objects with {ar} rcsD", out.display(), objects.len());
    Ok(out)
}

/// `cargo xtask faudio-build`: build and install the pinned FAudio 26.11 against
/// the pinned SDL3 prefix, then make [`FAUDIO_CORE_LIB`] from its 14 core
/// objects (D550 item 3). It needs `sdl-build` first, so the SDL3 config that
/// FAudio's `find_package(SDL3)` reads is the pinned one.
pub fn faudio_build(root: &Path) -> Result<()> {
    let sdl_config = root.join(SDL_PREFIX).join("lib/cmake/SDL3/SDL3Config.cmake");
    if !sdl_config.is_file() {
        return Err(format!("{} is missing: run `cargo xtask sdl-build` first", sdl_config.display()));
    }
    let cmakelists = fetch(root, &CMAKE).and_then(|_| fetch(root, &FAUDIO))?;
    let source = cmakelists.parent().ok_or("FAudio CMakeLists.txt has no parent directory")?.to_path_buf();
    let cmake = root.join(CMAKE.unpack_dir).join("cmake-4.4.5-linux-x86_64/bin/cmake");
    let build = root.join(FAUDIO_BUILD);
    let prefix = root.join(FAUDIO_PREFIX);
    let prefix_arg = format!("-DCMAKE_INSTALL_PREFIX={}", prefix.display());
    let sdl_arg = format!("-DCMAKE_PREFIX_PATH={}", root.join(SDL_PREFIX).display());
    // As in `sdl_build`, `.cargo/config.toml`'s PKG_CONFIG_LIBDIR is removed: FAudio
    // finds SDL3 through its CMake package, not pkg-config.
    util::run(
        Command::new(&cmake)
            .env_remove("PKG_CONFIG_LIBDIR")
            .arg("-S")
            .arg(&source)
            .arg("-B")
            .arg(&build)
            .args(["-G", "Ninja"])
            .arg(&prefix_arg)
            .arg(&sdl_arg)
            .args(FAUDIO_CMAKE_OPTIONS),
    )?;
    util::run(Command::new(&cmake).env_remove("PKG_CONFIG_LIBDIR").arg("--build").arg(&build))?;
    util::run(Command::new(&cmake).env_remove("PKG_CONFIG_LIBDIR").arg("--install").arg(&build))?;
    let lib = prefix.join("lib");
    let installed = std::fs::read_dir(&lib)
        .map(|d| d.filter_map(|e| e.ok()).any(|e| e.file_name().to_string_lossy().starts_with("libFAudio.a")))
        .unwrap_or(false);
    if !installed {
        return Err(format!("no libFAudio.a under {}", lib.display()));
    }
    faudio_core_archive(&build, &lib)?;
    println!("FAudio 26.11 installed to {}", prefix.display());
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

/// Download (if needed), verify and unpack one pin. A file already present
/// with the right hash is reused without a download.
pub fn fetch(root: &Path, pin: &Pin) -> Result<PathBuf> {
    let downloads = root.join("target/downloads");
    std::fs::create_dir_all(&downloads).map_err(|e| format!("{}: {e}", downloads.display()))?;
    let archive = downloads.join(pin.file);
    let have_good_copy = archive.exists() && sha256_of(&archive)? == pin.sha256;
    if !have_good_copy {
        util::run(Command::new("curl").args(["-fsSL", "-o"]).arg(&archive).arg(pin.url))?;
        let got = sha256_of(&archive)?;
        if got != pin.sha256 {
            let _ = std::fs::remove_file(&archive);
            return Err(format!("{}: sha256 {got} does not match the pin {}", pin.name, pin.sha256));
        }
    }
    let dest = root.join(pin.unpack_dir);
    std::fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    if !dest.join(pin.check_path).exists() {
        // gzip, or zstd for vkd3d-proton's release (D765), which needs `zstd`.
        let mode = if pin.file.ends_with(".tar.zst") { "--zstd" } else { "-z" };
        util::run(Command::new("tar").arg(mode).arg("-xf").arg(&archive).arg("-C").arg(&dest))?;
    }
    let unpacked = dest.join(pin.check_path);
    if !unpacked.exists() {
        return Err(format!("{}: {} is missing after unpacking", pin.name, unpacked.display()));
    }
    println!("{}: verified {} and unpacked to {}", pin.name, pin.sha256, dest.display());
    Ok(unpacked)
}

/// `cargo xtask fetch-tools`: fetch and verify every pinned archive.
pub fn fetch_tools(root: &Path) -> Result<()> {
    for pin in PINS {
        fetch(root, pin)?;
    }
    Ok(())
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
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let pin = |sha256: String, dir: &'static str| Pin {
            name: "a",
            url: leak(format!("file://{}", tar.display())),
            sha256: leak(sha256),
            file: "got.tar.gz",
            unpack_dir: dir,
            check_path: "x64/a.dll",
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

    #[test]
    fn the_sdl_patches_match_their_pins() {
        verify_sdl_patches(&util::root()).unwrap();
        for (rel, _) in SDL_PATCHES {
            let text = util::read(&util::root().join(rel)).unwrap();
            assert!(text.contains("\n--- a/") && text.contains("\n+++ b/"), "{rel}: a -p1 unified diff");
        }
    }
}
