//! Host tests of DH, DSA and the CAPI blobs (M9 Task 38 slice 2b, D621 item
//! 4, D624 items 2, 4, 5, 8 and 9): native run r1's (and r2's) fixtures
//! imported and re-exported byte for byte in every blob form the run
//! printed, r1's DH agreement and derivations reproduced, Windows' DSA
//! signatures verified and minwine's verified, the FIPS 186 validation of
//! Windows' Seed and Count, the RFC 7919 groups, r1's statuses line by line,
//! and the NIST CAVP DSA vectors of `asym_ffc_vectors.rs` (generated from
//! the fetched files).

use crate::asym::fips186::{self as f, Method};
use crate::asym::secret::{self, How, Plan};
use crate::asym::{self, Answered, Blob, Key, Rng, SetKey, Stage, capi, dh, dsa, ffdhe};
use crate::asym_ffc_vectors as v;
use crate::hash::HashAlg;
use crate::prop::{Answer, Prop};
use crate::status::*;
use crate::tables;
use std::string::{String, ToString};
use std::vec::Vec;

const R1: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r1-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);
const R2: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r2-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);

/// A run's line `observe <key> ...` (the first one).
fn line(run: &'static str, key: &str) -> &'static str {
    let p = std::format!("observe {key} ");
    run.lines().find(|l| l.starts_with(&p)).unwrap_or_else(|| panic!("no {key}"))
}

fn r1(key: &str) -> &'static str {
    line(R1, key)
}

/// The value of `name=` on a line (the first one).
fn field<'a>(line: &'a str, name: &str) -> &'a str {
    let p = std::format!("{name}=");
    line.split(' ').find_map(|w| w.strip_prefix(p.as_str())).unwrap_or_else(|| panic!("no {name} in {line}"))
}

fn st(v: &str) -> u32 {
    u32::from_str_radix(v.trim_start_matches("0x"), 16).unwrap()
}

fn sts(e: u32) -> String {
    std::format!("{e:#x}")
}

fn unhex(s: &str) -> Vec<u8> {
    let s = if s.len().is_multiple_of(2) { s.to_string() } else { std::format!("0{s}") };
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| std::format!("{x:02x}")).collect()
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| i as u8).collect()
}

fn handle(name: &str) -> crate::state::State {
    crate::state::State::open(tables::alg_index(name).unwrap(), 0)
}

/// A deterministic source (tests only, D579).
fn test_fill() -> impl FnMut(&mut [u8]) -> u32 {
    use digest::Digest;
    let mut ctr = 0u64;
    move |dst: &mut [u8]| {
        for chunk in dst.chunks_mut(32) {
            let h = sha2::Sha256::digest(ctr.to_le_bytes());
            ctr += 1;
            chunk.copy_from_slice(&h[..chunk.len()]);
        }
        0
    }
}

/// A printed blob (`blob=` of a fixture or export line).
fn blob(run: &'static str, key: &str) -> Vec<u8> {
    unhex(field(line(run, key), "blob"))
}

fn import(alg: &str, b: Blob, input: &[u8], flags: u32) -> Result<(Key, Vec<u8>), u32> {
    asym::import(&handle(alg), b, input, flags)
}

fn status<T>(r: Result<T, u32>) -> String {
    sts(r.err().unwrap_or(0))
}

/// What the probe's `kprop` prints for a key property.
fn show(k: &Key, m: &[u8], p: Prop) -> String {
    match asym::key_property(k, m, p, 7) {
        Err(e) => std::format!("st:{e:#x}"),
        Ok(Answered::Bytes(b)) => std::format!("len:{}:{}", b.len(), hex(&b)),
        Ok(Answered::Fixed(a)) => match a {
            Answer::Dword(v) => v.to_string(),
            Answer::Spelled(s, _) => s.to_string(),
            Answer::Handle(_) => "alg".to_string(),
            other => {
                let mut b = std::vec![0u8; other.size() as usize];
                other.write(0, &mut b);
                std::format!("len:{}:{}", b.len(), hex(&b))
            }
        },
    }
}

/// Every property on a `props-*` line answered as the run printed it.
fn props_follow(key: &str, k: &Key, m: &[u8]) {
    let l = r1(key);
    for w in l.split(' ').skip(2) {
        let (name, want) = w.split_once('=').unwrap();
        let Some(p) = Prop::from_name(name) else { continue };
        assert_eq!(show(k, m, p), want, "{key} {name}");
    }
}

/// The export lines of `fam-tag-TYPE-export` for `types`: each blob that
/// printed equals minwine's export, its size the printed `query-res`, and
/// its re-import answers as printed (re-exporting the same bytes).
fn exports_follow(run: &'static str, fam: &str, tag: &str, alg: &str, k: &Key, m: &[u8], types: &[(&str, Blob)]) {
    for &(name, b) in types {
        let key = std::format!("{fam}-{tag}-{name}-export");
        let l = line(run, &key);
        let query = field(l, "query");
        let got = asym::export(k, m, b);
        if st(query) != SUCCESS {
            assert_eq!(status(got), query, "{key}");
            continue;
        }
        let out = got.unwrap_or_else(|e| panic!("{key}: {e:#x}"));
        assert_eq!(out.len().to_string(), field(l, "query-res"), "{key}");
        assert_eq!(sts(asym::short_status(b)), field(l, "short"), "{key}");
        if let Some(e) = asym::refused_on_write(k, b) {
            assert_eq!(sts(e), field(l, "larger"), "{key}");
            continue;
        }
        assert_eq!(hex(&out), field(l, "blob"), "{key}");
        let back = import(alg, b, &out, 0);
        assert_eq!(status(back.as_ref().map(|_| ()).map_err(|&e| e)), field(l, "reimport"), "{key}");
        if let Ok((k2, m2)) = back {
            assert_eq!(hex(&asym::export(&k2, &m2, b).unwrap()), hex(&out), "{key} reexport");
        }
    }
}

// ------------------------------------------------------------ DH

const DH_TYPES: [(&str, Blob); 7] = [
    ("DHPUBLICBLOB", Blob::DhPublic),
    ("DHPRIVATEBLOB", Blob::DhPrivate),
    ("CAPIDHPUBLICBLOB", Blob::CapiDhPublic),
    ("CAPIDHPRIVATEBLOB", Blob::CapiDhPrivate),
    ("PUBLICBLOB", Blob::Public),
    ("PRIVATEBLOB", Blob::Private),
    ("RSAPUBLICBLOB", Blob::RsaPublic),
];

#[test]
fn dh_fixtures_import_and_export_every_form_as_windows() {
    for run in [R1, R2] {
        let fx = blob(run, "fixture-dh");
        let (k, m) = import("DH", Blob::DhPrivate, &fx, 0).unwrap();
        assert_eq!((k.bits, k.stage), (1024, Stage::Private));
        assert_eq!(asym::export(&k, &m, Blob::DhPrivate).unwrap(), fx);
        exports_follow(run, "dhblob", "dh", "DH", &k, &m, &DH_TYPES);
        let fxb = blob(run, "fixture-dh-b");
        let (kb, mb) = import("DH", Blob::DhPrivate, &fxb, 0).unwrap();
        assert_eq!(asym::export(&kb, &mb, Blob::DhPrivate).unwrap(), fxb);
    }
    // An RSA blob into DH (r1 `rsablob-import-args into-dh=0xc000000d`).
    let rsa =
        asym::import(&handle("RSA"), Blob::RsaFullPrivate, &unhex(field(r1("fixture-rsa1024"), "blob")), 0).unwrap();
    let public = asym::export(&rsa.0, &rsa.1, Blob::RsaPublic).unwrap();
    assert_eq!(status(import("DH", Blob::RsaPublic, &public, 0)), field(r1("rsablob-import-args"), "into-dh"));
}

#[test]
fn dh_agreement_and_derivations_reproduce_r1() {
    for run in [R1, R2] {
        let (ka, ma) = import("DH", Blob::DhPrivate, &blob(run, "fixture-dh"), 0).unwrap();
        let (kb, mb) = import("DH", Blob::DhPrivate, &blob(run, "fixture-dh-b"), 0).unwrap();
        let pub_b = asym::export(&kb, &mb, Blob::DhPublic).unwrap();
        let (_, mpb) = import("DH", Blob::DhPublic, &pub_b, 0).unwrap();
        let z = dh::agree(&ma, &mpb).unwrap();
        assert_eq!(z, dh::agree(&mb, &ma).unwrap(), "both directions");
        assert_eq!(z.len(), 128);
        let truncate = |n: u32| {
            let mut out = std::vec![0u8; n as usize];
            secret::run(&Plan { how: How::Truncate, out_len: n }, &z, &[], &mut out);
            hex(&out)
        };
        let l = line(run, "agree-dh");
        assert_eq!(truncate(128), field(l, "raw"));
        assert_eq!(field(l, "raw-len"), "128");
        let _ = ka;
        // derive-dh: HASH with SHA256 over Z, TRUNCATE to 16 bytes.
        let l = line(run, "derive-dh");
        let mut out = [0u8; 32];
        secret::run(&Plan { how: How::Hash(HashAlg::Sha256), out_len: 32 }, &z, &[], &mut out);
        let outs: Vec<&str> = l.split(' ').filter_map(|w| w.strip_prefix("out=")).collect();
        assert_eq!(hex(&out), outs[0]);
        assert_eq!(truncate(16), outs[1]);
        // A key agrees with itself (r1 `keyops-dh agree-self=0x0`).
        assert!(dh::agree(&ma, &ma).is_ok());
    }
}

#[test]
fn dh_properties_follow_r1() {
    let (k, m) = import("DH", Blob::DhPrivate, &blob(R1, "fixture-dh"), 0).unwrap();
    props_follow("props-dh", &k, &m);
    let l = r1("props-dh-set");
    for (name, p) in [
        ("KeyLength", Prop::KeyLength),
        ("ChainingMode", Prop::ChainingMode),
        ("IV", Prop::IV),
        ("ECCCurveName", Prop::ECCCurveName),
        ("ParameterSetName", Prop::ParameterSetName),
    ] {
        let r = asym::set_property(&k, p, 4, || 1024, |_| 0x41, || Ok(std::vec![0; 4]));
        assert_eq!(status(r), field(l, name), "props-dh-set {name}");
    }
    // DHParameters on a finalized key: not settable.
    let r = asym::set_property(&k, Prop::DHParameters, 4, || 0, |_| 0, || Ok(std::vec![0; 268]));
    assert_eq!(r, Err(NOT_SUPPORTED));
}

/// The probe's DH parameters: the dsa1024 fixture's p and g.
fn dh_params(run: &'static str) -> Vec<u8> {
    let d = blob(run, "fixture-dsa1024");
    let cb = u32::from_le_bytes(d[4..8].try_into().unwrap()) as usize;
    let mut b = Vec::new();
    b.extend_from_slice(&((12 + 2 * cb) as u32).to_le_bytes());
    b.extend_from_slice(&dh::DHPM.to_le_bytes());
    b.extend_from_slice(&(cb as u32).to_le_bytes());
    b.extend_from_slice(&d[52..52 + 2 * cb]);
    b
}

#[test]
fn dh_parameters_on_pending_keys_follow_r1() {
    let l = r1("gen-dh-params");
    // On the algorithm handle: not settable.
    assert_eq!(sts(handle("DH").setter(Prop::DHParameters).err().unwrap()), field(l, "set-on-alg"));
    let params = dh_params(R1);
    let n = params.len();
    let pending = |bits| asym::generate(&handle("DH"), bits, 0).unwrap();
    let set =
        |k: &Key, b: &[u8]| asym::set_property(k, Prop::DHParameters, b.len() as u32, || 0, |_| 0, || Ok(b.to_vec()));
    // fin-with-alg-params: the parameters set on the handle did not take, a
    // default 1024-bit group was used (params-same=no).
    assert_eq!(status(set(&pending(2048), &params)), field(l, "set-1024-on-2048-key"));
    let k = pending(1024);
    let mut mb = params.clone();
    mb[..4].copy_from_slice(&((n - 1) as u32).to_le_bytes());
    assert_eq!(status(set(&k, &mb)), field(l, "cblength-short"));
    mb[..4].copy_from_slice(&(n as u32).to_le_bytes());
    mb[4..8].copy_from_slice(&0x4d50_4845u32.to_le_bytes());
    assert_eq!(status(set(&k, &mb)), field(l, "bad-magic"));
    mb[4..8].copy_from_slice(&dh::DHPM.to_le_bytes());
    assert_eq!(status(set(&k, &mb[..n - 1])), field(l, "cb-short"));
    let mut long = mb.clone();
    long.extend_from_slice(&[0; 4]);
    assert_eq!(status(set(&k, &long)), field(l, "cb-long"));
    mb[8..12].copy_from_slice(&64u32.to_le_bytes());
    assert_eq!(status(set(&k, &mb)), field(l, "keylength-mismatch"));
    // A key finalized with the parameters answers them back.
    let change = set(&k, &params).unwrap();
    let SetKey::Params(bits, ref pm) = change else { panic!() };
    let k2 = asym::with(k, &change);
    assert_eq!(bits, 1024);
    let mut fill = test_fill();
    let mut rng = Rng::new(&mut fill);
    let m = asym::finalize_with(&k2, Some(pm), &mut rng).unwrap();
    let k2 = Key { stage: Stage::Private, ..k2 };
    assert_eq!(asym::key_property(&k2, &m, Prop::DHParameters, 0), Ok(Answered::Bytes(params.clone())));
    // The fixture keys were made so: their parameters are the probe's.
    let (kf, mf) = import("DH", Blob::DhPrivate, &blob(R1, "fixture-dh"), 0).unwrap();
    assert_eq!(asym::key_property(&kf, &mf, Prop::DHParameters, 0), Ok(Answered::Bytes(params)));
}

#[test]
fn dh_malformed_blobs_follow_r1() {
    let l = r1("dhblob-malformed");
    let (k, m) = import("DH", Blob::DhPrivate, &blob(R1, "fixture-dh"), 0).unwrap();
    let eb = asym::export(&k, &m, Blob::DhPublic).unwrap();
    let eb2 = asym::export(&k, &m, Blob::DhPrivate).unwrap();
    let (pn, vn) = (eb.len(), eb2.len());
    let cbk = u32::from_le_bytes(eb[4..8].try_into().unwrap()) as usize;
    let yo = 8 + 2 * cbk;
    let imp = |b: &[u8], private: bool, flags: u32| {
        status(import("DH", if private { Blob::DhPrivate } else { Blob::DhPublic }, b, flags))
    };
    assert_eq!(imp(&eb[..pn - 1], false, 0), field(l, "cb-minus1"));
    let mut plus = eb.clone();
    plus.push(0);
    assert_eq!(imp(&plus, false, 0), field(l, "cb-plus1"));
    let mut mb = eb.clone();
    mb[..4].copy_from_slice(&dh::DHPV.to_le_bytes());
    assert_eq!(imp(&mb, false, 0), field(l, "private-magic"));
    let mut mb = eb.clone();
    mb[4..8].copy_from_slice(&((cbk - 1) as u32).to_le_bytes());
    assert_eq!(imp(&mb, false, 0), field(l, "cbkey-minus1"));
    let mut mb = eb.clone();
    mb[yo..yo + cbk].fill(0);
    assert_eq!(imp(&mb, false, 0), field(l, "y0"));
    mb[yo + cbk - 1] = 1;
    assert_eq!(imp(&mb, false, 0), field(l, "y1"));
    mb.copy_within(8..8 + cbk, yo);
    assert_eq!(imp(&mb, false, 0), field(l, "y-equals-p"));
    mb[yo + cbk - 1] -= 1;
    assert_eq!(imp(&mb, false, 0), field(l, "y-p-minus-1"));
    assert_eq!(imp(&mb, false, asym::NO_KEY_VALIDATION), field(l, "y-p-minus-1-no-validation"));
    let mut mb = eb.clone();
    mb[8 + cbk..8 + 2 * cbk].fill(0);
    mb[8 + 2 * cbk - 1] = 1;
    assert_eq!(imp(&mb, false, 0), field(l, "g1"));
    let mut mb = eb.clone();
    mb[8 + cbk - 1] ^= 2;
    assert_eq!(imp(&mb, false, 0), field(l, "p-changed"));
    let mut mb = eb2.clone();
    mb[8 + 3 * cbk..].fill(0);
    assert_eq!(imp(&mb, true, 0), field(l, "x0"));
    let mut mb = eb2.clone();
    mb[vn - 1] ^= 1;
    assert_eq!(imp(&mb, true, 0), field(l, "x-changed"));
    assert_eq!(imp(&mb, true, asym::NO_KEY_VALIDATION), field(l, "x-changed-no-validation"));
    assert_eq!(field(l, "private-len"), vn.to_string());
    assert_eq!(field(l, "cbkey"), cbk.to_string());
}

#[test]
fn dh_default_groups_are_rfc_7919_as_r1_shows() {
    for run in [R1, R2] {
        for (bits, p) in [(2048, &ffdhe::FFDHE2048[..]), (3072, &ffdhe::FFDHE3072[..]), (4096, &ffdhe::FFDHE4096[..])] {
            let l = run
                .lines()
                .find(|l| l.starts_with("observe slowgen-dh-default ") && field(l, "bits") == bits.to_string())
                .unwrap();
            let params = unhex(field(l, "params").splitn(3, ':').nth(2).unwrap());
            let cb = bits / 8;
            assert_eq!(&params[12..12 + cb], p, "{bits}");
            let mut g = std::vec![0u8; cb];
            g[cb - 1] = 2;
            assert_eq!(&params[12 + cb..], &g[..], "{bits}");
            // A key finalized without parameters: this group.
            let mut fill = test_fill();
            let mut rng = Rng::new(&mut fill);
            let k = asym::generate(&handle("DH"), bits as u32, 0).unwrap();
            let m = asym::finalize(&k, &mut rng).unwrap();
            assert_eq!(dh::parameters(&m).unwrap(), params, "{bits}");
            if run == R2 {
                assert_eq!(field(l, "publen"), (8 + 3 * cb).to_string());
            }
        }
    }
}

#[test]
fn dh_generates_fresh_groups_below_2048_bits() {
    let mut fill = test_fill();
    let mut rng = Rng::new(&mut fill);
    let k = asym::generate(&handle("DH"), 512, 0).unwrap();
    let ma = asym::finalize(&k, &mut rng).unwrap();
    let p = dh::parts(&ma).unwrap();
    assert_eq!(f::bit_len(p.p), 512);
    assert!(f::bpsw(&f::int(p.p, 512)));
    // Another key on the same group agrees with it.
    let params = dh::parameters(&ma).unwrap();
    let mb = dh::generate(512, Some(&params), &mut rng).unwrap();
    assert!(dh::same_group(&ma, &mb));
    assert_eq!(dh::agree(&ma, &mb).unwrap(), dh::agree(&mb, &ma).unwrap());
    // ...and a key of another group does not share it (r1 `dh-groups`).
    let mc = asym::finalize(&k, &mut rng).unwrap();
    assert!(!dh::same_group(&ma, &mc));
    // The group itself is FIPS 186-2 domain parameters (q of 160 bits).
    let d = f::generate(512, &mut rng).unwrap();
    assert!(f::validate(Method::Fips186_2, &d.p, &d.q, &d.seed, d.counter, true, &mut |n| f::bpsw(n)));
    assert!(f::g_valid(&d.p, &d.q, &d.g));
}

// ------------------------------------------------------------ DSA

const DSA_TYPES: [(&str, Blob); 9] = [
    ("DSAPUBLICBLOB", Blob::DsaPublic),
    ("DSAPRIVATEBLOB", Blob::DsaPrivate),
    ("CAPIDSAPUBLICBLOB", Blob::CapiDsaPublic),
    ("CAPIDSAPRIVATEBLOB", Blob::CapiDsaPrivate),
    ("V2CAPIDSAPUBLICBLOB", Blob::V2CapiDsaPublic),
    ("V2CAPIDSAPRIVATEBLOB", Blob::V2CapiDsaPrivate),
    ("PUBLICBLOB", Blob::Public),
    ("PRIVATEBLOB", Blob::Private),
    ("RSAPUBLICBLOB", Blob::RsaPublic),
];

#[test]
fn dsa_fixtures_import_and_export_every_form_as_windows() {
    for run in [R1, R2] {
        for (tag, bits) in [("dsa1024", 1024), ("dsa2048", 2048)] {
            let fx = blob(run, &std::format!("fixture-{tag}"));
            let (k, m) = import("DSA", Blob::DsaPrivate, &fx, 0).unwrap();
            assert_eq!((k.bits, k.stage), (bits, Stage::Private));
            assert_eq!(asym::export(&k, &m, Blob::DsaPrivate).unwrap(), fx);
            exports_follow(run, "dsablob", tag, "DSA", &k, &m, &DSA_TYPES);
            let l = line(run, &std::format!("dsablob-{tag}-params"));
            assert_eq!(show(&k, &m, Prop::DSAParameters), field(l, "DSAParameters"));
        }
        // gen-dsa576's public blob and slowgen-dsa3072's private one.
        let b = blob(run, "gen-dsa576");
        let (k, m) = import("DSA", Blob::DsaPublic, &b, 0).unwrap();
        assert_eq!((k.bits, asym::export(&k, &m, Blob::DsaPublic).unwrap()), (576, b));
        let b = blob(run, "slowgen-dsa3072");
        let (k, m) = import("DSA", Blob::DsaPrivate, &b, 0).unwrap();
        assert_eq!((k.bits, asym::export(&k, &m, Blob::DsaPrivate).unwrap()), (3072, b));
    }
}

#[test]
fn windows_dsa_parameters_pass_fips_186_validation() {
    let mut fill = test_fill();
    let mut rng = Rng::new(&mut fill);
    for (run, full) in [(R1, true), (R2, false)] {
        for key in ["fixture-dsa1024", "gen-dsa576", "fixture-dsa2048", "slowgen-dsa3072"] {
            let b = blob(run, key);
            let p = dsa::parts(&b).unwrap();
            // The full §A.1.1.3 (every earlier candidate composite) on r1's
            // smaller counters; the candidate at Count on r2's.
            let full = full && p.counter < 600;
            let mut prime = |n: &crypto_bigint::BoxedUint| f::probably_prime(&mut rng, n, 1) && f::bpsw(n);
            assert!(f::validate(p.method(), p.p, p.q, p.seed, p.counter, full, &mut prime), "{key}");
            assert!(f::g_valid(p.p, p.q, p.g), "{key}");
            if p.v2 {
                // V2's g is FIPS 186-3 §A.2.3's with index 1.
                assert_eq!(f::g_canonical(f::Hash::Sha256, p.p, p.q, p.seed, 1).unwrap(), p.g, "{key}");
            }
            // A changed seed or counter no longer validates.
            let mut seed = p.seed.to_vec();
            seed[0] ^= 1;
            assert!(!f::validate(p.method(), p.p, p.q, &seed, p.counter, false, &mut |n| f::bpsw(n)), "{key}");
            assert!(!f::validate(p.method(), p.p, p.q, p.seed, p.counter ^ 1, false, &mut |n| f::bpsw(n)), "{key}");
        }
    }
}

#[test]
fn dsa_signatures_of_windows_verify_and_minwine_signs() {
    let mut fill = test_fill();
    let mut rng = Rng::new(&mut fill);
    for run in [R1, R2] {
        for (tag, n) in [("dsa1024", 20), ("dsa2048", 32)] {
            let (k, m) = import("DSA", Blob::DsaPrivate, &blob(run, &std::format!("fixture-{tag}")), 0).unwrap();
            let l = line(run, &std::format!("dsasign-{tag}-sign"));
            let mut sig = unhex(field(l, "sig"));
            let h = pattern(n);
            assert_eq!(sts(dsa::verify(&m, &h, &sig).err().unwrap_or(0)), field(l, "verify"), "{tag}");
            assert_eq!(field(l, "res"), (2 * n).to_string());
            let last = sig.len() - 1;
            sig[last] ^= 1;
            assert_eq!(sts(dsa::verify(&m, &h, &sig).err().unwrap()), field(l, "s-changed"), "{tag}");
            sig[last] ^= 1;
            assert_eq!(sts(dsa::verify(&m, &h, &sig[..last]).err().unwrap()), field(l, "short"), "{tag}");
            // minwine's signatures verify; the nonce is random.
            let a = dsa::sign(&m, &h, &mut rng).unwrap();
            let b = dsa::sign(&m, &h, &mut rng).unwrap();
            assert_eq!(a.len(), 2 * n);
            assert_ne!(a, b);
            assert_eq!(dsa::verify(&m, &h, &a), Ok(()));
            // The public key alone verifies them.
            let public = asym::export(&k, &m, Blob::DsaPublic).unwrap();
            let (_, mp) = import("DSA", Blob::DsaPublic, &public, 0).unwrap();
            assert_eq!(dsa::verify(&mp, &h, &a), Ok(()));
            assert_eq!(dsa::verify(&mp, &h, &sig), Ok(()));
            // Signature lengths: exactly q's (`dsasign-*-lengths`).
            let ll = line(run, &std::format!("dsasign-{tag}-lengths"));
            for w in ll.split(' ').skip(2) {
                let (len, want) = w.split_once('=').unwrap();
                let ok = dsa::input_ok(&m, len.parse().unwrap());
                assert_eq!(ok, want.starts_with("0x0:"), "{tag} {len}");
            }
        }
    }
}

#[test]
fn dsa_properties_follow_r1() {
    for tag in ["dsa1024", "dsa2048"] {
        let (k, m) = import("DSA", Blob::DsaPrivate, &blob(R1, &std::format!("fixture-{tag}")), 0).unwrap();
        props_follow(&std::format!("props-{tag}"), &k, &m);
        let l = r1(&std::format!("props-{tag}-set"));
        for (name, p) in [
            ("KeyLength", Prop::KeyLength),
            ("ChainingMode", Prop::ChainingMode),
            ("IV", Prop::IV),
            ("ECCCurveName", Prop::ECCCurveName),
            ("ParameterSetName", Prop::ParameterSetName),
        ] {
            let r = asym::set_property(&k, p, 4, || 1024, |_| 0x41, || Ok(std::vec![0; 4]));
            assert_eq!(status(r), field(l, name), "props-{tag}-set {name}");
        }
    }
    // DSAParameters is not gettable on a key (r1 `gen-dsa-from-params
    // get-params=0xc00000bb`).
    let (k, m) = import("DSA", Blob::DsaPrivate, &blob(R1, "fixture-dsa1024"), 0).unwrap();
    assert_eq!(
        show(&k, &m, Prop::DSAParameters),
        std::format!("st:{}", field(r1("gen-dsa-from-params"), "get-params"))
    );
}

#[test]
fn dsa_malformed_blobs_follow_r1() {
    let (k, m) = import("DSA", Blob::DsaPrivate, &blob(R1, "fixture-dsa1024"), 0).unwrap();
    let eb = asym::export(&k, &m, Blob::DsaPublic).unwrap();
    let eb2 = asym::export(&k, &m, Blob::DsaPrivate).unwrap();
    let (pn, vn) = (eb.len(), eb2.len());
    let cbk = u32::from_le_bytes(eb[4..8].try_into().unwrap()) as usize;
    let imp = |b: &[u8], private: bool, flags: u32| {
        status(import("DSA", if private { Blob::DsaPrivate } else { Blob::DsaPublic }, b, flags))
    };
    let l = r1("dsablob-malformed-v1");
    assert_eq!(imp(&eb[..pn - 1], false, 0), field(l, "cb-minus1"));
    let mut mb = eb.clone();
    mb[8] ^= 1;
    assert_eq!(imp(&mb, false, 0), field(l, "count-changed"));
    let mut mb = eb.clone();
    mb[12] ^= 1;
    assert_eq!(imp(&mb, false, 0), field(l, "seed-changed"));
    let mut mb = eb.clone();
    mb[8..32].fill(0xFF);
    assert_eq!(imp(&mb, false, 0), field(l, "count-seed-ff"));
    let mut mb = eb.clone();
    mb[32 + 19] ^= 2;
    assert_eq!(imp(&mb, false, 0), field(l, "q-changed"));
    assert_eq!(imp(&mb, false, asym::NO_KEY_VALIDATION), field(l, "q-changed-no-validation"));
    let mut mb = eb.clone();
    mb[52 + cbk..52 + 2 * cbk].fill(0);
    mb[52 + 2 * cbk - 1] = 1;
    assert_eq!(imp(&mb, false, 0), field(l, "g1"));
    let mut mb = eb.clone();
    mb[52 + 3 * cbk - 1] ^= 1;
    assert_eq!(imp(&mb, false, 0), field(l, "y-changed"));
    let mut mb = eb2.clone();
    mb[vn - 20..].fill(0);
    assert_eq!(imp(&mb, true, 0), field(l, "x0"));
    let mut mb = eb2.clone();
    mb[vn - 20..].copy_from_slice(&eb[32..52]);
    assert_eq!(imp(&mb, true, 0), field(l, "x-equals-q"));
    let mut mb = eb2.clone();
    mb[vn - 1] ^= 1;
    assert_eq!(imp(&mb, true, 0), field(l, "x-changed"));
    let mut mb = eb.clone();
    mb[..4].copy_from_slice(&dsa::DPB2.to_le_bytes());
    assert_eq!(imp(&mb, false, 0), field(l, "v2-magic"));

    let (k, m) = import("DSA", Blob::DsaPrivate, &blob(R1, "fixture-dsa2048"), 0).unwrap();
    let eb = asym::export(&k, &m, Blob::DsaPublic).unwrap();
    let l = r1("dsablob-malformed-v2");
    let w = |o: usize| u32::from_le_bytes(eb[o..o + 4].try_into().unwrap()).to_string();
    assert_eq!(
        (w(8), w(12), w(16), w(20)),
        (
            field(l, "hash").to_string(),
            field(l, "version").to_string(),
            field(l, "cbseed").to_string(),
            field(l, "cbgroup").to_string()
        )
    );
    for (t, off, val) in [
        ("hash0", 8, 0u32),
        ("hash2", 8, 2),
        ("hash3", 8, 3),
        ("version0", 12, 0),
        ("version2", 12, 2),
        ("cbseed20", 16, 20),
        ("cbgroup20", 20, 20),
        ("cbgroup33", 20, 33),
    ] {
        let mut mb = eb.clone();
        mb[off..off + 4].copy_from_slice(&val.to_le_bytes());
        assert_eq!(imp(&mb, false, 0), field(l, t), "{t}");
    }
    let mut mb = eb.clone();
    mb[28] ^= 1;
    assert_eq!(imp(&mb, false, 0), field(l, "seed-changed"));
    let mut mb = eb.clone();
    mb[..4].copy_from_slice(&dsa::DSPB.to_le_bytes());
    assert_eq!(imp(&mb, false, 0), field(l, "v1-magic"));
}

/// The CryptoAPI's short RSA keys work once they are made (D1309).
#[test]
fn capi_rsa_keys_from_384_bits() {
    use asym::rsa::{self, Scheme};
    let mut fill = test_fill();
    let mut rng = Rng::new(&mut fill);
    let s = handle("RSA");
    for bits in [384, 392, 504, 512] {
        let k = asym::generate_capi_rsa(&s, bits).unwrap();
        let m = asym::finalize(&k, &mut rng).unwrap();
        let k = Key { stage: Stage::Private, ..k };
        let blob = asym::export(&k, &m, Blob::CapiPrivate).unwrap();
        assert_eq!(blob.len(), crate::capi::blob::private_len(bits as usize));
        let (k2, m2) = import("RSA", Blob::CapiPrivate, &blob, 0).unwrap();
        assert_eq!((k2.bits, &m2), (bits, &m));
        let (hash, scheme) = (pattern(20), Scheme::Pkcs1(Some(asym::Hash::Plain(crate::hash::HashAlg::Sha1))));
        let sig = rsa::sign(&m2, scheme, &hash, &mut rng).unwrap();
        assert_eq!(sig.len(), bits as usize / 8);
        assert_eq!(rsa::verify(&m, scheme, &hash, &sig), Ok(()));
    }
    for bits in [0, 256, 376, 385, 16392] {
        assert_eq!(asym::generate_capi_rsa(&s, bits), Err(INVALID_PARAMETER), "{bits}");
    }
    assert_eq!(asym::generate(&s, 384, 0), Err(INVALID_PARAMETER));
    assert_eq!(asym::generate_capi_rsa(&handle("DSA"), 512), Err(INVALID_PARAMETER));
}

#[test]
fn dsa_generation_and_parameters_round_trip() {
    let mut fill = test_fill();
    let mut rng = Rng::new(&mut fill);
    // A 576-bit key from fresh FIPS 186-2 parameters (r1 `gen-dsa576`).
    let k = asym::generate(&handle("DSA"), 576, 0).unwrap();
    let m = asym::finalize(&k, &mut rng).unwrap();
    let k = Key { stage: Stage::Private, ..k };
    let (k2, m2) = import("DSA", Blob::DsaPrivate, &asym::export(&k, &m, Blob::DsaPrivate).unwrap(), 0).unwrap();
    assert_eq!(k2.bits, 576);
    let h = pattern(20);
    let sig = dsa::sign(&m2, &h, &mut rng).unwrap();
    assert_eq!(dsa::verify(&m, &h, &sig), Ok(()));
    let p = dsa::parts(&m).unwrap();
    assert_eq!((p.v2, p.group(), p.seed.len()), (false, 20, 20));
    // DSAParameters of the fixture on a pending 1024-bit key.
    let fx = blob(R1, "fixture-dsa1024");
    let mut params = Vec::new();
    params.extend_from_slice(&((56 + 256) as u32).to_le_bytes());
    params.extend_from_slice(&dsa::DSPM.to_le_bytes());
    params.extend_from_slice(&128u32.to_le_bytes());
    params.extend_from_slice(&fx[8..52 + 256]);
    let pk = asym::generate(&handle("DSA"), 1024, 0).unwrap();
    let change =
        asym::set_property(&pk, Prop::DSAParameters, params.len() as u32, || 0, |_| 0, || Ok(params.clone())).unwrap();
    let SetKey::Params(_, ref pm) = change else { panic!() };
    let m = asym::finalize_with(&asym::with(pk, &change), Some(pm), &mut rng).unwrap();
    assert_eq!(dsa::parts(&m).unwrap().p, &fx[52..52 + 128]);
    assert_eq!(asym::set_property(&pk, Prop::KeyLength, 4, || 1024, |_| 0, || Ok(Vec::new())), Err(INVALID_HANDLE));
}

// ------------------------------------------------------------ RSA's CAPI blobs

#[test]
fn rsa_capi_blobs_follow_r1() {
    for run in [R1, R2] {
        let fx = blob(run, "fixture-rsa1024");
        let (k, m) = import("RSA", Blob::RsaFullPrivate, &fx, 0).unwrap();
        exports_follow(
            run,
            "rsablob",
            "rsa1024",
            "RSA",
            &k,
            &m,
            &[("CAPIPUBLICBLOB", Blob::CapiPublic), ("CAPIPRIVATEBLOB", Blob::CapiPrivate)],
        );
        // The CAPI private blob gives back Windows' key.
        let c = asym::export(&k, &m, Blob::CapiPrivate).unwrap();
        let (k2, m2) = import("RSA", Blob::CapiPrivate, &c, 0).unwrap();
        assert_eq!(asym::export(&k2, &m2, Blob::RsaFullPrivate).unwrap(), fx);
        assert_eq!(asym::short_status(Blob::CapiPublic), capi::NTE_BUFFER_TOO_SMALL);
    }
}

// ------------------------------------------------------------ generation lengths

#[test]
fn ffc_generation_lengths_follow_r1() {
    for (key, name) in [("gen-lengths-DH", "DH"), ("gen-lengths-DSA", "DSA")] {
        let l = r1(key);
        for w in l.split(' ').skip(2) {
            let (len, want) = w.split_once('=').unwrap();
            let got = asym::generate(&handle(name), len.parse().unwrap(), 0).map(|_| 0).unwrap_or_else(|e| e);
            assert_eq!(sts(got), want, "{key} {len}");
        }
    }
}

// ------------------------------------------------------------ CAVP

fn sha(h: f::Hash, msg: &[u8]) -> Vec<u8> {
    use digest::Digest;
    match h {
        f::Hash::Sha1 => sha1::Sha1::digest(msg).to_vec(),
        f::Hash::Sha224 => sha2::Sha224::digest(msg).to_vec(),
        f::Hash::Sha256 => sha2::Sha256::digest(msg).to_vec(),
        f::Hash::Sha384 => sha2::Sha384::digest(msg).to_vec(),
        f::Hash::Sha512 => sha2::Sha512::digest(msg).to_vec(),
    }
}

/// A public-key blob (V1 for a 20-byte q, V2 otherwise; no seed) for the
/// CAVP keys.
fn dsa_public(p: &[u8], q: &[u8], g: &[u8], y: &[u8]) -> Vec<u8> {
    let cb = p.len();
    let pad = |v: &[u8], n: usize| {
        let mut o = std::vec![0u8; n - v.len()];
        o.extend_from_slice(v);
        o
    };
    let mut b = Vec::new();
    if q.len() == 20 {
        b.extend_from_slice(&dsa::DSPB.to_le_bytes());
        b.extend_from_slice(&(cb as u32).to_le_bytes());
        b.extend_from_slice(&[0xFF; 24]);
    } else {
        b.extend_from_slice(&dsa::DPB2.to_le_bytes());
        for v in [cb as u32, dsa::HASH_SHA256, dsa::FIPS186_3, q.len() as u32, q.len() as u32] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&[0xFF; 4]);
        b.extend_from_slice(&std::vec![0xFF; q.len()]);
    }
    b.extend_from_slice(q);
    b.extend_from_slice(p);
    b.extend_from_slice(&pad(g, cb));
    b.extend_from_slice(&pad(y, cb));
    b
}

#[test]
fn cavp_186_2_pqgver_and_sigver() {
    for &(p, q, g, seed, c, _h, pass) in v::PQGVER_186_2 {
        let (p, q, g, seed) = (unhex(p), unhex(q), unhex(g), unhex(seed));
        let ok = f::validate(Method::Fips186_2, &p, &q, &seed, c, false, &mut |n| f::bpsw(n)) && f::g_valid(&p, &q, &g);
        assert_eq!(ok, pass, "PQGVer c={c}");
    }
    for &(p, q, g, msg, y, r, s, pass) in v::SIGVER_186_2 {
        let m = dsa_public(&unhex(p), &unhex(q), &unhex(g), &unhex(y));
        let sig = [unhex(r), unhex(s)].map(|v| [std::vec![0u8; 20 - v.len()], v].concat()).concat();
        let got = dsa::verify(&m, &sha(f::Hash::Sha1, &unhex(msg)), &sig);
        assert_eq!(got.is_ok(), pass, "SigVer {r}");
    }
}

#[test]
fn cavp_186_3_pqgver() {
    for &(h, p, q, seed, c, pass) in v::PQGVER_186_3_A113 {
        let (p, q, seed) = (unhex(p), unhex(q), unhex(seed));
        let ok = f::validate(Method::Fips186_3(h), &p, &q, &seed, c, false, &mut |n| f::bpsw(n));
        assert_eq!(ok, pass, "A.1.1.3 {h:?} c={c}");
    }
    for &(p, q, g, pass) in v::PQGVER_186_3_A22 {
        assert_eq!(f::g_valid(&unhex(p), &unhex(q), &unhex(g)), pass, "A.2.2 {g}");
    }
    for &(h, p, q, seed, index, g, pass) in v::PQGVER_186_3_A24 {
        let (p, q, g) = (unhex(p), unhex(q), unhex(g));
        let ok = f::g_valid(&p, &q, &g) && f::g_canonical(h, &p, &q, &unhex(seed), index).as_deref() == Some(&g[..]);
        assert_eq!(ok, pass, "A.2.4 {h:?} {index}");
    }
}

#[test]
fn cavp_186_3_sigver() {
    let mut tested = 0;
    for &(h, (p, q, g, msg, y, r, s, pass)) in v::SIGVER_186_3 {
        let (q, n) = (unhex(q), unhex(q).len());
        let hash = sha(h, &unhex(msg));
        // FIPS 186-3 §4.6: z is the leftmost min(N, outlen) bits; Windows
        // takes exactly N bits, so hashes shorter than q are not usable.
        if hash.len() < n {
            continue;
        }
        let m = dsa_public(&unhex(p), &q, &unhex(g), &unhex(y));
        let sig = [unhex(r), unhex(s)].map(|v| [std::vec![0u8; n - v.len()], v].concat()).concat();
        let got = dsa::verify(&m, &hash[..n], &sig);
        assert_eq!(got.is_ok(), pass, "SigVer {h:?} {r}");
        tested += 1;
    }
    assert!(tested > 200, "{tested}");
}

#[test]
fn dsa_above_1024_bits_generates_fips_186_3_parameters_as_windows() {
    let mut fill = test_fill();
    let mut rng = Rng::new(&mut fill);
    let k = asym::generate(&handle("DSA"), 2048, 0).unwrap();
    let m = asym::finalize(&k, &mut rng).unwrap();
    let p = dsa::parts(&m).unwrap();
    // r1 `dsablob-malformed-v2 hash=1 version=1 cbseed=32 cbgroup=32`.
    assert_eq!((p.v2, p.hash, p.version, p.seed.len(), p.group()), (true, 1, 1, 32, 32));
    assert!(f::validate(p.method(), p.p, p.q, p.seed, p.counter, false, &mut |n| f::bpsw(n)));
    assert_eq!(f::g_canonical(f::Hash::Sha256, p.p, p.q, p.seed, 1).unwrap(), p.g);
    let h = pattern(32);
    let sig = dsa::sign(&m, &h, &mut rng).unwrap();
    assert_eq!(dsa::verify(&m, &h, &sig), Ok(()));
    // Its blob imports with validation.
    let k = Key { stage: Stage::Private, ..k };
    assert!(import("DSA", Blob::DsaPrivate, &asym::export(&k, &m, Blob::DsaPrivate).unwrap(), 0).is_ok());
    // A DH group above 1024 bits that is no RFC 7919 group: FIPS 186-3.
    let k = asym::generate(&handle("DH"), 1536, 0).unwrap();
    let m = asym::finalize(&k, &mut rng).unwrap();
    assert_eq!(f::bit_len(dh::parts(&m).unwrap().p), 1536);
}
