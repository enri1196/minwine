//! Building the guest DLLs (plan §3.1) and the guest test programs (§3.2).

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util::{self, Result};

pub const GUEST_TARGET: &str = "x86_64-pc-windows-gnu";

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
            let dst = sys32.join(p.file_name().unwrap());
            std::fs::copy(&p, &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
            n += 1;
        }
    }
    println!("copied {n} DLLs to {}", sys32.display());
    Ok(())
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
/// e.g. a test DLL's, searched in `target/guest-progs/`) and `// cflags:`.
/// Each `tests/guest-progs/<name>.def` becomes an import library
/// `lib<name>.a` first, for exports mingw's own libraries lack (D82).
pub fn build_progs(root: &Path) -> Result<Vec<PathBuf>> {
    let cc = std::env::var("MINGW_CC").unwrap_or_else(|_| "x86_64-w64-mingw32-clang".into());
    let cxx = std::env::var("MINGW_CXX").unwrap_or_else(|_| "x86_64-w64-mingw32-clang++".into());
    let dlltool = std::env::var("DLLTOOL").unwrap_or_else(|_| "x86_64-w64-mingw32-dlltool".into());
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
        util::run(&mut cmd)?;
        println!("built {}", exe.display());
        built.push(exe);
    }
    Ok(built)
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
