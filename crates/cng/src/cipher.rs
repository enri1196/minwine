//! Cipher keys (M9 Task 37, D608 to D613): the nine cipher algorithms of the
//! 26100 matrix as key objects, their key lengths, properties and
//! `BCryptSetProperty` rules, `BCryptEncrypt`'s and `BCryptDecrypt`'s
//! argument and size rules for the block, stream and XTS modes, Windows'
//! padding, the transforms over the RustCrypto crates (D609), the opaque blobs
//! whose bytes run r1 shows, and the AES key wrap of
//! `BCRYPT_AES_WRAP_KEY_BLOB` (RFC 3394 through `aes-kw`).
//!
//! Every rule is Windows' as native run r1 of `m9_bcrypt_key_probe` shows it
//! (D613) and run r2 (D614); where a run leaves a point open, the entry
//! names minwine's choice. The authenticated modes (GCM, CCM,
//! ChaCha20-Poly1305) make, export, import and duplicate keys here; their
//! encryption is [`crate::aead`]'s (D614).

use crate::hash::ObjectHeader;
use crate::prop::{Answer, Prop};
use crate::state::{self, CBC, CCM, CFB, ECB, GCM, State};
use crate::status::*;
use crate::tables::{self, ALGS, Value};
use cipher::array::{Array, ArraySize};
use cipher::common::InnerInit;
use cipher::typenum::Unsigned;
use cipher::{
    BlockCipherDecBackend, BlockCipherDecClosure, BlockCipherDecrypt, BlockCipherEncBackend, BlockCipherEncClosure,
    BlockCipherEncrypt, BlockModeDecrypt, BlockModeEncrypt, BlockSizeUser, InOut, InnerIvInit, IvState, KeyInit,
    ParBlocksSizeUser, StreamCipher, consts::U1, consts::U8,
};
use core::mem::offset_of;
use nt_types::abi::Plain;

/// `STATUS_DATA_ERROR`: a padding that does not check (r1 `pad-*-last0`).
pub const DATA_ERROR: u32 = 0xC000_003E;
/// `STATUS_AUTH_TAG_MISMATCH`: an AES key wrap that does not unwrap (r1
/// `kwrap-export-rfc3394-* import-tampered=`).
pub const AUTH_TAG_MISMATCH: u32 = 0xC000_A002;

/// `BCRYPT_BLOCK_PADDING`.
pub const BLOCK_PADDING: u32 = 0x1;
/// The `dwFlags` bits `BCryptEncrypt`/`BCryptDecrypt` accept on a cipher key
/// (r1 `enc-args flags=0x2:0x0 flags=0x4:0x0`, `0x40`, `0x100` and
/// `0x80000000` refused; 0x8 is not observed and refused, D613 item 7).
pub const ACCEPTED_FLAGS: u32 = 0x7;

nt_types::abi_struct! {
    #[layout(size = 408)]
    /// A cipher key object (D610 item 1, as built: D613 item 4): the common
    /// header ([`ObjectHeader`]: tag `KEY`, kind `CIPHER_KEY`, the key's
    /// length in `count`, its extent in `extra`), then its words and bytes,
    /// in the caller's buffer or a process-heap block. bcrypt.dll reaches
    /// each field through its address (D688 rule 1); a key uses the bytes
    /// [`Cipher::used`] says, never the 6 bytes of tail padding.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct CipherKey {
        pub head: ObjectHeader = 0,
        /// The chaining mode ([`crate::state::MODES`] index plus one).
        pub mode: u32 = 48,
        /// The CFB message block length (1 or the block length).
        pub segment: u32 = 52,
        /// RC2's effective key length in bits.
        pub effective: u32 = 56,
        /// XTS-AES's data unit (0 until set).
        pub unit: u32 = 60,
        /// The key's IV (block length bytes, at most 16).
        pub iv: [u8; 16] = 64,
        /// The key bytes (`count` of them).
        pub key: [u8; MAX_KEY] = 80,
        /// RC4's stream state, an [`Rc4`] written in place.
        pub rc4: [u8; 258] = 144,
    }
}

/// The longest key a cipher key keeps (RC4's and XTS-AES's 512 bits).
pub const MAX_KEY: usize = 64;

/// The nine cipher algorithms of the matrix (D608 item 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cipher {
    Aes,
    Des,
    Tdes,
    Tdes112,
    Desx,
    Rc2,
    Rc4,
    Xts,
    ChaCha,
}

impl Cipher {
    pub const ALL: [Cipher; 9] = [
        Cipher::Aes,
        Cipher::Des,
        Cipher::Tdes,
        Cipher::Tdes112,
        Cipher::Desx,
        Cipher::Rc2,
        Cipher::Rc4,
        Cipher::Xts,
        Cipher::ChaCha,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Cipher::Aes => "AES",
            Cipher::Des => "DES",
            Cipher::Tdes => "3DES",
            Cipher::Tdes112 => "3DES_112",
            Cipher::Desx => "DESX",
            Cipher::Rc2 => "RC2",
            Cipher::Rc4 => "RC4",
            Cipher::Xts => "XTS-AES",
            Cipher::ChaCha => "CHACHA20_POLY1305",
        }
    }

    /// The cipher algorithm at matrix index `alg`.
    pub fn of_alg(alg: usize) -> Option<Cipher> {
        let name = ALGS.get(alg)?.name;
        Cipher::ALL.iter().copied().find(|c| c.name() == name)
    }

    /// Its matrix index.
    pub fn alg(self) -> usize {
        tables::alg_index(self.name()).unwrap_or(0)
    }

    fn dword(self, prop: Prop) -> u32 {
        match tables::row(false, self.alg(), prop).map(|r| r.value) {
            Some(Value::Dword(v)) => v,
            _ => 0,
        }
    }

    /// `BlockLength` (1 for RC4 and CHACHA20_POLY1305).
    pub fn block(self) -> u32 {
        self.dword(Prop::BlockLength)
    }

    /// The `ObjectLength` of the algorithm outside GCM (D613 item 3: a GCM
    /// handle's key takes the same buffers, r1 `kmode-gcm-buffer`).
    pub fn object_length(self) -> u32 {
        self.dword(Prop::ObjectLength)
    }

    /// `KeyLengths` in bytes: minimum, maximum, increment.
    fn lengths(self) -> [u32; 3] {
        match tables::row(false, self.alg(), Prop::KeyLengths).map(|r| r.value) {
            Some(Value::Triple(t)) => [t[0] / 8, t[1] / 8, t[2] / 8],
            _ => [0, 0, 0],
        }
    }

    fn listed(self, n: u32) -> bool {
        let [min, max, inc] = self.lengths();
        (min..=max).contains(&n) && if inc == 0 { n == min } else { (n - min).is_multiple_of(inc) }
    }

    /// The key length a secret of `n` bytes makes (r1 `kgen-lengths-*`,
    /// `kgen-secret-*`): a listed length, or anything longer than the
    /// longest, truncated to it ("the excess will be ignored", Learn); any
    /// other length is `STATUS_INVALID_PARAMETER`.
    pub fn generate_len(self, n: u32) -> Result<u32, u32> {
        let max = self.lengths()[1];
        if n >= max {
            Ok(max)
        } else if self.listed(n) {
            Ok(n)
        } else {
            Err(INVALID_PARAMETER)
        }
    }

    /// The key length a `BCRYPT_KEY_DATA_BLOB` of `n` key bytes makes (r1
    /// `kblob-import-lengths-*`): RC2 and RC4 (8-bit steps) truncate as a
    /// secret does; the others take a listed length only.
    pub fn import_len(self, n: u32) -> Result<u32, u32> {
        if self.lengths()[2] == 1 {
            return self.generate_len(n);
        }
        if self.listed(n) { Ok(n) } else { Err(INVALID_PARAMETER) }
    }

    /// `KeyStrength` (r1 `kprops-*`, `kgen-secret-*`, `kmode-effkeylen-rc2-alg-40`).
    pub fn strength(self, key_len: u32, effective: u32) -> u32 {
        match self {
            Cipher::Des => 56,
            Cipher::Tdes => 168,
            Cipher::Tdes112 => 112,
            Cipher::Desx => 184,
            Cipher::Rc2 => effective,
            Cipher::Xts => key_len * 4,
            _ => key_len * 8,
        }
    }

    /// The bytes a key of `key_len` bytes uses from its handle.
    pub fn used(self, key_len: u32) -> u32 {
        if self == Cipher::Rc4 {
            offset_of!(CipherKey, rc4) as u32 + size_of::<rc4::Rc4>() as u32
        } else {
            offset_of!(CipherKey, key) as u32 + key_len
        }
    }
}

// Every key fits the shortest buffer Windows accepts: `ObjectLength - 30`
// (r1 `kgen-min-*-aligned`, D613 item 3), the handle 16-aligned in it
// (`cipher_tests`). RC4's state fills `rc4` and needs no alignment.
const _: () = assert!(size_of::<rc4::Rc4>() == 258 && align_of::<rc4::Rc4>() == 1);

/// A cipher key's settings, as its object's words hold them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub cipher: Cipher,
    pub mode: u32,
    pub segment: u32,
    pub effective: u32,
    pub unit: u32,
    pub key_len: u32,
}

impl Key {
    /// The settings a key made from algorithm handle `s` starts with (D610
    /// item 3, D613 item 5, D614 item 8): the handle's mode and RC2 effective
    /// length; CFB's message block the handle's if a program set it (r2
    /// `kmore-msgblock-inherit-aes-alg-16 key=16`), else 1 whatever the handle
    /// reports (r1 `cfb-aes-default default-msgblock=1`); XTS's data unit
    /// likewise, else 0 (r1 `xts-key-ieee1619-v1 msgblock=0`).
    pub fn new(cipher: Cipher, s: &State, key_len: u32) -> Key {
        let set = s.flags & state::MESSAGE_BLOCK_SET != 0;
        let segment = if set && s.message_block != 0 { s.message_block } else { 1 };
        let unit = if set && cipher == Cipher::Xts { s.message_block } else { 0 };
        Key { cipher, mode: s.mode, segment, effective: s.effective_key, unit, key_len }
    }

    pub fn block(&self) -> u32 {
        self.cipher.block()
    }

    /// `MessageBlockLength` on the key (r1 `kprops-*`, `kmode-msgblock-*`).
    pub fn message_block(&self) -> u32 {
        match self.mode {
            CBC | ECB => self.block(),
            CFB => self.segment,
            _ if self.cipher == Cipher::Xts => self.unit,
            _ => 1,
        }
    }

    /// An authenticated mode (slice 2b's).
    pub fn authenticated(&self) -> bool {
        matches!(self.mode, CCM | GCM) || self.cipher == Cipher::ChaCha
    }
}

// ------------------------------------------------------------ properties

/// An answer of `BCryptGetProperty` on a cipher key: a table answer, or the
/// key's IV (its block length bytes, which the caller copies).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAnswer {
    Plain(Answer),
    Iv(u32),
}

impl KeyAnswer {
    pub fn size(&self) -> u32 {
        match self {
            KeyAnswer::Plain(a) => a.size(),
            KeyAnswer::Iv(n) => *n,
        }
    }
}

/// `BCryptGetProperty` on a cipher key (r1 `kprops-*`): `AlgorithmName`,
/// `ProviderHandle`, `BlockLength`, `KeyLength`, `KeyStrength`,
/// `ChainingMode`, `MessageBlockLength`, `IV` (the key's IV, block length
/// bytes) and `PrimitiveType`; anything else `STATUS_NOT_SUPPORTED`
/// (`ObjectLength`, `KeyLengths`, `AuthTagLength` and `EffectiveKeyLength`
/// included).
pub fn property(k: &Key, prop: Prop, provider: u64) -> Result<KeyAnswer, u32> {
    let alg = State::open(k.cipher.alg(), 0);
    let plain = |a| Ok(KeyAnswer::Plain(a));
    match prop {
        Prop::ProviderHandle => plain(Answer::Handle(provider)),
        Prop::KeyLength => plain(Answer::Dword(k.key_len * 8)),
        Prop::KeyStrength => plain(Answer::Dword(k.cipher.strength(k.key_len, k.effective))),
        Prop::MessageBlockLength => plain(Answer::Dword(k.message_block())),
        Prop::ChainingMode => {
            let size = tables::row(false, k.cipher.alg(), prop).map_or(32, |r| r.size);
            plain(Answer::Str(mode_name(k.mode), size))
        }
        Prop::IV => Ok(KeyAnswer::Iv(k.block())),
        Prop::AlgorithmName | Prop::BlockLength | Prop::PrimitiveType => {
            alg.property(prop, provider).map(KeyAnswer::Plain)
        }
        _ => Err(NOT_SUPPORTED),
    }
}

/// What `BCryptGetProperty` on a cipher key does once the handle is known:
/// the arguments as on algorithm handles, then [`property`]; a short buffer
/// reports the size and writes nothing (r1 `kprops-* s=0xc0000023:<n>:none`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyGet {
    pub status: u32,
    pub size: Option<u32>,
    pub answer: Option<KeyAnswer>,
}

#[allow(clippy::too_many_arguments)]
pub fn get(
    k: &Key,
    provider: u64,
    name: impl FnMut(usize) -> u16,
    name_null: bool,
    result_null: bool,
    output_null: bool,
    cb_output: u32,
    f: u32,
) -> KeyGet {
    let fail = |status| KeyGet { status, size: None, answer: None };
    if let Err(e) = state::check_args(f, name_null, result_null) {
        return fail(e);
    }
    let answer = match state::find_property(name).and_then(|p| property(k, p, provider)) {
        Ok(a) => a,
        Err(e) => return fail(e),
    };
    let size = answer.size();
    let status = if output_null || cb_output >= size { SUCCESS } else { BUFFER_TOO_SMALL };
    KeyGet { status, size: Some(size), answer: (status == SUCCESS && !output_null).then_some(answer) }
}

/// What a successful `BCryptSetProperty` on a cipher key changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetCipher {
    Mode(u32),
    Segment(u32),
    Effective(u32),
    Unit(u32),
    /// The IV: the caller copies `cbInput` (the block length) bytes.
    Iv,
}

/// `BCryptSetProperty` on a cipher key once the name is known (r1
/// `kmode-key-mode-*`, `kmode-msgblock-*`, `kmode-effkeylen-*`,
/// `kmode-iv-*`, `kmode-readonly-*`): `ChainingMode` as on algorithm
/// handles (read up to its NUL whatever `cbInput` says); `MessageBlockLength`
/// in CFB (1 or the block length) and on XTS-AES (a multiple of 16, at least
/// 16), `STATUS_NOT_SUPPORTED` elsewhere before its length is checked;
/// `EffectiveKeyLength` on RC2 (16 to 1024); `IV` of exactly the block
/// length (not on RC4); anything else `STATUS_NOT_SUPPORTED`. `value`
/// reads the 4-byte input, `mode` the string.
pub fn set_property(
    k: &Key,
    prop: Prop,
    cb: u32,
    value: impl FnOnce() -> u32,
    mode: impl FnMut(usize) -> u16,
) -> Result<SetCipher, u32> {
    match prop {
        Prop::ChainingMode => match State::open(k.cipher.alg(), 0).set_mode(mode)? {
            state::Change::Mode(m) => Ok(SetCipher::Mode(m)),
            _ => Err(INVALID_PARAMETER),
        },
        Prop::MessageBlockLength if k.mode == CFB => {
            if cb != 4 {
                return Err(INVALID_PARAMETER);
            }
            let v = value();
            if v == 1 || v == k.block() { Ok(SetCipher::Segment(v)) } else { Err(INVALID_PARAMETER) }
        }
        Prop::MessageBlockLength if k.cipher == Cipher::Xts => {
            if cb != 4 {
                return Err(INVALID_PARAMETER);
            }
            let v = value();
            if v >= 16 && v.is_multiple_of(16) { Ok(SetCipher::Unit(v)) } else { Err(INVALID_PARAMETER) }
        }
        Prop::EffectiveKeyLength if k.cipher == Cipher::Rc2 => {
            if cb != 4 {
                return Err(INVALID_PARAMETER);
            }
            let v = value();
            if (16..=1024).contains(&v) { Ok(SetCipher::Effective(v)) } else { Err(INVALID_PARAMETER) }
        }
        Prop::IV if k.cipher != Cipher::Rc4 => {
            if cb == k.block() {
                Ok(SetCipher::Iv)
            } else {
                Err(INVALID_PARAMETER)
            }
        }
        _ => Err(NOT_SUPPORTED),
    }
}

// ------------------------------------------------------------ BCryptEncrypt and BCryptDecrypt

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Encrypt,
    Decrypt,
}

/// One `BCryptEncrypt`/`BCryptDecrypt` call's arguments, as far as the rules
/// look at them (the key and `pcbResult` are checked before, D613 item 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    pub dir: Dir,
    pub cb_input: u32,
    pub input_null: bool,
    pub output_null: bool,
    pub cb_output: u32,
    pub iv_null: bool,
    pub cb_iv: u32,
    pub padding_info_null: bool,
    pub flags: u32,
}

/// Where a call's IV comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Iv {
    /// No IV (ECB, RC4).
    None,
    /// The caller's `pbIV` (its first block length bytes).
    Given,
    /// The key's own IV (a NULL `pbIV` in CBC and CFB, r1 `enc-iv-null-*`,
    /// `enc-iv-property`).
    Key,
    /// XTS-AES's 8-byte data unit sequence number.
    Sequence,
}

/// A failure: the status, and the size written to `*pcbResult` first (if
/// any).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fail {
    pub status: u32,
    pub result: Option<u32>,
}

fn fail(status: u32, result: Option<u32>) -> Fail {
    Fail { status, result }
}

/// What a call does once its arguments check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// The size `*pcbResult` receives (on a padded decryption, the
    /// ciphertext length until the padding is read).
    pub size: u32,
    /// A NULL output: the size only.
    pub query: bool,
    /// Encryption with `BCRYPT_BLOCK_PADDING`: `size - cb_input` padding bytes.
    pub pad: bool,
    /// Decryption with `BCRYPT_BLOCK_PADDING`: the last block is unpadded.
    pub unpad: bool,
    pub iv: Iv,
}

/// The rules of a call on cipher key `k` (D611, D613 item 7, r1 `enc-*`,
/// `pad-*`, `cfb-*`, `rc4-*`, `xts-*`, `prec-encrypt`, `prec-decrypt`):
///
/// 0. An authenticated mode is [`crate::aead::plan`]'s (bcrypt.dll never
///    asks this function for one; it answers `STATUS_NOT_IMPLEMENTED`).
/// 1. `dwFlags` beyond [`ACCEPTED_FLAGS`], then a `pPaddingInfo`, are
///    `STATUS_INVALID_PARAMETER`, nothing written.
/// 2. XTS-AES: padding, no data unit, an IV that is not 8 bytes, or a length
///    that is not a positive multiple of the data unit are
///    `STATUS_INVALID_PARAMETER` with `*pcbResult` untouched.
/// 3. The size: the input length, or on a padded encryption the next
///    multiple of the block length above it; an input that is not a
///    multiple of the message block (CFB's 1 or block, CBC's and ECB's
///    block; a padded decryption's block) is `STATUS_INVALID_BUFFER_SIZE`
///    with the input length in `*pcbResult`.
/// 4. A NULL output is a size query (the input is not read; NULL is fine).
/// 5. With an output, `*pcbResult` receives the size; then a NULL input is
///    `STATUS_INVALID_PARAMETER`; an output shorter than the size (a padded
///    decryption: than the size less one block) is `STATUS_BUFFER_TOO_SMALL`;
///    then the IV: given to ECB or RC4 `STATUS_INVALID_PARAMETER`, shorter
///    than the block in CBC or CFB `STATUS_INVALID_BUFFER_SIZE` (longer is
///    fine, one block is used), NULL in CBC or CFB the key's own IV.
pub fn plan(k: &Key, c: &Call) -> Result<Run, Fail> {
    if k.authenticated() {
        // GCM, CCM and ChaCha20-Poly1305 are aead::plan's (D614).
        return Err(fail(NOT_IMPLEMENTED, None));
    }
    if c.flags & !ACCEPTED_FLAGS != 0 || !c.padding_info_null {
        return Err(fail(INVALID_PARAMETER, None));
    }
    let n = c.cb_input;
    let padding = c.flags & BLOCK_PADDING != 0;
    if k.cipher == Cipher::Xts {
        let unit = k.unit;
        if padding || unit == 0 || c.iv_null || c.cb_iv != 8 || n == 0 || !n.is_multiple_of(unit) {
            return Err(fail(INVALID_PARAMETER, None));
        }
        return finish(c, Run { size: n, query: false, pad: false, unpad: false, iv: Iv::Sequence }, n);
    }
    if k.cipher == Cipher::Rc4 {
        let run = Run { size: n, query: false, pad: false, unpad: false, iv: Iv::None };
        let run = finish(c, run, n)?;
        if !run.query && !c.iv_null {
            return Err(fail(INVALID_PARAMETER, Some(n)));
        }
        return Ok(run);
    }
    let b = k.block();
    let segment = if k.mode == CFB { k.segment } else { b };
    let (size, pad, unpad) = match (c.dir, padding) {
        (Dir::Encrypt, true) => ((n / b + 1).saturating_mul(b), true, false),
        (Dir::Decrypt, true) if n == 0 => (0, false, false),
        (Dir::Decrypt, true) => {
            if !n.is_multiple_of(b) {
                return Err(fail(INVALID_BUFFER_SIZE, Some(n)));
            }
            (n, false, true)
        }
        _ => {
            if !n.is_multiple_of(segment) {
                return Err(fail(INVALID_BUFFER_SIZE, Some(n)));
            }
            (n, false, false)
        }
    };
    let need = if unpad { n - b } else { size };
    let iv = match (k.mode, c.iv_null) {
        (ECB, true) => Iv::None,
        (ECB, false) => Iv::Given,
        (_, true) => Iv::Key,
        (_, false) => Iv::Given,
    };
    let run = finish(c, Run { size, query: false, pad, unpad, iv }, need)?;
    if run.query {
        return Ok(run);
    }
    match (k.mode, iv) {
        (ECB, Iv::Given) => Err(fail(INVALID_PARAMETER, Some(size))),
        (_, Iv::Given) if c.cb_iv < b => Err(fail(INVALID_BUFFER_SIZE, Some(size))),
        (ECB, _) => Ok(Run { iv: Iv::None, ..run }),
        _ => Ok(run),
    }
}

/// Steps 4 and 5's first part: the size query, the NULL input, the short
/// output (`need` bytes).
fn finish(c: &Call, run: Run, need: u32) -> Result<Run, Fail> {
    if c.output_null {
        return Ok(Run { query: true, ..run });
    }
    if c.input_null {
        return Err(fail(INVALID_PARAMETER, Some(run.size)));
    }
    if c.cb_output < need {
        return Err(fail(BUFFER_TOO_SMALL, Some(run.size)));
    }
    Ok(run)
}

/// Windows' unpadding of a decrypted last block `last` (r1 `pad-*`): the
/// pad count `p` is its last byte; `*pcbResult` is `cb_input - p` (wrapping,
/// so a count past the input reports a huge size); the bytes of the last
/// block written to the output are `(cb_input - p) mod block`; the status
/// is `STATUS_DATA_ERROR` unless `1 <= p <= block` and the last `p` bytes
/// all equal `p`. Returns (result, bytes of `last` to copy, status).
pub fn unpad(last: &[u8], cb_input: u32) -> (u32, usize, u32) {
    let b = last.len() as u32;
    let p = u32::from(last[last.len() - 1]);
    let result = cb_input.wrapping_sub(p);
    let copy = (result % b) as usize;
    let ok = (1..=b).contains(&p) && last[last.len() - p as usize..].iter().all(|&x| u32::from(x) == p);
    (result, copy, if ok { SUCCESS } else { DATA_ERROR })
}

// ------------------------------------------------------------ transforms

/// DESX (D609 item 3; r1 `desx-layout-KWV`: `C = K2 XOR DES_K(P XOR K1)`
/// with the 24 key bytes `K || K1 || K2`, K2 the key's own bytes).
#[derive(Clone)]
pub struct Desx {
    des: des::Des,
    pre: [u8; 8],
    post: [u8; 8],
}

impl Desx {
    pub fn new(key: &[u8]) -> Option<Desx> {
        let des = des::Des::new_from_slice(key.get(..8)?).ok()?;
        Some(Desx { des, pre: key.get(8..16)?.try_into().ok()?, post: key.get(16..24)?.try_into().ok()? })
    }
}

impl core::fmt::Debug for Desx {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Desx { .. }")
    }
}

impl Drop for Desx {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.pre);
        zeroize::Zeroize::zeroize(&mut self.post);
    }
}

impl BlockSizeUser for Desx {
    type BlockSize = U8;
}

impl ParBlocksSizeUser for Desx {
    type ParBlocksSize = U1;
}

impl BlockCipherEncBackend for Desx {
    fn encrypt_block(&self, mut block: InOut<'_, '_, Array<u8, U8>>) {
        let mut x = block.clone_in();
        x.iter_mut().zip(self.pre).for_each(|(a, b)| *a ^= b);
        BlockCipherEncrypt::encrypt_block(&self.des, &mut x);
        x.iter_mut().zip(self.post).for_each(|(a, b)| *a ^= b);
        *block.get_out() = x;
    }
}

impl BlockCipherDecBackend for Desx {
    fn decrypt_block(&self, mut block: InOut<'_, '_, Array<u8, U8>>) {
        let mut x = block.clone_in();
        x.iter_mut().zip(self.post).for_each(|(a, b)| *a ^= b);
        BlockCipherDecrypt::decrypt_block(&self.des, &mut x);
        x.iter_mut().zip(self.pre).for_each(|(a, b)| *a ^= b);
        *block.get_out() = x;
    }
}

impl BlockCipherEncrypt for Desx {
    fn encrypt_with_backend(&self, f: impl BlockCipherEncClosure<BlockSize = U8>) {
        f.call(self)
    }
}

impl BlockCipherDecrypt for Desx {
    fn decrypt_with_backend(&self, f: impl BlockCipherDecClosure<BlockSize = U8>) {
        f.call(self)
    }
}

/// One of the block ciphers, keyed for one call (the schedule is rebuilt
/// from the key bytes at each call and dropped, wiped, after it).
pub enum BlockCipher {
    Aes128(aes::Aes128),
    Aes192(aes::Aes192),
    Aes256(aes::Aes256),
    Des(des::Des),
    Tdes(des::TdesEde3),
    Tdes112(des::TdesEde2),
    Desx(Desx),
    Rc2(rc2::Rc2),
}

impl core::fmt::Debug for BlockCipher {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("BlockCipher { .. }")
    }
}

impl BlockCipher {
    /// The cipher of `k` over `key` (`k.key_len` bytes, checked at
    /// creation); RC2 with its effective length.
    pub fn new(k: &Key, key: &[u8]) -> Option<BlockCipher> {
        Some(match (k.cipher, key.len()) {
            (Cipher::Aes, 16) => BlockCipher::Aes128(aes::Aes128::new_from_slice(key).ok()?),
            (Cipher::Aes, 24) => BlockCipher::Aes192(aes::Aes192::new_from_slice(key).ok()?),
            (Cipher::Aes, 32) => BlockCipher::Aes256(aes::Aes256::new_from_slice(key).ok()?),
            (Cipher::Des, 8) => BlockCipher::Des(des::Des::new_from_slice(key).ok()?),
            (Cipher::Tdes, 24) => BlockCipher::Tdes(des::TdesEde3::new_from_slice(key).ok()?),
            (Cipher::Tdes112, 16) => BlockCipher::Tdes112(des::TdesEde2::new_from_slice(key).ok()?),
            (Cipher::Desx, 24) => BlockCipher::Desx(Desx::new(key)?),
            (Cipher::Rc2, 2..=16) if (16..=1024).contains(&k.effective) => {
                BlockCipher::Rc2(rc2::Rc2::new_with_eff_key_len(key, k.effective as usize))
            }
            _ => return None,
        })
    }

    /// Run `mode` over `data` (a multiple of the message block) with the
    /// chaining value `iv` (block length bytes), which receives the next
    /// one (CBC: the last ciphertext block; CFB: the shift register).
    pub fn run(&self, mode: u32, segment: u32, dir: Dir, iv: &mut [u8], data: &mut [u8]) {
        match self {
            BlockCipher::Aes128(c) => run_mode(c.clone(), mode, segment, dir, iv, data),
            BlockCipher::Aes192(c) => run_mode(c.clone(), mode, segment, dir, iv, data),
            BlockCipher::Aes256(c) => run_mode(c.clone(), mode, segment, dir, iv, data),
            BlockCipher::Des(c) => run_mode(c.clone(), mode, segment, dir, iv, data),
            BlockCipher::Tdes(c) => run_mode(c.clone(), mode, segment, dir, iv, data),
            BlockCipher::Tdes112(c) => run_mode(c.clone(), mode, segment, dir, iv, data),
            BlockCipher::Desx(c) => run_mode(c.clone(), mode, segment, dir, iv, data),
            BlockCipher::Rc2(c) => run_mode(c.clone(), mode, segment, dir, iv, data),
        }
    }
}

fn blocks<N: ArraySize>(data: &mut [u8]) -> &mut [Array<u8, N>] {
    Array::<u8, N>::slice_as_chunks_mut(data).0
}

fn set_iv<N: ArraySize>(iv: &mut [u8], state: &Array<u8, N>) {
    iv[..N::USIZE].copy_from_slice(state);
}

pub(crate) fn run_mode<C>(c: C, mode: u32, segment: u32, dir: Dir, iv: &mut [u8], data: &mut [u8])
where
    C: BlockCipherEncrypt + BlockCipherDecrypt + Clone,
{
    let n = <C as BlockSizeUser>::BlockSize::USIZE;
    let Ok(start) = Array::<u8, C::BlockSize>::try_from(&iv[..n]) else { return };
    match (mode, dir) {
        (ECB, Dir::Encrypt) => {
            ecb::Encryptor::<C>::inner_init(c).encrypt_blocks(blocks(data));
        }
        (ECB, Dir::Decrypt) => {
            ecb::Decryptor::<C>::inner_init(c).decrypt_blocks(blocks(data));
        }
        (CBC, Dir::Encrypt) => {
            let mut m = cbc::Encryptor::<C>::inner_iv_init(c, &start);
            m.encrypt_blocks(blocks(data));
            set_iv(iv, &m.iv_state());
        }
        (CBC, Dir::Decrypt) => {
            let mut m = cbc::Decryptor::<C>::inner_iv_init(c, &start);
            m.decrypt_blocks(blocks(data));
            set_iv(iv, &m.iv_state());
        }
        (CFB, Dir::Encrypt) if segment == 1 => {
            let mut m = cfb8::Encryptor::<C>::inner_iv_init(c, &start);
            m.encrypt_blocks(blocks(data));
            set_iv(iv, &m.iv_state());
        }
        (CFB, Dir::Decrypt) if segment == 1 => {
            let mut m = cfb8::Decryptor::<C>::inner_iv_init(c, &start);
            m.decrypt_blocks(blocks(data));
            set_iv(iv, &m.iv_state());
        }
        (CFB, Dir::Encrypt) => {
            let mut m = cfb_mode::Encryptor::<C>::inner_iv_init(c, &start);
            m.encrypt_blocks(blocks(data));
            set_iv(iv, &m.iv_state());
        }
        (CFB, Dir::Decrypt) => {
            let mut m = cfb_mode::Decryptor::<C>::inner_iv_init(c, &start);
            m.decrypt_blocks(blocks(data));
            set_iv(iv, &m.iv_state());
        }
        _ => {}
    }
}

/// XTS-AES over `data` (a positive multiple of `unit`, itself a multiple of
/// 16): data unit `i` uses the tweak of sequence number `seq + i` (r1
/// `xts-units-two-in-one-call second-unit-is-seq-plus-1=yes`), the 8-byte
/// little-endian `pbIV` widened to IEEE 1619's 128-bit little-endian tweak
/// (r1 `xts-v2-iv8`). The two key halves are Key1 then Key2.
pub fn xts(key: &[u8], unit: u32, seq: u64, dir: Dir, data: &mut [u8]) {
    let half = key.len() / 2;
    let (k1, k2) = key.split_at(half);
    macro_rules! go {
        ($c:ty) => {{
            let (Ok(a), Ok(b)) = (<$c>::new_from_slice(k1), <$c>::new_from_slice(k2)) else { return };
            let x = xts_mode::Xts128::<$c>::new(a, b);
            for (i, u) in data.chunks_mut(unit as usize).enumerate() {
                let tweak = xts_mode::get_tweak_default(u128::from(seq.wrapping_add(i as u64)));
                match dir {
                    Dir::Encrypt => x.encrypt_sector(u, tweak),
                    Dir::Decrypt => x.decrypt_sector(u, tweak),
                }
            }
        }};
    }
    match half {
        16 => go!(aes::Aes128),
        24 => go!(aes::Aes192),
        32 => go!(aes::Aes256),
        _ => {}
    }
}

pub use rc4::Rc4;

/// RC4's state for `key` (1 to 64 bytes, checked at creation).
pub fn rc4_new(key: &[u8]) -> Option<rc4::Rc4> {
    rc4::Rc4::new_from_slice(key).ok()
}

/// The next `out.len()` bytes of RC4 keystream (one position for both
/// directions, r1 `rc4-enc-then-dec dec-stream=continues`).
pub fn rc4_keystream(r: &mut rc4::Rc4, out: &mut [u8]) {
    out.fill(0);
    r.apply_keystream(out);
}

// ------------------------------------------------------------ blobs

/// The opaque blob's magic, `KSSM` (r1 `kblob-opaque-XTS-AES blob=`).
pub const OPAQUE_MAGIC: u32 = u32::from_le_bytes(*b"KSSM");
nt_types::abi_struct! {
    #[layout(size = 28, no_padding, plain)]
    /// The header of `BCRYPT_OPAQUE_KEY_BLOB`'s bytes, the "KSSM" blob: a
    /// Windows-internal format with no SDK definition, its words as native
    /// runs r1 and r2 print them (`kblob-opaque-*`, `kopaque-*`, D614 item
    /// 6). RC2 adds its effective key length after it; the key bytes
    /// follow at [`opaque_key_at`]. Parsed and built as bytes (D688 rule
    /// 12).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OpaqueHeader {
        /// The blob's whole length.
        pub length: u32 = 0,
        /// [`OPAQUE_MAGIC`].
        pub magic: u32 = 4,
        /// 0x0001_0000 (the version) with the algorithm's number.
        pub version_alg: u32 = 8,
        /// The chaining mode; XTS-AES's data unit; 0 for RC4 and
        /// CHACHA20_POLY1305.
        pub mode: u32 = 12,
        pub block: u32 = 16,
        pub strength: u32 = 20,
        pub key_len: u32 = 24,
    }
}

/// The opaque blob's header: length, magic, version and algorithm, the
/// mode (XTS-AES: the data unit), block length, key strength, key length;
/// RC2 adds its effective key length.
pub const OPAQUE_HEADER: usize = OpaqueHeader::SIZE;

nt_types::abi_struct! {
    #[layout(size = 560, no_padding)]
    /// AES's opaque blob, as r2 prints it for each key length and mode
    /// (`kopaque-AES-*`, D614 item 6): the key's bytes, Windows' expanded
    /// key (the key again at 60, then its round keys; zero in minwine's),
    /// two words, and the IV. r2 shows the words as 16 and 32 times the
    /// round count (160 and 320 for AES-128); what Windows keeps in them is
    /// not observed.
    #[repr(C)]
    pub struct OpaqueAes {
        pub header: OpaqueHeader = 0,
        /// The key's bytes; zero after its length.
        pub key: [u8; 32] = 28,
        pub schedule: [u8; 468] = 60,
        pub rounds_x16: u32 = 528,
        pub rounds_x32: u32 = 532,
        /// Zero in r2's blobs.
        pub _zero: [u8; 8] = 536,
        /// The key's current IV (r3 `kopiv-AES-*`).
        pub iv: [u8; 16] = 544,
    }
}

nt_types::abi_struct! {
    #[layout(size = 204, no_padding)]
    /// DESX's opaque blob (r2 `kopaque-DESX`, D614 item 6): the key's 24
    /// bytes (the DES key, then the input and output whitening), the
    /// whitening bytes again, Windows' DES key schedule (zero in
    /// minwine's) and the IV.
    #[repr(C)]
    pub struct OpaqueDesx {
        pub header: OpaqueHeader = 0,
        pub key: [u8; 24] = 28,
        /// The key's last 16 bytes.
        pub whitening: [u8; 16] = 52,
        pub schedule: [u8; 128] = 68,
        /// The key's current IV, as in the other block ciphers' blobs
        /// (D615 item 2).
        pub iv: [u8; 8] = 196,
    }
}

nt_types::abi_struct! {
    #[layout(size = 360, no_padding)]
    /// RC4's opaque blob (r2 `kopaque-RC4`, `kopaque-RC4-5`, D614 item 6):
    /// the key's bytes, Windows' stream state (zero in minwine's) and a
    /// byte r2 shows as 1 for both key lengths; what Windows keeps in it is
    /// not observed.
    #[repr(C)]
    pub struct OpaqueRc4 {
        pub header: OpaqueHeader = 0,
        /// The key's bytes ([`MAX_KEY`] at most); zero after its length.
        pub key: [u8; MAX_KEY] = 28,
        /// Zero in r2's blobs.
        pub _zero: [u8; 4] = 92,
        pub state: [u8; 256] = 96,
        pub one: u8 = 352,
        /// Zero in r2's blobs.
        pub _tail: [u8; 7] = 353,
    }
}

/// Each algorithm's opaque blob as r2 prints it (`kopaque-*`, D614 item 6):
/// its algorithm number, total size and where its key bytes start. The
/// blob is the same for two keys of the same bytes (`second-key-differs=none`).
fn opaque_layout(c: Cipher) -> (u32, usize, usize) {
    match c {
        Cipher::Rc4 => (1, size_of::<OpaqueRc4>(), offset_of!(OpaqueRc4, key)),
        Cipher::Aes => (2, size_of::<OpaqueAes>(), offset_of!(OpaqueAes, key)),
        Cipher::Des => (3, 172, 28),
        Cipher::Desx => (4, size_of::<OpaqueDesx>(), offset_of!(OpaqueDesx, key)),
        Cipher::Tdes => (5, 444, 28),
        Cipher::Tdes112 => (6, 436, 28),
        Cipher::Rc2 => (7, 312, 32),
        Cipher::Xts => (8, 92, 28),
        Cipher::ChaCha => (9, 60, 28),
    }
}

/// The opaque blob's size for a key of `c`.
pub fn opaque_size(c: Cipher, _key_len: u32) -> Option<u32> {
    Some(opaque_layout(c).1 as u32)
}

/// Does the opaque blob of `c` carry the key's IV, in its last block length
/// bytes? The block ciphers' blobs do (r3 `kopiv-AES-CBC-set ...
/// blob=...a0a1a2a3...af`, `kopiv-3DES-CBC-set`, D615 item 2); RC4's,
/// XTS-AES's and CHACHA20_POLY1305's do not (r1 `kblob-opaque-XTS-AES
/// second-key-same=yes` after the IV was set).
fn opaque_has_iv(c: Cipher) -> bool {
    !matches!(c, Cipher::Rc4 | Cipher::Xts | Cipher::ChaCha)
}

/// Write the opaque blob of key `k` with bytes `key` and IV `iv` into `out`
/// (its [`opaque_size`]): Windows' header and key bytes, DESX's whitening
/// bytes again after the key ([`OpaqueDesx`]), AES's two words (16 and 32
/// times its round count, [`OpaqueAes`]), RC4's 1 ([`OpaqueRc4`]), and a
/// block cipher's current IV in its
/// last block (r3 `kopiv-*`), as r2 and r3 show them. The rest, where
/// Windows keeps its expanded key schedule (and RC4 its stream state), is
/// zero: minwine never reads it back (D614 item 6's recorded difference).
pub fn opaque_write(k: &Key, key: &[u8], iv: &[u8; 16], out: &mut [u8]) {
    let c = k.cipher;
    let (id, size, at) = opaque_layout(c);
    out.fill(0);
    let n = key.len() as u32;
    let mode = match c {
        Cipher::Xts => k.unit,
        Cipher::Rc4 | Cipher::ChaCha => 0,
        _ => k.mode,
    };
    let h = OpaqueHeader {
        length: size as u32,
        magic: OPAQUE_MAGIC,
        version_alg: 0x0001_0000 | id,
        mode,
        block: c.block(),
        strength: c.strength(n, k.effective),
        key_len: n,
    };
    h.write_to(out);
    if c == Cipher::Rc2 {
        k.effective.write_to(&mut out[OPAQUE_HEADER..]);
    }
    out[at..at + key.len()].copy_from_slice(key);
    match c {
        Cipher::Desx => {
            let at = offset_of!(OpaqueDesx, whitening);
            out[at..at + 16].copy_from_slice(&key[8..24]);
        }
        Cipher::Aes => {
            // Two words after Windows' AES key schedule (r2 `kopaque-AES-*`).
            let rounds = n / 4 + 6;
            (16 * rounds).write_to(&mut out[offset_of!(OpaqueAes, rounds_x16)..]);
            (32 * rounds).write_to(&mut out[offset_of!(OpaqueAes, rounds_x32)..]);
        }
        Cipher::Rc4 => out[offset_of!(OpaqueRc4, one)] = 1,
        _ => {}
    }
    if opaque_has_iv(c) {
        let b = c.block() as usize;
        out[size - b..].copy_from_slice(&iv[..b]);
    }
}

/// What an opaque blob gives a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opaque {
    pub key_len: u32,
    /// XTS-AES's data unit (r2 `kopaque-XTS-AES-unit512 import-msgblock=512`).
    pub unit: u32,
    /// RC2's effective key length.
    pub effective: Option<u32>,
    /// A block cipher's IV (its first block length bytes): an import
    /// restores it (r3 `kopiv-AES-CBC-import-set iv=a0a1...`).
    pub iv: Option<[u8; 16]>,
}

/// An opaque blob of algorithm `c`, after its header checks (r1
/// `kblob-opaque-import`: the length, magic, algorithm and block words
/// checked, the mode word ignored; a truncated, longer or cross-algorithm
/// blob `STATUS_INVALID_PARAMETER`). The key bytes start at
/// [`opaque_key_at`].
pub fn opaque_parse(c: Cipher, blob: &[u8]) -> Result<Opaque, u32> {
    let (id, size, at) = opaque_layout(c);
    let h = match OpaqueHeader::read_from(blob) {
        Some(h)
            if blob.len() == size
                && h.length as usize == size
                && h.magic == OPAQUE_MAGIC
                && h.version_alg == 0x0001_0000 | id
                && h.block == c.block() =>
        {
            h
        }
        _ => return Err(INVALID_PARAMETER),
    };
    let key_len = h.key_len;
    if key_len as usize > size - at || c.import_len(key_len) != Ok(key_len) {
        return Err(INVALID_PARAMETER);
    }
    let unit = if c == Cipher::Xts { h.mode } else { 0 };
    if !unit.is_multiple_of(16) {
        return Err(INVALID_PARAMETER);
    }
    let effective = if c == Cipher::Rc2 {
        let e = u32::read_from(&blob[OPAQUE_HEADER..]).unwrap_or(0);
        if !(16..=1024).contains(&e) {
            return Err(INVALID_PARAMETER);
        }
        Some(e)
    } else {
        None
    };
    let iv = opaque_has_iv(c).then(|| {
        let b = c.block() as usize;
        let mut v = [0u8; 16];
        v[..b].copy_from_slice(&blob[size - b..]);
        v
    });
    Ok(Opaque { key_len, unit, effective, iv })
}

/// Where an opaque blob of `c` keeps its key bytes.
pub fn opaque_key_at(c: Cipher) -> usize {
    opaque_layout(c).2
}

/// Can cipher key `k` wrap or unwrap a key (`hExportKey`/`hImportKey` of
/// `BCRYPT_AES_WRAP_KEY_BLOB`, r1 `kwrap-keks`)? An AES key in CBC or CFB
/// (its answer: the block function's segment, 0 for CBC); ECB, GCM, CCM
/// and XTS-AES keys `STATUS_INVALID_PARAMETER`; other algorithms
/// `STATUS_INVALID_HANDLE`.
pub fn kek_check(k: &Key) -> Result<u32, u32> {
    match (k.cipher, k.mode) {
        (Cipher::Aes, CBC) => Ok(0),
        (Cipher::Aes, CFB) => Ok(k.segment),
        (Cipher::Aes, _) | (Cipher::Xts, _) => Err(INVALID_PARAMETER),
        _ => Err(INVALID_HANDLE),
    }
}

/// RFC 3394's wrap of `key` (a multiple of 8 bytes) under `kek` into `out`
/// (`key.len() + 8` bytes), the block function the KEK's mode
/// ([`crate::aead::KekBlock`], D614 item 7; CBC's is RFC 3394's).
pub fn wrap(kek: &[u8], segment: u32, key: &[u8], out: &mut [u8]) -> Result<(), u32> {
    let b = crate::aead::KekBlock::new(kek, segment).ok_or(INVALID_PARAMETER)?;
    let w = aes_kw::AesKw::<crate::aead::KekBlock>::inner_init(b);
    w.wrap_key(key, out).map(|_| ()).map_err(|_| INVALID_PARAMETER)
}

/// RFC 3394's unwrap of `blob` under `kek` into `out` (`blob.len() - 8`
/// bytes): an integrity failure, or a blob shorter than 16 bytes or not a
/// multiple of 8, is `STATUS_AUTH_TAG_MISMATCH` (r1 `import-tampered=`,
/// `import-short8=`).
pub fn unwrap(kek: &[u8], segment: u32, blob: &[u8], out: &mut [u8]) -> Result<usize, u32> {
    if blob.len() < 16 || !blob.len().is_multiple_of(8) {
        return Err(AUTH_TAG_MISMATCH);
    }
    let b = crate::aead::KekBlock::new(kek, segment).ok_or(INVALID_PARAMETER)?;
    let w = aes_kw::AesKw::<crate::aead::KekBlock>::inner_init(b);
    w.unwrap_key(blob, out).map(|k| k.len()).map_err(|_| AUTH_TAG_MISMATCH)
}

/// The `ChainingMode` value of mode `mode`.
pub fn mode_name(mode: u32) -> &'static str {
    state::MODES[(mode as usize).saturating_sub(1).min(5)]
}
