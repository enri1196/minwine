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
use crate::pem::{HOST_BUNDLES, base64_decode, certificate_blocks};
use crate::pkcs7::SignedData;
use crate::roots::{Anchor, Usages, pinned};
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

/// Whether `a`'s subject has `text` in it.
fn named(a: &Anchor<'_>, text: &str) -> bool {
    collect(|mut o| name::name_to_str(a.cert.subject, name::CERT_X500_NAME_STR, &mut o)).contains(text)
}

/// The host's CA bundle as `minwine run` finds it (D863): `SSL_CERT_FILE`,
/// else the first of [`HOST_BUNDLES`] that exists; `None` without one.
fn host_bundle() -> Option<(PathBuf, Vec<Vec<u8>>)> {
    let path = match std::env::var_os("SSL_CERT_FILE").filter(|f| !f.is_empty()) {
        Some(f) => PathBuf::from(f),
        None => HOST_BUNDLES.iter().map(PathBuf::from).find(|p| p.exists())?,
    };
    let text = std::fs::read(&path).ok()?;
    let mut out = Vec::new();
    for block in certificate_blocks(&text) {
        let mut der = std::vec![0u8; block.len()];
        let n = base64_decode(block, &mut der)?;
        der.truncate(n);
        out.push(der);
    }
    Some((path, out))
}

/// a target program's `steam_api64.dll` (Steamworks SDK 1.65, Valve's
/// DigiCert-signed copy, D863) against the host's CA bundle: the user's own
/// files, not in CI (`cargo test -p certs -- --ignored`), and a pass
/// without them.
#[test]
#[ignore = "reads the user's Steam library and the host's CA bundle"]
fn hogwarts_legacy_steam_api64_verifies_through_the_host_bundle() {
    let Some(home) = std::env::var_os("HOME") else { return };
    let path = Path::new(&home).join(
        ".local/share/Steam/steamapps/common/Hogwarts Legacy/Engine/Binaries/ThirdParty/Steamworks/Steamv165/Win64/steam_api64.dll",
    );
    let Ok(bytes) = std::fs::read(&path) else {
        std::eprintln!("skipped: no {}", path.display());
        return;
    };
    let Some((bundle, ders)) = host_bundle() else {
        std::eprintln!("skipped: no host CA bundle");
        return;
    };
    let (_, _, display) = signer_strings(&bytes);
    assert_eq!(display, "Valve Corp.");
    // Before D863: the pinned roots of that time only (the prefix's ROOT
    // store is empty). DigiCert's is one of them since D1207.
    let before: Vec<_> = pinned().filter(|a| !named(a, "DigiCert")).collect();
    let v = verify_file(&mut Rc, &bytes, &before, &Policy::of_flags(0, now()));
    std::eprintln!("pinned roots only: {:#x}", v.result);
    assert_eq!(v.result, status::TRUST_E_TIME_STAMP, "the timestamp's chain fails first");
    let image = Image::parse(&bytes).unwrap();
    let sd = SignedData::parse(image.signature).unwrap();
    let signer = sd.find_cert(sd.signer(0).unwrap().sid).unwrap();
    let want = crate::chain::Want { time: now(), purpose: Some(crate::oid::CODE_SIGNING) };
    let chain = |a: &[Anchor<'_>]| crate::chain::verify(&mut Rc, &signer, sd.certificates(), a, want);
    std::eprintln!("pinned roots only, the signer's chain: {:#x}", chain(&before));
    assert_eq!(chain(&before), status::CERT_E_UNTRUSTEDROOT);
    // After: the pinned roots and every root of the host's bundle, each for
    // every usage, as wintrust reads them from the AuthRoot store.
    let mut all = before;
    all.extend(ders.iter().map(|d| Anchor::new(Cert::parse(d).unwrap(), Usages::All)));
    let v = verify_file(&mut Rc, &bytes, &all, &Policy::of_flags(0, now()));
    std::eprintln!("with {} ({} roots): {:#x}", bundle.display(), ders.len(), v.result);
    assert_eq!(v.result, status::ERROR_SUCCESS, "{:#x}", v.result);
    assert_eq!(chain(&all), status::ERROR_SUCCESS);
}

/// Valve's `Steam.dll` of 2017, which games' wrappers check (D1207): its
/// PKCS #9 time stamp leads to Thawte Timestamping CA, expired since. The
/// user's own file, not in CI, and a pass without it.
#[test]
#[ignore = "reads the user's Steam folder"]
fn steam_dll_has_a_time_stamp_of_an_expired_pinned_root() {
    let Some(home) = std::env::var_os("HOME") else { return };
    let Ok(bytes) = std::fs::read(Path::new(&home).join(".steam/root/legacycompat/Steam.dll")) else { return };
    let policy = Policy::of_flags(0, now());
    let without: Vec<_> = pinned().filter(|a| !named(a, "Thawte Timestamping CA")).collect();
    assert_eq!(verify_file(&mut Rc, &bytes, &without, &policy).result, status::TRUST_E_TIME_STAMP);
    assert_eq!(verify_file(&mut Rc, &bytes, &anchors(), &policy).result, status::ERROR_SUCCESS);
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

/// NVIDIA Streamline's plug-ins as God of War Ragnarök ships them (D1015),
/// in the directory `MINWINE_STREAMLINE_DIR` names (the game's folder);
/// skipped without it. Streamline's `verifyEmbeddedSignature`: the primary
/// signature verifies under `szOID_CERT_STRONG_SIGN_OS_1` with one
/// secondary signature, whose signer's `CNG_RSA_PUBLIC_KEY_BLOB` is the key
/// Streamline embeds (compared by its SHA-256, not copied here).
#[test]
fn streamline_plugins_verify_with_their_nested_nvidia_key() {
    const KEY_SHA256: &str = "0281432f9f20cb6925ddece77d1bf15a17997cd45c7b3ce7243108f8044389c8";
    let Some(dir) = std::env::var_os("MINWINE_STREAMLINE_DIR") else { return };
    let mut all = anchors();
    let bundle = host_bundle().map(|(_, d)| d).unwrap_or_default();
    all.extend(bundle.iter().map(|d| Anchor::new(Cert::parse(d).unwrap(), Usages::All)));
    for f in ["sl.common.dll", "sl.dlss.dll", "sl.dlss_g.dll", "sl.pcl.dll", "sl.reflex.dll"] {
        let Ok(bytes) = std::fs::read(Path::new(&dir).join(f)) else {
            std::eprintln!("skipped: no {f}");
            continue;
        };
        let mut p = Policy::of_flags(0, now());
        p.strong = Some(crate::trust::Strong::Sign);
        let v = verify_file(&mut Rc, &bytes, &all, &p);
        assert_eq!(v.result, status::ERROR_SUCCESS, "{f}: {:#x}", v.result);
        assert_eq!(crate::trust::secondary_count(&bytes), 1, "{f}");
        let blob = super::nested::nested_key_blob(&bytes).unwrap();
        let sha: String = crate::crypto::Crypto::digest(&mut Rc, crate::crypto::HashAlg::Sha256, &[&blob])
            .unwrap()
            .as_bytes()
            .iter()
            .map(|b| std::format!("{b:02x}"))
            .collect();
        assert_eq!((blob.len(), sha.as_str()), (411, KEY_SHA256), "{f}");
        // The nested signature itself: NVIDIA's own self-signed root, which
        // no store trusts.
        p.index = 1;
        let v = verify_file(&mut Rc, &bytes, &all, &p);
        std::eprintln!("{f}: nested signature {:#x}", v.result);
        assert_eq!(v.result, status::CERT_E_UNTRUSTEDROOT, "{f}");
    }
}

/// The cabinets of Microsoft's DirectX redistributable of June 2010 (D1631):
/// the user's own copy, under `MINWINE_SIGNED_SAMPLES`.
#[test]
fn directx_cabinets_verify_under_microsoft_root_authority() {
    for f in ["dxupdate.cab", "Jun2010_d3dx9_43_x86.cab", "Jun2010_XAudio_x64.cab", "Apr2006_MDX1_x86_Archive.cab"] {
        let Some(mut bytes) = sample(f) else { continue };
        let v = |b: &[u8]| verify_file(&mut Rc, b, &anchors(), &Policy::of_flags(0, now())).result;
        assert_eq!(v(&bytes), status::ERROR_SUCCESS, "{f}: {:#x}", v(&bytes));
        assert_eq!(v(&[&bytes[..], b"x"].concat()), status::TRUST_E_BAD_DIGEST, "{f}");
        // In the header, and in the data.
        for at in [8, 0x100] {
            bytes[at] ^= 1;
            assert_eq!(v(&bytes), status::TRUST_E_BAD_DIGEST, "{f}");
            bytes[at] ^= 1;
        }
    }
}
