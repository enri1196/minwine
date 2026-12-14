//! The DLLs minwine takes from the Visual C++ v14 x64 redistributable
//! (`VC_redist.x64.exe`), D859.
//!
//! The bundle's payload containers ([`crate::burn`]) are cabinets whose
//! files are the packages' MSIs and their cabinets. A package cabinet
//! names each file by its MSI `File` table key, which in the observed
//! bundle is the DLL's name and its architecture: `mfc140u.dll_amd64` in
//! `packages\vcRuntimeAdditional_amd64\cab1.cab`, `mfc140u.dll_arm64` in
//! the ARM64 package's. A DLL is taken from the first package cabinet that
//! has `<name>_amd64`; the MSI tables are not read.

use crate::burn::{self, BurnError};
use crate::cab::{CabError, Cabinet};

/// The DLLs taken (D859, D878): MFC's Unicode library, which programs link
/// against (a Razer Chroma DLL a target program Part I ships imports it), and
/// `msvcp140_1.dll`, the C++ library's second part, which The target program's
/// `a third-party DLL` imports.
pub const MFC: &[&str] = &["mfc140u.dll", "msvcp140_1.dll"];

/// A file key's architecture suffix for x64.
const AMD64: &str = "_amd64";

/// A DLL taken from the bundle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    /// The name it is installed under, as asked.
    pub name: String,
    pub bytes: Vec<u8>,
    /// Its `VS_FIXEDFILEINFO` file version, when it has one.
    pub version: Option<[u16; 4]>,
}

/// Why the bundle gave no DLLs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Burn(BurnError),
    /// A container or a package cabinet that does not read.
    Cab(CabError),
    /// No package cabinet has these DLLs.
    Missing(Vec<String>),
    /// A file taken is not a PE32+ x64 DLL.
    NotX64Dll(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Burn(e) => write!(f, "{e}"),
            Error::Cab(e) => write!(f, "{e}"),
            Error::Missing(names) => write!(f, "no x64 package holds {}", names.join(", ")),
            Error::NotX64Dll(name) => write!(f, "{name} in the bundle is not a PE32+ x64 DLL"),
        }
    }
}

impl std::error::Error for Error {}

impl From<BurnError> for Error {
    fn from(e: BurnError) -> Error {
        Error::Burn(e)
    }
}

impl From<CabError> for Error {
    fn from(e: CabError) -> Error {
        Error::Cab(e)
    }
}

/// The x64 DLLs `names` from the bundle `exe`, in `names`' order.
pub fn take(exe: &[u8], names: &[&str]) -> Result<Vec<Taken>, Error> {
    let keys: Vec<String> = names.iter().map(|n| format!("{n}{AMD64}")).collect();
    let mut found: Vec<Option<Vec<u8>>> = vec![None; names.len()];
    for container in burn::containers(exe)?.into_iter().skip(1) {
        // Every member: which one is a package cabinet shows only once it
        // is out, and the container is one folder decoded in one pass.
        for (_, member) in Cabinet::parse(container)?.extract(|_| true)? {
            if !member.starts_with(b"MSCF") {
                continue;
            }
            let package = Cabinet::parse(&member)?;
            let wanted = |name: &str| keys.iter().position(|k| k.eq_ignore_ascii_case(name));
            if !package.files().iter().any(|e| wanted(&e.name).is_some_and(|i| found[i].is_none())) {
                continue;
            }
            for (name, bytes) in package.extract(|e| wanted(&e.name).is_some())? {
                if let Some(i) = wanted(&name)
                    && found[i].is_none()
                {
                    found[i] = Some(bytes);
                }
            }
            if found.iter().all(Option::is_some) {
                break;
            }
        }
    }
    let missing: Vec<String> =
        names.iter().zip(&found).filter(|(_, f)| f.is_none()).map(|(n, _)| (*n).to_string()).collect();
    if !missing.is_empty() {
        return Err(Error::Missing(missing));
    }
    names
        .iter()
        .zip(found)
        .map(|(n, bytes)| {
            let bytes = bytes.expect("checked above");
            if !is_x64_dll(&bytes) {
                return Err(Error::NotX64Dll((*n).to_string()));
            }
            Ok(Taken { name: (*n).to_string(), version: file_version(&bytes), bytes })
        })
        .collect()
}

/// Whether `bytes` start as a PE32+ x64 DLL: `MZ`, `PE\0\0`, machine
/// AMD64, `IMAGE_FILE_DLL`, the PE32+ optional header. The loader checks
/// the rest when a program loads it.
pub fn is_x64_dll(bytes: &[u8]) -> bool {
    use pe_core::image::{IMAGE_DOS_SIGNATURE, IMAGE_NT_OPTIONAL_HDR64_MAGIC, IMAGE_NT_SIGNATURE, ImageHeaders};
    const AMD64: u16 = 0x8664;
    const FILE_DLL: u16 = 0x2000;
    let r: &[u8] = bytes;
    let Ok(nt) = ImageHeaders::e_lfanew(r, 0) else { return false };
    let h = ImageHeaders::new(r, u64::from(nt));
    // FileHeader.Characteristics: 18 bytes into the file header, which
    // follows the 4-byte signature.
    let characteristics =
        usize::try_from(nt).ok().and_then(|nt| bytes.get(nt + 22..nt + 24)).map(|c| u16::from_le_bytes([c[0], c[1]]));
    ImageHeaders::dos_magic(r, 0) == Ok(IMAGE_DOS_SIGNATURE)
        && h.signature() == Ok(IMAGE_NT_SIGNATURE)
        && h.machine() == Ok(AMD64)
        && h.magic() == Ok(IMAGE_NT_OPTIONAL_HDR64_MAGIC)
        && characteristics.is_some_and(|c| c & FILE_DLL != 0)
}

/// The `VS_FIXEDFILEINFO` file version of the PE file `bytes`.
pub fn file_version(bytes: &[u8]) -> Option<[u16; 4]> {
    let block = pe_core::resource_file::version(bytes).ok()?;
    // The fixed info follows the root's header and key (40 bytes);
    // dwFileVersionMS and dwFileVersionLS are at 8 and 12 in it.
    let word = |at: usize| Some(u32::from_le_bytes(block.get(40 + at..44 + at)?.try_into().ok()?));
    let (ms, ls) = (word(8)?, word(12)?);
    Some([(ms >> 16) as u16, ms as u16, (ls >> 16) as u16, ls as u16])
}

/// `a.b.c.d`.
pub fn version_text(v: [u16; 4]) -> String {
    format!("{}.{}.{}.{}", v[0], v[1], v[2], v[3])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{vc_bundle, x64_dll};

    fn redist() -> Vec<u8> {
        vc_bundle(&[("mfc140.dll_amd64", &x64_dll(b"ansi")), ("MFC140U.DLL_AMD64", &x64_dll(b"unicode"))])
    }

    #[test]
    fn the_x64_dlls_come_from_the_package_cabinets() {
        let got = take(&redist(), &["mfc140u.dll", "msvcp140.dll"]).unwrap();
        assert_eq!(got[0], Taken { name: "mfc140u.dll".into(), bytes: x64_dll(b"unicode"), version: None });
        assert_eq!(got[1].bytes, x64_dll(b"msvcp"));
        let both = take(&redist(), MFC).unwrap();
        assert_eq!(both[0].bytes, x64_dll(b"unicode"), "never the ARM64 file");
        assert_eq!(both[1].name, "msvcp140_1.dll");
        assert_eq!(both[1].bytes, x64_dll(b"msvcp1"));
    }

    #[test]
    fn a_dll_no_package_has_is_an_error() {
        assert_eq!(
            take(&redist(), &["mfc140u.dll", "mfcm140u.dll"]).unwrap_err(),
            Error::Missing(vec!["mfcm140u.dll".into()])
        );
        assert_eq!(take(b"MZ", MFC).unwrap_err(), Error::Burn(BurnError::NotPe));
        let not_dll = vc_bundle(&[("mfc140u.dll_amd64", b"MZ but no more")]);
        assert_eq!(take(&not_dll, MFC).unwrap_err(), Error::NotX64Dll("mfc140u.dll".into()));
        let mut exe = x64_dll(b"");
        exe[0x56] = 0x22;
        exe[0x57] = 0;
        assert!(is_x64_dll(&x64_dll(b"")) && !is_x64_dll(&exe), "IMAGE_FILE_DLL is needed");
    }

    #[test]
    fn versions_read_from_the_fixed_file_info() {
        assert_eq!(file_version(b"not a pe"), None);
        assert_eq!(version_text([14, 52, 37025, 0]), "14.52.37025.0");
    }

    /// The user's own copy, if Steam downloaded it (D859): not in CI
    /// (`cargo test -p redist -- --ignored`), and a pass without the file.
    #[test]
    #[ignore = "reads the user's Steam library"]
    fn the_users_vc_redist_gives_mfc140u() {
        let Some(home) = std::env::var_os("HOME") else { return };
        let path = std::path::Path::new(&home).join(
            ".local/share/Steam/steamapps/common/Steamworks Shared/_CommonRedist/vcredist/2022/VC_redist.x64.exe",
        );
        let Ok(exe) = std::fs::read(&path) else {
            eprintln!("skipped: no {}", path.display());
            return;
        };
        let got = take(&exe, MFC).unwrap();
        assert_eq!(got.len(), MFC.len());
        assert_eq!(&got[0].bytes[..2], b"MZ");
        for g in &got {
            eprintln!("{} {}", g.name, g.version.map_or("(no version)".into(), version_text));
            assert!(g.version.is_some(), "{}", g.name);
        }
    }
}
