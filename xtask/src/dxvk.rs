//! `cargo xtask dxvk-stage` (D762): DXVK 3.2.1's x64 DLLs, verified one by
//! one, into the guest System32 the conformance runs use.

use std::path::Path;

use crate::m9;
use crate::util::Result;

/// Where `guest-dlls` puts minwine's DLLs and the conformance runs find
/// System32 (`--system32`).
const SYSTEM32: &str = "target/guest/system32";

/// The archive's directory of 64-bit DLLs, under the pin's unpack
/// directory.
const X64: &str = "dxvk-3.2.1/x64";

/// Where DXVK's licence goes with the staged DLLs (D823).
const LICENSES: &str = "target/guest/licenses/dxvk";

/// The vendored licence: the tag's `LICENSE`, byte for byte (the release
/// asset has none), and minwine's source pointer (D823).
const THIRD_PARTY: &str = "docs/third-party/dxvk";
pub const LICENSE_FILES: [(&str, Option<&str>); 2] =
    [("LICENSE", Some("a5cb1a6ded7d2d7e92d550ba28edd21be2d1d4044662b399887351023e30ce64")), ("SOURCE.txt", None)];

/// The five DLLs of `x64/` and their SHA-256 (docs/m10-evidence/dxvk).
pub const DLLS: [(&str, &str); 5] = [
    ("d3d8.dll", "9d9e7b65bdfc2c68f41188c5af9cdff6955bdd21ac414aa02c1f8e069b17f27c"),
    ("d3d9.dll", "4dfa75535232d7197e20d03a04e4929883d0c8090338cd3d6a9d611d9bedb3db"),
    ("d3d10core.dll", "dc901e0083cdd4e17c735c0efa15c8c94c35fd75929765604e8cfcf5f9e566e6"),
    ("d3d11.dll", "6ddc278ea2cab3bc86ccbc82d3d71f38a8c9acc5f5068e3cce8b5ec0f7db761a"),
    ("dxgi.dll", "eeada6e931a810333c8888dc7eea7195c7ed735ec8f7cebbbbb9ff6eac26e401"),
];

/// Fetch the pinned archive if needed, check every DLL's and the licence's
/// hash, then copy them, the licence into `target/guest/licenses/dxvk`
/// (D823). A mismatch stops before anything is copied.
pub fn stage(root: &Path) -> Result<()> {
    stage_into(root, &root.join(SYSTEM32), &root.join(LICENSES))
}

/// [`stage`] into the System32 folder `dst`, the licence into `lic` (D823's
/// package build).
pub fn stage_into(root: &Path, dst: &Path, lic: &Path) -> Result<()> {
    m9::fetch(root, &m9::DXVK)?;
    let src = root.join(m9::DXVK.unpack_dir).join(X64);
    for (name, want) in DLLS {
        let got = m9::sha256_of(&src.join(name))?;
        if got != want {
            return Err(format!("{}: SHA-256 {got}, not the pinned {want} (D762)", src.join(name).display()));
        }
    }
    let third = root.join(THIRD_PARTY);
    for (name, want) in LICENSE_FILES {
        let path = third.join(name);
        let got = m9::sha256_of(&path)?;
        if want.is_some_and(|w| w != got) {
            return Err(format!("{}: SHA-256 {got}, not the tag's (D823)", path.display()));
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
        m9::DXVK.name,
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
    fn the_pin_and_the_dlls_agree() {
        assert!(m9::DXVK.check_path.starts_with(X64));
        assert!(m9::PINS.iter().any(|p| p.name == m9::DXVK.name));
        for (name, hash) in DLLS {
            assert!(name.ends_with(".dll") && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
        }
        // The vendored licence is the tag's, byte for byte (D823).
        let third = crate::util::root().join(THIRD_PARTY);
        for (name, hash) in LICENSE_FILES {
            let got = m9::sha256_of(&third.join(name)).unwrap();
            assert!(hash.is_none_or(|h| h == got), "{name}");
        }
        // None of DXVK's names is a guest DLL of minwine's or an absent one
        // (D735), so `guest-dlls` never overwrites a staged DLL.
        let root = crate::util::root();
        let absent = crate::util::read(&root.join("docs/absent-dlls.txt")).unwrap();
        for (name, _) in DLLS {
            let stem = name.trim_end_matches(".dll");
            assert!(!root.join("guest-dlls").join(stem).exists(), "{name}");
            assert!(!absent.lines().any(|l| l.trim() == name), "{name}");
        }
    }
}
