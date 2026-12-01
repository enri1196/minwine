//! The elliptic curves an algorithm handle names (D576 item 2).
//!
//! `ECCCurveNameList` (the matrix's 45 names) lists every curve Windows
//! knows. minwine models the six curves run r2 set on the generic `ECDH` and
//! `ECDSA` algorithms, with the key lengths it showed, and (Task 38 slice
//! 2a, D624 item 3) every listed name whose curve a RustCrypto crate
//! implements: P-192, P-224, P-256, P-384, P-521 under each of their
//! names, secP256k1, brainpoolP256r1/t1, brainpoolP384r1/t1 and curve25519.
//! `ECCParameters` is a `BCRYPT_ECC_PARAMETER_HEADER` (version 1, the curve
//! type, no generation algorithm, the field and order lengths, a one-byte
//! cofactor, no seed) then p, a, b, Gx, Gy, n and the cofactor: the NIST
//! curves' from FIPS 186-4, whose length and FNV-1a hash the matrix records
//! for ECDH_P256 to ECDSA_P521; the others typed from SEC 2 v2, RFC 5639 and
//! RFC 7748 and checked against native run r1's bytes (task 38 r1
//! `eccblob-curve-params-*`).

/// The curves minwine computes on, each over its RustCrypto crate (D617,
/// D624 item 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    P192,
    P224,
    P256,
    P384,
    P521,
    K256,
    Bp256r1,
    Bp256t1,
    Bp384r1,
    Bp384t1,
    X25519,
}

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
    /// The curve the name selects.
    pub id: Id,
}

const fn nibble(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => panic!("not a lowercase hex digit"),
    }
}

/// The parameter blob of a prime short-Weierstrass curve with a
/// `field`-byte field and order: [`blob_typed`] of curve type 1, cofactor 1.
const fn blob<const N: usize>(field: usize, parts: [&str; 6]) -> [u8; N] {
    blob_typed(field, 1, 1, parts)
}

/// The parameter blob of a curve of type `curve_type` with a `field`-byte
/// field and order: the header, then prime, a, b, Gx, Gy and the order
/// (big-endian hex, each `field` bytes), then the one-byte `cofactor`.
const fn blob_typed<const N: usize>(field: usize, curve_type: u32, cofactor: u8, parts: [&str; 6]) -> [u8; N] {
    assert!(N == 28 + 6 * field + 1);
    let mut out = [0u8; N];
    let header = [1u32, curve_type, 0, field as u32, field as u32, 1, 0];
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
    out[N - 1] = cofactor;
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

/// nistP192 (SEC 2 v2 §2.2.2 `secp192r1`).
pub static NIST_P192: [u8; 173] = blob_typed(
    24,
    1,
    1,
    [
        "fffffffffffffffffffffffffffffffeffffffffffffffff",
        "fffffffffffffffffffffffffffffffefffffffffffffffc",
        "64210519e59c80e70fa7e9ab72243049feb8deecc146b9b1",
        "188da80eb03090f67cbf20eb43a18800f4ff0afd82ff1012",
        "07192b95ffc8da78631011ed6b24cdd573f977a11e794811",
        "ffffffffffffffffffffffff99def836146bc9b1b4d22831",
    ],
);

/// nistP224 (SEC 2 v2 §2.3.2 `secp224r1`).
pub static NIST_P224: [u8; 197] = blob_typed(
    28,
    1,
    1,
    [
        "ffffffffffffffffffffffffffffffff000000000000000000000001",
        "fffffffffffffffffffffffffffffffefffffffffffffffffffffffe",
        "b4050a850c04b3abf54132565044b0b7d7bfd8ba270b39432355ffb4",
        "b70e0cbd6bb4bf7f321390b94a03c1d356c21122343280d6115c1d21",
        "bd376388b5f723fb4c22dfe6cd4375a05a07476444d5819985007e34",
        "ffffffffffffffffffffffffffff16a2e0b8f03e13dd29455c5c2a3d",
    ],
);

/// secP256k1 (SEC 2 v2 §2.4.1).
pub static SEC_P256K1: [u8; 221] = blob_typed(
    32,
    1,
    1,
    [
        "fffffffffffffffffffffffffffffffffffffffffffffffffffffffefffffc2f",
        "0000000000000000000000000000000000000000000000000000000000000000",
        "0000000000000000000000000000000000000000000000000000000000000007",
        "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
        "483ada7726a3c4655da4fbfc0e1108a8fd17b448a68554199c47d08ffb10d4b8",
        "fffffffffffffffffffffffffffffffebaaedce6af48a03bbfd25e8cd0364141",
    ],
);

/// brainpoolP256r1 (RFC 5639 §3.4).
pub static BRAINPOOL_P256R1: [u8; 221] = blob_typed(
    32,
    1,
    1,
    [
        "a9fb57dba1eea9bc3e660a909d838d726e3bf623d52620282013481d1f6e5377",
        "7d5a0975fc2c3057eef67530417affe7fb8055c126dc5c6ce94a4b44f330b5d9",
        "26dc5c6ce94a4b44f330b5d9bbd77cbf958416295cf7e1ce6bccdc18ff8c07b6",
        "8bd2aeb9cb7e57cb2c4b482ffc81b7afb9de27e1e3bd23c23a4453bd9ace3262",
        "547ef835c3dac4fd97f8461a14611dc9c27745132ded8e545c1d54c72f046997",
        "a9fb57dba1eea9bc3e660a909d838d718c397aa3b561a6f7901e0e82974856a7",
    ],
);

/// brainpoolP256t1 (RFC 5639 §3.4; p from brainpoolP256r1).
pub static BRAINPOOL_P256T1: [u8; 221] = blob_typed(
    32,
    1,
    1,
    [
        "a9fb57dba1eea9bc3e660a909d838d726e3bf623d52620282013481d1f6e5377",
        "a9fb57dba1eea9bc3e660a909d838d726e3bf623d52620282013481d1f6e5374",
        "662c61c430d84ea4fe66a7733d0b76b7bf93ebc4af2f49256ae58101fee92b04",
        "a3e8eb3cc1cfe7b7732213b23a656149afa142c47aafbc2b79a191562e1305f4",
        "2d996c823439c56d7f7b22e14644417e69bcb6de39d027001dabe8f35b25c9be",
        "a9fb57dba1eea9bc3e660a909d838d718c397aa3b561a6f7901e0e82974856a7",
    ],
);

/// brainpoolP384r1 (RFC 5639 §3.6).
pub static BRAINPOOL_P384R1: [u8; 317] = blob_typed(
    48,
    1,
    1,
    [
        "8cb91e82a3386d280f5d6f7e50e641df152f7109ed5456b412b1da197fb71123acd3a729901d1a71874700133107ec53",
        "7bc382c63d8c150c3c72080ace05afa0c2bea28e4fb22787139165efba91f90f8aa5814a503ad4eb04a8c7dd22ce2826",
        "04a8c7dd22ce28268b39b55416f0447c2fb77de107dcd2a62e880ea53eeb62d57cb4390295dbc9943ab78696fa504c11",
        "1d1c64f068cf45ffa2a63a81b7c13f6b8847a3e77ef14fe3db7fcafe0cbd10e8e826e03436d646aaef87b2e247d4af1e",
        "8abe1d7520f9c2a45cb1eb8e95cfd55262b70b29feec5864e19c054ff99129280e4646217791811142820341263c5315",
        "8cb91e82a3386d280f5d6f7e50e641df152f7109ed5456b31f166e6cac0425a7cf3ab6af6b7fc3103b883202e9046565",
    ],
);

/// brainpoolP384t1 (RFC 5639 §3.6; p from brainpoolP384r1).
pub static BRAINPOOL_P384T1: [u8; 317] = blob_typed(
    48,
    1,
    1,
    [
        "8cb91e82a3386d280f5d6f7e50e641df152f7109ed5456b412b1da197fb71123acd3a729901d1a71874700133107ec53",
        "8cb91e82a3386d280f5d6f7e50e641df152f7109ed5456b412b1da197fb71123acd3a729901d1a71874700133107ec50",
        "7f519eada7bda81bd826dba647910f8c4b9346ed8ccdc64e4b1abd11756dce1d2074aa263b88805ced70355a33b471ee",
        "18de98b02db9a306f2afcd7235f72a819b80ab12ebd653172476fecd462aabffc4ff191b946a5f54d8d0aa2f418808cc",
        "25ab056962d30651a114afd2755ad336747f93475b7a1fca3b88f2b6a208ccfe469408584dc2b2912675bf5b9e582928",
        "8cb91e82a3386d280f5d6f7e50e641df152f7109ed5456b31f166e6cac0425a7cf3ab6af6b7fc3103b883202e9046565",
    ],
);

/// curve25519 (RFC 7748 §4.1: p, A, U(P), V(P), order; Windows writes B as 0 and the cofactor 8, a Montgomery curve, type 3).
pub static CURVE25519: [u8; 221] = blob_typed(
    32,
    3,
    8,
    [
        "7fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffed",
        "0000000000000000000000000000000000000000000000000000000000076d06",
        "0000000000000000000000000000000000000000000000000000000000000000",
        "0000000000000000000000000000000000000000000000000000000000000009",
        "20ae19a1b8a086b4e01edd2c7748d14c923d4d7e6d7c61b229e9c5a27eced3d9",
        "1000000000000000000000000000000014def9dea2f79cd65812631a5cf5d3ed",
    ],
);

/// The curves a program can set: the six run r2 set (`setprop curve-*`),
/// then every other listed name a crate implements (D624 item 3).
pub static MODELLED: [Curve; 19] = [
    Curve { name: "nistP256", bits: 256, agreement_only: false, params: Some(&NIST_P256), id: Id::P256 },
    Curve { name: "nistP384", bits: 384, agreement_only: false, params: Some(&NIST_P384), id: Id::P384 },
    Curve { name: "nistP521", bits: 521, agreement_only: false, params: Some(&NIST_P521), id: Id::P521 },
    Curve { name: "curve25519", bits: 255, agreement_only: true, params: Some(&CURVE25519), id: Id::X25519 },
    Curve { name: "secP256k1", bits: 256, agreement_only: false, params: Some(&SEC_P256K1), id: Id::K256 },
    Curve {
        name: "brainpoolP256r1",
        bits: 256,
        agreement_only: false,
        params: Some(&BRAINPOOL_P256R1),
        id: Id::Bp256r1,
    },
    Curve {
        name: "brainpoolP256t1",
        bits: 256,
        agreement_only: false,
        params: Some(&BRAINPOOL_P256T1),
        id: Id::Bp256t1,
    },
    Curve {
        name: "brainpoolP384r1",
        bits: 384,
        agreement_only: false,
        params: Some(&BRAINPOOL_P384R1),
        id: Id::Bp384r1,
    },
    Curve {
        name: "brainpoolP384t1",
        bits: 384,
        agreement_only: false,
        params: Some(&BRAINPOOL_P384T1),
        id: Id::Bp384t1,
    },
    Curve { name: "nistP192", bits: 192, agreement_only: false, params: Some(&NIST_P192), id: Id::P192 },
    Curve { name: "secP192r1", bits: 192, agreement_only: false, params: Some(&NIST_P192), id: Id::P192 },
    Curve { name: "x962P192v1", bits: 192, agreement_only: false, params: Some(&NIST_P192), id: Id::P192 },
    Curve { name: "nistP224", bits: 224, agreement_only: false, params: Some(&NIST_P224), id: Id::P224 },
    Curve { name: "secP224r1", bits: 224, agreement_only: false, params: Some(&NIST_P224), id: Id::P224 },
    Curve { name: "wtls12", bits: 224, agreement_only: false, params: Some(&NIST_P224), id: Id::P224 },
    Curve { name: "secP256r1", bits: 256, agreement_only: false, params: Some(&NIST_P256), id: Id::P256 },
    Curve { name: "x962P256v1", bits: 256, agreement_only: false, params: Some(&NIST_P256), id: Id::P256 },
    Curve { name: "secP384r1", bits: 384, agreement_only: false, params: Some(&NIST_P384), id: Id::P384 },
    Curve { name: "secP521r1", bits: 521, agreement_only: false, params: Some(&NIST_P521), id: Id::P521 },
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
