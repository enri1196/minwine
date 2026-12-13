//! The host's CA bundle as the prefix's `AuthRoot` store (D863): every
//! certificate of the distribution's bundle becomes an entry of
//! `HKLM\SOFTWARE\Microsoft\SystemCertificates\AuthRoot\Certificates`, which
//! wintrust reads beside the `ROOT` store (D739 §5). The store follows the
//! bundle: an entry the bundle no longer has is removed.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use certs::cert::Cert;
use certs::pem::HOST_BUNDLES;
use certs::roots::{CERT_CERT_PROP_ID, PropHeader};
use nt_types::abi::Plain;
use registry::{Error, Hive, HiveKind, KeyId, ROOT, Store};
use sha1::Digest as _;

/// The store's key below the machine hive's root.
const STORE: [&str; 5] = ["SOFTWARE", "Microsoft", "SystemCertificates", "AuthRoot", "Certificates"];
/// `REG_BINARY`.
const REG_BINARY: u32 = 3;

/// The bundle to read: `SSL_CERT_FILE` when it is set and not empty (as
/// OpenSSL reads it), else the first of [`HOST_BUNDLES`] that exists.
pub fn bundle_path(ssl_cert_file: Option<&OsStr>, exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    if let Some(f) = ssl_cert_file.filter(|f| !f.is_empty()) {
        return Some(PathBuf::from(f));
    }
    HOST_BUNDLES.iter().map(Path::new).find(|p| exists(p)).map(Path::to_path_buf)
}

/// The certificates of a PEM bundle: each `CERTIFICATE` block that decodes
/// to one X.509 certificate. Other blocks and broken ones are skipped.
pub fn certificates(pem: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for block in certs::pem::certificate_blocks(pem) {
        let mut der = vec![0u8; block.len() * 3 / 4];
        if let Some(n) = certs::pem::base64_decode(block, &mut der) {
            der.truncate(n);
            if Cert::parse(&der).is_ok() {
                out.push(der);
            }
        }
    }
    out
}

/// A store entry's `Blob` value: a serialized certificate element of one
/// `CERT_CERT_PROP_ID` record, the form D739 §5 reads.
pub fn element(der: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; PropHeader::SIZE];
    PropHeader { id: CERT_CERT_PROP_ID, encoding: 1, length: der.len() as u32 }.write_to(&mut out);
    out.extend_from_slice(der);
    out
}

/// The entry's key name: the certificate's SHA-1, upper-case hex.
pub fn thumbprint(der: &[u8]) -> String {
    sha1::Sha1::digest(der).iter().map(|b| format!("{b:02X}")).collect()
}

/// Make the machine hive's `AuthRoot` store hold exactly `roots`:
/// `(added, removed)`. Entries already equal are not written again.
pub fn sync(hive: &Hive, roots: &[Vec<u8>]) -> Result<(usize, usize), Error> {
    let wanted: Vec<(Vec<u16>, Vec<u8>)> =
        roots.iter().map(|d| (registry::utf16(&thumbprint(d)), element(d))).collect();
    let blob = registry::utf16("Blob");
    hive.write(|txn| {
        let mut store: KeyId = ROOT;
        for part in STORE {
            store = txn.create_key(store, &registry::utf16(part), None, 0)?.0;
        }
        let tree = txn.tree();
        let mut old: Vec<(KeyId, Vec<u16>)> = Vec::new();
        for id in tree.key(store).ok_or(Error::KeyDeleted)?.subkeys() {
            if let Some(k) = tree.key(id) {
                old.push((id, k.name().to_vec()));
            }
        }
        let mut removed = 0;
        for (id, name) in old {
            if !wanted.iter().any(|(w, _)| registry::tree::eq_fold(w, &name)) && txn.delete_key(id).is_ok() {
                removed += 1;
            }
        }
        let mut added = 0;
        for (name, data) in &wanted {
            let (id, new) = txn.create_key(store, name, None, 0)?;
            txn.set_value(id, &blob, REG_BINARY, data)?;
            added += usize::from(new);
        }
        Ok((added, removed))
    })
}

/// `minwine run`'s prefix set-up (D863): the host's bundle into the
/// prefix's `AuthRoot` store. The line to log, if any: a missing or
/// unreadable bundle, or one without certificates, leaves the store as it
/// is (empty in a new prefix: wintrust then trusts the pinned roots and the
/// `ROOT` store only).
pub fn import(prefix: &Path, user: &str) -> Option<String> {
    let env = std::env::var_os("SSL_CERT_FILE");
    let Some(path) = bundle_path(env.as_deref(), Path::exists) else {
        return Some("host roots: no CA bundle found; the prefix's AuthRoot store is left as it is (D863)".into());
    };
    let roots = match fs::read(&path) {
        Ok(b) => certificates(&b),
        Err(e) => {
            return Some(format!(
                "host roots: {}: {e}; the prefix's AuthRoot store is left as it is (D863)",
                path.display()
            ));
        }
    };
    if roots.is_empty() {
        return Some(format!(
            "host roots: {} holds no certificate; the prefix's AuthRoot store is left as it is (D863)",
            path.display()
        ));
    }
    let r = Store::open(prefix, user).and_then(|s| sync(s.hive(HiveKind::Machine), &roots));
    r.err().map(|e| format!("host roots: the prefix's AuthRoot store: {e} (D863)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A self-signed certificate from the repository (D739's pinned root).
    const ROOT_CERT: &[u8] = include_bytes!("../../certs/roots/globalsign-code-signing-root-r45.cer");
    const OTHER_CERT: &[u8] = include_bytes!("../../certs/roots/certum-trusted-network-ca.cer");

    fn encode(der: &[u8]) -> String {
        const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in der.chunks(3) {
            let n = c.iter().enumerate().fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
            for i in 0..4 {
                s.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
            }
        }
        s.as_bytes().chunks(64).map(|l| std::str::from_utf8(l).unwrap()).collect::<Vec<_>>().join("\n")
    }

    fn pem(der: &[u8]) -> String {
        format!("-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n", encode(der))
    }

    #[test]
    fn ssl_cert_file_wins_then_the_first_bundle_that_exists() {
        let none = |_: &Path| false;
        let all = |_: &Path| true;
        assert_eq!(bundle_path(Some(OsStr::new("/x/my.pem")), none), Some("/x/my.pem".into()));
        assert_eq!(bundle_path(Some(OsStr::new("")), all), Some(HOST_BUNDLES[0].into()), "empty is unset");
        assert_eq!(bundle_path(None, none), None);
        for (i, want) in HOST_BUNDLES.iter().enumerate() {
            let only = |p: &Path| p == Path::new(want) || HOST_BUNDLES[i + 1..].iter().any(|b| p == Path::new(b));
            assert_eq!(bundle_path(None, only), Some(PathBuf::from(want)));
        }
    }

    #[test]
    fn a_real_file_is_found_through_the_filesystem() {
        let dir = std::env::temp_dir().join(format!("minwine-host-roots-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bundle.pem");
        fs::write(&f, pem(ROOT_CERT)).unwrap();
        let got = bundle_path(Some(f.as_os_str()), Path::exists).unwrap();
        assert_eq!(certificates(&fs::read(got).unwrap()), vec![ROOT_CERT.to_vec()]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bundles_give_their_certificates_and_skip_the_rest() {
        let text = format!(
            "# comment\n{}junk\n-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n{}\
             -----BEGIN CERTIFICATE-----\nnot base64!\n-----END CERTIFICATE-----\n\
             -----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n-----BEGIN CERTIFICATE-----\n",
            pem(ROOT_CERT),
            pem(OTHER_CERT)
        );
        assert_eq!(certificates(text.as_bytes()), vec![ROOT_CERT.to_vec(), OTHER_CERT.to_vec()]);
        assert!(certificates(b"").is_empty());
    }

    /// The host's own bundle parses whole: not in CI (`cargo test -p cli --
    /// --ignored`), and a pass without one.
    #[test]
    #[ignore = "reads the host's CA bundle"]
    fn the_hosts_bundle_parses_whole() {
        let Some(path) = bundle_path(std::env::var_os("SSL_CERT_FILE").as_deref(), Path::exists) else { return };
        let text = fs::read(&path).unwrap();
        let blocks = certs::pem::certificate_blocks(&text).count();
        let got = certificates(&text);
        eprintln!("{}: {} certificates", path.display(), got.len());
        assert_eq!(got.len(), blocks);
        assert!(blocks > 0);
    }

    #[test]
    fn an_element_is_what_wintrust_reads_back() {
        let blob = element(ROOT_CERT);
        let anchor = certs::trust::store_anchor(&blob).unwrap();
        assert_eq!(anchor.cert.raw, ROOT_CERT);
        assert!(anchor.usages.allows(certs::oid::CODE_SIGNING) && anchor.usages.allows(certs::oid::TIME_STAMPING));
        assert_eq!(thumbprint(ROOT_CERT), "4EFC31460C619ECAE59C1BCE2C008036D94C84B8");
    }

    #[test]
    fn the_store_follows_the_bundle() {
        let dir = std::env::temp_dir().join(format!("minwine-host-roots-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = Store::open(&dir, "minwine").unwrap();
        let hive = store.hive(HiveKind::Machine);
        let both = [ROOT_CERT.to_vec(), OTHER_CERT.to_vec()];
        assert_eq!(sync(hive, &both).unwrap(), (2, 0));
        assert_eq!(sync(hive, &both).unwrap(), (0, 0), "nothing new");
        let seq = hive.sequence().unwrap();
        assert_eq!(sync(hive, &both).unwrap(), (0, 0));
        assert_eq!(hive.sequence().unwrap(), seq, "an unchanged bundle commits nothing");
        assert_eq!(sync(hive, &[OTHER_CERT.to_vec()]).unwrap(), (0, 1));
        let path: Vec<Vec<u16>> = STORE.iter().map(|p| registry::utf16(p)).collect();
        let names = hive
            .read(|t| {
                let parts: Vec<&[u16]> = path.iter().map(Vec::as_slice).collect();
                let id = t.lookup(ROOT, &parts).unwrap();
                let k = t.key(id).unwrap();
                k.subkeys()
                    .map(|s| {
                        let e = t.key(s).unwrap();
                        let v = e.value(&registry::utf16("Blob")).unwrap();
                        (String::from_utf16_lossy(e.name()), v.ty, v.data.clone())
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap();
        assert_eq!(names, vec![(thumbprint(OTHER_CERT), REG_BINARY, element(OTHER_CERT))]);
        drop(store);
        fs::remove_dir_all(&dir).unwrap();
    }
}
