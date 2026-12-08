//! Building the guest DLLs (plan §3.1) and the guest test programs (§3.2).

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util::{self, Result};

pub const GUEST_TARGET: &str = "x86_64-pc-windows-gnu";

/// Guest DLLs whose file name is not a Rust library name: (the library's
/// file, the DLL's).
const DLL_FILE_NAMES: [(&str, &str); 1] = [("vulkan_1.dll", "vulkan-1.dll")];

/// `cargo xtask guest-dlls [--release]`: build the separate guest workspace
/// and copy the DLLs to `target/guest/system32/`.
pub fn build_dlls(root: &Path, release: bool) -> Result<()> {
    let ws = root.join("guest-dlls");
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.current_dir(&ws).args(["build", "--target", GUEST_TARGET]);
    if release {
        cmd.arg("--release");
    }
    util::run(&mut cmd)?;
    let profile = if release { "release" } else { "debug" };
    let out_dir = ws.join("target").join(GUEST_TARGET).join(profile);
    let sys32 = root.join("target/guest/system32");
    std::fs::create_dir_all(&sys32).map_err(|e| e.to_string())?;
    let mut n = 0;
    for e in std::fs::read_dir(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "dll") {
            let file = p.file_name().unwrap().to_string_lossy().into_owned();
            let dst = match DLL_FILE_NAMES.iter().find(|(lib, _)| *lib == file) {
                Some((_, dll)) => sys32.join(dll),
                None => sys32.join(installed_name(&ws, &p)),
            };
            std::fs::copy(&p, &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
            n += 1;
        }
    }
    println!("copied {n} DLLs to {}", sys32.display());
    let absent = write_absent_dlls(&sys32)?;
    println!("wrote {absent} absent DLLs (docs/absent-dlls.txt, D735) to {}", sys32.display());
    Ok(())
}

/// The name a built DLL takes in System32: its `exports.def`'s `LIBRARY`
/// when that is not a `.dll` (winspool.drv, D753), else the file's name.
fn installed_name(ws: &Path, built: &Path) -> std::ffi::OsString {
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
fn write_absent_dlls(sys32: &Path) -> Result<usize> {
    let mut n = 0;
    for name in loader::thunks::absent_dlls() {
        let dst = sys32.join(name);
        std::fs::write(&dst, pe::absent_dll_image(name)).map_err(|e| format!("{}: {e}", dst.display()))?;
        n += 1;
    }
    Ok(n)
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
pub fn build_progs(root: &Path) -> Result<Vec<PathBuf>> {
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
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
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
    }
    let mut srcs: Vec<PathBuf> = std::fs::read_dir(root.join("tests/guest-progs"))
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "c" || e == "cpp"))
        .collect();
    srcs.sort();
    let mut progs = Vec::new();
    for src in srcs {
        let text = util::read(&src)?;
        progs.push((header_value(&text, "output") == Some("dll"), src, text));
    }
    // DLLs first: programs link their import libraries.
    progs.sort_by_key(|(dll, _, _)| !*dll);
    for (dll, src, text) in progs {
        let level = level_of(&text).map_err(|e| format!("{}: {e}", src.display()))?;
        let exe = out.join(src.with_extension(if dll { "dll" } else { "exe" }).file_name().unwrap());
        match header_value(&text, "abi") {
            None => {}
            Some("msvc") => {
                build_msvc(&cc, &out, &src, &text, &exe, dll, level).map_err(|e| format!("{}: {e}", src.display()))?;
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
            let windres = match std::env::var_os("WINDRES") {
                Some(w) => PathBuf::from(w),
                None => toolchain_bin(&cc)?.join("x86_64-w64-mingw32-windres"),
            };
            let dir = root.join("tests/guest-progs");
            let obj = out.join(format!("{}.res.o", src.file_stem().unwrap().to_string_lossy()));
            util::run(
                Command::new(&windres)
                    .args(["--no-preprocess", "-O", "coff", "-I"])
                    .arg(&dir)
                    .arg(dir.join(rc))
                    .arg("-o")
                    .arg(&obj),
            )?;
            cmd.arg(&obj);
        }
        util::run(&mut cmd)?;
        println!("built {}", exe.display());
        built.push(exe);
    }
    Ok(built)
}

/// The directory of the pinned llvm-mingw toolchain: the one that holds
/// `$MINGW_CC`, found on `PATH` when it is a bare name.
fn toolchain_bin(cc: &str) -> Result<PathBuf> {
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
/// clang with `--target=x86_64-pc-windows-msvc`, which emits FH3 metadata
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
fn build_msvc(cc: &str, out: &Path, src: &Path, text: &str, image: &Path, dll: bool, level: Level) -> Result<()> {
    let bin = toolchain_bin(cc)?;
    let clang = std::env::var_os("MSVC_CC").map(PathBuf::from).unwrap_or_else(|| bin.join("clang"));
    let lld = std::env::var_os("LLD_LINK").map(PathBuf::from).unwrap_or_else(|| bin.join("lld-link"));
    let stem = src.file_stem().unwrap().to_string_lossy().into_owned();
    let obj = out.join(format!("{stem}.obj"));
    let mut cmd = Command::new(&clang);
    cmd.args([
        "--target=x86_64-pc-windows-msvc",
        "-fms-compatibility",
        "-fms-extensions",
        "-ffreestanding",
        "-nostdlibinc",
    ]);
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
    link.arg(format!("/out:{}", image.display())).arg(format!("/map:{}", image.with_extension("map").display()));
    if dll {
        link.args(["/dll", "/entry:DllMain"]).arg(format!("/implib:{}", out.join(format!("lib{stem}.a")).display()));
    } else {
        link.arg("/entry:entry");
    }
    link.arg(&obj);
    if let Some(libs) = header_value(text, "link") {
        link.args(libs.split_whitespace().map(|l| out.join(format!("lib{l}.a"))));
    }
    let sysroot_lib = bin.parent().map(|p| p.join("x86_64-w64-mingw32/lib")).ok_or("toolchain has no sysroot")?;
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
}
