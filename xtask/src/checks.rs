//! Static repository checks run in CI.

use std::collections::BTreeSet;
use std::path::Path;

use crate::defs;
use crate::util::{self, Result};

/// Plan §3: every host crate except `sys` uses the workspace lints
/// (`unsafe_code = "forbid"`), and so does every guest DLL crate (the guest
/// workspace has its own lint table). `sys` must not.
pub fn lints(root: &Path) -> Vec<String> {
    let mut errs = Vec::new();
    let mut manifests = vec![root.join("xtask/Cargo.toml")];
    for dir in ["crates", "guest-dlls"] {
        if let Ok(rd) = std::fs::read_dir(root.join(dir)) {
            let mut v: Vec<_> = rd.flatten().map(|e| e.path().join("Cargo.toml")).filter(|p| p.is_file()).collect();
            v.sort();
            manifests.extend(v);
        }
    }
    for m in manifests {
        let Ok(text) = util::read(&m) else { continue };
        let uses_workspace =
            text.lines().map(str::trim).collect::<Vec<_>>().windows(2).any(|w| w == ["[lints]", "workspace = true"]);
        let is_sys = m.parent().is_some_and(|p| p.ends_with("crates/sys"));
        if is_sys {
            if uses_workspace {
                errs.push(format!("{}: sys must not inherit unsafe_code = forbid", m.display()));
            }
            if !text.contains("undocumented_unsafe_blocks = \"deny\"") {
                errs.push(format!("{}: sys must deny clippy::undocumented_unsafe_blocks", m.display()));
            }
        } else if !uses_workspace {
            errs.push(format!("{}: missing `[lints]\\nworkspace = true`", m.display()));
        }
    }
    errs
}

/// Host crates the broker must never depend on, directly or not: the PE
/// parser and the loader (with its API set table) run in the guest process,
/// and the broker parses nothing guest-supplied beyond `RawCall` (plan §8,
/// invariant 8).
const BROKER_FORBIDDEN: [&str; 3] = ["loader", "pe", "goblin"];

/// Names in the `[dependencies]` table of a manifest (dev- and
/// build-dependencies are not part of the shipped broker).
fn dependencies(manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_deps = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_deps = line == "[dependencies]";
            continue;
        }
        if in_deps && let Some(name) = line.split(['.', '=', ' ']).next().filter(|n| !n.is_empty()) {
            out.push(name.to_string());
        }
    }
    out
}

/// `check-broker-deps`: walk the broker's host-crate dependency closure.
pub fn broker_deps(root: &Path) -> Vec<String> {
    let mut errs = Vec::new();
    let mut seen = BTreeSet::new();
    let mut stack = vec![("broker".to_string(), "broker".to_string())];
    while let Some((krate, via)) = stack.pop() {
        if !seen.insert(krate.clone()) {
            continue;
        }
        if BROKER_FORBIDDEN.contains(&krate.as_str()) {
            errs.push(format!("broker depends on {krate} (via {via})"));
            continue;
        }
        // Only workspace crates have manifests here; external crates other
        // than the forbidden ones are leaves for this check.
        let Ok(text) = util::read(&root.join("crates").join(&krate).join("Cargo.toml")) else { continue };
        for d in dependencies(&text) {
            stack.push((d.clone(), format!("{via} -> {d}")));
        }
    }
    errs
}

/// Guest DLL `unsafe` confinement (plan §2, principle 4, as refined in
/// docs/decisions.md): unsafe blocks, unsafe fns, unsafe impls and extern
/// blocks are allowed only in `ptr.rs` and `imports.rs` of each DLL, and in
/// `rt.rs` / `intrinsics.rs` of guest-common. Export attributes
/// (`#[unsafe(no_mangle)]`, `#[unsafe(export_name = ..)]`) are allowed anywhere.
pub fn guest_unsafe(root: &Path) -> Vec<String> {
    const ALLOWED_FILES: [&str; 2] = ["ptr.rs", "imports.rs"];
    const ALLOWED_COMMON: [&str; 2] = ["rt.rs", "intrinsics.rs"];
    let mut errs = Vec::new();
    for p in util::walk(&root.join("guest-dlls")) {
        if p.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let in_common = p.components().any(|c| c.as_os_str() == "guest-common");
        if ALLOWED_FILES.contains(&fname) || (in_common && ALLOWED_COMMON.contains(&fname)) {
            continue;
        }
        let Ok(text) = util::read(&p) else { continue };
        for (i, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            let stripped = code.replace("#[unsafe(no_mangle)]", "").replace("#[unsafe(export_name", "");
            if stripped.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == "unsafe") {
                errs.push(format!("{}:{}: `unsafe` outside ptr.rs/imports.rs", p.display(), i + 1));
            }
        }
    }
    errs
}

/// After `guest-dlls` is built: `ntdll.dll` imports nothing, every other
/// DLL imports only our own DLLs, and each DLL's exports equal its
/// `exports.def` exactly.
pub fn guest_binaries(root: &Path) -> Result<Vec<String>> {
    let sys32 = root.join("target/guest/system32");
    let mut errs = Vec::new();
    let mut defs_by_dll = std::collections::BTreeMap::new();
    for p in util::walk(&root.join("guest-dlls")) {
        if p.file_name().is_some_and(|n| n == "exports.def") {
            let d = defs::parse(&util::read(&p)?);
            if let Some(lib) = d.library.clone() {
                defs_by_dll.insert(lib, d);
            }
        }
    }
    let ours: BTreeSet<String> = defs_by_dll.keys().cloned().collect();
    if ours.is_empty() {
        return Err("no guest-dlls/*/exports.def found".into());
    }
    for (dll, def) in &defs_by_dll {
        let path = sys32.join(dll);
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("{}: {e} (run `cargo xtask guest-dlls` first)", path.display()))?;
        let pe = goblin::pe::PE::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        for imp in &pe.imports {
            let idll = defs::dll_name(imp.dll);
            if dll == "ntdll.dll" {
                errs.push(format!("ntdll.dll imports {}!{} (ntdll must import nothing)", idll, imp.name));
            } else if !ours.contains(&idll) {
                errs.push(format!("{dll} imports {idll}!{} which is not one of our DLLs", imp.name));
            }
        }
        let built: BTreeSet<String> = pe.exports.iter().filter_map(|e| e.name.map(String::from)).collect();
        let declared: BTreeSet<String> = def.exports.iter().map(|e| e.name.clone()).collect();
        for extra in built.difference(&declared) {
            errs.push(format!("{dll} exports {extra}, which is not in its exports.def"));
        }
        for missing in declared.difference(&built) {
            errs.push(format!("{dll} does not export {missing}, but its exports.def lists it"));
        }
    }
    Ok(errs)
}
