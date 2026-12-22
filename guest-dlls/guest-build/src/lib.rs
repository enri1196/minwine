//! Build-script logic shared by every guest DLL (plan §3.1).
//!
//! For a DLL crate whose directory contains `exports.def`, [`configure`]:
//!
//! 1. writes `$OUT_DIR/forwarders.s`: a `.drectve` section with one
//!    `-export:Name=dll.Func` directive per forwarder in `exports.def`, and
//!    one `-export:Name=Other` per alias (`ZwClose = NtClose`: a second
//!    name for one of the DLL's own functions). The crate includes it with
//!    `global_asm!`. Rust cannot express PE forwarders or aliases, and
//!    passing a second `.def` to lld next to rustc's own does not work, so
//!    this is how they reach the linker. A line `Name @N` (not a
//!    forwarder) gives `-export:Name,@N`: the export keeps Windows'
//!    ordinal (oleaut32, D321); `Name @N NONAME` gives
//!    `-export:Name,@N,NONAME`: an export by ordinal only (xinput1_4's
//!    100 and 108, D453). For ntdll, [`configure_with_syscall_stubs`]
//!    turns each `ZwX = NtX` alias into a system call stub of Windows'
//!    shape that both names export ([`syscall_stubs_asm`], D1029).
//! 2. generates an import library `libminwine_<dll>.a` with dlltool from
//!    the `exports.def` of every guest DLL it imports from. Imports are
//!    therefore checked against our own export lists at link time, never
//!    against mingw's (`-nostdlib`). The symbols every guest DLL defines
//!    itself ([`INTRINSICS`]) are imported as `DATA` there: no thunk
//!    (D498).
//! 3. sets the entry point, the fixed preferred base and deterministic
//!    linking.
//!
//! When the target is not Windows (a host `cargo check` of the guest
//! sources), only step 1 runs, so the crates still type-check.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Per-DLL settings.
#[derive(Debug)]
pub struct Dll {
    /// Preferred image base; must match `docs/abi.md`.
    pub image_base: u64,
    /// Sibling guest DLL crates this DLL imports from (directory names).
    pub imports: &'static [&'static str],
}

/// An `ar` archive with no members.
const EMPTY_ARCHIVE: &[u8] = b"!<arch>\n";

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("{k} not set (run from a build script)"))
}

/// The forwarders (`Name = dll.Func`) and aliases (`Name = Other`) of
/// `exports.def`, as (`Name`, target) pairs. A forwarder given an ordinal
/// (`Name = dll.Func @N`, version.dll's, D667 item 1) has `,@N` after its
/// target, as the linker's `-export:` takes it, and an ordinal-only alias
/// (`Name = label @N NONAME`, xinput1_3's, D852) `,@N,NONAME`.
pub fn forwarders(def: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut in_exports = false;
    for line in def.lines() {
        let line = line.split(';').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("LIBRARY") {
            in_exports = false;
            continue;
        }
        if line.starts_with("EXPORTS") {
            in_exports = true;
            continue;
        }
        if !in_exports {
            continue;
        }
        if let Some((name, target)) = line.split_once('=') {
            let mut toks = target.split_whitespace();
            let target = toks.next().unwrap_or("");
            if !target.is_empty() && !line.contains("==") {
                let rest: Vec<&str> = toks.collect();
                let ord = rest.iter().find_map(|t| t.strip_prefix('@').and_then(|n| n.parse::<u32>().ok()));
                let noname = rest.iter().any(|t| t.eq_ignore_ascii_case("NONAME"));
                let target = match (ord, noname) {
                    (Some(n), true) => format!("{target},@{n},NONAME"),
                    (Some(n), false) => format!("{target},@{n}"),
                    (None, _) => target.to_string(),
                };
                out.push((name.trim().to_string(), target));
            }
        }
    }
    out
}

/// The exports of `exports.def` given an explicit ordinal (`Name @N`,
/// not forwarders), as (`Name`, ordinal, `NONAME`) triples.
pub fn ordinals(def: &str) -> Vec<(String, u32, bool)> {
    let mut out = Vec::new();
    let mut in_exports = false;
    for line in def.lines() {
        let line = line.split(';').next().unwrap_or("").trim();
        if line.starts_with("LIBRARY") {
            in_exports = false;
            continue;
        }
        if line.starts_with("EXPORTS") {
            in_exports = true;
            continue;
        }
        if !in_exports || line.contains('=') {
            continue;
        }
        let mut toks = line.split_whitespace();
        let Some(name) = toks.next() else { continue };
        let rest: Vec<&str> = toks.collect();
        let ord = rest.iter().find_map(|t| t.strip_prefix('@').and_then(|n| n.parse().ok()));
        if let Some(n) = ord {
            out.push((name.to_string(), n, rest.iter().any(|t| t.eq_ignore_ascii_case("NONAME"))));
        }
    }
    out
}

/// The global symbols `guest-common/src/intrinsics.rs` defines in every
/// guest DLL (D11).
pub const INTRINSICS: &[&str] = &[
    "memcpy",
    "memmove",
    "memset",
    "memcmp",
    "bcmp",
    "strlen",
    "___chkstk_ms",
    "rust_eh_personality",
    "_Unwind_Resume",
];

/// `def` for an import library, with each export naming one of
/// [`INTRINSICS`] marked `DATA`: the import library then defines only its
/// `__imp_` pointer, not the `Name` thunk. Every guest DLL links its own
/// copy from guest-common, so none imports them from another guest DLL;
/// with the thunk, a debug link loads it from the import library and it
/// clashes with guest-common's (D498). The lines stay, so every other
/// import keeps its hint, and the exporting DLL's exports are unchanged.
pub fn import_def(def: &str) -> String {
    let mut out = String::new();
    let mut in_exports = false;
    for line in def.lines() {
        let code = line.split(';').next().unwrap_or("").trim();
        if code.starts_with("LIBRARY") {
            in_exports = false;
        } else if code.starts_with("EXPORTS") {
            in_exports = true;
        } else if in_exports {
            let name = code.split(|c: char| c == '=' || c.is_whitespace()).next().unwrap_or("");
            if INTRINSICS.contains(&name) && !code.split_whitespace().any(|t| t == "DATA") {
                let _ = writeln!(out, "{code} DATA");
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

pub fn forwarders_asm(fwds: &[(String, String)], ords: &[(String, u32, bool)]) -> String {
    let mut s = String::from("// generated by guest-build from exports.def\n");
    if fwds.is_empty() && ords.is_empty() {
        return s;
    }
    s.push_str(".section .drectve,\"yni\"\n");
    for (name, target) in fwds {
        let _ = writeln!(s, ".ascii \" -export:{name}={target}\"");
    }
    for (name, n, noname) in ords {
        let noname = if *noname { ",NONAME" } else { "" };
        let _ = writeln!(s, ".ascii \" -export:{name},@{n}{noname}\"");
    }
    s.push_str(".text\n");
    s
}

/// The entries of `exports.def` that jump through the DLL's import of
/// another DLL's function of the same name (D860): one assembly label
/// `<prefix>Name` per alias `Name = <prefix>Name` (no ordinal), each a
/// `jmp qword ptr [rip + __imp_Name]`, as `own_entry! { import ... }` writes
/// one. The alias lines are the table: kernel32 exports as code what Windows'
/// kernel32 exports as code, where minwine's function is kernelbase's or
/// ntdll's. The import library the label's `__imp_` symbol comes from must
/// be one the DLL links (`Dll::imports`).
pub fn import_entries_asm(def: &str, prefix: &str) -> String {
    let mut s = String::from("// generated by guest-build from exports.def (D860)\n.text\n");
    for (name, target) in forwarders(def) {
        if target.strip_prefix(prefix) != Some(name.as_str()) {
            continue;
        }
        let _ = writeln!(s, ".globl {target}");
        let _ = writeln!(s, ".def {target}; .scl 2; .type 32; .endef");
        s.push_str(".p2align 4\n");
        let _ = writeln!(s, "{target}:");
        let _ = writeln!(s, "jmp qword ptr [rip + __imp_{name}]");
    }
    s
}

/// Write [`import_entries_asm`] of the crate's `exports.def` to
/// `$OUT_DIR/entries.s`, which the crate includes with `global_asm!` on the
/// guest target (D860).
pub fn import_entries(prefix: &str) {
    let manifest = PathBuf::from(env("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(env("OUT_DIR"));
    let def_path = manifest.join("exports.def");
    println!("cargo:rerun-if-changed={}", def_path.display());
    let def = std::fs::read_to_string(&def_path).unwrap_or_else(|e| panic!("{}: {e}", def_path.display()));
    std::fs::write(out.join("entries.s"), import_entries_asm(&def, prefix)).expect("write entries.s");
}

/// The system call exports of an `exports.def` (D1029): each alias
/// `ZwX = NtX`, as (`ZwX`, `NtX`) pairs sorted by the `Zw*` name. Entry `n`
/// is the export D953 numbers `n` once [`syscall_stubs_asm`] lays the stubs
/// out in this order. Panics on a `Zw*` alias of another name: D953 numbers
/// every `Zw*` export, so each must have its stub.
pub fn syscall_stubs(def: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = forwarders(def)
        .into_iter()
        .filter(|(name, _)| name.starts_with("Zw"))
        .inspect(|(name, target)| {
            assert!(
                target.strip_prefix("Nt").is_some_and(|t| t == &name[2..]),
                "{name} = {target}: a Zw* export must alias the Nt* of its own name (D1029)"
            );
        })
        .collect();
    out.sort();
    out
}

/// The 32 bytes of a system call stub after the `mov eax, N` (D1029): the
/// `jmp rel32` to the function at +0x08 (its displacement filled in by the
/// linker), then a 5-byte `nop`, Windows' `syscall; ret` at +0x12 and
/// `int 0x2E; ret` at +0x15, and an 8-byte `nop` to +0x20.
pub const STUB_TAIL: [u8; 19] =
    [0x0F, 0x1F, 0x44, 0x00, 0x00, 0x0F, 0x05, 0xC3, 0xCD, 0x2E, 0xC3, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00];

/// The stubs of `stubs` ([`syscall_stubs`]) as assembly (D1029): one
/// 32-byte, 32-byte-aligned stub per pair, in order, in the section
/// `.text$zw`, at the label `minwine_sys_NtX`. Stub `n` is `mov r10, rcx`
/// and `mov eax, n` in Windows' encoding (`4C 8B D1`, `B8 n`), then a `jmp`
/// to the function `NtX` and [`STUB_TAIL`]. A `.drectve` section exports
/// both names at the stub; the alias directives of [`forwarders_asm`] must
/// leave these names out.
pub fn syscall_stubs_asm(stubs: &[(String, String)]) -> String {
    let mut s = String::from("// generated by guest-build from exports.def (D1029)\n");
    if stubs.is_empty() {
        return s;
    }
    let bytes = |s: &mut String, b: &[u8]| {
        let list: Vec<String> = b.iter().map(|x| format!("{x:#04X}")).collect();
        let _ = writeln!(s, ".byte {}", list.join(", "));
    };
    s.push_str(".section .text$zw,\"xr\"\n");
    for (n, (_, nt)) in stubs.iter().enumerate() {
        let label = format!("minwine_sys_{nt}");
        s.push_str(".p2align 5\n");
        let _ = writeln!(s, ".globl {label}");
        let _ = writeln!(s, ".def {label}; .scl 2; .type 32; .endef");
        let _ = writeln!(s, "{label}:");
        bytes(&mut s, &[0x4C, 0x8B, 0xD1, 0xB8]);
        let _ = writeln!(s, ".long {n}");
        let _ = writeln!(s, "jmp {nt}");
        bytes(&mut s, &STUB_TAIL);
    }
    s.push_str(".section .drectve,\"yni\"\n");
    for (zw, nt) in stubs {
        let _ = writeln!(s, ".ascii \" -export:{nt}=minwine_sys_{nt}\"");
        let _ = writeln!(s, ".ascii \" -export:{zw}=minwine_sys_{nt}\"");
    }
    s.push_str(".text\n");
    s
}

/// Every section page aligned in the file too, so that the loader maps the
/// image from it (D1064).
const PAGE_ALIGNED: &str = "-Wl,--file-alignment,4096";

pub fn configure(dll: Dll) {
    configure_dll(dll, false);
}

/// [`configure`] for ntdll (D1029): also writes `$OUT_DIR/syscall_stubs.s`
/// ([`syscall_stubs_asm`] of its `ZwX = NtX` aliases), which the crate
/// includes with `global_asm!`, and leaves those aliases out of
/// `forwarders.s`.
pub fn configure_with_syscall_stubs(dll: Dll) {
    configure_dll(dll, true);
}

fn configure_dll(dll: Dll, with_syscall_stubs: bool) {
    let manifest = PathBuf::from(env("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(env("OUT_DIR"));
    let def_path = manifest.join("exports.def");
    println!("cargo:rerun-if-changed={}", def_path.display());
    println!("cargo:rerun-if-env-changed=DLLTOOL");
    let def = std::fs::read_to_string(&def_path).unwrap_or_else(|e| panic!("{}: {e}", def_path.display()));
    let mut fwds = forwarders(&def);
    if with_syscall_stubs {
        let stubs = syscall_stubs(&def);
        fwds.retain(|(name, _)| !stubs.iter().any(|(zw, _)| zw == name));
        std::fs::write(out.join("syscall_stubs.s"), syscall_stubs_asm(&stubs)).expect("write syscall_stubs.s");
    }
    std::fs::write(out.join("forwarders.s"), forwarders_asm(&fwds, &ordinals(&def))).expect("write forwarders.s");

    if !env("TARGET").contains("windows") {
        return;
    }
    link_imports(&manifest, &out, dll.imports);
    for arg in [
        "-nostdlib".to_string(),
        "-Wl,--entry=DllMainCRTStartup".into(),
        PAGE_ALIGNED.into(),
        format!("-Wl,--image-base={:#x}", dll.image_base),
        "-Wl,--no-insert-timestamp".into(),
    ] {
        println!("cargo:rustc-cdylib-link-arg={arg}");
    }
}

/// Per-program settings: a guest `.exe` minwine installs (D837's
/// `steam.exe`), a console program entered at `mainCRTStartup`.
#[derive(Debug)]
pub struct Exe {
    /// Preferred image base; must match `docs/abi.md`.
    pub image_base: u64,
    /// Sibling guest DLL crates the program imports from (directory names).
    pub imports: &'static [&'static str],
}

/// [`configure`] for a program: its imports and link arguments. It has no
/// `exports.def`.
pub fn configure_exe(exe: Exe) {
    let manifest = PathBuf::from(env("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(env("OUT_DIR"));
    println!("cargo:rerun-if-env-changed=DLLTOOL");
    if !env("TARGET").contains("windows") {
        return;
    }
    link_imports(&manifest, &out, exe.imports);
    for arg in [
        "-nostdlib".to_string(),
        "-Wl,--entry=mainCRTStartup".into(),
        "-Wl,--subsystem,console".into(),
        PAGE_ALIGNED.into(),
        format!("-Wl,--image-base={:#x}", exe.image_base),
        "-Wl,--no-insert-timestamp".into(),
    ] {
        println!("cargo:rustc-link-arg-bins={arg}");
    }
}

/// The import libraries of `imports` (sibling crates' `exports.def`) and
/// the empty libgcc archives, in `out`, which joins the link search path.
fn link_imports(manifest: &Path, out: &Path, imports: &[&str]) {
    for dep in imports {
        let dep_def = manifest.join("..").join(dep).join("exports.def");
        println!("cargo:rerun-if-changed={}", dep_def.display());
        let text = std::fs::read_to_string(&dep_def).unwrap_or_else(|e| panic!("{}: {e}", dep_def.display()));
        let filtered = out.join(format!("minwine_{dep}.def"));
        std::fs::write(&filtered, import_def(&text)).expect("write import def");
        import_lib(&filtered, &out.join(format!("libminwine_{dep}.a")));
    }
    // rustc's x86_64-pc-windows-gnu target always adds `-lgcc_eh -lgcc`,
    // which llvm-mingw does not ship. Empty archives satisfy the flags; a
    // real dependency on libgcc still fails as an undefined symbol (D16).
    for lib in ["libgcc.a", "libgcc_eh.a"] {
        std::fs::write(out.join(lib), EMPTY_ARCHIVE).expect("write empty archive");
    }
    println!("cargo:rustc-link-search=native={}", out.display());
}

fn import_lib(def: &Path, lib: &Path) {
    let tools: Vec<String> = match std::env::var("DLLTOOL") {
        Ok(t) => vec![t],
        Err(_) => vec!["x86_64-w64-mingw32-dlltool".into(), "llvm-dlltool".into()],
    };
    for tool in &tools {
        match Command::new(tool).args(["-m", "i386:x86-64", "-d"]).arg(def).arg("-l").arg(lib).status() {
            Ok(s) if s.success() => return,
            Ok(s) => panic!("{tool} failed on {}: {s}", def.display()),
            Err(_) => continue,
        }
    }
    panic!("no dlltool found (tried {tools:?}); install llvm-mingw or set DLLTOOL");
}

/// A DLL's `VS_VERSIONINFO` resource (D855): its file and product version,
/// its file name and a description.
#[derive(Debug)]
pub struct VersionInfo<'a> {
    /// Major, minor, build, revision.
    pub version: [u16; 4],
    /// `OriginalFilename` and `InternalName` (`msvcp140.dll`).
    pub file_name: &'a str,
    pub description: &'a str,
}

/// The resource script of `v`: resource 1 of `RT_VERSION`, the fixed part
/// laid out as Microsoft's own runtime DLLs have it (`FILEOS`
/// `VOS__WINDOWS32`, `FILETYPE` `VFT_DLL`, flags mask 0x3F), one US English
/// Unicode string table (`040904B0`) naming minwine as the company and the
/// product, and its translation. The strings must be printable ASCII
/// without a quote.
pub fn version_rc(v: &VersionInfo<'_>) -> String {
    for s in [v.file_name, v.description] {
        assert!(s.bytes().all(|b| (b' '..=b'~').contains(&b) && b != b'"'), "version string {s:?}");
    }
    let [a, b, c, d] = v.version;
    let dotted = format!("{a}.{b}.{c}.{d}");
    let mut s = String::new();
    let _ = writeln!(s, "1 VERSIONINFO");
    let _ = writeln!(s, "FILEVERSION {a},{b},{c},{d}");
    let _ = writeln!(s, "PRODUCTVERSION {a},{b},{c},{d}");
    s.push_str("FILEFLAGSMASK 0x3F\nFILEFLAGS 0x0\nFILEOS 0x4\nFILETYPE 0x2\nFILESUBTYPE 0x0\n");
    s.push_str("BEGIN\n  BLOCK \"StringFileInfo\"\n  BEGIN\n    BLOCK \"040904B0\"\n    BEGIN\n");
    for (k, val) in [
        ("CompanyName", "minwine"),
        ("FileDescription", v.description),
        ("FileVersion", &dotted),
        ("InternalName", v.file_name),
        ("OriginalFilename", v.file_name),
        ("ProductName", "minwine"),
        ("ProductVersion", &dotted),
    ] {
        let _ = writeln!(s, "      VALUE \"{k}\", \"{val}\"");
    }
    s.push_str(
        "    END\n  END\n  BLOCK \"VarFileInfo\"\n  BEGIN\n    VALUE \"Translation\", 0x409, 1200\n  END\nEND\n",
    );
    s
}

/// Link `v` into the DLL as its version resource: the script in `OUT_DIR`,
/// compiled to a COFF object by llvm-mingw's windres without the
/// preprocessor (`$WINDRES` overrides), passed to the linker. Nothing on a
/// host `cargo check`.
pub fn version_resource(v: &VersionInfo<'_>) {
    println!("cargo:rerun-if-env-changed=WINDRES");
    if !env("TARGET").contains("windows") {
        return;
    }
    let out = PathBuf::from(env("OUT_DIR"));
    let rc = out.join("version.rc");
    let obj = out.join("version.res.o");
    std::fs::write(&rc, version_rc(v)).expect("write version.rc");
    let tools: Vec<String> = match std::env::var("WINDRES") {
        Ok(t) => vec![t],
        Err(_) => vec!["llvm-windres".into(), "x86_64-w64-mingw32-windres".into()],
    };
    for tool in &tools {
        let status = Command::new(tool)
            .args(["--no-preprocess", "-F", "pe-x86-64", "-O", "coff", "-i"])
            .arg(&rc)
            .arg("-o")
            .arg(&obj)
            .status();
        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-cdylib-link-arg={}", obj.display());
                return;
            }
            Ok(s) => panic!("{tool} failed on {}: {s}", rc.display()),
            Err(_) => continue,
        }
    }
    panic!("no windres found (tried {tools:?}); install llvm-mingw or set WINDRES");
}

/// The version resource of one of minwine's Visual C++ v14 runtime DLLs:
/// the redistributable version `nt_types::redist::VC_RUNTIME` (D855).
pub fn vc_runtime_version(file_name: &str, description: &str) {
    version_resource(&VersionInfo { version: nt_types::redist::VC_RUNTIME, file_name, description });
}

/// The version resource of minwine's ntdll.dll: the Windows version it
/// reports, 10.0.26100 at update revision 8037 (`nt_types::layout`, D973).
/// The PlayStation PC SDK's preloader reads it to tell the Windows build.
pub fn windows_version(file_name: &str, description: &str) {
    use nt_types::layout::{OS_BUILD, OS_MAJOR, OS_MINOR, OS_REVISION};
    let version = [OS_MAJOR, OS_MINOR, OS_BUILD, OS_REVISION].map(|v| v as u16);
    version_resource(&VersionInfo { version, file_name, description });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_forwarders_and_aliases() {
        let def =
            "LIBRARY kernel32.dll\nEXPORTS\nExitProcess = kernelbase.ExitProcess\nBeep\nFoo = Bar\n; x = y.z\nA == B\n";
        assert_eq!(
            forwarders(def),
            vec![
                ("ExitProcess".to_string(), "kernelbase.ExitProcess".to_string()),
                ("Foo".to_string(), "Bar".to_string())
            ]
        );
        let asm = forwarders_asm(&forwarders(def), &ordinals(def));
        assert!(asm.contains(".ascii \" -export:ExitProcess=kernelbase.ExitProcess\""));
        assert!(forwarders_asm(&[], &[]).lines().count() == 1);
    }

    #[test]
    fn forwarders_keep_their_ordinal() {
        let def = "LIBRARY version.dll\nEXPORTS\nVerLanguageNameA = KERNEL32.VerLanguageNameA @14\n";
        assert_eq!(
            forwarders(def),
            vec![("VerLanguageNameA".to_string(), "KERNEL32.VerLanguageNameA,@14".to_string())]
        );
        assert!(ordinals(def).is_empty());
        let asm = forwarders_asm(&forwarders(def), &ordinals(def));
        assert!(asm.contains(".ascii \" -export:VerLanguageNameA=KERNEL32.VerLanguageNameA,@14\""));
    }

    #[test]
    fn ordinal_only_aliases_keep_noname() {
        let def = "LIBRARY xinput1_3.dll\nEXPORTS\nXInputGetStateEx = x13_XInputGetStateEx @100 NONAME\n";
        assert_eq!(
            forwarders(def),
            vec![("XInputGetStateEx".to_string(), "x13_XInputGetStateEx,@100,NONAME".to_string())]
        );
        let asm = forwarders_asm(&forwarders(def), &ordinals(def));
        assert!(asm.contains(".ascii \" -export:XInputGetStateEx=x13_XInputGetStateEx,@100,NONAME\""));
    }

    #[test]
    fn import_entries_are_the_prefixed_aliases() {
        let def = "LIBRARY kernel32.dll\nEXPORTS\nCreateFileW = k32_CreateFileW\nHeapAlloc = NTDLL.RtlAllocateHeap\nBeep\nOther = k32_Else\nOrd = k32_Ord @5\n";
        let asm = import_entries_asm(def, "k32_");
        assert!(asm.contains(".globl k32_CreateFileW\n"));
        assert!(asm.contains("\nk32_CreateFileW:\njmp qword ptr [rip + __imp_CreateFileW]\n"));
        assert_eq!(asm.matches(".globl").count(), 1, "{asm}");
        assert!(!asm.contains('{') && !asm.contains('}'), "global_asm! would read a brace as a placeholder");
    }

    #[test]
    fn syscall_stubs_are_the_zw_aliases_by_name() {
        let def = "LIBRARY ntdll.dll\nEXPORTS\nNtClose\nZwClose = NtClose\nNtAlertThread\nRtlFoo = RtlBar\nZwAccessCheck = NtAccessCheck\nNtAccessCheck\n";
        assert_eq!(
            syscall_stubs(def),
            vec![
                ("ZwAccessCheck".to_string(), "NtAccessCheck".to_string()),
                ("ZwClose".to_string(), "NtClose".to_string())
            ]
        );
    }

    #[test]
    #[should_panic(expected = "D1029")]
    fn a_zw_alias_of_another_name_has_no_stub() {
        syscall_stubs("LIBRARY ntdll.dll\nEXPORTS\nZwClose = NtOther\n");
    }

    #[test]
    fn syscall_stub_asm_numbers_by_position_and_exports_both_names() {
        let stubs = [("ZwA".to_string(), "NtA".to_string()), ("ZwB".to_string(), "NtB".to_string())];
        let asm = syscall_stubs_asm(&stubs);
        let stub = |nt: &str, n: u32| {
            format!(
                ".p2align 5\n.globl minwine_sys_{nt}\n.def minwine_sys_{nt}; .scl 2; .type 32; .endef\n\
                 minwine_sys_{nt}:\n.byte 0x4C, 0x8B, 0xD1, 0xB8\n.long {n}\njmp {nt}\n.byte 0x0F, 0x1F, 0x44, 0x00, \
                 0x00, 0x0F, 0x05, 0xC3, 0xCD, 0x2E, 0xC3, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00\n"
            )
        };
        assert!(asm.contains(&format!(".section .text$zw,\"xr\"\n{}{}", stub("NtA", 0), stub("NtB", 1))), "{asm}");
        for line in [
            ".ascii \" -export:NtA=minwine_sys_NtA\"",
            ".ascii \" -export:ZwA=minwine_sys_NtA\"",
            ".ascii \" -export:NtB=minwine_sys_NtB\"",
            ".ascii \" -export:ZwB=minwine_sys_NtB\"",
        ] {
            assert!(asm.lines().any(|l| l == line), "{line}");
        }
        assert!(!asm.contains('{') && !asm.contains('}'), "global_asm! would read a brace as a placeholder");
        // 4 + 4 + 5 (the jmp) + the tail: one stub fills its 32 bytes.
        assert_eq!(4 + 4 + 5 + STUB_TAIL.len(), 32);
        assert_eq!(syscall_stubs_asm(&[]).lines().count(), 1);
    }

    #[test]
    fn import_defs_mark_the_intrinsics_data() {
        let def = "LIBRARY ucrtbase.dll\nEXPORTS\n; memcpy\nmalloc\nmemcpy = memcpy\nmemset\nstrlen @7 ; x\nmemcpy_s\nfree = HeapFree\nbcmp DATA\n";
        assert_eq!(
            import_def(def),
            "LIBRARY ucrtbase.dll\nEXPORTS\n; memcpy\nmalloc\nmemcpy = memcpy DATA\nmemset DATA\nstrlen @7 DATA\nmemcpy_s\nfree = HeapFree\nbcmp DATA\n"
        );
        assert_eq!(import_def("LIBRARY memcpy\nEXPORTS\nmemcmp\n"), "LIBRARY memcpy\nEXPORTS\nmemcmp DATA\n");
    }

    #[test]
    fn the_intrinsics_are_guest_commons_globals() {
        let src = include_str!("../../guest-common/src/intrinsics.rs");
        let mut globals: Vec<&str> =
            src.lines().filter_map(|l| l.trim().strip_prefix(".globl ")).map(str::trim).collect();
        let mut listed = INTRINSICS.to_vec();
        globals.sort_unstable();
        listed.sort_unstable();
        assert_eq!(globals, listed);
    }

    #[test]
    fn extracts_explicit_ordinals() {
        let def = "LIBRARY oleaut32.dll\nEXPORTS\nSysAllocString @2\nVariantInit @8 ; x\nFoo = Bar @3\nPlain\nEx @100 NONAME\n";
        assert_eq!(
            ordinals(def),
            vec![
                ("SysAllocString".to_string(), 2, false),
                ("VariantInit".to_string(), 8, false),
                ("Ex".to_string(), 100, true)
            ]
        );
        let asm = forwarders_asm(&[], &ordinals(def));
        assert!(asm.contains(".ascii \" -export:SysAllocString,@2\""));
        assert!(asm.contains(".ascii \" -export:Ex,@100,NONAME\""));
    }

    #[test]
    fn version_scripts_carry_the_version_and_the_names() {
        let v = VersionInfo { version: [14, 52, 37025, 0], file_name: "msvcp140.dll", description: "C++ library" };
        let rc = version_rc(&v);
        assert!(rc.starts_with("1 VERSIONINFO\nFILEVERSION 14,52,37025,0\nPRODUCTVERSION 14,52,37025,0\n"));
        for line in [
            "      VALUE \"FileVersion\", \"14.52.37025.0\"",
            "      VALUE \"ProductVersion\", \"14.52.37025.0\"",
            "      VALUE \"OriginalFilename\", \"msvcp140.dll\"",
            "      VALUE \"FileDescription\", \"C++ library\"",
            "    VALUE \"Translation\", 0x409, 1200",
            "FILETYPE 0x2",
        ] {
            assert!(rc.lines().any(|l| l == line), "{line}");
        }
        assert_eq!(nt_types::redist::VC_RUNTIME, [14, 52, 37025, 0], "D855");
    }

    #[test]
    #[should_panic(expected = "version string")]
    fn version_scripts_refuse_a_quote() {
        version_rc(&VersionInfo { version: [1, 0, 0, 0], file_name: "a\".dll", description: "" });
    }
}
