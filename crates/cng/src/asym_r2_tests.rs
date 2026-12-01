//! Host tests of the points native run r2 of `m9_bcrypt_asym_probe`
//! settles (M9 Task 38, D625): RSA flags 0 with a structure as PSS, the
//! recorded key length of odd RSA blobs and of a finalized key, the even
//! modulus, the unvalidated private key, curve25519's public points, and
//! `BCryptDeriveKey`'s SP800_56A_CONCAT hash, size query and TLS_PRF
//! protocols, each against r2's lines (read from the filed stdout).

use crate::asym::rsa::{self, Scheme};
use crate::asym::secret::{self, Kdf};
use crate::asym::{self, Hash, Rng, SetKey, Stage, ecc};
use crate::curves::Id;
use crate::hash::HashAlg;
use crate::kdf::Param;
use crate::prop::Prop;
use crate::status::*;
use std::string::{String, ToString};
use std::vec::Vec;

const R2: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r2-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);

fn r2(key: &str) -> &'static str {
    let p = std::format!("observe {key} ");
    R2.lines().find(|l| l.starts_with(&p)).unwrap_or_else(|| panic!("r2 has no {key}"))
}

fn field<'a>(line: &'a str, name: &str) -> &'a str {
    let p = std::format!("{name}=");
    line.split(' ').find_map(|w| w.strip_prefix(p.as_str())).unwrap_or_else(|| panic!("no {name} in {line}"))
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| std::format!("{x:02x}")).collect()
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| i as u8).collect()
}

fn st(e: Result<(), u32>) -> String {
    std::format!("{:#x}", e.err().unwrap_or(0))
}

fn rsa1024() -> Vec<u8> {
    let b = unhex(field(r2("fixture-rsa1024"), "blob"));
    rsa::import(rsa::Form::Full, &b, true).unwrap().2
}

fn sha256() -> Hash {
    Hash::Plain(HashAlg::Sha256)
}

#[test]
fn flags_zero_with_a_structure_is_pss() {
    // r2 `rsa2-flags0-pss-struct`: the structure's SHA256 and salt 32.
    let m = rsa1024();
    let sig = unhex(field(r2("rsa2-flags0-pss-struct"), "sig"));
    assert_eq!(rsa::verify(&m, Scheme::Pss(sha256(), 32), &pattern(32), &sig), Ok(()));
}

#[test]
fn odd_rsa_blobs_record_the_larger_length() {
    let full = unhex(field(r2("fixture-rsa1024"), "blob"));
    let public = rsa::export(&rsa::import(rsa::Form::Full, &full, true).unwrap().2, rsa::Form::Public).unwrap();
    let put = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    // BitLength 2048 over a 1024-bit modulus (r2 `rsa2-bitlength-above`).
    let mut b = public.clone();
    put(&mut b, 4, 2048);
    let (bits, _, m) = rsa::import(rsa::Form::Public, &b, true).unwrap();
    let l = r2("rsa2-bitlength-above");
    assert_eq!(bits.to_string(), field(l, "keylength"));
    assert_eq!(rsa::modulus_len(&m).to_string(), field(l, "blocklength"));
    let e = rsa::export(&m, rsa::Form::Public).unwrap();
    assert_eq!(e.len().to_string(), field(l, "len"));
    assert_eq!(u32::from_le_bytes(e[4..8].try_into().unwrap()).to_string(), field(l, "bitlength"));
    // A 129-byte modulus with a leading zero (r2 `rsa2-mod-leading-zero`).
    let (ce, cm) = (3usize, 128usize);
    let mut z = public[..24 + ce].to_vec();
    put(&mut z, 12, cm as u32 + 1);
    z.push(0);
    z.extend_from_slice(&public[24 + ce..]);
    let (bits, _, m) = rsa::import(rsa::Form::Public, &z, true).unwrap();
    let l = r2("rsa2-mod-leading-zero");
    assert_eq!(bits.to_string(), field(l, "keylength"));
    let e = rsa::export(&m, rsa::Form::Public).unwrap();
    assert_eq!(e.len().to_string(), field(l, "len"));
    assert_eq!(u32::from_le_bytes(e[12..16].try_into().unwrap()).to_string(), field(l, "cbmod"));
    assert_eq!(field(l, "same-as-original"), if e == public { "yes" } else { "no" });
    // An even modulus verifies nothing (r2 `rsa2-mod-even verify=0xc000a000`);
    // its encryption is a recorded difference (D625 item 3).
    let mut even = public.clone();
    let n = even.len();
    even[n - 1] ^= 1;
    let (_, _, m) = rsa::import(rsa::Form::Public, &even, true).unwrap();
    let mut f = |d: &mut [u8]| {
        d.fill(7);
        0
    };
    let mut rng = Rng::new(&mut f);
    let sig = rsa::sign(&rsa1024(), Scheme::Pkcs1(Some(sha256())), &pattern(32), &mut rng).unwrap();
    assert_eq!(
        st(rsa::verify(&m, Scheme::Pkcs1(Some(sha256())), &pattern(32), &sig)),
        field(r2("rsa2-mod-even"), "verify")
    );
}

#[test]
fn an_unvalidated_private_key_signs_nothing() {
    let full = unhex(field(r2("fixture-rsa1024"), "blob"));
    let m = rsa::import(rsa::Form::Full, &full, true).unwrap().2;
    let mut private = rsa::export(&m, rsa::Form::Private).unwrap();
    let po = 24 + 3 + 128;
    private[po + 63] ^= 2;
    let (_, stage, bad) = rsa::import(rsa::Form::Private, &private, false).unwrap();
    assert_eq!(stage, Stage::Private);
    let l = r2("rsa2-unvalidated-private");
    let mut f = |d: &mut [u8]| {
        d.fill(7);
        0
    };
    let mut rng = Rng::new(&mut f);
    let r = rsa::sign(&bad, Scheme::Pkcs1(Some(sha256())), &pattern(32), &mut rng).map(|_| ());
    assert_eq!(st(r), field(l, "sign"));
    assert_eq!(rsa::export(&bad, rsa::Form::Private).unwrap(), private);
    assert_eq!(field(l, "private-same"), "yes");
}

#[test]
fn a_finalized_key_records_a_new_length() {
    let s = crate::state::State::open(crate::tables::alg_index("RSA").unwrap(), 0);
    let k = asym::Key { stage: Stage::Private, ..asym::generate(&s, 1024, 0).unwrap() };
    let l = r2("rsa2-keylength-after-finalize");
    let set = |v: u32| asym::set_property(&k, Prop::KeyLength, 4, || v, |_| 0, || Ok(Vec::new()));
    assert_eq!(set(2048), Ok(SetKey::FinalBits(2048)));
    assert_eq!(asym::with(k, &SetKey::FinalBits(2048)).bits.to_string(), field(l, "keylength"));
    assert_eq!(std::format!("{:#x}", set(5).err().unwrap()), field(l, "set-5"));
}

#[test]
fn curve25519_points_follow_r2() {
    let l = r2("ecc2-x25519");
    let fx = unhex(field(r2("fixture-ecdh-curve25519"), "blob"));
    // Full private blob: magic, the 221-byte parameters, X, Y, d.
    let x = &fx[4 + 221..4 + 221 + 32];
    let mut q = x.to_vec();
    q.extend_from_slice(&[0; 31]);
    q.push(1);
    assert_eq!(ecc::point_ok(Id::X25519, &q), field(l, "y-nonzero") == "0x0");
    let p_minus_1 = {
        let mut v = [0xffu8; 32];
        v[0] = 0xec;
        v[31] = 0x7f;
        v
    };
    for (k, u) in [
        ("peer-u0-import", [0u8; 32]),
        ("peer-u1-import", {
            let mut v = [0u8; 32];
            v[0] = 1;
            v
        }),
        ("peer-p-minus-1-import", p_minus_1),
    ] {
        let mut q = u.to_vec();
        q.extend_from_slice(&[0; 32]);
        assert_eq!(if ecc::point_ok(Id::X25519, &q) { "0x0" } else { "0xc000000d" }, field(l, k), "{k}");
    }
}

/// A `BCryptDeriveKey` over Z with (type, bytes) parameters.
fn derive(kdf: Kdf, items: &[(u32, &[u8])], cb: u32, z: &[u8], concat: HashAlg) -> Result<Vec<u8>, u32> {
    let params: Vec<(u32, Param)> = items
        .iter()
        .enumerate()
        .map(|(i, (t, b))| (*t, Param { cb: b.len() as u32, addr: 0x1000 * (i as u64 + 1) }))
        .collect();
    let mut read = |p: Param, i: usize| {
        let b = items[(p.addr / 0x1000 - 1) as usize].1;
        if 2 * i + 1 < b.len() { u16::from_le_bytes([b[2 * i], b[2 * i + 1]]) } else { 0 }
    };
    let mut int = |p: Param| u32::from_le_bytes(items[(p.addr / 0x1000 - 1) as usize].1[..4].try_into().unwrap());
    let plan = secret::plan(kdf, &params, 0, cb == 0, cb, z.len() as u32, concat, false, &mut read, &mut int)?;
    let mut out = std::vec![0u8; plan.out_len as usize];
    if cb != 0 {
        secret::run(&plan, z, items, &mut out);
    }
    Ok(out)
}

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(|u| u.to_le_bytes()).collect()
}

#[test]
fn concat_hashes_by_the_secret_and_tls_1_3_runs_tls_1_2() {
    use secret::ty;
    let raw = unhex(field(r2("derive-secret"), "raw"));
    let z: Vec<u8> = raw.iter().rev().copied().collect();
    let other: [(u32, &[u8]); 3] =
        [(ty::ALGORITHMID, b"\x01\x02"), (ty::PARTYUINFO, b"UUU"), (ty::PARTYVINFO, b"VVVV")];
    fn with<'a>(other: &[(u32, &'a [u8])], h: Option<&'a [u8]>) -> Vec<(u32, &'a [u8])> {
        let mut v: Vec<(u32, &[u8])> = other.to_vec();
        if let Some(h) = h {
            v.insert(0, (secret::ty::HASH_ALGORITHM, h));
        }
        v
    }
    let s512 = wide("SHA512");
    let s1 = wide("SHA1");
    let out = |k: &str| field(r2(k), "out").to_string();
    assert_eq!(
        hex(&derive(Kdf::Concat, &with(&other, None), 32, &z, HashAlg::Sha256).unwrap()),
        out("derive2-concat-no-hash")
    );
    assert_eq!(
        hex(&derive(Kdf::Concat, &with(&other, Some(&s512)), 32, &z, HashAlg::Sha256).unwrap()),
        out("derive2-concat-sha512-32")
    );
    assert_eq!(
        hex(&derive(Kdf::Concat, &with(&other, Some(&s1)), 16, &z, HashAlg::Sha256).unwrap()),
        out("derive2-concat-sha1-16")
    );
    assert_eq!(
        hex(&derive(Kdf::Concat, &with(&other, None), 100, &z, HashAlg::Sha256).unwrap()),
        out("derive2-concat-out100")
    );
    let q = derive(Kdf::Concat, &with(&other, None), 0, &z, HashAlg::Sha256).unwrap();
    assert_eq!(q.len().to_string(), field(r2("derive2-concat-query"), "res"));
    for (k, h) in [("derive2-concat-p384-no-hash", HashAlg::Sha384), ("derive2-concat-p521-no-hash", HashAlg::Sha512)] {
        let l = r2(k);
        let zz: Vec<u8> = unhex(field(l, "raw")).into_iter().rev().collect();
        let n: u32 = field(l, "res").parse().unwrap();
        assert_eq!(hex(&derive(Kdf::Concat, &with(&other, None), n, &zz, h).unwrap()), field(l, "out"), "{k}");
    }
    // TLS_PRF with protocol 0x0304 (r2 `derive2-tlsprf-tls13`).
    let seed = pattern(64);
    let proto = 0x0304u32.to_le_bytes();
    let items: [(u32, &[u8]); 3] =
        [(ty::TLS_PRF_LABEL, b"master secret"), (ty::TLS_PRF_SEED, &seed), (ty::TLS_PRF_PROTOCOL, &proto)];
    assert_eq!(hex(&derive(Kdf::TlsPrf, &items, 48, &z, HashAlg::Sha256).unwrap()), out("derive2-tlsprf-tls13"));
    // A hash name whose NUL lies past the buffer (r2 `derive2-list hash-no-nul`).
    let no_nul = &wide("SHA256")[..12];
    assert_eq!(
        derive(Kdf::Hash, &[(ty::HASH_ALGORITHM, no_nul)], 32, &z, HashAlg::Sha256).err(),
        Some(INVALID_PARAMETER)
    );
}
