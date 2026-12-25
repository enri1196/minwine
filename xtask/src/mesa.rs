//! `cargo xtask mesa-stage` (D1087): the pinned Mesa's x64 `opengl32.dll` and
//! `libgallium_wgl.dll`, verified, into the guest System32 the conformance runs
//! use, and the 32-bit ones into the SysWOW64 beside it (D1149), with their licences and the source pointer beside the staged tree.
//! They are OpenGL for the guest: Zink over the host's Vulkan, or llvmpipe
//! (`GALLIUM_DRIVER`, which the CLI sets).

use std::path::Path;

use crate::deps::{self, Deps, PinnedFile};
use crate::guest;
use crate::m9;
use crate::util::{Result, copy_new};

/// Where `guest-dlls` puts minwine's DLLs and the conformance runs find
/// System32 (`--system32`).
const SYSTEM32: &str = "target/guest/system32";

/// Where the licences and the source pointer go with the staged DLLs.
const LICENSES: &str = "target/guest/licenses/mesa";

/// The vendored licence files, from the upstream tags that minwine's source
/// pointer names: the release asset has none.
const THIRD_PARTY: &str = "docs/third-party/mesa";
/// minwine's source pointer in [`THIRD_PARTY`], copied with the licences.
const SOURCE: &str = "SOURCE.txt";

/// Download (if needed) and verify the pinned archive, and unpack the staged
/// DLLs alone from it. Returns the folders of the 64-bit ones and the 32-bit
/// ones.
pub fn fetch(root: &Path, deps: &Deps) -> Result<[std::path::PathBuf; 2]> {
    let mesa = &deps.mesa;
    let sets = [(&mesa.dll_dir, &mesa.dlls), (&mesa.dll32_dir, &mesa.dlls32)];
    let files: Vec<String> =
        sets.iter().flat_map(|(dir, dlls)| dlls.iter().map(move |f| format!("{dir}/{}", f.name))).collect();
    m9::fetch_7z(root, &mesa.archive, &deps.cmake.archive, &files)?;
    Ok(sets.map(|(dir, _)| root.join(&mesa.archive.unpack_dir).join(dir)))
}

/// Fetch the pinned archive if needed, check the DLLs' and the licences'
/// hashes, then copy them. A mismatch stops before anything is copied.
pub fn stage(root: &Path) -> Result<()> {
    stage_into(root, &deps::load(root)?, &root.join(SYSTEM32), &root.join(LICENSES))
}

/// [`stage`] into the System32 folder `dst` and the SysWOW64 beside it, the
/// licences into `lic` (D823's package build).
pub fn stage_into(root: &Path, deps: &Deps, dst: &Path, lic: &Path) -> Result<()> {
    let mesa = &deps.mesa;
    let [src, src32] = fetch(root, deps)?;
    let dst32 = guest::syswow64(dst);
    let third = root.join(THIRD_PARTY);
    for (dir, files) in [(&src, &mesa.dlls), (&src32, &mesa.dlls32), (&third, &mesa.licenses)] {
        for PinnedFile { name, sha256: want } in files {
            let path = dir.join(name);
            let got = m9::sha256_of(&path)?;
            if got != *want {
                return Err(format!("{}: SHA-256 {got}, not the pinned {want} (D1087)", path.display()));
            }
        }
    }
    for (src, dst, dlls) in [(&src, dst, &mesa.dlls), (&src32, &dst32, &mesa.dlls32)] {
        std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
        for PinnedFile { name, .. } in dlls {
            copy_new(&src.join(name), &dst.join(name))?;
        }
    }
    std::fs::create_dir_all(lic).map_err(|e| format!("{}: {e}", lic.display()))?;
    for name in mesa.licenses.iter().map(|f| f.name.as_str()).chain([SOURCE]) {
        std::fs::copy(third.join(name), lic.join(name)).map_err(|e| format!("{}: {e}", lic.join(name).display()))?;
    }
    println!(
        "{}: staged {} DLLs into {}, {} into {} and the licences into {}",
        mesa.archive.label(),
        mesa.dlls.len(),
        dst.display(),
        mesa.dlls32.len(),
        dst32.display(),
        lic.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pins_the_dlls_and_the_licences_agree() {
        let root = crate::util::root();
        let deps = deps::load(&root).unwrap();
        let mesa = &deps.mesa;
        assert!(mesa.archive.check_path.starts_with(&mesa.dll_dir));
        assert!(mesa.dlls.iter().any(|f| f.name == "opengl32.dll"));
        // No other command writes a DLL of these names into System32: not a
        // guest DLL of minwine's, not an absent one (D735), and none of the
        // other staged components'.
        let absent = crate::util::read(&root.join("docs/absent-dlls.txt")).unwrap();
        let others = [&deps.dxvk.dlls, &deps.vkd3d_proton.dlls, &deps.dxvk_nvapi.dlls, &deps.dxvk_nvapi.dlls32];
        for PinnedFile { name, .. } in mesa.dlls.iter().chain(&mesa.dlls32) {
            let stem = name.strip_suffix(".dll").unwrap();
            assert!(!root.join("guest-dlls").join(stem).exists(), "{name}");
            assert!(!absent.lines().any(|l| l.trim() == name), "{name}");
            assert!(!others.iter().any(|dlls| dlls.iter().any(|d| d.name == *name)), "{name}");
        }
        // Every vendored file is pinned, but for the source pointer, which
        // names each of them and each DLL's hash.
        let third = root.join(THIRD_PARTY);
        let source = crate::util::read(&third.join(SOURCE)).unwrap();
        for PinnedFile { name, sha256 } in &mesa.licenses {
            assert_eq!(m9::sha256_of(&third.join(name)).unwrap(), *sha256, "{name}");
            assert!(source.contains(&format!("\n  {name} ")), "{SOURCE} does not name {name}");
        }
        assert_eq!(std::fs::read_dir(&third).unwrap().count(), mesa.licenses.len() + 1);
        assert!(mesa.dlls.iter().chain(&mesa.dlls32).all(|f| source.contains(&f.sha256)));
    }
}
