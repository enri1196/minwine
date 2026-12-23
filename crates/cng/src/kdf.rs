//! Key derivation (M9 Task 36, D582, D585, D586, D592, D593): the seven key
//! derivation algorithms of `BCryptKeyDerivation` over a KDF key,
//! `BCryptDeriveKeyPBKDF2` and `BCryptDeriveKeyCapi`, their argument and
//! parameter-list rules, the KDF key objects (the D579 extension of
//! `BCryptGenerateSymmetricKey` and `BCryptDestroyKey`) and their
//! properties.
//!
//! The constructions are compositions over the hash crates (D580 item 3,
//! D585 item 1): SP 800-108 counter mode, SP 800-56A concatenation, the TLS
//! 1.0/1.1 and 1.2 PRFs, HKDF (RFC 5869) and CryptDeriveKey's expansion run
//! over a [`Prf`] chosen at run time (HMAC over a fixed-length hash,
//! AES-CMAC, or KMAC as PBKDF2's PRF, D593); PBKDF2 is the `pbkdf2` crate's
//! (D586 item 4). Every length, default, hash name and status comes from
//! the native runs (D585, D592), never from a crate.
//!
//! `bcrypt.dll` reads the `BCryptBufferDesc` itself (the first buffer of
//! each type, [`List`]), asks [`plan`] what to compute, copies the buffers
//! the plan reads, and runs [`run`] into the caller's output.

use crate::hash::{self as ch, Engine, HashAlg, Kind, Xof};
use crate::names::{self, Matched};
use crate::prop::{Answer, Prop};
use crate::state::{self, State};
use crate::status::*;
use crate::tables::ALGS;
use digest::common::KeySizeUser;
use digest::{FixedOutput, InvalidLength, KeyInit, OutputSizeUser, Update};
use nt_types::Ptr;

/// `BCryptBuffer.BufferType` values (mingw-w64's `bcrypt.h`, D582).
pub mod buffer {
    pub const HASH_ALGORITHM: u32 = 0x0;
    pub const TLS_PRF_LABEL: u32 = 0x4;
    pub const TLS_PRF_SEED: u32 = 0x5;
    pub const ALGORITHMID: u32 = 0x8;
    pub const PARTYUINFO: u32 = 0x9;
    pub const PARTYVINFO: u32 = 0xa;
    pub const SUPPPUBINFO: u32 = 0xb;
    pub const SUPPPRIVINFO: u32 = 0xc;
    pub const LABEL: u32 = 0xd;
    pub const CONTEXT: u32 = 0xe;
    pub const SALT: u32 = 0xf;
    pub const ITERATION_COUNT: u32 = 0x10;
    pub const GENERIC_PARAMETER: u32 = 0x11;
    pub const KEYBITLENGTH: u32 = 0x12;
    pub const HKDF_SALT: u32 = 0x13;
    pub const HKDF_INFO: u32 = 0x14;
    /// Types past the last one are ignored (D585 item 5).
    pub const COUNT: usize = 0x15;
}

/// `BCRYPT_CAPI_AES_FLAG`, CAPI_KDF's only flag (D585 item 5).
pub const CAPI_AES_FLAG: u32 = 0x10;
/// The longest KDF key secret (D585 item 4).
pub const MAX_SECRET: u32 = 2048;
/// PBKDF2's documented default iteration count (D582 item 2).
pub const DEFAULT_ITERATIONS: u64 = 10_000;
nt_types::abi_struct! {
    #[layout(size = 16, x86 = 0xc, no_padding)]
    /// `BCryptBuffer` on x64 (mingw-w64's `bcrypt.h`; D582 item 1): one
    /// parameter of a [`BCryptBufferDesc`], in the program's memory, read
    /// field by field.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BCryptBuffer {
        pub cb_buffer: u32 = 0 | 0x0,
        /// A [`buffer`] type.
        pub buffer_type: u32 = 4 | 0x4,
        pub pv_buffer: Ptr = 8 | 0x8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 0xc, no_padding)]
    /// `BCryptBufferDesc` on x64 (mingw-w64's `bcrypt.h`; D582 item 1): the
    /// parameter list of the key derivation exports, in the program's
    /// memory; `ulVersion` is never read.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BCryptBufferDesc {
        pub ul_version: u32 = 0 | 0x0,
        pub c_buffers: u32 = 4 | 0x4,
        /// The array of `c_buffers` [`BCryptBuffer`]s.
        pub p_buffers: Ptr = 8 | 0x8,
    }
}

/// The seven key derivation algorithms of the matrix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kdf {
    Sp800108,
    Sp80056a,
    Pbkdf2,
    Capi,
    Tls11,
    Tls12,
    Hkdf,
}

impl Kdf {
    pub const ALL: [Kdf; 7] = [Kdf::Sp800108, Kdf::Sp80056a, Kdf::Pbkdf2, Kdf::Capi, Kdf::Tls11, Kdf::Tls12, Kdf::Hkdf];

    /// The algorithm name exactly as Windows spells it.
    pub fn name(self) -> &'static str {
        match self {
            Kdf::Sp800108 => "SP800_108_CTR_HMAC",
            Kdf::Sp80056a => "SP800_56A_CONCAT",
            Kdf::Pbkdf2 => "PBKDF2",
            Kdf::Capi => "CAPI_KDF",
            Kdf::Tls11 => "TLS1_1_KDF",
            Kdf::Tls12 => "TLS1_2_KDF",
            Kdf::Hkdf => "HKDF",
        }
    }

    /// The KDF of matrix algorithm `alg`, if it is one of the seven.
    pub fn of_alg(alg: usize) -> Option<Kdf> {
        let n = ALGS.get(alg)?.name;
        Kdf::ALL.iter().copied().find(|k| k.name() == n)
    }

    /// Does `BCryptKeyDerivation` store 0 in `*pcbResult` before it reads
    /// the list (D585 item 5)?
    pub fn writes_zero(self) -> bool {
        matches!(self, Kdf::Sp800108 | Kdf::Pbkdf2 | Kdf::Capi)
    }
}

// ------------------------------------------------------------ hash names

/// A hash a parameter list or `HkdfHashAlgorithm` can name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    Hash(HashAlg),
    Xof(Xof),
    Cmac,
}

const NAMES: [&str; 17] = [
    "SHA1",
    "SHA256",
    "SHA384",
    "SHA512",
    "MD5",
    "MD4",
    "MD2",
    "SHA3-256",
    "SHA3-384",
    "SHA3-512",
    "SHAKE128",
    "SHAKE256",
    "CSHAKE128",
    "CSHAKE256",
    "KMAC128",
    "KMAC256",
    "AES-CMAC",
];

fn named(i: usize) -> Named {
    match i {
        0..=9 => Named::Hash(HashAlg::ALL[i]),
        10..=15 => Named::Xof(Xof::ALL[i - 10]),
        _ => Named::Cmac,
    }
}

/// How a name read from `max` units compared, names exactly (D585 item 5:
/// `sha256` and `SHA256 ` are unknown).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    /// No unit, or a NUL first.
    Empty,
    Known(Named),
    Unknown,
}

/// The name made of the units before the first NUL among the first `max`
/// units `read` gives (read only as far as a comparison needs).
pub fn lookup(max: usize, mut read: impl FnMut(usize) -> u16) -> Lookup {
    match names::compare(&NAMES, |i| if i < max { read(i) } else { 0 }) {
        Matched::Exact(k) => Lookup::Known(named(k)),
        Matched::Empty => Lookup::Empty,
        _ => Lookup::Unknown,
    }
}

/// Is there a NUL among the first `max` units?
pub fn has_nul(max: usize, mut read: impl FnMut(usize) -> u16) -> bool {
    (0..max).any(|i| read(i) == 0)
}

// ------------------------------------------------------------ PRFs

/// A keyed PRF chosen at run time (D586 item 4, D593): HMAC over one of the
/// ten fixed-length hashes, AES-CMAC with a 16, 24 or 32-byte key, or KMAC
/// with any key (PBKDF2's PRF only, D592 item 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prf {
    Hmac(HashAlg),
    Cmac,
    Kmac(Xof),
}

impl Prf {
    pub fn kind(self) -> Kind {
        match self {
            Prf::Hmac(h) => Kind::Hmac(h),
            Prf::Cmac => Kind::Cmac,
            Prf::Kmac(x) => Kind::Xof(x),
        }
    }

    /// The PRF's output length (`HashLen`).
    pub fn hlen(self) -> usize {
        self.kind().digest_len()
    }

    /// Can the PRF be keyed with `len` bytes? (AES-CMAC: 16, 24 or 32.)
    pub fn key_ok(self, len: usize) -> bool {
        self != Prf::Cmac || matches!(len, 16 | 24 | 32)
    }

    /// The PRF a parameter list's hash name gives (HMAC over a hash, or
    /// AES-CMAC); an XOF names none.
    pub fn of_named(n: Named) -> Option<Prf> {
        match n {
            Named::Hash(h) => Some(Prf::Hmac(h)),
            Named::Cmac => Some(Prf::Cmac),
            Named::Xof(_) => None,
        }
    }

    /// The header word a KDF key stores its HKDF hash in (0: none).
    pub fn code(self) -> u32 {
        match self {
            Prf::Hmac(h) => 1 + HashAlg::ALL.iter().position(|&x| x == h).unwrap_or(0) as u32,
            Prf::Cmac => 0x100,
            Prf::Kmac(x) => 0x200 + Xof::ALL.iter().position(|&y| y == x).unwrap_or(0) as u32,
        }
    }

    pub fn from_code(c: u32) -> Option<Prf> {
        match c {
            1..=10 => Some(Prf::Hmac(HashAlg::ALL[c as usize - 1])),
            0x100 => Some(Prf::Cmac),
            0x200..=0x205 => Some(Prf::Kmac(Xof::ALL[c as usize - 0x200])),
            _ => None,
        }
    }
}

/// A keyed MAC (or a hash, keyed with nothing): the value of the
/// concatenation of `parts`, `out.len()` bytes (the digest length for a
/// fixed-length function; any length for KMAC and the XOFs, D592 item 4).
pub trait Mac {
    fn hlen(&self) -> usize;
    fn mac(&self, parts: &[&[u8]], out: &mut [u8]);
}

struct Keyed<E> {
    base: E,
    len: usize,
}

impl<E: Engine> Mac for Keyed<E> {
    fn hlen(&self) -> usize {
        self.len
    }

    fn mac(&self, parts: &[&[u8]], out: &mut [u8]) {
        let mut e = self.base.clone();
        for p in parts {
            e.update(p);
        }
        e.finish_into(out);
    }
}

/// Run `f` with the state of `kind` keyed with `key` as a [`Mac`] (the key
/// was checked: [`Prf::key_ok`]). The base state and every clone are wiped
/// when dropped (D586 item 1).
pub fn with_mac<R>(kind: Kind, key: &[u8], f: impl FnOnce(&dyn Mac) -> R) -> R {
    let len = kind.digest_len();
    crate::with_engine!(kind, E => f(&Keyed::<E> { base: <E as Engine>::new(key), len }))
}

/// KMAC as a fixed-output PRF for the `pbkdf2` crate (D593): keyed with any
/// key, `L` the output's length in bits, S empty.
#[derive(Clone)]
pub struct KmacPrf<const RATE: usize, N: digest::array::ArraySize>(
    crate::xof::CShake<RATE, true>,
    core::marker::PhantomData<N>,
);

impl<const RATE: usize, N: digest::array::ArraySize> core::fmt::Debug for KmacPrf<RATE, N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("KmacPrf")
    }
}

impl<const RATE: usize, N: digest::array::ArraySize> KeySizeUser for KmacPrf<RATE, N> {
    type KeySize = digest::consts::U32;
}

impl<const RATE: usize, N: digest::array::ArraySize> KeyInit for KmacPrf<RATE, N> {
    fn new(key: &digest::Key<Self>) -> Self {
        KmacPrf(Engine::new(key.as_slice()), core::marker::PhantomData)
    }

    fn new_from_slice(key: &[u8]) -> Result<Self, InvalidLength> {
        Ok(KmacPrf(Engine::new(key), core::marker::PhantomData))
    }
}

impl<const RATE: usize, N: digest::array::ArraySize> Update for KmacPrf<RATE, N> {
    fn update(&mut self, data: &[u8]) {
        Engine::update(&mut self.0, data);
    }
}

impl<const RATE: usize, N: digest::array::ArraySize> OutputSizeUser for KmacPrf<RATE, N> {
    type OutputSize = N;
}

impl<const RATE: usize, N: digest::array::ArraySize> FixedOutput for KmacPrf<RATE, N> {
    fn finalize_into(self, out: &mut digest::Output<Self>) {
        self.0.finish_into(out.as_mut_slice());
    }
}

/// PBKDF2 (RFC 8018 §5.2) through the `pbkdf2` crate over the concrete PRF
/// type (D586 item 4); the key was checked ([`Prf::key_ok`]).
pub fn pbkdf2(prf: Prf, password: &[u8], salt: &[u8], rounds: u32, out: &mut [u8]) {
    use crate::hash::engines as e;
    fn go<P: KeyInit + Update + FixedOutput + Clone>(pw: &[u8], salt: &[u8], rounds: u32, out: &mut [u8]) {
        // Every PRF here takes the key lengths [`Prf::key_ok`] allows.
        let _ = pbkdf2::pbkdf2::<P>(pw, salt, rounds, out);
    }
    match prf {
        Prf::Hmac(HashAlg::Sha1) => go::<e::HmacSha1>(password, salt, rounds, out),
        Prf::Hmac(HashAlg::Sha256) => go::<e::HmacSha256>(password, salt, rounds, out),
        Prf::Hmac(HashAlg::Sha384) => go::<e::HmacSha384>(password, salt, rounds, out),
        Prf::Hmac(HashAlg::Sha512) => go::<e::HmacSha512>(password, salt, rounds, out),
        Prf::Hmac(HashAlg::Md5) => go::<e::HmacMd5>(password, salt, rounds, out),
        Prf::Hmac(HashAlg::Md4) => go::<e::HmacMd4>(password, salt, rounds, out),
        Prf::Hmac(HashAlg::Md2) => go::<e::HmacMd2>(password, salt, rounds, out),
        Prf::Hmac(HashAlg::Sha3_256) => go::<e::HmacSha3_256>(password, salt, rounds, out),
        Prf::Hmac(HashAlg::Sha3_384) => go::<e::HmacSha3_384>(password, salt, rounds, out),
        Prf::Hmac(HashAlg::Sha3_512) => go::<e::HmacSha3_512>(password, salt, rounds, out),
        Prf::Cmac => match password.len() {
            16 => go::<cmac::Cmac<aes::Aes128>>(password, salt, rounds, out),
            24 => go::<cmac::Cmac<aes::Aes192>>(password, salt, rounds, out),
            _ => go::<cmac::Cmac<aes::Aes256>>(password, salt, rounds, out),
        },
        Prf::Kmac(Xof::Kmac256) => go::<KmacPrf<136, digest::consts::U64>>(password, salt, rounds, out),
        Prf::Kmac(_) => go::<KmacPrf<168, digest::consts::U32>>(password, salt, rounds, out),
    }
}

// ------------------------------------------------------------ compositions

/// The counter construction both SP 800-108 and SP 800-56A use: block `i`
/// (from 1) is `MAC([i]_32 || parts...)`, at most 7 parts.
pub fn counter_mode(mac: &dyn Mac, parts: &[&[u8]], out: &mut [u8]) {
    let h = mac.hlen();
    let mut block = [0u8; 64];
    let n = parts.len().min(7);
    for (i, chunk) in out.chunks_mut(h).enumerate() {
        let ctr = (i as u32).wrapping_add(1).to_be_bytes();
        let mut all: [&[u8]; 8] = [&[]; 8];
        all[0] = &ctr;
        all[1..1 + n].copy_from_slice(&parts[..n]);
        mac.mac(&all[..1 + n], &mut block[..h]);
        chunk.copy_from_slice(&block[..chunk.len()]);
    }
    ch::wipe(&mut block);
}

/// SP 800-108r1 §4.1 counter mode (D585 item 1): `K(i) = PRF(K_IN, [i]_32
/// || fixed || [L]_32)`, `fixed` either Label || 0x00 || Context or the
/// generic parameter; `out` is `ceil(L / 8)` bytes, the bits past `L`
/// cleared (r4's `gaps-keybitlength-7` and `-9`, D593).
pub fn sp800_108(prf: &dyn Mac, fixed: &[&[u8]], l_bits: u32, out: &mut [u8]) {
    let l = l_bits.to_be_bytes();
    let mut parts: [&[u8]; 4] = [&[]; 4];
    let n = fixed.len().min(3);
    parts[..n].copy_from_slice(&fixed[..n]);
    parts[n] = &l;
    counter_mode(prf, &parts[..n + 1], out);
    let rem = l_bits % 8;
    if rem != 0
        && let Some(last) = out.last_mut()
    {
        *last &= 0xFFu8 << (8 - rem);
    }
}

/// SP 800-56A Rev. 3 §5.8.2.1 one-step KDF with a hash (D585 item 1):
/// `H([i]_32 || Z || OtherInfo)`, `other` its parts in order (at most 5).
pub fn sp800_56a(hash: &dyn Mac, z: &[u8], other: &[&[u8]], out: &mut [u8]) {
    let mut parts: [&[u8]; 6] = [&[]; 6];
    parts[0] = z;
    let n = other.len().min(5);
    parts[1..1 + n].copy_from_slice(&other[..n]);
    counter_mode(hash, &parts[..1 + n], out);
}

/// TLS's `P_hash(secret, seed)` (RFC 2246 §5, RFC 5246 §5), `seed` its parts;
/// XORed into `out` when `xor`.
pub fn p_hash(prf: &dyn Mac, seed: &[&[u8]], out: &mut [u8], xor: bool) {
    let h = prf.hlen();
    let mut a = [0u8; 64];
    let mut b = [0u8; 64];
    prf.mac(seed, &mut a[..h]);
    for chunk in out.chunks_mut(h) {
        let mut parts: [&[u8]; 4] = [&[]; 4];
        parts[0] = &a[..h];
        let n = seed.len().min(3);
        parts[1..1 + n].copy_from_slice(&seed[..n]);
        prf.mac(&parts[..1 + n], &mut b[..h]);
        for (o, x) in chunk.iter_mut().zip(&b) {
            *o = if xor { *o ^ x } else { *x };
        }
        let prev = a;
        prf.mac(&[&prev[..h]], &mut a[..h]);
    }
    ch::wipe(&mut a);
    ch::wipe(&mut b);
}

/// The TLS 1.0/1.1 PRF (RFC 2246 §5): `P_MD5(S1) XOR P_SHA-1(S2)` over
/// `label || seed`, the halves sharing the middle byte of an odd secret.
pub fn tls10_prf(secret: &[u8], label: &[u8], seed: &[u8], out: &mut [u8]) {
    let half = secret.len().div_ceil(2);
    out.fill(0);
    with_mac(Kind::Hmac(HashAlg::Md5), &secret[..half], |m| p_hash(m, &[label, seed], out, true));
    with_mac(Kind::Hmac(HashAlg::Sha1), &secret[secret.len() - half..], |m| p_hash(m, &[label, seed], out, true));
}

/// HKDF-Extract (RFC 5869 §2.2): `PRF(salt, IKM)`, an empty salt being
/// `HashLen` zero bytes; the PRK's length.
pub fn hkdf_extract(prf: Prf, salt: &[u8], ikm: &[u8], prk: &mut [u8; 64]) -> usize {
    let zeros = [0u8; 64];
    let key = if salt.is_empty() { &zeros[..prf.hlen()] } else { salt };
    with_mac(prf.kind(), key, |m| m.mac(&[ikm], &mut prk[..m.hlen()]));
    prf.hlen()
}

/// HKDF-Expand (RFC 5869 §2.3): `T(i) = PRF(PRK, T(i-1) || info || i)`.
pub fn hkdf_expand(prf: Prf, prk: &[u8], info: &[u8], out: &mut [u8]) {
    with_mac(prf.kind(), prk, |m| {
        let h = m.hlen();
        let mut t = [0u8; 64];
        let mut tl = 0;
        for (i, chunk) in out.chunks_mut(h).enumerate() {
            let n = [(i + 1) as u8];
            let prev = t;
            m.mac(&[&prev[..tl], info, &n], &mut t[..h]);
            tl = h;
            chunk.copy_from_slice(&t[..chunk.len()]);
        }
        ch::wipe(&mut t);
    });
}

/// CryptDeriveKey's construction as CNG computes it (D585 item 1): the
/// first `out.len()` bytes of `h`, or, when `expand`, of `Hash(B1) ||
/// Hash(B2)`, `B1` and `B2` 64 bytes of 0x36 and 0x5C with their first
/// `h.len()` bytes XORed with `h`, `hash` the expansion's hash.
pub fn capi(hash: &dyn Mac, h: &[u8], expand: bool, out: &mut [u8]) {
    if !expand {
        out.copy_from_slice(&h[..out.len()]);
        return;
    }
    let k = h.len();
    let mut b1 = [0x36u8; 64];
    let mut b2 = [0x5Cu8; 64];
    for i in 0..k.min(64) {
        b1[i] ^= h[i];
        b2[i] ^= h[i];
    }
    let mut x = [0u8; 128];
    hash.mac(&[&b1], &mut x[..k]);
    hash.mac(&[&b2], &mut x[k..2 * k]);
    out.copy_from_slice(&x[..out.len()]);
    ch::wipe(&mut b1);
    ch::wipe(&mut b2);
    ch::wipe(&mut x);
}

/// Does CryptDeriveKey's expansion apply (D585 item 1, D592 item 8)? When
/// `n` exceeds the value's `k` bytes, or for an AES key (`aes`: the target
/// or `BCRYPT_CAPI_AES_FLAG`) of 16, 24 or 32 bytes from a hash other than
/// SHA-256, SHA-384 and SHA-512.
pub fn capi_expands(hash: Option<HashAlg>, k: usize, n: usize, aes: bool) -> bool {
    n > k || (aes && matches!(n, 16 | 24 | 32) && !hash.is_some_and(HashAlg::sha2))
}

// ------------------------------------------------------------ BCryptKeyDerivation

/// One `BCryptBuffer`: its length and address (opaque here; `bcrypt.dll`
/// reads it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param {
    pub cb: u32,
    pub addr: u64,
}

impl Param {
    /// A NULL buffer with a length: reading it faults.
    pub fn faults(self) -> bool {
        self.addr == 0 && self.cb != 0
    }
}

/// A parameter list: the first buffer of each type (D585 item 5: later
/// buffers of a type, unknown types and other KDFs' types are ignored;
/// `ulVersion` is not read).
#[derive(Clone, Copy, Debug, Default)]
pub struct List {
    first: [Option<Param>; buffer::COUNT],
}

impl List {
    pub fn add(&mut self, ty: u32, p: Param) {
        if let Some(slot) = self.first.get_mut(ty as usize)
            && slot.is_none()
        {
            *slot = Some(p);
        }
    }

    pub fn get(&self, ty: u32) -> Option<Param> {
        self.first.get(ty as usize).copied().flatten()
    }
}

/// The arguments `BCryptKeyDerivation` checks before the list, after the
/// key handle (D585 item 5): `dwFlags` (0, or `BCRYPT_CAPI_AES_FLAG` on
/// CAPI_KDF), `pcbResult`, the output; PBKDF2 and CAPI_KDF refuse a NULL
/// list here. The answer: whether `*pcbResult` gets 0 now.
pub fn derive_args(kdf: Kdf, f: u32, result_null: bool, out_null: bool, cb: u32, list_null: bool) -> Result<bool, u32> {
    let flags_ok = f == 0 || (f == CAPI_AES_FLAG && kdf == Kdf::Capi);
    if !flags_ok || result_null || out_null || cb == 0 {
        return Err(INVALID_PARAMETER);
    }
    if list_null && matches!(kdf, Kdf::Pbkdf2 | Kdf::Capi) {
        return Err(INVALID_PARAMETER);
    }
    Ok(kdf.writes_zero())
}

/// A KDF key's HKDF state (D585 item 6): the hash set by
/// `HkdfHashAlgorithm`, and whether a finalize happened (with the PRK the
/// secret, for `HkdfPrkAndFinalize`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hkdf {
    pub prf: Option<Prf>,
    pub finalized: bool,
    pub prk_is_secret: bool,
}

/// What a derivation computes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Reads label and context, or (`generic`) the generic parameter.
    Sp800108 {
        prf: Prf,
        l_bits: u32,
        generic: bool,
    },
    /// Reads AlgorithmID, PartyUInfo, PartyVInfo, SuppPubInfo, SuppPrivInfo,
    /// or the generic parameter.
    Sp80056a {
        hash: Kind,
    },
    /// Reads the salt (or the generic parameter).
    Pbkdf2 {
        prf: Prf,
        rounds: u32,
    },
    Capi {
        hash: Kind,
        expand: bool,
    },
    /// Read label and seed.
    Tls11,
    Tls12 {
        prf: Prf,
    },
    /// Reads the info; keyed with the PRK.
    Hkdf {
        prf: Prf,
    },
}

/// What `BCryptKeyDerivation` computes once everything was accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub how: How,
    /// The bytes written and stored in `*pcbResult`.
    pub out_len: u32,
    /// The list's buffers the derivation reads, in its order (absent ones
    /// empty).
    pub reads: [Option<Param>; 5],
}

/// The hash name of a parameter list as `kdf` reads it (D585 item 5):
/// `Ok(None)` for an absent buffer.
fn list_hash(kdf: Kdf, p: Option<Param>, read: &mut dyn FnMut(Param, usize) -> u16) -> Result<Option<Lookup>, u32> {
    let Some(p) = p else { return Ok(None) };
    let units = (p.cb / 2) as usize;
    match kdf {
        Kdf::Sp80056a => {
            if p.addr == 0 {
                return Err(INVALID_PARAMETER);
            }
        }
        Kdf::Tls12 => {
            if p.faults() {
                return Err(ACCESS_VIOLATION);
            }
            if !has_nul(units, |i| read(p, i)) {
                return Err(INVALID_PARAMETER);
            }
        }
        _ => {
            if p.cb == 0 || !p.cb.is_multiple_of(2) {
                return Err(INVALID_PARAMETER);
            }
            if p.faults() {
                return Err(ACCESS_VIOLATION);
            }
        }
    }
    Ok(Some(lookup(units, |i| read(p, i))))
}

/// A little-endian integer parameter of exactly `size` bytes, read by
/// `int` (D585 item 5: `KDF_KEYBITLENGTH` 4, `KDF_ITERATION_COUNT` 8; any
/// other size `STATUS_INVALID_PARAMETER`).
fn list_int(p: Param, size: u32, int: &mut dyn FnMut(Param) -> u64) -> Result<u64, u32> {
    if p.cb != size {
        return Err(INVALID_PARAMETER);
    }
    if p.faults() {
        return Err(ACCESS_VIOLATION);
    }
    Ok(int(p))
}

/// `BCryptKeyDerivation`'s rules for KDF `kdf` once the list is read (D585
/// item 5, D592 item 8, D593): the parameters each KDF requires and reads,
/// the hash names it accepts, its output length. `secret_len` is the key's,
/// `hkdf` its HKDF state; `read` gives a buffer's UTF-16 units and `int`
/// its integer value (neither is called for a NULL buffer).
/// `Err(STATUS_ACCESS_VIOLATION)` means the program's memory faults: the
/// caller raises it.
#[allow(clippy::too_many_arguments)]
pub fn plan(
    kdf: Kdf,
    list: &List,
    cb_out: u32,
    f: u32,
    secret_len: u32,
    hkdf: Hkdf,
    read: &mut dyn FnMut(Param, usize) -> u16,
    int: &mut dyn FnMut(Param) -> u64,
) -> Result<Plan, u32> {
    use buffer as b;
    let g = |t| list.get(t);
    let none = [None; 5];
    let plan = |how, out_len, reads| Ok(Plan { how, out_len, reads });
    match kdf {
        Kdf::Sp800108 => {
            let prf = match list_hash(kdf, g(b::HASH_ALGORITHM), read)? {
                None => Prf::Hmac(HashAlg::Sha256),
                Some(Lookup::Known(n)) => Prf::of_named(n).ok_or(NOT_SUPPORTED)?,
                Some(_) => return Err(NOT_SUPPORTED),
            };
            let generic = g(b::GENERIC_PARAMETER);
            if generic.is_some() && (g(b::LABEL).is_some() || g(b::CONTEXT).is_some()) {
                return Err(INVALID_PARAMETER);
            }
            let (l_bits, out_len) = match g(b::KEYBITLENGTH) {
                Some(p) => {
                    let l = list_int(p, 4, int)? as u32;
                    if l == 0 {
                        return Err(INVALID_PARAMETER);
                    }
                    let n = l.div_ceil(8);
                    if n > cb_out {
                        return Err(BUFFER_TOO_SMALL);
                    }
                    (l, n)
                }
                None => (cb_out.wrapping_mul(8), cb_out),
            };
            if !prf.key_ok(secret_len as usize) {
                return Err(INVALID_PARAMETER);
            }
            let reads = match generic {
                Some(p) => [Some(p), None, None, None, None],
                None => [g(b::LABEL), g(b::CONTEXT), None, None, None],
            };
            plan(How::Sp800108 { prf, l_bits, generic: generic.is_some() }, out_len, reads)
        }
        Kdf::Sp80056a => {
            let hash = match list_hash(kdf, g(b::HASH_ALGORITHM), read)? {
                None => return Err(INVALID_PARAMETER),
                Some(Lookup::Known(Named::Hash(h))) => Kind::Plain(h),
                Some(Lookup::Known(Named::Xof(x))) => Kind::Xof(x),
                Some(Lookup::Known(Named::Cmac)) => return Err(INVALID_PARAMETER),
                Some(_) => return Err(NOT_SUPPORTED),
            };
            let parts = [b::ALGORITHMID, b::PARTYUINFO, b::PARTYVINFO, b::SUPPPUBINFO, b::SUPPPRIVINFO].map(g);
            let reads = match g(b::GENERIC_PARAMETER) {
                Some(_) if parts.iter().any(Option::is_some) => return Err(INVALID_PARAMETER),
                Some(p) => [Some(p), None, None, None, None],
                None if parts[..3].iter().any(Option::is_none) => return Err(INVALID_PARAMETER),
                None => parts,
            };
            plan(How::Sp80056a { hash }, cb_out, reads)
        }
        Kdf::Pbkdf2 => {
            let prf = match list_hash(kdf, g(b::HASH_ALGORITHM), read)? {
                None => return Err(INVALID_PARAMETER),
                Some(Lookup::Known(n)) => Prf::of_named(n).ok_or(NOT_SUPPORTED)?,
                Some(_) => return Err(NOT_SUPPORTED),
            };
            let salt = match (g(b::SALT), g(b::GENERIC_PARAMETER)) {
                (Some(_), Some(_)) => return Err(INVALID_PARAMETER),
                (s, gp) => s.or(gp),
            };
            let rounds = match g(b::ITERATION_COUNT) {
                Some(p) => list_int(p, 8, int)?,
                None => DEFAULT_ITERATIONS,
            };
            if rounds == 0 {
                return Err(INVALID_PARAMETER);
            }
            // pbkdf2 counts in 32 bits; Windows would run for hours (D582
            // item 5, a recorded difference).
            let rounds = u32::try_from(rounds).map_err(|_| NOT_SUPPORTED)?;
            if !prf.key_ok(secret_len as usize) {
                return Err(INVALID_PARAMETER);
            }
            plan(How::Pbkdf2 { prf, rounds }, cb_out, [salt, None, None, None, None])
        }
        Kdf::Capi => {
            let hash = match list_hash(kdf, g(b::HASH_ALGORITHM), read)? {
                None => return Err(INVALID_PARAMETER),
                Some(Lookup::Known(Named::Hash(h))) => Kind::Plain(h),
                Some(Lookup::Known(Named::Xof(x))) => Kind::Xof(x),
                Some(Lookup::Known(Named::Cmac)) => return Err(INVALID_PARAMETER),
                Some(_) => return Err(NOT_SUPPORTED),
            };
            let k = hash.digest_len();
            if cb_out as usize > 2 * k {
                return Err(INVALID_PARAMETER);
            }
            let h = match hash {
                Kind::Plain(h) => Some(h),
                _ => None,
            };
            let expand = capi_expands(h, k, cb_out as usize, f == CAPI_AES_FLAG);
            plan(How::Capi { hash, expand }, cb_out, none)
        }
        Kdf::Tls11 => {
            let (label, seed) = (g(b::TLS_PRF_LABEL), g(b::TLS_PRF_SEED));
            if label.is_none() || seed.is_none() {
                return Err(INVALID_PARAMETER);
            }
            plan(How::Tls11, cb_out, [label, seed, None, None, None])
        }
        Kdf::Tls12 => {
            let (label, seed) = (g(b::TLS_PRF_LABEL), g(b::TLS_PRF_SEED));
            let prf = match list_hash(kdf, g(b::HASH_ALGORITHM), read)? {
                None => return Err(INVALID_PARAMETER),
                Some(Lookup::Empty) => Prf::Hmac(HashAlg::Sha256),
                Some(Lookup::Known(Named::Hash(h))) if h.sha2() => Prf::Hmac(h),
                Some(Lookup::Known(Named::Cmac)) => Prf::Cmac,
                Some(_) => return Err(NOT_SUPPORTED),
            };
            if label.is_none() || seed.is_none() {
                return Err(INVALID_PARAMETER);
            }
            if !prf.key_ok(secret_len as usize) {
                return Err(INVALID_PARAMETER);
            }
            plan(How::Tls12 { prf }, cb_out, [label, seed, None, None, None])
        }
        Kdf::Hkdf => {
            let prf = match hkdf.prf {
                Some(p) if hkdf.finalized => p,
                _ => return Err(INVALID_PARAMETER),
            };
            if u64::from(cb_out) > 255 * prf.hlen() as u64 {
                return Err(UNSUCCESSFUL);
            }
            if hkdf.prk_is_secret && !prf.key_ok(secret_len as usize) {
                return Err(INVALID_PARAMETER);
            }
            plan(How::Hkdf { prf }, cb_out, [g(b::HKDF_INFO), None, None, None, None])
        }
    }
}

/// Run `plan` keyed with `key` (the key's secret, or for HKDF its PRK),
/// `params` the bytes of `plan.reads`, into `out` (`plan.out_len` bytes).
pub fn run(plan: &Plan, key: &[u8], params: [&[u8]; 5], out: &mut [u8]) {
    match plan.how {
        How::Sp800108 { prf, l_bits, generic } => with_mac(prf.kind(), key, |m| {
            if generic {
                sp800_108(m, &[params[0]], l_bits, out)
            } else {
                sp800_108(m, &[params[0], &[0], params[1]], l_bits, out)
            }
        }),
        How::Sp80056a { hash } => with_mac(hash, &[], |m| sp800_56a(m, key, &params, out)),
        How::Pbkdf2 { prf, rounds } => pbkdf2(prf, key, params[0], rounds, out),
        How::Capi { hash, expand } => with_mac(hash, &[], |m| {
            let mut h = [0u8; 64];
            m.mac(&[key], &mut h[..m.hlen()]);
            capi(m, &h[..m.hlen()], expand, out);
            ch::wipe(&mut h);
        }),
        How::Tls11 => tls10_prf(key, params[0], params[1], out),
        How::Tls12 { prf } => {
            out.fill(0);
            with_mac(prf.kind(), key, |m| p_hash(m, &[params[0], params[1]], out, true));
        }
        How::Hkdf { prf } => hkdf_expand(prf, key, params[0], out),
    }
}

// ------------------------------------------------------------ KDF keys

nt_types::abi_struct! {
    #[layout(size = 128, no_padding)]
    /// A KDF key object (D581 item 7, D586 item 5, D593), in the caller's
    /// buffer or a process-heap block: the hash objects' 48-byte header
    /// ([`crate::hash::ObjectHeader`]: tag `KEY`, kind `KDF_KEY`, the
    /// algorithm, flags `HKDF_FINAL` and `HKDF_PRK_IS_SECRET`, the busy word,
    /// the provider, the secret's process-heap block in `block`, its length
    /// in `count`, the HKDF hash's [`Prf::code`] in `extra`), then the PRK's
    /// length and the PRK `HkdfSaltAndFinalize` computes. bcrypt.dll reaches
    /// each field through its address (D688 rule 1).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct KdfKey {
        pub head: crate::hash::ObjectHeader = 0,
        pub prk_len: u32 = 48,
        /// Reserved, 0.
        pub _r: [u8; 12] = 52,
        pub prk: [u8; 64] = 64,
    }
}

impl KdfKey {
    /// The bytes a KDF key uses from its handle, all of it (inside the
    /// shortest buffer, `ObjectLength - 30` = 672, D585 item 4).
    pub const USED: u32 = size_of::<KdfKey>() as u32;
}

const _: () = assert!(KdfKey::USED <= 702 - crate::hash::KEY_SLACK);

/// The KDF a `BCryptGenerateSymmetricKey` handle opens (D579 item 2, D585
/// item 4): a hash algorithm is `STATUS_NOT_SUPPORTED`; ciphers and the
/// other classes are `STATUS_NOT_IMPLEMENTED` until Tasks 37 and 38.
pub fn key_kdf(s: &State) -> Result<Kdf, u32> {
    match Kdf::of_alg(s.alg) {
        Some(k) => Ok(k),
        None if s.class() == crate::class::HASH => Err(NOT_SUPPORTED),
        None => Err(NOT_IMPLEMENTED),
    }
}

/// `BCryptGenerateSymmetricKey`'s flags and secret on a KDF (D585 item 4):
/// flags 0; a non-NULL secret of at most 2048 bytes (length 0 included).
pub fn key_args(f: u32, secret_null: bool, cb_secret: u32) -> Result<(), u32> {
    if f != 0 || secret_null || cb_secret > MAX_SECRET { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// `BCryptGetProperty` on a KDF key (D585 item 4): `AlgorithmName`,
/// `ProviderHandle`, `KeyLength` and `KeyStrength` (the secret's bits),
/// `PrimitiveType`; anything else `STATUS_NOT_SUPPORTED`.
pub fn key_property(alg: usize, secret_len: u32, prop: Prop, provider: u64) -> Result<Answer, u32> {
    match prop {
        Prop::ProviderHandle => Ok(Answer::Handle(provider)),
        Prop::KeyLength | Prop::KeyStrength => Ok(Answer::Dword(secret_len.wrapping_mul(8))),
        Prop::AlgorithmName | Prop::PrimitiveType => State::open(alg, 0).property(prop, provider),
        _ => Err(NOT_SUPPORTED),
    }
}

/// `BCryptGetProperty` on a KDF key once the handle is known: the
/// arguments as on algorithm handles, then [`key_property`].
#[allow(clippy::too_many_arguments)]
pub fn key_get(
    alg: usize,
    secret_len: u32,
    provider: u64,
    name: impl FnMut(usize) -> u16,
    name_null: bool,
    result_null: bool,
    output_null: bool,
    cb_output: u32,
    f: u32,
) -> state::Get {
    let fail = |status| state::Get { status, size: None, answer: None };
    if let Err(e) = state::check_args(f, name_null, result_null) {
        return fail(e);
    }
    let answer = match state::find_property(name).and_then(|p| key_property(alg, secret_len, p, provider)) {
        Ok(a) => a,
        Err(e) => return fail(e),
    };
    let (status, size) = state::fits(&answer, output_null, cb_output, answer.size());
    let answer = (status == SUCCESS && !output_null).then_some(answer);
    state::Get { status, size: Some(size), answer }
}

/// What a successful `BCryptSetProperty` on a KDF key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetKey {
    /// `HkdfHashAlgorithm`: the HKDF PRF.
    Hash(Prf),
    /// `HkdfSaltAndFinalize`: PRK = PRF(salt, secret).
    Salt,
    /// `HkdfPrkAndFinalize`: the secret is the PRK.
    Prk,
}

/// `BCryptSetProperty` on a KDF key, the property known (D585 item 6, D592
/// items 8 and 9, D593): the three HKDF names, on any KDF key, in order
/// (any of them after a finalize `STATUS_INVALID_PARAMETER`).
/// `HkdfHashAlgorithm` takes SHA1, SHA256, SHA384, SHA512, SHA3-256/384/512
/// or AES-CMAC, NUL-terminated within an even `cbInput`;
/// `HkdfSaltAndFinalize` before a hash faults (`STATUS_ACCESS_VIOLATION`:
/// the caller raises it); `HkdfPrkAndFinalize` takes no input. `read`
/// gives the input's units (not called for a NULL input).
pub fn key_set(
    prop: Prop,
    f: u32,
    input_null: bool,
    cb: u32,
    h: Hkdf,
    read: impl FnMut(usize) -> u16,
) -> Result<SetKey, u32> {
    if !matches!(prop, Prop::HkdfHashAlgorithm | Prop::HkdfSaltAndFinalize | Prop::HkdfPrkAndFinalize) {
        return Err(NOT_SUPPORTED);
    }
    if f != 0 || h.finalized {
        return Err(INVALID_PARAMETER);
    }
    match prop {
        Prop::HkdfHashAlgorithm => {
            if !cb.is_multiple_of(2) {
                return Err(INVALID_PARAMETER);
            }
            if input_null && cb != 0 {
                return Err(ACCESS_VIOLATION);
            }
            let mut read = read;
            let units = (cb / 2) as usize;
            if input_null || !has_nul(units, &mut read) {
                return Err(INVALID_PARAMETER);
            }
            match lookup(units, read) {
                Lookup::Known(Named::Hash(h))
                    if matches!(
                        h,
                        HashAlg::Sha1
                            | HashAlg::Sha256
                            | HashAlg::Sha384
                            | HashAlg::Sha512
                            | HashAlg::Sha3_256
                            | HashAlg::Sha3_384
                            | HashAlg::Sha3_512
                    ) =>
                {
                    Ok(SetKey::Hash(Prf::Hmac(h)))
                }
                Lookup::Known(Named::Cmac) => Ok(SetKey::Hash(Prf::Cmac)),
                _ => Err(NOT_SUPPORTED),
            }
        }
        Prop::HkdfSaltAndFinalize => {
            let Some(prf) = h.prf else { return Err(ACCESS_VIOLATION) };
            if input_null && cb != 0 {
                return Err(ACCESS_VIOLATION);
            }
            if prf == Prf::Cmac && cb != 0 && !prf.key_ok(cb as usize) {
                return Err(INVALID_PARAMETER);
            }
            Ok(SetKey::Salt)
        }
        _ => {
            if !input_null || cb != 0 || h.prf.is_none() {
                return Err(INVALID_PARAMETER);
            }
            Ok(SetKey::Prk)
        }
    }
}

// ------------------------------------------------------------ BCryptDeriveKeyPBKDF2

/// `BCryptDeriveKeyPBKDF2`'s arguments, checked before the handle (D585
/// item 2): flags 0, a nonzero count, an output, no NULL salt or password
/// with a length.
#[allow(clippy::too_many_arguments)]
pub fn pbkdf2_args(
    f: u32,
    rounds: u64,
    out_null: bool,
    cb_out: u32,
    salt_null: bool,
    cb_salt: u32,
    pw_null: bool,
    cb_pw: u32,
) -> Result<(), u32> {
    if f != 0 || rounds == 0 || out_null || cb_out == 0 || (salt_null && cb_salt != 0) || (pw_null && cb_pw != 0) {
        Err(INVALID_PARAMETER)
    } else {
        Ok(())
    }
}

/// `hPrf`'s PRF (D585 item 2, D592 item 8): an HMAC open (reusable and
/// pseudo-handles included), AES-CMAC with a 16, 24 or 32-byte password,
/// KMAC; AES-GMAC refuses (no nonce); anything else
/// `STATUS_INVALID_HANDLE`. Then a count above `u32::MAX` is
/// `STATUS_NOT_SUPPORTED` (D582 item 5, a recorded difference).
pub fn pbkdf2_prf(s: &State, cb_pw: u32, rounds: u64) -> Result<(Prf, u32), u32> {
    let aes = matches!(cb_pw, 16 | 24 | 32);
    let prf = match Kind::of(s.alg, s.hmac()) {
        Some(Kind::Hmac(h)) => Prf::Hmac(h),
        Some(Kind::Cmac) if aes => Prf::Cmac,
        Some(Kind::Cmac) => return Err(INVALID_PARAMETER),
        Some(Kind::Gmac) if aes => return Err(REQUEST_OUT_OF_SEQUENCE),
        Some(Kind::Gmac) => return Err(INVALID_BUFFER_SIZE),
        Some(Kind::Xof(x)) if x.kmac() => Prf::Kmac(x),
        _ => return Err(INVALID_HANDLE),
    };
    let rounds = u32::try_from(rounds).map_err(|_| NOT_SUPPORTED)?;
    Ok((prf, rounds))
}

// ------------------------------------------------------------ BCryptDeriveKeyCapi

/// `BCryptDeriveKeyCapi`'s arguments after the handle, before the object's
/// state (D585 item 3, D592 item 8): flags 0, an output, a length from 1
/// to twice the digest length; AES-CMAC (and AES-GMAC, D593) at most 16.
pub fn capi_args(kind: Kind, f: u32, out_null: bool, cb: u32) -> Result<(), u32> {
    let max = match kind {
        Kind::Cmac | Kind::Gmac => 16,
        k => 2 * k.digest_len(),
    };
    if f != 0 || out_null || cb == 0 || cb as usize > max { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// Does `BCryptDeriveKeyCapi` on an object of `kind` expand to `n` bytes
/// (D585 item 1)? `aes`: the target is AES.
pub fn capi_object_expands(kind: Kind, n: usize, aes: bool) -> bool {
    match kind {
        Kind::Plain(h) | Kind::Hmac(h) => capi_expands(Some(h), h.digest_len(), n, aes),
        Kind::Xof(x) => capi_expands(None, x.default_len(), n, aes),
        Kind::Cmac | Kind::Gmac => false,
    }
}

/// `BCryptDeriveKeyCapi`'s key from an object of `kind` whose value is `h`
/// (D593): the expansion hashes with a fresh object of the same algorithm
/// and open keyed with nothing (r4's HMAC and KMAC objects).
pub fn capi_object(kind: Kind, h: &[u8], expand: bool, out: &mut [u8]) {
    if expand {
        with_mac(kind, &[], |m| capi(m, h, true, out));
    } else {
        out.copy_from_slice(&h[..out.len()]);
    }
}

// ------------------------------------------------------------ multi-hash

/// The process-heap block of a multi-hash object's `n` element states
/// (D586 item 5): the stride and the size, in 64 bits.
pub fn multi_block(kind: Kind, n: u32) -> (u64, u64) {
    let stride = kind.state_size() as u64;
    (stride, stride * u64::from(n))
}
