//! Secret agreement objects and `BCryptDeriveKey` (D620 items 2 to 4 as
//! native run r1 settles them, D624 item 8): the secret object's layout,
//! the six KDF names, their parameter rules and Task 36's constructions over
//! the secret's bytes.
//!
//! A secret holds the agreement's shared value Z as SP 800-56A and RFC 7748
//! define it (the x-coordinate big-endian, curve25519's string as RFC 7748
//! writes it). r1 shows every KDF but `TRUNCATE` computing over Z itself
//! (`derive-hash-*`, `-hmac-*`, `-tlsprf-*`, `-concat-all` recomputed from
//! the fixtures), and `TRUNCATE` answering Z reversed ("the little-endian
//! representation", Learn), a shorter output keeping its last bytes
//! (`derive-dh truncate16`).

extern crate alloc;

use crate::hash::{self, HashAlg};
use crate::kdf::{self, Lookup, Named, Param};
use crate::names::{self, Matched};
use crate::status::*;
use alloc::vec::Vec;

/// Z of a 4096-bit DH group, the longest.
pub const MAX_Z: u32 = 512;

nt_types::abi_struct! {
    #[layout(size = 560, no_padding)]
    /// A secret object (D616 item 3): a process-heap block of this size with
    /// the hash objects' header ([`crate::hash::ObjectHeader`]: tag
    /// `SECRET`, the private key's algorithm in `alg`, [`flag`] in `flags`,
    /// the busy word, the provider in `provider`, Z's length in `count`),
    /// then Z. bcrypt.dll reaches each field through its address (D688
    /// rule 1).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Secret {
        pub head: crate::hash::ObjectHeader = 0,
        pub z: [u8; MAX_Z as usize] = 48,
    }
}

/// The secret's flag word.
pub mod flag {
    /// Z was used by `SP800_56A_CONCAT` and destroyed (D624 item 8: an
    /// inference from r1, every derivation after `derive-concat-all` is
    /// `STATUS_INVALID_PARAMETER`; SP 800-56A Rev. 3 §5.8 has Z destroyed
    /// after its use).
    pub const SPENT: u32 = 0x1;
}

/// `KDF_USE_SECRET_AS_HMAC_KEY_FLAG`.
pub const USE_SECRET_AS_HMAC_KEY: u32 = 0x1;

/// The parameter types `BCryptDeriveKey` reads (SDK `bcrypt.h`).
pub mod ty {
    pub const HASH_ALGORITHM: u32 = 0x0;
    pub const SECRET_PREPEND: u32 = 0x1;
    pub const SECRET_APPEND: u32 = 0x2;
    pub const HMAC_KEY: u32 = 0x3;
    pub const TLS_PRF_LABEL: u32 = 0x4;
    pub const TLS_PRF_SEED: u32 = 0x5;
    pub const TLS_PRF_PROTOCOL: u32 = 0x7;
    pub const ALGORITHMID: u32 = 0x8;
    pub const PARTYUINFO: u32 = 0x9;
    pub const PARTYVINFO: u32 = 0xA;
    pub const SUPPPUBINFO: u32 = 0xB;
    pub const SUPPPRIVINFO: u32 = 0xC;
}

/// `BCryptDeriveKey`'s KDF names (Learn; r1 `derive-noparams-*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kdf {
    Hash,
    Hmac,
    TlsPrf,
    Concat,
    Truncate,
    Hkdf,
}

const NAMES: [&str; 6] = ["HASH", "HMAC", "TLS_PRF", "SP800_56A_CONCAT", "TRUNCATE", "HKDF"];

/// The KDF a program names, exactly (r1: `hash`, the empty name, `SHA256`
/// and Task 36's `BCryptKeyDerivation` names are `STATUS_NOT_SUPPORTED`; a
/// NULL name is the caller's `STATUS_INVALID_PARAMETER`).
pub fn kdf_name(read: impl FnMut(usize) -> u16) -> Result<Kdf, u32> {
    match names::compare(&NAMES, read) {
        Matched::Exact(i) => Ok([Kdf::Hash, Kdf::Hmac, Kdf::TlsPrf, Kdf::Concat, Kdf::Truncate, Kdf::Hkdf][i]),
        _ => Err(NOT_SUPPORTED),
    }
}

/// `BCryptDeriveKey`'s checks after the secret handle (r1 `prec-derive`,
/// `derive-args`, `derive-hash-flags`): a NULL `pcbResult`, flags other than
/// `KDF_USE_SECRET_AS_HMAC_KEY_FLAG`, and a NULL KDF name are
/// `STATUS_INVALID_PARAMETER`, in that order.
pub fn args(result_null: bool, flags: u32, kdf_null: bool) -> Result<(), u32> {
    if result_null || flags & !USE_SECRET_AS_HMAC_KEY != 0 || kdf_null { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// What a derivation computes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// H(prepends ‖ Z ‖ appends).
    Hash(HashAlg),
    /// HMAC(key, prepends ‖ Z ‖ appends), keyed with `KDF_HMAC_KEY` or Z.
    Hmac(HashAlg, bool),
    /// The TLS 1.0 PRF (also SSL 2, SSL 3, TLS 1.1 and DTLS 1.0).
    Tls10,
    /// TLS 1.2's P_hash (also DTLS 1.2).
    Tls12(HashAlg),
    /// SP 800-56A's concatenation KDF.
    Concat(HashAlg),
    Truncate,
}

/// A planned derivation: what, and how many bytes come out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub how: How,
    /// The bytes written and stored in `*pcbResult`.
    pub out_len: u32,
}

/// The first buffer of type `t`.
fn first(list: &[(u32, Param)], t: u32) -> Option<Param> {
    list.iter().find(|(ty, _)| *ty == t).map(|(_, p)| *p)
}

/// A hash parameter as Task 36 reads one (D585 item 5): a zero or odd
/// length is `STATUS_INVALID_PARAMETER`, a NULL buffer with a length faults,
/// a name not among the fixed-length hashes `STATUS_NOT_SUPPORTED`.
fn hash_param(p: Option<Param>, read: &mut dyn FnMut(Param, usize) -> u16) -> Result<Option<HashAlg>, u32> {
    let Some(p) = p else { return Ok(None) };
    if p.cb == 0 || !p.cb.is_multiple_of(2) {
        return Err(INVALID_PARAMETER);
    }
    if p.faults() {
        return Err(ACCESS_VIOLATION);
    }
    // The name's NUL must lie within the buffer (r2 `derive2-list
    // hash-no-nul: st=0xc000000d`, D625 item 4).
    if !kdf::has_nul((p.cb / 2) as usize, |i| read(p, i)) {
        return Err(INVALID_PARAMETER);
    }
    match kdf::lookup((p.cb / 2) as usize, |i| read(p, i)) {
        Lookup::Known(Named::Hash(h)) => Ok(Some(h)),
        _ => Err(NOT_SUPPORTED),
    }
}

/// `BCryptDeriveKey`'s rules once the list is read (r1 `derive-*`, D624
/// item 8). `list` holds every buffer in order; `query` is a NULL output or
/// a zero `cbDerivedKey` (r1 `derive-hash-lengths len0: st=0x0 res=32`);
/// `z_len` the secret's length; `concat_default` the hash SP 800-56A takes
/// (the secret's strength; a hash in the list is ignored, r2); `spent` the secret's [`flag::SPENT`]. `read`
/// gives a buffer's UTF-16 units, `int` a 4-byte integer.
#[allow(clippy::too_many_arguments)]
pub fn plan(
    kdf: Kdf,
    list: &[(u32, Param)],
    flags: u32,
    query: bool,
    cb: u32,
    z_len: u32,
    concat_default: HashAlg,
    spent: bool,
    read: &mut dyn FnMut(Param, usize) -> u16,
    int: &mut dyn FnMut(Param) -> u32,
) -> Result<Plan, u32> {
    if spent {
        return Err(INVALID_PARAMETER);
    }
    let copied = |natural: u32| if query { natural } else { cb.min(natural) };
    match kdf {
        Kdf::Hash => {
            let h = hash_param(first(list, ty::HASH_ALGORITHM), read)?.unwrap_or(HashAlg::Sha1);
            Ok(Plan { how: How::Hash(h), out_len: copied(h.digest_len() as u32) })
        }
        Kdf::Hmac => {
            let h = hash_param(first(list, ty::HASH_ALGORITHM), read)?.unwrap_or(HashAlg::Sha1);
            let key = first(list, ty::HMAC_KEY).is_some();
            let secret_key = flags & USE_SECRET_AS_HMAC_KEY != 0;
            if !query && key == secret_key {
                // Neither a key nor the flag, or both (r1 `derive-hmac-no-key`,
                // `-key-and-flag`); a size query does not look (`noparams-HMAC`).
                return Err(INVALID_PARAMETER);
            }
            Ok(Plan { how: How::Hmac(h, secret_key), out_len: copied(h.digest_len() as u32) })
        }
        Kdf::TlsPrf => {
            if query {
                return Ok(Plan { how: How::Tls10, out_len: 48 });
            }
            let label = first(list, ty::TLS_PRF_LABEL);
            let seed = first(list, ty::TLS_PRF_SEED);
            if label.is_none() || seed.is_none() || cb != 48 {
                return Err(INVALID_PARAMETER);
            }
            let protocol = match first(list, ty::TLS_PRF_PROTOCOL) {
                None => 0x0301,
                Some(p) if p.cb == 4 => {
                    if p.faults() {
                        return Err(ACCESS_VIOLATION);
                    }
                    int(p)
                }
                Some(_) => return Err(INVALID_PARAMETER),
            };
            let how = match protocol {
                0x0002 | 0x0300 | 0x0301 | 0x0302 | 0xfeff => How::Tls10,
                // TLS 1.2 and DTLS 1.2, and any later value (r2
                // `derive2-tlsprf-tls13`: 0x0304 gives TLS 1.2's PRF with
                // SHA-256; other values are an inference, D625 item 4).
                _ => match hash_param(first(list, ty::HASH_ALGORITHM), read)? {
                    None | Some(HashAlg::Sha256) => How::Tls12(HashAlg::Sha256),
                    Some(HashAlg::Sha384) => How::Tls12(HashAlg::Sha384),
                    Some(_) => return Err(NOT_SUPPORTED),
                },
            };
            Ok(Plan { how, out_len: 48 })
        }
        Kdf::Concat => {
            let parts = [ty::ALGORITHMID, ty::PARTYUINFO, ty::PARTYVINFO].map(|t| first(list, t));
            if parts.iter().any(Option::is_none) {
                return Err(INVALID_PARAMETER);
            }
            // The hash matches the secret's strength whatever the list says
            // (r2 `derive2-concat-no-hash`, `-sha512-32`, `-sha1-16` give one
            // SHA-256 output on P-256; P-384 SHA-384, P-521 SHA-512); a size
            // query answers its length (`derive2-concat-query res=32`).
            let h = concat_default;
            let out_len = if query { h.digest_len() as u32 } else { cb };
            Ok(Plan { how: How::Concat(h), out_len })
        }
        Kdf::Truncate => Ok(Plan { how: How::Truncate, out_len: copied(z_len) }),
        // A secret cannot be prepared for HKDF on 26100: its properties are
        // `STATUS_INVALID_HANDLE` and every HKDF derivation in r1 is
        // `STATUS_INVALID_PARAMETER` (`derive-hkdf-secret-*`).
        Kdf::Hkdf => Err(INVALID_PARAMETER),
    }
}

/// The bytes of every buffer of type `t`, in order.
fn all<'a>(list: &'a [(u32, &'a [u8])], t: u32) -> impl Iterator<Item = &'a [u8]> {
    list.iter().filter(move |(ty, _)| *ty == t).map(|(_, b)| *b)
}

fn first_bytes<'a>(list: &'a [(u32, &'a [u8])], t: u32) -> &'a [u8] {
    all(list, t).next().unwrap_or(&[])
}

/// Run `plan` over Z with the list's bytes into `out` (`plan.out_len`
/// bytes).
pub fn run(plan: &Plan, z: &[u8], list: &[(u32, &[u8])], out: &mut [u8]) {
    let mut parts: Vec<&[u8]> = all(list, ty::SECRET_PREPEND).collect();
    parts.push(z);
    parts.extend(all(list, ty::SECRET_APPEND));
    let mut full = [0u8; 64];
    match plan.how {
        How::Hash(h) => {
            let n = h.digest(&parts, &mut full);
            out.copy_from_slice(&full[..n][..out.len()]);
        }
        How::Hmac(h, secret_key) => {
            let key = if secret_key { z } else { first_bytes(list, ty::HMAC_KEY) };
            kdf::with_mac(hash::Kind::Hmac(h), key, |m| m.mac(&parts, &mut full[..h.digest_len()]));
            out.copy_from_slice(&full[..out.len()]);
        }
        How::Tls10 => kdf::tls10_prf(z, first_bytes(list, ty::TLS_PRF_LABEL), first_bytes(list, ty::TLS_PRF_SEED), out),
        How::Tls12(h) => {
            out.fill(0);
            let label = first_bytes(list, ty::TLS_PRF_LABEL);
            let seed = first_bytes(list, ty::TLS_PRF_SEED);
            kdf::with_mac(hash::Kind::Hmac(h), z, |m| kdf::p_hash(m, &[label, seed], out, true));
        }
        How::Concat(h) => {
            let other: Vec<&[u8]> =
                [ty::ALGORITHMID, ty::PARTYUINFO, ty::PARTYVINFO, ty::SUPPPUBINFO, ty::SUPPPRIVINFO]
                    .iter()
                    .map(|&t| first_bytes(list, t))
                    .collect();
            kdf::with_mac(hash::Kind::Plain(h), &[], |m| kdf::sp800_56a(m, z, &other, out));
        }
        How::Truncate => {
            // Z reversed, its last `out.len()` bytes.
            let n = out.len();
            let rev: Vec<u8> = z.iter().rev().copied().collect();
            out.copy_from_slice(&rev[rev.len() - n..]);
        }
    }
    hash::wipe(&mut full);
}
