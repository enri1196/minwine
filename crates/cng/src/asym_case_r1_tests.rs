//! Host tests of the points the `m9_bcrypt_asym` case's native run r1
//! settles (M9 Task 38 slice 3b, D627).

use crate::asym::rsa::{self, Scheme};
use crate::asym::{Hash, Rng};
use crate::hash::HashAlg;
use std::vec::Vec;

const R3: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r3-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn r3_blob(key: &str) -> Vec<u8> {
    let p = std::format!("observe {key} ");
    let l = R3.lines().find(|l| l.starts_with(&p)).unwrap();
    unhex(l.split(' ').find_map(|w| w.strip_prefix("blob=")).unwrap())
}

/// Item 1: PSS verification refuses a salt of about 2^30 with
/// `STATUS_INVALID_PARAMETER` (case r1 `r3keys-rsasign rsasign-verify
/// flags0 got 0xc000000d`: flags 0 read the next static's pointer half as
/// the salt); r4 places the bound at the modulus' length (D628 item 1,
/// `asym_r4_tests`).
#[test]
fn pss_verification_refuses_a_salt_of_about_2e30() {
    let full = r3_blob("fixture-rsa1024");
    let m = rsa::import(rsa::Form::Full, &full, true).unwrap().2;
    let h = Hash::Plain(HashAlg::Sha256);
    let mut f = |d: &mut [u8]| {
        d.fill(7);
        0
    };
    let mut rng = Rng::new(&mut f);
    let input: Vec<u8> = (0..32u8).collect();
    let sig = rsa::sign(&m, Scheme::Pss(h, 94), &input, &mut rng).unwrap();
    assert_eq!(rsa::verify(&m, Scheme::Pss(h, 94), &input, &sig), Ok(()));
    for salt in [0x4000_0000u32, u32::MAX] {
        assert_eq!(
            rsa::verify(&m, Scheme::Pss(h, salt), &input, &sig),
            Err(crate::status::INVALID_PARAMETER),
            "{salt}"
        );
    }
}
