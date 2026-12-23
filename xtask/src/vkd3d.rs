//! `cargo xtask vkd3d-stage` (D765): the pinned vkd3d-proton's x64 DLLs,
//! verified one by one, into the guest System32 the conformance runs use, with
//! the LGPL-2.1 licence and the source pointer beside the staged tree.

use std::path::Path;

use crate::deps::{self, PinnedFile, Vkd3dProton};
use crate::m9;
use crate::util::{Result, copy_new};

/// Where `guest-dlls` puts minwine's DLLs and the conformance runs find
/// System32 (`--system32`).
const SYSTEM32: &str = "target/guest/system32";

/// Where the licence and the source pointer go with the staged DLLs.
const LICENSES: &str = "target/guest/licenses/vkd3d-proton";

/// The vendored licence files: the tag's `LICENSE` and `COPYING`, byte for
/// byte, and minwine's source pointer (D765).
const THIRD_PARTY: &str = "docs/third-party/vkd3d-proton";
/// minwine's source pointer in [`THIRD_PARTY`], copied with the licence.
const SOURCE: &str = "SOURCE.txt";

/// Fetch the pinned archive if needed, check every DLL's and licence's
/// hash, then copy them. A mismatch stops before anything is copied.
pub fn stage(root: &Path) -> Result<()> {
    stage_into(root, &deps::load(root)?.vkd3d_proton, &root.join(SYSTEM32), &root.join(LICENSES))
}

/// [`stage`] into the System32 folder `dst`, the licence into `lic` (D823's
/// package build).
pub fn stage_into(root: &Path, vkd3d: &Vkd3dProton, dst: &Path, lic: &Path) -> Result<()> {
    m9::fetch(root, &vkd3d.archive)?;
    let src = root.join(&vkd3d.archive.unpack_dir).join(&vkd3d.dll_dir);
    for PinnedFile { name, sha256: want } in &vkd3d.dlls {
        let got = m9::sha256_of(&src.join(name))?;
        if got != *want {
            return Err(format!("{}: SHA-256 {got}, not the pinned {want} (D765)", src.join(name).display()));
        }
    }
    let third = root.join(THIRD_PARTY);
    for PinnedFile { name, sha256: want } in &vkd3d.licenses {
        let path = third.join(name);
        let got = m9::sha256_of(&path)?;
        if got != *want {
            return Err(format!("{}: SHA-256 {got}, not the tag's (D765)", path.display()));
        }
    }
    std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    for PinnedFile { name, .. } in &vkd3d.dlls {
        copy_new(&src.join(name), &dst.join(name))?;
    }
    std::fs::create_dir_all(lic).map_err(|e| format!("{}: {e}", lic.display()))?;
    for name in vkd3d.licenses.iter().map(|f| f.name.as_str()).chain([SOURCE]) {
        std::fs::copy(third.join(name), lic.join(name)).map_err(|e| format!("{}: {e}", lic.join(name).display()))?;
    }
    println!(
        "{}: staged {} DLLs into {} and the licence into {}",
        vkd3d.archive.label(),
        vkd3d.dlls.len(),
        dst.display(),
        lic.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pin_the_dlls_and_the_licence_agree() {
        let root = crate::util::root();
        let deps = deps::load(&root).unwrap();
        let vkd3d = &deps.vkd3d_proton;
        assert!(vkd3d.archive.check_path.starts_with(&vkd3d.dll_dir));
        assert!(m9::fetched(&deps).iter().any(|p| p.name == vkd3d.archive.name));
        assert!(vkd3d.dlls.iter().all(|f| f.name.ends_with(".dll")));
        // None of the names is a guest DLL of minwine's, an absent one
        // (D735) or one of DXVK's, so neither `guest-dlls` nor
        // `dxvk-stage` overwrites a staged DLL.
        let absent = crate::util::read(&root.join("docs/absent-dlls.txt")).unwrap();
        for PinnedFile { name, .. } in &vkd3d.dlls {
            let stem = name.trim_end_matches(".dll");
            assert!(!root.join("guest-dlls").join(stem).exists(), "{name}");
            assert!(!absent.lines().any(|l| l.trim() == name), "{name}");
            assert!(!deps.dxvk.dlls.iter().any(|d| d.name == *name), "{name}");
        }
        // The vendored licence is the tag's, byte for byte.
        let third = root.join(THIRD_PARTY);
        for PinnedFile { name, sha256 } in &vkd3d.licenses {
            assert_eq!(m9::sha256_of(&third.join(name)).unwrap(), *sha256, "{name}");
        }
        assert!(third.join(SOURCE).is_file());
    }
}
