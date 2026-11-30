//! An algorithm handle's state and `BCryptGetProperty`'s and
//! `BCryptSetProperty`'s answers (D570 items 5 and 6, D574 item 3, D576
//! items 2 and 3).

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
const CBC: u32 = 1;
const ECB: u32 = 2;
const CFB: u32 = 3;
const CCM: u32 = 4;
const GCM: u32 = 5;
const NA: u32 = 6;

/// `AuthTagLength` in CCM and GCM, and `ObjectLength` in GCM (`setprop
/// mode-AES-ChainingModeCCM`, `-GCM`; pseudo-handle 0x1E1's object length).
pub const CCM_TAG: [u32; 3] = [4, 16, 2];
pub const GCM_TAG: [u32; 3] = [12, 16, 1];
pub const GCM_OBJECT_LENGTH: u32 = 3262;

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

    /// A reusable open of a hash: `IsReusableHash` is 1 (D576 item 1).
    pub fn reusable(&self) -> bool {
        self.class() == class::HASH && self.flags & flags::REUSABLE != 0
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

    /// Can `prop` be set on this handle, and how is its input read? (D576
    /// item 3: `ChainingMode` on anything but a cipher is
    /// `STATUS_INVALID_HANDLE`; another property that cannot be set,
    /// `STATUS_NOT_SUPPORTED`.)
    pub fn setter(&self, prop: Prop) -> Result<Setter, u32> {
        let has = |p| tables::row(false, self.alg, p).is_some();
        match prop {
            Prop::ChainingMode if self.class() == class::CIPHER => Ok(Setter::Mode),
            Prop::ChainingMode => Err(INVALID_HANDLE),
            Prop::MessageBlockLength if has(prop) => Ok(Setter::MessageBlock),
            Prop::EffectiveKeyLength if has(prop) => Ok(Setter::EffectiveKey),
            Prop::ECCCurveName if curve_settable(self.alg) => Ok(Setter::Curve),
            _ => Err(NOT_SUPPORTED),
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

/// The size and status `BCryptGetProperty` answers for `answer` given a
/// NULL output or `cb_output` bytes: a NULL output is a size query; a
/// buffer one byte short or more is `STATUS_BUFFER_TOO_SMALL` with nothing
/// written (D574 item 3).
pub fn fits(answer: &Answer, output_null: bool, cb_output: u32) -> (u32, u32) {
    let size = answer.size();
    if output_null || cb_output >= size { (SUCCESS, size) } else { (BUFFER_TOO_SMALL, size) }
}
