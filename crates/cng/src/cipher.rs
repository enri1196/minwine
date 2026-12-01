//! Cipher keys (M9 Task 37, D608 to D613): the nine cipher algorithms of the
//! 26100 matrix as key objects, their key lengths, properties and
//! `BCryptSetProperty` rules, `BCryptEncrypt`'s and `BCryptDecrypt`'s
//! argument and size rules for the block, stream and XTS modes, Windows'
//! padding, the transforms over the RustCrypto crates (D609), the opaque blobs
//! whose bytes run r1 shows, and the AES key wrap of
//! `BCRYPT_AES_WRAP_KEY_BLOB` (RFC 3394 through `aes-kw`).
//!
//! Every rule is Windows' as native run r1 of `m9_bcrypt_key_probe` shows it
//! (D613); where r1 leaves a point open, D613 names minwine's choice. The
//! authenticated modes (GCM, CCM, ChaCha20-Poly1305) make, export, import and
//! duplicate keys here; their encryption is slice 2b's (D613 item 12).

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

/// A cipher key's words and bytes after the common header (D610 item 1, as
/// built: D613 item 4).
pub mod layout {
    /// The chaining mode ([`crate::state::MODES`] index plus one).
    pub const MODE: u64 = 48;
    /// The CFB message block length (1 or the block length).
    pub const SEGMENT: u64 = 52;
    /// RC2's effective key length in bits.
    pub const EFFECTIVE: u64 = 56;
    /// XTS-AES's data unit (0 until set).
    pub const UNIT: u64 = 60;
    /// The key's IV (block length bytes, at most 16).
    pub const IV: u64 = 64;
    /// The key bytes (`COUNT` of them, at most [`super::MAX_KEY`]).
    pub const KEY: u64 = 80;
    /// RC4's stream state (`rc4::Rc4`, 258 bytes, alignment 1).
    pub const RC4: u64 = 144;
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
            layout::RC4 as u32 + core::mem::size_of::<rc4::Rc4>() as u32
        } else {
            layout::KEY as u32 + key_len
        }
    }
}

// Every key fits the shortest buffer Windows accepts: `ObjectLength - 30`
// (r1 `kgen-min-*-aligned`, D613 item 3), the handle 16-aligned in it.
const _: () = assert!(layout::KEY as usize + MAX_KEY <= layout::RC4 as usize);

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
    /// item 3, D613 item 5): the handle's mode and RC2 effective length; CFB's
    /// message block 1 whatever the handle reports (r1 `cfb-aes-default
    /// default-msgblock=1`); XTS's data unit 0 (r1 `xts-key-ieee1619-v1
    /// msgblock=0`).
    pub fn new(cipher: Cipher, s: &State, key_len: u32) -> Key {
        Key { cipher, mode: s.mode, segment: 1, effective: s.effective_key, unit: 0, key_len }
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
/// 0. An authenticated mode is `STATUS_NOT_IMPLEMENTED` until slice 2b.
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
        // GCM, CCM and ChaCha20-Poly1305: slice 2b's, after run r2 (D613
        // item 12).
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
        (Dir::Decrypt, true) => {
            if n == 0 || !n.is_multiple_of(b) {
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

fn run_mode<C>(c: C, mode: u32, segment: u32, dir: Dir, iv: &mut [u8], data: &mut [u8])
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
/// The opaque blob's header: length, magic, version and algorithm, a word
/// Windows ignores, block length, key strength, key length.
pub const OPAQUE_HEADER: usize = 28;

/// The algorithm word of the opaque blobs r1 prints whole (XTS-AES 8,
/// CHACHA20_POLY1305 9, version 1 in the high half). The other seven
/// algorithms' blobs differ between two keys of the same bytes (r1
/// `kblob-opaque-* second-key-same=no`): minwine does not make them until a
/// run shows their header (D613 item 9).
fn opaque_id(c: Cipher, key_len: u32) -> Option<(u32, usize)> {
    match (c, key_len) {
        (Cipher::Xts, 32) => Some((0x0001_0008, 32)),
        (Cipher::ChaCha, 32) => Some((0x0001_0009, 0)),
        _ => None,
    }
}

/// The opaque blob's size for a key, if minwine makes it.
pub fn opaque_size(c: Cipher, key_len: u32) -> Option<u32> {
    opaque_id(c, key_len).map(|(_, tail)| (OPAQUE_HEADER + key_len as usize + tail) as u32)
}

/// Write the opaque blob of `key` into `out` (its [`opaque_size`]).
pub fn opaque_write(c: Cipher, key: &[u8], out: &mut [u8]) {
    let Some((id, _)) = opaque_id(c, key.len() as u32) else { return };
    let size = out.len() as u32;
    let words = [size, OPAQUE_MAGIC, id, 0, c.block(), c.strength(key.len() as u32, 0), key.len() as u32];
    out.fill(0);
    for (i, w) in words.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&w.to_le_bytes());
    }
    out[OPAQUE_HEADER..OPAQUE_HEADER + key.len()].copy_from_slice(key);
}

/// The key length an opaque blob of algorithm `c` holds, after its header
/// checks (r1 `kblob-opaque-import`: the length, magic, algorithm and block
/// words checked, the word at 12 ignored; a truncated, longer or
/// cross-algorithm blob `STATUS_INVALID_PARAMETER`). `None`: a blob of an
/// algorithm minwine does not make (`STATUS_NOT_IMPLEMENTED`).
pub fn opaque_parse(c: Cipher, blob: &[u8]) -> Result<u32, u32> {
    if !matches!(c, Cipher::Xts | Cipher::ChaCha) {
        return Err(NOT_IMPLEMENTED);
    }
    if blob.len() < OPAQUE_HEADER {
        return Err(INVALID_PARAMETER);
    }
    let w = |i: usize| u32::from_le_bytes([blob[4 * i], blob[4 * i + 1], blob[4 * i + 2], blob[4 * i + 3]]);
    let key_len = w(6);
    let Some((id, _)) = opaque_id(c, key_len) else { return Err(INVALID_PARAMETER) };
    let ok = opaque_size(c, key_len) == Some(blob.len() as u32)
        && w(0) as usize == blob.len()
        && w(1) == OPAQUE_MAGIC
        && w(2) == id
        && w(4) == c.block()
        && w(5) == c.strength(key_len, 0);
    if ok { Ok(key_len) } else { Err(INVALID_PARAMETER) }
}

/// Can cipher key `k` wrap or unwrap a key (`hExportKey`/`hImportKey` of
/// `BCRYPT_AES_WRAP_KEY_BLOB`, r1 `kwrap-keks`)? An AES key in CBC; ECB,
/// GCM, CCM and XTS-AES keys `STATUS_INVALID_PARAMETER`; other algorithms
/// `STATUS_INVALID_HANDLE`. An AES key in CFB wraps to other bytes than RFC
/// 3394's (`aes-cfb=0x0:differs`), which minwine cannot reproduce yet:
/// `STATUS_NOT_IMPLEMENTED` (D613 item 10).
pub fn kek_check(k: &Key) -> Result<(), u32> {
    match (k.cipher, k.mode) {
        (Cipher::Aes, CBC) => Ok(()),
        (Cipher::Aes, CFB) => Err(NOT_IMPLEMENTED),
        (Cipher::Aes, _) | (Cipher::Xts, _) => Err(INVALID_PARAMETER),
        _ => Err(INVALID_HANDLE),
    }
}

/// RFC 3394's wrap of `key` (a multiple of 8 bytes) under `kek` into `out`
/// (`key.len() + 8` bytes).
pub fn wrap(kek: &[u8], key: &[u8], out: &mut [u8]) -> Result<(), u32> {
    macro_rules! go {
        ($t:ty) => {
            <$t>::new_from_slice(kek)
                .map_err(|_| INVALID_PARAMETER)?
                .wrap_key(key, out)
                .map(|_| ())
                .map_err(|_| INVALID_PARAMETER)
        };
    }
    match kek.len() {
        16 => go!(aes_kw::KwAes128),
        24 => go!(aes_kw::KwAes192),
        32 => go!(aes_kw::KwAes256),
        _ => Err(INVALID_PARAMETER),
    }
}

/// RFC 3394's unwrap of `blob` under `kek` into `out` (`blob.len() - 8`
/// bytes): an integrity failure, or a blob shorter than 16 bytes or not a
/// multiple of 8, is `STATUS_AUTH_TAG_MISMATCH` (r1 `import-tampered=`,
/// `import-short8=`).
pub fn unwrap(kek: &[u8], blob: &[u8], out: &mut [u8]) -> Result<usize, u32> {
    if blob.len() < 16 || !blob.len().is_multiple_of(8) {
        return Err(AUTH_TAG_MISMATCH);
    }
    macro_rules! go {
        ($t:ty) => {
            <$t>::new_from_slice(kek)
                .map_err(|_| INVALID_PARAMETER)?
                .unwrap_key(blob, out)
                .map(|k| k.len())
                .map_err(|_| AUTH_TAG_MISMATCH)
        };
    }
    match kek.len() {
        16 => go!(aes_kw::KwAes128),
        24 => go!(aes_kw::KwAes192),
        32 => go!(aes_kw::KwAes256),
        _ => Err(INVALID_PARAMETER),
    }
}

/// The `ChainingMode` value of mode `mode`.
pub fn mode_name(mode: u32) -> &'static str {
    state::MODES[(mode as usize).saturating_sub(1).min(5)]
}
