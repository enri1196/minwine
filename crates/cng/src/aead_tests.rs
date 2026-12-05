//! Host tests of the authenticated modes, the opaque blobs and the CFB
//! key-encryption key (M9 Task 37 slice 2b, D612 item 2, D614): the
//! published vectors (copied from the documents named beside each, the
//! values extracted from their text: `target/m9/task-37/s2/vectors.txt`),
//! the compositions against the `aes-gcm` and `ccm` crates in odd-sized
//! chained pieces, tampered tags, and runs r1's and r2's lines.

use crate::aead::{self, Call, Info, Mode, Run};
use crate::cipher::{self as cc, Cipher, Dir, Key};
use crate::hash_tests::hex;
use crate::state::{self, CBC, CFB, ECB, GCM, NA, State};
use crate::status::*;
use std::vec::Vec;

const R2: &str = include_str!(
    "../../../docs/m9-evidence/task37-bcrypt-key-r2-windows/m9_bcrypt_key_probe/m9_bcrypt_key_probe-stdout.txt"
);

fn r2(key: &str) -> &'static str {
    let p = std::format!("observe {key} ");
    R2.lines().find(|l| l.starts_with(&p)).unwrap_or_else(|| panic!("r2 has no {key}"))
}

fn field<'a>(line: &'a str, name: &str) -> &'a str {
    let p = std::format!("{name}=");
    line.split(' ').find_map(|w| w.strip_prefix(p.as_str())).unwrap_or_else(|| panic!("no {name} in {line}"))
}

/// The value after `name=` inside a `:`-separated chained-call field.
fn sub<'a>(f: &'a str, name: &str) -> &'a str {
    let p = std::format!("{name}=");
    f.split(':').find_map(|w| w.strip_prefix(p.as_str())).unwrap_or_else(|| panic!("no {name} in {f}"))
}

const ONE: Run = Run { size: 0, query: false, chained: false, cont: false, absorb_aad: true };

/// (name, key, nonce, aad, plaintext, ciphertext, tag), copied from the
/// GCM specification (McGrew and Viega, revised), Appendix B, test cases
/// 1 to 5, 13 and 14 (docs/gcm-spec.txt lines 1326-1773).
#[rustfmt::skip]
const GCM_SPEC: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
    ("tc1", "00000000000000000000000000000000", "000000000000000000000000", "", "", "", "58e2fccefa7e3061367f1d57a4e7455a"),
    ("tc2", "00000000000000000000000000000000", "000000000000000000000000", "", "00000000000000000000000000000000", "0388dace60b6a392f328c2b971b2fe78", "ab6e47d42cec13bdf53a67b21257bddf"),
    ("tc3", "feffe9928665731c6d6a8f9467308308", "cafebabefacedbaddecaf888", "", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b391aafd255", "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e091473f5985", "4d5c2af327cd64a62cf35abd2ba6fab4"),
    ("tc4", "feffe9928665731c6d6a8f9467308308", "cafebabefacedbaddecaf888", "feedfacedeadbeeffeedfacedeadbeefabaddad2", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39", "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e091", "5bc94fbc3221a5db94fae95ae7121a47"),
    ("tc5", "feffe9928665731c6d6a8f9467308308", "cafebabefacedbad", "feedfacedeadbeeffeedfacedeadbeefabaddad2", "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39", "61353b4c2806934a777ff51fa22a4755699b2a714fcdc6f83766e5f97b6c742373806900e49f24b22b097544d4896b424989b5e1ebac0f07c23f4598", "3612d2e79e3b0785561be14aaca2fccb"),
    ("tc13", "0000000000000000000000000000000000000000000000000000000000000000", "000000000000000000000000", "", "", "", "530f8afbc74536b9a963b4f1c4cb738b"),
    ("tc14", "0000000000000000000000000000000000000000000000000000000000000000", "000000000000000000000000", "", "00000000000000000000000000000000", "cea7403d4d606b6e074ec5d3baf39d18", "d0d1c8a799996bf0265b98b5d48ab919"),
];

#[test]
fn gcm_spec_vectors_and_tampering() {
    for &(name, k, n, a, p, c, t) in GCM_SPEC {
        let (k, n, a, p, c, t) = (hex(k), hex(n), hex(a), hex(p), hex(c), hex(t));
        let mut d = p.clone();
        let mut st = aead::GcmState::default();
        let tag = aead::gcm(&k, &n, &a, &ONE, Dir::Encrypt, &mut st, &mut d, None).unwrap();
        assert_eq!((d.clone(), tag.to_vec()), (c.clone(), t.clone()), "{name}");
        // Decryption, with the full tag and its 12-byte prefix.
        for len in [16usize, 12] {
            let mut d = c.clone();
            aead::gcm(&k, &n, &a, &ONE, Dir::Decrypt, &mut st, &mut d, Some(&t[..len])).unwrap();
            assert_eq!(d, p, "{name}");
        }
        // A changed tag, ciphertext or AAD byte: STATUS_AUTH_TAG_MISMATCH,
        // the output cleared (D614 item 5).
        let mut bad = t.clone();
        bad[0] ^= 1;
        let mut d = c.clone();
        assert_eq!(aead::gcm(&k, &n, &a, &ONE, Dir::Decrypt, &mut st, &mut d, Some(&bad)), Err(cc::AUTH_TAG_MISMATCH));
        assert!(d.iter().all(|&b| b == 0), "{name}");
        if !c.is_empty() {
            let mut d = c.clone();
            d[0] ^= 1;
            assert!(aead::gcm(&k, &n, &a, &ONE, Dir::Decrypt, &mut st, &mut d, Some(&t)).is_err());
        }
        if !a.is_empty() {
            let mut a2 = a.clone();
            a2[0] ^= 1;
            let mut d = c.clone();
            assert!(aead::gcm(&k, &n, &a2, &ONE, Dir::Decrypt, &mut st, &mut d, Some(&t)).is_err());
        }
    }
}

/// SP 800-38C Appendix C, examples C.1 to C.4 (docs/sp800-38c.txt lines
/// 997-1142): key, nonce, AAD (C.4: the bytes 00..ff repeated to 65536,
/// as the document states), plaintext, ciphertext, and the tag Windows
/// returns (the last Tlen bytes of the document's C, the encrypted MAC).
#[rustfmt::skip]
const CCM: &[(&str, &str, &str, usize, &str, &str, &str)] = &[
    ("c1", "404142434445464748494a4b4c4d4e4f", "10111213141516", 8, "20212223", "7162015b", "4dac255d"),
    ("c2", "404142434445464748494a4b4c4d4e4f", "1011121314151617", 16, "202122232425262728292a2b2c2d2e2f", "d2a1f0e051ea5f62081a7792073d593d", "1fc64fbfaccd"),
    ("c3", "404142434445464748494a4b4c4d4e4f", "101112131415161718191a1b", 20, "202122232425262728292a2b2c2d2e2f3031323334353637", "e3b201a9f5b71a7a9b1ceaeccd97e70b6176aad9a4428aa5", "484392fbc1b09951"),
    ("c4", "404142434445464748494a4b4c4d4e4f", "101112131415161718191a1b1c", 65536, "202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f", "69915dad1e84c6376a68c2967e4dab615ae0fd1faec44cc484828529463ccf72", "b4ac6bec93e8598e7f0dadbcea5b"),
];

#[test]
fn ccm_vectors_and_tampering() {
    for &(name, k, n, alen, p, c, t) in CCM {
        let (k, n, p, c, t) = (hex(k), hex(n), hex(p), hex(c), hex(t));
        let a: Vec<u8> = (0..alen).map(|i| i as u8).collect();
        let mut d = p.clone();
        let tag = aead::ccm(&k, &n, &a, t.len(), Dir::Encrypt, &mut d, None).unwrap();
        assert_eq!((d.clone(), tag[..t.len()].to_vec()), (c.clone(), t.clone()), "{name}");
        let mut d = c.clone();
        aead::ccm(&k, &n, &a, t.len(), Dir::Decrypt, &mut d, Some(&t)).unwrap();
        assert_eq!(d, p, "{name}");
        let mut bad = t.clone();
        bad[0] ^= 1;
        let mut d = c.clone();
        assert_eq!(aead::ccm(&k, &n, &a, t.len(), Dir::Decrypt, &mut d, Some(&bad)), Err(cc::AUTH_TAG_MISMATCH));
        assert!(d.iter().all(|&b| b == 0), "{name}: CCM clears its output (r1 auth-ccm-dec-tag-bit zeros=24)");
    }
}

#[test]
fn chacha20poly1305_rfc8439() {
    // RFC 8439 §2.8.2 (docs/rfc8439.txt lines 1264-1367).
    let k = hex("808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f");
    let n = hex("070000004041424344454647");
    let a = hex("50515253c0c1c2c3c4c5c6c7");
    let p = hex(
        "4c616469657320616e642047656e746c656d656e206f662074686520636c617373206f66202739393a204966204920636f756c64206f6666657220796f75206f6e6c79206f6e652074697020666f7220746865206675747572652c2073756e73637265656e20776f756c642062652069742e",
    );
    let c = hex(
        "d31a8d34648e60db7b86afbc53ef7ec2a4aded51296e08fea9e2b5a736ee62d63dbea45e8ca9671282fafb69da92728b1a71de0a9e060b2905d6a5b67ecd3b3692ddbd7f2d778b8c9803aee328091b58fab324e4fad675945585808b4831d7bc3ff4def08e4b7a9de576d26586cec64b6116",
    );
    let t = hex("1ae10b594f09e26a7e902ecbd0600691");
    let mut d = p.clone();
    assert_eq!(aead::chacha(&k, &n, &a, Dir::Encrypt, &mut d, None).unwrap().to_vec(), t);
    assert_eq!(d, c);
    aead::chacha(&k, &n, &a, Dir::Decrypt, &mut d, Some(&t)).unwrap();
    assert_eq!(d, p);
    let mut bad = t.clone();
    bad[15] ^= 1;
    let mut d = c.clone();
    assert_eq!(aead::chacha(&k, &n, &a, Dir::Decrypt, &mut d, Some(&bad)), Err(cc::AUTH_TAG_MISMATCH));
    // r1: the tag Windows returns for the same inputs.
    let r1 = include_str!(
        "../../../docs/m9-evidence/task37-bcrypt-key-r1-windows/m9_bcrypt_key_probe/m9_bcrypt_key_probe-stdout.txt"
    );
    let line = r1.lines().find(|l| l.starts_with("observe kat-chacha20poly1305-rfc8439-2.8.2 ")).unwrap();
    assert_eq!(hex(field(line, "tag")), t);
}

/// A chained GCM encryption or decryption of `data` in `pieces` (each but
/// the last a multiple of 16), as bcrypt.dll runs it: the running value
/// through the MAC context's bytes, `cbData` and `cbAAD` carried.
fn gcm_chain(
    k: &[u8],
    n: &[u8],
    a: &[u8],
    data: &[u8],
    pieces: &[usize],
    dir: Dir,
    tag: Option<&[u8]>,
) -> Result<(Vec<u8>, [u8; 16]), u32> {
    let mut out = data.to_vec();
    let mut st = aead::GcmState::default();
    let mut mac = [0u8; 16];
    let mut at = 0;
    let mut cont = false;
    for (i, &len) in pieces.iter().enumerate() {
        let last = i + 1 == pieces.len();
        let run = Run { size: len as u32, query: false, chained: !last, cont, absorb_aad: !cont || st.cb_data == 0 };
        st.y = aead::mac_context(&mac);
        let t = aead::gcm(k, n, a, &run, dir, &mut st, &mut out[at..at + len], if last { tag } else { None })?;
        if last {
            return Ok((out, t));
        }
        mac = aead::mac_context(&st.y);
        cont = true;
        at += len;
    }
    unreachable!()
}

#[test]
fn gcm_chained_pieces_against_aes_gcm() {
    use aes_gcm::aead::{AeadInOut, KeyInit};
    let key: Vec<u8> = (0..32u8).map(|i| i.wrapping_mul(7)).collect();
    let nonce: Vec<u8> = (0..12u8).collect();
    for klen in [16usize, 32] {
        for len in 0..100usize {
            let a: Vec<u8> = (0..(len % 23) as u8).collect();
            let p: Vec<u8> = (0..len).map(|i| (i * 3) as u8).collect();
            let mut want = p.clone();
            let wtag = match klen {
                16 => aes_gcm::Aes128Gcm::new_from_slice(&key[..16])
                    .unwrap()
                    .encrypt_inout_detached((&nonce[..]).try_into().unwrap(), &a, (&mut want[..]).into())
                    .unwrap(),
                _ => aes_gcm::Aes256Gcm::new_from_slice(&key)
                    .unwrap()
                    .encrypt_inout_detached((&nonce[..]).try_into().unwrap(), &a, (&mut want[..]).into())
                    .unwrap(),
            };
            // Every split into whole blocks, then the rest.
            let blocks = len / 16;
            for first in 0..=blocks {
                let mut pieces = Vec::new();
                if first > 0 {
                    pieces.push(16 * first);
                }
                if blocks > first {
                    pieces.push(16 * (blocks - first));
                }
                pieces.push(len - 16 * blocks);
                let (c, t) = gcm_chain(&key[..klen], &nonce, &a, &p, &pieces, Dir::Encrypt, None).unwrap();
                assert_eq!((&c, &t[..]), (&want, &wtag[..]), "len {len} pieces {pieces:?}");
                let (back, _) = gcm_chain(&key[..klen], &nonce, &a, &c, &pieces, Dir::Decrypt, Some(&t)).unwrap();
                assert_eq!(back, p);
                let mut bad = t;
                bad[5] ^= 0x40;
                assert_eq!(
                    gcm_chain(&key[..klen], &nonce, &a, &c, &pieces, Dir::Decrypt, Some(&bad)).unwrap_err(),
                    cc::AUTH_TAG_MISMATCH
                );
            }
        }
    }
}

#[test]
fn ccm_against_the_ccm_crate() {
    use ccm::aead::{AeadInOut, KeyInit};
    use ccm::consts::{U4, U7, U13, U16};
    let key: Vec<u8> = (0..16u8).collect();
    for len in 0..70usize {
        let a: Vec<u8> = (0..(len % 19) as u8).collect();
        let p: Vec<u8> = (0..len).map(|i| (i * 5) as u8).collect();
        let n13: Vec<u8> = (0..13u8).collect();
        let mut want = p.clone();
        let t = ccm::Ccm::<aes::Aes128, U16, U13>::new_from_slice(&key)
            .unwrap()
            .encrypt_inout_detached((&n13[..]).try_into().unwrap(), &a, (&mut want[..]).into())
            .unwrap();
        let mut d = p.clone();
        let tag = aead::ccm(&key, &n13, &a, 16, Dir::Encrypt, &mut d, None).unwrap();
        assert_eq!((&d, &tag[..]), (&want, &t[..]), "len {len}");
        let n7: Vec<u8> = (0..7u8).collect();
        let mut want = p.clone();
        let t = ccm::Ccm::<aes::Aes128, U4, U7>::new_from_slice(&key)
            .unwrap()
            .encrypt_inout_detached((&n7[..]).try_into().unwrap(), &a, (&mut want[..]).into())
            .unwrap();
        let mut d = p.clone();
        let tag = aead::ccm(&key, &n7, &a, 4, Dir::Encrypt, &mut d, None).unwrap();
        assert_eq!((&d, &tag[..4]), (&want, &t[..]), "len {len}");
    }
}

#[test]
fn gcm_chains_against_r2() {
    // r2 chain2-gcm-16-16-32: test case 3's key and plaintext with test
    // case 4's AAD, 16 + 16 + 32 bytes; the MAC context and pbIV after each
    // call, and the tag.
    let (k, n, a, p) = (hex(GCM_SPEC[3].1), hex(GCM_SPEC[3].2), hex(GCM_SPEC[3].3), hex(GCM_SPEC[2].4));
    let line = r2("chain2-gcm-16-16-32");
    let mut st = aead::GcmState::default();
    let mut d = p.clone();
    let mut cont = false;
    for (i, (from, to)) in [(0usize, 16usize), (16, 32), (32, 64)].iter().enumerate() {
        let f = field(line, &std::format!("c{}-st", i + 1));
        let run = Run { size: 0, query: false, chained: i < 2, cont, absorb_aad: !cont || st.cb_data == 0 };
        let t = aead::gcm(&k, &n, &a, &run, Dir::Encrypt, &mut st, &mut d[*from..*to], None).unwrap();
        if i < 2 {
            assert_eq!(aead::mac_context(&st.y).to_vec(), hex(sub(f, "mac")), "c{}", i + 1);
            assert_eq!(aead::gcm_counter(&k, &n, st.cb_data).to_vec(), hex(sub(f, "iv")), "c{}", i + 1);
            assert_eq!((st.cb_aad.to_string(), st.cb_data.to_string()), (sub(f, "aad").into(), sub(f, "data").into()));
        } else {
            assert_eq!(t.to_vec(), hex(field(line, "tag")));
        }
        cont = true;
    }
    // r2 chain2-gcm-0-64: a first call of 0 bytes leaves cbData 0, so the
    // last call absorbs the AAD again and counts it twice.
    let line = r2("chain2-gcm-0-64");
    let (_, t) = gcm_chain(&k, &n, &a, &p, &[0, 64], Dir::Encrypt, None).unwrap();
    assert_eq!(t.to_vec(), hex(field(line, "tag")));
    let f = field(line, "c1-st");
    let mut st = aead::GcmState::default();
    let run = Run { size: 0, query: false, chained: true, cont: false, absorb_aad: true };
    aead::gcm(&k, &n, &a, &run, Dir::Encrypt, &mut st, &mut [], None).unwrap();
    assert_eq!(aead::mac_context(&st.y).to_vec(), hex(sub(f, "mac")));
}

#[test]
fn gcm_nonce_lengths_against_r1() {
    // r1 auth-gcm-nonce: test case 3's key, nonce = bytes 0, 1, ... of the
    // given length, no AAD, test case 3's first 16 plaintext bytes.
    let r1 = include_str!(
        "../../../docs/m9-evidence/task37-bcrypt-key-r1-windows/m9_bcrypt_key_probe/m9_bcrypt_key_probe-stdout.txt"
    );
    let line = r1.lines().find(|l| l.starts_with("observe auth-gcm-nonce ")).unwrap();
    let (k, p) = (hex(GCM_SPEC[2].1), hex(GCM_SPEC[2].4));
    for len in [1usize, 8, 11, 12, 13, 16, 60, 128] {
        let nonce: Vec<u8> = (0..len).map(|i| i as u8).collect();
        let mut d = p[..16].to_vec();
        let t = aead::gcm(&k, &nonce, &[], &ONE, Dir::Encrypt, &mut aead::GcmState::default(), &mut d, None).unwrap();
        let want = line.split(' ').find(|w| w.starts_with(&std::format!("n={len}:"))).unwrap();
        assert_eq!(
            want.rsplit(':').next().unwrap(),
            t.iter().map(|b| std::format!("{b:02x}")).collect::<std::string::String>(),
            "nonce {len}"
        );
    }
}

fn info(cb_nonce: u32, cb_tag: u32) -> Info {
    Info {
        cb_size: 88,
        version: 1,
        nonce_null: false,
        cb_nonce,
        cb_tag,
        mac_null: true,
        cb_mac: 0,
        cb_aad: 0,
        cb_data: 0,
        flags: 0,
    }
}

#[test]
fn authenticated_call_rules() {
    let c = Call {
        dir: Dir::Encrypt,
        cb_input: 60,
        input_null: false,
        output_null: false,
        cb_output: 60,
        iv_null: true,
        cb_iv: 0,
        flags: 0,
    };
    let ok = |m, c: &Call, i: &Info| aead::plan(m, c, Some(i)).map(|_| SUCCESS).unwrap_or_else(|f| f.status);
    // Structure (r1 auth-gcm-struct), nonces and tags (auth-gcm-nonce, -tag,
    // auth-ccm-*, auth-chacha-*).
    for (cb, st) in [(0u32, INVALID_PARAMETER), (87, INVALID_PARAMETER), (88, SUCCESS), (96, SUCCESS)] {
        assert_eq!(ok(Mode::Gcm, &c, &Info { cb_size: cb, ..info(12, 16) }), st);
    }
    assert_eq!(ok(Mode::Gcm, &c, &Info { version: 2, ..info(12, 16) }), INVALID_PARAMETER);
    assert_eq!(aead::plan(Mode::Gcm, &c, None).unwrap_err().status, INVALID_PARAMETER);
    for n in 0..20u32 {
        assert_eq!(ok(Mode::Gcm, &c, &info(n, 16)) == SUCCESS, n >= 1);
        assert_eq!(ok(Mode::Ccm, &c, &info(n, 16)) == SUCCESS, (7..=13).contains(&n), "ccm nonce {n}");
        assert_eq!(ok(Mode::ChaCha, &c, &info(n, 16)) == SUCCESS, n == 12);
    }
    for t in 0..20u32 {
        assert_eq!(ok(Mode::Gcm, &c, &info(12, t)) == SUCCESS, (12..=16).contains(&t));
        assert_eq!(ok(Mode::Ccm, &c, &info(12, t)) == SUCCESS, (4..=16).contains(&t) && t % 2 == 0, "ccm tag {t}");
        assert_eq!(ok(Mode::ChaCha, &c, &info(12, t)) == SUCCESS, t == 16);
    }
    // ChaCha takes no pbIV (r1 auth-chacha-args with-iv=0xc000000d).
    assert_eq!(ok(Mode::ChaCha, &Call { iv_null: false, cb_iv: 16, ..c }, &info(12, 16)), INVALID_PARAMETER);
    // Size query, short output before the structure, padding after it
    // (r1 auth-gcm-size, prec-encrypt gcm-badstruct-short, pad-other-modes).
    assert!(aead::plan(Mode::Gcm, &Call { output_null: true, ..c }, None).unwrap().query);
    let f = aead::plan(Mode::Gcm, &Call { cb_output: 4, ..c }, Some(&Info { cb_size: 1, ..info(12, 16) })).unwrap_err();
    assert_eq!((f.status, f.result), (BUFFER_TOO_SMALL, Some(60)));
    let f =
        aead::plan(Mode::Gcm, &Call { cb_input: 5, cb_output: 64, flags: 1, ..c }, Some(&info(12, 16))).unwrap_err();
    assert_eq!((f.status, f.result), (INVALID_PARAMETER, Some(16)));
    let f =
        aead::plan(Mode::ChaCha, &Call { cb_input: 5, cb_output: 64, flags: 1, ..c }, Some(&info(12, 16))).unwrap_err();
    assert_eq!((f.status, f.result), (INVALID_PARAMETER, Some(5)));
    // An empty message with every pointer NULL is an operation.
    let e = Call { cb_input: 0, input_null: true, output_null: true, cb_output: 0, ..c };
    assert!(!aead::plan(Mode::Gcm, &e, Some(&info(12, 16))).unwrap().query);
    // Chaining (r2 chain2-*): blocks of 16, a 16-byte MAC context, an
    // encryption's 12-byte pbIV; ChaCha refuses it; CCM's waits.
    let chain = Info { mac_null: false, cb_mac: 16, flags: aead::CHAIN, ..info(12, 16) };
    let ch = Call { cb_input: 16, cb_output: 16, iv_null: false, cb_iv: 16, ..c };
    assert_eq!(ok(Mode::Gcm, &ch, &chain), SUCCESS);
    assert_eq!(ok(Mode::Gcm, &Call { cb_input: 5, ..ch }, &chain), INVALID_BUFFER_SIZE);
    assert_eq!(ok(Mode::Gcm, &ch, &Info { cb_mac: 15, ..chain }), INVALID_PARAMETER);
    assert_eq!(ok(Mode::Gcm, &ch, &Info { mac_null: true, ..chain }), INVALID_PARAMETER);
    assert_eq!(ok(Mode::Gcm, &Call { iv_null: true, cb_iv: 0, ..ch }, &chain), INVALID_PARAMETER);
    assert_eq!(ok(Mode::Gcm, &Call { cb_iv: 12, ..ch }, &chain), SUCCESS);
    assert_eq!(ok(Mode::Gcm, &Call { dir: Dir::Decrypt, iv_null: true, cb_iv: 0, ..ch }, &chain), SUCCESS);
    assert_eq!(ok(Mode::ChaCha, &Call { iv_null: true, ..ch }, &chain), INVALID_PARAMETER);
    assert_eq!(ok(Mode::Ccm, &ch, &chain), INVALID_PARAMETER);
    assert_eq!(ok(Mode::Ccm, &Call { dir: Dir::Decrypt, ..ch }, &chain), INVALID_PARAMETER);
    assert_eq!(ok(Mode::Ccm, &Call { cb_input: 8, ..ch }, &chain), INVALID_BUFFER_SIZE);
    assert_eq!(ok(Mode::Gcm, &ch, &Info { flags: aead::IN_PROGRESS, ..info(12, 16) }), INVALID_PARAMETER);
    assert_eq!(ok(Mode::Gcm, &ch, &Info { flags: 4, ..chain }), INVALID_PARAMETER);
}

#[test]
fn opaque_blobs_against_r2() {
    // r2 kopaque-*: key bytes 00, 01, ...; minwine's blob equals Windows'
    // in its header, key bytes and fixed words; the expanded-key area is
    // zero in minwine's (D614 item 6).
    for (tag, c, mode, len) in [
        ("AES-128", Cipher::Aes, CBC, 16),
        ("AES-192", Cipher::Aes, CBC, 24),
        ("AES-256", Cipher::Aes, CBC, 32),
        ("AES-ECB", Cipher::Aes, ECB, 16),
        ("AES-GCM", Cipher::Aes, GCM, 16),
        ("3DES", Cipher::Tdes, CBC, 24),
        ("3DES_112", Cipher::Tdes112, CBC, 16),
        ("DES", Cipher::Des, CBC, 8),
        ("DESX", Cipher::Desx, CBC, 24),
        ("RC2", Cipher::Rc2, CBC, 16),
        ("RC2-5", Cipher::Rc2, CBC, 5),
        ("RC4", Cipher::Rc4, NA, 16),
        ("RC4-5", Cipher::Rc4, NA, 5),
        ("XTS-AES-256", Cipher::Xts, NA, 32),
        ("XTS-AES-384", Cipher::Xts, NA, 48),
        ("XTS-AES-512", Cipher::Xts, NA, 64),
        ("CHACHA20_POLY1305", Cipher::ChaCha, NA, 32),
    ] {
        let want = hex(field(r2(&std::format!("kopaque-{tag}")), "blob"));
        let k = Key { cipher: c, mode, segment: 1, effective: 128, unit: 0, key_len: len };
        let kb: Vec<u8> = (0..len as u8).collect();
        let mut out = std::vec![0u8; cc::opaque_size(c, len).unwrap() as usize];
        cc::opaque_write(&k, &kb, &[0; 16], &mut out);
        assert_eq!(out.len(), want.len(), "{tag}");
        for (i, (&m, &w)) in out.iter().zip(&want).enumerate() {
            assert!(m == w || m == 0, "{tag} byte {i}: minwine {m:02x} Windows {w:02x}");
        }
        let o = cc::opaque_parse(c, &want).unwrap();
        assert_eq!(o.key_len, len, "{tag}: Windows' blob imports");
        let at = cc::opaque_key_at(c);
        assert_eq!(&want[at..at + len as usize], &kb[..], "{tag}");
        assert_eq!(cc::opaque_parse(c, &out), Ok(o));
        let mut f = out.clone();
        f[12] ^= 1;
        assert!(cc::opaque_parse(c, &f).is_ok() || c == Cipher::Xts);
        for at in [0usize, 4, 8, 16] {
            let mut f = out.clone();
            f[at] ^= 1;
            assert_eq!(cc::opaque_parse(c, &f), Err(INVALID_PARAMETER), "{tag} flip {at}");
        }
    }
    let unit = hex(field(r2("kopaque-XTS-AES-unit512"), "blob"));
    assert_eq!(cc::opaque_parse(Cipher::Xts, &unit).unwrap().unit, 512);
}

#[test]
fn opaque_fixed_bytes_against_r2() {
    // The bytes minwine writes past the header and key that are not zero in
    // Windows' blob, exactly (opaque_blobs_against_r2 lets a minwine zero
    // stand for any Windows byte): AES's two words at 528 and 532, DESX's
    // whitening bytes again at 52, RC4's 1 at 352 (r2 kopaque-*).
    for (tag, c, mode, len, at, n) in [
        ("AES-128", Cipher::Aes, CBC, 16, 528, 8),
        ("AES-192", Cipher::Aes, CBC, 24, 528, 8),
        ("AES-256", Cipher::Aes, CBC, 32, 528, 8),
        ("AES-ECB", Cipher::Aes, ECB, 16, 528, 8),
        ("AES-GCM", Cipher::Aes, GCM, 16, 528, 8),
        ("DESX", Cipher::Desx, CBC, 24, 52, 16),
        ("RC4", Cipher::Rc4, NA, 16, 352, 8),
        ("RC4-5", Cipher::Rc4, NA, 5, 352, 8),
    ] {
        let want = hex(field(r2(&std::format!("kopaque-{tag}")), "blob"));
        let k = Key { cipher: c, mode, segment: 1, effective: 128, unit: 0, key_len: len };
        let kb: Vec<u8> = (0..len as u8).collect();
        let mut out = std::vec![0u8; want.len()];
        cc::opaque_write(&k, &kb, &[0; 16], &mut out);
        assert_eq!(&out[at..at + n], &want[at..at + n], "{tag} at {at}");
        assert!(out[at..at + n].iter().any(|&b| b != 0), "{tag} at {at}");
    }
}

#[test]
fn cfb_kek_wrap_against_r2() {
    // r2 kmore-wrap-cfb-kek-*: RFC 3394 4.1's key data under its KEK in CFB.
    let kek = hex("000102030405060708090a0b0c0d0e0f");
    let data = hex("00112233445566778899aabbccddeeff");
    for (tag, seg) in [("seg1", 1u32), ("seg16", 16)] {
        let mut out = [0u8; 24];
        cc::wrap(&kek, seg, &data, &mut out).unwrap();
        assert_eq!(out.to_vec(), hex(field(r2(&std::format!("kmore-wrap-cfb-kek-{tag}")), "blob")), "{tag}");
        let mut back = [0u8; 16];
        assert_eq!(cc::unwrap(&kek, seg, &out, &mut back), Ok(16));
        assert_eq!(back.to_vec(), data);
    }
}

#[test]
fn message_block_inherited_only_when_set() {
    let aes = crate::tables::alg_index("AES").unwrap();
    let mut s = State::open(aes, 0);
    s.mode = CFB;
    assert_eq!(Key::new(Cipher::Aes, &s, 16).segment, 1);
    s.flags |= state::MESSAGE_BLOCK_SET;
    assert_eq!(Key::new(Cipher::Aes, &s, 16).segment, 16);
    assert_eq!(field(r2("kmore-msgblock-inherit-aes-alg-16"), "key"), "16");
    // A padded decryption of 0 bytes succeeds with 0 (r2 kmore-unpad-empty).
    let k = Key { cipher: Cipher::Aes, mode: ECB, segment: 16, effective: 0, unit: 0, key_len: 16 };
    let c = cc::Call {
        dir: Dir::Decrypt,
        cb_input: 0,
        input_null: false,
        output_null: false,
        cb_output: 16,
        iv_null: true,
        cb_iv: 0,
        padding_info_null: true,
        flags: 1,
    };
    assert_eq!(cc::plan(&k, &c).unwrap().size, 0);
}

use std::string::ToString;

const R3: &str = include_str!(
    "../../../docs/m9-evidence/task37-bcrypt-key-r3-windows/m9_bcrypt_key_probe/m9_bcrypt_key_probe-stdout.txt"
);

fn r3(key: &str) -> &'static str {
    let p = std::format!("observe {key} ");
    R3.lines().find(|l| l.starts_with(&p)).unwrap_or_else(|| panic!("r3 has no {key}"))
}

#[test]
fn opaque_iv_against_r3() {
    // r3 kopiv-*: the IV set through the property (0xA0, 0xA1, ...), then
    // advanced by one NULL-pbIV block, sits in the blob's last block; an
    // import restores it (D615 item 2).
    for (tag, c, mode, len) in
        [("AES-CBC", Cipher::Aes, CBC, 16u32), ("3DES-CBC", Cipher::Tdes, CBC, 24), ("AES-CFB", Cipher::Aes, CFB, 16)]
    {
        let b = c.block() as usize;
        let kb: Vec<u8> = (0..len as u8).collect();
        let set: Vec<u8> = (0..b as u8).map(|i| 0xA0 + i).collect();
        let adv = hex(field(r3(&std::format!("kopiv-{tag}-advanced")), "iv-after"));
        for (which, iv) in [("set", set), ("advanced", adv)] {
            let want = hex(field(r3(&std::format!("kopiv-{tag}-{which}")), "blob"));
            let k = Key { cipher: c, mode, segment: 1, effective: 128, unit: 0, key_len: len };
            let mut v = [0u8; 16];
            v[..b].copy_from_slice(&iv);
            let mut out = std::vec![0u8; want.len()];
            cc::opaque_write(&k, &kb, &v, &mut out);
            assert_eq!(&out[out.len() - b..], &want[want.len() - b..], "{tag} {which}");
            for (i, (&m, &w)) in out.iter().zip(&want).enumerate() {
                assert!(m == w || m == 0, "{tag} {which} byte {i}");
            }
            let o = cc::opaque_parse(c, &want).unwrap();
            assert_eq!(o.iv.unwrap()[..b], iv[..], "{tag} {which}");
            let imported = hex(field(r3(&std::format!("kopiv-{tag}-import-{which}")), "iv"));
            assert_eq!(imported, iv, "{tag} {which}: the import restores the blob's IV");
        }
    }
    // RC4's, XTS-AES's and CHACHA20_POLY1305's blobs carry none.
    for c in [Cipher::Rc4, Cipher::Xts, Cipher::ChaCha] {
        let len = if c == Cipher::Rc4 { 16 } else { 32 };
        let k = Key { cipher: c, mode: NA, segment: 1, effective: 0, unit: 0, key_len: len };
        let kb: Vec<u8> = (0..len as u8).collect();
        let mut out = std::vec![0u8; cc::opaque_size(c, len).unwrap() as usize];
        cc::opaque_write(&k, &kb, &[0xEE; 16], &mut out);
        assert!(!out.contains(&0xEE));
        assert_eq!(cc::opaque_parse(c, &out).unwrap().iv, None);
    }
}

#[test]
fn r3_repeats_r2_and_ccm_refuses_chaining() {
    // r3's lines before chain3 are r2's, byte for byte (D615).
    let a: Vec<&str> = R2.lines().map(|l| l.trim_end_matches('\r')).collect();
    let b: Vec<&str> = R3.lines().map(|l| l.trim_end_matches('\r')).collect();
    let cut = a.iter().position(|l| l.starts_with("observe begin-hazard")).unwrap();
    assert_eq!(b[..cut], a[..cut]);
    assert_eq!(b[b.len() - (a.len() - cut)..], a[cut..]);
    for l in R3.lines().filter(|l| l.starts_with("observe chain3-ccm-") && !l.starts_with("observe chain3-ccm-ref")) {
        assert_eq!(&field(l, "c1-st")[..14], "0xc000000d:16:", "{l}");
    }
}

#[test]
fn the_key_fixture_embeds_r3() {
    // tests/guest-progs/m9_bcrypt_key.c's R3 rows are r3's lines of the
    // replayed families, exactly as the awk line above them prints them.
    let c = include_str!("../../../tests/guest-progs/m9_bcrypt_key.c");
    let awk = c.lines().find(|l| l.starts_with("//   awk -v F='")).unwrap();
    let fams: Vec<&str> = awk["//   awk -v F='".len()..].split('\'').next().unwrap().split_whitespace().collect();
    let start = c.find("static const char *const R3[] = {\n").unwrap() + "static const char *const R3[] = {\n".len();
    let end = c[start..].find("};\n// END r3").unwrap() + start;
    let rows: Vec<&str> = c[start..end].lines().collect();
    let mut want = Vec::new();
    let mut fam = "load";
    for l in R3.lines() {
        let l = l.trim_end_matches('\r');
        if let Some(b) = l.strip_prefix("observe begin-") {
            fam = b.split(' ').next().unwrap();
        }
        if let Some(rest) = l.strip_prefix("observe ")
            && fams.contains(&fam)
        {
            want.push(std::format!("    \"{}\",", rest.replace('\\', "\\\\").replace('"', "\\\"")));
        }
    }
    assert_eq!(rows.len(), want.len());
    for (a, b) in rows.iter().zip(&want) {
        assert_eq!(a, b);
    }
}
