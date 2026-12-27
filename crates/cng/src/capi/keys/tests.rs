//! Session keys against published vectors: FIPS 197 and SP 800-38A (AES),
//! FIPS 81 (DES), SP 800-67's keying, RFC 2268 (RC2), RFC 6229 (RC4), and
//! `CryptDeriveKey`'s steps as Learn states them, computed here with the
//! hash crates directly.

use super::*;
use std::format;
use std::string::String;
use std::vec::Vec;

fn unhex(s: &str) -> Vec<u8> {
    let d: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    d.chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect()
}

const NO: &[u8; 11] = &[0; 11];
const STRONG_P: usize = STRONG_PROVIDER;
/// What Windows Server 2025 says of its providers (native run 51923981536).
const NATIVE: &str =
    include_str!("../../../../../docs/m11-evidence/base-api-waves/r1/probes/m11_waves_token_probe-stdout.txt");

fn key(alg: u32, k: &str, flags: u32) -> Session {
    Session::new(AES_PROVIDER, alg, &unhex(k), flags, NO).unwrap()
}

fn both(s: &mut Session, plain: &str, cipher: &str) {
    let (p, c) = (unhex(plain), unhex(cipher));
    let mut d = p.clone();
    s.reset();
    s.run(Dir::Encrypt, &mut d).unwrap();
    assert_eq!(d, c);
    s.reset();
    s.run(Dir::Decrypt, &mut d).unwrap();
    assert_eq!(d, p);
}

#[test]
fn aes_modes_of_sp_800_38a() {
    let plain = "6bc1bee22e409f96e93d7e117393172a ae2d8a571e03ac9c9eb76fac45af8e51";
    let iv = unhex("000102030405060708090a0b0c0d0e0f");
    let mut k = key(CALG_AES_128, "2b7e151628aed2a6abf7158809cf4f3c", 0);
    k.set_param(KP_IV, &iv).unwrap();
    // F.2.1.
    both(&mut k, plain, "7649abac8119b246cee98e9b12e9197d 5086cb9b507219ee95db113a917678b2");
    // F.1.1.
    k.set_param(KP_MODE, &2u32.to_le_bytes()).unwrap();
    both(&mut k, plain, "3ad77bb40d7a3660a89ecaf32466ef97 f5d3d58503b9699de785895a96fdbaaf");
    // F.3.7, CFB8's first bytes.
    k.set_param(KP_MODE, &4u32.to_le_bytes()).unwrap();
    both(&mut k, "6bc1bee22e409f96e93d7e117393172aae2d", "3b79424c9c0dd436bace9e0ed4586a4f32b9");
    // F.2.5.
    let mut k = key(CALG_AES_256, "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4", 0);
    k.set_param(KP_IV, &iv).unwrap();
    both(&mut k, plain, "f58c4c04d6e5f1ba779eabfb5f7bfbd6 9cfc4e967edb808d679f777bc6702c7d");
    // The chain goes on from one call to the next.
    let mut d = unhex(plain);
    k.reset();
    let (a, b) = d.split_at_mut(16);
    k.run(Dir::Encrypt, a).unwrap();
    k.run(Dir::Encrypt, b).unwrap();
    assert_eq!(d[16..], unhex("9cfc4e967edb808d679f777bc6702c7d"));
}

#[test]
fn des_rc2_and_rc4_vectors() {
    // FIPS 81, table B1 and C1: "Now is the time for all ".
    let mut k = key(CALG_DES, "0123456789abcdef", 0);
    let plain = "4e6f772069732074 68652074696d6520 666f7220616c6c20";
    k.set_param(KP_MODE, &2u32.to_le_bytes()).unwrap();
    both(&mut k, plain, "3fa40e8a984d4815 6a271787ab8883f9 893d51ec4b563b53");
    k.set_param(KP_MODE, &1u32.to_le_bytes()).unwrap();
    k.set_param(KP_IV, &unhex("1234567890abcdef")).unwrap();
    both(&mut k, plain, "e5c7cdde872bf27c 43e934008c389c0f 683788499a7c05f6");
    // Three equal keys are single DES (SP 800-67, keying option 3).
    let mut k = key(CALG_3DES, "0123456789abcdef0123456789abcdef0123456789abcdef", 0);
    both(&mut k, "4e6f772069732074", "3fa40e8a984d4815");
    let mut k = key(CALG_3DES_112, "0123456789abcdef0123456789abcdef", 0);
    both(&mut k, "4e6f772069732074", "3fa40e8a984d4815");
    // RFC 2268, section 5: key, effective bits, plaintext, ciphertext.
    for (key_hex, bits, p, c) in [
        ("0000000000000000", 63u32, "0000000000000000", "ebb773f993278eff"),
        ("ffffffffffffffff", 64, "ffffffffffffffff", "278b27e42e2f0d49"),
        ("3000000000000000", 64, "1000000000000001", "30649edf9be7d2c2"),
        ("88", 64, "0000000000000000", "61a8a244adacccf0"),
        ("88bca90e90875a7f0f79c384627bafb2", 128, "0000000000000000", "2269552ab0f85ca6"),
        (
            "88bca90e90875a7f0f79c384627bafb216f80a6f85920584c42fceb0be255daf1e",
            129,
            "0000000000000000",
            "5b78d3a43dfff1f1",
        ),
    ] {
        let mut k = key(CALG_RC2, key_hex, CRYPT_NO_SALT);
        k.set_param(KP_EFFECTIVE_KEYLEN, &bits.to_le_bytes()).unwrap();
        both(&mut k, p, c);
    }
    // RFC 6229: a 40-bit key without salt, a 128-bit one, and that a call
    // goes on where the last stopped until the message ends.
    let mut k = key(CALG_RC4, "0102030405", CRYPT_NO_SALT);
    both(&mut k, "00000000000000000000000000000000", "b2396305f03dc027ccc3524a0a1118a8");
    let mut k = key(CALG_RC4, "0102030405060708090a0b0c0d0e0f10", 0);
    let mut d = [0u8; 16];
    k.run(Dir::Encrypt, &mut d[..3]).unwrap();
    let mut copy = k.clone();
    k.run(Dir::Encrypt, &mut d[3..]).unwrap();
    let mut rest = [0u8; 13];
    copy.run(Dir::Encrypt, &mut rest).unwrap();
    assert_eq!(rest, d[3..]);
    assert_eq!(d[..], unhex("9ac7cc9a609d1ef7b2932899cde41b97"));
}

#[test]
fn salts() {
    // A 40-bit key has 11 zero bytes of salt: the 128-bit key they make.
    let mut a = key(CALG_RC4, "0102030405", 0);
    let mut b = key(CALG_RC4, "01020304050000000000000000000000", 0);
    let (mut x, mut y) = ([0u8; 20], [0u8; 20]);
    a.run(Dir::Encrypt, &mut x).unwrap();
    b.run(Dir::Encrypt, &mut y).unwrap();
    assert_eq!(x, y);
    assert_eq!(a.param(KP_SALT).unwrap().len, 11);
    assert_eq!(b.param(KP_SALT).unwrap().len, 0);
    assert_eq!(key(CALG_RC4, "0102030405", CRYPT_NO_SALT).param(KP_SALT).unwrap().len, 0);
    assert_eq!(key(CALG_RC4, "01020304050607", 0).param(KP_SALT).unwrap().len, 0);
    // Set by KP_SALT (as long as it is) or KP_SALT_EX (any).
    a.set_param(KP_SALT, &[7; 11]).unwrap();
    assert_eq!(a.set_param(KP_SALT, &[7; 10]), Err(NTE_BAD_DATA));
    a.set_salt(&[9; 3]).unwrap();
    assert_eq!(a.param(KP_SALT).unwrap().as_slice(), &[9; 3]);
    assert_eq!(a.set_salt(&[0; 17]), Err(NTE_BAD_DATA));
    assert_eq!(key(CALG_DES, "0123456789abcdef", 0).set_salt(&[1]), Err(NTE_BAD_TYPE));
}

/// The RC2 and RC4 keys of native run 51923981536 (`provider-keys`), by
/// provider, length and salt flag: every derived key's lengths, salt and first
/// block, and the length of every generated key's salt.
#[test]
fn salts_of_the_native_run() {
    use digest::Digest;
    let section = NATIVE.split("[provider-keys]").nth(1).unwrap().split("[services]").next().unwrap();
    let hash = md5::Md5::digest(b"what the key is made of");
    let bytes = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
    let mut seen = 0;
    for (p, (name, _)) in PROVIDERS.iter().enumerate() {
        let part = section.split("-- ").find(|s| s.starts_with(name)).unwrap();
        let lines: Vec<&str> = part.lines().map(str::trim_end).collect();
        for (alg_name, alg) in [("RC2", CALG_RC2), ("RC4", CALG_RC4)] {
            for (length, bits) in [("40 bits", 40), ("no length", 0)] {
                for (flag, flags) in [
                    ("no flag", 0),
                    ("CRYPT_CREATE_SALT", CRYPT_CREATE_SALT),
                    ("CRYPT_NO_SALT", CRYPT_NO_SALT),
                    ("both", CRYPT_CREATE_SALT | CRYPT_NO_SALT),
                ] {
                    let of = |call: &str| {
                        let head = format!("{call} {alg_name}, {length}, {flag}: 1 error 12345");
                        let at = lines.iter().position(|l| *l == head).unwrap();
                        lines[at + 1..].iter().take_while(|l| l.starts_with("  ")).copied().collect::<Vec<_>>()
                    };
                    let flags = flags | bits << 16;
                    let mut k = Session::derive(p, alg, flags, CALG_MD5, &hash).unwrap();
                    let salt = k.param(KP_SALT).unwrap();
                    let mut b = *b"12345678";
                    let effective = match k.param(KP_EFFECTIVE_KEYLEN) {
                        Ok(v) => format!("1 error 12345, {}", u32::from_le_bytes(v.as_slice().try_into().unwrap())),
                        Err(e) => format!("0 error {e}, 0"),
                    };
                    let keylen = k.key().len() * 8;
                    k.run(Dir::Encrypt, &mut b).unwrap();
                    let got = [
                        format!("  KP_KEYLEN: 1 error 12345, {keylen}"),
                        format!("  KP_EFFECTIVE_KEYLEN: {effective}"),
                        format!("  KP_SALT: 1 error 12345, {} bytes {}", salt.len, bytes(salt.as_slice())),
                        format!("  encrypts: 1 error 12345, 8 bytes {}", bytes(&b)),
                    ];
                    let got: Vec<&str> = got.iter().map(|l| l.trim_end()).collect();
                    assert_eq!(got, of("CryptDeriveKey"), "{name}");
                    let k = Session::generate(p, alg, flags, |b| b.fill(3)).unwrap();
                    let n = k.param(KP_SALT).unwrap().len;
                    assert!(of("CryptGenKey").contains(&&*format!("  KP_SALT: 1 error 12345, {n} bytes")));
                    seen += 1;
                }
            }
        }
    }
    assert_eq!(seen, 64);
}

#[test]
fn lengths_by_provider() {
    let l = |p, a, b| key_bytes(p, a, b);
    assert_eq!(l(BASE_PROVIDER, CALG_RC4, 0), Ok(5));
    assert_eq!(l(BASE_PROVIDER, CALG_RC2, 56), Ok(7));
    assert_eq!(l(BASE_PROVIDER, CALG_RC2, 128), Err(NTE_BAD_FLAGS));
    assert_eq!(l(BASE_PROVIDER, CALG_3DES, 0), Err(NTE_BAD_ALGID));
    assert_eq!(l(STRONG_P, CALG_RC4, 0), Ok(16));
    assert_eq!(l(STRONG_P, CALG_RC4, 41), Err(NTE_BAD_FLAGS));
    assert_eq!(l(STRONG_P, CALG_RC4, 32), Err(NTE_BAD_FLAGS));
    assert_eq!(l(STRONG_P, CALG_AES_128, 0), Err(NTE_BAD_ALGID));
    assert_eq!(l(AES_PROVIDER, CALG_AES_192, 0), Ok(24));
    assert_eq!(l(AES_PROVIDER, CALG_AES_192, 128), Err(NTE_BAD_FLAGS));
    for b in [0, 56, 64] {
        assert_eq!(l(STRONG_P, CALG_DES, b), Ok(8));
    }
    assert_eq!(l(STRONG_P, CALG_DES, 40), Err(NTE_BAD_FLAGS));
    assert_eq!(l(STRONG_P, CALG_3DES, 168), Ok(24));
    assert_eq!(l(STRONG_P, CALG_3DES_112, 0), Ok(16));
    // Hashes and RSA are no session keys.
    assert_eq!(l(STRONG_P, CALG_SHA1, 0), Err(NTE_BAD_ALGID));
    assert_eq!(l(STRONG_P, CALG_RSA_KEYX, 0), Err(NTE_BAD_ALGID));
    assert_eq!(l(STRONG_P, 0, 0), Err(NTE_BAD_ALGID));
    let r = |p, b| rsa_bits(p, CALG_RSA_KEYX, b);
    assert_eq!((r(0, 0), r(2, 0), r(2, 2048)), (Ok(512), Ok(1024), Ok(2048)));
    for p in 0..4 {
        // Native run 51923981536, `provider-keys`.
        for alg in [CALG_RSA_KEYX, CALG_RSA_SIGN] {
            assert_eq!([384, 392, 512, 520].map(|b| rsa_bits(p, alg, b)), [Ok(384), Ok(392), Ok(512), Ok(520)]);
            assert_eq!([256, 376].map(|b| rsa_bits(p, alg, b)), [Err(NTE_BAD_FLAGS); 2]);
        }
        for b in [1, 513, 16392, 0xFFFF] {
            assert_eq!(r(p, b), Err(NTE_BAD_FLAGS));
        }
    }
    assert_eq!((r(0, 1032), rsa_bits(0, CALG_RSA_SIGN, 1032)), (Err(NTE_BAD_FLAGS), Ok(1032)));
    assert_eq!(rsa_bits(0, 0x2203, 1024), Err(NTE_BAD_ALGID));
    assert_eq!(check_flags(0x0080_0001, true, true), Ok(()));
    assert_eq!(check_flags(0x20, false, false), Err(NTE_BAD_FLAGS));
    assert_eq!(check_flags(CRYPT_USER_PROTECTED, true, true), Err(NTE_SILENT_CONTEXT));
    assert_eq!(check_flags(CRYPT_USER_PROTECTED, false, true), Err(ERROR_NOT_SUPPORTED));
    // Native run 52106714478: an RC4 key on a silent context.
    assert_eq!(check_flags(CRYPT_USER_PROTECTED, true, false), Ok(()));
}

#[test]
fn generated_keys() {
    let k = Session::generate(STRONG_P, CALG_3DES, CRYPT_EXPORTABLE, |b| {
        b.iter_mut().enumerate().for_each(|(i, x)| *x = i as u8 * 11)
    })
    .unwrap();
    assert_eq!(k.key().len(), 24);
    assert!(k.key().iter().all(|b| b.count_ones() % 2 == 1), "odd parity");
    assert!(k.permits(PERM_EXPORT));
    assert!(!Session::generate(STRONG_P, CALG_RC4, 0, |_| {}).unwrap().permits(PERM_EXPORT));
}

#[test]
fn derived_keys_follow_learns_steps() {
    use digest::Digest;
    let sha1 = sha1::Sha1::digest(b"password");
    // The first bytes of the value, and the salt from the ones after.
    let k = Session::derive(BASE_PROVIDER, CALG_RC4, 40 << 16 | CRYPT_CREATE_SALT, CALG_SHA1, &sha1).unwrap();
    assert_eq!(k.key(), &sha1[..5]);
    assert_eq!(k.param(KP_SALT).unwrap().as_slice(), &sha1[5..16]);
    // 3DES from SHA-1: the two padded hashes.
    let step = |pad: u8| {
        let mut b = [pad; 64];
        b.iter_mut().zip(sha1.iter()).for_each(|(b, v)| *b ^= v);
        sha1::Sha1::digest(b)
    };
    let both: Vec<u8> = step(0x36).iter().chain(step(0x5C).iter()).copied().collect();
    let k = Session::derive(STRONG_P, CALG_3DES, 0, CALG_SHA1, &sha1).unwrap();
    assert!(k.key().iter().zip(&both).all(|(k, b)| k ^ b < 2 && k.count_ones() % 2 == 1), "odd parity");
    // AES-128 expands though SHA-1 is long enough; from SHA-256 it does not.
    let k = Session::derive(AES_PROVIDER, CALG_AES_128, 0, CALG_SHA1, &sha1).unwrap();
    assert_eq!(k.key(), &both[..16]);
    let sha2 = sha2::Sha256::digest(b"password");
    let k = Session::derive(AES_PROVIDER, CALG_AES_256, 0, CALG_SHA_256, &sha2).unwrap();
    assert_eq!(k.key(), &sha2[..]);
}

#[test]
fn parameters() {
    let mut k = key(CALG_RC2, "00112233445566778899aabbccddeeff", 0);
    let get = |k: &Session, p| k.param(p).map(|v| le(v.as_slice()));
    fn le(b: &[u8]) -> u64 {
        b.iter().rev().fold(0, |a, &x| a << 8 | u64::from(x))
    }
    assert_eq!(get(&k, KP_ALGID), Ok(u64::from(CALG_RC2)));
    assert_eq!(get(&k, KP_BLOCKLEN), Ok(64));
    assert_eq!(get(&k, KP_KEYLEN), Ok(128));
    assert_eq!(get(&k, KP_MODE), Ok(1));
    assert_eq!(get(&k, KP_PADDING), Ok(1));
    assert_eq!(get(&k, KP_EFFECTIVE_KEYLEN), Ok(128));
    assert_eq!(get(&k, KP_IV), Ok(0));
    assert_eq!(k.param(77), Err(NTE_BAD_TYPE));
    // OFB: native run 52106714478.
    for mode in [3u32, 5, 0] {
        assert_eq!(k.set_param(KP_MODE, &mode.to_le_bytes()), Err(ERROR_INTERNAL_ERROR), "{mode}");
    }
    for (p, v) in [(KP_PADDING, 2u32), (KP_MODE_BITS, 16), (KP_EFFECTIVE_KEYLEN, 0), (KP_EFFECTIVE_KEYLEN, 1025)] {
        assert_eq!(k.set_param(p, &v.to_le_bytes()), Err(NTE_BAD_DATA), "{p} {v}");
    }
    assert_eq!(k.set_param(KP_ALGID, &[0; 4]), Err(NTE_BAD_TYPE));
    assert_eq!(k.set_param(KP_IV, &[0; 7]), Err(NTE_BAD_DATA));
    // The export right cannot be given to a key made without it.
    assert_eq!(k.set_param(KP_PERMISSIONS, &4u32.to_le_bytes()), Err(NTE_BAD_DATA));
    k.set_param(KP_PERMISSIONS, &1u32.to_le_bytes()).unwrap();
    assert!(k.permits(PERM_ENCRYPT) && !k.permits(PERM_DECRYPT));
    let r = key(CALG_RC4, "0102030405", 0);
    assert_eq!((get(&r, KP_BLOCKLEN), get(&r, KP_MODE)), (Ok(0), Err(NTE_BAD_TYPE)));
    assert_eq!(get(&r, KP_EFFECTIVE_KEYLEN), Err(NTE_BAD_KEY));
    let mut b = Session::new(BASE_PROVIDER, CALG_RC2, &[1; 5], 0, NO).unwrap();
    assert_eq!(b.set_param(KP_EFFECTIVE_KEYLEN, &41u32.to_le_bytes()), Err(NTE_BAD_DATA));
    assert_eq!(Session::new(0, CALG_RC2, &[], 0, NO).err(), Some(NTE_BAD_LEN));
    assert_eq!(Session::new(0, CALG_RC2, &[0; MAX_KEY + 1], 0, NO).err(), Some(NTE_BAD_LEN));
    // A key too long for its cipher (an HMAC key) encrypts nothing.
    let mut h = Session::new(2, CALG_RC2, &[1; 200], 0, NO).unwrap();
    assert_eq!(h.run(Dir::Encrypt, &mut [0; 8]), Err(NTE_BAD_KEY));
    let mut h = Session::new(2, CALG_RC2, &[1; 300], 0, NO).unwrap();
    assert_eq!(h.run(Dir::Encrypt, &mut [0; 8]), Err(NTE_BAD_KEY));
}

#[test]
fn padding() {
    let mut b = [0xAA; 8];
    pad(&mut b, 5);
    assert_eq!(b[5..], [3, 3, 3]);
    assert_eq!(unpad(&b), Ok(5));
    pad(&mut b, 0);
    assert_eq!((b, unpad(&b)), ([8; 8], Ok(0)));
    for last in [0, 9, 0xFF] {
        b[7] = last;
        assert_eq!(unpad(&b), Err(NTE_BAD_DATA));
    }
    assert_eq!(unpad(&[1, 1, 1, 1, 1, 1, 2, 3]), Err(NTE_BAD_DATA));
    assert_eq!(unpad(&[]), Err(NTE_BAD_DATA));
    // The length asked for is the program's.
    for (n, block, out) in [(0, 8, 8), (7, 8, 8), (8, 8, 16), (15, 16, 16), (u32::MAX, 0, u32::MAX)] {
        assert_eq!(padded_len(n, block), Ok(out), "{n} {block}");
    }
    assert_eq!(padded_len(0xFFFF_FFF7, 8), Ok(0xFFFF_FFF8));
    for (n, block) in [(0xFFFF_FFF8, 8), (0xFFFF_FFF0, 16), (u32::MAX, 8), (u32::MAX, 16)] {
        assert_eq!(padded_len(n, block), Err(ERROR_INTERNAL_ERROR), "{n:#x} {block}");
    }
}

/// Every provider's list is the one Windows Server 2025 gives, line by line
/// (native run 51923981536).
#[test]
fn providers_algorithms() {
    let section = NATIVE.split("[providers]").nth(1).unwrap().split("[provider-keys]").next().unwrap();
    for (p, (name, _)) in PROVIDERS.iter().enumerate() {
        let part = section.split("-- ").find(|s| s.starts_with(name)).unwrap();
        let lines = |head: &str| part.lines().filter(|l| l.starts_with(head)).map(str::trim_end).collect::<Vec<_>>();
        let list = || (0..).map_while(|i| provider_algs(p, i));
        let short = list().map(|a| {
            let n = a.name.len() + 1;
            format!("PP_ENUMALGS: 1 error 12345, 32 bytes: {:x}, {} bits, name {n} \"{}<0>\"", a.alg, a.bits, a.name)
        });
        let mut short: Vec<String> = short.collect();
        short.push("PP_ENUMALGS: 0 error 259".into());
        assert_eq!(short, lines("PP_ENUMALGS: "));
        let long = list().map(|a| {
            format!(
                "PP_ENUMALGS_EX: 1 error 12345, 88 bytes: {:x}, default {}, {} to {} bits, protocols {:x}, name {} \"{}<0>\", long name {} \"{}<0>\"",
                a.alg, a.bits, a.min, a.max, a.protocols, a.name.len() + 1, a.name, a.long.len() + 1, a.long
            )
        });
        let mut long: Vec<String> = long.collect();
        long.push("PP_ENUMALGS_EX: 0 error 259".into());
        assert_eq!(long, lines("PP_ENUMALGS_EX: "));
    }
}
