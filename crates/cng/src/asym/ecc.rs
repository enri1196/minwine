//! ECDH and ECDSA keys (D618 items 1, 3 and 6, D619 item 2, D620 item 1,
//! D624 items 3, 4 and 7): `BCRYPT_ECCKEY_BLOB` and
//! `BCRYPT_ECCFULLKEY_BLOB` translation with checked lengths, generation,
//! ECDSA's raw r ‖ s signatures, and the agreement's shared value, over the
//! RustCrypto curve crates and `x25519-dalek` (D617 item 1).
//!
//! A key's material is X ‖ Y [‖ d], each the blob's `cbKey` bytes wide
//! (the field's length for every curve here), big-endian; curve25519 keeps
//! Windows' bytes (r1 `fixture-ecdh-curve25519`: X is the RFC 7748 encoding
//! of u, Y is zero, d the clamped RFC 7748 scalar string).

extern crate alloc;

use super::{Family, INVALID_SIGNATURE, Rng, Stage, key_flag};
use crate::curves::{Id, MODELLED};
use crate::status::*;
use alloc::vec;
use alloc::vec::Vec;
use ecdsa::EcdsaCurve;
use elliptic_curve::point::AffineCoordinates;
use elliptic_curve::sec1::{FromSec1Point, ModulusSize, ToSec1Point};
use elliptic_curve::{CurveArithmetic, FieldBytesSize, Generate, PrimeCurve, PublicKey, SecretKey};
use zeroize::Zeroize;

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
            Id::X25519 => $x25519,
        }
    };
}

/// The field's length in bytes: `cbKey`, each coordinate's and d's width.
pub fn field_len(id: Id) -> usize {
    match id {
        Id::P192 => 24,
        Id::P224 => 28,
        Id::P256 | Id::K256 | Id::Bp256r1 | Id::Bp256t1 | Id::X25519 => 32,
        Id::P384 | Id::Bp384r1 | Id::Bp384t1 => 48,
        Id::P521 => 66,
    }
}

/// The subgroup order's length in bytes: each of r and s.
pub fn order_len(id: Id) -> usize {
    field_len(id)
}

/// A key's `KeyLength` and `KeyStrength`: the order's bit length (r1
/// `props-ecdh-curve25519 KeyLength=253`, `gen-curve-on-key-ecdsa-brainpoolP512t1
/// keylength-before=512`).
pub fn key_bits(id: Id) -> u32 {
    match id {
        Id::X25519 => 253,
        Id::P521 => 521,
        _ => 8 * field_len(id) as u32,
    }
}

/// `PublicKeyLength`: the field's bit length (r1 `props-ecdh-curve25519
/// PublicKeyLength=255`).
pub fn field_bits(id: Id) -> u32 {
    match id {
        Id::X25519 => 255,
        Id::P521 => 521,
        _ => 8 * field_len(id) as u32,
    }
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

fn word(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]])
}

/// `BCryptExportKey` of `material` on curve `curve` ([`MODELLED`] index):
/// `BCRYPT_ECCKEY_BLOB` (magic, cbKey, X, Y [, d]) or
/// `BCRYPT_ECCFULLKEY_BLOB` (magic, then the curve's `ECCParameters`, then X,
/// Y [, d]) (r1 `eccblob-*-export`). A private blob of a public key is
/// `STATUS_INVALID_PARAMETER` (D624 item 4).
pub fn export(family: Family, curve: usize, material: &[u8], form: Form) -> Result<Vec<u8>, u32> {
    let c = MODELLED[curve];
    let f = field_len(c.id);
    let private = matches!(form, Form::Private | Form::FullPrivate);
    if private && material.len() < 3 * f {
        return Err(INVALID_PARAMETER);
    }
    if material.len() < 2 * f {
        return Err(INVALID_HANDLE);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&magic(family, c.id, private).to_le_bytes());
    match form {
        Form::Public | Form::Private => out.extend_from_slice(&(f as u32).to_le_bytes()),
        Form::FullPublic | Form::FullPrivate => out.extend_from_slice(c.params.ok_or(NOT_IMPLEMENTED)?),
    }
    out.extend_from_slice(&material[..if private { 3 * f } else { 2 * f }]);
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
///   a zero point gets the point d gives.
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
    if input.len() < 8 {
        return Err(INVALID_PARAMETER);
    }
    let (mfamily, private, named) = of_magic(word(input, 0)).ok_or(INVALID_PARAMETER)?;
    if mfamily != family || want_private.is_some_and(|w| w != private) {
        return Err(INVALID_PARAMETER);
    }
    let mut flags = 0;
    let (curve, at) = if full {
        // magic, then the parameter header (version, type, generation
        // algorithm, cbFieldLength, cbSubgroupOrder, cbCofactor, cbSeed).
        if input.len() < 32 {
            return Err(INVALID_PARAMETER);
        }
        let h = |i: usize| u64::from(word(input, 1 + i));
        let plen = 28 + 5 * h(3) + h(4) + h(5) + h(6);
        if h(0) != 1 || input.len() as u64 <= 4 + plen {
            return Err(INVALID_PARAMETER);
        }
        let given = by_params(&input[4..4 + plen as usize])?;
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
        (c, 4 + plen as usize)
    } else {
        let c = match (curve, named) {
            (Some(c), Some(n)) if MODELLED[c].id != n => return Err(INVALID_PARAMETER),
            (Some(c), _) => c,
            (None, Some(n)) => MODELLED.iter().position(|m| m.id == n).ok_or(INVALID_PARAMETER)?,
            (None, None) => return Err(INVALID_PARAMETER),
        };
        if word(input, 1) as usize != field_len(MODELLED[c].id) {
            return Err(INVALID_PARAMETER);
        }
        (c, 8)
    };
    let _ = fixed;
    let id = MODELLED[curve].id;
    let f = field_len(id);
    let need = at + if private { 3 * f } else { 2 * f };
    if input.len() < need {
        return Err(INVALID_PARAMETER);
    }
    let mut material = input[at..need].to_vec();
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

/// Is X ‖ Y a valid public point of `id`? (curve25519: any u; Y zero.)
pub fn point_ok(id: Id, x_y: &[u8]) -> bool {
    weierstrass!(id, C => point_ok_on::<C>(x_y), x_y[32..].iter().all(|&b| b == 0))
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

fn sign_on<C: Weierstrass>(d: &[u8], hash: &[u8], rng: &mut Rng) -> Result<Vec<u8>, u32> {
    use digest::Digest;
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
    ecdsa::hazmat::verify_prehashed::<C>(&pk.to_projective(), hash, &sig).map_err(|_| INVALID_SIGNATURE)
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

fn agree_on<C: Weierstrass>(d: &[u8], peer: &[u8]) -> Result<Vec<u8>, u32> {
    let sk = SecretKey::<C>::from_slice(d).map_err(|_| INVALID_PARAMETER)?;
    let pk = PublicKey::<C>::from_sec1_bytes(&sec1(peer)).map_err(|_| INVALID_PARAMETER)?;
    let z = elliptic_curve::ecdh::diffie_hellman(sk.to_nonzero_scalar(), pk.as_affine());
    let _ = pk.as_affine().x();
    Ok(z.raw_secret_bytes().to_vec())
}

/// The shared value of `d` and the peer's X ‖ Y: SP 800-56A §5.7.1.2's
/// x-coordinate, big-endian at the field's width; for curve25519 RFC 7748
/// §5's string (r1 `agree-*`: Windows' `TRUNCATE` answers this value
/// reversed, D624 item 8).
pub fn agree(id: Id, d: &[u8], peer: &[u8]) -> Result<Vec<u8>, u32> {
    weierstrass!(id, C => agree_on::<C>(d, peer), {
        let s: [u8; 32] = d.try_into().map_err(|_| INVALID_PARAMETER)?;
        let u: [u8; 32] = peer[..32].try_into().map_err(|_| INVALID_PARAMETER)?;
        let secret = x25519_dalek::StaticSecret::from(s);
        Ok(secret.diffie_hellman(&x25519_dalek::PublicKey::from(u)).as_bytes().to_vec())
    })
}
