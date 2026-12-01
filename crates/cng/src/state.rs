//! An algorithm handle's state and `BCryptGetProperty`'s and
//! `BCryptSetProperty`'s answers (D570 items 5 and 6, D574 item 3, D576
//! items 2 and 3, D589 items 4 and 5).

use crate::class;
use crate::curves::{self, MODELLED};
use crate::names::{self, Matched};
use crate::open::flags;
use crate::prop::{Answer, Prop};
use crate::status::*;
use crate::tables::{self, ALGS, Value};

/// The chaining modes, by their property values; a state's `mode` is an
/// index into this list plus one (0: none).
pub const MODES: [&str; 6] =
    ["ChainingModeCBC", "ChainingModeECB", "ChainingModeCFB", "ChainingModeCCM", "ChainingModeGCM", "ChainingModeN/A"];
pub const CBC: u32 = 1;
pub const ECB: u32 = 2;
pub const CFB: u32 = 3;
pub const CCM: u32 = 4;
pub const GCM: u32 = 5;
pub const NA: u32 = 6;

/// `AuthTagLength` in CCM and GCM, and `ObjectLength` in GCM (`setprop
/// mode-AES-ChainingModeCCM`, `-GCM`; pseudo-handle 0x1E1's object length).
pub const CCM_TAG: [u32; 3] = [4, 16, 2];
pub const GCM_TAG: [u32; 3] = [12, 16, 1];
pub const GCM_OBJECT_LENGTH: u32 = 3262;
/// An algorithm object's flag word: `MessageBlockLength` was set by the
/// program (minwine's own bit, outside every open flag): a key made from
/// it takes that message block (r2 `kmore-msgblock-inherit-aes-alg-16`,
/// D614 item 8).
pub const MESSAGE_BLOCK_SET: u32 = 0x8000_0000;

/// An algorithm handle: a pseudo-handle's fixed state or an object's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    /// Index into [`ALGS`].
    pub alg: usize,
    /// The open's flags.
    pub flags: u32,
    /// The chaining mode ([`MODES`] index plus one, 0 for none).
    pub mode: u32,
    pub message_block: u32,
    pub effective_key: u32,
    /// The curve a program set ([`curves::encode`]), 0 for none.
    pub curve: u64,
}

/// How `BCryptSetProperty` reads its input, once the property is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setter {
    /// A NUL-terminated string, whatever `cbInput` says.
    Mode,
    /// Exactly 4 bytes.
    MessageBlock,
    /// Exactly 4 bytes.
    EffectiveKey,
    /// A NUL-terminated string within `cbInput`.
    Curve,
    /// `ECCParameters`: the whole input (Task 38, D625 item 2).
    CurveParams,
}

/// What a successful `BCryptSetProperty` changes: one word of the object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Mode(u32),
    MessageBlock(u32),
    EffectiveKey(u32),
    Curve(u64),
}

fn dword_row(alg: usize, prop: Prop) -> Option<u32> {
    match tables::row(false, alg, prop)?.value {
        Value::Dword(v) => Some(v),
        _ => None,
    }
}

fn str_row(alg: usize, prop: Prop) -> Option<&'static str> {
    match tables::row(false, alg, prop)?.value {
        Value::Str(s) => Some(s),
        _ => None,
    }
}

/// The chaining mode `alg` opens with (its `ChainingMode` record), 0 if it
/// has none.
pub fn default_mode(alg: usize) -> u32 {
    str_row(alg, Prop::ChainingMode).and_then(|s| MODES.iter().position(|&m| m == s)).map_or(0, |i| i as u32 + 1)
}

/// The modes `alg` takes (D576 item 3).
pub fn allows_mode(alg: usize, mode: u32) -> bool {
    match default_mode(alg) {
        0 => false,
        NA => mode == NA,
        _ => {
            matches!(mode, CBC | ECB | CFB)
                || (matches!(mode, CCM | GCM) && dword_row(alg, Prop::BlockLength) == Some(16))
        }
    }
}

/// The authenticated N/A cipher (CHACHA20_POLY1305: an N/A default mode and
/// an `AuthTagLength` record): `MessageBlockLength` cannot be set on it,
/// although it reports one (`setprop-readonly2-CHACHA20_POLY1305-*`, D589
/// item 5).
fn authenticated_na(alg: usize) -> bool {
    default_mode(alg) == NA && tables::row(false, alg, Prop::AuthTagLength).is_some()
}

/// The signature algorithms whose handles take no setting at all, like the
/// hashes, RSA and the key derivation algorithms (D589 item 5).
const SIGNS_NOTHING: [&str; 3] = ["RSA_SIGN", "ML-DSA", "Composite-ML-DSA"];

/// Does `alg`'s handle answer every `BCryptSetProperty` with
/// `STATUS_INVALID_HANDLE` (D589 item 5: `setprop-mode-other-*`,
/// `-custom-*`, `-pset-*`)? The others answer `STATUS_NOT_SUPPORTED` for what
/// they cannot set.
pub fn sets_nothing(alg: usize) -> bool {
    match ALGS[alg].class {
        class::HASH | class::ASYMMETRIC_ENCRYPTION | class::KEY_DERIVATION => true,
        class::SIGNATURE => SIGNS_NOTHING.contains(&ALGS[alg].name),
        _ => false,
    }
}

/// The curve list of `alg`, if it has one.
fn curve_list(alg: usize) -> Option<&'static [&'static str]> {
    match tables::row(false, alg, Prop::ECCCurveNameList)?.value {
        Value::Curves(c) => Some(c),
        _ => None,
    }
}

/// Can a program set `alg`'s curve? The generic algorithms list curves and
/// have no fixed one.
pub fn curve_settable(alg: usize) -> bool {
    curve_list(alg).is_some() && tables::row(false, alg, Prop::ECCCurveName).is_none()
}

impl State {
    /// The state of a fresh open of `alg` with `flags` (already checked).
    pub fn open(alg: usize, flags: u32) -> State {
        State {
            alg,
            flags,
            mode: default_mode(alg),
            message_block: dword_row(alg, Prop::MessageBlockLength).unwrap_or(0),
            effective_key: dword_row(alg, Prop::EffectiveKeyLength).unwrap_or(0),
            curve: 0,
        }
    }

    /// The state an object's words hold, if its algorithm index is valid.
    pub fn from_words(
        alg: u32,
        flags: u32,
        mode: u32,
        message_block: u32,
        effective_key: u32,
        curve: u64,
    ) -> Option<State> {
        let alg = alg as usize;
        (alg < ALGS.len() && mode as usize <= MODES.len()).then_some(State {
            alg,
            flags,
            mode,
            message_block,
            effective_key,
            curve,
        })
    }

    pub fn class(&self) -> u32 {
        ALGS[self.alg].class
    }

    /// An HMAC open of a hash: its values are the `hmac` records.
    pub fn hmac(&self) -> bool {
        self.class() == class::HASH && self.flags & flags::HMAC != 0
    }

    /// A reusable open of a hash: `IsReusableHash` is 1 (D576 item 1), for
    /// `BCRYPT_MULTI_FLAG` (0x40) too (r4's `x3create-open-*-multi`, D592
    /// item 3).
    pub fn reusable(&self) -> bool {
        self.class() == class::HASH && self.flags & (flags::REUSABLE | flags::MULTI) != 0
    }

    fn base(&self, prop: Prop, provider: u64) -> Result<Answer, u32> {
        let h = self.hmac();
        let Some(r) = tables::row(h, self.alg, prop) else {
            return Err(tables::refusal(h, self.alg, prop).unwrap_or(NOT_SUPPORTED));
        };
        Ok(match r.value {
            Value::Dword(v) => Answer::Dword(v),
            Value::Str(s) => Answer::Str(s, r.size),
            Value::Handle => Answer::Handle(provider),
            Value::Triple(t) => Answer::Triple(t),
            Value::Pair(p) => Answer::Pair(p),
            Value::Dwords(d) => Answer::Dwords(d),
            Value::Curves(c) => Answer::Curves(c),
            Value::Oids(o, n) => Answer::Oids(o, n),
            Value::Ecc(..) => {
                let fixed = str_row(self.alg, Prop::ECCCurveName).and_then(curves::by_name);
                match fixed.and_then(|c| MODELLED[c].params) {
                    Some(p) => Answer::Bytes(p),
                    None => return Err(NOT_IMPLEMENTED),
                }
            }
        })
    }

    /// `BCryptGetProperty`'s answer for `prop` (the handle and the other
    /// arguments already checked). `provider` is what `ProviderHandle`
    /// returns: the handle itself for an object, the provider object for a
    /// pseudo-handle (D576 item 4).
    pub fn property(&self, prop: Prop, provider: u64) -> Result<Answer, u32> {
        let cipher = self.class() == class::CIPHER;
        let has = |p| tables::row(false, self.alg, p).is_some();
        match prop {
            Prop::ChainingMode if cipher && self.mode != 0 => {
                if let Some(r) = tables::row(false, self.alg, prop) {
                    return Ok(Answer::Str(MODES[self.mode as usize - 1], r.size));
                }
            }
            Prop::AuthTagLength if cipher && self.mode == CCM => return Ok(Answer::Triple(CCM_TAG)),
            Prop::AuthTagLength if cipher && self.mode == GCM => return Ok(Answer::Triple(GCM_TAG)),
            Prop::ObjectLength if cipher && self.mode == GCM => return Ok(Answer::Dword(GCM_OBJECT_LENGTH)),
            Prop::MessageBlockLength if has(prop) => return Ok(Answer::Dword(self.message_block)),
            Prop::EffectiveKeyLength if has(prop) => return Ok(Answer::Dword(self.effective_key)),
            Prop::IsReusableHash if self.reusable() && tables::row(self.hmac(), self.alg, prop).is_some() => {
                return Ok(Answer::Dword(1));
            }
            Prop::ECCCurveName | Prop::KeyLengths | Prop::ECCParameters => {
                if let Some((c, mask)) = curves::decode(self.curve) {
                    let curve = MODELLED[c];
                    return match prop {
                        Prop::ECCCurveName if mask & curves::NAMELESS != 0 => Err(INVALID_PARAMETER),
                        Prop::ECCCurveName => Ok(Answer::Spelled(curve.name, mask)),
                        Prop::KeyLengths => Ok(Answer::Triple([curve.bits, curve.bits, 0])),
                        _ => curve.params.map(Answer::Bytes).ok_or(NOT_IMPLEMENTED),
                    };
                }
            }
            _ => {}
        }
        self.base(prop, provider)
    }

    /// Can `prop` be set on this handle, and how is its input read? (D589
    /// item 5: a property that cannot be set is `STATUS_INVALID_HANDLE` on
    /// the algorithms of [`sets_nothing`] and `STATUS_NOT_SUPPORTED` on the
    /// others; the key-encapsulation algorithms refuse `ParameterSetName`
    /// with `STATUS_INVALID_PARAMETER`.)
    pub fn setter(&self, prop: Prop) -> Result<Setter, u32> {
        let has = |p| tables::row(false, self.alg, p).is_some();
        match prop {
            Prop::ChainingMode if self.class() == class::CIPHER => Ok(Setter::Mode),
            Prop::MessageBlockLength if has(prop) && !authenticated_na(self.alg) => Ok(Setter::MessageBlock),
            Prop::EffectiveKeyLength if has(prop) => Ok(Setter::EffectiveKey),
            Prop::ECCCurveName if curve_settable(self.alg) => Ok(Setter::Curve),
            Prop::ECCParameters if curve_settable(self.alg) => Ok(Setter::CurveParams),
            Prop::ParameterSetName if self.class() == class::KEY_ENCAPSULATION => Err(INVALID_PARAMETER),
            _ if sets_nothing(self.alg) => Err(INVALID_HANDLE),
            _ => Err(NOT_SUPPORTED),
        }
    }

    /// `BCryptSetProperty`'s input length, after [`check_args`]: on the
    /// post-quantum algorithms a length of 0 is `STATUS_INVALID_PARAMETER`
    /// (`setprop-pset-size-ML-DSA zero=`, D589 item 5); elsewhere each setter
    /// reads its own way (a hash given length 0 still answers
    /// `STATUS_INVALID_HANDLE`, `setprop-custom-* cs-empty=`).
    pub fn check_set_length(&self, cb_input: u32) -> Result<(), u32> {
        if cb_input == 0 && self.writes_zero_size() { Err(INVALID_PARAMETER) } else { Ok(()) }
    }

    /// Does this handle write 0 to `*pcbResult` before its checks (the
    /// post-quantum algorithms, D589 item 4)?
    pub fn writes_zero_size(&self) -> bool {
        tables::writes_zero_size(self.alg)
    }

    /// The size a buffer too small for `answer` reports: the record's
    /// `short=` where it has one (ML-DSA's `AlgorithmName`: 0), else the
    /// answer's size.
    pub fn short_size(&self, prop: Prop, answer: &Answer) -> u32 {
        match tables::row(self.hmac(), self.alg, prop) {
            Some(r) if r.short != r.size => r.short,
            _ => answer.size(),
        }
    }

    /// `ChainingMode` from the string `read` gives (read only as far as it
    /// can still match a mode).
    pub fn set_mode(&self, read: impl FnMut(usize) -> u16) -> Result<Change, u32> {
        match names::compare(&MODES, read) {
            Matched::Exact(i) if allows_mode(self.alg, i as u32 + 1) => Ok(Change::Mode(i as u32 + 1)),
            Matched::Exact(_) => Err(NOT_SUPPORTED),
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// A 4-byte property: `cb` bytes given, `value` reads them (only when
    /// `cb` is 4).
    pub fn set_dword(&self, setter: Setter, cb: u32, value: impl FnOnce() -> u32) -> Result<Change, u32> {
        if cb != 4 {
            return Err(INVALID_PARAMETER);
        }
        let v = value();
        match setter {
            Setter::MessageBlock => {
                let block = dword_row(self.alg, Prop::BlockLength).unwrap_or(0);
                if v == 1 || v == block { Ok(Change::MessageBlock(v)) } else { Err(INVALID_PARAMETER) }
            }
            Setter::EffectiveKey if (16..=1024).contains(&v) => Ok(Change::EffectiveKey(v)),
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// `ECCCurveName` from the `cb` bytes `read` gives: a NUL must come
    /// within them (D576 item 2).
    pub fn set_curve(&self, cb: u32, mut read: impl FnMut(usize) -> u16) -> Result<Change, u32> {
        let list = curve_list(self.alg).ok_or(NOT_SUPPORTED)?;
        let units = (cb / 2) as usize;
        let k = match names::compare(list, |i| if i < units { read(i) } else { 0xFFFF }) {
            Matched::Exact(k) => (k, 0),
            Matched::OtherCase(k, mask) => (k, mask),
            _ => return Err(INVALID_PARAMETER),
        };
        let Some(c) = curves::by_name(list[k.0]) else { return Err(NOT_IMPLEMENTED) };
        if MODELLED[c].agreement_only && self.class() == class::SIGNATURE {
            return Err(NOT_SUPPORTED);
        }
        Ok(Change::Curve(curves::encode(c, k.1)))
    }

    /// `ECCParameters` on a generic ECDH or ECDSA handle (task 38 r1
    /// `eccblob-params`): a `BCRYPT_ECC_PARAMETER_HEADER` of version 1 and
    /// exactly the length its fields give, else `STATUS_NOT_SUPPORTED`
    /// (`version2`, `cb-short`, `seed-declared`); parameters equal to a
    /// modelled curve's select it without a name (`set-p256-params=0x0
    /// curve-after=st:0xc000000d keylengths-after=...`). Windows accepts
    /// any other short-Weierstrass curve too (`b-changed=0x0`); no crate
    /// computes on a curve chosen at run time, so minwine answers
    /// `STATUS_NOT_IMPLEMENTED` there (D616 item 6's blocker, D625 item 2).
    pub fn set_params(&self, b: &[u8]) -> Result<Change, u32> {
        if b.len() < 28 {
            return Err(NOT_SUPPORTED);
        }
        let w = |i: usize| u64::from(u32::from_le_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]));
        let len = 28 + 5 * w(3) + w(4) + w(5) + w(6);
        if w(0) != 1 || len != b.len() as u64 {
            return Err(NOT_SUPPORTED);
        }
        let c = MODELLED.iter().position(|c| c.params == Some(b)).ok_or(NOT_IMPLEMENTED)?;
        if MODELLED[c].agreement_only && self.class() == class::SIGNATURE {
            return Err(NOT_SUPPORTED);
        }
        Ok(Change::Curve(curves::encode(c, curves::NAMELESS)))
    }

    /// This state after `change`.
    pub fn with(mut self, change: Change) -> State {
        match change {
            Change::Mode(m) => self.mode = m,
            Change::MessageBlock(v) => self.message_block = v,
            Change::EffectiveKey(v) => self.effective_key = v,
            Change::Curve(c) => self.curve = c,
        }
        self
    }
}

/// The property a program names, compared exactly (`props-neg-name-*`):
/// the empty name is `STATUS_INVALID_PARAMETER`, any unknown one
/// `STATUS_NOT_SUPPORTED`.
pub fn find_property(read: impl FnMut(usize) -> u16) -> Result<Prop, u32> {
    let names: [&str; Prop::ALL.len()] = core::array::from_fn(|i| Prop::ALL[i].name());
    match names::compare(&names, read) {
        Matched::Exact(i) => Ok(Prop::ALL[i]),
        Matched::Empty => Err(INVALID_PARAMETER),
        _ => Err(NOT_SUPPORTED),
    }
}

/// `BCryptGetProperty`'s and `BCryptSetProperty`'s checks after the handle:
/// nonzero flags, a NULL name or a NULL size (get) / input (set) pointer
/// are `STATUS_INVALID_PARAMETER` (`props-neg-*`, `setprop size-AES`).
pub fn check_args(flags: u32, name_null: bool, pointer_null: bool) -> Result<(), u32> {
    if flags != 0 || name_null || pointer_null { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// What `BCryptGetProperty` does once the handle is known: the status, the
/// value written to `*pcbResult` (if any), and the answer to write into the
/// output buffer (only on success with an output).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Get {
    pub status: u32,
    pub size: Option<u32>,
    pub answer: Option<Answer>,
}

impl Get {
    fn fail(status: u32, size: Option<u32>) -> Get {
        Get { status, size, answer: None }
    }
}

/// `BCryptGetProperty` on a handle of state `s` (D574 item 3, D589 item 4):
/// `name` reads the property name (never called when `name_null`),
/// `provider` is what `ProviderHandle` answers.
#[allow(clippy::too_many_arguments)]
pub fn get(
    s: &State,
    provider: u64,
    mut name: impl FnMut(usize) -> u16,
    name_null: bool,
    result_null: bool,
    output_null: bool,
    cb_output: u32,
    flags: u32,
) -> Get {
    let mut written = None;
    let name = &mut name;
    let prop = if s.writes_zero_size() {
        if let Err(e) = check_args(0, name_null, result_null) {
            return Get::fail(e, None);
        }
        let prop = find_property(&mut *name);
        if prop == Err(INVALID_PARAMETER) {
            return Get::fail(INVALID_PARAMETER, None);
        }
        written = Some(0);
        if let Err(e) = zero_size_checks(flags, output_null, cb_output) {
            return Get::fail(e, written);
        }
        prop
    } else {
        if let Err(e) = check_args(flags, name_null, result_null) {
            return Get::fail(e, None);
        }
        find_property(&mut *name)
    };
    if prop == Err(NOT_SUPPORTED)
        && let Some(answer) = parameter_set_names(s, name)
    {
        let (status, size) = fits(&answer, output_null, cb_output, answer.size());
        let answer = (status == SUCCESS && !output_null).then_some(answer);
        return Get { status, size: Some(size), answer };
    }
    let (p, answer) = match prop.and_then(|p| s.property(p, provider).map(|a| (p, a))) {
        Ok(v) => v,
        Err(e) => return Get::fail(e, written),
    };
    let (status, size) = fits(&answer, output_null, cb_output, s.short_size(p, &answer));
    let answer = (status == SUCCESS && !output_null).then_some(answer);
    Get { status, size: Some(size), answer }
}

/// `ParameterSetNameList`, which no other handle answers, so it is no
/// [`Prop`] (D640 item 6).
pub const PARAMETER_SET_NAME_LIST: &str = "ParameterSetNameList";

/// `ParameterSetNameList` on a Composite-ML-DSA algorithm handle: its four
/// parameter sets in a `BCRYPT_ECC_CURVE_NAMES`-shaped list, the count, a
/// pointer to the pointer array, the pointers, the names (216 bytes, Task
/// 39's config probe r1 and r2 `props-alg-Composite-ML-DSA
/// ParameterSetNameList=len:216`: count 4, the array at offset 16, the
/// names from 48, each pointer into the caller's buffer). Every other
/// handle r2 asks answers `STATUS_NOT_SUPPORTED`, as for an unknown name
/// (`props-alg-Composite-ML-KEM`, `props-key-cmldsa-44`).
fn parameter_set_names(s: &State, name: &mut impl FnMut(usize) -> u16) -> Option<Answer> {
    const SETS: [&str; 4] =
        ["44-ECDSA-P256-SHA256", "65-ECDSA-P256-SHA512", "65-ECDSA-P384-SHA512", "87-ECDSA-P384-SHA512"];
    if ALGS[s.alg].name != "Composite-ML-DSA" {
        return None;
    }
    match names::compare(&[PARAMETER_SET_NAME_LIST], name) {
        Matched::Exact(0) => Some(Answer::Curves(&SETS)),
        _ => None,
    }
}

/// `BCryptGetProperty`'s checks on a handle that writes 0 to `*pcbResult`
/// first (D589 item 4), after that write: nonzero flags, and an output whose
/// NULL-ness differs from a zero length, are `STATUS_INVALID_PARAMETER`
/// (`props-neg-flags-ML-KEM-*`, `-null-buf-len4-`, `-buf-len0-`,
/// `refuse-* buf0=`).
pub fn zero_size_checks(flags: u32, output_null: bool, cb_output: u32) -> Result<(), u32> {
    if flags != 0 || output_null != (cb_output == 0) { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// The size and status `BCryptGetProperty` answers for `answer` given a
/// NULL output or `cb_output` bytes: a NULL output is a size query; a
/// buffer one byte short or more is `STATUS_BUFFER_TOO_SMALL` with nothing
/// written and the size `short` (D574 item 3; [`State::short_size`]).
pub fn fits(answer: &Answer, output_null: bool, cb_output: u32, short: u32) -> (u32, u32) {
    let size = answer.size();
    if output_null || cb_output >= size { (SUCCESS, size) } else { (BUFFER_TOO_SMALL, short) }
}
