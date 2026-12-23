//! FAudio's provenance check and its upstream test program (M9 Task 34,
//! D550 item 3, D552 items 3 and 5, D553).
//!
//! `cargo xtask faudio-check` checks what minwine links and ships of FAudio:
//! the core archive `faudio-build` made holds exactly the objects of D550's
//! 14 sources, each byte-identical to the object FAudio's own CMake compiled
//! (and to the member of FAudio's own `libFAudio.a`), each compiled from the
//! pinned, unmodified tree (every FAudio file the compiler read equals its copy
//! in the pinned archive, whose SHA-256 is checked), with upstream's compile
//! definitions; no member or defined symbol is an XAudio2 wrapper; every
//! symbol the archive needs comes from the pinned SDL3, libc or minwine's
//! platform layer, and the platform functions `crates/sys` provides are
//! exactly the ones the archive references; the vendored licence equals the
//! archive's; and the guest `system32` ships no XAudio2-family DLL but our
//! own `xaudio2_9.dll`.
//!
//! `cargo xtask faudio-tests` builds FAudio's `tests/xaudio2.c` with the same
//! pinned sources, unmodified, in a build directory of its own, as upstream
//! builds it (FAudio's SDL3 platform), and runs it on SDL's dummy audio
//! driver: evidence about the native library, never about minwine, and
//! never near an audio device.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::deps::{self, Pin};
use crate::m9::{self, FAUDIO_BUILD, FAUDIO_CMAKE_OPTIONS, FAUDIO_CORE_LIB, FAUDIO_CORE_SOURCES, FAUDIO_OBJECT_DIR};
use crate::util::{self, Result};

/// FAudio's licence, vendored byte-identical beside the gamepad database's.
pub const LICENSE_COPY: &str = "crates/sys/data/FAudio-LICENSE.txt";

/// The platform layer's source: its `#[no_mangle]` `FAudio_*` functions are
/// the ones the core archive may leave undefined (D550 item 4).
const PLATFORM_SOURCE: &str = "crates/sys/src/faudio/platform.rs";

/// The compile definitions FAudio's CMake gives every object in this
/// configuration (`BUILD_SDL3=ON`, Release).
const UPSTREAM_DEFINES: &str = "-DFAUDIO_DISABLE_DEBUGCONFIGURATION -DFAUDIO_SDL3_PLATFORM";

/// Undefined symbols of the archive that libc (or the static linker itself)
/// provides.
const LIBC_SYMBOLS: [&str; 5] = ["memcpy", "memmove", "memset", "__stack_chk_fail", "_GLOBAL_OFFSET_TABLE_"];

/// The build directory of the upstream test program (D552 item 3 (a), D553).
const TESTS_BUILD: &str = "target/deps/faudio-tests-build";

/// The test program's link flag (see [`run_tests`]).
const TESTS_LINK_FLAGS: &str = "-DCMAKE_EXE_LINKER_FLAGS=-Wl,--allow-multiple-definition";

/// Where `faudio-tests` writes the program's output.
pub const TESTS_LOG: &str = "target/m9/task-34/logs/faudio-tests.log";

/// The guest DLLs XAudio2's family has had: none of them is shipped but
/// our own `xaudio2_9.dll`.
const XAUDIO_FAMILY: [&str; 5] = ["xaudio2", "x3daudio", "xapofx", "xactengine", "faudio"];

/// Run a command and capture stdout as bytes.
fn bytes(cmd: &mut Command) -> Result<Vec<u8>> {
    let desc = format!("{cmd:?}");
    let out = cmd.output().map_err(|e| format!("{desc}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{desc}: {}\n{}", out.status, String::from_utf8_lossy(&out.stderr)));
    }
    Ok(out.stdout)
}

/// The names `nm` prints for an archive: `(defined, undefined)` external symbols.
fn symbols(archive: &Path) -> Result<(BTreeSet<String>, BTreeSet<String>)> {
    let names = |args: &[&str]| -> Result<BTreeSet<String>> {
        let text = util::output(Command::new("nm").args(args).arg(archive))?;
        Ok(text
            .lines()
            .filter(|l| !l.is_empty() && !l.ends_with(':'))
            .filter_map(|l| l.split_whitespace().last().map(str::to_string))
            .collect())
    };
    let defined = names(&["-g", "--defined-only"])?;
    let undefined = names(&["-u"])?;
    Ok((defined, undefined))
}

/// The `FAudio_*` functions `crates/sys`'s platform layer defines.
fn platform_functions(root: &Path) -> Result<BTreeSet<String>> {
    let text = util::read(&root.join(PLATFORM_SOURCE))?;
    let mut out = BTreeSet::new();
    let mut lines = text.lines().map(str::trim).peekable();
    while let Some(l) = lines.next() {
        if l != "#[unsafe(no_mangle)]" {
            continue;
        }
        let Some(next) = lines.peek() else { break };
        if let Some(rest) = next.split("extern \"C\" fn ").nth(1) {
            let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            out.insert(name);
        }
    }
    Ok(out)
}

/// A file of the pinned FAudio archive (`FAudio-<version>/<rel>`), which is
/// at `archive`.
fn archive_file(archive: &Path, pin: &Pin, rel: &str) -> Result<Vec<u8>> {
    bytes(Command::new("tar").arg("-xzOf").arg(archive).arg(pin.source_dir().join(rel)))
}

/// Is `name` (a file name or a symbol) one of XAudio2's own or a Wine
/// wrapper's?
fn xaudio_wrapper_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name.starts_with("XAudio2")
        || name.starts_with("X3DAudio")
        || name.starts_with("CreateAudio")
        || name == "CreateFX"
        || name.starts_with("Dll")
        || lower.contains("wine")
        || lower.contains("xaudio2_")
        || lower.contains("xaudio_")
}

/// `p` with its symbolic links resolved (`p` itself when it does not
/// exist): a worktree whose `target/deps` links to another checkout's holds
/// a build that recorded that checkout's paths.
fn real(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

/// `cargo xtask faudio-check` (D552 item 5): the errors, after printing what
/// was checked.
pub fn check(root: &Path) -> Result<Vec<String>> {
    let mut errs = Vec::new();
    let deps = deps::load(root)?;
    let faudio = &deps.faudio.archive;
    let build = root.join(FAUDIO_BUILD);
    let tree = real(&faudio.source(root));
    let sdl_prefix = real(&root.join(&deps.sdl3.prefix));
    let core = root.join(&deps.faudio.prefix).join("lib").join(FAUDIO_CORE_LIB);
    let upstream = build.join("libFAudio.a");
    let sdl = root.join(&deps.sdl3.prefix).join("lib/libSDL3.a");
    let archive = root.join("target/downloads").join(&faudio.file);
    for p in [&core, &upstream, &sdl, &archive] {
        if !p.is_file() {
            return Err(format!(
                "{} is missing: run `cargo xtask sdl-build` and `cargo xtask faudio-build`",
                p.display()
            ));
        }
    }
    let got = m9::sha256_of(&archive)?;
    if got != faudio.sha256 {
        return Err(format!("{}: sha256 {got} is not the pin {}", archive.display(), faudio.sha256));
    }

    // Members: exactly the 14 core objects, in order.
    let want: Vec<String> = FAUDIO_CORE_SOURCES.iter().map(|s| format!("{s}.o")).collect();
    let members: Vec<String> =
        util::output(Command::new("ar").arg("t").arg(&core))?.lines().map(str::to_string).collect();
    if members != want {
        errs.push(format!("{FAUDIO_CORE_LIB} holds {members:?}, not D550's 14 objects {want:?}"));
    }
    for m in members.iter().filter(|m| xaudio_wrapper_name(m)) {
        errs.push(format!("{FAUDIO_CORE_LIB} has a member named like an XAudio2 wrapper: {m}"));
    }
    let upstream_members: BTreeSet<String> =
        util::output(Command::new("ar").arg("t").arg(&upstream))?.lines().map(str::to_string).collect();

    // Each member: the CMake object, FAudio's own archive member, the pinned
    // sources and upstream's definitions.
    let ninja = util::read(&build.join("build.ninja"))?;
    let mut faudio_files: BTreeSet<String> = BTreeSet::new();
    for (src, member) in FAUDIO_CORE_SOURCES.iter().zip(&want) {
        let ours = bytes(Command::new("ar").arg("p").arg(&core).arg(member))?;
        let object = build.join(FAUDIO_OBJECT_DIR).join(member);
        let cmake = std::fs::read(&object).map_err(|e| format!("{}: {e}", object.display()))?;
        if ours != cmake {
            errs.push(format!("{member}: differs from FAudio's CMake object {}", object.display()));
        }
        if !upstream_members.contains(member) {
            errs.push(format!("{member}: not a member of FAudio's own libFAudio.a"));
        } else if bytes(Command::new("ar").arg("p").arg(&upstream).arg(member))? != ours {
            errs.push(format!("{member}: differs from the member of FAudio's own libFAudio.a"));
        }
        // The build edge: the pinned source and upstream's definitions.
        let target = format!("{FAUDIO_OBJECT_DIR}/{member}");
        let source = tree.join("src").join(src);
        let edge = ninja.split("\nbuild ").find(|e| e.starts_with(&format!("{target}:")));
        match edge {
            None => errs.push(format!("{member}: no build edge in {}", build.join("build.ninja").display())),
            Some(e) => {
                let head = e.lines().next().unwrap_or("");
                if !head.split_whitespace().any(|w| real(Path::new(w)) == source) {
                    errs.push(format!("{member}: not compiled from {}", source.display()));
                }
                let defines = e.lines().find_map(|l| l.trim().strip_prefix("DEFINES = ")).unwrap_or("");
                if defines != UPSTREAM_DEFINES {
                    errs.push(format!("{member}: compiled with {defines:?}, not upstream's {UPSTREAM_DEFINES:?}"));
                }
            }
        }
        // Every file the compiler read: FAudio's (checked against the pinned
        // archive below), the pinned SDL3's headers, or the system's.
        let deps = util::output(Command::new("ninja").arg("-C").arg(&build).args(["-t", "deps"]).arg(&target))?;
        if !deps.lines().next().is_some_and(|l| l.contains("(VALID)")) {
            errs.push(format!(
                "{member}: ninja's dependency record is not valid: {}",
                deps.lines().next().unwrap_or("")
            ));
        }
        let mut first = true;
        for dep in deps.lines().skip(1).map(str::trim).filter(|l| !l.is_empty()) {
            let p = real(Path::new(dep));
            if first && p != source {
                errs.push(format!("{member}: its first input is {dep}, not {}", source.display()));
            }
            first = false;
            if let Ok(rel) = p.strip_prefix(&tree) {
                faudio_files.insert(rel.to_string_lossy().into_owned());
            } else if !(p.starts_with(&sdl_prefix) || p.starts_with("/usr/")) {
                errs.push(format!("{member}: read {dep}, outside FAudio's tree, the SDL3 prefix and /usr"));
            }
        }
    }
    for rel in &faudio_files {
        let local = tree.join(rel);
        let here = std::fs::read(&local).map_err(|e| format!("{}: {e}", local.display()))?;
        if archive_file(&archive, faudio, rel)? != here {
            errs.push(format!("{}: differs from the pinned archive's copy", local.display()));
        }
        if rel.contains("stb") || rel.contains("qoa") {
            errs.push(format!("{rel}: the core includes a third-party decoder (record it in docs/dependencies.md)"));
        }
    }

    // Symbols.
    let (defined, undefined) = symbols(&core)?;
    for s in defined.iter().filter(|s| xaudio_wrapper_name(s)) {
        errs.push(format!("{FAUDIO_CORE_LIB} defines {s}, an XAudio2 or wrapper name"));
    }
    let (sdl_defined, _) = symbols(&sdl)?;
    let provided = platform_functions(root)?;
    let mut sources: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut referenced_platform = BTreeSet::new();
    for s in undefined.difference(&defined) {
        let from = if s.starts_with("FAudio_") {
            referenced_platform.insert(s.clone());
            "minwine's platform layer (crates/sys)"
        } else if sdl_defined.contains(s) {
            "SDL3 (the pinned libSDL3.a)"
        } else if LIBC_SYMBOLS.contains(&s.as_str()) {
            "libc / the linker"
        } else {
            errs.push(format!("{FAUDIO_CORE_LIB} needs {s}, which is not SDL3's, libc's or the platform layer's"));
            "unknown"
        };
        sources.entry(from).or_default().push(s);
    }
    if referenced_platform != provided {
        let missing: Vec<_> = referenced_platform.difference(&provided).collect();
        let extra: Vec<_> = provided.difference(&referenced_platform).collect();
        errs.push(format!(
            "{PLATFORM_SOURCE} must define exactly the platform functions the archive references \
             (D550 item 4): missing {missing:?}, not referenced {extra:?}"
        ));
    }

    // The licence.
    let vendored = std::fs::read(root.join(LICENSE_COPY)).map_err(|e| format!("{LICENSE_COPY}: {e}"))?;
    if vendored != archive_file(&archive, faudio, "LICENSE")? {
        errs.push(format!("{LICENSE_COPY} differs from the pinned archive's LICENSE"));
    }

    // What the guest system32 ships, and which guest DLL sources exist.
    let ours_xaudio = root.join("guest-dlls/xaudio2_9/Cargo.toml").is_file();
    let mut shipped = Vec::new();
    let mut absent = Vec::new();
    let sys32 = root.join("target/guest/system32");
    if let Ok(rd) = std::fs::read_dir(&sys32) {
        let mut names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        for n in names {
            let lower = n.to_ascii_lowercase();
            if !XAUDIO_FAMILY.iter().any(|f| lower.starts_with(f)) {
                continue;
            }
            if lower == "xaudio2_9.dll" && ours_xaudio {
                // Ours: byte for byte a build of guest-dlls/xaudio2_9 (the
                // debug or release output `cargo xtask guest-dlls` copied).
                let bytes = std::fs::read(sys32.join(&n)).map_err(|e| format!("{n}: {e}"))?;
                let built = ["debug", "release"].iter().any(|p| {
                    std::fs::read(root.join("guest-dlls/target/x86_64-pc-windows-gnu").join(p).join("xaudio2_9.dll"))
                        .is_ok_and(|b| b == bytes)
                });
                if built {
                    shipped.push(n);
                } else {
                    errs.push(format!(
                        "{}: xaudio2_9.dll is not the build output of guest-dlls/xaudio2_9 (rebuild with `cargo xtask guest-dlls`)",
                        sys32.display()
                    ));
                }
            } else if lower == "xaudio2_9.dll" {
                errs.push(format!("{}: xaudio2_9.dll is not built from guest-dlls/xaudio2_9", sys32.display()));
            } else if let Some(name) = loader::thunks::absent_dlls().find(|a| a.eq_ignore_ascii_case(&n)) {
                // D898: a D735 absent DLL is ours too, an image with no
                // exports, accepted only byte for byte as `guest-dlls` writes it.
                let bytes = std::fs::read(sys32.join(&n)).map_err(|e| format!("{n}: {e}"))?;
                if bytes == pe::absent_dll_image(name) {
                    absent.push(n);
                } else {
                    errs.push(format!(
                        "{}: {n} is listed in docs/absent-dlls.txt but is not the absent image (D735, D898)",
                        sys32.display()
                    ));
                }
            } else {
                errs.push(format!(
                    "{}: ships {n}, an XAudio2-family DLL that is not ours (D549, D552)",
                    sys32.display()
                ));
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(root.join("guest-dlls")) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if XAUDIO_FAMILY.iter().any(|f| n.starts_with(f)) && n != "xaudio2_9" {
                errs.push(format!("guest-dlls/{n}: only xaudio2_9 is an XAudio2 DLL of minwine (D549)"));
            }
        }
    }

    println!("{FAUDIO_CORE_LIB}: {} members, each the CMake object of the pinned source:", members.len());
    for m in &members {
        println!("  {m}");
    }
    println!("FAudio files the compiler read ({}), each equal to the pinned archive's:", faudio_files.len());
    for f in &faudio_files {
        println!("  {f}");
    }
    println!("undefined symbols of {FAUDIO_CORE_LIB} by source:");
    for (from, names) in &sources {
        println!("  {from}: {}", names.join(" "));
    }
    println!("platform functions in {PLATFORM_SOURCE}: {}", provided.iter().cloned().collect::<Vec<_>>().join(" "));
    println!("defined symbols: {}, none an XAudio2 or wrapper name", defined.len());
    println!("{LICENSE_COPY}: equal to the pinned archive's LICENSE");
    if shipped.is_empty() {
        println!("{}: no XAudio2-family DLL (xaudio2_9.dll not built yet)", sys32.display());
    } else {
        println!("{}: ships {} (ours, guest-dlls/xaudio2_9)", sys32.display(), shipped.join(" "));
    }
    if !absent.is_empty() {
        println!("{}: absent DLLs (D735, D898, no exports): {}", sys32.display(), absent.join(" "));
    }
    Ok(errs)
}

/// `cargo xtask faudio-tests` (D552 item 3 (a), D553): build FAudio's own
/// `tests/xaudio2.c` from the pinned sources with FAudio's SDL3 platform in
/// [`TESTS_BUILD`], run it on SDL's dummy audio driver under `timeout`, and
/// write its output to [`TESTS_LOG`].
pub fn run_tests(root: &Path) -> Result<()> {
    let deps = deps::load(root)?;
    let faudio = &deps.faudio.archive;
    let sdl_prefix = root.join(&deps.sdl3.prefix);
    let sdl_config = sdl_prefix.join("lib/cmake/SDL3/SDL3Config.cmake");
    if !sdl_config.is_file() {
        return Err(format!("{} is missing: run `cargo xtask sdl-build` first", sdl_config.display()));
    }
    let cmake = m9::fetch(root, &deps.cmake.archive)?;
    let cmakelists = m9::fetch(root, faudio)?;
    let source = cmakelists.parent().ok_or("FAudio CMakeLists.txt has no parent directory")?.to_path_buf();
    let build = root.join(TESTS_BUILD);
    // The same options as `faudio-build`, with the tests on and nothing
    // installed. `tests/xaudio2.c` defines `DATAFORMAT_SUBTYPE_PCM`, which
    // `FAudio.c` defines too: upstream's default shared library lets the
    // program's copy interpose (one definition, the program's), but a static
    // link refuses the duplicate, and a shared FAudio cannot take the pinned
    // static SDL3 (not PIC). `--allow-multiple-definition` gives the static
    // link the shared build's outcome (the first definition, the program's;
    // both are the same GUID) without touching a source file (D553).
    let mut options: Vec<&str> = FAUDIO_CMAKE_OPTIONS
        .iter()
        .map(|o| match *o {
            "-DBUILD_TESTS=OFF" => "-DBUILD_TESTS=ON",
            "-DFAUDIO_INSTALL=ON" => "-DFAUDIO_INSTALL=OFF",
            other => other,
        })
        .collect();
    options.push(TESTS_LINK_FLAGS);
    util::run(
        Command::new(&cmake)
            .env_remove("PKG_CONFIG_LIBDIR")
            .arg("-S")
            .arg(&source)
            .arg("-B")
            .arg(&build)
            .args(["-G", "Ninja"])
            .arg(format!("-DCMAKE_PREFIX_PATH={}", sdl_prefix.display()))
            .args(&options),
    )?;
    util::run(
        Command::new(&cmake)
            .env_remove("PKG_CONFIG_LIBDIR")
            .arg("--build")
            .arg(&build)
            .args(["--target", "faudio_tests"]),
    )?;
    let exe: PathBuf = build.join("faudio_tests");
    // SDL's dummy driver: no device, no sound server. The program's streaming
    // tests wait on the dummy device's real-time clock.
    let out = Command::new("timeout")
        .args(["--kill-after=10s", "300s"])
        .arg(&exe)
        .env("SDL_AUDIO_DRIVER", "dummy")
        .current_dir(&build)
        .output()
        .map_err(|e| format!("{}: {e}", exe.display()))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let log = format!(
        "# {} tests/xaudio2.c, unmodified, built with FAudio's SDL3 platform in {TESTS_BUILD}\n\
         # options: {}\n# run: SDL_AUDIO_DRIVER=dummy timeout 300s faudio_tests\n# exit: {:?}\n\
         ## stdout\n{stdout}## stderr\n{stderr}",
        faudio.label(),
        options.join(" "),
        out.status.code()
    );
    util::write(&root.join(TESTS_LOG), &log)?;
    let summary = stdout.lines().rev().find(|l| l.starts_with("Finished with")).unwrap_or("(no summary line)");
    println!("faudio_tests: {summary} ({}); output in {TESTS_LOG}", out.status);
    if out.status.success() { Ok(()) } else { Err(format!("faudio_tests failed: {summary}")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapper_names_are_recognised() {
        for n in ["XAudio2Create", "X3DAudioInitialize", "CreateAudioReverb", "CreateFX", "DllGetClassObject"] {
            assert!(xaudio_wrapper_name(n), "{n}");
        }
        for n in ["xaudio2_8.c.o", "wine_xaudio.o"] {
            assert!(xaudio_wrapper_name(n), "{n}");
        }
        for n in ["FAudioCreate", "FAPOFX_CreateFX", "F3DAudioInitialize8", "FAudio.c.o", "FAudioCreateReverb9"] {
            assert!(!xaudio_wrapper_name(n), "{n}");
        }
    }

    #[test]
    fn the_platform_layer_is_parsed() {
        let names = platform_functions(&util::root()).unwrap();
        assert!(names.contains("FAudio_PlatformInit"), "{names:?}");
        assert!(names.iter().all(|n| n.starts_with("FAudio_")), "{names:?}");
    }
}
