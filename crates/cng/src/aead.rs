//! The authenticated modes of cipher keys (M9 Task 37 slice 2b, D611 item 4,
//! D613 item 12, D614): `BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO`'s rules,
//! AES-GCM (one-shot and chained, a composition over `aes`, `ctr` and
//! `ghash` whose running GHASH value lives in the caller's MAC context, as
//! Windows keeps it), AES-CCM (one-shot, a composition over `aes`, `cbc` and
//! `ctr`; 26100 refuses its chained calls, D615 item 1), and
//! ChaCha20-Poly1305 through the `chacha20poly1305` crate (26100 refuses
//! chained calls on it, D614 item 3). Every rule is Windows' as runs r1, r2
//! and r3 of `m9_bcrypt_key_probe` show it (D613 to D615).

use crate::cipher::{ACCEPTED_FLAGS, AUTH_TAG_MISMATCH, BLOCK_PADDING, Dir, Fail};
use crate::status::*;
use cipher::array::Array;
use cipher::consts::U16;
use cipher::{BlockCipherEncrypt, BlockModeEncrypt, InnerIvInit, IvState, KeyInit, StreamCipher, StreamCipherSeek};
use ghash::GHash;
use ghash::universal_hash::UniversalHash;
use nt_types::Ptr;
use zeroize::Zeroize;

nt_types::abi_struct! {
    #[layout(size = 88, x86 = 0x40)]
    /// `BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO` on x64 (Learn, mingw-w64's
    /// `bcrypt.h`; D611), in the program's memory. bcrypt.dll reads and
    /// writes it field by field (the chain state's `cbAAD`, `cbData` and
    /// `dwFlags`), so its four padding holes are never touched.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AuthenticatedCipherModeInfo {
        pub cb_size: u32 = 0 | 0x0,
        pub info_version: u32 = 4 | 0x4,
        pub nonce: Ptr = 8 | 0x8,
        pub cb_nonce: u32 = 16 | 0xc,
        pub auth_data: Ptr = 24 | 0x10,
        pub cb_auth_data: u32 = 32 | 0x14,
        pub tag: Ptr = 40 | 0x18,
        pub cb_tag: u32 = 48 | 0x1c,
        pub mac_context: Ptr = 56 | 0x20,
        pub cb_mac_context: u32 = 64 | 0x24,
        pub cb_aad: u32 = 68 | 0x28,
        pub cb_data: u64 = 72 | 0x30,
        pub flags: u32 = 80 | 0x38,
    }
}

/// `BCRYPT_AUTH_MODE_CHAIN_CALLS_FLAG` and `BCRYPT_AUTH_MODE_IN_PROGRESS_FLAG`.
pub const CHAIN: u32 = 0x1;
pub const IN_PROGRESS: u32 = 0x2;
/// The MAC context and IV buffer a chained call needs (r2 `chain2-gcm-mac15`,
/// `-iv12`): 16 and 12 bytes.
pub const MAC_LEN: u32 = 16;
pub const CHAIN_IV_LEN: u32 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Gcm,
    Ccm,
    ChaCha,
}

/// The structure's fields the rules look at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub cb_size: u32,
    pub version: u32,
    pub nonce_null: bool,
    pub cb_nonce: u32,
    pub cb_tag: u32,
    pub mac_null: bool,
    pub cb_mac: u32,
    pub cb_aad: u32,
    pub cb_data: u64,
    pub flags: u32,
}

/// A call's arguments besides the structure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    pub dir: Dir,
    pub cb_input: u32,
    pub input_null: bool,
    pub output_null: bool,
    pub cb_output: u32,
    pub iv_null: bool,
    pub cb_iv: u32,
    pub flags: u32,
}

/// What an authenticated call does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub size: u32,
    /// A NULL output (with input): the size only.
    pub query: bool,
    /// `BCRYPT_AUTH_MODE_CHAIN_CALLS_FLAG`: a call before the last one.
    pub chained: bool,
    /// `BCRYPT_AUTH_MODE_IN_PROGRESS_FLAG`: the running value is in the MAC
    /// context and `cbData` bytes were processed before.
    pub cont: bool,
    /// The AAD is absorbed in this call (the chain's first call; also a
    /// continuing call whose `cbData` is still 0, r2 `chain2-gcm-0-64`).
    pub absorb_aad: bool,
}

fn fail(status: u32, result: Option<u32>) -> Fail {
    Fail { status, result }
}

/// The rules of an authenticated call (r1 `auth-*`, `prec-encrypt gcm-*`,
/// `pad-other-modes`, `chain-*`; r2 `chain2-*`; D614 item 2):
///
/// 1. `dwFlags` beyond the accepted bits: `STATUS_INVALID_PARAMETER`,
///    nothing written.
/// 2. The size: the input's (with `BCRYPT_BLOCK_PADDING`, GCM and CCM round
///    up as a block cipher pads, ChaCha20-Poly1305 does not).
/// 3. A NULL output with input is a size query; NULL input, length 0 and
///    NULL output is a zero-length operation (`auth-gcm-size empty-all-null`).
/// 4. `*pcbResult` receives the size; a NULL input of nonzero length with
///    an output is `STATUS_INVALID_PARAMETER` (length 0 is an empty message,
///    r1 `kat-gcm-spec-tc1`); a short output `STATUS_BUFFER_TOO_SMALL`
///    (before the structure: `prec-encrypt gcm-badstruct-short`); then the
///    padding flag `STATUS_INVALID_PARAMETER`.
/// 5. The structure: present, `cbSize` at least 88, version 1, `dwFlags`
///    within 0x3, a nonce (GCM 1 byte or more, CCM 7 to 13, ChaCha 12), a
///    tag length (GCM 12 to 16, CCM 4 to 16 even, ChaCha 16); ChaCha takes
///    no `pbIV`.
/// 6. Chaining: ChaCha refuses it; a chained call's input is a multiple of
///    16 (`STATUS_INVALID_BUFFER_SIZE`); a chained or continuing call needs
///    a MAC context of 16 bytes, and an encryption a `pbIV` of 12
///    (`STATUS_INVALID_PARAMETER`); CCM refuses chaining
///    (`STATUS_INVALID_PARAMETER`, r3, D615 item 1).
pub fn plan(mode: Mode, c: &Call, info: Option<&Info>) -> Result<Run, Fail> {
    if c.flags & !ACCEPTED_FLAGS != 0 {
        return Err(fail(INVALID_PARAMETER, None));
    }
    let n = c.cb_input;
    let padding = c.flags & BLOCK_PADDING != 0;
    let size = if padding && mode != Mode::ChaCha { (n / 16 + 1).saturating_mul(16) } else { n };
    let base = Run { size, query: false, chained: false, cont: false, absorb_aad: true };
    if c.output_null && !(c.input_null && n == 0) {
        return Ok(Run { query: true, ..base });
    }
    let r = Some(size);
    if !c.output_null && c.input_null && n != 0 {
        return Err(fail(INVALID_PARAMETER, r));
    }
    if !c.output_null && c.cb_output < size {
        return Err(fail(BUFFER_TOO_SMALL, r));
    }
    if padding {
        return Err(fail(INVALID_PARAMETER, r));
    }
    let Some(i) = info else { return Err(fail(INVALID_PARAMETER, r)) };
    if i.cb_size < size_of::<AuthenticatedCipherModeInfo>() as u32
        || i.version != 1
        || i.flags & !(CHAIN | IN_PROGRESS) != 0
        || i.nonce_null
    {
        return Err(fail(INVALID_PARAMETER, r));
    }
    let nonce_ok = match mode {
        Mode::Gcm => i.cb_nonce >= 1,
        Mode::Ccm => (7..=13).contains(&i.cb_nonce),
        Mode::ChaCha => i.cb_nonce == 12,
    };
    let tag_ok = match mode {
        Mode::Gcm => (12..=16).contains(&i.cb_tag),
        Mode::Ccm => (4..=16).contains(&i.cb_tag) && i.cb_tag.is_multiple_of(2),
        Mode::ChaCha => i.cb_tag == 16,
    };
    if !nonce_ok || !tag_ok || (mode == Mode::ChaCha && !c.iv_null) {
        return Err(fail(INVALID_PARAMETER, r));
    }
    let chained = i.flags & CHAIN != 0;
    let cont = i.flags & IN_PROGRESS != 0;
    if (chained || cont) && mode == Mode::ChaCha {
        return Err(fail(INVALID_PARAMETER, r));
    }
    if chained && !n.is_multiple_of(16) {
        return Err(fail(INVALID_BUFFER_SIZE, r));
    }
    // A decryption does not check pbIV: it writes the counter there and
    // faults on a NULL one (r1 `chain-gcm-dec-good c1-st=exc:0xc0000005`).
    let iv_bad = c.dir == Dir::Encrypt && (c.iv_null || c.cb_iv < CHAIN_IV_LEN);
    // CCM refuses chained calls in every form r3 tried, with or without
    // pbIV and a preset cbData, on both directions (r3 `chain3-ccm-*
    // c1-st=0xc000000d:16`, D615 item 1).
    if (chained || cont) && (mode == Mode::Ccm || i.mac_null || i.cb_mac < MAC_LEN || iv_bad) {
        return Err(fail(INVALID_PARAMETER, r));
    }
    Ok(Run { chained, cont, absorb_aad: !cont || i.cb_data == 0, ..base })
}

// ------------------------------------------------------------ GCM

/// An AES key of 16, 24 or 32 bytes.
#[derive(Clone)]
pub enum AesAny {
    A128(aes::Aes128),
    A192(aes::Aes192),
    A256(aes::Aes256),
}

impl core::fmt::Debug for AesAny {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("AesAny { .. }")
    }
}

impl AesAny {
    pub fn new(key: &[u8]) -> Option<AesAny> {
        Some(match key.len() {
            16 => AesAny::A128(aes::Aes128::new_from_slice(key).ok()?),
            24 => AesAny::A192(aes::Aes192::new_from_slice(key).ok()?),
            32 => AesAny::A256(aes::Aes256::new_from_slice(key).ok()?),
            _ => return None,
        })
    }

    pub fn encrypt(&self, b: &mut [u8; 16]) {
        let mut a = Array::<u8, U16>::from(*b);
        match self {
            AesAny::A128(c) => c.encrypt_block(&mut a),
            AesAny::A192(c) => c.encrypt_block(&mut a),
            AesAny::A256(c) => c.encrypt_block(&mut a),
        }
        b.copy_from_slice(&a);
    }

    /// Apply the big-endian counter keystream (`ctr::Ctr32BE` when `wide` is
    /// false, `Ctr128BE` otherwise) starting at counter block `start` and
    /// byte `pos` of it to `data`.
    pub fn ctr(&self, start: &[u8; 16], wide: bool, pos: u64, data: &mut [u8]) {
        let iv = Array::<u8, U16>::from(*start);
        macro_rules! go {
            ($c:expr, $a:ty, $f:ty) => {{
                let core = ctr::CtrCore::<$a, $f>::inner_iv_init($c.clone(), &iv);
                let mut s = cipher::StreamCipherCoreWrapper::from_core(core);
                if s.try_seek(pos).is_ok() {
                    s.apply_keystream(data);
                }
            }};
        }
        use ctr::flavors::{Ctr32BE, Ctr128BE};
        match (self, wide) {
            (AesAny::A128(c), false) => go!(c, aes::Aes128, Ctr32BE),
            (AesAny::A192(c), false) => go!(c, aes::Aes192, Ctr32BE),
            (AesAny::A256(c), false) => go!(c, aes::Aes256, Ctr32BE),
            (AesAny::A128(c), true) => go!(c, aes::Aes128, Ctr128BE),
            (AesAny::A192(c), true) => go!(c, aes::Aes192, Ctr128BE),
            (AesAny::A256(c), true) => go!(c, aes::Aes256, Ctr128BE),
        }
    }
}

/// GHASH continuing from a running value (D609 item 3): the first block
/// absorbed is XORed with it, so a fresh `GHash` carries on the chain.
struct Gh {
    g: GHash,
    y: [u8; 16],
    pending: bool,
}

impl Gh {
    fn new(h: &[u8; 16], start: Option<[u8; 16]>) -> Gh {
        Gh { g: GHash::new(&Array::from(*h)), y: start.unwrap_or([0; 16]), pending: start.is_some() }
    }

    fn block(&mut self, b: &[u8]) {
        let mut x = [0u8; 16];
        x[..b.len()].copy_from_slice(b);
        if self.pending {
            x.iter_mut().zip(self.y).for_each(|(a, b)| *a ^= b);
            self.pending = false;
        }
        self.g.update(&[Array::from(x)]);
    }

    fn padded(&mut self, data: &[u8]) {
        for c in data.chunks(16) {
            self.block(c);
        }
    }

    fn value(&self) -> [u8; 16] {
        if self.pending { self.y } else { self.g.clone().finalize().into() }
    }
}

impl Drop for Gh {
    fn drop(&mut self) {
        self.y.zeroize();
    }
}

/// GCM's state across calls: the running GHASH value, the data bytes done
/// and the AAD bytes absorbed (the structure's `cbData` and `cbAAD`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GcmState {
    pub y: [u8; 16],
    pub cb_data: u64,
    pub cb_aad: u32,
}

/// The MAC context's bytes for running value `y`, and back: Windows keeps
/// GHASH's value byte-reversed (r2 `chain2-gcm-16-16-32 c1 ...
/// mac=51caa351...` is the reverse of SP 800-38D's `Y`).
pub fn mac_context(y: &[u8; 16]) -> [u8; 16] {
    let mut m = *y;
    m.reverse();
    m
}

/// `J0` (SP 800-38D §7.1): `IV || 0^31 || 1` for 12 bytes, else GHASH.
fn j0(h: &[u8; 16], nonce: &[u8]) -> [u8; 16] {
    let mut j = [0u8; 16];
    if nonce.len() == 12 {
        j[..12].copy_from_slice(nonce);
        j[15] = 1;
        return j;
    }
    let mut g = Gh::new(h, None);
    g.padded(nonce);
    let mut l = [0u8; 16];
    l[8..].copy_from_slice(&(nonce.len() as u64 * 8).to_be_bytes()); // byte-offset: GCM's IV length block
    g.block(&l);
    g.value()
}

fn inc32(b: &mut [u8; 16], by: u32) {
    let c = u32::from_be_bytes([b[12], b[13], b[14], b[15]]).wrapping_add(by); // byte-offset: GCM's inc32 counter
    b[12..].copy_from_slice(&c.to_be_bytes()); // byte-offset: GCM's inc32 counter
}

/// One GCM call over `data` (the input moved into the output): `run`'s
/// AAD, continuation and finality; `st` the running state (its `y` read
/// when `run.cont`, written back after a call that does not finish).
/// Returns the full tag on a final call. A decryption is authenticated
/// before the data is decrypted: on a tag mismatch (`expect`, the caller's
/// `cbTag` bytes) `data` is cleared and `STATUS_AUTH_TAG_MISMATCH`
/// returned (D614 item 5).
#[allow(clippy::too_many_arguments)]
pub fn gcm(
    key: &[u8],
    nonce: &[u8],
    aad: &[u8],
    run: &Run,
    dir: Dir,
    st: &mut GcmState,
    data: &mut [u8],
    expect: Option<&[u8]>,
) -> Result<[u8; 16], u32> {
    let c = AesAny::new(key).ok_or(INVALID_PARAMETER)?;
    let mut h = [0u8; 16];
    c.encrypt(&mut h);
    let j = j0(&h, nonce);
    let pos = if run.cont { st.cb_data } else { 0 };
    let mut aad_len = if run.cont { u64::from(st.cb_aad) } else { 0 };
    let mut g = Gh::new(&h, run.cont.then_some(st.y));
    h.zeroize();
    if run.absorb_aad {
        // A continuing call whose cbData is still 0 absorbs the AAD again,
        // and counts it again (r2 `chain2-gcm-0-64 tag=b3ee3f51...`).
        g.padded(aad);
        aad_len += aad.len() as u64;
    }
    let mut first = j;
    inc32(&mut first, 1);
    if dir == Dir::Encrypt {
        c.ctr(&first, false, pos, data);
    }
    g.padded(data);
    let total = pos + data.len() as u64;
    if run.chained {
        if dir == Dir::Decrypt {
            c.ctr(&first, false, pos, data);
        }
        *st = GcmState { y: g.value(), cb_data: total, cb_aad: aad_len as u32 };
        return Ok([0; 16]);
    }
    let mut l = [0u8; 16];
    l[..8].copy_from_slice(&(aad_len * 8).to_be_bytes()); // byte-offset: GCM's length block (SP 800-38D)
    l[8..].copy_from_slice(&(total * 8).to_be_bytes()); // byte-offset: GCM's length block (SP 800-38D)
    g.block(&l);
    let mut tag = g.value();
    let mut ek = j;
    c.encrypt(&mut ek);
    tag.iter_mut().zip(ek).for_each(|(a, b)| *a ^= b);
    if let Some(want) = expect {
        if !ct_eq(&tag[..want.len()], want) {
            data.fill(0);
            return Err(AUTH_TAG_MISMATCH);
        }
        c.ctr(&first, false, pos, data);
    }
    Ok(tag)
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The counter block a chained GCM call leaves in the caller's `pbIV` (r2
/// `chain2-gcm-16-16-32 ... iv=cafebabefacedbaddecaf88800000003`): the
/// next data block's counter (`inc32(J0)` advanced by the blocks done).
pub fn gcm_counter(key: &[u8], nonce: &[u8], cb_data: u64) -> [u8; 16] {
    let Some(c) = AesAny::new(key) else { return [0; 16] };
    let mut h = [0u8; 16];
    c.encrypt(&mut h);
    let mut b = j0(&h, nonce);
    h.zeroize();
    inc32(&mut b, 1 + (cb_data / 16) as u32);
    b
}

// ------------------------------------------------------------ CCM

/// One-shot CCM (SP 800-38C §6.1, §6.2) over `data` with tag length `t`:
/// B0, the encoded AAD and the payload through CBC-MAC (`cbc` with a zero
/// IV), the payload through `Ctr128BE` from counter block 1, the tag the
/// MAC XOR S0. A payload too long for the nonce's length field is
/// `STATUS_INVALID_PARAMETER`; a decryption whose tag does not check
/// clears `data` (as Windows does, r1 `auth-ccm-dec-tag-bit zeros=24`).
pub fn ccm(
    key: &[u8],
    nonce: &[u8],
    aad: &[u8],
    t: usize,
    dir: Dir,
    data: &mut [u8],
    expect: Option<&[u8]>,
) -> Result<[u8; 16], u32> {
    let c = AesAny::new(key).ok_or(INVALID_PARAMETER)?;
    let q = 15 - nonce.len();
    if q < 8 && (data.len() as u64) >> (8 * q) != 0 {
        return Err(INVALID_PARAMETER);
    }
    let mut a0 = [0u8; 16];
    a0[0] = (q - 1) as u8;
    a0[1..1 + nonce.len()].copy_from_slice(nonce);
    let mut a1 = a0;
    a1[15] = 1;
    if dir == Dir::Decrypt {
        c.ctr(&a1, true, 0, data);
    }
    let mut b0 = a0;
    b0[0] = (u8::from(!aad.is_empty()) << 6) | ((((t - 2) / 2) as u8) << 3) | (q - 1) as u8;
    let len = (data.len() as u64).to_be_bytes();
    b0[16 - q..].copy_from_slice(&len[8 - q..]);
    let mut mac = CbcMac::new(&c);
    mac.block(&b0);
    if !aad.is_empty() {
        let mut head = [0u8; 6];
        let hn = if aad.len() < 0xFF00 {
            head[..2].copy_from_slice(&(aad.len() as u16).to_be_bytes()); // byte-offset: CCM's AAD length encoding
            2
        } else {
            head[..2].copy_from_slice(&[0xFF, 0xFE]);
            head[2..].copy_from_slice(&(aad.len() as u32).to_be_bytes()); // byte-offset: CCM's AAD length encoding
            6
        };
        mac.stream(&head[..hn]);
        mac.stream(aad);
        mac.pad();
    }
    mac.stream(data);
    mac.pad();
    let mut tag = mac.value();
    let mut s0 = a0;
    c.encrypt(&mut s0);
    tag.iter_mut().zip(s0).for_each(|(a, b)| *a ^= b);
    match expect {
        Some(want) if !ct_eq(&tag[..t], want) => {
            data.fill(0);
            Err(AUTH_TAG_MISMATCH)
        }
        Some(_) => Ok(tag),
        None => {
            c.ctr(&a1, true, 0, data);
            Ok(tag)
        }
    }
}

/// CBC-MAC as CBC encryption with a zero IV, its last block the value.
struct CbcMac {
    m: CbcAny,
    buf: [u8; 16],
    n: usize,
}

enum CbcAny {
    A128(cbc::Encryptor<aes::Aes128>),
    A192(cbc::Encryptor<aes::Aes192>),
    A256(cbc::Encryptor<aes::Aes256>),
}

impl CbcMac {
    fn new(c: &AesAny) -> CbcMac {
        let iv = Array::<u8, U16>::default();
        let m = match c {
            AesAny::A128(k) => CbcAny::A128(cbc::Encryptor::inner_iv_init(k.clone(), &iv)),
            AesAny::A192(k) => CbcAny::A192(cbc::Encryptor::inner_iv_init(k.clone(), &iv)),
            AesAny::A256(k) => CbcAny::A256(cbc::Encryptor::inner_iv_init(k.clone(), &iv)),
        };
        CbcMac { m, buf: [0; 16], n: 0 }
    }

    fn block(&mut self, b: &[u8; 16]) {
        let mut a = Array::<u8, U16>::from(*b);
        match &mut self.m {
            CbcAny::A128(m) => m.encrypt_block(&mut a),
            CbcAny::A192(m) => m.encrypt_block(&mut a),
            CbcAny::A256(m) => m.encrypt_block(&mut a),
        }
    }

    fn stream(&mut self, mut d: &[u8]) {
        while !d.is_empty() {
            let k = (16 - self.n).min(d.len());
            self.buf[self.n..self.n + k].copy_from_slice(&d[..k]);
            self.n += k;
            d = &d[k..];
            if self.n == 16 {
                let b = self.buf;
                self.block(&b);
                self.n = 0;
            }
        }
    }

    fn pad(&mut self) {
        if self.n != 0 {
            self.buf[self.n..].fill(0);
            let b = self.buf;
            self.block(&b);
            self.n = 0;
        }
    }

    fn value(&self) -> [u8; 16] {
        let v = match &self.m {
            CbcAny::A128(m) => m.iv_state(),
            CbcAny::A192(m) => m.iv_state(),
            CbcAny::A256(m) => m.iv_state(),
        };
        v.into()
    }
}

impl Drop for CbcMac {
    fn drop(&mut self) {
        self.buf.zeroize();
    }
}

// ------------------------------------------------------------ ChaCha20-Poly1305

/// One-shot ChaCha20-Poly1305 (RFC 8439 §2.8) through the crate, in place
/// over `data`. A decryption that does not check leaves `data` as given
/// (the caller decrypts into a copy, so the output stays untouched as on
/// Windows, r1 `auth-chacha-dec-tag-bit wrote=0`).
pub fn chacha(
    key: &[u8],
    nonce: &[u8],
    aad: &[u8],
    dir: Dir,
    data: &mut [u8],
    expect: Option<&[u8]>,
) -> Result<[u8; 16], u32> {
    use chacha20poly1305::aead::AeadInOut;
    let c = chacha20poly1305::ChaCha20Poly1305::new_from_slice(key).map_err(|_| INVALID_PARAMETER)?;
    let n = chacha20poly1305::Nonce::try_from(nonce).map_err(|_| INVALID_PARAMETER)?;
    match (dir, expect) {
        (Dir::Decrypt, Some(want)) => {
            let t = chacha20poly1305::Tag::try_from(want).map_err(|_| INVALID_PARAMETER)?;
            c.decrypt_inout_detached(&n, aad, data.into(), &t).map_err(|_| AUTH_TAG_MISMATCH)?;
            Ok(t.into())
        }
        _ => c.encrypt_inout_detached(&n, aad, data.into()).map(Into::into).map_err(|_| INVALID_PARAMETER),
    }
}

// ------------------------------------------------------------ the CFB key-encryption key

/// An AES key-encryption key in the chaining mode of its key (r2
/// `kmore-wrap-cfb-kek-*`, D614 item 7): RFC 3394's block function becomes
/// one encryption of the 16-byte block in that mode from a zero IV (CBC's
/// is AES itself; CFB8 and full-block CFB through `cfb8` and `cfb-mode`),
/// so `aes-kw` wraps with it unchanged.
#[derive(Clone)]
pub struct KekBlock {
    aes: AesAny,
    segment: u32,
}

impl core::fmt::Debug for KekBlock {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("KekBlock { .. }")
    }
}

impl KekBlock {
    /// `segment` 0 for CBC, 1 or 16 for CFB.
    pub fn new(key: &[u8], segment: u32) -> Option<KekBlock> {
        Some(KekBlock { aes: AesAny::new(key)?, segment })
    }

    fn run(&self, dir: Dir, b: &mut [u8; 16]) {
        use crate::state::{CBC, CFB};
        let mut iv = [0u8; 16];
        let mode = if self.segment == 0 { CBC } else { CFB };
        let segment = self.segment.max(1);
        macro_rules! go {
            ($c:expr) => {
                crate::cipher::run_mode($c.clone(), mode, segment, dir, &mut iv, b)
            };
        }
        match &self.aes {
            AesAny::A128(c) => go!(c),
            AesAny::A192(c) => go!(c),
            AesAny::A256(c) => go!(c),
        }
    }
}

impl cipher::BlockSizeUser for KekBlock {
    type BlockSize = U16;
}

impl cipher::ParBlocksSizeUser for KekBlock {
    type ParBlocksSize = cipher::consts::U1;
}

impl cipher::BlockCipherEncBackend for KekBlock {
    fn encrypt_block(&self, mut block: cipher::InOut<'_, '_, Array<u8, U16>>) {
        let mut b: [u8; 16] = block.clone_in().into();
        self.run(Dir::Encrypt, &mut b);
        *block.get_out() = Array::from(b);
    }
}

impl cipher::BlockCipherDecBackend for KekBlock {
    fn decrypt_block(&self, mut block: cipher::InOut<'_, '_, Array<u8, U16>>) {
        let mut b: [u8; 16] = block.clone_in().into();
        self.run(Dir::Decrypt, &mut b);
        *block.get_out() = Array::from(b);
    }
}

impl BlockCipherEncrypt for KekBlock {
    fn encrypt_with_backend(&self, f: impl cipher::BlockCipherEncClosure<BlockSize = U16>) {
        f.call(self)
    }
}

impl cipher::BlockCipherDecrypt for KekBlock {
    fn decrypt_with_backend(&self, f: impl cipher::BlockCipherDecClosure<BlockSize = U16>) {
        f.call(self)
    }
}
