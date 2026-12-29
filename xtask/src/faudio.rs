//! FAudio in our `xaudio2_9.dll` (D1601): its build for the program's side,
//! its provenance check and its upstream test program (D552 items 3 and 5,
//! D553).
//!
//! [`build`] compiles FAudio's 14 core sources and its WMA decoder's source for
//! Media Foundation (D1602), unmodified, from the pinned archive with llvm-mingw's clang, once for each width, into the static
//! library that `guest-dlls/xaudio2_9/build.rs` links. `cargo xtask
//! guest-dlls` runs it first; it does nothing while the archive, the compiler
//! and the options stay the same.
//!
//! `cargo xtask faudio-check` checks what minwine links and ships of FAudio:
//! each library is the one [`build`] made, of exactly the objects of those
//! sources; every FAudio file the compiler read equals its copy in the pinned
//! archive, whose SHA-256 is checked; no member or defined symbol is an XAudio2
//! wrapper; every symbol the library needs comes from FAudio's platform layer,
//! which our DLL has, or from the short lists of C and Windows names, and the DLL has
//! exactly the platform functions that FAudio asks for; the vendored licence
//! equals the archive's; and the guest `system32` ships no XAudio2-family DLL
//! but our own `xaudio2_9.dll`.
//!
//! `cargo xtask faudio-tests` builds FAudio's `tests/xaudio2.c` with the same
//! pinned sources, unmodified, in a build directory of its own, as upstream
//! builds it (FAudio's SDL3 platform), and runs it on SDL's dummy audio
//! driver: evidence about the native library, never about minwine, and
//! never near an audio device.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::deps::{self, Pin};
use crate::m9;
use crate::util::{self, Result};

/// FAudio's licence, vendored byte-identical beside the DLL that has its code.
pub const LICENSE_COPY: &str = "guest-dlls/xaudio2_9/FAudio-LICENSE.txt";

/// Our side of FAudio's platform layer: the `FAudio_*` names of its
/// `own_entry!` are the ones the library may leave undefined (D1601).
const PLATFORM_SOURCE: &str = "guest-dlls/xaudio2_9/src/faudio/imports.rs";

/// The 14 core sources of FAudio 26.11 (D550 item 3) and the WMA decoder that
/// calls Media Foundation (D1602), in the library's member order. Left out: the
/// other platform files, `FACT.c`, `FACT3D.c`, `FACT_internal.c` and
/// `XNA_Song.c`.
const SOURCES: [&str; 15] = [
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
    "FAudio_platform_win32_wmadec.c",
];

/// The static library [`build`] makes, in a folder named after the target.
pub const LIB: &str = "libminwine_faudio.a";
/// What the library was made from, beside it.
const STAMP: &str = "build.txt";

/// One of the two widths of the guest DLLs.
struct Target {
    /// rustc's name, which `build.rs` looks for.
    triple: &'static str,
    clang: &'static str,
    /// What this width needs besides [`FLAGS`].
    flags: &'static [&'static str],
}

/// On i686 the SSE2 code needs its option and an aligned stack, which a
/// 32-bit program does not promise; the scalar code computes in SSE registers
/// too, so that both widths give the same samples.
const TARGETS: [Target; 2] = [
    Target { triple: "x86_64-pc-windows-gnu", clang: "x86_64-w64-mingw32-clang", flags: &[] },
    Target {
        triple: "i686-pc-windows-gnu",
        clang: "i686-w64-mingw32-clang",
        flags: &["-msse2", "-mfpmath=sse", "-mstackrealign"],
    },
];

/// `FAUDIO_WIN32_PLATFORM` chooses the C runtime's functions over SDL's; the
/// platform file of that name is not built. `HAVE_WMADEC` is xWMA. Every
/// function has a section of
/// its own, so the linker leaves out what the DLL does not reach.
const FLAGS: [&str; 8] = [
    "-O3",
    "-DNDEBUG",
    "-DFAUDIO_WIN32_PLATFORM",
    "-DFAUDIO_DISABLE_DEBUGCONFIGURATION",
    "-DHAVE_WMADEC",
    "-ffunction-sections",
    "-fdata-sections",
    "-I../include",
];

/// The functions FAudio takes from the C runtime and the compiler: the memory
/// ones are the DLL's own, the mathematics is our ucrtbase's, and `__udivdi3`
/// (i686) rustc's.
const C_SYMBOLS: [&str; 18] = [
    "__udivdi3",
    "acosf",
    "atan2f",
    "calloc",
    "ceil",
    "cosf",
    "free",
    "log10",
    "malloc",
    "memcpy",
    "memmove",
    "memset",
    "pow",
    "realloc",
    "sinf",
    "sqrtf",
    "tan",
    "_fltused",
];

/// What the WMA decoder takes from Windows: [`PLATFORM_SOURCE`] has Media
/// Foundation's functions and the identifiers, and the import library of our
/// kernelbase the loader's two. On i686 a function's name ends with its
/// arguments' bytes, which [`symbols`] leaves on.
const WINDOWS_SYMBOLS: [&str; 20] = [
    "IID_IClassFactory",
    "IID_IMFTransform",
    "MFAudioFormat_Float",
    "MFAudioFormat_WMAudioV8",
    "MFAudioFormat_WMAudioV9",
    "MFAudioFormat_WMAudio_Lossless",
    "MFCreateMediaType",
    "MFCreateMemoryBuffer",
    "MFCreateSample",
    "MFMediaType_Audio",
    "MF_MT_AUDIO_AVG_BYTES_PER_SECOND",
    "MF_MT_AUDIO_BITS_PER_SAMPLE",
    "MF_MT_AUDIO_BLOCK_ALIGNMENT",
    "MF_MT_AUDIO_NUM_CHANNELS",
    "MF_MT_AUDIO_SAMPLES_PER_SECOND",
    "MF_MT_MAJOR_TYPE",
    "MF_MT_SUBTYPE",
    "MF_MT_USER_DATA",
    "__imp_GetProcAddress",
    "__imp_LoadLibraryW",
];

/// Is the undefined symbol `s` one of [`WINDOWS_SYMBOLS`]?
fn windows_symbol(s: &str) -> bool {
    // i686's `__imp__LoadLibraryW@4`: the C name's own underscore, which
    // `symbols` takes from the start, is inside.
    let name = s.split_once('@').map_or(s, |(name, _)| name);
    let name = name.strip_prefix("_imp__").map_or_else(|| name.to_string(), |n| format!("__imp_{n}"));
    WINDOWS_SYMBOLS.contains(&name.as_str())
}

/// The CMake options of the upstream tests' build: static, against the pinned
/// static SDL3.
const TESTS_OPTIONS: [&str; 7] = [
    "-DBUILD_SHARED_LIBS=OFF",
    "-DBUILD_SDL3=ON",
    "-DBUILD_TESTS=ON",
    "-DBUILD_UTILS=OFF",
    "-DFAUDIO_INSTALL=OFF",
    "-DCMAKE_BUILD_TYPE=Release",
    TESTS_LINK_FLAGS,
];

/// The build directory of the upstream test program (D552 item 3 (a), D553).
const TESTS_BUILD: &str = "target/deps/faudio-tests-build";

/// The test program's link flag (see [`run_tests`]).
const TESTS_LINK_FLAGS: &str = "-DCMAKE_EXE_LINKER_FLAGS=-Wl,--allow-multiple-definition";

/// Where `faudio-tests` writes the program's output.
pub const TESTS_LOG: &str = "target/m9/task-34/logs/faudio-tests.log";

/// The guest DLLs XAudio2's family has had: none of them is shipped but
/// our own `xaudio2_9.dll`.
const XAUDIO_FAMILY: [&str; 5] = ["xaudio2", "x3daudio", "xapofx", "xactengine", "faudio"];

// ------------------------------------------------------------ the build

/// The options every object of `target` is compiled with.
fn flags(target: &Target) -> Vec<&'static str> {
    FLAGS.iter().chain(target.flags).copied().collect()
}

/// What the library of `target` is made from: the same text, the same bytes.
fn recipe(pin: &Pin, target: &Target) -> Result<String> {
    let clang = util::output(Command::new(target.clang).arg("--version"))
        .map_err(|e| format!("{e}\nFAudio's build needs llvm-mingw's bin folder on PATH"))?;
    Ok(format!(
        "{} {}\n{}\n{} {}\n{}\n",
        pin.label(),
        pin.sha256,
        clang.lines().next().unwrap_or(""),
        target.clang,
        flags(target).join(" "),
        SOURCES.join(" "),
    ))
}

/// FAudio's core for our `xaudio2_9.dll`, in both widths (D1601).
pub fn build(root: &Path) -> Result<()> {
    let deps = deps::load(root)?;
    let pin = &deps.faudio.archive;
    let cmakelists = m9::fetch(root, pin)?;
    let source = cmakelists.parent().ok_or("FAudio CMakeLists.txt has no parent directory")?.join("src");
    for target in &TARGETS {
        let dir = root.join(&deps.faudio.prefix).join(target.triple);
        build_target(&source, &dir, target, &recipe(pin, target)?)?;
    }
    Ok(())
}

fn build_target(source: &Path, dir: &Path, target: &Target, recipe: &str) -> Result<()> {
    let (lib, stamp) = (dir.join(LIB), dir.join(STAMP));
    if lib.is_file() && std::fs::read_to_string(&stamp).is_ok_and(|s| s == made(recipe, &lib).unwrap_or_default()) {
        return Ok(());
    }
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // From the source folder, so that no path of this machine gets into an
    // object.
    let mut running = Vec::new();
    for src in SOURCES {
        let mut cmd = Command::new(target.clang);
        cmd.current_dir(source).args(flags(target)).arg("-MD").arg("-MF").arg(dir.join(format!("{src}.d")));
        cmd.arg("-c").arg(src).arg("-o").arg(dir.join(format!("{src}.o")));
        running.push((src, cmd.spawn().map_err(|e| format!("{}: {e}", target.clang))?));
    }
    let mut failed = Vec::new();
    for (src, mut child) in running {
        if !child.wait().map_err(|e| format!("{src}: {e}"))?.success() {
            failed.push(src);
        }
    }
    if !failed.is_empty() {
        return Err(format!("{} did not compile FAudio's {}", target.clang, failed.join(", ")));
    }
    let objects: Vec<PathBuf> = SOURCES.iter().map(|s| dir.join(format!("{s}.o"))).collect();
    for o in &objects {
        // FAudio's headers mark its functions `dllexport`, which is a linker
        // directive in the object: none of them is an export of our DLL.
        util::run(Command::new("llvm-objcopy").arg("--remove-section=.drectve").arg(o))?;
    }
    util::run(Command::new("llvm-ar").arg("rcsD").arg(&lib).args(&objects))?;
    util::write(&stamp, &made(recipe, &lib)?)?;
    println!("{} made from {} objects of FAudio", lib.display(), objects.len());
    Ok(())
}

/// The stamp of `lib`, made by `recipe`.
fn made(recipe: &str, lib: &Path) -> Result<String> {
    Ok(format!("{recipe}{LIB} {}\n", m9::sha256_of(lib)?))
}

// ------------------------------------------------------------ the check

/// Run a command and capture stdout as bytes.
fn bytes(cmd: &mut Command) -> Result<Vec<u8>> {
    let desc = format!("{cmd:?}");
    let out = cmd.output().map_err(|e| format!("{desc}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{desc}: {}\n{}", out.status, String::from_utf8_lossy(&out.stderr)));
    }
    Ok(out.stdout)
}

/// The names `llvm-nm` prints for the library of `target`: `(defined,
/// undefined)` external symbols, without i686's leading underscore.
fn symbols(archive: &Path, target: &Target) -> Result<(BTreeSet<String>, BTreeSet<String>)> {
    let names = |args: &[&str]| -> Result<BTreeSet<String>> {
        let text = util::output(Command::new("llvm-nm").args(args).arg(archive))?;
        Ok(text
            .lines()
            .filter(|l| !l.is_empty() && !l.ends_with(':'))
            .filter_map(|l| l.split_whitespace().last())
            .map(|n| if target.triple.starts_with("i686") { n.strip_prefix('_').unwrap_or(n) } else { n })
            .map(str::to_string)
            .collect())
    };
    let defined = names(&["-g", "--defined-only"])?;
    let undefined = names(&["-u"])?;
    Ok((defined, undefined))
}

/// The `FAudio_*` functions our DLL gives FAudio: the labels of its
/// `own_entry!` ([`PLATFORM_SOURCE`]).
fn platform_functions(root: &Path) -> Result<BTreeSet<String>> {
    let text = util::read(&root.join(PLATFORM_SOURCE))?;
    let labels = text.lines().filter_map(|l| l.trim().split_once(" => ")).map(|(name, _)| name);
    Ok(labels.filter(|n| n.starts_with("FAudio_")).map(str::to_string).collect())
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

/// The files a depfile of clang's names (`object: file file \` lines), as
/// paths from FAudio's `src` folder.
fn read_files(depfile: &str) -> Vec<&str> {
    let after = depfile.split_once(".o:").map_or("", |(_, files)| files);
    after.split_whitespace().filter(|w| *w != "\\").collect()
}

/// `cargo xtask faudio-check` (D552 item 5): the errors, after printing what
/// was checked.
pub fn check(root: &Path) -> Result<Vec<String>> {
    let mut errs = Vec::new();
    let deps = deps::load(root)?;
    let pin = &deps.faudio.archive;
    let archive = root.join("target/downloads").join(&pin.file);
    let prefix = root.join(&deps.faudio.prefix);
    if let Some(missing) =
        TARGETS.iter().map(|t| prefix.join(t.triple).join(LIB)).chain([archive.clone()]).find(|p| !p.is_file())
    {
        return Err(format!("{} is missing: run `cargo xtask guest-dlls`", missing.display()));
    }
    let got = m9::sha256_of(&archive)?;
    if got != pin.sha256 {
        return Err(format!("{}: sha256 {got} is not the pin {}", archive.display(), pin.sha256));
    }
    let provided = platform_functions(root)?;
    let mut faudio_files: BTreeSet<String> = BTreeSet::new();
    let mut referenced = BTreeSet::new();
    for target in &TARGETS {
        check_target(&prefix.join(target.triple), target, pin, &mut faudio_files, &mut referenced, &mut errs)?;
    }
    for rel in &faudio_files {
        let local = pin.source(root).join(rel);
        let here = std::fs::read(&local).map_err(|e| format!("{}: {e}", local.display()))?;
        if archive_file(&archive, pin, rel)? != here {
            errs.push(format!("{}: differs from the pinned archive's copy", local.display()));
        }
        if rel.contains("stb") || rel.contains("qoa") {
            errs.push(format!("{rel}: the core includes a third-party decoder (record it in docs/dependencies.md)"));
        }
    }
    if referenced != provided {
        let missing: Vec<_> = referenced.difference(&provided).collect();
        let extra: Vec<_> = provided.difference(&referenced).collect();
        errs.push(format!(
            "{PLATFORM_SOURCE} must define exactly the platform functions FAudio asks for (D1601): missing \
             {missing:?}, not asked for {extra:?}"
        ));
    }

    // The licence.
    let vendored = std::fs::read(root.join(LICENSE_COPY)).map_err(|e| format!("{LICENSE_COPY}: {e}"))?;
    if vendored != archive_file(&archive, pin, "LICENSE")? {
        errs.push(format!("{LICENSE_COPY} differs from the pinned archive's LICENSE"));
    }

    let shipped = check_shipped(root, &mut errs)?;
    println!("FAudio files the compiler read ({}), each equal to the pinned archive's:", faudio_files.len());
    for f in &faudio_files {
        println!("  {f}");
    }
    println!("platform functions in {PLATFORM_SOURCE}: {}", provided.iter().cloned().collect::<Vec<_>>().join(" "));
    println!("{LICENSE_COPY}: equal to the pinned archive's LICENSE");
    print!("{shipped}");
    Ok(errs)
}

/// The library of `target`, in `dir`: its stamp, members and symbols. The
/// FAudio files the compiler read go into `files`, and the platform functions
/// the library asks for into `referenced`.
fn check_target(
    dir: &Path,
    target: &Target,
    pin: &Pin,
    files: &mut BTreeSet<String>,
    referenced: &mut BTreeSet<String>,
    errs: &mut Vec<String>,
) -> Result<()> {
    let lib = dir.join(LIB);
    let name = format!("{}/{LIB}", target.triple);
    if util::read(&dir.join(STAMP))? != made(&recipe(pin, target)?, &lib)? {
        errs.push(format!("{name} is not what `cargo xtask guest-dlls` makes now: run it"));
    }
    let want: Vec<String> = SOURCES.iter().map(|s| format!("{s}.o")).collect();
    let members: Vec<String> =
        util::output(Command::new("llvm-ar").arg("t").arg(&lib))?.lines().map(str::to_string).collect();
    if members != want {
        errs.push(format!("{name} holds {members:?}, not the objects {want:?}"));
    }
    for src in SOURCES {
        let object = dir.join(format!("{src}.o"));
        let ours = bytes(Command::new("llvm-ar").arg("p").arg(&lib).arg(format!("{src}.o")))?;
        if std::fs::read(&object).map_err(|e| format!("{}: {e}", object.display()))? != ours {
            errs.push(format!("{name}: {src}.o differs from the object beside it"));
        }
        let read = util::read(&dir.join(format!("{src}.d")))?;
        let read = read_files(&read);
        if read.first() != Some(&src) {
            errs.push(format!("{name}: {src}.o was compiled from {:?}", read.first()));
        }
        for f in read {
            // FAudio's own files are named from its `src` folder, the
            // compiler's by their whole path.
            if let Some(rel) = f.strip_prefix("../") {
                files.insert(rel.to_string());
            } else if !f.starts_with('/') {
                files.insert(format!("src/{f}"));
            }
        }
    }
    let (defined, undefined) = symbols(&lib, target)?;
    for s in defined.iter().filter(|s| xaudio_wrapper_name(s)) {
        errs.push(format!("{name} defines {s}, an XAudio2 or wrapper name"));
    }
    let (mut c, mut windows) = (Vec::new(), Vec::new());
    for s in undefined.difference(&defined) {
        if s.starts_with("FAudio_") {
            referenced.insert(s.clone());
        } else if C_SYMBOLS.contains(&s.as_str()) {
            c.push(s.as_str());
        } else if windows_symbol(s) {
            windows.push(s.as_str());
        } else {
            errs.push(format!("{name} needs {s}, which is no platform function and is on neither list"));
        }
    }
    println!("{name}: {} members, {} symbols, none an XAudio2 or wrapper name", members.len(), defined.len());
    println!("  from the C runtime and the compiler: {}", c.join(" "));
    println!("  from Windows: {}", windows.join(" "));
    Ok(())
}

/// What the guest `system32` ships, and which guest DLL sources exist.
fn check_shipped(root: &Path, errs: &mut Vec<String>) -> Result<String> {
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
    let mut said = if shipped.is_empty() {
        format!("{}: no XAudio2-family DLL (xaudio2_9.dll not built yet)\n", sys32.display())
    } else {
        format!("{}: ships {} (ours, guest-dlls/xaudio2_9)\n", sys32.display(), shipped.join(" "))
    };
    if !absent.is_empty() {
        said += &format!("{}: absent DLLs (D735, D898, no exports): {}\n", sys32.display(), absent.join(" "));
    }
    Ok(said)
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
    // `tests/xaudio2.c` defines `DATAFORMAT_SUBTYPE_PCM`, which
    // `FAudio.c` defines too: upstream's default shared library lets the
    // program's copy interpose (one definition, the program's), but a static
    // link refuses the duplicate, and a shared FAudio cannot take the pinned
    // static SDL3 (not PIC). `--allow-multiple-definition` gives the static
    // link the shared build's outcome (the first definition, the program's;
    // both are the same GUID) without touching a source file (D553).
    util::run(
        Command::new(&cmake)
            .env_remove("PKG_CONFIG_LIBDIR")
            .arg("-S")
            .arg(&source)
            .arg("-B")
            .arg(&build)
            .args(["-G", "Ninja"])
            .arg(format!("-DCMAKE_PREFIX_PATH={}", sdl_prefix.display()))
            .args(TESTS_OPTIONS),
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
        TESTS_OPTIONS.join(" "),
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

    #[test]
    fn a_depfile_names_the_files_read() {
        let d = "/t/FAudio.c.o: FAudio.c FAudio_internal.h \\\n  ../include/FAudio.h /usr/x.h\n";
        assert_eq!(read_files(d), ["FAudio.c", "FAudio_internal.h", "../include/FAudio.h", "/usr/x.h"]);
    }
}
