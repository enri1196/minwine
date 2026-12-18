//! Host tests of the blob, the master key file, the Preferred file and the
//! in-memory rules, and the known-answer test of a master key record.

extern crate std;

use std::vec;
use std::vec::Vec;

use crate::blob::{self, Seal};
use crate::masterkey::{self, MasterKey, SystemSecret};
use crate::memory::{self, Scope};
use crate::text::{self, Guid};
use crate::{CALG_AES_256, CALG_SHA_512, Error, preferred};

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

fn key(seed: u8) -> MasterKey {
    let mut k = [0u8; masterkey::KEY_LEN];
    k.iter_mut().enumerate().for_each(|(i, b)| *b = seed.wrapping_add(i as u8));
    MasterKey { guid: Guid::random([seed; 16]), key: k }
}

fn seal<'a>(mk: &'a MasterKey, description: &'a [u16], entropy: &'a [u8], flags: u32) -> Seal<'a> {
    Seal { master: mk, flags, description, entropy, salt: [7; blob::SALT_LEN], hmac_key: [9; blob::HMAC_KEY_LEN] }
}

fn protect(s: &Seal<'_>, data: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; blob::len(s.description.len(), data.len())];
    let n = blob::protect(s, data, &mut out);
    assert_eq!(n, out.len());
    out
}

fn unprotect(b: &[u8], mk: &MasterKey, entropy: &[u8]) -> Result<Vec<u8>, Error> {
    let p = blob::parse(b)?;
    let mut out = vec![0u8; p.data.len()];
    let n = blob::unprotect(&p, &mk.key, entropy, &mut out)?;
    out.truncate(n);
    Ok(out)
}

#[test]
fn round_trips_with_and_without_entropy_and_description() {
    let mk = key(1);
    let desc = units("minwine secret");
    for (d, e) in [(&desc[..], &b"pepper"[..]), (&[][..], &[][..]), (&desc[..], &[][..]), (&[][..], &b"x"[..])] {
        for data in [&b""[..], b"a", b"0123456789abcdef", b"a longer secret of more than one block"] {
            let b = protect(&seal(&mk, d, e, 0), data);
            assert_eq!(unprotect(&b, &mk, e).as_deref(), Ok(data));
            let p = blob::parse(&b).expect("parse");
            assert_eq!(p.description_units().collect::<Vec<_>>(), d);
            assert_eq!(p.description.len(), 2 * (d.len() + 1));
        }
    }
}

#[test]
fn the_header_is_windows_layout() {
    let mk = key(2);
    let b = protect(&seal(&mk, &[], &[], 0), b"hello");
    // Version 1 and the provider GUID's bytes, as every DPAPI blob begins.
    assert_eq!(&b[..20], &hex("01000000d08c9ddf0115d1118c7a00c04fc297eb")[..]);
    let p = blob::parse(&b).expect("parse");
    assert_eq!(p.master_key, mk.guid);
    assert_eq!((p.cipher_alg, p.cipher_bits, p.hash_alg, p.hash_bits), (CALG_AES_256, 256, CALG_SHA_512, 512));
    assert_eq!((p.salt.len(), p.hmac_key.len(), p.hmac2_key.len(), p.sign.len()), (32, 0, 32, 64));
    assert_eq!(p.data.len(), 16);
    assert_eq!(p.description, &[0, 0]);
    assert_eq!(b.len(), blob::len(0, 5));
}

#[test]
fn wrong_or_missing_entropy_is_invalid_data() {
    let mk = key(3);
    let b = protect(&seal(&mk, &[], b"right", 0), b"data");
    assert_eq!(unprotect(&b, &mk, b"wrong"), Err(Error::Integrity));
    assert_eq!(unprotect(&b, &mk, b""), Err(Error::Integrity));
    let plain = protect(&seal(&mk, &[], b"", 0), b"data");
    assert_eq!(unprotect(&plain, &mk, b"extra"), Err(Error::Integrity));
    assert_eq!(Error::Integrity.win32(), crate::ERROR_INVALID_DATA);
}

#[test]
fn a_changed_ciphertext_or_sign_or_description_fails() {
    let mk = key(4);
    let b = protect(&seal(&mk, &units("d"), &[], 0), b"secret data");
    let p = blob::parse(&b).expect("parse");
    let data_at = p.data.as_ptr() as usize - b.as_ptr() as usize;
    let sign_at = p.sign.as_ptr() as usize - b.as_ptr() as usize;
    let desc_at = p.description.as_ptr() as usize - b.as_ptr() as usize;
    for at in [data_at, data_at + 15, sign_at, sign_at + 63, desc_at] {
        let mut t = b.clone();
        t[at] ^= 1;
        assert_eq!(unprotect(&t, &mk, &[]), Err(Error::Integrity), "byte {at}");
    }
    // The wrong master key fails the same way.
    assert_eq!(unprotect(&b, &key(5), &[]), Err(Error::Integrity));
}

#[test]
fn truncated_and_garbage_blobs_are_malformed() {
    let mk = key(6);
    let b = protect(&seal(&mk, &[], &[], 0), b"data");
    for n in [0, 3, 20, 40, b.len() - 1] {
        assert_eq!(blob::parse(&b[..n]).err(), Some(Error::Malformed), "{n}");
    }
    assert_eq!(blob::parse(b"this is not a dpapi blob at all, really").err(), Some(Error::Malformed));
    let mut other = b.clone();
    other[4] ^= 0xFF;
    assert_eq!(blob::parse(&other).err(), Some(Error::Malformed));
    assert_eq!(Error::Malformed.win32(), crate::ERROR_INVALID_PARAMETER);
    // Trailing bytes are ignored.
    let mut longer = b.clone();
    longer.extend_from_slice(b"tail");
    assert_eq!(unprotect(&longer, &mk, &[]).as_deref(), Ok(&b"data"[..]));
}

#[test]
fn the_blob_names_its_master_key_and_keeps_local_machine() {
    let mk = key(7);
    let user = blob::parse(&protect(&seal(&mk, &[], &[], 0x1), b"x")).map(|p| (p.master_key, p.flags)).unwrap();
    assert_eq!(user, (mk.guid, 0));
    let b = protect(&seal(&mk, &[], &[], blob::LOCAL_MACHINE | 0x1 | 0x40), b"x");
    let p = blob::parse(&b).expect("parse");
    assert!(p.local_machine());
    assert_eq!(p.flags, blob::LOCAL_MACHINE);
    // An unknown GUID is found by the caller's lookup, not here; the error
    // it reports is the key's.
    assert_eq!(Error::Key.win32(), crate::NTE_BAD_KEY_STATE);
}

#[test]
fn other_algorithms_are_refused() {
    let mk = key(8);
    let mut b = protect(&seal(&mk, &[], &[], 0), b"x");
    let p = blob::parse(&b).expect("parse");
    let alg_at = p.salt.as_ptr() as usize - b.as_ptr() as usize - 12;
    b[alg_at] = 0x03; // CALG_3DES's low byte (0x6603)
    assert_eq!(unprotect(&b, &mk, &[]), Err(Error::Algorithm));
}

#[test]
fn guid_and_sid_text() {
    let g = blob::PROVIDER;
    let t = g.text();
    assert_eq!(std::string::String::from_utf16(&t).unwrap(), "df9d8cd0-1501-11d1-8c7a-00c04fc297eb");
    assert_eq!(Guid::parse_text(&t), Some(g));
    assert_eq!(Guid::parse_text(&units("DF9D8CD0-1501-11D1-8C7A-00C04FC297EB")), Some(g));
    assert_eq!(Guid::parse_text(&units("df9d8cd0-1501-11d1-8c7a-00c04fc297e")), None);
    assert_eq!(Guid::parse_text(&units("df9d8cd0+1501-11d1-8c7a-00c04fc297eb")), None);
    assert_eq!(Guid::from_bytes(&g.to_bytes()), Ok(g));
    let r = Guid::random([0xFF; 16]);
    assert_eq!(r.data3 >> 12, 4);
    assert_eq!(r.data4[0] >> 6, 2);
    let sid = hex("010500000000000515000000a1b2c3d4010203040a0b0c0de9030000");
    let mut out = [0u16; text::SID_TEXT_UNITS];
    let n = text::sid_text(&sid, &mut out).expect("sid");
    assert_eq!(std::string::String::from_utf16(&out[..n]).unwrap(), "S-1-5-21-3569595041-67305985-218893066-1001");
    let system = hex("010100000000000512000000");
    let n = text::sid_text(&system, &mut out).expect("sid");
    assert_eq!(std::string::String::from_utf16(&out[..n]).unwrap(), masterkey::SYSTEM_SID);
    assert_eq!(text::sid_text(&sid[..sid.len() - 1], &mut out), None);
}

/// hashcat's `-m 15900` self-test hash (src/modules/module_15900.c, MIT
/// licence): a version 2 master key of context 1 (a local account, SHA-1
/// of the password) for the SID `S-15-21-439882973-489230393-482956683-1522`
/// with the password `hashcat`, 12900 rounds, AES-256 and SHA-512. hashcat
/// cracks it by unwrapping the record and checking its HMAC; so does this
/// test, through DPAPI's PBKDF2 variant (D959).
#[test]
fn hashcat_master_key_known_answer() {
    let salt = hex("79f7ca399f2626e21aad108c3922af7c");
    let encrypted = hex(concat!(
        "c47bc8a985ca6aa708b01c97b004bff20cc52379dc2635b4acf59ce17970a2cb47ace98c7e8de977f265243c5c03d0a9",
        "7e4b954b494d9e38d9158d0c1e729d16a28ba69e2e7c6c3bc0e3afc9c9b6306b83372ccb35d89b98925728fd36315b8e",
        "e95b4d4eccdcb31564769f9a4b9ee10828184e16d4af336675d5e31d987dd87233d34fbbb98880c5e1f64cbb9b043ad8"
    ));
    assert_eq!(encrypted.len(), 144);
    let mut record = Vec::new();
    record.extend_from_slice(&2u32.to_le_bytes());
    record.extend_from_slice(&salt);
    record.extend_from_slice(&12900u32.to_le_bytes());
    record.extend_from_slice(&CALG_SHA_512.to_le_bytes());
    record.extend_from_slice(&CALG_AES_256.to_le_bytes());
    record.extend_from_slice(&encrypted);
    let sid = units("S-15-21-439882973-489230393-482956683-1522");
    let password: Vec<u8> = units("hashcat").iter().flat_map(|u| u.to_le_bytes()).collect();
    let prekey = masterkey::user_prekey(&sid, &crate::kdf::sha1(&[&password]));
    assert!(masterkey::unwrap(&record, &prekey).is_ok());
    let wrong = masterkey::user_prekey(&sid, &crate::kdf::sha1(&[b"x"]));
    assert_eq!(masterkey::unwrap(&record, &wrong), Err(Error::Key));
}

#[test]
fn master_key_file_round_trip_under_the_empty_password() {
    let sid = units("S-1-5-21-1-2-3-1001");
    let prekey = masterkey::user_prekey(&sid, &masterkey::empty_password_hash());
    let mk = key(9);
    let rec = masterkey::wrap(&mk.key, &prekey, &[1; 16], &[2; 16], masterkey::ROUNDS);
    let secret = SystemSecret { machine: [3; 20], user: [4; 20] };
    let backup_pre = masterkey::backup_prekey(&sid, &secret);
    let backup = masterkey::wrap(&mk.key, &backup_pre, &[5; 16], &[6; 16], masterkey::ROUNDS);
    let mut out = vec![0u8; masterkey::file_len(true)];
    assert_eq!(masterkey::write_file(&mk.guid, masterkey::USER_FLAGS, &rec, Some(&backup), &mut out), out.len());
    assert_eq!(out.len(), 128 + 2 * 176);
    let f = masterkey::parse_file(&out).expect("file");
    assert_eq!((f.guid, f.flags), (mk.guid, 5));
    assert_eq!((f.master.len(), f.backup.len(), f.credhist.len(), f.domain.len()), (176, 176, 0, 0));
    assert_eq!(masterkey::unwrap(f.master, &prekey), Ok(mk.key));
    assert_eq!(masterkey::unwrap(f.backup, &backup_pre), Ok(mk.key));
    // Another user's SID, or a password, is another pre-key.
    let other = masterkey::user_prekey(&units("S-1-5-21-1-2-3-1002"), &masterkey::empty_password_hash());
    assert_eq!(masterkey::unwrap(f.master, &other), Err(Error::Key));
    // The header's GUID text is the file's name.
    let name: Vec<u16> = out[12..84].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    assert_eq!(name, mk.guid.text());
    // Truncated files and records.
    assert_eq!(masterkey::parse_file(&out[..200]).err(), Some(Error::Malformed));
    assert_eq!(masterkey::unwrap(&rec[..100], &prekey), Err(Error::Malformed));
    let mut zero_rounds = rec;
    zero_rounds[20..24].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(masterkey::unwrap(&zero_rounds, &prekey), Err(Error::Malformed));
}

#[test]
fn machine_keys_use_the_machine_half() {
    let secret = SystemSecret { machine: [0x11; 20], user: [0x22; 20] };
    let bytes = secret.to_bytes();
    assert_eq!(bytes.len(), 44);
    let back = SystemSecret::parse(&bytes).expect("secret");
    assert_eq!((back.machine, back.user), (secret.machine, secret.user));
    assert!(SystemSecret::parse(&bytes[..40]).is_err());
    let mk = key(10);
    let rec = masterkey::wrap(&mk.key, &secret.machine, &[1; 16], &[2; 16], 100);
    assert_eq!(masterkey::unwrap(&rec, &secret.machine), Ok(mk.key));
    assert_eq!(masterkey::unwrap(&rec, &secret.user), Err(Error::Key));
    // A LOCAL_MACHINE blob under the machine's key does not open with a
    // user's.
    let b = protect(&seal(&mk, &[], &[], blob::LOCAL_MACHINE), b"machine");
    assert_eq!(unprotect(&b, &mk, &[]).as_deref(), Ok(&b"machine"[..]));
    assert_eq!(unprotect(&b, &key(11), &[]), Err(Error::Integrity));
}

#[test]
fn the_preferred_file() {
    let g = Guid::random([0x42; 16]);
    let b = preferred::write(&g, 1000);
    assert_eq!(b.len(), 24);
    assert_eq!(preferred::parse(&b), Ok((g, 1000 + preferred::LIFETIME)));
    assert_eq!(&b[..16], &g.to_bytes());
    assert_eq!(preferred::parse(&b[..23]), Err(Error::Malformed));
    assert_eq!(preferred::write(&g, u64::MAX)[16..], u64::MAX.to_le_bytes());
}

#[test]
fn protect_memory_rules() {
    assert_eq!(memory::check(0, 0), Ok(Scope::Process));
    assert_eq!(memory::check(16, 1), Ok(Scope::Boot));
    assert_eq!(memory::check(32, 2), Ok(Scope::Logon));
    for cb in [1, 15, 17, 31] {
        assert_eq!(memory::check(cb, 0), Err(crate::ERROR_INVALID_PARAMETER), "{cb}");
    }
    assert_eq!(memory::check(16, 3), Err(crate::ERROR_INVALID_PARAMETER));
    assert_eq!(memory::check(16, 0x10), Err(crate::ERROR_INVALID_PARAMETER));
    let k = [0x5A; 32];
    let mut d = *b"0123456789abcdef0123456789abcdef";
    memory::crypt(&k, &mut d, true).unwrap();
    assert_ne!(&d, b"0123456789abcdef0123456789abcdef");
    memory::crypt(&k, &mut d, false).unwrap();
    assert_eq!(&d, b"0123456789abcdef0123456789abcdef");
    assert_eq!(memory::crypt(&k, &mut [0; 15], true), Err(Error::Malformed));
    let boot = [1u8; 32];
    let a = memory::logon_key(&boot, &hex("010500000000000515000000a1b2c3d4010203040a0b0c0de9030000"));
    let b = memory::logon_key(&boot, &hex("010500000000000515000000a1b2c3d4010203040a0b0c0dea030000"));
    assert_ne!(a, b);
    assert_ne!(a, boot);
}

/// Known PBKDF2 inputs where DPAPI's variant and RFC 8018 agree: a single
/// iteration (the RFC 6070-style vector for HMAC-SHA-512, "password",
/// "salt", 1 round).
#[test]
fn pbkdf2_variant_matches_rfc_at_one_round() {
    let mut out = [0u8; 64];
    crate::kdf::pbkdf2_dpapi(b"password", b"salt", 1, &mut out);
    assert_eq!(
        out.to_vec(),
        hex(concat!(
            "867f70cf1ade02cff3752599a3a53dc4af34c7a669815ae5d513554e1c8cf252",
            "c02d470a285a0501bad999bfe943c08f050235d7d68b1da55e63f73b60a57fce"
        ))
    );
}

/// Two blobs Windows made, with their master key's 64 bytes, from the
/// tests of the Go package dpapitk (github.com/wat4r/dpapitk,
/// blob/blob_test.go, Apache-2.0): the UTF-16 text "Hello DpapiTk" with
/// its NUL, the first without entropy, the second with "123456". Their
/// sign and data open here, which checks the session key, the cipher key
/// and the sign against Windows' own output (D959).
#[test]
fn windows_blobs_known_answer() {
    let master: [u8; 64] = hex(concat!(
        "681604a380685af5ff5e821ab29e67e679af0405b24f3acdf933eb3f8b7e99b5",
        "7ab8e502ccddeef27914231ec5dc27de4f84f56917f6163eb5252f45bed6affd"
    ))
    .try_into()
    .unwrap();
    let mk = MasterKey { guid: Guid::default(), key: master };
    let want = hex("480065006c006c006f0020004400700061007000690054006b000000");
    let plain = hex(concat!(
        "01000000d08c9ddf0115d1118c7a00c04fc297eb0100000087a856215cf0a649936067af6dc3f6070000000002000000",
        "00001066000000010000200000007a889361e834dcc1943bc5cbe77d26a652032282f92245eead34cea5d47d07900000",
        "00000e800000000200002000000004bbb1910338d48cc4505640242ebf85a6df03a275f4a61391fa8a598bbfa6882000",
        "000087dd0562f097d76bbee915803862dba7c4b758bb0eadf2546d6bb3557cc0706c4000000090ef4b760f4d622763bd",
        "2530eb7f0c321e468db57e3d49f513a0e41bcc44dce2fed97ab24c58ebde4aa7bdd4e44a1881f85ef35d4513da524b28",
        "6a04fa5f5f91"
    ));
    let with_entropy = hex(concat!(
        "01000000d08c9ddf0115d1118c7a00c04fc297eb0100000087a856215cf0a649936067af6dc3f6070000000002000000",
        "00001066000000010000200000006956b89b364e1dd99f368a6e9a5781e4c3732774733b15c50fb32750d4a442d60000",
        "00000e8000000002000020000000ad7f9d2a2e069e2aa305693e5776653d970c207c7a9fdd130f93faabd70608622000",
        "000078cb41ef060298f0a4f1da3ada158c392c47f408be7391b613d3a68fd43ac06f4000000035389c3464c553d89d05",
        "d58655150184b69fa9bb3530bb9aae607b0a31d6793508acc5872f28450f5cca5a4ca42d4cd14dc852f2caddaea9a1b4",
        "a338639d3ef0"
    ));
    assert_eq!(unprotect(&plain, &mk, &[]), Ok(want.clone()));
    assert_eq!(unprotect(&with_entropy, &mk, b"123456"), Ok(want.clone()));
    assert_eq!(unprotect(&with_entropy, &mk, &[]), Err(Error::Integrity));
    let p = blob::parse(&plain).expect("parse");
    assert_eq!(std::string::String::from_utf16(&p.master_key.text()).unwrap(), "2156a887-f05c-49a6-9360-67af6dc3f607");
    assert_eq!((p.flags, p.description.len(), p.salt.len(), p.hmac_key.len(), p.hmac2_key.len()), (0, 2, 32, 0, 32));
    // minwine's own blob of the same data has Windows' length and opens.
    let ours = protect(&seal(&mk, &[], &[], 0), &want);
    assert_eq!(ours.len(), plain.len());
    assert_eq!(&ours[..24], &plain[..24]);
    assert_eq!(unprotect(&ours, &mk, &[]), Ok(want));
}
