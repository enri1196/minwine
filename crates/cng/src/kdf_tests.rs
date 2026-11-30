//! Host tests of Task 36's key derivation (D583 items 2 and 3, D585, D592,
//! D593): published vectors for every construction (`crate::vectors`,
//! copied from the documents: RFC 6070, RFC 7914, RFC 5869, NIST CAVP
//! KBKDF counter mode and SP 800-135 TLS, NIST ACVP's one-step KDA), the
//! `kbkdf` and `hkdf` crates as cross-checks (D580 item 2, D586 item 2),
//! and a replay of native run r4's key derivation, multi-hash and KDF key
//! families through `cng::kdf`'s and `cng::hash`'s rules: every status,
//! `*pcbResult` and value r4 printed for an input these tests rebuild, read
//! from the filed stdout itself (no expected value is typed here).

use std::collections::BTreeMap;
use std::format;
use std::string::{String, ToString};
use std::vec;
use std::vec::Vec;

use crate::hash::{self as ch, HashAlg, Kind, Xof};
use crate::hash_tests::{fnv, hex, tohex};
use crate::kdf::{self as ck, Hkdf, Kdf, List, Param, Prf, SetKey, buffer as bt};
use crate::open::flags;
use crate::prop::{Answer, Prop};
use crate::pseudo;
use crate::state::State;
use crate::status::*;
use crate::tables;
use crate::vectors as v;

/// Native run r4 of `m9_bcrypt_hash_probe` (D592).
const R4: &str = include_str!(
    "../../../docs/m9-evidence/task36-bcrypt-hash-r4-windows/m9_bcrypt_hash_probe/m9_bcrypt_hash_probe-stdout.txt"
);

// ------------------------------------------------------------ r4's lines

/// r4's lines by key, each key's occurrences in order (a key such as
/// `kdfkey-prop-AlgorithmName` recurs); [`Lines::next`] takes them in turn.
struct Lines {
    by_key: BTreeMap<&'static str, Vec<Vec<(&'static str, &'static str)>>>,
    taken: BTreeMap<String, usize>,
    checked: usize,
}

impl Lines {
    fn new() -> Lines {
        let mut by_key: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for line in R4.lines() {
            let line = line.trim_end_matches('\r');
            let Some(rest) = line.strip_prefix("observe ") else { continue };
            let mut it = rest.split(' ');
            let key = it.next().unwrap();
            let fields = it.filter(|f| !f.is_empty()).map(|f| f.split_once('=').unwrap_or((f, ""))).collect();
            by_key.entry(key).or_default().push(fields);
        }
        Lines { by_key, taken: BTreeMap::new(), checked: 0 }
    }

    /// The next occurrence of line `key`.
    fn next(&mut self, key: &str) -> Vec<(&'static str, &'static str)> {
        let all = self.by_key.get(key).unwrap_or_else(|| panic!("r4 has no line {key}"));
        let i = self.taken.entry(key.to_string()).or_insert(0);
        let f = all.get(*i).unwrap_or_else(|| panic!("r4 has no further line {key}")).clone();
        *i += 1;
        f
    }

    /// Check field `k` of `fields` (line `key`) is `got`.
    fn eq(&mut self, key: &str, fields: &[(&str, &str)], k: &str, got: &str) {
        let want = fields.iter().find(|f| f.0 == k).unwrap_or_else(|| panic!("{key}: no field {k}")).1;
        assert_eq!(got, want, "{key} {k}");
        self.checked += 1;
    }
}

/// A status as the probe prints it.
fn sx(s: u32) -> String {
    if s == ACCESS_VIOLATION { "exc:0xc0000005".into() } else { format!("{s:#x}") }
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| i as u8).collect()
}

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

// ------------------------------------------------------------ published vectors

fn prf_named(name: &str) -> Prf {
    match name {
        "SHA-1" | "HMAC_SHA1" => Prf::Hmac(HashAlg::Sha1),
        "SHA-256" | "HMAC_SHA256" => Prf::Hmac(HashAlg::Sha256),
        "HMAC_SHA384" => Prf::Hmac(HashAlg::Sha384),
        "HMAC_SHA512" => Prf::Hmac(HashAlg::Sha512),
        _ => Prf::Cmac,
    }
}

#[test]
fn pbkdf2_rfc_6070_and_7914() {
    let mut n = 0;
    for &(p, s, c, dk, want) in v::PBKDF2_RFC6070 {
        if c > 100_000 {
            continue; // 16777216 iterations: too slow for a unit test
        }
        let mut out = vec![0u8; dk];
        ck::pbkdf2(Prf::Hmac(HashAlg::Sha1), p.as_bytes(), s.as_bytes(), c, &mut out);
        assert_eq!(tohex(&out), want, "RFC 6070 c={c}");
        n += 1;
    }
    for &(p, s, c, dk, want) in v::PBKDF2_RFC7914 {
        let mut out = vec![0u8; dk];
        ck::pbkdf2(Prf::Hmac(HashAlg::Sha256), p.as_bytes(), s.as_bytes(), c, &mut out);
        assert_eq!(tohex(&out), want, "RFC 7914 c={c}");
        n += 1;
    }
    assert_eq!(n, 5 + 2);
}

#[test]
fn hkdf_rfc_5869_and_the_hkdf_crate() {
    for &(h, ikm, salt, info, l, prk, okm) in v::HKDF_RFC5869 {
        let prf = prf_named(h);
        let mut p = [0u8; 64];
        let n = ck::hkdf_extract(prf, &hex(salt), &hex(ikm), &mut p);
        assert_eq!(tohex(&p[..n]), prk, "RFC 5869 PRK");
        let mut out = vec![0u8; l];
        ck::hkdf_expand(prf, &p[..n], &hex(info), &mut out);
        assert_eq!(tohex(&out), okm, "RFC 5869 OKM");
        // The crate agrees (D586 item 2).
        let mut c = vec![0u8; l];
        match prf {
            Prf::Hmac(HashAlg::Sha1) => {
                hkdf::Hkdf::<sha1::Sha1>::new(Some(&hex(salt)), &hex(ikm)).expand(&hex(info), &mut c)
            }
            _ => hkdf::Hkdf::<sha2::Sha256>::new(Some(&hex(salt)), &hex(ikm)).expand(&hex(info), &mut c),
        }
        .unwrap();
        assert_eq!(c, out);
    }
    assert_eq!(v::HKDF_RFC5869.len(), 7);
}

#[test]
fn sp800_108_cavp_counter_mode_and_the_kbkdf_crate() {
    for &(prf, l, ki, fixed, ko) in v::KBKDF_CTR_CAVP {
        let mut out = vec![0u8; (l / 8) as usize];
        ck::with_mac(prf_named(prf).kind(), &hex(ki), |m| ck::counter_mode(m, &[&hex(fixed)], &mut out));
        assert_eq!(tohex(&out), ko, "CAVP KDFCTR {prf} L={l}");
    }
    assert_eq!(v::KBKDF_CTR_CAVP.len(), 7 * 8);
    // kbkdf's counter mode with L appended (D580 item 2), against
    // sp800_108 for fixed lengths.
    use digest::common::KeySizeUser;
    use kbkdf::{Counter, Kbkdf, Params};
    macro_rules! cross {
        ($($n:literal => $u:ty),*) => {$({
            struct K;
            impl KeySizeUser for K {
                type KeySize = $u;
            }
            macro_rules! one {
                ($d:ty, $h:expr) => {{
                    let key = pattern(32);
                    let params = Params::builder(&key).with_label(b"label").with_context(b"context").build();
                    let want = Counter::<hmac::Hmac<$d>, K>::default().derive(params).unwrap();
                    let mut got = vec![0u8; $n];
                    ck::with_mac(Kind::Hmac($h), &key, |m| ck::sp800_108(m, &[b"label", &[0], b"context"], $n * 8, &mut got));
                    assert_eq!(got.as_slice(), want.as_slice(), "kbkdf {} bytes", $n);
                }};
            }
            one!(sha1::Sha1, HashAlg::Sha1);
            one!(sha2::Sha256, HashAlg::Sha256);
            one!(sha2::Sha384, HashAlg::Sha384);
            one!(sha2::Sha512, HashAlg::Sha512);
        })*};
    }
    use digest::consts::{U16, U20, U32, U48, U64, U100};
    cross!(16 => U16, 20 => U20, 32 => U32, 48 => U48, 64 => U64, 100 => U100);
}

#[test]
fn tls_prfs_cavp_sp800_135() {
    for &(sec, pms, shr, chr, sr, cr, ms, kb) in v::TLS_CAVP {
        let prf = |secret: &[u8], label: &[u8], seed: &[u8], len: usize| {
            let mut out = vec![0u8; len];
            match sec {
                "TLS 1.0/1.1" => ck::tls10_prf(secret, label, seed, &mut out),
                s => {
                    let h = match &s[s.len() - 3..] {
                        "256" => HashAlg::Sha256,
                        "384" => HashAlg::Sha384,
                        _ => HashAlg::Sha512,
                    };
                    ck::with_mac(Kind::Hmac(h), secret, |m| ck::p_hash(m, &[label, seed], &mut out, false));
                }
            }
            out
        };
        let master = prf(&hex(pms), b"master secret", &[hex(chr), hex(shr)].concat(), 48);
        assert_eq!(tohex(&master), ms, "{sec} master secret");
        let block = prf(&master, b"key expansion", &[hex(sr), hex(cr)].concat(), kb.len() / 2);
        assert_eq!(tohex(&block), kb, "{sec} key block");
    }
    assert_eq!(v::TLS_CAVP.len(), 16);
}

#[test]
fn concat_kdf_acvp_one_step() {
    for &(h, z, t, up, ue, vp, ve, l, dkm) in v::KDA_ONESTEP_ACVP {
        let hash = if h == "SHA2-512" { Kind::Plain(HashAlg::Sha512) } else { Kind::Plain(HashAlg::Sha3_512) };
        let (t, u, w) = (hex(t), [hex(up), hex(ue)].concat(), [hex(vp), hex(ve)].concat());
        let lb = l.to_be_bytes();
        let mut out = vec![0u8; (l / 8) as usize];
        ck::with_mac(hash, &[], |m| ck::sp800_56a(m, &hex(z), &[&t, &u, &w, &lb], &mut out));
        assert_eq!(tohex(&out), dkm.to_lowercase(), "ACVP one-step {h}");
    }
    assert_eq!(v::KDA_ONESTEP_ACVP.len(), 10);
}

// ------------------------------------------------------------ the derivation harness

/// One list buffer: its type, its bytes (`None`: a NULL `pvBuffer`) and
/// its `cbBuffer`.
#[derive(Clone, Debug)]
struct B {
    ty: u32,
    data: Option<Vec<u8>>,
    cb: u32,
}

fn b(ty: u32, data: &[u8]) -> B {
    B { ty, data: Some(data.to_vec()), cb: data.len() as u32 }
}

fn bh(name: &str) -> B {
    b(bt::HASH_ALGORITHM, &wide(name))
}

/// A KDF key: its algorithm, secret and HKDF state.
#[derive(Clone)]
struct Key {
    kdf: Kdf,
    secret: Vec<u8>,
    hkdf: Hkdf,
    prk: Vec<u8>,
}

fn key(kdf: Kdf, secret: &[u8]) -> Key {
    Key { kdf, secret: secret.to_vec(), hkdf: Hkdf::default(), prk: Vec::new() }
}

/// What `BCryptKeyDerivation` answered: the status, `*pcbResult` (None:
/// untouched) and the output buffer (`cb` bytes, 0xCC where not written).
struct Outcome {
    st: u32,
    res: Option<u32>,
    out: Vec<u8>,
}

/// `BCryptKeyDerivation` as `bcrypt.dll` runs it, on buffers in host
/// memory: `list` None is a NULL list, `pbuffers_null` a NULL `pBuffers`,
/// `cb` None a NULL output of 32 bytes.
fn derive(k: &Key, list: Option<&[B]>, pbuffers_null: bool, cb: Option<u32>, f: u32) -> Outcome {
    let cb_out = cb.unwrap_or(32);
    let mut o = Outcome { st: SUCCESS, res: None, out: vec![0xCC; cb_out as usize] };
    match ck::derive_args(k.kdf, f, false, cb.is_none(), cb_out, list.is_none()) {
        Ok(true) => o.res = Some(0),
        Ok(false) => {}
        Err(e) => {
            o.st = e;
            return o;
        }
    }
    let bufs = list.unwrap_or(&[]);
    if pbuffers_null && !bufs.is_empty() {
        o.st = ACCESS_VIOLATION;
        return o;
    }
    let addr = |i: usize| ((i as u64) + 1) << 20;
    let mut l = List::default();
    for (i, x) in bufs.iter().enumerate() {
        l.add(x.ty, Param { cb: x.cb, addr: if x.data.is_some() { addr(i) } else { 0 } });
    }
    let data = |p: Param| -> &[u8] { bufs[(p.addr >> 20) as usize - 1].data.as_deref().unwrap() };
    let read = &mut |p: Param, i: usize| {
        let d = data(p);
        u16::from_le_bytes([d.get(2 * i).copied().unwrap_or(0), d.get(2 * i + 1).copied().unwrap_or(0)])
    };
    let int = &mut |p: Param| {
        let d = data(p);
        let mut x = [0u8; 8];
        x[..d.len().min(8)].copy_from_slice(&d[..d.len().min(8)]);
        u64::from_le_bytes(x)
    };
    let plan = match ck::plan(k.kdf, &l, cb_out, f, k.secret.len() as u32, k.hkdf, read, int) {
        Ok(p) => p,
        Err(e) => {
            o.st = e;
            return o;
        }
    };
    let mut params: [&[u8]; 5] = [&[]; 5];
    for (slot, p) in params.iter_mut().zip(plan.reads.iter()) {
        if let Some(p) = p {
            if p.faults() {
                o.st = ACCESS_VIOLATION;
                return o;
            }
            if p.cb != 0 {
                *slot = &data(*p)[..p.cb as usize];
            }
        }
    }
    let key = if k.kdf == Kdf::Hkdf && !k.hkdf.prk_is_secret { &k.prk } else { &k.secret };
    ck::run(&plan, key, params, &mut o.out[..plan.out_len as usize]);
    o.res = Some(plan.out_len);
    o
}

/// Check a `derive` line of the probe (`cb`, `st`, `res`, `v` or `fnv`).
fn check_derive(r: &mut Lines, key: &str, o: &Outcome) {
    let f = r.next(key);
    r.eq(key, &f, "st", &sx(o.st));
    r.eq(key, &f, "res", &o.res.map_or("untouched".into(), |n| n.to_string()));
    if o.st == SUCCESS {
        if o.out.len() <= 128 {
            r.eq(key, &f, "v", &tohex(&o.out));
        } else {
            r.eq(key, &f, "fnv", &format!("{:#x}", fnv(&o.out)));
        }
    }
}

/// `BCryptSetProperty` on a KDF key as `bcrypt.dll` runs it (`input` None:
/// NULL).
fn set(k: &mut Key, prop: Prop, input: Option<&[u8]>, cb: u32) -> u32 {
    let d = input.unwrap_or(&[]);
    let read =
        |i: usize| u16::from_le_bytes([d.get(2 * i).copied().unwrap_or(0), d.get(2 * i + 1).copied().unwrap_or(0)]);
    match ck::key_set(prop, 0, input.is_none(), cb, k.hkdf, read) {
        Err(e) => e,
        Ok(SetKey::Hash(p)) => {
            k.hkdf.prf = Some(p);
            SUCCESS
        }
        Ok(SetKey::Prk) => {
            k.hkdf.finalized = true;
            k.hkdf.prk_is_secret = true;
            SUCCESS
        }
        Ok(SetKey::Salt) => {
            let mut prk = [0u8; 64];
            let n = ck::hkdf_extract(k.hkdf.prf.unwrap(), &d[..cb as usize], &k.secret, &mut prk);
            k.prk = prk[..n].to_vec();
            k.hkdf.finalized = true;
            SUCCESS
        }
    }
}

// The probe's fixed inputs (m9_bcrypt_hash_probe.c's list_* functions and
// constants; inputs, not expected values).
fn list_108() -> Vec<B> {
    vec![b(bt::LABEL, b"label"), b(bt::CONTEXT, b"context"), bh("SHA256")]
}
fn list_56a() -> Vec<B> {
    vec![b(bt::ALGORITHMID, b"algid"), b(bt::PARTYUINFO, b"Alice"), b(bt::PARTYVINFO, b"Bob"), bh("SHA256")]
}
fn it8(n: u64) -> B {
    b(bt::ITERATION_COUNT, &n.to_le_bytes())
}
fn list_pbkdf2() -> Vec<B> {
    vec![bh("SHA1"), b(bt::SALT, b"salt"), it8(2)]
}
fn list_capi() -> Vec<B> {
    vec![bh("SHA1")]
}
fn tls_seed() -> Vec<u8> {
    vec![0xcd; 64]
}
fn list_tls11() -> Vec<B> {
    vec![b(bt::TLS_PRF_LABEL, b"PRF Testvector"), b(bt::TLS_PRF_SEED, &tls_seed())]
}
fn list_tls12() -> Vec<B> {
    vec![b(bt::TLS_PRF_LABEL, b"test label"), b(bt::TLS_PRF_SEED, &tls_seed()), bh("SHA256")]
}
const T12_SECRET: &str = "9bbe436ba940f017b17652849a71db35";
const T12_SEED: &str = "a0ba9f936cda311827a6f796ffd5198c";

/// The probe's `kdf_negative` on key `k` whose valid list `fill` builds.
fn negative(r: &mut Lines, name: &str, k: &Key, fill: fn() -> Vec<B>) {
    let has_hash = fill().iter().any(|x| x.ty == bt::HASH_ALGORITHM);
    if has_hash {
        for hn in [
            "NOPE", "sha256", "AES", "HMAC", "SHA256 ", "", "MD5", "MD4", "MD2", "AES-CMAC", "SHA1", "SHA384", "SHA512",
        ] {
            let list: Vec<B> =
                fill().into_iter().map(|x| if x.ty == bt::HASH_ALGORITHM { bh(hn) } else { x }).collect();
            let o = derive(k, Some(&list), false, Some(32), 0);
            let shown = if hn.is_empty() { "(empty)".to_string() } else { hn.replace(' ', "\\u0020") };
            let key = format!("kdf-hashname-{name}-{shown}");
            let f = r.next(&key);
            r.eq(&key, &f, "st", &sx(o.st));
            if o.st == SUCCESS {
                r.eq(&key, &f, "v", &tohex(&o.out));
            }
        }
        // The probe's padded "SHA256": 16 units, zeros after the name.
        let mut padded = wide("SHA256");
        padded.resize(32, 0);
        for (d, dn) in [(-2, "minus2"), (-1, "minus1"), (2, "plus2"), (1, "plus1")] {
            let list: Vec<B> = fill()
                .into_iter()
                .map(|x| {
                    if x.ty == bt::HASH_ALGORITHM {
                        B { ty: x.ty, data: Some(padded.clone()), cb: (14 + d) as u32 }
                    } else {
                        x
                    }
                })
                .collect();
            check_derive(r, &format!("kdf-hashsize-{name}-{dn}"), &derive(k, Some(&list), false, Some(32), 0));
        }
    }
    let k_ = |s: &str| format!("kdf-list-{name}-{s}");
    check_derive(r, &k_("valid"), &derive(k, Some(&fill()), false, Some(32), 0));
    check_derive(r, &k_("null"), &derive(k, None, false, Some(32), 0));
    check_derive(r, &k_("empty"), &derive(k, Some(&[]), false, Some(32), 0));
    check_derive(r, &k_("version1"), &derive(k, Some(&fill()), false, Some(32), 0));
    check_derive(r, &k_("pbuffers-null"), &derive(k, Some(&fill()), true, Some(32), 0));
    for (extra, tag) in [
        (b(0x15, b"x"), "unknown-type15"),
        (b(0xFF, b"x"), "unknown-typeff"),
        (b(bt::SALT, b"salt"), "extra-salt"),
        (b(bt::LABEL, b"label"), "extra-label"),
        (b(bt::HKDF_INFO, b"info"), "extra-hkdf-info"),
        (b(bt::KEYBITLENGTH, &[0, 1, 0, 0]), "extra-keybitlength"),
    ] {
        let mut l = fill();
        l.push(extra);
        check_derive(r, &k_(tag), &derive(k, Some(&l), false, Some(32), 0));
    }
    let mut l = fill();
    l.last_mut().unwrap().data = None;
    check_derive(r, &k_("last-pv-null"), &derive(k, Some(&l), false, Some(32), 0));
    let mut l = fill();
    let last = l.last_mut().unwrap();
    last.cb = 0;
    last.data = Some(Vec::new());
    check_derive(r, &k_("last-cb0"), &derive(k, Some(&l), false, Some(32), 0));
    let saved = fill();
    for drop in 0..saved.len() {
        let l: Vec<B> = saved.iter().enumerate().filter(|(i, _)| *i != drop).map(|(_, x)| x.clone()).collect();
        check_derive(r, &format!("kdf-drop-{name}-{}", saved[drop].ty), &derive(k, Some(&l), false, Some(32), 0));
    }
    let rev: Vec<B> = saved.iter().rev().cloned().collect();
    check_derive(r, &format!("kdf-order-{name}-reversed"), &derive(k, Some(&rev), false, Some(32), 0));
    let dbl: Vec<B> = saved.iter().flat_map(|x| [x.clone(), x.clone()]).collect();
    check_derive(r, &format!("kdf-order-{name}-doubled"), &derive(k, Some(&dbl), false, Some(32), 0));
    let k_ = |s: &str| format!("kdf-out-{name}-{s}");
    check_derive(r, &k_("cb0"), &derive(k, Some(&saved), false, Some(0), 0));
    check_derive(r, &k_("null32"), &derive(k, Some(&saved), false, None, 0));
    for cb in [1, 1000, 8192] {
        check_derive(r, &k_(&format!("cb{cb}")), &derive(k, Some(&saved), false, Some(cb), 0));
    }
    let key = k_("pcb-null");
    let f = r.next(&key);
    let st = ck::derive_args(k.kdf, 0, true, false, 32, false).err().unwrap_or(SUCCESS);
    r.eq(&key, &f, "st", &sx(st));
    for (fl, tag) in [(1, "1"), (ck::CAPI_AES_FLAG, "capi-aes"), (0x8000_0000, "80000000")] {
        check_derive(r, &format!("kdf-flags-{name}-{tag}"), &derive(k, Some(&saved), false, Some(32), fl));
    }
}

/// The probe's family `kdf` (BCryptKeyDerivation over every KDF).
#[test]
fn r4_kdf_family() {
    let mut r = Lines::new();
    // SP800_108_CTR_HMAC.
    let k = key(Kdf::Sp800108, &pattern(32));
    for h in ["SHA1", "SHA256", "SHA384", "SHA512"] {
        for len in [16, 20, 32, 42, 64, 100] {
            let l = vec![b(bt::LABEL, b"label"), b(bt::CONTEXT, b"context"), bh(h)];
            check_derive(&mut r, &format!("kdf-sp800-108-{h}-{len}"), &derive(&k, Some(&l), false, Some(len), 0));
        }
    }
    check_derive(&mut r, "kdf-sp800-108-ref64", &derive(&k, Some(&list_108()), false, Some(64), 0));
    let generic13 = b"label\0context".to_vec();
    let cases: Vec<(&str, Vec<B>)> = vec![
        ("generic", vec![b(bt::GENERIC_PARAMETER, &generic13), bh("SHA256")]),
        ("generic-no-nul", vec![b(bt::GENERIC_PARAMETER, b"labelcontext"), bh("SHA256")]),
        ("generic-and-parts", [list_108(), vec![b(bt::GENERIC_PARAMETER, &generic13)]].concat()),
        ("keybitlength4", [list_108(), vec![b(bt::KEYBITLENGTH, &256u32.to_le_bytes())]].concat()),
        ("keybitlength8", [list_108(), vec![b(bt::KEYBITLENGTH, &256u64.to_le_bytes())]].concat()),
        ("label-twice", vec![b(bt::LABEL, b"label"), b(bt::LABEL, b"label"), b(bt::CONTEXT, b"context"), bh("SHA256")]),
    ];
    for (tag, l) in &cases {
        check_derive(&mut r, &format!("kdf-sp800-108-{tag}"), &derive(&k, Some(l), false, Some(64), 0));
    }
    let l = vec![b(bt::LABEL, b""), b(bt::CONTEXT, b""), bh("SHA256")];
    check_derive(&mut r, "kdf-sp800-108-empty-parts", &derive(&k, Some(&l), false, Some(32), 0));
    negative(&mut r, "SP800_108_CTR_HMAC", &k, list_108);
    // SP800_56A_CONCAT.
    let k = key(Kdf::Sp80056a, &pattern(32));
    for len in [16, 32, 48, 100] {
        check_derive(&mut r, &format!("kdf-sp800-56a-{len}"), &derive(&k, Some(&list_56a()), false, Some(len), 0));
    }
    let supp = [list_56a(), vec![b(bt::SUPPPUBINFO, b"pub"), b(bt::SUPPPRIVINFO, b"priv")]].concat();
    check_derive(&mut r, "kdf-sp800-56a-supp", &derive(&k, Some(&supp), false, Some(64), 0));
    let l = vec![b(bt::GENERIC_PARAMETER, b"algidAliceBobpubpriv"), bh("SHA256")];
    check_derive(&mut r, "kdf-sp800-56a-generic", &derive(&k, Some(&l), false, Some(64), 0));
    let l = vec![
        b(bt::SUPPPRIVINFO, b"priv"),
        b(bt::SUPPPUBINFO, b"pub"),
        b(bt::PARTYVINFO, b"Bob"),
        b(bt::PARTYUINFO, b"Alice"),
        b(bt::ALGORITHMID, b"algid"),
        bh("SHA256"),
    ];
    check_derive(&mut r, "kdf-sp800-56a-supp-reversed", &derive(&k, Some(&l), false, Some(64), 0));
    for h in ["SHA1", "SHA384", "SHA512"] {
        let l = vec![b(bt::ALGORITHMID, b"algid"), b(bt::PARTYUINFO, b"Alice"), b(bt::PARTYVINFO, b"Bob"), bh(h)];
        check_derive(&mut r, &format!("kdf-sp800-56a-{h}-64"), &derive(&k, Some(&l), false, Some(64), 0));
    }
    negative(&mut r, "SP800_56A_CONCAT", &k, list_56a);
    // PBKDF2.
    let k = key(Kdf::Pbkdf2, b"password");
    for it in [1u64, 2, 4096, 10000, 0] {
        let l = vec![bh("SHA1"), b(bt::SALT, b"salt"), it8(it)];
        check_derive(&mut r, &format!("kdf-pbkdf2-{it}"), &derive(&k, Some(&l), false, Some(20), 0));
    }
    let l = vec![bh("SHA1"), b(bt::SALT, b"salt")];
    check_derive(&mut r, "kdf-pbkdf2-default-count", &derive(&k, Some(&l), false, Some(20), 0));
    let l = vec![bh("SHA1"), b(bt::SALT, b"salt"), b(bt::ITERATION_COUNT, &2u32.to_le_bytes())];
    check_derive(&mut r, "kdf-pbkdf2-count4bytes", &derive(&k, Some(&l), false, Some(20), 0));
    check_derive(&mut r, "kdf-pbkdf2-ref", &derive(&k, Some(&list_pbkdf2()), false, Some(20), 0));
    let l = vec![bh("SHA1"), b(bt::GENERIC_PARAMETER, b"salt"), it8(2)];
    check_derive(&mut r, "kdf-pbkdf2-generic-salt", &derive(&k, Some(&l), false, Some(20), 0));
    let l = vec![bh("SHA256"), b(bt::SALT, b"salt"), it8(2)];
    check_derive(&mut r, "kdf-pbkdf2-SHA256-32", &derive(&k, Some(&l), false, Some(32), 0));
    negative(&mut r, "PBKDF2", &k, list_pbkdf2);
    // CAPI_KDF.
    let k = key(Kdf::Capi, b"password");
    for h in ["SHA1", "MD5", "SHA256", "SHA512"] {
        for len in [8, 16, 20, 24, 32, 40, 41, 64, 128, 129] {
            for f in [0, ck::CAPI_AES_FLAG] {
                let tag = if f == 0 { "capi" } else { "capi-aesflag" };
                check_derive(&mut r, &format!("kdf-{tag}-{h}-{len}"), &derive(&k, Some(&[bh(h)]), false, Some(len), f));
            }
        }
    }
    negative(&mut r, "CAPI_KDF", &k, list_capi);
    // TLS1_1_KDF.
    let k = key(Kdf::Tls11, &[0xab; 48]);
    check_derive(&mut r, "kdf-tls11-104", &derive(&k, Some(&list_tls11()), false, Some(104), 0));
    for n in [16usize, 32, 63, 65, 0] {
        let key_ = format!("kdf-tls11-seed-{n}");
        if n > 64 {
            // The probe passes 65 bytes of its 64-byte seed: the last is
            // whatever its linker placed next, so only the status is a rule.
            let l = vec![b(bt::TLS_PRF_LABEL, b"PRF Testvector"), b(bt::TLS_PRF_SEED, &[tls_seed(), vec![0]].concat())];
            let o = derive(&k, Some(&l), false, Some(32), 0);
            let f = r.next(&key_);
            r.eq(&key_, &f, "st", &sx(o.st));
            continue;
        }
        let l = vec![b(bt::TLS_PRF_LABEL, b"PRF Testvector"), b(bt::TLS_PRF_SEED, &tls_seed()[..n])];
        check_derive(&mut r, &key_, &derive(&k, Some(&l), false, Some(32), 0));
    }
    let l = vec![b(bt::TLS_PRF_LABEL, b"PRF Testvector\0"), b(bt::TLS_PRF_SEED, &tls_seed())];
    check_derive(&mut r, "kdf-tls11-label-with-nul", &derive(&k, Some(&l), false, Some(32), 0));
    let l = [list_tls11(), vec![bh("SHA256")]].concat();
    check_derive(&mut r, "kdf-tls11-with-hash", &derive(&k, Some(&l), false, Some(32), 0));
    negative(&mut r, "TLS1_1_KDF", &k, list_tls11);
    let k = key(Kdf::Tls11, &pattern(47));
    check_derive(&mut r, "kdf-tls11-secret47", &derive(&k, Some(&list_tls11()), false, Some(64), 0));
    // TLS1_2_KDF.
    let k = key(Kdf::Tls12, &hex(T12_SECRET));
    let l = vec![b(bt::TLS_PRF_LABEL, b"test label"), b(bt::TLS_PRF_SEED, &hex(T12_SEED)), bh("SHA256")];
    check_derive(&mut r, "kdf-tls12-ietf-seed16", &derive(&k, Some(&l), false, Some(100), 0));
    for h in ["SHA256", "SHA384", "SHA512", "SHA1", "MD5"] {
        let l = vec![b(bt::TLS_PRF_LABEL, b"test label"), b(bt::TLS_PRF_SEED, &tls_seed()), bh(h)];
        check_derive(&mut r, &format!("kdf-tls12-{h}-seed64"), &derive(&k, Some(&l), false, Some(100), 0));
    }
    let l = vec![b(bt::TLS_PRF_LABEL, b"test label"), b(bt::TLS_PRF_SEED, &tls_seed())];
    check_derive(&mut r, "kdf-tls12-no-hash", &derive(&k, Some(&l), false, Some(32), 0));
    negative(&mut r, "TLS1_2_KDF", &k, list_tls12);
    assert!(r.checked > 900, "{} fields", r.checked);
}

/// The probe's family `hkdf` (RFC 5869's inputs through the key's
/// properties and BCryptKeyDerivation).
#[test]
fn r4_hkdf_family() {
    let mut r = Lines::new();
    let ikm = [0x0b; 22];
    let salt = pattern(13);
    let info: Vec<u8> = (0xf0..0xfa).collect();
    let prk1 = hex(v::HKDF_RFC5869[0].5);
    let w256 = wide("SHA256");
    let info_l = vec![b(bt::HKDF_INFO, &info)];
    // Case 1.
    let mut k = key(Kdf::Hkdf, &ikm);
    let key_ = "hkdf-tc1-setup";
    let f = r.next(key_);
    r.eq(key_, &f, "hash", &sx(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w256), w256.len() as u32)));
    let get = ck::key_property(tables::alg_index("HKDF").unwrap(), 22, Prop::HkdfHashAlgorithm, 0);
    r.eq(key_, &f, "get-hash", &sx(get.err().unwrap()));
    r.eq(key_, &f, "salt", &sx(set(&mut k, Prop::HkdfSaltAndFinalize, Some(&salt), 13)));
    r.eq(key_, &f, "hash-after", &sx(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w256), 14)));
    r.eq(key_, &f, "salt-again", &sx(set(&mut k, Prop::HkdfSaltAndFinalize, Some(&salt), 13)));
    r.eq(key_, &f, "prk-after", &sx(set(&mut k, Prop::HkdfPrkAndFinalize, Some(&prk1), 32)));
    for cb in [42, 8160, 8161] {
        check_derive(&mut r, &format!("hkdf-tc1-{cb}"), &derive(&k, Some(&info_l), false, Some(cb), 0));
    }
    check_derive(&mut r, "hkdf-tc1-no-list", &derive(&k, None, false, Some(42), 0));
    let l = vec![b(bt::HKDF_INFO, &info[..5]), b(bt::HKDF_INFO, &info[5..])];
    check_derive(&mut r, "hkdf-tc1-info-split", &derive(&k, Some(&l), false, Some(42), 0));
    let l = vec![b(bt::HKDF_INFO, &info), b(bt::HKDF_SALT, &salt)];
    check_derive(&mut r, "hkdf-tc1-with-salt-param", &derive(&k, Some(&l), false, Some(42), 0));
    let l = vec![b(bt::HKDF_INFO, &info), bh("SHA256")];
    check_derive(&mut r, "hkdf-tc1-with-hash-param", &derive(&k, Some(&l), false, Some(42), 0));
    let l = vec![b(bt::GENERIC_PARAMETER, &info)];
    check_derive(&mut r, "hkdf-tc1-generic", &derive(&k, Some(&l), false, Some(42), 0));
    check_derive(&mut r, "hkdf-tc1-flags1", &derive(&k, Some(&info_l), false, Some(42), 1));
    // PRK and finalize.
    for (tag, secret, input) in
        [("prk", &prk1[..], None), ("prk-value", &prk1[..], Some(&prk1[..])), ("prk16", &prk1[..16], None)]
    {
        let mut k = key(Kdf::Hkdf, secret);
        let key_ = format!("hkdf-{tag}-setup");
        let f = r.next(&key_);
        r.eq(&key_, &f, "hash", &sx(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w256), 14)));
        r.eq(&key_, &f, "prk", &sx(set(&mut k, Prop::HkdfPrkAndFinalize, input, input.map_or(0, |i| i.len() as u32))));
        check_derive(&mut r, &format!("hkdf-{tag}-42"), &derive(&k, Some(&info_l), false, Some(42), 0));
    }
    // Case 3 (no salt, no info) and case 4 (SHA-1).
    let mut k = key(Kdf::Hkdf, &ikm);
    let f = r.next("hkdf-tc3-setup");
    r.eq("tc3", &f, "hash", &sx(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w256), 14)));
    r.eq("tc3", &f, "salt-null", &sx(set(&mut k, Prop::HkdfSaltAndFinalize, None, 0)));
    check_derive(&mut r, "hkdf-tc3-42", &derive(&k, None, false, Some(42), 0));
    let mut k = key(Kdf::Hkdf, &ikm[..11]);
    let f = r.next("hkdf-tc4-setup");
    let w1 = wide("SHA1");
    r.eq("tc4", &f, "hash", &sx(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w1), w1.len() as u32)));
    r.eq("tc4", &f, "salt", &sx(set(&mut k, Prop::HkdfSaltAndFinalize, Some(&salt), 13)));
    check_derive(&mut r, "hkdf-tc4-42", &derive(&k, Some(&info_l), false, Some(42), 0));
    // Order and value errors.
    let mut k = key(Kdf::Hkdf, &ikm);
    check_derive(&mut r, "hkdf-order-derive-unfinalized", &derive(&k, Some(&info_l), false, Some(42), 0));
    let f = r.next("hkdf-order-props");
    r.eq("order", &f, "salt-no-hash", &sx(set(&mut k, Prop::HkdfSaltAndFinalize, Some(&salt), 13)));
    check_derive(&mut r, "hkdf-order-derive-after-salt-no-hash", &derive(&k, Some(&info_l), false, Some(42), 0));
    let mut k = key(Kdf::Hkdf, &ikm);
    let f = r.next("hkdf-hashnames");
    for hn in ["sha256", "NOPE", "AES", "MD5", "MD2", "SHA384", "SHA512", "AES-CMAC", "SHA256"] {
        let w = wide(hn);
        r.eq("hashnames", &f, hn, &sx(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w), w.len() as u32)));
    }
    r.eq("hashnames", &f, "no-nul", &sx(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w256), 12)));
    r.eq("hashnames", &f, "odd", &sx(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w256), 13)));
    r.eq("hashnames", &f, "null", &sx(set(&mut k, Prop::HkdfHashAlgorithm, None, 14)));
    r.eq("hashnames", &f, "flags1-salt", &sx(set(&mut k, Prop::HkdfSaltAndFinalize, Some(&salt), 13)));
    let mut k = key(Kdf::Pbkdf2, &ikm);
    let f = r.next("hkdf-on-pbkdf2-key");
    r.eq("on-pbkdf2", &f, "hash", &sx(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w256), 14)));
    r.eq("on-pbkdf2", &f, "salt", &sx(set(&mut k, Prop::HkdfSaltAndFinalize, Some(&salt), 13)));
    assert!(r.checked > 70, "{} fields", r.checked);
}

/// The probe's families `x3kdf` and `gaps` (the SHA-3 family's names, and
/// the points D584 and D585 left "not observed").
#[test]
fn r4_x3kdf_and_gaps_families() {
    let mut r = Lines::new();
    let x3 =
        ["SHA3-256", "SHA3-384", "SHA3-512", "SHAKE128", "SHAKE256", "CSHAKE128", "CSHAKE256", "KMAC128", "KMAC256"];
    // PBKDF2 over SHA-3 family PRFs.
    let prfs: [(&str, State); 9] = [
        ("hmac-sha3-256", open("SHA3-256", flags::HMAC)),
        ("hmac-sha3-512", open("SHA3-512", flags::HMAC)),
        ("pseudo-hmac-sha3-256", pseudo::state(0x3E1).unwrap()),
        ("sha3-256", open("SHA3-256", 0)),
        ("shake128", open("SHAKE128", 0)),
        ("cshake128", open("CSHAKE128", 0)),
        ("kmac128", open("KMAC128", 0)),
        ("kmac256", open("KMAC256", 0)),
        ("pseudo-kmac128", pseudo::state(0x431).unwrap()),
    ];
    for (tag, s) in &prfs {
        let key_ = format!("x3kdf-pbkdf2-{tag}");
        let f = r.next(&key_);
        for dk in [32usize, 100] {
            let st = ck::pbkdf2_args(0, 2, false, dk as u32, false, 4, false, 8).and(ck::pbkdf2_prf(s, 8, 2));
            r.eq(&key_, &f, &dk.to_string(), &sx(st.err().unwrap_or(SUCCESS)));
            if let Ok((prf, rounds)) = st {
                let mut out = vec![0u8; dk];
                ck::pbkdf2(prf, b"password", b"salt", rounds, &mut out);
                r.eq(&key_, &f, &format!("{dk}-v"), &tohex(&out));
            }
        }
    }
    // KDF_HASH_ALGORITHM naming each.
    let lists: [ListCase; 5] = [
        (Kdf::Sp800108, list_108, pattern(32)),
        (Kdf::Sp80056a, list_56a, pattern(32)),
        (Kdf::Pbkdf2, list_pbkdf2, b"password".to_vec()),
        (Kdf::Capi, list_capi, pattern(32)),
        (Kdf::Tls12, list_tls12, vec![0xab; 48]),
    ];
    for (kdf, fill, secret) in &lists {
        let k = key(*kdf, secret);
        for (a, name) in x3.iter().enumerate() {
            let l: Vec<B> = fill().into_iter().map(|x| if x.ty == bt::HASH_ALGORITHM { bh(name) } else { x }).collect();
            check_derive(
                &mut r,
                &format!("x3kdf-hashname-{}-{name}", kdf.name()),
                &derive(&k, Some(&l), false, Some(32), 0),
            );
            if *kdf == Kdf::Capi && a < 3 {
                let dl = [32, 48, 64][a];
                check_derive(&mut r, &format!("x3kdf-capi-size-{name}"), &derive(&k, Some(&l), false, Some(dl + 1), 0));
                check_derive(
                    &mut r,
                    &format!("x3kdf-capi-size2-{name}"),
                    &derive(&k, Some(&l), false, Some(2 * dl), 0),
                );
            }
        }
    }
    // HKDF naming each.
    let info: Vec<u8> = (0xf0..0xfa).collect();
    for name in x3 {
        let mut k = key(Kdf::Hkdf, &[0x0b; 22]);
        let key_ = format!("x3kdf-hkdf-{name}-setup");
        let f = r.next(&key_);
        let w = wide(name);
        r.eq(&key_, &f, "hash", &sx(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w), w.len() as u32)));
        r.eq(&key_, &f, "salt", &sx(set(&mut k, Prop::HkdfSaltAndFinalize, Some(&pattern(13)), 13)));
        check_derive(
            &mut r,
            &format!("x3kdf-hkdf-{name}-derive"),
            &derive(&k, Some(&[b(bt::HKDF_INFO, &info)]), false, Some(42), 0),
        );
    }
    // BCryptDeriveKeyCapi on SHA-3 family objects of "abc".
    let kmac_key: Vec<u8> = (0x40..0x60).collect();
    for name in ["SHA3-256", "SHA3-512", "SHAKE128", "KMAC128"] {
        let kind = Kind::of(tables::alg_index(name).unwrap(), false).unwrap();
        let secret = if name == "KMAC128" { &kmac_key[..] } else { &[] };
        let dl = kind.digest_len() as u32;
        capi_line(&mut r, &format!("x3kdf-capi-{name}"), kind, secret, &[1, dl, dl + 1, 2 * dl, 2 * dl + 1]);
    }
    capi_line(&mut r, "x3kdf-capi-hmac-SHA3-256", Kind::Hmac(HashAlg::Sha3_256), &pattern(17)[1..], &[32, 33, 64]);
    // gaps: PBKDF2 over AES-GMAC.
    let f = r.next("gaps-pbkdf2-gmac");
    for pl in [16u32, 24, 32, 12] {
        let st = ck::pbkdf2_prf(&open("AES-GMAC", 0), pl, 2).err().unwrap_or(SUCCESS);
        r.eq("gaps-pbkdf2-gmac", &f, &pl.to_string(), &sx(st));
    }
    // gaps: DeriveKeyCapi on AES-CMAC and HMAC objects.
    let cmac_k = hex(v::CMAC_SP800_38B[0].0);
    capi_line(&mut r, "gaps-capi-cmac", Kind::Cmac, &cmac_k, &[16, 17, 32, 33]);
    let key16 = &pattern(17)[1..];
    capi_line(&mut r, "gaps-capi-hmac-sha1", Kind::Hmac(HashAlg::Sha1), key16, &[20, 21, 40, 41]);
    capi_line(&mut r, "gaps-capi-hmac-sha256", Kind::Hmac(HashAlg::Sha256), key16, &[32, 33, 64, 65]);
    capi_line(&mut r, "gaps-capi-hmac-md5", Kind::Hmac(HashAlg::Md5), key16, &[16, 17, 32, 33]);
    // gaps: SP800_108's KDF_KEYBITLENGTH; generic parameters.
    let k = key(Kdf::Sp800108, &pattern(32));
    for bits in [0u32, 7, 8, 9, 256, 264, 0x8000_0000] {
        let l = [list_108(), vec![b(bt::KEYBITLENGTH, &bits.to_le_bytes())]].concat();
        check_derive(&mut r, &format!("gaps-keybitlength-{bits}"), &derive(&k, Some(&l), false, Some(32), 0));
    }
    // The probe's `generic` buffer then holds "algidAliceBobpubpriv" (family
    // kdf copied it last); its first 16 bytes are passed.
    let generic16 = b"algidAliceBobpub";
    let l = vec![bh("SHA256"), b(bt::GENERIC_PARAMETER, generic16)];
    check_derive(&mut r, "gaps-108-generic-only", &derive(&k, Some(&l), false, Some(32), 0));
    let k = key(Kdf::Sp80056a, &pattern(32));
    let l = [list_56a(), vec![b(bt::GENERIC_PARAMETER, generic16)]].concat();
    check_derive(&mut r, "gaps-56a-generic-and-parts", &derive(&k, Some(&l), false, Some(32), 0));
    let l = vec![bh("SHA256"), b(bt::GENERIC_PARAMETER, generic16)];
    check_derive(&mut r, "gaps-56a-generic-only", &derive(&k, Some(&l), false, Some(32), 0));
    for cb in [1u32, 2, 4, 6, 8] {
        let mut l = list_56a();
        l.last_mut().unwrap().cb = cb;
        check_derive(&mut r, &format!("gaps-56a-hash-cb-{cb}"), &derive(&k, Some(&l), false, Some(32), 0));
    }
    // gaps: HKDF finalized without a hash (D592 item 9).
    for (tag, bad, prk, cb) in [
        ("salt-null0", false, false, 0u32),
        ("salt13", false, false, 13),
        ("prk-null0", false, true, 0),
        ("prk32", false, true, 32),
        ("salt13-after-bad-hash", true, false, 13),
    ] {
        let mut k = key(Kdf::Hkdf, &[0x0b; 22]);
        let key_ = format!("gaps-hkdf-no-hash-{tag}");
        let f = r.next(&key_);
        if bad {
            let w = wide("NOPE");
            r.eq(&key_, &f, "hash", &sx(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w), w.len() as u32)));
        }
        let input = pattern(32);
        let prop = if prk { Prop::HkdfPrkAndFinalize } else { Prop::HkdfSaltAndFinalize };
        r.eq(&key_, &f, "final", &sx(set(&mut k, prop, (cb != 0).then_some(&input[..cb as usize]), cb)));
        let w = wide("SHA256");
        r.eq(&key_, &f, "hash-after", &sx(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w), 14)));
    }
    let k = key(Kdf::Pbkdf2, b"password");
    let l = [list_pbkdf2(), vec![b(bt::GENERIC_PARAMETER, b"salt")]].concat();
    check_derive(&mut r, "gaps-pbkdf2-generic-and-salt", &derive(&k, Some(&l), false, Some(32), 0));
    assert!(r.checked > 200, "{} fields", r.checked);
}

/// A KDF, the probe's list builder for it, and its key's secret.
type ListCase = (Kdf, fn() -> Vec<B>, Vec<u8>);

fn open(name: &str, f: u32) -> State {
    State::open(tables::alg_index(name).unwrap(), f)
}

/// `BCryptDeriveKeyCapi` on a fresh object of `kind` keyed with `secret`
/// that hashed "abc": the line's `<size>` statuses and `<size>-v` values.
fn capi_line(r: &mut Lines, key: &str, kind: Kind, secret: &[u8], sizes: &[u32]) {
    let f = r.next(key);
    for &n in sizes {
        let st = ck::capi_args(kind, 0, false, n);
        r.eq(key, &f, &n.to_string(), &sx(st.err().unwrap_or(SUCCESS)));
        if st.is_ok() {
            r.eq(key, &f, &format!("{n}-v"), &tohex(&capi_value(kind, secret, b"abc", n as usize, false)));
        }
    }
}

/// The key `BCryptDeriveKeyCapi` derives from an object of `kind` keyed
/// with `secret` after `data`, `aes` an AES target.
fn capi_value(kind: Kind, secret: &[u8], data: &[u8], n: usize, aes: bool) -> Vec<u8> {
    let dl = kind.digest_len();
    let mut h = vec![0u8; dl];
    crate::with_engine!(kind, E => {
        let mut e = <E as ch::Engine>::new(secret);
        ch::Engine::update(&mut e, data);
        let mut at = 0;
        ch::output(kind, &mut e, false, dl as u64, |b| {
            h[at..at + b.len()].copy_from_slice(b);
            at += b.len();
        });
    });
    let mut out = vec![0u8; n];
    ck::capi_object(kind, &h, ck::capi_object_expands(kind, n, aes), &mut out);
    out
}

/// The probe's families `pbkdf2` and `capi` (BCryptDeriveKeyPBKDF2 and
/// BCryptDeriveKeyCapi).
#[test]
fn r4_pbkdf2_and_capi_families() {
    let mut r = Lines::new();
    let pbk = |r: &mut Lines,
               key: &str,
               s: Option<&State>,
               pw: Option<&[u8]>,
               pwl: u32,
               salt: Option<&[u8]>,
               sl: u32,
               it: u64,
               dk: Option<u32>,
               fl: u32| {
        let f = r.next(&format!("pbkdf2-{key}"));
        let cb = dk.unwrap_or(32);
        let st =
            ck::pbkdf2_args(fl, it, dk.is_none(), cb, salt.is_none(), sl, pw.is_none(), pwl).and_then(|_| match s {
                Some(s) => ck::pbkdf2_prf(s, pwl, it),
                None => Err(INVALID_HANDLE),
            });
        r.eq(key, &f, "st", &sx(st.err().unwrap_or(SUCCESS)));
        if let (Ok((prf, rounds)), Some(dk)) = (st, dk) {
            let mut out = vec![0u8; dk as usize];
            ck::pbkdf2(prf, &pw.unwrap_or(&[])[..pwl as usize], &salt.unwrap_or(&[])[..sl as usize], rounds, &mut out);
            r.eq(key, &f, "v", &if dk <= 128 { tohex(&out) } else { "long".into() });
        }
    };
    let s1 = open("SHA1", flags::HMAC);
    let (pw, salt) = (Some(&b"password"[..]), Some(&b"salt"[..]));
    pbk(&mut r, "rfc6070-1", Some(&s1), pw, 8, salt, 4, 1, Some(20), 0);
    pbk(&mut r, "rfc6070-2", Some(&s1), pw, 8, salt, 4, 2, Some(20), 0);
    pbk(&mut r, "rfc6070-4096", Some(&s1), pw, 8, salt, 4, 4096, Some(20), 0);
    let (lpw, lsalt) = (b"passwordPASSWORDpassword", b"saltSALTsaltSALTsaltSALTsaltSALTsalt");
    pbk(&mut r, "rfc6070-long", Some(&s1), Some(lpw), 24, Some(lsalt), 36, 4096, Some(25), 0);
    pbk(&mut r, "rfc6070-nul", Some(&s1), Some(b"pass\0word"), 9, Some(b"sa\0lt"), 5, 4096, Some(16), 0);
    pbk(&mut r, "iter0", Some(&s1), pw, 8, salt, 4, 0, Some(20), 0);
    pbk(&mut r, "iter100000", Some(&s1), pw, 8, salt, 4, 100_000, Some(20), 0);
    for dk in [0, 1, 21, 1000] {
        pbk(&mut r, &format!("dk{dk}"), Some(&s1), pw, 8, salt, 4, 1, Some(dk), 0);
    }
    pbk(&mut r, "dk-null32", Some(&s1), pw, 8, salt, 4, 1, None, 0);
    pbk(&mut r, "salt-null0", Some(&s1), pw, 8, None, 0, 1, Some(20), 0);
    pbk(&mut r, "salt-buf0", Some(&s1), pw, 8, salt, 0, 1, Some(20), 0);
    pbk(&mut r, "salt-null4", Some(&s1), pw, 8, None, 4, 1, Some(20), 0);
    pbk(&mut r, "pw-null0", Some(&s1), None, 0, salt, 4, 1, Some(20), 0);
    pbk(&mut r, "pw-buf0", Some(&s1), pw, 0, salt, 4, 1, Some(20), 0);
    pbk(&mut r, "pw-null8", Some(&s1), None, 8, salt, 4, 1, Some(20), 0);
    pbk(&mut r, "pw-200", Some(&s1), Some(&pattern(200)), 200, salt, 4, 1, Some(20), 0);
    pbk(&mut r, "flags1", Some(&s1), pw, 8, salt, 4, 1, Some(20), 1);
    pbk(&mut r, "flags80000000", Some(&s1), pw, 8, salt, 4, 1, Some(20), 0x8000_0000);
    for h in ["SHA256", "SHA384", "SHA512", "MD5", "MD4", "MD2"] {
        let key = format!("pbkdf2-alg-{h}");
        let f = r.next(&key);
        let (prf, _) = ck::pbkdf2_prf(&open(h, flags::HMAC), 8, 2).unwrap();
        let mut out = vec![0u8; 64];
        ck::pbkdf2(prf, b"password", b"salt", 2, &mut out);
        r.eq(&key, &f, "v", &tohex(&out));
        if h == "SHA256" {
            ck::pbkdf2(prf, b"passwd", b"salt", 1, &mut out);
            r.eq(&key, &f, "rfc7914-v", &tohex(&out));
        }
    }
    let handles: [(&str, Option<State>); 10] = [
        ("plain-sha256", Some(open("SHA256", 0))),
        ("hmac-reusable", Some(open("SHA256", flags::HMAC | flags::REUSABLE))),
        ("aes-cmac", Some(open("AES-CMAC", 0))),
        ("aes-gmac", Some(open("AES-GMAC", 0))),
        ("aes", Some(open("AES", 0))),
        ("pbkdf2-alg", Some(open("PBKDF2", 0))),
        ("pseudo-hmac-sha1", pseudo::state(0xA1)),
        ("pseudo-sha1", pseudo::state(0x31)),
        ("pseudo-hmac-md4", pseudo::state(0x131)),
        ("null", None),
    ];
    for (tag, s) in &handles {
        pbk(&mut r, tag, s.as_ref(), pw, 8, salt, 4, 1, Some(20), 0);
    }
    // capi-size: SHA1 to MD2 objects of "abc".
    for h in ["SHA1", "SHA256", "SHA384", "SHA512", "MD5", "MD4", "MD2"] {
        let kind = Kind::Plain(HashAlg::from_name(h).unwrap());
        let dl = kind.digest_len() as u32;
        for n in [0, 1, dl - 1, dl, dl + 1, 2 * dl, 2 * dl + 1] {
            let key = format!("capi-size-{h}-{n}");
            let f = r.next(&key);
            let st = ck::capi_args(kind, 0, false, n);
            r.eq(&key, &f, "st", &sx(st.err().unwrap_or(SUCCESS)));
            if st.is_ok() {
                r.eq(&key, &f, "v", &tohex(&capi_value(kind, &[], b"abc", n as usize, false)));
            }
        }
    }
    // capi-target: an AES target (an algorithm handle or the AES-CBC
    // pseudo-handle) decides the expansion.
    for h in ["SHA1", "SHA256", "MD5"] {
        let kind = Kind::Plain(HashAlg::from_name(h).unwrap());
        for t in ["AES", "3DES", "3DES_112", "DES", "DESX", "RC2", "RC4", "SHA256", "RNG", "pseudo-aes-cbc"] {
            let aes = if t == "pseudo-aes-cbc" {
                ch::is_aes(pseudo::state(0x1A1).unwrap().alg)
            } else {
                ch::is_aes(tables::alg_index(t).unwrap())
            };
            for n in [8, 16, 24, 32] {
                let key = format!("capi-target-{h}-{t}-{n}");
                let f = r.next(&key);
                r.eq(&key, &f, "st", "0x0");
                r.eq(&key, &f, "v", &tohex(&capi_value(kind, &[], b"abc", n, aes)));
            }
        }
    }
    // capi-state's values: the empty input's prefix.
    let f = r.next("capi-state");
    let v16 = tohex(&capi_value(Kind::Plain(HashAlg::Sha1), &[], b"", 16, false));
    r.eq("capi-state", &f, "v", &v16);
    r.eq("capi-state", &f, "v-fresh", &v16);
    r.eq("capi-state", &f, "flags1", &sx(ck::capi_args(Kind::Plain(HashAlg::Sha1), 1, false, 16).unwrap_err()));
    r.eq("capi-state", &f, "flags10", &sx(ck::capi_args(Kind::Plain(HashAlg::Sha1), 0x10, false, 16).unwrap_err()));
    r.eq("capi-state", &f, "out-null", &sx(ck::capi_args(Kind::Plain(HashAlg::Sha1), 0, true, 16).unwrap_err()));
    let key16 = &pattern(17)[1..];
    for (tag, kind) in [("hmac-sha1", Kind::Hmac(HashAlg::Sha1)), ("aes-cmac", Kind::Cmac)] {
        let key = format!("capi-keyed-{tag}");
        let f = r.next(&key);
        r.eq(&key, &f, "v", &tohex(&capi_value(kind, key16, b"abc", 16, false)));
    }
    assert!(r.checked > 300, "{} fields", r.checked);
}

/// The probe's family `kdfkey` (the D579 extension's KDF keys) and the
/// statuses of `multi`, `x3multi` and `multi-late` this crate decides.
#[test]
fn r4_kdfkey_and_multi_statuses() {
    let mut r = Lines::new();
    for kdf in Kdf::ALL {
        let s = open(kdf.name(), 0);
        assert_eq!(ck::key_kdf(&s), Ok(kdf));
        let ol = ch::object_length(&s);
        let key = format!("kdfkey-provider-{}", kdf.name());
        let f = r.next(&key);
        r.eq(&key, &f, "objlen", &ol.to_string());
        r.eq(&key, &f, "heapsize", &ol.to_string());
        if kdf == Kdf::Sp800108 || kdf == Kdf::Hkdf {
            for p in [
                Prop::ObjectLength,
                Prop::AlgorithmName,
                Prop::BlockLength,
                Prop::HashDigestLength,
                Prop::KeyLength,
                Prop::KeyStrength,
                Prop::PrimitiveType,
                Prop::IsKeyedHash,
                Prop::HkdfHashAlgorithm,
            ] {
                let key = format!("kdfkey-prop-{}", p.name());
                let f = r.next(&key);
                match ck::key_property(s.alg, 16, p, 0) {
                    Err(e) => r.eq(&key, &f, "q", &format!("{}:untouched", sx(e))),
                    Ok(a) => {
                        r.eq(&key, &f, "q", &format!("0x0:{}", a.size()));
                        match a {
                            Answer::Dword(d) => r.eq(&key, &f, "v", &d.to_string()),
                            Answer::Str(n, _) => r.eq(&key, &f, "v", n),
                            _ => {}
                        }
                    }
                }
            }
        }
        // The shortest buffer: the padding plus ObjectLength - 30.
        let key = format!("kdfkey-min-{}", kdf.name());
        let f = r.next(&key);
        let min = (0..=ol).find(|&n| ch::place(0x1000, n, ol, ch::KEY_SLACK).is_ok()).unwrap();
        r.eq(&key, &f, "min", &min.to_string());
        r.eq(&key, &f, "refused-st", &sx(ch::place(0x1000, min - 1, ol, ch::KEY_SLACK).unwrap_err()));
        for (tag, null, len, fl) in [
            ("null0", true, 0, 0),
            ("empty", false, 0, 0),
            ("len1", false, 1, 0),
            ("len2048", false, 2048, 0),
            ("len2049", false, 2049, 0),
            ("len4096", false, 4096, 0),
            ("null16", true, 16, 0),
            ("flags1", false, 16, 1),
            ("flags80000000", false, 16, 0x8000_0000),
        ] {
            let key = format!("kdfkey-secret-{}-{tag}", kdf.name());
            let f = r.next(&key);
            let st = ck::key_args(fl, null, len);
            r.eq(&key, &f, "st", &sx(st.err().unwrap_or(SUCCESS)));
            if st.is_ok() {
                r.eq(&key, &f, "keylen", &(len * 8).to_string());
            }
        }
    }
    let f = r.next("kdfkey-handles");
    r.eq("kdfkey-handles", &f, "sha256", &sx(ck::key_kdf(&open("SHA256", 0)).unwrap_err()));
    assert_eq!(ck::key_kdf(&open("AES", 0)), Err(NOT_IMPLEMENTED), "ciphers wait for Task 37 (D579 item 2)");
    // Multi-hash: counts and sizes, flags, algorithms and open flags.
    let sha = open("SHA256", flags::MULTI);
    let (per, el) = ch::multi_lengths(&sha);
    for n in [0u32, 1, 2, 8, 100, 0x1000_0000, 0xFFFF_FFFF] {
        let key = format!("multi-count-{n:#x}");
        let f = r.next(&key);
        r.eq(&key, &f, "st", &sx(ch::multi_size(per, el, n).err().unwrap_or(SUCCESS)));
    }
    let f = r.next("multi-min4");
    let total = ch::multi_size(per, el, 4).unwrap();
    let min = (0..=total).find(|&n| ch::place(0x1000, n, total, ch::HASH_SLACK).is_ok()).unwrap();
    r.eq("multi-min4", &f, "min", &min.to_string());
    for fl in [0x20u32, 1, 8, 0x8000_0000] {
        let key = format!("multi-flags-{fl:#x}");
        let f = r.next(&key);
        r.eq(&key, &f, "st", &sx(ch::create_flags(fl).err().unwrap_or(SUCCESS)));
    }
    let names = ["SHA1", "SHA256", "SHA384", "SHA512", "MD5", "MD4", "MD2", "AES-GMAC", "AES-CMAC"];
    for name in names {
        for of in [0u32, flags::MULTI, flags::HMAC | flags::MULTI, flags::HMAC, flags::REUSABLE | flags::MULTI] {
            let key = format!("multi-alg-{name}-{of:#x}");
            let f = r.next(&key);
            if f.iter().any(|x| x.0 == "provider") {
                let s = open(name, of);
                r.eq(&key, &f, "provider", &sx(ch::multi_kind(&s, false).err().unwrap_or(SUCCESS)));
                let (p, e) = ch::multi_lengths(&s);
                r.eq(&key, &f, "per-object", &p.to_string());
                r.eq(&key, &f, "per-element", &e.to_string());
            }
        }
    }
    for ph in [0x41u64, 0xB1, 0x101, 0x111, 0x121, 0x131, 0x3B1, 0x3E1, 0x411, 0x431, 0x451] {
        let key = format!("x3multi-pseudo-{ph:#x}");
        let f = r.next(&key);
        r.eq(&key, &f, "st", &sx(ch::multi_kind(&pseudo::state(ph).unwrap(), true).err().unwrap_or(SUCCESS)));
    }
    // ProcessMultiOperations' array checks on 4 SHA256 elements.
    for (tag, ih, op, cb) in [
        ("kind0", 1, 0, 3),
        ("kind3", 1, 3, 3),
        ("finish31", 1, 2, 31),
        ("finish33", 1, 2, 33),
        ("finish0", 1, 2, 0),
        ("ihash4", 4, 1, 3),
        ("ihash-ffffffff", 0xFFFF_FFFF, 1, 3),
    ] {
        let key = format!("multi-process-bad-{tag}");
        let f = r.next(&key);
        let st = match ch::check_operation(ih, op, cb, 4, 32) {
            ch::OpCheck::Refused(e) => e,
            _ => SUCCESS,
        };
        r.eq(&key, &f, "st", &sx(st));
    }
    for (tag, n) in [("fin-dl+1", 33), ("fin-1", 1), ("fin-0", 0), ("fin-2dl", 64)] {
        let key = "x3multi-alg-SHAKE128-0x40";
        let f = r.next(key);
        let st = match ch::check_operation(0, ch::FINISH_HASH, n, 4, 32) {
            ch::OpCheck::Refused(e) => e,
            _ => SUCCESS,
        };
        r.eq(key, &f, tag, &sx(st));
        r.taken.insert(key.into(), 0);
    }
    let f = r.next("multi-process-args");
    for (tag, ty, null, cb, fl) in [
        ("type0", 0, false, 48, 0),
        ("type2", 2, false, 48, 0),
        ("cb0", 1, false, 0, 0),
        ("null0", 1, true, 0, 0),
        ("null24", 1, true, 24, 0),
        ("cb23", 1, false, 23, 0),
        ("cb25", 1, false, 25, 0),
        ("cb40", 1, false, 40, 0),
        ("flags1", 1, false, 48, 1),
        ("good", 1, false, 48, 0),
    ] {
        r.eq("multi-process-args", &f, tag, &sx(ch::operations(ty, null, cb, fl).err().unwrap_or(SUCCESS)));
    }
    assert!(r.checked > 300, "{} fields", r.checked);
}

/// `plan`'s list rules that r4 shows only in combination: the first
/// buffer of a type counts; types past `KDF_HKDF_INFO` are ignored.
#[test]
fn list_first_of_each_type() {
    let mut l = List::default();
    l.add(bt::LABEL, Param { cb: 1, addr: 1 });
    l.add(bt::LABEL, Param { cb: 2, addr: 2 });
    l.add(0x15, Param { cb: 3, addr: 3 });
    l.add(0xFFFF_FFFF, Param { cb: 3, addr: 3 });
    assert_eq!(l.get(bt::LABEL), Some(Param { cb: 1, addr: 1 }));
    assert_eq!(l.get(0x15), None);
    assert_eq!(Prf::from_code(Prf::Cmac.code()), Some(Prf::Cmac));
    for h in HashAlg::ALL {
        assert_eq!(Prf::from_code(Prf::Hmac(h).code()), Some(Prf::Hmac(h)));
    }
    for x in [Xof::Kmac128, Xof::Kmac256] {
        assert_eq!(Prf::from_code(Prf::Kmac(x).code()), Some(Prf::Kmac(x)));
    }
    assert_eq!(Prf::from_code(0), None);
    // A PBKDF2 count past 32 bits is STATUS_NOT_SUPPORTED (D582 item 5).
    let k = key(Kdf::Pbkdf2, b"password");
    let o = derive(&k, Some(&[bh("SHA1"), it8(1 << 32)]), false, Some(20), 0);
    assert_eq!((o.st, o.res), (NOT_SUPPORTED, Some(0)));
    assert_eq!(ck::pbkdf2_prf(&open("SHA1", flags::HMAC), 8, 1 << 32), Err(NOT_SUPPORTED));
    // HKDF over AES-CMAC: a salt of a key's length, or none (D593).
    let mut k = key(Kdf::Hkdf, &[0x0b; 22]);
    let w = wide("AES-CMAC");
    assert_eq!(set(&mut k, Prop::HkdfHashAlgorithm, Some(&w), w.len() as u32), SUCCESS);
    assert_eq!(set(&mut k, Prop::HkdfSaltAndFinalize, Some(&[1; 13]), 13), INVALID_PARAMETER);
    assert_eq!(set(&mut k, Prop::HkdfSaltAndFinalize, None, 0), SUCCESS);
    assert_eq!(derive(&k, None, false, Some(16 * 255 + 1), 0).st, UNSUCCESSFUL);
    assert_eq!(derive(&k, None, false, Some(16 * 255), 0).st, SUCCESS);
}
