//! Property set streams ([MS-OLEPS]).
//!
//! [`Set::parse`] reads a whole stream, [`Set::write`] makes one. A count or
//! length in the stream is checked against the bytes that are left before
//! anything is made from it, and the values of a set together may not have
//! more bytes than the set: several entries at one value, which would take
//! its memory many times, are damage.

use alloc::vec::Vec;

use com::hr;
use nt_types::abi::Plain;

use crate::path::same_text;
use crate::wire::{CORRUPT, Reader, units};
use crate::{Alloc, Result, copied, push};

/// The variant types a property set can hold ([MS-OLEPS] 2.15).
pub mod vt {
    pub const EMPTY: u16 = 0;
    pub const NULL: u16 = 1;
    pub const I2: u16 = 2;
    pub const I4: u16 = 3;
    pub const R4: u16 = 4;
    pub const R8: u16 = 5;
    pub const CY: u16 = 6;
    pub const DATE: u16 = 7;
    pub const BSTR: u16 = 8;
    pub const ERROR: u16 = 10;
    pub const BOOL: u16 = 11;
    pub const VARIANT: u16 = 12;
    pub const DECIMAL: u16 = 14;
    pub const I1: u16 = 16;
    pub const UI1: u16 = 17;
    pub const UI2: u16 = 18;
    pub const UI4: u16 = 19;
    pub const I8: u16 = 20;
    pub const UI8: u16 = 21;
    pub const INT: u16 = 22;
    pub const UINT: u16 = 23;
    pub const LPSTR: u16 = 30;
    pub const LPWSTR: u16 = 31;
    pub const FILETIME: u16 = 64;
    pub const BLOB: u16 = 65;
    pub const STREAM: u16 = 66;
    pub const STORAGE: u16 = 67;
    pub const STREAMED_OBJECT: u16 = 68;
    pub const STORED_OBJECT: u16 = 69;
    pub const BLOB_OBJECT: u16 = 70;
    pub const CF: u16 = 71;
    pub const CLSID: u16 = 72;
    pub const VERSIONED_STREAM: u16 = 73;
    pub const VECTOR: u16 = 0x1000;
    pub const ARRAY: u16 = 0x2000;
}

pub const PID_DICTIONARY: u32 = 0;
pub const PID_CODEPAGE: u32 = 1;
pub const PID_FIRST_USABLE: u32 = 2;
pub const PID_LOCALE: u32 = 0x8000_0000;
pub const PID_BEHAVIOR: u32 = 0x8000_0003;
/// The last of the read-only numbers, which begin with `PID_LOCALE`.
pub const PID_MAX_READONLY: u32 = 0xBFFF_FFFF;
/// No property's: a value for it is passed over (Learn, `WriteMultiple`).
pub const PID_ILLEGAL: u32 = 0xFFFF_FFFF;

/// Whether a property of the program's own may have the number.
pub fn is_usable(id: u32) -> bool {
    !matches!(id, PID_DICTIONARY | PID_CODEPAGE | PID_LOCALE..=PID_MAX_READONLY | PID_ILLEGAL)
}

/// `CP_WINUNICODE`: strings are UTF-16.
pub const CP_UNICODE: u16 = 1200;

/// The program's own code page conversions.
pub trait Text<A: Alloc> {
    /// `bytes` of code page `cp` in UTF-16.
    fn wide(&self, cp: u16, bytes: &[u8]) -> Result<Vec<u16, A>>;
    /// `units` in code page `cp`.
    fn bytes(&self, cp: u16, units: &[u16]) -> Result<Vec<u8, A>>;
    /// The process's own code page, which a `VT_LPSTR` in memory is in when
    /// the set's is UTF-16.
    fn ansi(&self) -> u16;
}

/// How many bytes a value of a fixed-size type has.
pub fn width(t: u16) -> Option<usize> {
    Some(match t {
        vt::I1 | vt::UI1 => 1,
        vt::I2 | vt::UI2 | vt::BOOL => 2,
        vt::I4 | vt::UI4 | vt::INT | vt::UINT | vt::R4 | vt::ERROR => 4,
        vt::I8 | vt::UI8 | vt::R8 | vt::CY | vt::DATE | vt::FILETIME => 8,
        vt::DECIMAL | vt::CLSID => 16,
        _ => return None,
    })
}

/// A property's value.
#[derive(Clone, Debug)]
pub enum Value<A: Alloc> {
    /// `VT_EMPTY` or `VT_NULL`.
    None(u16),
    /// A type of [`width`] bytes, as in memory.
    Fixed(u16, [u8; 16]),
    /// `VT_LPSTR`, without its NUL.
    Ansi(Vec<u8, A>),
    /// `VT_LPWSTR` or `VT_BSTR`, without the NUL.
    Wide(u16, Vec<u16, A>),
    /// `VT_BLOB` or `VT_BLOB_OBJECT`.
    Blob(u16, Vec<u8, A>),
    /// `VT_CF`: the format's tag, and its data.
    Clip(u32, Vec<u8, A>),
    /// A stream or storage beside the set, by name; a versioned stream has
    /// a GUID too.
    Element(u16, [u8; 16], Vec<u16, A>),
    /// `VT_VECTOR` of a type.
    Vector(u16, Vec<Value<A>, A>),
    /// `VT_ARRAY` of a type: each dimension's count and lower bound.
    Array(u16, Vec<(u32, i32), A>, Vec<Value<A>, A>),
}

// `PartialEq` is written out here and below: a derived one asks the allocator
// for it too.
impl<A: Alloc> PartialEq for Value<A> {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (Value::None(t), Value::None(u)) => t == u,
            (Value::Fixed(t, a), Value::Fixed(u, b)) => t == u && a == b,
            (Value::Ansi(a), Value::Ansi(b)) => a == b,
            (Value::Wide(t, a), Value::Wide(u, b)) => t == u && a == b,
            (Value::Blob(t, a), Value::Blob(u, b)) => t == u && a == b,
            (Value::Clip(t, a), Value::Clip(u, b)) => t == u && a == b,
            (Value::Element(t, g, a), Value::Element(u, h, b)) => t == u && g == h && a == b,
            (Value::Vector(t, a), Value::Vector(u, b)) => t == u && a == b,
            (Value::Array(t, d, a), Value::Array(u, e, b)) => t == u && d == e && a == b,
            _ => false,
        }
    }
}

impl<A: Alloc> Value<A> {
    pub fn vt(&self) -> u16 {
        match self {
            Value::None(t) | Value::Fixed(t, _) | Value::Wide(t, _) | Value::Blob(t, _) | Value::Element(t, ..) => *t,
            Value::Ansi(_) => vt::LPSTR,
            Value::Clip(..) => vt::CF,
            Value::Vector(t, _) => vt::VECTOR | t,
            Value::Array(t, ..) => vt::ARRAY | t,
        }
    }

    pub fn u32(t: u16, v: u32) -> Self {
        Value::Fixed(t, u128::from(v).to_le_bytes())
    }

    fn low(&self) -> Option<u32> {
        match self {
            Value::Fixed(_, b) => Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            _ => None,
        }
    }

    /// Whether the value needs version 1 of the format ([MS-OLEPS] 2.15).
    fn is_new(&self) -> bool {
        match self {
            Value::Array(..) => true,
            Value::Vector(vt::VARIANT, v) => v.iter().any(|v| v.is_new()),
            v => matches!(v.vt() & 0xFFF, vt::I1 | vt::INT | vt::UINT | vt::DECIMAL | vt::VERSIONED_STREAM),
        }
    }
}

/// `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)`: a type no property has.
pub const UNSUPPORTED: u32 = hr::from_win32(50);

/// `v` up to its first NUL.
fn cut<T: Default + PartialEq, A: Alloc>(mut v: Vec<T, A>) -> Vec<T, A> {
    if let Some(n) = v.iter().position(|c| *c == T::default()) {
        v.truncate(n);
    }
    v
}

/// `v` without the NUL at its end, if there is one: what a `VT_BSTR` has
/// inside is its own ([MS-OAUT] 2.2.23).
fn unterminated<T: Default + PartialEq, A: Alloc>(mut v: Vec<T, A>) -> Vec<T, A> {
    v.pop_if(|c| *c == T::default());
    v
}

/// How values are read and written: the allocator, the set's code page and
/// the program's.
#[derive(Debug)]
pub struct Codec<'a, A: Alloc, T> {
    pub a: &'a A,
    pub text: &'a T,
    pub codepage: u16,
}

type Names<A> = Vec<(u32, Vec<u16, A>), A>;

impl<A: Alloc, T: Text<A>> Codec<'_, A, T> {
    /// A string of the set in UTF-16 (`CodePageString`, [MS-OLEPS] 2.5), up
    /// to its first NUL, or `whole` but for the last one.
    fn read_wide(&self, r: &mut Reader, whole: bool) -> Result<Vec<u16, A>> {
        let n = r.count(1)?;
        let b = r.take(n)?;
        if self.codepage == CP_UNICODE {
            let w = units(self.a, b)?;
            return Ok(if whole { unterminated(w) } else { cut(w) });
        }
        let b = copied(self.a, b)?;
        self.text.wide(self.codepage, &if whole { unterminated(b) } else { cut(b) })
    }

    fn read_element(&self, r: &mut Reader, t: u16, aligned: bool) -> Result<Value<A>> {
        let v = match t {
            vt::EMPTY | vt::NULL => Value::None(t),
            vt::LPSTR if self.codepage == CP_UNICODE => {
                let w = self.read_wide(r, false)?;
                Value::Ansi(self.text.bytes(self.text.ansi(), &w)?)
            }
            vt::LPSTR => {
                let n = r.count(1)?;
                Value::Ansi(cut(copied(self.a, r.take(n)?)?))
            }
            vt::BSTR => Value::Wide(t, self.read_wide(r, true)?),
            vt::LPWSTR => {
                let n = r.count(2)?;
                Value::Wide(t, cut(units(self.a, r.take(2 * n)?)?))
            }
            vt::BLOB | vt::BLOB_OBJECT => {
                let n = r.count(1)?;
                Value::Blob(t, copied(self.a, r.take(n)?)?)
            }
            vt::CF => {
                // The size counts the tag.
                let n = r.count(1)?.checked_sub(4).ok_or(CORRUPT)?;
                let tag = r.u32()?;
                Value::Clip(tag, copied(self.a, r.take(n)?)?)
            }
            vt::STREAM | vt::STORAGE | vt::STREAMED_OBJECT | vt::STORED_OBJECT => {
                Value::Element(t, [0; 16], self.read_wide(r, false)?)
            }
            vt::VERSIONED_STREAM => {
                let guid = r.take(16)?.try_into().map_err(|_| CORRUPT)?;
                Value::Element(t, guid, self.read_wide(r, false)?)
            }
            _ => {
                let n = width(t).ok_or(UNSUPPORTED)?;
                let mut b = [0; 16];
                b[..n].copy_from_slice(r.take(n)?);
                Value::Fixed(t, b)
            }
        };
        if aligned {
            r.align();
        }
        Ok(v)
    }

    /// `n` elements of type `t`. Those of a fixed size are packed.
    fn read_elements(&self, r: &mut Reader, t: u16, n: usize, aligned: bool) -> Result<Vec<Value<A>, A>> {
        let mut v = Vec::new_in(self.a.clone());
        for _ in 0..n {
            let e = if t == vt::VARIANT {
                // A variant in a vector is a plain value.
                let t = r.u32()? as u16;
                if t & !0xFFF != 0 || t == vt::VARIANT {
                    return Err(UNSUPPORTED);
                }
                self.read_element(r, t, true)?
            } else {
                self.read_element(r, t, aligned && width(t).is_none())?
            };
            push(&mut v, e)?;
        }
        r.align();
        Ok(v)
    }

    /// A value of type `t` ([MS-OLEPS] 2.15).
    fn read_value(&self, r: &mut Reader, t: u16) -> Result<Value<A>> {
        let e = t & 0xFFF;
        let least = if e == vt::VARIANT { 4 } else { width(e).unwrap_or(4) };
        match t & !0xFFF {
            0 if e != vt::VARIANT => self.read_element(r, e, true),
            vt::VECTOR if e > vt::NULL => {
                let n = r.count(least)?;
                let start = r.at;
                // Strings in a code page are padded as Windows writes them
                // (run r1), but [MS-OSHARED]'s unaligned strings are not.
                let v = match self.read_elements(r, e, n, true) {
                    Err(_) if e == vt::LPSTR && self.codepage != CP_UNICODE => {
                        r.at = start;
                        self.read_elements(r, e, n, false)
                    }
                    v => v,
                }?;
                Ok(Value::Vector(e, v))
            }
            vt::ARRAY if e > vt::NULL => {
                if r.u32()? != u32::from(e) {
                    return Err(CORRUPT);
                }
                let dims = r.count(8)?;
                if !(1..=31).contains(&dims) {
                    return Err(CORRUPT);
                }
                let mut bounds = Vec::new_in(self.a.clone());
                let mut total = 1usize;
                for _ in 0..dims {
                    let (n, low) = (r.u32()?, r.u32()? as i32);
                    total = total.checked_mul(n as usize).ok_or(CORRUPT)?;
                    push(&mut bounds, (n, low))?;
                }
                if total > r.left() / least {
                    return Err(CORRUPT);
                }
                Ok(Value::Array(e, bounds, self.read_elements(r, e, total, true)?))
            }
            _ => Err(UNSUPPORTED),
        }
    }

    /// `SERIALIZEDPROPERTYVALUE` at the start of `b`: the value, and its
    /// size.
    pub fn read(&self, b: &[u8]) -> Result<(Value<A>, usize)> {
        let mut r = Reader { b, at: 0 };
        let t = r.u32()? as u16;
        let v = self.read_value(&mut r, t)?;
        Ok((v, r.at))
    }

    fn put(&self, out: &mut Vec<u8, A>, b: &[u8]) -> Result<()> {
        out.try_reserve(b.len()).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        out.extend_from_slice(b);
        Ok(())
    }

    fn append_u32(&self, out: &mut Vec<u8, A>, v: usize) -> Result<()> {
        let v = u32::try_from(v).map_err(|_| hr::STG_E_MEDIUMFULL)?;
        self.put(out, &v.to_le_bytes())
    }

    fn pad(&self, out: &mut Vec<u8, A>) -> Result<()> {
        let n = out.len().next_multiple_of(4) - out.len();
        self.put(out, &[0; 4][..n])
    }

    fn append_units(&self, out: &mut Vec<u8, A>, w: &[u16]) -> Result<()> {
        out.try_reserve(2 * w.len() + 2).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        out.extend(w.iter().flat_map(|c| c.to_le_bytes()));
        out.extend_from_slice(&[0, 0]);
        Ok(())
    }

    /// A string in the set's code page, with its NUL.
    fn put_wide(&self, out: &mut Vec<u8, A>, w: &[u16]) -> Result<()> {
        if self.codepage == CP_UNICODE {
            self.append_u32(out, 2 * w.len() + 2)?;
            return self.append_units(out, w);
        }
        let b = self.text.bytes(self.codepage, w)?;
        self.append_u32(out, b.len() + 1)?;
        self.put(out, &b)?;
        self.put(out, &[0])
    }

    fn put_element(&self, out: &mut Vec<u8, A>, v: &Value<A>, aligned: bool) -> Result<()> {
        match v {
            Value::None(_) => {}
            Value::Fixed(t, b) => self.put(out, &b[..width(*t).ok_or(UNSUPPORTED)?])?,
            Value::Ansi(b) if self.codepage == CP_UNICODE => {
                let w = self.text.wide(self.text.ansi(), b)?;
                self.put_wide(out, &w)?;
            }
            Value::Ansi(b) => {
                self.append_u32(out, b.len() + 1)?;
                self.put(out, b)?;
                self.put(out, &[0])?;
            }
            Value::Wide(vt::LPWSTR, w) => {
                self.append_u32(out, w.len() + 1)?;
                self.append_units(out, w)?;
            }
            Value::Wide(_, w) => self.put_wide(out, w)?,
            Value::Blob(_, b) => {
                self.append_u32(out, b.len())?;
                self.put(out, b)?;
            }
            Value::Clip(tag, b) => {
                self.append_u32(out, b.len() + 4)?;
                self.put(out, &tag.to_le_bytes())?;
                self.put(out, b)?;
            }
            Value::Element(t, guid, name) => {
                if *t == vt::VERSIONED_STREAM {
                    self.put(out, guid)?;
                }
                self.put_wide(out, name)?;
            }
            Value::Vector(..) | Value::Array(..) => return Err(UNSUPPORTED),
        }
        if aligned { self.pad(out) } else { Ok(()) }
    }

    /// Append `v` as a `SERIALIZEDPROPERTYVALUE`.
    pub fn write(&self, out: &mut Vec<u8, A>, v: &Value<A>) -> Result<()> {
        self.append_u32(out, usize::from(v.vt()))?;
        let (e, elements) = match v {
            Value::Vector(e, v) => {
                self.append_u32(out, v.len())?;
                (*e, v)
            }
            Value::Array(e, bounds, v) => {
                self.append_u32(out, usize::from(*e))?;
                self.append_u32(out, bounds.len())?;
                for (n, low) in bounds {
                    self.put(out, &n.to_le_bytes())?;
                    self.put(out, &low.to_le_bytes())?;
                }
                (*e, v)
            }
            v => return self.put_element(out, v, true),
        };
        let packed = width(e).is_some();
        for v in elements {
            if e == vt::VARIANT {
                self.append_u32(out, usize::from(v.vt()))?;
            }
            self.put_element(out, v, !packed)?;
        }
        self.pad(out)
    }

    /// The dictionary ([MS-OLEPS] 2.17) and its size: UTF-16 names are
    /// padded, others are not.
    fn read_dictionary(&self, b: &[u8]) -> Result<(Names<A>, usize)> {
        let mut r = Reader { b, at: 0 };
        let n = r.count(8)?;
        let mut names = Vec::new_in(self.a.clone());
        for _ in 0..n {
            let id = r.u32()?;
            let name = if self.codepage == CP_UNICODE {
                let n = r.count(2)?;
                let name = cut(units(self.a, r.take(2 * n)?)?);
                r.align();
                name
            } else {
                let n = r.count(1)?;
                self.text.wide(self.codepage, &cut(copied(self.a, r.take(n)?)?))?
            };
            push(&mut names, (id, name))?;
        }
        Ok((names, r.at))
    }

    fn write_dictionary(&self, out: &mut Vec<u8, A>, names: &[(u32, Vec<u16, A>)]) -> Result<()> {
        self.append_u32(out, names.len())?;
        for (id, name) in names {
            self.put(out, &id.to_le_bytes())?;
            if self.codepage == CP_UNICODE {
                self.append_u32(out, name.len() + 1)?;
                self.append_units(out, name)?;
                self.pad(out)?;
            } else {
                let b = self.text.bytes(self.codepage, name)?;
                self.append_u32(out, b.len() + 1)?;
                self.put(out, &b)?;
                self.put(out, &[0])?;
            }
        }
        self.pad(out)
    }
}

/// One property: its number and value.
#[derive(Clone, Debug)]
pub struct Property<A: Alloc> {
    pub id: u32,
    pub value: Value<A>,
}

impl<A: Alloc> PartialEq for Property<A> {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id && self.value == o.value
    }
}

/// Where the dictionary is among a set's properties. A set has them in the
/// order they were made, and the dictionary comes with the first name; the
/// user-defined properties begin with an empty one (run r1, D1403).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dictionary {
    /// Before the code page, also while there are no names.
    First,
    /// Before the property with this place in [`Section::properties`].
    At(usize),
}

/// One property set of a stream.
#[derive(Clone, Debug)]
pub struct Section<A: Alloc> {
    pub fmtid: [u8; 16],
    pub properties: Vec<Property<A>, A>,
    /// The dictionary.
    pub names: Vec<(u32, Vec<u16, A>), A>,
    pub dictionary: Dictionary,
    pub codepage: u16,
    pub locale: Option<u32>,
    /// `PID_BEHAVIOR`: 1 when names differ by case.
    pub behavior: u32,
}

impl<A: Alloc> PartialEq for Section<A> {
    fn eq(&self, o: &Self) -> bool {
        self.fmtid == o.fmtid
            && self.properties == o.properties
            && self.names == o.names
            && (self.codepage, self.locale, self.behavior) == (o.codepage, o.locale, o.behavior)
    }
}

impl<A: Alloc> Section<A> {
    pub fn new(a: &A, fmtid: [u8; 16], codepage: u16, locale: Option<u32>) -> Self {
        let (properties, names) = (Vec::new_in(a.clone()), Vec::new_in(a.clone()));
        Section { fmtid, properties, names, dictionary: Dictionary::At(0), codepage, locale, behavior: 0 }
    }

    pub fn get(&self, id: u32) -> Option<&Value<A>> {
        self.properties.iter().find(|p| p.id == id).map(|p| &p.value)
    }

    /// The property the dictionary gives this name.
    pub fn id_of(&self, name: &[u16]) -> Option<u32> {
        let same = |n: &[u16]| if self.behavior == 1 { n == name } else { same_text(n, name) };
        self.names.iter().find(|(_, n)| same(n)).map(|(id, _)| *id)
    }

    pub fn name_of(&self, id: u32) -> Option<&[u16]> {
        self.names.iter().find(|(i, _)| *i == id).map(|(_, n)| &n[..])
    }

    /// Set property `id`; `VT_EMPTY` is a value too.
    pub fn set(&mut self, id: u32, value: Value<A>) -> Result<()> {
        match self.properties.iter_mut().find(|p| p.id == id) {
            Some(p) => p.value = value,
            None => push(&mut self.properties, Property { id, value })?,
        }
        Ok(())
    }

    /// Remove property `id`, and give the value it had.
    pub fn remove(&mut self, id: u32) -> Option<Value<A>> {
        let i = self.properties.iter().position(|p| p.id == id)?;
        if let Dictionary::At(n) = &mut self.dictionary
            && *n > i
        {
            *n -= 1;
        }
        Some(self.properties.remove(i).value)
    }

    /// Give property `id` the name `name`; both lose what they had.
    pub fn set_name(&mut self, a: &A, id: u32, name: &[u16]) -> Result<()> {
        let name = copied(a, name)?;
        if self.names.is_empty() && self.dictionary != Dictionary::First {
            self.dictionary = Dictionary::At(self.properties.len());
        }
        if let Some(old) = self.id_of(&name) {
            self.names.retain(|(i, _)| *i != old);
        }
        self.names.retain(|(i, _)| *i != id);
        push(&mut self.names, (id, name))
    }

    /// The lowest number from `first` on that no property and no name has.
    pub fn free_id(&self, first: u32) -> Option<u32> {
        let mut id = first.max(PID_FIRST_USABLE);
        while is_usable(id) && (self.get(id).is_some() || self.name_of(id).is_some()) {
            id += 1;
        }
        is_usable(id).then_some(id)
    }

    /// Whether nothing but the special properties is there.
    pub fn is_empty(&self) -> bool {
        self.properties.is_empty() && self.names.is_empty()
    }

    fn parse<T: Text<A>>(a: &A, text: &T, fmtid: [u8; 16], b: &[u8]) -> Result<Self> {
        let mut r = Reader { b, at: 0 };
        let size = r.u32()? as usize;
        if size < 8 || size > b.len() {
            return Err(CORRUPT);
        }
        r.b = &b[..size];
        let n = r.count(8)?;
        let mut list: Vec<(u32, usize), A> = Vec::new_in(a.clone());
        for _ in 0..n {
            push(&mut list, (r.u32()?, r.u32()? as usize))?;
        }
        // In the order of their numbers, one that comes twice shows.
        let mut ids = Vec::new_in(a.clone());
        for p in &list {
            push(&mut ids, p.0)?;
        }
        ids.sort_unstable();
        if ids.windows(2).any(|p| p[0] == p[1]) {
            return Err(CORRUPT);
        }
        let at = |id: u32| list.iter().find(|p| p.0 == id).map(|p| p.1);
        // What the values may still have together. Nothing past it is read.
        let mut left = size;
        let from = |at: usize, left: usize| -> Result<&[u8]> {
            let b = r.b.get(at..).filter(|b| !b.is_empty()).ok_or(CORRUPT)?;
            Ok(&b[..b.len().min(left)])
        };
        // Without a code page property it is taken as 1252 (inferred).
        let mut s = Section::new(a, fmtid, 1252, None);
        if let Some(p) = at(PID_CODEPAGE) {
            let plain = Codec { a, text, codepage: 1252 };
            s.codepage = plain.read(from(p, left)?)?.0.low().ok_or(CORRUPT)? as u16;
        }
        let codec = Codec { a, text, codepage: s.codepage };
        if let Some(p) = at(PID_DICTIONARY) {
            let (names, n) = codec.read_dictionary(from(p, left)?)?;
            s.names = names;
            left = left.saturating_sub(n);
        }
        for &(id, p) in &list {
            if id == PID_DICTIONARY || id == PID_CODEPAGE {
                if id == PID_DICTIONARY {
                    s.dictionary = Dictionary::At(s.properties.len());
                    if list.iter().take_while(|p| p.0 != id).all(|p| p.0 != PID_CODEPAGE) {
                        s.dictionary = Dictionary::First;
                    }
                }
                continue;
            }
            let (value, n) = codec.read(from(p, left)?)?;
            left = left.saturating_sub(n);
            match id {
                PID_LOCALE => s.locale = value.low(),
                PID_BEHAVIOR => s.behavior = value.low().unwrap_or(0),
                _ => push(&mut s.properties, Property { id, value })?,
            }
        }
        Ok(s)
    }

    /// Append the section to `out`.
    fn write<T: Text<A>>(&self, a: &A, text: &T, out: &mut Vec<u8, A>) -> Result<()> {
        let c = Codec { a, text, codepage: self.codepage };
        let start = out.len();
        let names = !self.names.is_empty() || self.dictionary == Dictionary::First;
        let count = 1
            + usize::from(names)
            + usize::from(self.locale.is_some())
            + usize::from(self.behavior != 0)
            + self.properties.len();
        c.append_u32(out, 0)?;
        c.append_u32(out, count)?;
        let mut table = out.len();
        for _ in 0..count {
            c.put(out, &[0; 8])?;
        }
        let mut entry = |out: &mut Vec<u8, A>, id: u32| -> Result<()> {
            let at = u32::try_from(out.len() - start).map_err(|_| hr::STG_E_MEDIUMFULL)?;
            [id, at].write_to(&mut out[table..]);
            table += 8;
            Ok(())
        };
        if self.behavior != 0 {
            entry(out, PID_BEHAVIOR)?;
            c.write(out, &Value::u32(vt::UI4, self.behavior))?;
        }
        if self.dictionary == Dictionary::First {
            entry(out, PID_DICTIONARY)?;
            c.write_dictionary(out, &self.names)?;
        }
        entry(out, PID_CODEPAGE)?;
        c.write(out, &Value::u32(vt::I2, u32::from(self.codepage)))?;
        if let Some(v) = self.locale {
            entry(out, PID_LOCALE)?;
            c.write(out, &Value::u32(vt::UI4, v))?;
        }
        let place = match self.dictionary {
            Dictionary::At(n) if names => Some(n.min(self.properties.len())),
            _ => None,
        };
        for i in 0..=self.properties.len() {
            if place == Some(i) {
                entry(out, PID_DICTIONARY)?;
                c.write_dictionary(out, &self.names)?;
            }
            if let Some(p) = self.properties.get(i) {
                entry(out, p.id)?;
                c.write(out, &p.value)?;
            }
        }
        let size = u32::try_from(out.len() - start).map_err(|_| hr::STG_E_MEDIUMFULL)?;
        out[start..start + 4].copy_from_slice(&size.to_le_bytes());
        Ok(())
    }
}

/// A property set stream: one set, or two in the document summary's.
#[derive(Clone, Debug)]
pub struct Set<A: Alloc> {
    pub clsid: [u8; 16],
    pub os_version: u32,
    pub sections: Vec<Section<A>, A>,
}

impl<A: Alloc> PartialEq for Set<A> {
    fn eq(&self, o: &Self) -> bool {
        self.clsid == o.clsid && self.os_version == o.os_version && self.sections == o.sections
    }
}

impl<A: Alloc> Set<A> {
    pub fn new(a: &A, clsid: [u8; 16], os_version: u32) -> Self {
        Set { clsid, os_version, sections: Vec::new_in(a.clone()) }
    }

    pub fn parse<T: Text<A>>(a: &A, text: &T, b: &[u8]) -> Result<Self> {
        let mut r = Reader { b, at: 0 };
        let first = r.u32()?;
        if first as u16 != 0xFFFE || first >> 16 > 1 {
            return Err(CORRUPT);
        }
        let mut s = Set::new(a, [0; 16], r.u32()?);
        s.clsid.copy_from_slice(r.take(16)?);
        let n = r.u32()?;
        if !(1..=2).contains(&n) {
            return Err(CORRUPT);
        }
        for _ in 0..n {
            let mut fmtid = [0; 16];
            fmtid.copy_from_slice(r.take(16)?);
            let at = r.u32()? as usize;
            let section = Section::parse(a, text, fmtid, b.get(at..).ok_or(CORRUPT)?)?;
            push(&mut s.sections, section)?;
        }
        Ok(s)
    }

    /// The whole stream.
    pub fn write<T: Text<A>>(&self, a: &A, text: &T) -> Result<Vec<u8, A>> {
        let new = |s: &Section<A>| s.behavior != 0 || s.properties.iter().any(|p| p.value.is_new());
        let version = u32::from(self.sections.iter().any(new));
        let mut out = Vec::new_in(a.clone());
        let c = Codec { a, text, codepage: CP_UNICODE };
        c.put(&mut out, &(version << 16 | 0xFFFE).to_le_bytes())?;
        c.put(&mut out, &self.os_version.to_le_bytes())?;
        c.put(&mut out, &self.clsid)?;
        c.append_u32(&mut out, self.sections.len())?;
        let table = out.len();
        for s in &self.sections {
            c.put(&mut out, &s.fmtid)?;
            c.put(&mut out, &[0; 4])?;
        }
        for (i, s) in self.sections.iter().enumerate() {
            let at = table + 20 * i + 16;
            let from = u32::try_from(out.len()).map_err(|_| hr::STG_E_MEDIUMFULL)?;
            out[at..at + 4].copy_from_slice(&from.to_le_bytes());
            s.write(a, text, &mut out)?;
        }
        Ok(out)
    }

    pub fn section(&self, fmtid: &[u8; 16]) -> Option<usize> {
        self.sections.iter().position(|s| s.fmtid == *fmtid)
    }
}
