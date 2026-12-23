//! `cargo xtask nvapi-stage` (D1080): DXVK-NVAPI 0.9.3's x64 `nvapi64.dll`,
//! verified, into the guest System32 the conformance runs use, with its MIT
//! licence and the source pointer beside the staged tree. The runtime shows
//! it only on a host with an NVIDIA card under NVIDIA's driver (D848).

use std::path::Path;

use crate::m9;
use crate::util::{Result, copy_new};

/// Where `guest-dlls` puts minwine's DLLs and the conformance runs find
/// System32 (`--system32`).
const SYSTEM32: &str = "target/guest/system32";

/// Where the licence and the source pointer go with the staged DLL.
const LICENSES: &str = "target/guest/licenses/dxvk-nvapi";

/// The archive's directory of 64-bit DLLs, under the pin's unpack
/// directory.
const X64: &str = "x64";

/// The DLL staged from `x64/` and its SHA-256. `nvofapi64.dll` (optical
/// flow) is not staged.
pub const DLLS: [(&str, &str); 1] =
    [("nvapi64.dll", "b22c6acdbae08a4ff97fe846e55afb40d9730a6eec7026bfbe54bcf96607c42d")];

/// The vendored licence files: the asset's `LICENSE`, byte for byte, and
/// minwine's source pointer.
const THIRD_PARTY: &str = "docs/third-party/dxvk-nvapi";
pub const LICENSE_FILES: [(&str, Option<&str>); 2] =
    [("LICENSE", Some("0f2092e013b5d234835ad2ac04e382fe67eca8810424ba157d527280e062f02c")), ("SOURCE.txt", None)];

/// Fetch the pinned archive if needed, check the DLL's and the licence's
/// hash, then copy them. A mismatch stops before anything is copied.
pub fn stage(root: &Path) -> Result<()> {
    stage_into(root, &root.join(SYSTEM32), &root.join(LICENSES))
}

/// [`stage`] into the System32 folder `dst`, the licence into `lic` (D823's
/// package build).
pub fn stage_into(root: &Path, dst: &Path, lic: &Path) -> Result<()> {
    m9::fetch(root, &m9::DXVK_NVAPI)?;
    let src = root.join(m9::DXVK_NVAPI.unpack_dir).join(X64);
    for (name, want) in DLLS {
        let got = m9::sha256_of(&src.join(name))?;
        if got != want {
            return Err(format!("{}: SHA-256 {got}, not the pinned {want} (D1080)", src.join(name).display()));
        }
    }
    let third = root.join(THIRD_PARTY);
    for (name, want) in LICENSE_FILES {
        let path = third.join(name);
        let got = m9::sha256_of(&path)?;
        if want.is_some_and(|w| w != got) {
            return Err(format!("{}: SHA-256 {got}, not the asset's (D1080)", path.display()));
        }
    }
    std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    for (name, _) in DLLS {
        copy_new(&src.join(name), &dst.join(name))?;
    }
    std::fs::create_dir_all(lic).map_err(|e| format!("{}: {e}", lic.display()))?;
    for (name, _) in LICENSE_FILES {
        std::fs::copy(third.join(name), lic.join(name)).map_err(|e| format!("{}: {e}", lic.join(name).display()))?;
    }
    println!(
        "{}: staged {} DLL into {} and the licence into {}",
        m9::DXVK_NVAPI.name,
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
    fn the_pin_the_dll_and_the_licence_agree() {
        assert!(m9::DXVK_NVAPI.check_path.starts_with(X64));
        assert!(m9::PINS.iter().any(|p| p.name == m9::DXVK_NVAPI.name));
        for (name, hash) in DLLS {
            assert!(name.ends_with(".dll") && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
        }
        // The name is no guest DLL of minwine's, no absent one (D735) and
        // none of DXVK's or vkd3d-proton's, so no other command overwrites
        // the staged DLL.
        let root = crate::util::root();
        let absent = crate::util::read(&root.join("docs/absent-dlls.txt")).unwrap();
        for (name, _) in DLLS {
            let stem = name.trim_end_matches(".dll");
            assert!(!root.join("guest-dlls").join(stem).exists(), "{name}");
            assert!(!absent.lines().any(|l| l.trim() == name), "{name}");
            assert!(!crate::dxvk::DLLS.iter().chain(&crate::vkd3d::DLLS).any(|(d, _)| *d == name), "{name}");
        }
        // The vendored licence is the asset's, byte for byte.
        for (name, hash) in LICENSE_FILES {
            let got = m9::sha256_of(&root.join(THIRD_PARTY).join(name)).unwrap();
            if let Some(h) = hash {
                assert_eq!(got, h, "{name}");
            }
        }
    }
}
