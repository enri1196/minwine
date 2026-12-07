//! The real programs' signatures (D739 §1): Notepad++ 8.9.9's
//! `notepad++.exe`, `updater/GUP.exe` and `plugins/Config/nppPluginList.dll`
//! and SumatraPDF 3.6.1's executable, found under the directory named by
//! `MINWINE_SIGNED_SAMPLES` (the targets' zips unpacked). Skipped when it
//! is unset or a file is missing; no network.

use std::path::{Path, PathBuf};
use std::string::String;
use std::vec::Vec;

use super::{Rc, collect, now};
use crate::cert::Cert;
use crate::name::{self, Para};
use crate::pe::Image;
use crate::pkcs7::SignedData;
use crate::roots::{Anchor, pinned};
use crate::trust::{Policy, verify_file};
use crate::{CERT_KEY_IDENTIFIER_PROP_ID, Property, property, status};

fn find(dir: &Path, file: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find(&p, file) {
                return Some(f);
            }
        } else if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(file)) {
            return Some(p);
        }
    }
    None
}

fn sample(file: &str) -> Option<Vec<u8>> {
    let dir = std::env::var_os("MINWINE_SIGNED_SAMPLES")?;
    let p = find(Path::new(&dir), file);
    if p.is_none() {
        std::eprintln!("skipped: {file} not under MINWINE_SIGNED_SAMPLES");
    }
    std::fs::read(p?).ok()
}

/// What Notepad++'s `verifySignedBinary` and SumatraPDF's
/// `GetExecutableSignerTemp` read: the signer's subject (X.500 form), key
/// identifier and simple display name.
fn signer_strings(file: &[u8]) -> (String, String, String) {
    let image = Image::parse(file).unwrap();
    let sd = SignedData::parse(image.signature).unwrap();
    let signer = sd.signer(0).unwrap();
    let cert = sd.find_cert(signer.sid).unwrap();
    let subject = collect(|mut o| name::name_to_str(cert.subject, name::CERT_X500_NAME_STR, &mut o));
    let key = match property(&mut Rc, &cert, CERT_KEY_IDENTIFIER_PROP_ID) {
        Property::Bytes(b) => b.iter().map(|b| std::format!("{b:02X}")).collect(),
        other => panic!("key id: {other:?}"),
    };
    let display =
        collect(|mut o| name::get_name_string(&cert, name::CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, Para::None, &mut o));
    (subject, key, display)
}

fn anchors() -> Vec<Anchor<'static>> {
    pinned().collect()
}

#[test]
fn notepad_plus_plus_files_verify_and_name_their_signer() {
    for f in ["GUP.exe", "notepad++.exe", "nppPluginList.dll"] {
        let Some(bytes) = sample(f) else { continue };
        let v = verify_file(&mut Rc, &bytes, &anchors(), &Policy::of_flags(0, now()));
        assert_eq!(v.result, status::ERROR_SUCCESS, "{f}: {:#x}", v.result);
        // Long after the leaf expires (2028-10-09), the timestamp keeps it valid.
        let later = super::at(2035, 1, 1, 0, 0, 0);
        assert_eq!(verify_file(&mut Rc, &bytes, &anchors(), &Policy::of_flags(0, later)).result, 0, "{f}");
        // With the lifetime flag it expires.
        let v = verify_file(&mut Rc, &bytes, &anchors(), &Policy::of_flags(0x800, later));
        assert_eq!(v.result, status::CERT_E_EXPIRED, "{f}");
        let (subject, key, display) = signer_strings(&bytes);
        assert_eq!(subject, "C=FR, S=Île-de-France, L=Paris, O=\"NOTEPAD++\", CN=\"NOTEPAD++\", E=don.h@free.fr");
        assert_eq!(key, "CC0D94922CDA3A18A7D286138525AF9C3942E9E7");
        assert_eq!(display, "NOTEPAD++");
        // Tampering with one byte of code breaks the digest.
        let mut t = bytes.clone();
        t[0x1000] ^= 1;
        assert_eq!(
            verify_file(&mut Rc, &t, &anchors(), &Policy::of_flags(0, now())).result,
            status::TRUST_E_BAD_DIGEST
        );
        // With no roots it is untrusted.
        assert_eq!(verify_file(&mut Rc, &bytes, &[], &Policy::of_flags(0, now())).result, status::TRUST_E_TIME_STAMP);
    }
}

#[test]
fn sumatrapdf_verifies_and_names_its_signer() {
    let Some(bytes) = sample("SumatraPDF-3.6.1-64.exe") else { return };
    let v = verify_file(&mut Rc, &bytes, &anchors(), &Policy::of_flags(0, now()));
    assert_eq!(v.result, status::ERROR_SUCCESS, "{:#x}", v.result);
    let (subject, _, display) = signer_strings(&bytes);
    assert_eq!(display, "Krzysztof Kowalczyk");
    assert_eq!(subject, "C=PL, S=małopolskie, L=Kraków, O=Krzysztof Kowalczyk, CN=Krzysztof Kowalczyk");
    // Only the code-signing root: the timestamp's chain is not trusted.
    let only: Vec<Anchor<'static>> =
        pinned().filter(|a| a.cert.subject != pinned().nth(3).unwrap().cert.subject).collect();
    assert_eq!(verify_file(&mut Rc, &bytes, &only, &Policy::of_flags(0, now())).result, status::TRUST_E_TIME_STAMP);
}

#[test]
fn every_real_certificate_parses_and_lays_out() {
    for f in ["GUP.exe", "SumatraPDF-3.6.1-64.exe"] {
        let Some(bytes) = sample(f) else { continue };
        let image = Image::parse(&bytes).unwrap();
        let sd = SignedData::parse(image.signature).unwrap();
        assert!(sd.certificates().count() >= 2);
        for c in sd.certificates() {
            let size = crate::layout::context_size(&c);
            let mut out = std::vec![0u8; size];
            crate::layout::write_context(&c, 0x1000_0000, 0x2000, &mut out);
            assert!(Cert::parse(c.raw).is_ok());
        }
        let s = sd.signer(0).unwrap();
        let size = crate::layout::signer_info_size(&s);
        let mut out = std::vec![0u8; size];
        crate::layout::write_signer_info(&s, 0x3000_0000, &mut out);
    }
}
