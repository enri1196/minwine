//! `cargo xtask vkd3d-stage` (D765): vkd3d-proton 3.2's x64 DLLs, verified
//! one by one, into the guest System32 the conformance runs use, with the
//! LGPL-2.1 licence and the source pointer beside the staged tree.

use std::path::Path;

use crate::m9;
use crate::util::Result;

/// Where `guest-dlls` puts minwine's DLLs and the conformance runs find
/// System32 (`--system32`).
const SYSTEM32: &str = "target/guest/system32";

/// Where the licence and the source pointer go with the staged DLLs.
const LICENSES: &str = "target/guest/licenses/vkd3d-proton";

/// The archive's directory of 64-bit DLLs, under the pin's unpack
/// directory.
const X64: &str = "vkd3d-proton-3.2/x64";

/// The two DLLs of `x64/` and their SHA-256 (docs/m10-evidence/vkd3d-proton).
pub const DLLS: [(&str, &str); 2] = [
    ("d3d12.dll", "c53ef84c0948df474b71c50c70dfd3e885101af3a5582c276a48e181e760c90b"),
    ("d3d12core.dll", "9718e470804f3f1bd78fa2cb6af8dbecbb1b2184d2becab35b513723be8a5340"),
];

/// The vendored licence files: the tag's `LICENSE` and `COPYING`, byte for
/// byte, and minwine's source pointer (D765).
const THIRD_PARTY: &str = "docs/third-party/vkd3d-proton";
pub const LICENSE_FILES: [(&str, Option<&str>); 3] = [
    ("LICENSE", Some("dc626520dcd53a22f727af3ee42c770e56c97a64fe3adb063799d8ab032fe551")),
    ("COPYING", Some("f51ad4bf5a3bd2b5f383fe28150b23d01e6f5d7b620b194150e7c6a620c43c1f")),
    ("SOURCE.txt", None),
];

/// Fetch the pinned archive if needed, check every DLL's and licence's
/// hash, then copy them. A mismatch stops before anything is copied.
pub fn stage(root: &Path) -> Result<()> {
    stage_into(root, &root.join(SYSTEM32), &root.join(LICENSES))
}

/// [`stage`] into the System32 folder `dst`, the licence into `lic` (D823's
/// package build).
pub fn stage_into(root: &Path, dst: &Path, lic: &Path) -> Result<()> {
    m9::fetch(root, &m9::VKD3D_PROTON)?;
    let src = root.join(m9::VKD3D_PROTON.unpack_dir).join(X64);
    for (name, want) in DLLS {
        let got = m9::sha256_of(&src.join(name))?;
        if got != want {
            return Err(format!("{}: SHA-256 {got}, not the pinned {want} (D765)", src.join(name).display()));
        }
    }
    let third = root.join(THIRD_PARTY);
    for (name, want) in LICENSE_FILES {
        let path = third.join(name);
        let got = m9::sha256_of(&path)?;
        if want.is_some_and(|w| w != got) {
            return Err(format!("{}: SHA-256 {got}, not the tag's (D765)", path.display()));
        }
    }
    std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    for (name, _) in DLLS {
        std::fs::copy(src.join(name), dst.join(name)).map_err(|e| format!("{}: {e}", dst.join(name).display()))?;
    }
    std::fs::create_dir_all(lic).map_err(|e| format!("{}: {e}", lic.display()))?;
    for (name, _) in LICENSE_FILES {
        std::fs::copy(third.join(name), lic.join(name)).map_err(|e| format!("{}: {e}", lic.join(name).display()))?;
    }
    println!(
        "{}: staged {} DLLs into {} and the licence into {}",
        m9::VKD3D_PROTON.name,
        DLLS.len(),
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
        assert!(m9::VKD3D_PROTON.check_path.starts_with(X64));
        assert!(m9::PINS.iter().any(|p| p.name == m9::VKD3D_PROTON.name));
        for (name, hash) in DLLS {
            assert!(name.ends_with(".dll") && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
        }
        // None of the names is a guest DLL of minwine's, an absent one
        // (D735) or one of DXVK's, so neither `guest-dlls` nor
        // `dxvk-stage` overwrites a staged DLL.
        let root = crate::util::root();
        let absent = crate::util::read(&root.join("docs/absent-dlls.txt")).unwrap();
        for (name, _) in DLLS {
            let stem = name.trim_end_matches(".dll");
            assert!(!root.join("guest-dlls").join(stem).exists(), "{name}");
            assert!(!absent.lines().any(|l| l.trim() == name), "{name}");
            assert!(!crate::dxvk::DLLS.iter().any(|(d, _)| d == &name), "{name}");
        }
        // The vendored licence is the tag's, byte for byte.
        for (name, hash) in LICENSE_FILES {
            let got = m9::sha256_of(&root.join(THIRD_PARTY).join(name)).unwrap();
            if let Some(h) = hash {
                assert_eq!(got, h, "{name}");
            }
        }
    }
}
