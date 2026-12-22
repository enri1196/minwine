//! The host's CA bundle as the prefix's `AuthRoot` store (D863): every
//! certificate of the distribution's bundle becomes an entry of
//! `HKLM\SOFTWARE\Microsoft\SystemCertificates\AuthRoot\Certificates`, which
//! wintrust reads beside the `ROOT` store (D739 §5). The store follows the
//! bundle: an entry the bundle no longer has is removed.
//!
//! The import leaves a stamp beside the hives (D1061): which bundle file, in
//! which state, went into which store. A run that finds its own bundle on
//! the stamp reads neither the bundle nor the store.

use std::ffi::OsStr;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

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
/// The stamp's file in the prefix's registry directory (D1061).
const STAMP: &str = "authroot.stamp";
/// What the import makes of a bundle. Raise it with every change to
/// [`certificates`], [`element`], [`thumbprint`] or [`sync`] that makes
/// another store from the same bundle: older stamps then mean an import.
const IMPORT_VERSION: u32 = 1;
/// A bundle changed more recently than this gets no stamp: a second change
/// within the file system's clock tick would leave its times as they are.
const SETTLED: Duration = Duration::from_secs(2);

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
    import_bundle(prefix, user, &path, SystemTime::now())
}

/// The stamp of `bundle`, a file in the state `m`, in the store of
/// `prefix` as it is now; `None` when the prefix has no store, or for a
/// bundle that is not a regular file (its state says nothing).
fn stamp(prefix: &Path, bundle: &Path, m: &Metadata) -> Option<Vec<u8>> {
    if !m.is_file() {
        return None;
    }
    let store: String = Store::machine_hive_id(prefix)?.iter().map(|b| format!("{b:02x}")).collect();
    let mut s = format!(
        "minwine AuthRoot import {IMPORT_VERSION}\nstore {store}\nfile {} {} {}\nmtime {} {}\nctime {} {}\npath ",
        m.dev(),
        m.ino(),
        m.size(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    )
    .into_bytes();
    s.extend_from_slice(bundle.as_os_str().as_bytes());
    s.extend_from_slice(b"\nend\n");
    Some(s)
}

/// The bundle's bytes, and its state if it held still while it was read and
/// has been so for [`SETTLED`] at `now`.
fn read_bundle(path: &Path, now: SystemTime) -> io::Result<(Vec<u8>, Option<Metadata>)> {
    let mut f = File::open(path)?;
    let before = f.metadata()?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)?;
    let after = f.metadata()?;
    let state = |m: &Metadata| (m.size(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec());
    let changed = SystemTime::UNIX_EPOCH + Duration::new(after.ctime().max(0) as u64, after.ctime_nsec() as u32);
    let settled = state(&before) == state(&after) && now.duration_since(changed).is_ok_and(|d| d >= SETTLED);
    Ok((bytes, settled.then_some(after)))
}

/// The stamp file, emptied (which no bundle matches) and locked: imports of
/// one prefix run one at a time, so that the stamp left is that of the last
/// one.
fn claim_stamp(path: &Path) -> io::Result<File> {
    let f = fs::OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(path)?;
    f.lock()?;
    f.set_len(0)?;
    Ok(f)
}

/// [`import`] of the bundle at `path`, unless the prefix's stamp is its
/// (D1061).
fn import_bundle(prefix: &Path, user: &str, path: &Path, now: SystemTime) -> Option<String> {
    let stamp_path = Store::dir(prefix).join(STAMP);
    let current = fs::metadata(path).ok().and_then(|m| stamp(prefix, path, &m));
    if current.is_some_and(|s| fs::read(&stamp_path).is_ok_and(|b| b == s)) {
        return None;
    }
    let (roots, state) = match read_bundle(path, now) {
        Ok((b, state)) => (certificates(&b), state),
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
    let failed = |e: Error| Some(format!("host roots: the prefix's AuthRoot store: {e} (D863)"));
    let store = match Store::open(prefix, user) {
        Ok(s) => s,
        Err(e) => return failed(e),
    };
    // A stamp that cannot be emptied must not outlive this import.
    let claimed = claim_stamp(&stamp_path).inspect_err(|_| drop(fs::remove_file(&stamp_path)));
    let hive = store.hive(HiveKind::Machine);
    if let Err(e) = sync(hive, &roots) {
        return failed(e);
    }
    let left = claimed.and_then(|mut f| {
        let Some(s) = state.and_then(|m| stamp(prefix, path, &m)) else { return Ok(()) };
        // On stable storage first: a host crash must not keep the stamp
        // and lose the commit.
        hive.flush().map_err(|e| io::Error::other(e.to_string()))?;
        f.write_all(&s)
    });
    left.err()
        .map(|e| format!("host roots: {}: {e}; the next run imports the bundle again (D1061)", stamp_path.display()))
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

    /// A prefix with a store, and a bundle of [`ROOT_CERT`] beside it.
    struct Fixture {
        dir: PathBuf,
        prefix: PathBuf,
        bundle: PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    impl Fixture {
        fn new(name: &str) -> Fixture {
            let dir = std::env::temp_dir().join(format!("minwine-host-roots-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            let (prefix, bundle) = (dir.join("prefix"), dir.join("bundle.pem"));
            fs::create_dir_all(&prefix).unwrap();
            fs::write(&bundle, pem(ROOT_CERT)).unwrap();
            Fixture { dir, prefix, bundle }
        }

        fn stamp(&self) -> PathBuf {
            Store::dir(&self.prefix).join(STAMP)
        }

        /// Import `bundle`, as a run an hour later, when it has settled.
        fn import(&self, bundle: &Path) -> Option<String> {
            import_bundle(&self.prefix, "minwine", bundle, SystemTime::now() + Duration::from_secs(3600))
        }

        fn names(&self) -> Vec<String> {
            let store = Store::open(&self.prefix, "minwine").unwrap();
            let path: Vec<Vec<u16>> = STORE.iter().map(|p| registry::utf16(p)).collect();
            let parts: Vec<&[u16]> = path.iter().map(Vec::as_slice).collect();
            let names = store.hive(HiveKind::Machine).read(|t| {
                let Some(id) = t.lookup(ROOT, &parts) else { return Vec::new() };
                t.key(id).unwrap().subkeys().map(|s| String::from_utf16_lossy(t.key(s).unwrap().name())).collect()
            });
            names.unwrap()
        }

        /// Empty the store: an import that ran shows.
        fn clear(&self) {
            let store = Store::open(&self.prefix, "minwine").unwrap();
            sync(store.hive(HiveKind::Machine), &[]).unwrap();
        }

        /// Whether an import of the bundle runs.
        fn imports(&self) -> bool {
            self.clear();
            assert_eq!(self.import(&self.bundle), None);
            !self.names().is_empty()
        }
    }

    /// D1061: an identical bundle is imported once; a program's change to
    /// the store then stays.
    #[test]
    fn an_unchanged_bundle_is_not_imported_again() {
        let f = Fixture::new("unchanged");
        assert_eq!(f.import(&f.bundle), None);
        assert_eq!(f.names(), [thumbprint(ROOT_CERT)]);
        assert!(!f.imports());
    }

    #[test]
    fn a_changed_or_another_bundle_is_imported() {
        let f = Fixture::new("changed");
        assert_eq!(f.import(&f.bundle), None);
        // The same length and modification time: ctime tells.
        let m = fs::metadata(&f.bundle).unwrap();
        fs::write(&f.bundle, pem(ROOT_CERT)).unwrap();
        fs::File::options().write(true).open(&f.bundle).unwrap().set_modified(m.modified().unwrap()).unwrap();
        assert!(f.imports());
        assert!(!f.imports());
        // Another file in its place, with the same content.
        let new = f.dir.join("new.pem");
        fs::write(&new, pem(ROOT_CERT)).unwrap();
        fs::rename(&new, &f.bundle).unwrap();
        assert!(f.imports());
        // Another path, as a changed SSL_CERT_FILE gives, even to the same
        // file, and back.
        let link = f.dir.join("link.pem");
        std::os::unix::fs::symlink(&f.bundle, &link).unwrap();
        let other = f.dir.join("other.pem");
        fs::write(&other, pem(OTHER_CERT)).unwrap();
        assert_eq!(f.import(&other), None);
        assert_eq!(f.names(), [thumbprint(OTHER_CERT)]);
        assert_eq!(f.import(&link), None);
        assert_eq!(f.names(), [thumbprint(ROOT_CERT)]);
        assert!(f.imports());
        assert!(!f.imports());
    }

    #[test]
    fn a_missing_damaged_or_older_stamp_means_an_import() {
        let f = Fixture::new("stamp");
        assert_eq!(f.import(&f.bundle), None);
        let good = fs::read(f.stamp()).unwrap();
        let text = String::from_utf8(good.clone()).unwrap();
        let first = format!("import {IMPORT_VERSION}\n");
        assert!(text.contains(&first));
        for bad in [Vec::new(), good[..good.len() - 1].to_vec(), text.replace(&first, "import 0\n").into_bytes()] {
            fs::write(f.stamp(), &bad).unwrap();
            assert!(f.imports());
            assert_eq!(fs::read(f.stamp()).unwrap(), good, "the stamp is written anew");
            assert!(!f.imports());
        }
        fs::remove_file(f.stamp()).unwrap();
        assert!(f.imports());
    }

    #[test]
    fn a_deleted_or_recreated_store_means_an_import() {
        let f = Fixture::new("recreated");
        assert_eq!(f.import(&f.bundle), None);
        fs::remove_dir_all(Store::dir(&f.prefix)).unwrap();
        assert_eq!(f.import(&f.bundle), None);
        assert_eq!(f.names(), [thumbprint(ROOT_CERT)]);
        assert!(!f.imports());
        // The hives alone, the stamp left behind; the store made again
        // before the import, as the prefix's set-up does, or by it.
        for made_first in [false, true] {
            fs::remove_file(Store::dir(&f.prefix).join("machine.hive")).unwrap();
            if made_first {
                Store::create_if_missing(&f.prefix, "minwine").unwrap();
            }
            assert!(f.stamp().exists());
            assert_eq!(f.import(&f.bundle), None);
            assert_eq!(f.names(), [thumbprint(ROOT_CERT)]);
        }
    }

    /// A bundle without certificates, or none, leaves the store and its
    /// stamp; an import that fails leaves no stamp.
    #[test]
    fn failures_leave_no_stamp_of_what_was_not_imported() {
        let f = Fixture::new("failures");
        assert_eq!(f.import(&f.bundle), None);
        let empty = f.dir.join("empty.pem");
        fs::write(&empty, "nothing").unwrap();
        for bad in [empty, f.dir.join("missing.pem")] {
            assert!(f.import(&bad).is_some(), "logged at every run");
            assert!(f.import(&bad).is_some());
            assert_eq!(f.names(), [thumbprint(ROOT_CERT)]);
        }
        assert!(!f.imports());
        // The journal damaged: the store does not open.
        let log = Store::dir(&f.prefix).join("machine.log");
        let journal = fs::read(&log).unwrap();
        fs::write(&log, b"junk").unwrap();
        fs::write(f.stamp(), "").unwrap();
        assert!(f.import(&f.bundle).unwrap().contains("AuthRoot store"));
        assert_eq!(fs::read(f.stamp()).unwrap(), b"");
        fs::write(&log, journal).unwrap();
        assert!(f.imports());
    }

    /// The import itself does not depend on the stamp.
    #[test]
    fn a_stamp_that_cannot_be_written_stops_nothing() {
        let f = Fixture::new("unwritable");
        Store::create_if_missing(&f.prefix, "minwine").unwrap();
        fs::create_dir(f.stamp()).unwrap();
        for _ in 0..2 {
            f.clear();
            assert!(f.import(&f.bundle).unwrap().contains("the next run imports the bundle again"));
            assert_eq!(f.names(), [thumbprint(ROOT_CERT)]);
        }
    }

    /// A bundle changed a moment ago could change again without its times
    /// showing it.
    #[test]
    fn a_bundle_just_changed_gets_no_stamp() {
        let f = Fixture::new("fresh");
        for _ in 0..2 {
            f.clear();
            assert_eq!(import_bundle(&f.prefix, "minwine", &f.bundle, SystemTime::now()), None);
            assert_eq!(f.names(), [thumbprint(ROOT_CERT)]);
        }
        assert!(f.imports());
        assert!(!f.imports());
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
