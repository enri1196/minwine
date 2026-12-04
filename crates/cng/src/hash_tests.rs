//! Host tests of Task 36's hash objects (D583 items 2 and 3, D590 item 4,
//! D592): published vectors for every algorithm (`crate::vectors`, copied
//! from the documents), the state machines (split and empty input, reset,
//! XOF prefixes and partial output, N and S), the footprints against
//! Windows' shortest buffers, the argument rules against r4's statuses,
//! and every value native run r4 printed for an input these tests can
//! rebuild, read from the filed stdout itself: no expected value is typed
//! here.

use std::collections::BTreeMap;
use std::format;
use std::string::{String, ToString};
use std::vec;
use std::vec::Vec;

use crate::hash::{self as ch, Engine, HashAlg, Kind, Place, SetHash, Xof};
use crate::open::flags;
use crate::prop::{Answer, Prop};
use crate::state::State;
use crate::status::*;
use crate::tables;
use crate::vectors as v;

/// Native run r4 of `m9_bcrypt_hash_probe` (D592: GitHub run 46443287214,
/// windows-2025, build 26100, built from 2b1c170).
const R4: &str = include_str!(
    "../../../docs/m9-evidence/task36-bcrypt-hash-r4-windows/m9_bcrypt_hash_probe/m9_bcrypt_hash_probe-stdout.txt"
);

pub(crate) fn hex(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2), "odd hex {s}");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

pub(crate) fn tohex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The probe's FNV-1a (`regprobe.h`).
pub(crate) fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ u64::from(x)).wrapping_mul(0x100_0000_01b3))
}

/// r4's lines: key -> fields (`k=v`, in order).
fn r4() -> BTreeMap<&'static str, Vec<(&'static str, &'static str)>> {
    let mut m = BTreeMap::new();
    for line in R4.lines() {
        let line = line.trim_end_matches('\r');
        let Some(rest) = line.strip_prefix("observe ") else { continue };
        let mut it = rest.split(' ');
        let key = it.next().unwrap();
        let fields = it.filter(|f| !f.is_empty()).map(|f| f.split_once('=').unwrap_or((f, ""))).collect();
        m.insert(key, fields);
    }
    m
}

fn field<'a>(fields: &[(&'a str, &'a str)], k: &str) -> Option<&'a str> {
    fields.iter().find(|f| f.0 == k).map(|f| f.1)
}

/// A value as the probe prints it: hex, "-" for nothing, or "len=<n>" with
/// the next field's FNV-1a.
fn printed(fields: &[(&str, &str)], k: &str) -> Option<String> {
    let i = fields.iter().position(|f| f.0 == k)?;
    let val = fields[i].1;
    if let Some(n) = val.strip_prefix("len=") {
        let fnv = fields[i + 1].1;
        return Some(format!("len={n} fnv={fnv}"));
    }
    Some(if val == "-" { String::new() } else { val.into() })
}

/// What the probe would print for `out` (`kval`/`put_bytes`: full hex up to
/// `limit` bytes, else length and FNV-1a).
fn shown(out: &[u8], limit: usize) -> String {
    if out.len() <= limit { tohex(out) } else { format!("len={} fnv={:#x}", out.len(), fnv(out)) }
}

fn st(s: &str) -> u32 {
    u32::from_str_radix(s.trim_start_matches("0x"), 16).unwrap()
}

/// `len` bytes of an object of `kind` keyed with `secret` after `parts`,
/// through [`ch::output`] (a final output).
fn run(kind: Kind, secret: &[u8], parts: &[&[u8]], len: usize) -> Vec<u8> {
    crate::with_engine!(kind, E => {
        let mut e = E::new(secret);
        for p in parts {
            e.update(p);
        }
        collect(kind, &mut e, false, len)
    })
}

fn collect<E: Engine>(kind: Kind, e: &mut E, partial: bool, len: usize) -> Vec<u8> {
    let mut out = Vec::new();
    ch::output(kind, e, partial, len as u64, |b| out.extend_from_slice(b));
    assert_eq!(out.len(), if kind.is_xof() { len } else { kind.digest_len() });
    out
}

fn alg_kind(name: &str, hmac: bool) -> Kind {
    Kind::of(tables::alg_index(name).unwrap(), hmac).unwrap()
}

fn hash(name: &str) -> HashAlg {
    HashAlg::from_name(name).unwrap()
}

// ------------------------------------------------------------ layout

#[test]
fn every_footprint_fits_windows_shortest_buffer() {
    for kind in Kind::all() {
        let hmac = matches!(kind, Kind::Hmac(_));
        let s = State::open(kind.alg(), if hmac { flags::HMAC } else { 0 });
        let need = ch::object_length(&s) - ch::HASH_SLACK;
        assert!(kind.footprint() <= need as usize, "{kind:?}: {} > {need}", kind.footprint());
        assert!(kind.align() <= 16, "{kind:?}");
        assert_eq!(Kind::of(kind.alg(), hmac), Some(kind));
    }
}

#[test]
fn shortest_buffers_are_r4s() {
    // x3create-min-<var>-<alg>-<offset> and x3reuse-dup-min-<alg>: padding
    // plus ObjectLength - 22.
    let m = r4();
    let mut n = 0;
    for (key, f) in &m {
        let Some(rest) = key.strip_prefix("x3create-min-") else { continue };
        let (var, rest) = rest.split_once('-').unwrap();
        let (alg, off) = rest.rsplit_once('-').unwrap();
        let var = if var == "hmac" && rest.starts_with("reusable-") { "hmac" } else { var };
        let alg = alg.trim_start_matches("reusable-");
        let hmac = var == "hmac";
        let s = State::open(tables::alg_index(alg).unwrap(), if hmac { flags::HMAC } else { 0 });
        let ol = ch::object_length(&s);
        // The probe's buffer is 16-aligned; `off` bytes in.
        let base = 0x1000u64 + off.parse::<u64>().unwrap();
        let min = (0..=ol).find(|&len| ch::place(base, len, ol, ch::HASH_SLACK).is_ok()).unwrap();
        assert_eq!(min.to_string(), field(f, "min").unwrap(), "{key}");
        assert_eq!(ch::place(base, min - 1, ol, ch::HASH_SLACK), Err(st(field(f, "refused-st").unwrap())));
        n += 1;
    }
    assert_eq!(n, 87, "SHA3 5 opens, SHAKE 3, CSHAKE and KMAC 2, at 3 offsets");
    for (key, f) in m.iter().filter(|(k, _)| k.starts_with("x3reuse-dup-min-")) {
        let ol: u32 = field(f, "objlen").unwrap().parse().unwrap();
        let min = (0..=ol).find(|&len| ch::place(0x1000, len, ol, ch::HASH_SLACK).is_ok()).unwrap();
        assert_eq!(min.to_string(), field(f, "min").unwrap(), "{key}");
    }
}

// ------------------------------------------------------------ published vectors

#[test]
fn md2_md4_md5_rfc_test_suites() {
    for (h, suite) in [("MD2", v::MD2_SUITE), ("MD4", v::MD4_SUITE), ("MD5", v::MD5_SUITE)] {
        assert_eq!(suite.len(), 7);
        for (m, d) in suite {
            assert_eq!(tohex(&run(Kind::Plain(hash(h)), &[], &[m.as_bytes()], 0)), *d, "{h}({m:?})");
        }
    }
}

#[test]
fn sha1_sha2_fips_180_4_examples() {
    for (h, ex) in [
        ("SHA1", v::SHA1_EXAMPLES),
        ("SHA256", v::SHA256_EXAMPLES),
        ("SHA384", v::SHA384_EXAMPLES),
        ("SHA512", v::SHA512_EXAMPLES),
    ] {
        for (m, d) in ex {
            assert_eq!(tohex(&run(Kind::Plain(hash(h)), &[], &[m.as_bytes()], 0)), *d, "{h}({m:?})");
        }
    }
}

#[test]
fn sha3_and_shake_fips_202_examples() {
    let a3 = [0xA3u8; 200];
    for (h, (m0, m1600)) in [("SHA3-256", v::SHA3_256), ("SHA3-384", v::SHA3_384), ("SHA3-512", v::SHA3_512)] {
        assert_eq!(tohex(&run(Kind::Plain(hash(h)), &[], &[], 0)), m0);
        assert_eq!(tohex(&run(Kind::Plain(hash(h)), &[], &[&a3], 0)), m1600);
        // Split input: 1 + 0 + 199 bytes.
        assert_eq!(tohex(&run(Kind::Plain(hash(h)), &[], &[&a3[..1], &[], &a3[1..]], 0)), m1600);
    }
    for (x, (m0, m1600)) in [(Xof::Shake128, v::SHAKE128), (Xof::Shake256, v::SHAKE256)] {
        assert_eq!(m0.len(), 1024);
        assert_eq!(tohex(&run(Kind::Xof(x), &[], &[], 512)), m0);
        assert_eq!(tohex(&run(Kind::Xof(x), &[], &[&a3], 512)), m1600);
        // A cSHAKE with N and S empty is SHAKE (SP 800-185 §3.3).
        let c = if x == Xof::Shake128 { Xof::CShake128 } else { Xof::CShake256 };
        assert_eq!(tohex(&run(Kind::Xof(c), &[], &[&a3], 512)), m1600);
    }
}

#[test]
fn hmac_rfc_2202_and_4231() {
    for (h, cases) in [("MD5", v::HMAC_MD5_RFC2202), ("SHA1", v::HMAC_SHA1_RFC2202)] {
        assert_eq!(cases.len(), 7);
        for (k, d, mac) in cases {
            assert_eq!(tohex(&run(Kind::Hmac(hash(h)), &hex(k), &[&hex(d)], 0)), *mac, "HMAC-{h}");
        }
    }
    assert_eq!(v::HMAC_SHA2_RFC4231.len(), 7);
    for (k, d, m256, m384, m512) in v::HMAC_SHA2_RFC4231 {
        for (h, mac) in [("SHA256", m256), ("SHA384", m384), ("SHA512", m512)] {
            let out = tohex(&run(Kind::Hmac(hash(h)), &hex(k), &[&hex(d)], 0));
            // Case 5 is published truncated to 128 bits.
            assert!(out.starts_with(mac), "HMAC-{h} key {k}");
        }
    }
}

#[test]
fn hmac_sha3_nist_samples() {
    for (h, samples) in [("SHA3-256", v::HMAC_SHA3_256), ("SHA3-384", v::HMAC_SHA3_384), ("SHA3-512", v::HMAC_SHA3_512)]
    {
        assert_eq!(samples.len(), 4);
        for (k, text, mac) in samples {
            let out = tohex(&run(Kind::Hmac(hash(h)), &hex(k), &[&hex(text)], 0));
            assert!(out.starts_with(mac), "HMAC-{h} key length {}", k.len() / 2);
        }
    }
}

#[test]
fn cmac_rfc_4493_and_sp_800_38b() {
    assert_eq!(v::CMAC_RFC4493.len(), 4);
    assert_eq!(v::CMAC_SP800_38B.len(), 12);
    for (k, m, tag) in v::CMAC_RFC4493.iter().chain(v::CMAC_SP800_38B) {
        assert_eq!(tohex(&run(Kind::Cmac, &hex(k), &[&hex(m)], 0)), *tag, "key {k} message {m}");
    }
}

fn gmac(key: &[u8], iv: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    let mut g = <crate::gmac::Gmac as Engine>::new(key);
    assert!(!g.ready());
    g.set_iv(iv);
    assert!(g.ready());
    for p in parts {
        g.update(p);
    }
    collect(Kind::Gmac, &mut g, false, 16)
}

#[test]
fn gmac_cavp_records() {
    assert_eq!(v::GMAC_CAVP.len(), 12);
    for (k, iv, aad, tag) in v::GMAC_CAVP {
        let aad = hex(aad);
        assert_eq!(tohex(&gmac(&hex(k), &hex(iv), &[&aad])), *tag, "key {k}");
        // Streamed in 7-byte pieces through the partial block.
        let pieces: Vec<&[u8]> = aad.chunks(7).collect();
        assert_eq!(tohex(&gmac(&hex(k), &hex(iv), &pieces)), *tag);
    }
}

fn xof_of(strength: u32, kmac: bool) -> Xof {
    match (strength, kmac) {
        (128, false) => Xof::CShake128,
        (256, false) => Xof::CShake256,
        (128, true) => Xof::Kmac128,
        _ => Xof::Kmac256,
    }
}

/// An XOF object as a program builds it: created with `key`, N and S set,
/// `data` hashed, `len` bytes out.
fn custom(x: Xof, key: &[u8], n: &[u8], s: &[u8], data: &[&[u8]], len: usize) -> Vec<u8> {
    let kind = Kind::Xof(x);
    crate::with_engine!(kind, E => {
        let mut e = E::new(key);
        if !n.is_empty() || !s.is_empty() {
            e.customize(n, s, key);
        }
        for d in data {
            e.update(d);
        }
        collect(kind, &mut e, false, len)
    })
}

#[test]
fn cshake_and_kmac_sp_800_185_samples() {
    assert_eq!(v::CSHAKE_SAMPLES.len(), 4);
    assert_eq!(v::KMAC_SAMPLES.len(), 6);
    for (kmac, samples) in [(false, v::CSHAKE_SAMPLES), (true, v::KMAC_SAMPLES)] {
        for &(strength, key, data, bits, n, s, outv) in samples {
            let out =
                custom(xof_of(strength, kmac), &hex(key), n.as_bytes(), s.as_bytes(), &[&hex(data)], bits as usize / 8);
            assert_eq!(tohex(&out), outv, "{} {strength} S {s:?}", if kmac { "KMAC" } else { "cSHAKE" });
        }
    }
}

#[test]
fn sp_800_185_encodings() {
    let mut b = [0u8; 9];
    assert_eq!(crate::xof::left_encode(0, &mut b), [1, 0]);
    assert_eq!(crate::xof::left_encode(168, &mut b), [1, 168]);
    assert_eq!(crate::xof::left_encode(256, &mut b), [2, 1, 0]);
    assert_eq!(crate::xof::right_encode(0, &mut b), [0, 1]);
    assert_eq!(crate::xof::right_encode(256, &mut b), [1, 0, 2]);
    assert_eq!(crate::xof::right_encode(u64::MAX, &mut b), [255, 255, 255, 255, 255, 255, 255, 255, 8]);
}

// ------------------------------------------------------------ state machines

#[test]
fn reset_split_and_empty_input_for_every_kind() {
    for kind in Kind::all() {
        let key: &[u8] = match kind {
            Kind::Plain(_) => &[],
            Kind::Xof(x) if !x.kmac() => &[],
            _ => &[7u8; 16],
        };
        if kind == Kind::Gmac {
            continue; // nonce: gmac_cavp_records
        }
        let len = kind.digest_len();
        let whole = run(kind, key, &[b"abcdefghij"], len);
        assert_eq!(run(kind, key, &[b"abc", b"", b"defghij"], len), whole, "{kind:?}");
        crate::with_engine!(kind, E => {
            let mut e = E::new(key);
            e.update(b"zzz");
            e.reset();
            e.update(b"abcdefghij");
            assert_eq!(collect(kind, &mut e.clone(), false, len), whole, "{kind:?} reset");
            assert_eq!(collect(kind, &mut E::new(key), false, len), run(kind, key, &[], len));
        });
    }
}

#[test]
fn xof_outputs_are_prefixes_and_partial_outputs_continue() {
    for x in [Xof::Shake128, Xof::Shake256, Xof::CShake128, Xof::CShake256] {
        let kind = Kind::Xof(x);
        let long = run(kind, &[], &[b"abc"], 3000);
        for n in [0, 1, 31, 32, 33, 1024, 1025, 2999] {
            assert_eq!(run(kind, &[], &[b"abc"], n), long[..n], "{x:?} {n}");
        }
        crate::with_engine!(kind, E => {
            let mut e = E::new(&[]);
            e.update(b"abc");
            let mut got = collect(kind, &mut e, true, 16);
            got.extend(collect(kind, &mut e, true, 0));
            got.extend(collect(kind, &mut e, true, 1500));
            got.extend(collect(kind, &mut e, false, 32));
            assert_eq!(got, long[..1548]);
            // Data after a partial output restarts the object.
            let mut e = E::new(&[]);
            e.update(b"abc");
            collect(kind, &mut e, true, 16);
            e.update(b"def");
            assert_eq!(collect(kind, &mut e, false, 32), run(kind, &[], &[b"def"], 32));
        });
    }
    // KMAC: lengths are encoded (no prefixes); a partial output is KMACXOF.
    let key = [0x40u8; 32];
    let k = Kind::Xof(Xof::Kmac128);
    assert_ne!(run(k, &key, &[b"abc"], 64)[..32], run(k, &key, &[b"abc"], 32)[..]);
}

// ------------------------------------------------------------ argument rules

#[test]
fn secrets_flags_and_output_sizes_are_r4s() {
    let m = r4();
    let x3 =
        ["SHA3-256", "SHA3-384", "SHA3-512", "SHAKE128", "SHAKE256", "CSHAKE128", "CSHAKE256", "KMAC128", "KMAC256"];
    for name in x3 {
        let kind = alg_kind(name, false);
        // x3create-secret-<alg>-*: none, NULL with 16, non-NULL lengths.
        for (k, null, len) in [("none", true, 0), ("null16", true, 16)]
            .into_iter()
            .chain([0u32, 1, 4, 16, 32, 64, 136, 168, 200, 256, 1000, 4096].map(|n| ("", false, n)))
        {
            let key = if k.is_empty() {
                format!("x3create-secret-{name}-len{len}")
            } else {
                format!("x3create-secret-{name}-{k}")
            };
            let want = st(field(&m[key.as_str()], "st").unwrap());
            let got = ch::check_secret(kind, null, len).err().unwrap_or(SUCCESS);
            assert_eq!(got, want, "{key}");
        }
        // x3create-flags-<alg>.
        for (bit, status) in &m[format!("x3create-flags-{name}").as_str()] {
            let got = ch::create_flags(st(bit)).err().unwrap_or(SUCCESS);
            assert_eq!(got, st(status), "{name} create flag {bit}");
        }
        // x3xof-size-<alg>-<cb>, x3xof-null-out, x3xof-flags.
        let dl = kind.digest_len() as u32;
        for cb in [0, 1, dl - 1, dl, dl + 1, 2 * dl, 200, 512, 4096, 65536, 1 << 20] {
            let f = &m[format!("x3xof-size-{name}-{cb}").as_str()];
            let got = ch::finish_args(kind, 0, false, cb).err().unwrap_or(SUCCESS);
            assert_eq!(got, st(field(f, "st").unwrap()), "{name} size {cb}");
        }
        let f = &m[format!("x3xof-null-out-{name}").as_str()];
        assert_eq!(ch::finish_args(kind, 0, true, 0), Err(st(field(f, "cb0").unwrap())));
        assert_eq!(ch::finish_args(kind, 0, true, dl), Err(st(field(f, "cbdl").unwrap())));
        for (bit, status) in &m[format!("x3xof-flags-{name}").as_str()] {
            let got = ch::finish_args(kind, st(bit), false, dl).err().unwrap_or(SUCCESS);
            assert_eq!(got, st(status), "{name} finish flag {bit}");
        }
    }
    // The earlier nine: finish flags (finish-*-flags-*).
    for (key, f) in m.iter().filter(|(k, _)| k.starts_with("finish-") && k.contains("-flags-")) {
        let (head, bit) = key.rsplit_once("-flags-").unwrap();
        let (var, alg) = head.trim_start_matches("finish-").split_once('-').unwrap();
        let kind = alg_kind(alg, var == "hmac");
        let got = ch::finish_args(kind, st(bit), false, kind.digest_len() as u32).err().unwrap_or(SUCCESS);
        assert_eq!(got, st(field(f, "st").unwrap()), "{key}");
    }
}

#[test]
fn set_property_rules_are_r4s() {
    let m = r4();
    let cs = Prop::CustomizationString;
    let fnm = Prop::FunctionNameString;
    for name in ["CSHAKE128", "CSHAKE256", "KMAC128", "KMAC256", "SHA3-256", "SHAKE128"] {
        let kind = alg_kind(name, false);
        let f = &m[format!("x3custom-before-{name}").as_str()];
        let want = st(field(f, "cs-set").unwrap());
        assert_eq!(ch::set_property(kind, cs, 0, false, 15).err().unwrap_or(SUCCESS), want, "{name}");
        let f = &m[format!("x3custom-empty-{name}").as_str()];
        assert_eq!(ch::set_property(kind, cs, 0, true, 0).err().unwrap_or(SUCCESS), st(field(f, "cs-null0").unwrap()));
        assert_eq!(ch::set_property(kind, cs, 0, false, 0).err().unwrap_or(SUCCESS), st(field(f, "cs-ptr0").unwrap()));
        let f = &m[format!("x3custom-forms-{name}").as_str()];
        assert_eq!(ch::set_property(kind, cs, 0, true, 4).err().unwrap_or(SUCCESS), st(field(f, "cs-null4").unwrap()));
        assert_eq!(
            ch::set_property(kind, cs, 1, false, 15).err().unwrap_or(SUCCESS),
            st(field(f, "cs-flags1").unwrap())
        );
        let f = &m[format!("x3custom-fn-{name}").as_str()];
        for (k, null, len) in
            [("fn-kmac", false, 4), ("fn-empty", true, 0), ("fn-1000", false, 1000), ("fn-utf16", false, 8)]
        {
            let want = st(field(f, k).unwrap());
            assert_eq!(ch::set_property(kind, fnm, 0, null, len).err().unwrap_or(SUCCESS), want, "{name} {k}");
        }
        let Some(f) = m.get(format!("x3props-{}-set", name.to_lowercase()).as_str()) else { continue };
        for (p, status) in f {
            let got = Prop::from_name(p)
                .map_or(NOT_SUPPORTED, |p| ch::set_property(kind, p, 0, false, 4).err().unwrap_or(SUCCESS));
            assert_eq!(got, st(status), "{name} set {p}");
        }
    }
    assert_eq!(ch::set_property(Kind::Xof(Xof::CShake128), cs, 0, false, 9), Ok(SetHash::Customization));
    assert_eq!(ch::set_property(Kind::Xof(Xof::CShake128), fnm, 0, false, 9), Ok(SetHash::FunctionName));
    // AES-GMAC's IV (gmac-iv-prop).
    let f = &m["gmac-iv-prop"];
    for (k, len) in [
        ("set12", 12),
        ("set16", 16),
        ("set8", 8),
        ("set0", 0),
        ("set1", 1),
        ("set13", 13),
        ("set32", 32),
        ("set64", 64),
    ] {
        let got = ch::set_property(Kind::Gmac, Prop::IV, 0, false, len).err().unwrap_or(SUCCESS);
        assert_eq!(got, st(field(f, k).unwrap()), "{k}");
    }
    assert_eq!(ch::set_property(Kind::Gmac, Prop::IV, 0, true, 12), Err(st(field(f, "set-null12").unwrap())));
    assert_eq!(ch::set_property(Kind::Gmac, Prop::IV, 1, false, 12), Err(st(field(f, "set-flags1").unwrap())));
}

/// `BCryptGetProperty` on a hash object as `bcrypt.dll` answers it: the
/// status and size of a size query, and the value written.
fn get_hash(kind: Kind, reusable: bool, prop: Prop, provider: u64) -> (u32, Option<u32>, Option<Answer>) {
    let name: Vec<u16> = prop.name().encode_utf16().chain([0]).collect();
    let hmac = matches!(kind, Kind::Hmac(_));
    let g = ch::get(kind.alg(), hmac, reusable, provider, |i| name[i], false, false, true, 0, 0);
    (g.status, g.size, ch::property(kind.alg(), hmac, reusable, prop, provider).ok())
}

#[test]
fn hash_handle_properties_are_r4s() {
    let m = r4();
    let objects = [
        ("sha3-256", alg_kind("SHA3-256", false), false),
        ("sha3-256-hmac", alg_kind("SHA3-256", true), false),
        ("sha3-512-reusable", alg_kind("SHA3-512", false), true),
        ("shake128", alg_kind("SHAKE128", false), false),
        ("shake256", alg_kind("SHAKE256", false), false),
        ("cshake128", alg_kind("CSHAKE128", false), false),
        ("cshake128-s", alg_kind("CSHAKE128", false), false),
        ("kmac128", alg_kind("KMAC128", false), false),
        ("kmac256-reusable-s", alg_kind("KMAC256", false), true),
        ("pseudo-shake256", alg_kind("SHAKE256", false), true),
    ];
    let mut n = 0;
    for (obj, kind, reusable) in objects {
        for p in Prop::ALL {
            let Some(f) = m.get(format!("x3props-{obj}-{}", p.name()).as_str()) else { continue };
            let (status, size, answer) = get_hash(kind, reusable, p, 0x1230);
            let q = field(f, "q").unwrap();
            let (qs, qn) = q.split_once(':').unwrap();
            assert_eq!(status, st(qs), "{obj} {}", p.name());
            assert_eq!(size.map_or("untouched".into(), |s| s.to_string()), qn, "{obj} {}", p.name());
            if let (Some(a), Some(val)) = (answer, field(f, "v")) {
                match a {
                    Answer::Dword(d) => assert_eq!(d.to_string(), val, "{obj} {}", p.name()),
                    Answer::Str(s, _) => assert_eq!(s, val),
                    Answer::Oids(o, _) => assert_eq!(format!("{:02x}000000", o.len()), val[..8]),
                    _ => {}
                }
            }
            n += 1;
        }
        let f = &m[format!("x3props-{obj}-neg").as_str()];
        let name: Vec<u16> = "AlgorithmName\0".encode_utf16().collect();
        let g = ch::get(kind.alg(), false, reusable, 0, |i| name[i], false, false, true, 0, 1);
        assert_eq!(g.status, st(field(f, "flags1").unwrap()));
    }
    assert!(n >= 10 * 27, "{n} property lines");
}

// ------------------------------------------------------------ r4's values

/// The probe's FIPS 180-4 / RFC 1321 inputs (`kat_in`).
const KAT_IN: [&str; 9] = [
    "",
    "a",
    "abc",
    "message digest",
    "abcdefghijklmnopqrstuvwxyz",
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
    "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
    "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
    "abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu",
];

/// The probe's `hmac_case_key` and `hmac_case_data` (set 0 RFC 2202 MD5,
/// 1 RFC 2202 SHA-1, 2 RFC 4231): (key, data).
fn hmac_case(set: u32, c: u32) -> (Vec<u8>, Vec<u8>) {
    let (short, long) = (if set == 0 { 16 } else { 20 }, if set == 2 { 131 } else { 80 });
    let key = match c {
        1 => vec![0x0b; short],
        2 => b"Jefe".to_vec(),
        3 => vec![0xaa; short],
        4 => (1..=25).collect(),
        5 => vec![0x0c; short],
        _ => vec![0xaa; long],
    };
    let data = match c {
        1 => b"Hi There".to_vec(),
        2 => b"what do ya want for nothing?".to_vec(),
        3 => vec![0xdd; 50],
        4 => vec![0xcd; 50],
        5 => b"Test With Truncation".to_vec(),
        6 => b"Test Using Larger Than Block-Size Key - Hash Key First".to_vec(),
        _ if set == 2 => b"This is a test using a larger than block-size key and a larger than block-size data. The key needs to be hashed before being used by the HMAC algorithm.".to_vec(),
        _ => b"Test Using Larger Than Block-Size Key and Larger Than One Block-Size Data".to_vec(),
    };
    (key, data)
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| i as u8).collect()
}

/// Check line `key`'s value field `k` against `out`.
fn check(m: &BTreeMap<&str, Vec<(&str, &str)>>, key: &str, k: &str, out: &[u8], limit: usize) {
    let f = m.get(key).unwrap_or_else(|| panic!("no line {key}"));
    assert_eq!(printed(f, k).unwrap_or_else(|| panic!("{key}: no {k}")), shown(out, limit), "{key} {k}");
}

#[test]
fn r4_kat_values() {
    let m = r4();
    let million = vec![b'a'; 1_000_000];
    let mut n = 0;
    for h in ["SHA1", "SHA256", "SHA384", "SHA512", "MD5", "MD4", "MD2"] {
        let plain = Kind::Plain(hash(h));
        for (i, input) in KAT_IN.iter().enumerate() {
            check(&m, &format!("kat-plain-{h}-{i}"), "v", &run(plain, &[], &[input.as_bytes()], 0), 512);
            n += 1;
        }
        check(&m, &format!("kat-plain-{h}-million"), "v", &run(plain, &[], &[&million], 0), 512);
        for (set, sname) in ["rfc2202md5", "rfc2202sha1", "rfc4231"].iter().enumerate() {
            for c in 1..=7 {
                let (key, data) = hmac_case(set as u32, c);
                check(&m, &format!("kat-hmac-{h}-{sname}-{c}"), "v", &run(Kind::Hmac(hash(h)), &key, &[&data], 0), 512);
                n += 1;
            }
        }
    }
    // kat-cmac-<bits>-<len>: SP 800-38B's keys and 64-byte message.
    let msg = hex(v::CMAC_SP800_38B[3].1);
    for (bits, row) in [(128, 0), (192, 4), (256, 8)] {
        let key = hex(v::CMAC_SP800_38B[row].0);
        for len in [0, 16, 40, 64] {
            check(&m, &format!("kat-cmac-{bits}-{len}"), "v", &run(Kind::Cmac, &key, &[&msg[..len]], 0), 512);
            n += 1;
        }
    }
    assert_eq!(n, 7 * 9 + 7 * 21 + 12);
}

const X3: [&str; 9] =
    ["SHA3-256", "SHA3-384", "SHA3-512", "SHAKE128", "SHAKE256", "CSHAKE128", "CSHAKE256", "KMAC128", "KMAC256"];

/// The probe's KMAC key (KMAC_samples' 0x40 to 0x5F) for KMAC, none else.
fn x3_key(kind: Kind) -> Vec<u8> {
    if matches!(kind, Kind::Xof(x) if x.kmac()) { (0x40..0x60).collect() } else { Vec::new() }
}

#[test]
fn r4_x3kat_values() {
    let m = r4();
    let million = vec![b'a'; 1_000_000];
    let a3 = [0xA3u8; 200];
    for name in X3 {
        let kind = alg_kind(name, false);
        let key = x3_key(kind);
        let dl = kind.digest_len();
        for (i, input) in KAT_IN.iter().enumerate() {
            check(&m, &format!("x3kat-default-{name}-{i}"), "v", &run(kind, &key, &[input.as_bytes()], dl), 512);
        }
        check(&m, &format!("x3kat-default-{name}-million"), "v", &run(kind, &key, &[&million], dl), 512);
        let xl = if kind.is_xof() { 512 } else { dl };
        check(&m, &format!("x3kat-fips202-{name}-msg0"), "v", &run(kind, &key, &[], xl), 512);
        check(&m, &format!("x3kat-fips202-{name}-msg1600"), "v", &run(kind, &key, &[&a3], xl), 512);
        if let Kind::Xof(x) = kind
            && (x.cshake() || x.kmac())
        {
            let s = if x.cshake() { "Email Signature" } else { "My Tagged Application" };
            let wide: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
            for (dk, len) in [("d4", 4), ("d200", 200)] {
                let data = pattern(len);
                for (sk, sv) in [("none", &b""[..]), ("ascii", s.as_bytes()), ("utf16", &wide[..])] {
                    let out = custom(x, &key, b"", sv, &[&data], dl);
                    check(&m, &format!("x3kat-sp800-185-{name}-{dk}-{sk}"), "v", &out, 512);
                }
            }
        }
        if let Kind::Plain(h) = kind {
            let hm = Kind::Hmac(h);
            let msgs = [
                "Sample message for keylen<blocklen",
                "Sample message for keylen=blocklen",
                "Sample message for keylen>blocklen",
                "Sample message for keylen<blocklen, with truncated tag",
            ];
            for (i, msg) in msgs.iter().enumerate() {
                let key = format!("x3kat-hmac-nist-{name}-{}", i + 1);
                let kl: usize = field(&m[key.as_str()], "keylen").unwrap().parse().unwrap();
                check(&m, &key, "v", &run(hm, &pattern(kl), &[msg.as_bytes()], 0), 512);
            }
            for c in 1..=7 {
                let (k, d) = hmac_case(2, c);
                check(&m, &format!("x3kat-hmac-rfc4231-{name}-{c}"), "v", &run(hm, &k, &[&d], 0), 512);
            }
        }
    }
}

#[test]
fn r4_xof_values() {
    let m = r4();
    for name in X3 {
        let kind = alg_kind(name, false);
        if !kind.is_xof() {
            continue;
        }
        let key = x3_key(kind);
        let dl = kind.digest_len();
        let reference = run(kind, &key, &[b"abc"], 8192);
        assert_eq!(field(&m[format!("x3xof-ref-{name}").as_str()], "fnv").unwrap(), format!("{:#x}", fnv(&reference)));
        for cb in [0, 1, dl - 1, dl, dl + 1, 2 * dl, 200, 512, 4096, 65536, 1 << 20] {
            check(&m, &format!("x3xof-size-{name}-{cb}"), "v", &run(kind, &key, &[b"abc"], cb), 512);
        }
        crate::with_engine!(kind, E => {
            // x3xof-incr: 16 + 16 bytes with DONT_RESET, then 32 without.
            let mut e = E::new(&key);
            e.update(b"abc");
            let mut got = collect(kind, &mut e, true, 16);
            got.extend(collect(kind, &mut e, true, 16));
            got.extend(collect(kind, &mut e, false, 32));
            check(&m, &format!("x3xof-incr-{name}"), "v", &got, 512);
            // x3xof-incr-data: data after a partial output restarts.
            let mut e = E::new(&key);
            e.update(b"abc");
            collect(kind, &mut e, true, 16);
            e.update(b"def");
            check(&m, &format!("x3xof-incr-data-{name}"), "v", &collect(kind, &mut e, false, dl), 512);
        });
        // x3create-secret-<alg>-len<n>: KMAC keyed with the probe's pattern.
        if matches!(kind, Kind::Xof(x) if x.kmac()) {
            for len in [0usize, 1, 4, 16, 32, 64, 136, 168, 200, 256, 1000, 4096] {
                check(
                    &m,
                    &format!("x3create-secret-{name}-len{len}"),
                    "v",
                    &run(kind, &pattern(len), &[b"abc"], dl),
                    512,
                );
            }
            check(&m, &format!("x3create-secret-{name}-none"), "v", &run(kind, &[], &[b"abc"], dl), 512);
        }
    }
}

/// One x3custom object: `steps` applied to a fresh object of `x` (KMAC
/// keyed with the probe's key): `S`/`N` set a string (rebuilding the
/// state), `D` hashes data, `F` takes a final output of the default length.
enum Step<'a> {
    S(&'a [u8]),
    N(&'a [u8]),
    D(&'a [u8]),
    F,
}

fn custom_run(x: Xof, reusable_steps: &[Step]) -> Vec<Vec<u8>> {
    let kind = Kind::Xof(x);
    let key = x3_key(kind);
    let dl = kind.digest_len();
    let (mut n, mut s) = (Vec::new(), Vec::new());
    let mut outs = Vec::new();
    crate::with_engine!(kind, E => {
        let mut e = E::new(&key);
        for step in reusable_steps {
            match step {
                Step::S(v) => {
                    s = v.to_vec();
                    e.customize(&n, &s, &key);
                }
                Step::N(v) => {
                    n = v.to_vec();
                    e.customize(&n, &s, &key);
                }
                Step::D(d) => e.update(d),
                Step::F => {
                    outs.push(collect(kind, &mut e, false, dl));
                    e.reset();
                }
            }
        }
    });
    outs
}

#[test]
fn r4_customization_values() {
    use Step::*;
    let m = r4();
    let p4 = pattern(4);
    for name in ["CSHAKE128", "CSHAKE256", "KMAC128", "KMAC256"] {
        let Kind::Xof(x) = alg_kind(name, false) else { unreachable!() };
        let s: &[u8] = if x.cshake() { b"Email Signature" } else { b"My Tagged Application" };
        let wide: Vec<u8> = core::str::from_utf8(s).unwrap().encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let mut nul = s.to_vec();
        nul.push(0);
        let one = |steps: &[Step]| custom_run(x, steps).remove(0);
        check(&m, &format!("x3custom-before-{name}"), "fin-v", &one(&[S(s), D(&p4), F]), 512);
        check(&m, &format!("x3custom-after-data-{name}"), "fin-v", &one(&[D(&p4), S(s), F]), 512);
        check(&m, &format!("x3custom-twice-{name}"), "fin-v", &one(&[S(b"x"), S(s), D(&p4), F]), 512);
        check(&m, &format!("x3custom-empty-{name}"), "fin-v", &one(&[S(b""), S(b""), D(&p4), F]), 512);
        check(&m, &format!("x3custom-reset-to-empty-{name}"), "fin-v", &one(&[S(s), S(b""), D(&p4), F]), 512);
        let forms = format!("x3custom-forms-{name}");
        check(&m, &forms, "fin-utf16-v", &one(&[S(&wide), D(&p4), F]), 512);
        check(&m, &forms, "fin-with-nul-v", &one(&[S(&nul), D(&p4), F]), 512);
        check(&m, &forms, "fin-v", &one(&[D(&p4), F]), 512);
        let fnk = format!("x3custom-fn-{name}");
        if x.cshake() {
            check(&m, &fnk, "fin-kmac-v", &one(&[N(b"KMAC"), D(&p4), F]), 512);
            check(&m, &fnk, "fin-empty-s-v", &one(&[N(b""), S(s), D(&p4), F]), 512);
        } else {
            // FunctionNameString is refused on KMAC: nothing changes.
            check(&m, &fnk, "fin-kmac-v", &one(&[D(&p4), F]), 512);
            check(&m, &fnk, "fin-empty-s-v", &one(&[S(s), D(&p4), F]), 512);
        }
        let both = custom_run(x, &[S(s), D(&p4), F, D(&p4), F]);
        let af = format!("x3custom-after-finish-{name}");
        check(&m, &af, "fin1-v", &both[0], 512);
        check(&m, &af, "fin2-v", &both[1], 512);
        check(&m, &format!("x3custom-dup-{name}"), "dup-fin-v", &one(&[S(s), D(&p4), F]), 512);
        check(&m, &format!("x3custom-pseudo-{name}"), "fin-v", &one(&[S(s), D(&p4), F]), 512);
        // x3custom-size: S of 1 to 4096 bytes of the pattern (the larger
        // ones come from a buffer earlier families wrote: accepted only).
        let f = &m[format!("x3custom-size-{name}").as_str()];
        let mut fnvs = f.iter().filter(|(k, _)| *k == "fnv").map(|(_, v)| *v);
        for len in [1usize, 255, 256, 257, 1000, 4096] {
            let out = one(&[S(&pattern(len)), D(&p4), F]);
            assert_eq!(fnvs.next().unwrap(), format!("{:#x}", fnv(&out)), "{name} S of {len}");
        }
        assert_eq!(fnvs.count(), 3);
    }
}

#[test]
fn r4_oneshot_values() {
    let m = r4();
    let key16: Vec<u8> = (1..=16).collect();
    for h in ["SHA1", "SHA256", "SHA384", "SHA512", "MD5", "MD4", "MD2"] {
        check(&m, &format!("oneshot-plain-{h}"), "v", &run(Kind::Plain(hash(h)), &[], &[b"abc"], 0), 512);
        let hm = Kind::Hmac(hash(h));
        check(&m, &format!("oneshot-hmac-{h}"), "v", &run(hm, &key16, &[b"abc"], 0), 512);
        check(&m, &format!("oneshot-hmac-{h}"), "v2", &run(hm, &[], &[b"abc"], 0), 512);
    }
    check(&m, "oneshot-plain-AES-CMAC", "v", &run(Kind::Cmac, &key16, &[b"abc"], 0), 512);
    for name in X3 {
        let kind = alg_kind(name, false);
        let key = x3_key(kind);
        let dl = kind.digest_len();
        let f = format!("x3oneshot-sizes-{name}");
        check(&m, &f, "dl-v", &run(kind, &key, &[b"abc"], dl), 96);
        if kind.is_xof() {
            for (k, cb) in [("cb1-v", 1), ("dl+1-v", dl + 1), ("cb200-v", 200)] {
                check(&m, &f, k, &run(kind, &key, &[b"abc"], cb), 96);
            }
        }
        if let Kind::Plain(h) = kind {
            check(&m, &format!("x3oneshot-hmac-{name}"), "dl-v", &run(Kind::Hmac(h), &key16, &[b"abc"], 0), 96);
        }
    }
    // KMAC keyed with key16 (x3oneshot-secret-KMAC*-key16).
    for name in ["KMAC128", "KMAC256"] {
        let kind = alg_kind(name, false);
        check(&m, &format!("x3oneshot-secret-{name}"), "key16-v", &run(kind, &key16, &[b"abc"], kind.digest_len()), 96);
    }
}

#[test]
fn r4_gmac_and_cmac_values() {
    let m = r4();
    let (k, iv, aad, _) = v::GMAC_CAVP[0];
    check(&m, "gmac-cavp", "v", &gmac(&hex(k), &hex(iv), &[&hex(aad)]), 512);
    check(&m, "gmac-dup", "v", &gmac(&hex(k), &hex(iv), &[&hex(aad)]), 512);
    // cmac-key-<n>: the first n bytes of SP 800-38B's AES-256 key over the
    // first 40 bytes of its message; cmac-split-reusable: AES-128, the
    // 64-byte message in four pieces, then the empty message.
    let msg = hex(v::CMAC_SP800_38B[3].1);
    let k256 = hex(v::CMAC_SP800_38B[8].0);
    let k128 = hex(v::CMAC_SP800_38B[0].0);
    for len in [16usize, 24, 32] {
        let out = run(Kind::Cmac, &k256[..len], &[&msg[..40]], 0);
        check(&m, &format!("cmac-key-{len}"), "v", &out, 512);
        check(&m, &format!("cmac-key-hmacflag-{len}"), "v", &out, 512);
    }
    let out = run(Kind::Cmac, &k128, &[&msg[..1], &msg[1..16], &msg[16..33], &msg[33..]], 0);
    check(&m, "cmac-split-reusable", "v", &out, 512);
    check(&m, "cmac-split-reusable", "v-empty", &run(Kind::Cmac, &k128, &[], 0), 512);
}

#[test]
fn place_rules() {
    assert_eq!(ch::place(0, 0, 326, 22), Ok(Place::Heap));
    assert_eq!(ch::place(0, 4, 326, 22), Err(INVALID_PARAMETER));
    assert_eq!(ch::place(0x1001, 0, 326, 22), Err(BUFFER_TOO_SMALL));
    assert_eq!(ch::place(0x1001, 319, 326, 22), Ok(Place::Caller(0x1010)));
}

// ------------------------------------------------------------ the guest fixture

/// `tests/guest-progs/m9_bcrypt_hash.c` embeds r4's lines of the families
/// it replays (all of them since slice 2c), as the awk line above them
/// selects (D592): the copy is the evidence's, verbatim and complete.
#[test]
fn the_hash_fixture_embeds_r4() {
    let c = include_str!("../../../tests/guest-progs/m9_bcrypt_hash.c");
    assert!(!c.contains("$2 !~"), "the awk line excludes lines again: update this test");
    let f = c.split("-v F='").nth(1).expect("awk line").split('\'').next().unwrap();
    let families: Vec<&str> = f.split_whitespace().collect();
    let mut family = "load";
    let mut want = Vec::new();
    for line in R4.lines() {
        let line = line.trim_end_matches('\r');
        let Some(rest) = line.strip_prefix("observe ") else { continue };
        let key = rest.split(' ').next().unwrap();
        if let Some(fam) = key.strip_prefix("begin-") {
            family = fam;
        }
        if families.contains(&family) {
            want.push(rest);
        }
    }
    let begin = "// BEGIN r4\n";
    let a = c.find(begin).expect("BEGIN marker") + begin.len();
    let b = c.find("// END r4").expect("END marker");
    let rows: Vec<String> = c[a..b]
        .lines()
        .filter_map(|l| l.trim().strip_prefix('"').and_then(|l| l.strip_suffix("\",")))
        .map(|l| l.replace("\\\"", "\"").replace("\\\\", "\\"))
        .collect();
    assert_eq!(rows.len(), want.len());
    for (got, want) in rows.iter().zip(&want) {
        assert_eq!(got, want);
    }
    // The families the program runs are the awk line's, in r4's order.
    for fam in &families[1..] {
        assert!(c.contains(&format!("{{\"{fam}\", fam_")), "{fam} not run");
    }
}

/// A CSHAKE or KMAC object's key, N and S block (D592 item 5): the 16-byte
/// header bcrypt.dll writes, then the bytes, which `parts` finds again.
#[test]
fn custom_block_header_and_parts() {
    let mut b = ch::custom::header(3, 2, 1).to_vec();
    assert_eq!(b, [3, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    b.extend_from_slice(b"kkknns");
    assert_eq!(b.len() as u64, ch::custom::size(3, 2, 1));
    assert_eq!(ch::custom::parts(&b), (&b"kkk"[..], &b"nn"[..], &b"s"[..]));
}
