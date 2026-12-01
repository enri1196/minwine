//! Host tests of the points native run r3 of `m9_bcrypt_asym_probe`
//! settles (M9 Task 38, D626): RSA PSS and OAEP with SHAKE128/256, each
//! against r3's lines (read from the filed stdout).

use crate::asym::rsa::{self, Crypt, Scheme};
use crate::asym::{Hash, Rng};
use std::vec::Vec;

const R3: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r3-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);

fn r3(key: &str) -> &'static str {
    let p = std::format!("observe {key} ");
    R3.lines().find(|l| l.starts_with(&p)).unwrap_or_else(|| panic!("r3 has no {key}"))
}

fn field<'a>(line: &'a str, name: &str) -> &'a str {
    let p = std::format!("{name}=");
    line.split(' ').find_map(|w| w.strip_prefix(p.as_str())).unwrap_or_else(|| panic!("no {name} in {line}"))
}

/// The value of `name=` right after the word `after=...` on a line.
fn field_after<'a>(line: &'a str, after: &str, name: &str) -> &'a str {
    let i = line.find(&std::format!(" {after}=")).unwrap_or_else(|| panic!("no {after}"));
    field(&line[i..], name)
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| i as u8).collect()
}

#[test]
fn shake_pss_and_oaep_are_mgf1_over_the_fixed_length_shake() {
    let full = unhex(field(r3("fixture-rsa1024"), "blob"));
    let m = rsa::import(rsa::Form::Full, &full, true).unwrap().2;
    let l = r3("rsa2-hashes");
    for (h, n, tag) in [(Hash::Shake128, 32, "SHAKE128-pss"), (Hash::Shake256, 64, "SHAKE256-pss")] {
        let sig = unhex(field_after(l, tag, "pss-sig"));
        // The probe signs with an 8-byte salt.
        assert_eq!(rsa::verify(&m, Scheme::Pss(h, 8), &pattern(n), &sig), Ok(()), "{tag}");
    }
    let mut f = |d: &mut [u8]| {
        d.fill(3);
        0
    };
    let mut rng = Rng::new(&mut f);
    let ct = unhex(field_after(l, "SHAKE128-oaep", "oaep-ct"));
    let oaep = Crypt::Oaep(Hash::Shake128, std::boxed::Box::new([]));
    assert_eq!(rsa::decrypt(&m, &oaep, &ct, &mut rng).unwrap(), pattern(8));
    // SHAKE256's OAEP needs k >= 2 * 64 + 2 + 8 bytes (r3 `SHAKE256-oaep=0xc000000d`).
    let o256 = Crypt::Oaep(Hash::Shake256, std::boxed::Box::new([]));
    assert!(rsa::encrypt(&m, &o256, &pattern(8), &mut rng).is_err());
}
