//! The elliptic curves an algorithm handle names (D576 item 2).
//!
//! `ECCCurveNameList` (the matrix's 45 names) lists every curve Windows
//! knows. minwine models the six curves run r2 set on the generic `ECDH` and
//! `ECDSA` algorithms, with the key lengths it showed. `ECCParameters` is
//! known for the three NIST curves only: the FIPS 186-4 parameters after a
//! `BCRYPT_ECC_PARAMETER_HEADER` (version 1, prime short Weierstrass, no
//! generation algorithm, a one-byte cofactor, no seed), whose length and
//! FNV-1a hash the matrix records for ECDH_P256 to ECDSA_P521.

/// A curve minwine lets a program name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Curve {
    /// Its name as `ECCCurveNameList` spells it.
    pub name: &'static str,
    /// `KeyLengths` once it is set: (bits, bits, 0).
    pub bits: u32,
    /// Refused by the signature algorithm (curve25519 on ECDSA:
    /// `STATUS_NOT_SUPPORTED`).
    pub agreement_only: bool,
    /// `ECCParameters`, where the run fixes its bytes.
    pub params: Option<&'static [u8]>,
}

const fn nibble(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => panic!("not a lowercase hex digit"),
    }
}

/// The parameter blob of a prime curve with a `field`-byte field and order:
/// the header, then prime, a, b, Gx, Gy and the order (big-endian hex, each
/// `field` bytes), then the cofactor 1.
const fn blob<const N: usize>(field: usize, parts: [&str; 6]) -> [u8; N] {
    assert!(N == 28 + 6 * field + 1);
    let mut out = [0u8; N];
    let header = [1u32, 1, 0, field as u32, field as u32, 1, 0];
    let mut i = 0;
    while i < 7 {
        let b = header[i].to_le_bytes();
        let mut j = 0;
        while j < 4 {
            out[4 * i + j] = b[j];
            j += 1;
        }
        i += 1;
    }
    let mut p = 0;
    while p < 6 {
        let s = parts[p].as_bytes();
        assert!(s.len() == 2 * field);
        let mut k = 0;
        while k < field {
            out[28 + p * field + k] = nibble(s[2 * k]) << 4 | nibble(s[2 * k + 1]);
            k += 1;
        }
        p += 1;
    }
    out[N - 1] = 1;
    out
}

/// nistP256 (FIPS 186-4 D.1.2.3, `secp256r1`).
pub static NIST_P256: [u8; 221] = blob(
    32,
    [
        "ffffffff00000001000000000000000000000000ffffffffffffffffffffffff",
        "ffffffff00000001000000000000000000000000fffffffffffffffffffffffc",
        "5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b",
        "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
        "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
        "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
    ],
);

/// nistP384 (FIPS 186-4 D.1.2.4).
pub static NIST_P384: [u8; 317] = blob(
    48,
    [
        "fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffeffffffff0000000000000000ffffffff",
        "fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffeffffffff0000000000000000fffffffc",
        "b3312fa7e23ee7e4988e056be3f82d19181d9c6efe8141120314088f5013875ac656398d8a2ed19d2a85c8edd3ec2aef",
        "aa87ca22be8b05378eb1c71ef320ad746e1d3b628ba79b9859f741e082542a385502f25dbf55296c3a545e3872760ab7",
        "3617de4a96262c6f5d9e98bf9292dc29f8f41dbd289a147ce9da3113b5f0b8c00a60b1ce1d7e819d7a431d7c90ea0e5f",
        "ffffffffffffffffffffffffffffffffffffffffffffffffc7634d81f4372ddf581a0db248b0a77aecec196accc52973",
    ],
);

/// nistP521 (FIPS 186-4 D.1.2.5), each value in 66 bytes.
pub static NIST_P521: [u8; 425] = blob(
    66,
    [
        "01ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
        "01fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffc",
        "0051953eb9618e1c9a1f929a21a0b68540eea2da725b99b315f3b8b489918ef109e156193951ec7e937b1652c0bd3bb1bf073573df883d2c34f1ef451fd46b503f00",
        "00c6858e06b70404e9cd9e3ecb662395b4429c648139053fb521f828af606b4d3dbaa14b5e77efe75928fe1dc127a2ffa8de3348b3c1856a429bf97e7e31c2e5bd66",
        "011839296a789a3bc0045c8a5fb42c7d1bd998f54449579b446817afbd17273e662c97ee72995ef42640c550b9013fad0761353c7086a272c24088be94769fd16650",
        "01fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffa51868783bf2f966b7fcc0148f709a5d03bb5c9b8899c47aebb6fb71e91386409",
    ],
);

/// The curves a program can set, as run r2 set them (`setprop curve-*`).
pub static MODELLED: [Curve; 6] = [
    Curve { name: "nistP256", bits: 256, agreement_only: false, params: Some(&NIST_P256) },
    Curve { name: "nistP384", bits: 384, agreement_only: false, params: Some(&NIST_P384) },
    Curve { name: "nistP521", bits: 521, agreement_only: false, params: Some(&NIST_P521) },
    Curve { name: "curve25519", bits: 255, agreement_only: true, params: None },
    Curve { name: "secP256k1", bits: 256, agreement_only: false, params: None },
    Curve { name: "brainpoolP256r1", bits: 256, agreement_only: false, params: None },
];

/// The modelled curve named exactly `name`.
pub fn by_name(name: &str) -> Option<usize> {
    MODELLED.iter().position(|c| c.name == name)
}

/// A selected curve as an algorithm object stores it (one aligned word,
/// D576 item 4): the curve's index plus one, and the mask of the units whose
/// case the program's spelling flips.
pub fn encode(curve: usize, mask: u32) -> u64 {
    (curve as u64 + 1) | (mask as u64) << 32
}

/// The curve and spelling mask of a stored word (`None`: no curve set).
pub fn decode(word: u64) -> Option<(usize, u32)> {
    let i = (word & 0xFFFF_FFFF) as usize;
    (i >= 1 && i <= MODELLED.len()).then(|| (i - 1, (word >> 32) as u32))
}

/// FNV-1a, 64 bits: how the probe summarizes a long value.
pub fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100_0000_01b3))
}
