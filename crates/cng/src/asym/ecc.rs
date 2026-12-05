//! ECDH and ECDSA keys (D618 items 1, 3 and 6, D619 item 2, D620 item 1,
//! D624 items 3, 4 and 7): `BCRYPT_ECCKEY_BLOB` and
//! `BCRYPT_ECCFULLKEY_BLOB` translation with checked lengths, generation,
//! ECDSA's raw r ‖ s signatures, and the agreement's shared value, over the
//! RustCrypto curve crates and `x25519-dalek` (D617 item 1).
//!
//! A key's material is X ‖ Y [‖ d], each the blob's `cbKey` bytes wide,
//! big-endian: the longer of the field's and the order's lengths (r1
//! `eccblob-curve-params-secP160k1 ecdh-cbkey=21`: a 20-byte field, a
//! 21-byte order), so on the five curves whose order is a byte longer than
//! their field X and Y carry a leading zero byte in the material (the key
//! blob moves that byte after each coordinate, r4, see [`import`]);
//! curve25519 keeps Windows'
//! bytes (r1 `fixture-ecdh-curve25519`: X is the RFC 7748 encoding of u, Y
//! is zero, d the clamped RFC 7748 scalar string).
//!
//! The curves without a RustCrypto crate of their own (slice 2b: the
//! 160-bit SEC and WTLS curves, secP192k1, secP224k1, brainpoolP160 to
//! brainpoolP512 r1/t1 except 256 and 384, the X9.62 192- and 239-bit
//! curves, ec192wapi) are [`weier`]'s, built over `primefield` and
//! `primeorder` as `bp256` builds its own.

extern crate alloc;

use super::{Family, INVALID_SIGNATURE, Rng, Stage, key_flag};
use crate::curves::{EccParameterHeader, Id, MODELLED};
use crate::status::*;
use alloc::vec;
use alloc::vec::Vec;
use ecdsa::EcdsaCurve;
use elliptic_curve::point::AffineCoordinates;
use elliptic_curve::sec1::{FromSec1Point, ModulusSize, ToSec1Point};
use elliptic_curve::{CurveArithmetic, FieldBytesSize, Generate, PrimeCurve, PublicKey, SecretKey};
use nt_types::abi::Plain;
use zeroize::Zeroize;

pub(crate) mod weier;

/// A curve the `ecdsa` and `elliptic-curve` crates compute on.
pub trait Weierstrass:
    CurveArithmetic<
        AffinePoint: FromSec1Point<Self> + ToSec1Point<Self>,
        Scalar: elliptic_curve::ops::Invert<Output = elliptic_curve::subtle::CtOption<elliptic_curve::Scalar<Self>>>,
    > + EcdsaCurve
    + PrimeCurve<FieldBytesSize: ModulusSize>
{
}

impl<C> Weierstrass for C where
    C: CurveArithmetic<
            AffinePoint: FromSec1Point<C> + ToSec1Point<C>,
            Scalar: elliptic_curve::ops::Invert<Output = elliptic_curve::subtle::CtOption<elliptic_curve::Scalar<C>>>,
        > + EcdsaCurve
        + PrimeCurve<FieldBytesSize: ModulusSize>
{
}

macro_rules! weierstrass {
    ($id:expr, $C:ident => $body:expr, $x25519:expr) => {
        match $id {
            Id::P192 => {
                type $C = p192::NistP192;
                $body
            }
            Id::P224 => {
                type $C = p224::NistP224;
                $body
            }
            Id::P256 => {
                type $C = p256::NistP256;
                $body
            }
            Id::P384 => {
                type $C = p384::NistP384;
                $body
            }
            Id::P521 => {
                type $C = p521::NistP521;
                $body
            }
            Id::K256 => {
                type $C = k256::Secp256k1;
                $body
            }
            Id::Bp256r1 => {
                type $C = bp256::BrainpoolP256r1;
                $body
            }
            Id::Bp256t1 => {
                type $C = bp256::BrainpoolP256t1;
                $body
            }
            Id::Bp384r1 => {
                type $C = bp384::BrainpoolP384r1;
                $body
            }
            Id::Bp384t1 => {
                type $C = bp384::BrainpoolP384t1;
                $body
            }
            Id::SecP160k1 => {
                type $C = weier::SecP160k1;
                $body
            }
            Id::SecP160r1 => {
                type $C = weier::SecP160r1;
                $body
            }
            Id::SecP160r2 => {
                type $C = weier::SecP160r2;
                $body
            }
            Id::Wtls9 => {
                type $C = weier::Wtls9;
                $body
            }
            Id::SecP192k1 => {
                type $C = weier::SecP192k1;
                $body
            }
            Id::SecP224k1 => {
                type $C = weier::SecP224k1;
                $body
            }
            Id::Bp160r1 => {
                type $C = weier::BrainpoolP160r1;
                $body
            }
            Id::Bp160t1 => {
                type $C = weier::BrainpoolP160t1;
                $body
            }
            Id::Bp192r1 => {
                type $C = weier::BrainpoolP192r1;
                $body
            }
            Id::Bp192t1 => {
                type $C = weier::BrainpoolP192t1;
                $body
            }
            Id::Bp224r1 => {
                type $C = weier::BrainpoolP224r1;
                $body
            }
            Id::Bp224t1 => {
                type $C = weier::BrainpoolP224t1;
                $body
            }
            Id::Bp320r1 => {
                type $C = weier::BrainpoolP320r1;
                $body
            }
            Id::Bp320t1 => {
                type $C = weier::BrainpoolP320t1;
                $body
            }
            Id::Bp512r1 => {
                type $C = weier::BrainpoolP512r1;
                $body
            }
            Id::Bp512t1 => {
                type $C = weier::BrainpoolP512t1;
                $body
            }
            Id::X962P192v2 => {
                type $C = weier::X962P192v2;
                $body
            }
            Id::X962P192v3 => {
                type $C = weier::X962P192v3;
                $body
            }
            Id::X962P239v1 => {
                type $C = weier::X962P239v1;
                $body
            }
            Id::X962P239v2 => {
                type $C = weier::X962P239v2;
                $body
            }
            Id::X962P239v3 => {
                type $C = weier::X962P239v3;
                $body
            }
            Id::Ec192Wapi => {
                type $C = weier::Ec192Wapi;
                $body
            }
            Id::X25519 => $x25519,
        }
    };
}

/// The bit lengths of the field's prime p and of the subgroup order n
/// (the curve's `ECCParameters`; `asym_curve_tests` checks every modelled
/// curve's against its blob).
fn bits(id: Id) -> (u32, u32) {
    match id {
        Id::SecP160k1 | Id::SecP160r1 | Id::SecP160r2 | Id::Wtls9 => (160, 161),
        Id::Bp160r1 | Id::Bp160t1 => (160, 160),
        Id::P192 | Id::SecP192k1 | Id::Bp192r1 | Id::Bp192t1 | Id::X962P192v2 | Id::X962P192v3 | Id::Ec192Wapi => {
            (192, 192)
        }
        Id::P224 | Id::Bp224r1 | Id::Bp224t1 => (224, 224),
        Id::SecP224k1 => (224, 225),
        Id::X962P239v1 | Id::X962P239v2 | Id::X962P239v3 => (239, 239),
        Id::X25519 => (255, 253),
        Id::P256 | Id::K256 | Id::Bp256r1 | Id::Bp256t1 => (256, 256),
        Id::Bp320r1 | Id::Bp320t1 => (320, 320),
        Id::P384 | Id::Bp384r1 | Id::Bp384t1 => (384, 384),
        Id::Bp512r1 | Id::Bp512t1 => (512, 512),
        Id::P521 => (521, 521),
    }
}

/// The prime's length in bytes: `cbFieldLength`, the width of the
/// parameters' p, a, b, Gx and Gy, of a full blob's Qx and Qy, and of the
/// agreement's shared value.
pub fn prime_len(id: Id) -> usize {
    bits(id).0.div_ceil(8) as usize
}

/// The subgroup order's length in bytes: `cbSubgroupOrder`, each of r and
/// s, and a full blob's d.
pub fn order_len(id: Id) -> usize {
    bits(id).1.div_ceil(8) as usize
}

/// `cbKey`: each coordinate's and d's width in the key material and in a
/// `BCRYPT_ECCKEY_BLOB`, the longer of [`prime_len`] and [`order_len`]
/// (r1 `eccblob-curve-params-secP160k1 ecdh-cbkey=21`,
/// `-secP224k1 ecdh-cbkey=29`); the field's length on every other curve.
pub fn field_len(id: Id) -> usize {
    prime_len(id).max(order_len(id))
}

/// A key's `KeyLength` and `KeyStrength`: the order's bit length (r1
/// `props-ecdh-curve25519 KeyLength=253`, `gen-curve-on-key-ecdsa-brainpoolP512t1
/// keylength-before=512`).
pub fn key_bits(id: Id) -> u32 {
    bits(id).1
}

/// `PublicKeyLength`: the field's bit length (r1 `props-ecdh-curve25519
/// PublicKeyLength=255`).
pub fn field_bits(id: Id) -> u32 {
    bits(id).0
}

// ------------------------------------------------------------ blobs

/// Which blob layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Public,
    Private,
    FullPublic,
    FullPrivate,
}

/// The magic of a `family` key on `id` (SDK `bcrypt.h`; r1: the generic
/// algorithms export the named magics on P-256, P-384 and P-521 under any
/// of their names, `gen-curve-on-key-ecdh-nistP256 magic=0x314b4345`,
/// `eccblob-curve-params-secP256r1 ecdh-magic=0x314b4345`).
pub fn magic(family: Family, id: Id, private: bool) -> u32 {
    let named = match id {
        Id::P256 => Some(0),
        Id::P384 => Some(1),
        Id::P521 => Some(2),
        _ => None,
    };
    let base = if family == Family::Ecdh { *b"ECK1" } else { *b"ECS1" };
    match named {
        Some(i) => u32::from_le_bytes([base[0], base[1], base[2], b'1' + 2 * i + u8::from(private)]),
        None => {
            let tag = match (family, private) {
                (Family::Ecdh, false) => *b"ECKP",
                (Family::Ecdh, true) => *b"ECKV",
                (_, false) => *b"ECDP",
                (_, true) => *b"ECDV",
            };
            u32::from_le_bytes(tag)
        }
    }
}

/// What a magic says: its family, whether it is private, and the named
/// curve it fixes.
fn of_magic(m: u32) -> Option<(Family, bool, Option<Id>)> {
    let b = m.to_le_bytes();
    let family = match &b[..3] {
        b"ECK" => Family::Ecdh,
        b"ECS" => Family::Ecdsa,
        b"ECD" if matches!(b[3], b'P' | b'V') => return Some((Family::Ecdsa, b[3] == b'V', None)),
        _ => return None,
    };
    match b[3] {
        b'1'..=b'6' => {
            let i = b[3] - b'1';
            let id = [Id::P256, Id::P384, Id::P521][(i / 2) as usize];
            Some((family, i % 2 == 1, Some(id)))
        }
        b'P' | b'V' if family == Family::Ecdh => Some((family, b[3] == b'V', None)),
        _ => None,
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `BCRYPT_ECCKEY_BLOB` (mingw-w64's `bcrypt.h`): the header of an ECC
    /// key blob, X, Y (and d) after it. The blob headers here are parsed
    /// and built as bytes (D688 rule 12).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EccKeyBlob {
        pub magic: u32 = 0,
        pub cb_key: u32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `BCRYPT_ECCFULLKEY_BLOB` (mingw-w64's `bcrypt.h`): the magic, then
    /// the curve's `ECCParameters` blob, whose header this is the rest of;
    /// Qx, Qy (and d) after the parameters.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EccFullKeyBlob {
        pub magic: u32 = 0,
        pub params: EccParameterHeader = 4,
    }
}

/// `BCryptExportKey` of `material` on curve `curve` ([`MODELLED`] index):
/// `BCRYPT_ECCKEY_BLOB` (magic, cbKey, X, Y [, d], each `cbKey` bytes) or
/// `BCRYPT_ECCFULLKEY_BLOB` (magic, then the curve's `ECCParameters`, then
/// Qx, Qy [, d]) (r1 `eccblob-*-export`). A full blob's Qx and Qy are
/// `cbFieldLength` bytes and its d `cbSubgroupOrder` bytes (Learn,
/// `BCRYPT_ECCFULLKEY_BLOB`), which differ from `cbKey` only on the five
/// curves whose order is longer than the field (no run shows those yet). A
/// private blob of a public key is `STATUS_INVALID_PARAMETER` (D624 item 4).
pub fn export(family: Family, curve: usize, material: &[u8], form: Form) -> Result<Vec<u8>, u32> {
    let c = MODELLED[curve];
    let k = field_len(c.id);
    let private = matches!(form, Form::Private | Form::FullPrivate);
    if private && material.len() < 3 * k {
        return Err(INVALID_PARAMETER);
    }
    if material.len() < 2 * k {
        return Err(INVALID_HANDLE);
    }
    let mut out = Vec::new();
    let magic = magic(family, c.id, private);
    match form {
        Form::Public | Form::Private => {
            // Each coordinate at the field's width at the start of its
            // cbKey slot, d right-aligned in its own (see [`import`]).
            let f = prime_len(c.id);
            super::push_header(&mut out, EccKeyBlob { magic, cb_key: k as u32 });
            for i in 0..2 {
                out.extend_from_slice(&material[i * k + (k - f)..(i + 1) * k]);
                out.resize(out.len() + (k - f), 0);
            }
            if private {
                out.extend_from_slice(&material[2 * k..3 * k]);
            }
        }
        Form::FullPublic | Form::FullPrivate => {
            // `dwMagic`, then the curve's parameter blob, which starts with
            // the rest of the `BCRYPT_ECCFULLKEY_BLOB` header.
            let params = c.params.ok_or(NOT_IMPLEMENTED)?;
            super::push_header(&mut out, magic);
            out.extend_from_slice(params);
            let (f, o) = (prime_len(c.id), order_len(c.id));
            out.extend_from_slice(&material[k - f..k]);
            out.extend_from_slice(&material[2 * k - f..2 * k]);
            if private {
                out.extend_from_slice(&material[3 * k - o..3 * k]);
            }
        }
    }
    Ok(out)
}

/// The modelled curve whose `ECCParameters` are `params` (D624 item 3: a
/// curve given by parameters no modelled curve has is D616 item 6's
/// blocker, `STATUS_NOT_IMPLEMENTED`).
fn by_params(params: &[u8]) -> Result<usize, u32> {
    MODELLED.iter().position(|c| c.params == Some(params)).ok_or(NOT_IMPLEMENTED)
}

/// `BCryptImportKeyPair` of an ECC blob (r1 `eccblob-cross`,
/// `-malformed-public`, `-malformed-private`, D624 item 7):
/// - a short header, an input shorter than the blob (longer is fine), a
///   `cbKey` other than the curve's, a magic of the other family, of the
///   other kind or of another named curve, and a full blob of another curve,
///   are `STATUS_INVALID_PARAMETER`;
/// - a named magic or a full blob gives a generic algorithm without a curve
///   its curve (a full blob's key then has no curve name);
/// - the point must be on the curve, not the identity, its coordinates
///   below p; d must be in [1, n - 1] and give the point, unless
///   `BCRYPT_NO_KEY_VALIDATION` (d is always checked); a private blob with
///   a zero point gets the point d gives;
/// - a full blob's Qx and Qy are `cbFieldLength` bytes and its d
///   `cbSubgroupOrder` bytes (see [`export`]); they are widened to `cbKey`.
///
/// `curve` is the handle's curve ([`MODELLED`] index), `fixed` whether the
/// algorithm names it. The curve, the stage, the material and the key's
/// flags.
pub fn import(
    family: Family,
    curve: Option<usize>,
    fixed: bool,
    blob: super::Blob,
    input: &[u8],
    validate: bool,
) -> Result<(usize, Stage, Vec<u8>, u32), u32> {
    use super::Blob;
    let full = matches!(blob, Blob::EccFullPublic | Blob::EccFullPrivate);
    let want_private = match blob {
        Blob::EccPublic | Blob::EccFullPublic | Blob::Public => Some(false),
        Blob::EccPrivate | Blob::EccFullPrivate => Some(true),
        Blob::Private => None,
        _ => return Err(NOT_SUPPORTED),
    };
    let Some(head) = EccKeyBlob::read_from(input) else { return Err(INVALID_PARAMETER) };
    let (mfamily, private, named) = of_magic(head.magic).ok_or(INVALID_PARAMETER)?;
    if mfamily != family || want_private.is_some_and(|w| w != private) {
        return Err(INVALID_PARAMETER);
    }
    let mut flags = 0;
    let (curve, at) = if full {
        // The magic, then the parameter blob, its header first.
        let Some(h) = EccFullKeyBlob::read_from(input) else { return Err(INVALID_PARAMETER) };
        let at = core::mem::offset_of!(EccFullKeyBlob, params) as u64;
        let plen = h.params.blob_len();
        if h.params.version != 1 || input.len() as u64 <= at + plen {
            return Err(INVALID_PARAMETER);
        }
        let given = by_params(&input[at as usize..(at + plen) as usize])?;
        let id = MODELLED[given].id;
        let c = match curve {
            Some(c) if MODELLED[c].id != id => return Err(INVALID_PARAMETER),
            Some(c) => c,
            None => {
                flags |= key_flag::NAMELESS;
                given
            }
        };
        if named.is_some_and(|n| n != id) {
            return Err(INVALID_PARAMETER);
        }
        (c, (at + plen) as usize)
    } else {
        let c = match (curve, named) {
            (Some(c), Some(n)) if MODELLED[c].id != n => return Err(INVALID_PARAMETER),
            (Some(c), _) => c,
            (None, Some(n)) => MODELLED.iter().position(|m| m.id == n).ok_or(INVALID_PARAMETER)?,
            (None, None) => return Err(INVALID_PARAMETER),
        };
        if head.cb_key as usize != field_len(MODELLED[c].id) {
            return Err(INVALID_PARAMETER);
        }
        (c, EccKeyBlob::SIZE)
    };
    let _ = fixed;
    let id = MODELLED[curve].id;
    let f = field_len(id);
    // A full blob packs Qx and Qy at the field's width and d at the order's;
    // a key blob gives each value a cbKey slot, the coordinates at the
    // field's width at the slot's start and d right-aligned, so on the
    // curves whose order is a byte longer than the field each coordinate is
    // followed by a byte (r4 `case1-ecdsa-secP160r1 public=4543445015000000
    // 4b7c...a06f 00 42d2...c806 00`, the point on the curve only so read,
    // and d·G checked; `own-public=0x0`; case r1 refused minwine's
    // right-aligned coordinates; D628 item 2). That byte is not read (Windows
    // writes 0 there; another value is not observed).
    let (stride, cw, dw) = if full { (prime_len(id), prime_len(id), order_len(id)) } else { (f, prime_len(id), f) };
    let need = at + 2 * stride + if private { dw } else { 0 };
    if input.len() < need {
        return Err(INVALID_PARAMETER);
    }
    let mut material = vec![0u8; if private { 3 * f } else { 2 * f }];
    material[f - cw..f].copy_from_slice(&input[at..at + cw]);
    material[2 * f - cw..2 * f].copy_from_slice(&input[at + stride..at + stride + cw]);
    if private {
        material[3 * f - dw..].copy_from_slice(&input[at + 2 * stride..need]);
    }
    if !private {
        if validate && !point_ok(id, &material[..2 * f]) {
            return Err(INVALID_PARAMETER);
        }
        return Ok((curve, Stage::Public, material, flags));
    }
    let derived = match public_of(id, &material[2 * f..]) {
        Some(q) => q,
        None => {
            material.zeroize();
            return Err(INVALID_PARAMETER);
        }
    };
    if material[..2 * f].iter().all(|&b| b == 0) {
        material[..2 * f].copy_from_slice(&derived);
    } else if validate && material[..2 * f] != derived[..] {
        material.zeroize();
        return Err(INVALID_PARAMETER);
    }
    Ok((curve, Stage::Private, material, flags))
}

// ------------------------------------------------------------ arithmetic

fn sec1(x_y: &[u8]) -> Vec<u8> {
    let mut v = vec![0x04];
    v.extend_from_slice(x_y);
    v
}

fn point_ok_on<C: Weierstrass>(x_y: &[u8]) -> bool {
    PublicKey::<C>::from_sec1_bytes(&sec1(x_y)).is_ok()
}

/// Is X ‖ Y a valid public point of `id`? curve25519: any Y (r2
/// `ecc2-x25519 y-nonzero=0x0`) and a u not of small order (r2 refuses u =
/// 0, 1 and p - 1, `peer-u0-import=0xc000000d`): a point of order dividing
/// the cofactor 8 is the only kind a clamped scalar (a multiple of 8) sends
/// to u = 0, so one fixed clamped scalar tells them apart (D625 item 1).
pub fn point_ok(id: Id, x_y: &[u8]) -> bool {
    weierstrass!(id, C => point_ok_on::<C>(x_y), {
        let Ok(u) = <[u8; 32]>::try_from(&x_y[..32]) else { return false };
        let mut k = [0u8; 32];
        k[0] = 8;
        k[31] = 0x40;
        x25519_dalek::x25519(k, u) != [0u8; 32]
    })
}

fn public_on<C: Weierstrass>(d: &[u8]) -> Option<Vec<u8>> {
    let sk = SecretKey::<C>::from_slice(d).ok()?;
    let p = sk.public_key().to_sec1_point(false);
    Some(p.as_bytes()[1..].to_vec())
}

/// X ‖ Y of private scalar `d` (big-endian, `field_len` bytes), `None` for
/// a scalar outside [1, n - 1].
pub fn public_of(id: Id, d: &[u8]) -> Option<Vec<u8>> {
    weierstrass!(id, C => public_on::<C>(d), {
        let s: [u8; 32] = d.try_into().ok()?;
        let secret = x25519_dalek::StaticSecret::from(s);
        let mut v = x25519_dalek::PublicKey::from(&secret).as_bytes().to_vec();
        v.extend_from_slice(&[0u8; 32]);
        Some(v)
    })
}

fn generate_on<C: Weierstrass>(rng: &mut Rng) -> Result<Vec<u8>, u32> {
    let sk = SecretKey::<C>::try_generate_from_rng(rng).map_err(|e| e.0)?;
    let mut d = sk.to_bytes();
    let mut v = sk.public_key().to_sec1_point(false).as_bytes()[1..].to_vec();
    v.extend_from_slice(&d);
    d.zeroize();
    Ok(v)
}

/// A new key's material on `id`, from `rng`.
pub fn generate(id: Id, rng: &mut Rng) -> Result<Vec<u8>, u32> {
    weierstrass!(id, C => generate_on::<C>(rng), {
        // RFC 7748 §5's scalar, clamped as Windows stores it (r1
        // `fixture-ecdh-curve25519 ... d=08...40`).
        let mut d = [0u8; 32];
        rng.bytes(&mut d)?;
        d[0] &= 248;
        d[31] &= 127;
        d[31] |= 64;
        let mut v = public_of(id, &d).ok_or(INTERNAL_ERROR)?;
        v.extend_from_slice(&d);
        d.zeroize();
        Ok(v)
    })
}

const INTERNAL_ERROR: u32 = 0xC000_00E5;

/// FIPS 186-5 §6.4.1's e of `hash`: its leftmost bits, as many as the
/// order has, when it is longer (otherwise the hash itself). The `ecdsa`
/// crate keeps the leftmost bytes and then their low bits, which is the
/// same only when the order's bit length is a multiple of 8 (not on the
/// 161-, 225-, 239- and 521-bit orders); this hands it a value it leaves
/// as it is. Relies on the curve's serialized width being the order's
/// (`asym_curve_tests` checks it of every curve).
fn leftmost<C: Weierstrass>(hash: &[u8]) -> Vec<u8> {
    use elliptic_curve::bigint::BitOps;
    let n_bits = C::ORDER.bit_width() as usize;
    let n = field_len_of::<C>();
    if 8 * hash.len() <= n_bits {
        return hash.to_vec();
    }
    let mut first = elliptic_curve::FieldBytes::<C>::default();
    first.copy_from_slice(&hash[..n]);
    let mut e = elliptic_curve::field::bytes_to_uint::<C>(&first);
    e >>= 8 * n - n_bits;
    elliptic_curve::field::uint_to_bytes::<C>(&e).to_vec()
}

fn sign_on<C: Weierstrass>(d: &[u8], hash: &[u8], rng: &mut Rng) -> Result<Vec<u8>, u32> {
    use digest::Digest;
    let hash = &leftmost::<C>(hash);
    let sk = SecretKey::<C>::from_slice(d).map_err(|_| INVALID_PARAMETER)?;
    let scalar = sk.to_nonzero_scalar();
    // RFC 6979 with fresh added entropy: a hedged nonce, so two signatures
    // differ as Windows' do (r1 `eccsign-* again-same=no`).
    let mut ad = elliptic_curve::FieldBytes::<C>::default();
    rng.bytes(&mut ad)?;
    let n = field_len_of::<C>();
    let (sig, _) = if n <= 32 {
        ecdsa::hazmat::sign_prehashed_rfc6979::<C, sha2::Sha256>(&scalar, hash, &ad)
    } else if n <= 48 {
        ecdsa::hazmat::sign_prehashed_rfc6979::<C, sha2::Sha384>(&scalar, hash, &ad)
    } else {
        ecdsa::hazmat::sign_prehashed_rfc6979::<C, sha2::Sha512>(&scalar, hash, &ad)
    };
    let _ = sha2::Sha256::output_size();
    Ok(sig.to_bytes().to_vec())
}

fn field_len_of<C: Weierstrass>() -> usize {
    <FieldBytesSize<C> as elliptic_curve::array::typenum::Unsigned>::USIZE
}

/// An ECDSA signature r ‖ s (each the order's width) over `hash` (1 byte or
/// more; FIPS 186-5 §6.4.1's leftmost bits of a longer one) with `d`.
pub fn sign(id: Id, d: &[u8], hash: &[u8], rng: &mut Rng) -> Result<Vec<u8>, u32> {
    weierstrass!(id, C => sign_on::<C>(d, hash, rng), Err(NOT_SUPPORTED))
}

fn verify_on<C: Weierstrass>(x_y: &[u8], hash: &[u8], sig: &[u8]) -> Result<(), u32> {
    let pk = PublicKey::<C>::from_sec1_bytes(&sec1(x_y)).map_err(|_| INVALID_PARAMETER)?;
    let sig = ecdsa::Signature::<C>::from_slice(sig).map_err(|_| INVALID_SIGNATURE)?;
    // Windows accepts either s (n - s verifies alike); the low-S curves'
    // crates check only the low one.
    let sig = sig.normalize_s();
    ecdsa::hazmat::verify_prehashed::<C>(&pk.to_projective(), &leftmost::<C>(hash), &sig).map_err(|_| INVALID_SIGNATURE)
}

/// Verify r ‖ s over `hash` with point X ‖ Y: a signature whose length is
/// not twice the order's is `STATUS_INVALID_PARAMETER` (r1 `eccsign-*-verify
/// short=0xc000000d long=0xc000000d`); r or s zero or out of range, and a
/// mismatch, `STATUS_INVALID_SIGNATURE`.
pub fn verify(id: Id, x_y: &[u8], hash: &[u8], sig: &[u8]) -> Result<(), u32> {
    if sig.len() != 2 * order_len(id) {
        return Err(INVALID_PARAMETER);
    }
    weierstrass!(id, C => verify_on::<C>(x_y, hash, sig), Err(NOT_SUPPORTED))
}

fn agree_on<C: Weierstrass>(d: &[u8], peer: &[u8], width: usize) -> Result<Vec<u8>, u32> {
    let sk = SecretKey::<C>::from_slice(d).map_err(|_| INVALID_PARAMETER)?;
    let pk = PublicKey::<C>::from_sec1_bytes(&sec1(peer)).map_err(|_| INVALID_PARAMETER)?;
    let z = elliptic_curve::ecdh::diffie_hellman(sk.to_nonzero_scalar(), pk.as_affine());
    let _ = pk.as_affine().x();
    // The crate writes x at the curve's serialized width (`cbKey`); x < p.
    let x = z.raw_secret_bytes();
    Ok(x[x.len() - width..].to_vec())
}

/// The shared value of `d` and the peer's X ‖ Y: SP 800-56A §5.7.1.2's
/// x-coordinate, big-endian at the field's width ([`prime_len`], one byte
/// short of `cbKey` on the curves whose order is longer); for curve25519
/// RFC 7748 §5's string (r1 `agree-*`: Windows' `TRUNCATE` answers this
/// value reversed, D624 item 8).
pub fn agree(id: Id, d: &[u8], peer: &[u8]) -> Result<Vec<u8>, u32> {
    weierstrass!(id, C => agree_on::<C>(d, peer, prime_len(id)), {
        let s: [u8; 32] = d.try_into().map_err(|_| INVALID_PARAMETER)?;
        let u: [u8; 32] = peer[..32].try_into().map_err(|_| INVALID_PARAMETER)?; // byte-offset: X25519's key, X
        let secret = x25519_dalek::StaticSecret::from(s);
        Ok(secret.diffie_hellman(&x25519_dalek::PublicKey::from(u)).as_bytes().to_vec())
    })
}
