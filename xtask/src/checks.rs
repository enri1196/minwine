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

/// Keep PE parsing/module loading out of NT object and file semantics.
/// This is a layering rule, not a security boundary (D90).
const NT_LAYER_FORBIDDEN: [&str; 3] = ["loader", "pe", "goblin"];

/// Names in the `[dependencies]` table of a manifest (dev- and
/// build-dependencies are not part of the shipped NT layer).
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

/// `check-nt-layer-deps`: walk the NT layer's host-crate dependency closure.
pub fn nt_layer_deps(root: &Path) -> Vec<String> {
    let mut errs = Vec::new();
    let mut seen = BTreeSet::new();
    let mut stack = vec![("nt-layer".to_string(), "nt-layer".to_string())];
    while let Some((krate, via)) = stack.pop() {
        if !seen.insert(krate.clone()) {
            continue;
        }
        if NT_LAYER_FORBIDDEN.contains(&krate.as_str()) {
            errs.push(format!("nt-layer depends on {krate} (via {via})"));
            continue;
        }
        // Only workspace crates have manifests here; external crates other
        // than the forbidden ones are leaves for this check.
        let manifest = root.join("crates").join(&krate).join("Cargo.toml");
        let text = match util::read(&manifest) {
            Ok(text) => text,
            Err(e) => {
                if krate == "nt-layer" || manifest.exists() {
                    errs.push(e);
                }
                continue;
            }
        };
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str) -> Self {
            let path = util::root().join("target/nt-layer-deps-tests").join(format!("{}-{name}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn manifest(&self, name: &str, text: &str) {
            util::write(&self.0.join("crates").join(name).join("Cargo.toml"), text).unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn nt_layer_dependency_check_requires_its_root_manifest() {
        let f = Fixture::new("missing");
        assert_eq!(nt_layer_deps(&f.0).len(), 1);
    }

    #[test]
    fn nt_layer_dependency_check_rejects_each_forbidden_crate() {
        let f = Fixture::new("direct");
        for name in NT_LAYER_FORBIDDEN {
            f.manifest("nt-layer", &format!("[dependencies]\n{name}.workspace = true\n"));
            assert_eq!(nt_layer_deps(&f.0), vec![format!("nt-layer depends on {name} (via nt-layer -> {name})")]);
        }
    }

    #[test]
    fn nt_layer_dependency_check_walks_transitive_dependencies() {
        let f = Fixture::new("transitive");
        f.manifest("nt-layer", "[dependencies]\nnt-abi.workspace = true\n");
        f.manifest("nt-abi", "[dependencies]\npe.workspace = true\n");
        assert_eq!(nt_layer_deps(&f.0), vec!["nt-layer depends on pe (via nt-layer -> nt-abi -> pe)"]);
    }

    #[test]
    fn nt_layer_dependency_check_handles_cycles_and_external_leaves() {
        let f = Fixture::new("cycle");
        f.manifest("nt-layer", "[dependencies]\nnt-abi.workspace = true\nexternal = \"1\"\n");
        f.manifest("nt-abi", "[dependencies]\nnt-layer.workspace = true\n");
        assert!(nt_layer_deps(&f.0).is_empty());
    }

    #[test]
    fn nt_layer_dependency_check_ignores_nonproduction_dependencies() {
        let f = Fixture::new("dev");
        f.manifest(
            "nt-layer",
            "[dev-dependencies]\nloader.workspace = true\n[build-dependencies]\npe.workspace = true\n",
        );
        assert!(nt_layer_deps(&f.0).is_empty());
    }
}
