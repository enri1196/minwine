//! `cargo xtask dxvk-stage` (D762): the pinned DXVK's x64 DLLs, verified one by
//! one, into the guest System32 the conformance runs use.

use std::path::Path;

use crate::deps::{self, Dxvk, PinnedFile};
use crate::m9;
use crate::util::{Result, copy_new};

/// Where `guest-dlls` puts minwine's DLLs and the conformance runs find
/// System32 (`--system32`).
const SYSTEM32: &str = "target/guest/system32";

/// Where DXVK's licence goes with the staged DLLs (D823).
const LICENSES: &str = "target/guest/licenses/dxvk";

/// The vendored licence: the tag's `LICENSE`, byte for byte (the release
/// asset has none), and minwine's source pointer (D823).
const THIRD_PARTY: &str = "docs/third-party/dxvk";
/// minwine's source pointer in [`THIRD_PARTY`], copied with the licence.
const SOURCE: &str = "SOURCE.txt";

/// Fetch the pinned archive if needed, check every DLL's and the licence's
/// hash, then copy them, the licence into `target/guest/licenses/dxvk`
/// (D823). A mismatch stops before anything is copied.
pub fn stage(root: &Path) -> Result<()> {
    stage_into(root, &deps::load(root)?.dxvk, &root.join(SYSTEM32), &root.join(LICENSES))
}

/// [`stage`] into the System32 folder `dst`, the licence into `lic` (D823's
/// package build).
pub fn stage_into(root: &Path, dxvk: &Dxvk, dst: &Path, lic: &Path) -> Result<()> {
    m9::fetch(root, &dxvk.archive)?;
    let src = root.join(&dxvk.archive.unpack_dir).join(&dxvk.dll_dir);
    for PinnedFile { name, sha256: want } in &dxvk.dlls {
        let got = m9::sha256_of(&src.join(name))?;
        if got != *want {
            return Err(format!("{}: SHA-256 {got}, not the pinned {want} (D762)", src.join(name).display()));
        }
    }
    let third = root.join(THIRD_PARTY);
    for PinnedFile { name, sha256: want } in &dxvk.licenses {
        let path = third.join(name);
        let got = m9::sha256_of(&path)?;
        if got != *want {
            return Err(format!("{}: SHA-256 {got}, not the tag's (D823)", path.display()));
        }
    }
    std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    for PinnedFile { name, .. } in &dxvk.dlls {
        copy_new(&src.join(name), &dst.join(name))?;
    }
    std::fs::create_dir_all(lic).map_err(|e| format!("{}: {e}", lic.display()))?;
    for name in dxvk.licenses.iter().map(|f| f.name.as_str()).chain([SOURCE]) {
        std::fs::copy(third.join(name), lic.join(name)).map_err(|e| format!("{}: {e}", lic.join(name).display()))?;
    }
    println!(
        "{}: staged {} DLLs into {} and the licence into {}",
        dxvk.archive.label(),
        dxvk.dlls.len(),
        dst.display(),
        lic.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pin_and_the_dlls_agree() {
        let root = crate::util::root();
        let deps = deps::load(&root).unwrap();
        let dxvk = &deps.dxvk;
        assert!(dxvk.archive.check_path.starts_with(&dxvk.dll_dir));
        assert!(m9::fetched(&deps).iter().any(|p| p.name == dxvk.archive.name));
        assert!(dxvk.dlls.iter().all(|f| f.name.ends_with(".dll")));
        // The vendored licence is the tag's, byte for byte (D823).
        let third = root.join(THIRD_PARTY);
        for PinnedFile { name, sha256 } in &dxvk.licenses {
            assert_eq!(m9::sha256_of(&third.join(name)).unwrap(), *sha256, "{name}");
        }
        assert!(third.join(SOURCE).is_file());
        // None of DXVK's names is a guest DLL of minwine's or an absent one
        // (D735), so `guest-dlls` never overwrites a staged DLL.
        let absent = crate::util::read(&root.join("docs/absent-dlls.txt")).unwrap();
        for PinnedFile { name, .. } in &dxvk.dlls {
            let stem = name.trim_end_matches(".dll");
            assert!(!root.join("guest-dlls").join(stem).exists(), "{name}");
            assert!(!absent.lines().any(|l| l.trim() == name), "{name}");
        }
    }
}
