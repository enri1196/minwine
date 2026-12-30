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
//!    (D498). A name the crate's `imports!` blocks take from one DLL is left
//!    out of the others' libraries ([`import_lib_def`], D1272).
//! 3. sets the entry point, the fixed preferred base and deterministic
//!    linking.
//!
//! When the target is not Windows (a host `cargo check` of the guest
//! sources), only step 1 runs, so the crates still type-check.

use std::collections::{BTreeMap, BTreeSet};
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
    import_entries_asm_for(def, prefix, false)
}

/// [`import_entries_asm`] for the x64 (`x86 = false`) or the i686 build
/// (D1126, D1127). On i686 a C symbol carries a leading underscore, so the
/// label is `_<prefix>Name` and the jump goes through `__imp__Name`.
pub fn import_entries_asm_for(def: &str, prefix: &str, x86: bool) -> String {
    let mut s = String::from("// generated by guest-build from exports.def (D860)\n.text\n");
    for (name, target) in forwarders(def) {
        if target.strip_prefix(prefix) != Some(name.as_str()) {
            continue;
        }
        let label = if x86 { format!("_{target}") } else { target.clone() };
        let _ = writeln!(s, ".globl {label}");
        let _ = writeln!(s, ".def {label}; .scl 2; .type 32; .endef");
        s.push_str(".p2align 4\n");
        let _ = writeln!(s, "{label}:");
        if x86 {
            let _ = writeln!(s, "jmp dword ptr [__imp__{name}]");
        } else {
            let _ = writeln!(s, "jmp qword ptr [rip + __imp_{name}]");
        }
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
    let mut def = std::fs::read_to_string(&def_path).unwrap_or_else(|e| panic!("{}: {e}", def_path.display()));
    if is_x86() {
        // `configure` left out the entries of functions the imported DLLs'
        // i686 builds lack (D1129); so does the assembly.
        let absent = std::fs::read_to_string(out.join("x86-absent-imports.txt")).expect("configure runs first");
        let absent: BTreeSet<&str> = absent.lines().collect();
        let gone = |l: &str| {
            let code = l.split(';').next().unwrap_or("");
            let Some((name, target)) = code.split_once('=') else { return false };
            let (name, target) = (name.trim(), target.split_whitespace().next().unwrap_or(""));
            target.strip_suffix(name).is_some_and(|p| p.ends_with('_')) && absent.contains(name)
        };
        def = def.lines().filter(|l| !gone(l)).map(|l| format!("{l}\n")).collect();
    }
    std::fs::write(out.join("entries.s"), import_entries_asm_for(&def, prefix, is_x86())).expect("write entries.s");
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
    let (mut fwds, mut ords) = (forwarders(&def), ordinals(&def));
    if is_x86() {
        // `exports32.def`'s own forwarders (D1150): the x86-only names the C
        // runtimes forward to ntdll.
        let def32 = manifest.join("exports32.def");
        println!("cargo:rerun-if-changed={}", def32.display());
        fwds.extend(forwarders(&format!("EXPORTS\n{}", std::fs::read_to_string(def32).unwrap_or_default())));
        // An alias or ordinal export of a function the i686 build leaves
        // out would be an undefined symbol; the export is simply missing
        // from the 32-bit DLL instead (D1127). So is an import entry
        // (`Name = k32_Name`, D860) of a function an imported DLL's i686
        // build leaves out (D1129).
        let gated = x86_absent(&manifest);
        let dep_gated: BTreeSet<String> =
            dll.imports.iter().flat_map(|dep| x86_absent(&manifest.join("..").join(dep))).collect();
        fwds.retain(|(name, target)| {
            let target = target.split(',').next().unwrap_or("");
            if let Some((dll, name)) = target.split_once('.') {
                // A forwarder to what our other DLL's i686 build leaves out,
                // as x64's `__C_specific_handler` (D1150).
                let dep = manifest.join("..").join(dll);
                return !dep.is_dir() || !x86_absent_of(dll, &dep).contains(name);
            }
            let entry = target.strip_suffix(name.as_str()).is_some_and(|p| p.ends_with('_'));
            !gated.contains(target) && !(entry && dep_gated.contains(name))
        });
        ords.retain(|(name, _, _)| !gated.contains(name));
        std::fs::write(out.join("x86-absent-imports.txt"), dep_gated.into_iter().collect::<Vec<_>>().join("\n"))
            .expect("write x86-absent-imports.txt");
    }
    // The stubs are x64 code; a 32-bit `Zw*` stays an alias (D1126).
    if with_syscall_stubs && !is_x86() {
        let stubs = syscall_stubs(&def);
        fwds.retain(|(name, _)| !stubs.iter().any(|(zw, _)| zw == name));
        std::fs::write(out.join("syscall_stubs.s"), syscall_stubs_asm(&stubs)).expect("write syscall_stubs.s");
    }
    std::fs::write(out.join("forwarders.s"), forwarders_asm(&fwds, &ords)).expect("write forwarders.s");
    if is_x86() && manifest.join(CXX_TABLE).is_file() {
        cxx_entries(&manifest, &out);
    }

    if !env("TARGET").contains("windows") {
        return;
    }
    link_imports(&manifest, &out, dll.imports);
    // On i686 the linker adds the C underscore to the entry's name, which
    // `dll_entry!` defines as `_DllMainCRTStartup` (D1127).
    let base = if is_x86() { x86_image_base(dll.image_base) } else { dll.image_base };
    for arg in [
        "-nostdlib".to_string(),
        "-Wl,--entry=DllMainCRTStartup".into(),
        PAGE_ALIGNED.into(),
        format!("-Wl,--image-base={base:#x}"),
        "-Wl,--no-insert-timestamp".into(),
    ] {
        println!("cargo:rustc-cdylib-link-arg={arg}");
    }
}

/// The x86 names of a DLL's C++ exports, which `cargo xtask cxx-names`
/// generates from its `exports.def`, and the conventions of the functions
/// whose names do not state them (D1175).
const CXX_TABLE: &str = "exports.x86.tsv";
const CXX_SIGNATURES: &str = "signatures.x86.def";

/// The x86 entry of one function of a C++ DLL (D1175).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CxxFunction {
    /// Its x64 name ([`CXX_TABLE`]), or its `module::function` in the crate
    /// ([`CXX_SIGNATURES`]).
    pub function: String,
    /// The name it is exported by; `None` for one only a table names.
    pub export: Option<String>,
    /// `__thiscall`, not `__cdecl`.
    pub thiscall: bool,
    pub result: String,
    /// The arguments but `this`.
    pub args: Vec<String>,
}

/// The functions of a [`CXX_TABLE`]; its data objects are left out.
pub fn cxx_table(table: &str) -> Vec<CxxFunction> {
    let mut out = Vec::new();
    for line in table.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let [x64, x86, kind, result, args] = f[..] else { panic!("{CXX_TABLE}: {line:?}") };
        if kind != "data" {
            out.push(CxxFunction {
                function: x64.to_string(),
                export: Some(x86.to_string()),
                thiscall: kind == "thiscall",
                result: result.to_string(),
                args: args.split(',').filter(|a| !a.is_empty()).map(String::from).collect(),
            });
        }
    }
    out
}

/// The functions of a [`CXX_SIGNATURES`]: `module::function convention
/// result(arguments)`. A `cdecl` one is a C export, under its own name.
pub fn cxx_signatures(def: &str) -> Vec<CxxFunction> {
    let mut out = Vec::new();
    for line in def.lines().map(|l| l.split(';').next().unwrap_or("").trim()).filter(|l| !l.is_empty()) {
        let bad = || -> ! { panic!("{CXX_SIGNATURES}: {line:?}") };
        let f: Vec<&str> = line.split_whitespace().collect();
        let [path, kind @ ("cdecl" | "thiscall"), signature] = f[..] else { bad() };
        let Some((_, name)) = path.split_once("::") else { bad() };
        let Some((result, args)) = signature.strip_suffix(')').and_then(|s| s.split_once('(')) else { bad() };
        out.push(CxxFunction {
            function: path.to_string(),
            export: (kind == "cdecl").then(|| name.to_string()),
            thiscall: kind == "thiscall",
            result: result.to_string(),
            args: args.split(',').filter(|a| !a.is_empty()).map(String::from).collect(),
        });
    }
    out
}

/// The `module::function` under each attribute `export_name = "<x64>"` of
/// the modules' sources.
fn cxx_paths(modules: &[(String, String)]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (module, src) in modules {
        for (i, _) in src.match_indices("export_name = \"") {
            let rest = &src[i + "export_name = \"".len()..];
            let Some((name, rest)) = rest.split_once('"') else { continue };
            // The item it is on: the next line that is no comment, no
            // attribute and no end of one rustfmt broke up.
            let item = rest.lines().skip(1).map(str::trim).find(|l| !l.starts_with(['#', '/', ')']));
            if let Some(f) = item.and_then(|l| fn_names(l).next()) {
                out.insert(name.to_string(), format!("{module}::{f}"));
            }
        }
    }
    out
}

/// The Rust type of an x86 argument or result.
fn cxx_type(value: &str) -> String {
    let ty = match value {
        "void" => "()",
        "ptr" | "uint" => "u32",
        "int" => "i32",
        "byte" => "u8",
        "half" => "u16",
        "short" => "i16",
        "long" => "i64",
        "float" => "f32",
        "double" => "f64",
        class => {
            let bytes: usize = class.parse().unwrap_or_else(|_| panic!("unknown x86 argument {class:?}"));
            return format!("Class<{}>", bytes / 4);
        }
    };
    ty.to_string()
}

/// The x86 entries of the functions as Rust source (D1175), which the crate
/// includes as its module `x86`: for each `crate::<module>::<function>` a
/// function of the same path under `x86`, with the convention and the types
/// the table states, which calls it. The Rust function is the x64 one, with
/// its own types, which `guest_common::entry32` makes of the slots (D1349),
/// and a class by value the address of the callee's copy: on x86 that copy
/// is the argument itself.
pub fn cxx_rs(functions: &[CxxFunction], paths: &BTreeMap<String, String>) -> String {
    let mut modules: BTreeMap<&str, String> = BTreeMap::new();
    for f in functions {
        let path = if f.function.starts_with('?') {
            paths.get(&f.function).unwrap_or_else(|| panic!("no function has export_name {:?}", f.function))
        } else {
            &f.function
        };
        let (module, name) = path.split_once("::").expect("module::function");
        let s = modules.entry(module).or_default();
        let (mut params, mut args) = (Vec::new(), Vec::new());
        if f.thiscall {
            params.push("this: u32".to_string());
            args.push("arg(this)".to_string());
        }
        for (i, a) in f.args.iter().enumerate() {
            let ty = cxx_type(a);
            if ty.starts_with("Class") {
                params.push(format!("mut a{i}: {ty}"));
                args.push(format!("arg((&raw mut a{i}) as u32)"));
            } else {
                params.push(format!("a{i}: {ty}"));
                args.push(format!("arg(a{i})"));
            }
        }
        if let Some(e) = &f.export {
            let _ = writeln!(s, "    #[unsafe(export_name = \"{e}\")]");
        }
        let abi = if f.thiscall { "thiscall" } else { "C" };
        let call = format!("crate::{path}({})", args.join(", "));
        let body = if f.result == "void" { format!("{call};") } else { format!("ret({call})") };
        let _ = writeln!(
            s,
            "    pub extern \"{abi}\" fn {name}({}) -> {} {{ {body} }}",
            params.join(", "),
            cxx_type(&f.result)
        );
    }
    let mut s = String::from(
        "// Generated by guest-build from exports.x86.tsv and signatures.x86.def (D1175)\n\
         /// A class by value: its words on the stack.\n\
         #[repr(C)]\npub struct Class<const WORDS: usize>([u32; WORDS]);\n",
    );
    for (module, body) in modules {
        let _ = writeln!(
            s,
            "pub mod {module} {{\n    use super::Class;\n    use guest_common::entry32::{{arg, ret}};\n{body}}}"
        );
    }
    s
}

/// The linker directives for the x86 names of `table`, as a Rust item. LLVM
/// writes a name that starts with `?` as it is, but rustc 1.100 lists it for
/// the linker with the underscore of a C name; that spelling gets the symbol
/// as its fallback.
pub fn cxx_directives_rs(table: &str) -> String {
    let mut s = String::from("core::arch::global_asm!(\n    \".section .drectve,\\\"yni\\\"\",\n");
    for line in table.lines().filter(|l| !l.starts_with('#')) {
        let name = line.split('\t').nth(1).unwrap_or_else(|| panic!("{CXX_TABLE}: {line:?}"));
        let _ = writeln!(s, "    \".ascii \\\" -alternatename:_{name}={name}\\\"\",");
    }
    s.push_str("    \".text\",\n);\n");
    s
}

/// Write [`cxx_rs`] and [`cxx_directives_rs`] of the crate to
/// `$OUT_DIR/cxx_x86.rs`. A name only one of the lists and the sources has
/// fails the build.
fn cxx_entries(manifest: &Path, out: &Path) {
    let read = |name: &str| {
        let path = manifest.join(name);
        println!("cargo:rerun-if-changed={}", path.display());
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    };
    println!("cargo:rerun-if-changed={}", manifest.join("src").display());
    let table = read(CXX_TABLE);
    let mut functions = cxx_table(&table);
    functions.extend(cxx_signatures(&read(CXX_SIGNATURES)));
    let mut modules = Vec::new();
    for e in std::fs::read_dir(manifest.join("src")).expect("the crate's src").flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "rs") {
            let module = p.file_stem().expect("a file name").to_string_lossy().into_owned();
            modules.push((module, std::fs::read_to_string(&p).unwrap_or_default()));
        }
    }
    let paths = cxx_paths(&modules);
    for name in paths.keys() {
        assert!(
            !name.starts_with('?') || functions.iter().any(|f| f.function == *name),
            "{name} is not in {CXX_TABLE}: add it to exports.def and run `cargo xtask cxx-names`"
        );
    }
    let rs = cxx_rs(&functions, &paths) + &cxx_directives_rs(&table);
    std::fs::write(out.join("cxx_x86.rs"), rs).expect("write cxx_x86.rs");
}

/// [`x86_absent`] of the guest DLL `dll` at `dir`, computed once: a DLL's
/// forwarders name few others, many times.
fn x86_absent_of(dll: &str, dir: &Path) -> BTreeSet<String> {
    static KNOWN: std::sync::Mutex<BTreeMap<String, BTreeSet<String>>> = std::sync::Mutex::new(BTreeMap::new());
    let mut known = KNOWN.lock().unwrap();
    known.entry(dll.to_string()).or_insert_with(|| x86_absent(dir)).clone()
}

/// The marker that compiles a module out of the i686 build (D1127).
const X86_GATE: &str = "#[cfg(not(target_arch = \"x86\"))]";

/// The functions the i686 build leaves out (D1127): every `fn` and every
/// `.globl` label defined in a module that the crate root (`lib_rs`)
/// declares right after [`X86_GATE`]. `read_module` gives a module's source, its submodules'
/// included.
pub fn x86_gated_functions(lib_rs: &str, read_module: impl Fn(&str) -> String) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut gated = false;
    for line in lib_rs.lines() {
        let line = line.trim();
        if is_gate(line) {
            gated = true;
            continue;
        }
        if gated {
            let decl = line.strip_prefix("pub(crate) ").or_else(|| line.strip_prefix("pub ")).unwrap_or(line);
            if let Some(name) = decl.strip_prefix("mod ").and_then(|m| m.strip_suffix(';')) {
                let src = read_module(name.trim());
                out.extend(fn_names(&src));
                out.extend(asm_labels(&src));
            }
        }
        gated = false;
    }
    out
}

/// The functions the i686 build of the guest crate at `dir` leaves out
/// (D1127, D1129): those of its gated modules ([`x86_gated_functions`]) and
/// each `fn` an [`X86_GATE`] line marks itself, past other attributes and
/// comments, less those a module only the i686 build has defines, and the
/// aliases of what is left out.
pub fn x86_absent(dir: &Path) -> BTreeSet<String> {
    let src = dir.join("src");
    println!("cargo:rerun-if-changed={}", src.display());
    let lib = std::fs::read_to_string(src.join("lib.rs")).unwrap_or_default();
    let mut out = x86_gated_functions(&lib, |m| module_source(&src, m));
    out.extend(x86_gated_items(&crate_sources(&src)));
    // A macro can define an export (kernelbase's `local_family!(GlobalAlloc,
    // …)`): an `exports.def` name a gated module names is left out too,
    // unless a ported module defines it.
    let def = std::fs::read_to_string(dir.join("exports.def")).unwrap_or_default();
    let own: BTreeSet<&str> = def
        .lines()
        .map(|l| l.split(';').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty() && !l.contains('=') && !l.starts_with("LIBRARY") && !l.starts_with("EXPORTS"))
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    let (gated_src, ported_src) = split_sources(&lib, |m| module_source(&src, m));
    let ported: BTreeSet<String> = fn_names(&ported_src).chain(asm_labels(&ported_src)).collect();
    for word in gated_src.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if own.contains(word) && !ported.contains(word) {
            out.insert(word.to_string());
        }
    }
    // A module only the i686 build has (ntdll's `wow64`) defines some of
    // them again.
    let mut x86_only = false;
    for line in lib.lines().map(str::trim) {
        if line == "#[cfg(target_arch = \"x86\")]" {
            x86_only = true;
            continue;
        }
        if x86_only {
            let decl = line.strip_prefix("pub(crate) ").or_else(|| line.strip_prefix("pub ")).unwrap_or(line);
            if let Some(name) = decl.strip_prefix("mod ").and_then(|m| m.strip_suffix(';')) {
                let module = module_source(&src, name.trim());
                for f in fn_names(&module) {
                    out.remove(&f);
                }
                // Its assembly's labels too, undecorated (`_RtlUnwind@16`,
                // ntdll's x86 `except32`, D1131).
                for label in asm_labels(&module) {
                    out.remove(undecorated(&label));
                }
            }
        }
        x86_only = false;
    }
    // The frame handlers that `vcruntime_eh::assembly!` has for the i686 build
    // (D1150), which msvcr80.dll forwards to msvcrt.dll (D1637).
    if crate_sources(&src).contains("vcruntime_eh::assembly!") {
        for name in ["__CxxFrameHandler", "__CxxFrameHandler2", "__CxxFrameHandler3"] {
            out.remove(name);
        }
    }
    // The x86 intrinsics have no stack probe (D11): ntdll's `__chkstk`, the
    // x64 one's name (D103), is left out with it.
    out.insert("___chkstk_ms".to_string());
    // An alias (`lstrcat = lstrcatA`) of a function left out is left out.
    let aliases: Vec<(String, String)> = forwarders(&def)
        .into_iter()
        .filter(|(_, t)| !t.contains('.') && out.contains(t.split(',').next().unwrap_or("")))
        .collect();
    out.extend(aliases.into_iter().map(|(name, _)| name));
    out
}

/// An i686 symbol without its C decoration: `_Name@16` and `_Name` are `Name`.
fn undecorated(label: &str) -> &str {
    let name = label.strip_prefix('_').unwrap_or(label);
    match name.rsplit_once('@') {
        Some((n, d)) if !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()) => n,
        _ => name,
    }
}

/// Whether the trimmed `line` is [`X86_GATE`], a trailing comment allowed.
fn is_gate(line: &str) -> bool {
    line.strip_prefix(X86_GATE).is_some_and(|rest| rest.trim().is_empty() || rest.trim().starts_with("//"))
}

/// The sources of the modules the crate root (`lib_rs`) gates out of the
/// i686 build, and of the root and the rest, which it keeps.
fn split_sources(lib_rs: &str, read_module: impl Fn(&str) -> String) -> (String, String) {
    let (mut gated_src, mut ported_src) = (String::new(), String::from(lib_rs));
    let mut gated = false;
    for line in lib_rs.lines().map(str::trim) {
        if is_gate(line) {
            gated = true;
            continue;
        }
        let decl = line.strip_prefix("pub(crate) ").or_else(|| line.strip_prefix("pub ")).unwrap_or(line);
        if let Some(name) = decl.strip_prefix("mod ").and_then(|m| m.strip_suffix(';')) {
            let text = read_module(name.trim());
            if gated { &mut gated_src } else { &mut ported_src }.push_str(&text);
        }
        if !line.starts_with("#[") {
            gated = false;
        }
    }
    (gated_src, ported_src)
}

/// The functions of `src` an [`X86_GATE`] line marks one by one.
pub fn x86_gated_items(src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut lines = src.lines().map(str::trim);
    while let Some(line) = lines.next() {
        if !is_gate(line) {
            continue;
        }
        for next in lines.by_ref() {
            if next.starts_with("#[") || next.starts_with("//") || next.is_empty() {
                continue;
            }
            if !next.contains("mod ") {
                out.extend(fn_names(next).take(1));
            }
            break;
        }
    }
    out
}

/// The names after each `fn ` in `src`.
fn fn_names(src: &str) -> impl Iterator<Item = String> + '_ {
    let b = src.as_bytes();
    src.match_indices("fn ").filter_map(move |(i, _)| {
        if i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_') {
            return None;
        }
        let name: String = src[i + 3..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        (!name.is_empty()).then_some(name)
    })
}

/// The `.globl` labels of `src`'s assembly (an alias can name one: kernelbase's
/// `DebugBreak = kb_DebugBreak`).
fn asm_labels(src: &str) -> impl Iterator<Item = String> + '_ {
    src.lines().filter_map(|l| {
        let l = l.trim().trim_start_matches('"');
        let name = l.strip_prefix(".globl ")?;
        Some(name.trim_end_matches([',', '"']).trim().to_string())
    })
}

/// Module `name`'s source under `src`: `name.rs` and every file under
/// `name/`.
fn module_source(src: &Path, name: &str) -> String {
    let mut text = std::fs::read_to_string(src.join(format!("{name}.rs"))).unwrap_or_default();
    let mut dirs = vec![src.join(name)];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                text.push_str(&std::fs::read_to_string(&p).unwrap_or_default());
            }
        }
    }
    text
}

/// Every `.rs` file under `src`, concatenated.
fn crate_sources(src: &Path) -> String {
    println!("cargo:rerun-if-changed={}", src.display());
    let mut text = String::new();
    let mut dirs = vec![src.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                text.push_str(&std::fs::read_to_string(&p).unwrap_or_default());
                text.push('\n');
            }
        }
    }
    text
}

/// The stdcall argument bytes of each function the `imports!` blocks of
/// `src` declare from `lib` (`"minwine_kernelbase"`), as i686 passes them:
/// 8 for a `u64`, `i64` or `f64` parameter, 4 for any other (D1129).
pub fn x86_import_decorations(src: &str, lib: &str) -> BTreeMap<String, u32> {
    let mut out = BTreeMap::new();
    let lib = format!("\"{lib}\",");
    let mut rest = src;
    while let Some(i) = rest.find("imports!") {
        rest = &rest[i + "imports!".len()..];
        let Some(block) = rest.trim_start().strip_prefix('{').and_then(|b| b.trim_start().strip_prefix(lib.as_str()))
        else {
            continue;
        };
        // The block ends at the first `}` that starts a line.
        let end = block.find("\n}").unwrap_or(block.len());
        let body = &block[..end];
        for decl in body.split(';') {
            let Some(f) = decl.find("fn ") else { continue };
            let decl = &decl[f + 3..];
            let Some(open) = decl.find('(') else { continue };
            let name = decl[..open].trim().to_string();
            // The list ends at the parenthesis that closes it: a type of
            // more than one token has its own around it (D1349).
            let mut depth = 0;
            let close = decl[open..]
                .find(|c| {
                    depth += i32::from(c == '(') - i32::from(c == ')');
                    depth == 0
                })
                .map_or(decl.len(), |c| open + c);
            let mut depth = 0;
            let n: u32 = decl[open + 1..close]
                .split(|c| {
                    depth += i32::from(c == '(') - i32::from(c == ')');
                    depth == 0 && c == ','
                })
                .filter_map(|p| p.split_once(':').map(|(_, t)| t.trim()))
                .map(|t| if matches!(t, "u64" | "i64" | "f64") { 8 } else { 4 })
                .sum();
            out.insert(name, n);
        }
        rest = &block[end..];
    }
    out
}

/// The functions the `imports!` blocks of `src` declare, by the library the
/// block names (`minwine_kernelbase`), `cdecl` blocks included.
fn declared_imports(src: &str) -> BTreeMap<String, BTreeSet<String>> {
    // A `//` in a string only cuts that line short, which no block has.
    let code: String = src.lines().flat_map(|l| [l.split("//").next().unwrap_or(""), "\n"]).collect();
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for block in code.split("imports!").skip(1) {
        let Some(block) = block.trim_start().strip_prefix('{').map(str::trim_start) else { continue };
        let block = block.strip_prefix("cdecl").unwrap_or(block).trim_start();
        let Some((lib, body)) = block.strip_prefix('"').and_then(|b| b.split_once('"')) else { continue };
        let body = body.split('}').next().unwrap_or("");
        out.entry(lib.to_string()).or_default().extend(fn_names(body));
    }
    out
}

/// The definition file of the import library `minwine_<dep>` for a crate
/// whose sources are `src`: [`import_def`] of the `exports.def` `def` of
/// `dep`, less
///
/// - each name that `src`'s `imports!` blocks declare from another library
///   and not from this one (D1272). The linker takes a name from the first
///   library that has it, so without this the order of the blocks, not the
///   library a block names, decided where a function that two DLLs export
///   (`_errno` of ucrtbase and ntdll) came from. A name in no block stays in
///   every library that has it. Only the crate's own `src` is read (D1283):
///   for a block in a crate it links (dinput-core, display-class,
///   machine-roots, xinput-legacy), the order of the libraries still
///   decides. A `cfg` is not looked at, so a block that this build leaves
///   out counts like any other;
/// - for an i686 build, `x86_absent`: the functions `dep`'s i686 build leaves
///   out ([`x86_absent`]), so that an import of one is a link error, as it is
///   on x64 (D1129). It is `None` on x64.
///
/// rustc refers to an i686 `stdcall` import as `__imp__Name@N`, and the SDK
/// import libraries rustc's target links by default (`-lkernel32`) have that
/// exact symbol, so an undecorated one of ours would lose to them. The i686
/// library therefore gets `Name@N` too for each import the blocks declare;
/// `-k` keeps the DLL's import name undecorated (D1129).
pub fn import_lib_def(def: &str, dep: &str, src: &str, x86_absent: Option<&BTreeSet<String>>) -> String {
    let lib = format!("minwine_{dep}");
    let declared = declared_imports(src);
    let own = declared.get(&lib);
    let elsewhere: BTreeSet<&str> = declared
        .iter()
        .filter(|(other, _)| **other != lib)
        .flat_map(|(_, names)| names)
        .filter(|name| !own.is_some_and(|own| own.contains(*name)))
        .map(String::as_str)
        .collect();
    let mut out = String::new();
    for line in import_def(def).lines() {
        let code = line.split(';').next().unwrap_or("");
        let mut words = code.split(|c: char| c.is_whitespace() || c == '=').filter(|w| !w.is_empty());
        let taken = words.clone().next().is_some_and(|name| elsewhere.contains(name));
        if taken || x86_absent.is_some_and(|absent| words.any(|w| absent.contains(w))) {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    if let Some(absent) = x86_absent {
        for (name, n) in x86_import_decorations(src, &lib) {
            if !absent.contains(&name) {
                let _ = writeln!(out, "{name}@{n}");
            }
        }
    }
    out
}

/// Whether the crate is being built for i686 (the 32-bit set, D1126).
fn is_x86() -> bool {
    std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|a| a == "x86")
}

/// The first 64-bit guest DLL base (`docs/abi.md`); the bases go up in
/// 16 MiB slots from it.
const X64_FIRST_BASE: u64 = 0x3FF8_0000_0000;

/// The i686 preferred base of the DLL whose x64 base is `x64` (D1126): slot
/// `k` of the x64 table becomes the `k`th 4 MiB slot from `0x7000_0000` up,
/// below the fast-sync arena; past slot 63 the slots continue downward from
/// `0x7000_0000`. Every guest DLL is relocatable, so a larger image only
/// costs a relocation.
pub fn x86_image_base(x64: u64) -> u64 {
    let k = (x64 - X64_FIRST_BASE) / 0x100_0000;
    if k < 63 { 0x7000_0000 + k * 0x40_0000 } else { 0x7000_0000 - (k - 62) * 0x40_0000 }
}

/// Per-program settings: a guest `.exe` minwine installs (D837's
/// `steam.exe`), a console program entered at `mainCRTStartup`.
#[derive(Debug)]
pub struct Exe {
    /// Preferred image base; must match `docs/abi.md`. An i686 build has
    /// Windows' default for programs, 0x400000 (D1139).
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
        format!("-Wl,--image-base={:#x}", if is_x86() { 0x40_0000 } else { exe.image_base }),
        "-Wl,--no-insert-timestamp".into(),
    ] {
        println!("cargo:rustc-link-arg-bins={arg}");
    }
}

/// The import libraries of `imports` (sibling crates' `exports.def`) and
/// the empty libgcc archives, in `out`, which joins the link search path.
fn link_imports(manifest: &Path, out: &Path, imports: &[&str]) {
    // Prints the `rerun-if-changed` of the sources, whose blocks the
    // libraries depend on.
    let src = crate_sources(&manifest.join("src"));
    for dep in imports {
        let dep_def = manifest.join("..").join(dep).join("exports.def");
        println!("cargo:rerun-if-changed={}", dep_def.display());
        let text = std::fs::read_to_string(&dep_def).unwrap_or_else(|e| panic!("{}: {e}", dep_def.display()));
        let absent = is_x86().then(|| x86_absent(&manifest.join("..").join(dep)));
        let def = import_lib_def(&text, dep, &src, absent.as_ref());
        let filtered = out.join(format!("minwine_{dep}.def"));
        std::fs::write(&filtered, def).expect("write import def");
        import_lib(&filtered, &out.join(format!("libminwine_{dep}.a")));
    }
    // rustc's x86_64-pc-windows-gnu target always adds `-lgcc_eh -lgcc`,
    // which llvm-mingw does not ship. Empty archives satisfy the flags; a
    // real dependency on libgcc still fails as an undefined symbol (D16).
    for lib in ["libgcc.a", "libgcc_eh.a"] {
        std::fs::write(out.join(lib), EMPTY_ARCHIVE).expect("write empty archive");
    }
    if is_x86() {
        // The i686 target also always adds `-luser32 -lkernel32`. Their SDK
        // import libraries define the decorated `__imp__Name@N` of an
        // import ours leave out on purpose (a function the i686 build of
        // the other DLL lacks), which would bind it to Windows' DLL instead
        // of failing the link (D1129). Empty archives here, first on the
        // search path, shadow them.
        for lib in ["libkernel32.a", "libuser32.a"] {
            std::fs::write(out.join(lib), EMPTY_ARCHIVE).expect("write empty archive");
        }
    }
    println!("cargo:rustc-link-search=native={}", out.display());
}

fn import_lib(def: &Path, lib: &Path) {
    let tools: Vec<String> = match std::env::var("DLLTOOL") {
        Ok(t) => vec![t],
        Err(_) if is_x86() => vec!["i686-w64-mingw32-dlltool".into(), "llvm-dlltool".into()],
        Err(_) => vec!["x86_64-w64-mingw32-dlltool".into(), "llvm-dlltool".into()],
    };
    let machine = if is_x86() { "i386" } else { "i386:x86-64" };
    for tool in &tools {
        let mut cmd = Command::new(tool);
        cmd.args(["-m", machine, "-d"]).arg(def).arg("-l").arg(lib);
        if is_x86() {
            cmd.arg("-k");
        }
        match cmd.status() {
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
            .args(["--no-preprocess", "-F", if is_x86() { "pe-i386" } else { "pe-x86-64" }, "-O", "coff", "-i"])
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
    #[test]
    fn x86_gated_functions_are_those_of_gated_modules() {
        let lib = "pub mod stubs;\n#[cfg(not(target_arch = \"x86\"))]\npub mod except;\nmod ptr;\n";
        let gated = x86_gated_functions(lib, |m| {
            match m {
            "except" => "pub extern \"system\" fn NtContinue(c: u64) {}\nfn helper() {}\nlet f = cfn x;\n    \".globl kb_DebugBreak\",".into(),
            _ => "fn NtClose() {}".into(),
        }
        });
        assert_eq!(gated.into_iter().collect::<Vec<_>>(), ["NtContinue", "helper", "kb_DebugBreak"]);
    }

    const TABLE: &str = "# x64, x86, convention, result, arguments\n\
        ?f@C@@QEAAHD@Z\t?f@C@@QAEHD@Z\tthiscall\tint\tbyte\n\
        ?g@@YAXVfpos@@@Z\t?g@@YAXVfpos@@@Z\tcdecl\tvoid\t24\n\
        ?d@@3HA\t?d@@3HA\tdata\tvoid\t\n";

    /// A C++ export's x86 entry (D1175) has the convention and the types of
    /// the table, and passes a class by value as the address of its copy.
    #[test]
    fn a_cxx_entry_calls_the_function_under_its_x64_name() {
        let src = "#[cfg_attr(not(target_arch = \"x86\"), unsafe(export_name = \"?f@C@@QEAAHD@Z\"))]\n\
            // A comment.\n#[inline]\npub extern \"C\" fn f(this: u64, c: u8) -> i32 {\n\
            #[cfg_attr(\n    not(target_arch = \"x86\"),
    unsafe(
        export_name = \"?g@@YAXVfpos@@@Z\"
    )\n)]\npub extern \"C\" fn g(pos: u64) {";
        let paths = cxx_paths(&[("m".to_string(), src.to_string())]);
        let mut functions = cxx_table(TABLE);
        assert_eq!(functions.len(), 2, "a data object has no entry");
        functions.extend(cxx_signatures(
            "; a comment\nm::del thiscall ptr(uint) ; a vftable's\nm::_Exp cdecl short(ptr,double)\n",
        ));
        let rs = cxx_rs(&functions, &paths);
        for line in [
            "    #[unsafe(export_name = \"?f@C@@QAEHD@Z\")]\n    pub extern \"thiscall\" fn f(this: u32, a0: u8) -> i32 { ret(crate::m::f(arg(this), arg(a0))) }\n",
            "    pub extern \"C\" fn g(mut a0: Class<6>) -> () { crate::m::g(arg((&raw mut a0) as u32)); }\n",
            // Only a table names it: not exported.
            "}\n    pub extern \"thiscall\" fn del(this: u32, a0: u32) -> u32 { ret(crate::m::del(arg(this), arg(a0))) }\n",
            "    #[unsafe(export_name = \"_Exp\")]\n    pub extern \"C\" fn _Exp(a0: u32, a1: f64) -> i16 { ret(crate::m::_Exp(arg(a0), arg(a1))) }\n",
        ] {
            assert!(rs.contains(line), "{line}\nis not in\n{rs}");
        }
    }

    #[test]
    #[should_panic(expected = "no function has export_name")]
    fn a_cxx_name_without_a_function_fails_the_build() {
        cxx_rs(&cxx_table(TABLE), &BTreeMap::new());
    }

    /// Each x86 C++ name, a data object's too, stands in for the spelling
    /// with an underscore that rustc gives the linker.
    #[test]
    fn a_cxx_name_has_an_alternate_with_an_underscore() {
        let rs = cxx_directives_rs(TABLE);
        assert!(rs.contains("\".ascii \\\" -alternatename:_?f@C@@QAEHD@Z=?f@C@@QAEHD@Z\\\"\","), "{rs}");
        assert_eq!(rs.matches("-alternatename:").count(), 3);
    }

    #[test]
    fn undecorated_drops_the_underscore_and_the_argument_bytes() {
        assert_eq!(undecorated("_RtlUnwind@16"), "RtlUnwind");
        assert_eq!(undecorated("_RtlUnwind"), "RtlUnwind");
        assert_eq!(undecorated("kb_DebugBreak"), "kb_DebugBreak");
        assert_eq!(undecorated("_a@b"), "a@b");
    }

    #[test]
    fn x86_bases_are_four_mib_slots_from_0x7000_0000() {
        assert_eq!(x86_image_base(0x3FF8_0000_0000), 0x7000_0000);
        assert_eq!(x86_image_base(0x3FF8_0100_0000), 0x7040_0000);
        assert_eq!(x86_image_base(0x3FF8_0200_0000), 0x7080_0000);
        assert_eq!(x86_image_base(0x3FF8_3E00_0000), 0x7F80_0000);
        assert_eq!(x86_image_base(0x3FF8_3F00_0000), 0x6FC0_0000);
    }

    #[test]
    fn x86_gated_items_are_the_marked_functions() {
        let src = "#[cfg(not(target_arch = \"x86\"))] // needs `sync`\n#[unsafe(no_mangle)]\npub extern \"system\" fn \
                   GetOverlappedResult(a: u64) -> u32 {}\nfn kept() {}\n#[cfg(not(target_arch = \"x86\"))]\nmod gone;\n\
                   #[cfg(not(target_arch = \"x86\"))]\nlet x = 1;\n";
        let got = x86_gated_items(src);
        assert_eq!(got.into_iter().collect::<Vec<_>>(), ["GetOverlappedResult"]);
    }

    #[test]
    fn x86_import_decorations_count_the_stdcall_bytes() {
        let src = "guest_common::imports! { \"minwine_ntdll\", raw_ntdll;\n    fn NtClose(handle: SPtr) -> u32;\n    \
                   fn NtFsControlFile(\n        file: u64,\n        code: u32,\n        input: Ptr,\n    ) -> u32;\n    \
                   fn RtlTyped(p: (crate::P<core::X>), q: (crate::Q<A, B>), n: u64) -> ();\n    \
                   fn RtlNoArgs() -> ();\n}\nguest_common::imports! {\n    \"minwine_kernelbase\", raw_kernelbase;\n    \
                   fn CloseHandle(h: u64) -> u32;\n}\n";
        let ntdll = x86_import_decorations(src, "minwine_ntdll");
        let want: BTreeMap<String, u32> = [("NtClose", 4), ("NtFsControlFile", 16), ("RtlTyped", 16), ("RtlNoArgs", 0)]
            .map(|(n, b)| (n.to_string(), b))
            .into();
        assert_eq!(ntdll, want);
        assert_eq!(x86_import_decorations(src, "minwine_kernelbase").get("CloseHandle"), Some(&8));
        assert!(x86_import_decorations(src, "minwine_user32").is_empty());
    }

    /// The lines of [`import_lib_def`] after `EXPORTS`.
    fn library(def: &str, dep: &str, src: &str, absent: Option<&[&str]>) -> Vec<String> {
        let absent = absent.map(|a| a.iter().map(|n| n.to_string()).collect());
        let out = import_lib_def(&format!("LIBRARY {dep}.dll\nEXPORTS\n{def}"), dep, src, absent.as_ref());
        out.lines().skip(2).map(str::to_string).collect()
    }

    #[test]
    fn a_name_two_dlls_export_is_only_in_the_library_its_block_names() {
        // `free` is in blocks of both, `Beep` in none.
        let src = "imports! { \"minwine_ntdll\", raw_ntdll;\n    fn NtClose(h: u64) -> u32;\n    fn free(p: u64) -> ();\n}\n\
                   // fn NtClose() from ucrtbase? no; see `imports! { \"minwine_ntdll\"`\n\
                   mod m {\n    guest_common::imports! { cdecl \"minwine_ucrtbase\", raw_ucrtbase;\n        \
                   // fn atoi(s: u64) -> i32;\n        fn _errno() -> u64;\n        fn free(p: u64) -> ();\n    }\n    \
                   fn strtol() {}\n}\n";
        let def = "_errno\nNtClose\nfree\natoi = atol\nBeep @7\nstrtol\n_errno_x\n";
        assert_eq!(
            library(def, "ntdll", src, None),
            ["NtClose", "free", "atoi = atol", "Beep @7", "strtol", "_errno_x"]
        );
        assert_eq!(
            library(def, "ucrtbase", src, None),
            ["_errno", "free", "atoi = atol", "Beep @7", "strtol", "_errno_x"]
        );
        // A library no block names loses what the blocks take elsewhere.
        assert_eq!(library(def, "msvcrt", src, None), ["atoi = atol", "Beep @7", "strtol", "_errno_x"]);
        // Without blocks nothing is left out.
        assert_eq!(library(def, "ntdll", "fn _errno() {}", None).len(), 7);
    }

    #[test]
    fn an_alias_is_left_out_by_its_own_name() {
        let src = "imports! { \"minwine_a\", raw_a;\n    fn Real(x: u64) -> u32;\n    fn Alias2() -> u32;\n}\n";
        assert_eq!(library("Real\nAlias = Real\nAlias2 = Other\nOther\n", "b", src, None), ["Alias = Real", "Other"]);
    }

    #[test]
    fn an_i686_library_also_lacks_what_the_i686_dll_lacks() {
        let src = "imports! { \"minwine_ntdll\", raw_ntdll;\n    fn NtClose(h: Ptr) -> u32;\n    fn Gone(h: Ptr) -> u32;\n}\n\
                   imports! { cdecl \"minwine_ucrtbase\", raw_ucrtbase;\n    fn _errno() -> Ptr;\n}\n";
        let def = "NtClose\nGone\nZwGone = Gone\n_errno\n";
        assert_eq!(library(def, "ntdll", src, Some(&["Gone"])), ["NtClose", "NtClose@4"]);
        // `Gone` does not come from ucrtbase instead: the import is an error.
        assert_eq!(library(def, "ucrtbase", src, Some(&[])), ["ZwGone = Gone", "_errno"]);
    }

    #[test]
    fn x86_import_entries_use_underscored_names() {
        let def = "EXPORTS\nCreateFileW = k32_CreateFileW\n";
        let asm = import_entries_asm_for(def, "k32_", true);
        assert!(asm.contains("\n_k32_CreateFileW:\njmp dword ptr [__imp__CreateFileW]\n"));
    }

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
        fn globals(block: &str) -> Vec<&str> {
            block.lines().filter_map(|l| l.trim().strip_prefix(".globl ")).map(str::trim).collect()
        }
        let (x64, x86) = src.split_once("#[cfg(all(windows, target_arch = \"x86\"))]").expect("the i686 block");
        let mut x64 = globals(x64);
        let mut listed = INTRINSICS.to_vec();
        x64.sort_unstable();
        listed.sort_unstable();
        assert_eq!(x64, listed);
        // The i686 set (D1126): the same names with the C underscore, plus
        // the frame-registration no-ops `rsbegin.o` calls.
        for g in globals(x86) {
            let name = g.strip_prefix('_').expect("an i686 C name");
            assert!(
                INTRINSICS.contains(&name) || ["__register_frame_info", "__deregister_frame_info"].contains(&name),
                "{g}"
            );
        }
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
