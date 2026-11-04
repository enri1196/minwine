//! FH4 tables (D165): a FuncInfo4 whose maps use compressed integers.
//! States are unwind-map entry indices; an entry's back distance counts
//! from its own first byte to the first byte of the entry it unwinds to,
//! and landing on the map's count means -1. The forms no authentic binary
//! showed (isSeparated, BBT, RVA continuations, two continuations, the
//! reserved bits) are errors, which the DLL turns into a fast fail.

use super::{Action, Error, Handler, Image, Kind, MAX_ENTRIES, Mem, Result, Tables, TryBlock, read_u8, read_u32};

/// FuncInfo4 header bits.
pub mod header {
    pub const IS_CATCH: u8 = 0x01;
    pub const IS_SEPARATED: u8 = 0x02;
    pub const BBT: u8 = 0x04;
    pub const UNWIND_MAP: u8 = 0x08;
    pub const TRY_BLOCK_MAP: u8 = 0x10;
    pub const EHS: u8 = 0x20;
    pub const NOEXCEPT: u8 = 0x40;
    pub const RESERVED: u8 = 0x80;
}

/// A sequential reader of compressed integers and 32-bit RVAs.
pub struct Reader<'a, M: Mem + ?Sized> {
    m: &'a M,
    image: Image,
    pub at: u64,
}

impl<M: Mem + ?Sized> core::fmt::Debug for Reader<'_, M> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Reader").field("image", &self.image).field("at", &self.at).finish()
    }
}

impl<'a, M: Mem + ?Sized> Reader<'a, M> {
    pub fn new(m: &'a M, image: Image, at: u64) -> Self {
        Reader { m, image, at }
    }

    fn byte(&mut self) -> Result<u8> {
        self.check(1)?;
        let b = read_u8(self.m, self.at)?;
        self.at += 1;
        Ok(b)
    }

    fn check(&self, n: u64) -> Result<()> {
        let end = self.at.checked_add(n).ok_or(Error::Table("FH4 read overflow"))?;
        if self.at < self.image.base || end > self.image.base + self.image.size {
            return Err(Error::Table("FH4 read outside the image"));
        }
        Ok(())
    }

    /// A compressed unsigned integer: the first byte's low bits give the
    /// length (`xxxxxxx0` 1 byte, `xxxxxx01` 2, `xxxxx011` 3, `xxxx0111` 4,
    /// `00001111` then a 4-byte value); the value is those bytes read
    /// little-endian, shifted right by the length.
    pub fn compressed(&mut self) -> Result<u32> {
        self.check(1)?;
        let b0 = read_u8(self.m, self.at)?;
        let n = match b0 {
            b if b & 1 == 0 => 1,
            b if b & 3 == 1 => 2,
            b if b & 7 == 3 => 3,
            b if b & 15 == 7 => 4,
            // xxxx1111: the upper bits are not part of the value, as
            // `tools/cxxeh/inspect.py` reads them.
            _ => {
                self.at += 1;
                return self.u32();
            }
        };
        self.check(n)?;
        let mut v = 0u32;
        for i in 0..n {
            v |= (read_u8(self.m, self.at + i)? as u32) << (8 * i);
        }
        self.at += n;
        Ok(v >> n)
    }

    pub fn u32(&mut self) -> Result<u32> {
        self.check(4)?;
        let v = read_u32(self.m, self.at)?;
        self.at += 4;
        Ok(v)
    }

    fn count(&mut self) -> Result<u32> {
        let n = self.compressed()?;
        if n > MAX_ENTRIES { Err(Error::Table("FH4 count")) } else { Ok(n) }
    }
}

/// A decoded FuncInfo4 header, for the function part starting at `start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FuncInfo4 {
    pub image: Image,
    pub header: u8,
    /// The function part's first byte: the base of the IP map and of the
    /// continuations.
    pub start: u64,
    unwind_map: u64,
    try_map: u64,
    ip_map: u64,
    pub disp_frame: u32,
    states: u32,
    tries: u32,
}

impl FuncInfo4 {
    /// The FuncInfo4 at `rva` of `image`, for the part starting at `start`.
    pub fn read<M: Mem + ?Sized>(m: &M, image: Image, rva: u32, start: u64) -> Result<FuncInfo4> {
        let mut r = Reader::new(m, image, image.at(rva, 1)?);
        let header = r.byte()?;
        if header & header::RESERVED != 0 {
            return Err(Error::Table("FH4 reserved header bit"));
        }
        if header & header::IS_SEPARATED != 0 {
            return Err(Error::Table("FH4 isSeparated is unsupported (D165)"));
        }
        if header & header::BBT != 0 {
            return Err(Error::Table("FH4 BBT is unsupported (D165)"));
        }
        let rva_of = |r: &mut Reader<'_, M>| -> Result<u64> { image.at(r.u32()?, 1) };
        let unwind_map = if header & header::UNWIND_MAP != 0 { rva_of(&mut r)? } else { 0 };
        let try_map = if header & header::TRY_BLOCK_MAP != 0 { rva_of(&mut r)? } else { 0 };
        let ip_map = rva_of(&mut r)?;
        let disp_frame = if header & header::IS_CATCH != 0 { r.compressed()? } else { 0 };
        let states = if unwind_map == 0 { 0 } else { Reader::new(m, image, unwind_map).count()? };
        let tries = if try_map == 0 { 0 } else { Reader::new(m, image, try_map).count()? };
        Ok(FuncInfo4 { image, header, start, unwind_map, try_map, ip_map, disp_frame, states, tries })
    }

    pub fn is_catch(&self) -> bool {
        self.header & header::IS_CATCH != 0
    }

    /// Entry `index` of the unwind map: (its first byte, back distance,
    /// action).
    fn unwind_raw<M: Mem + ?Sized>(&self, m: &M, index: u32) -> Result<(u64, u32, Action)> {
        let mut r = Reader::new(m, self.image, self.unwind_map);
        r.count()?;
        for i in 0..=index {
            let first = r.at;
            let word = r.compressed()?;
            let (kind, back) = (word & 3, word >> 2);
            let action = match kind {
                0 => Action::None,
                1 | 2 => {
                    let f = self.image.code(m, r.u32()?)?;
                    let off = r.compressed()?;
                    let off = i32::try_from(off).map_err(|_| Error::Table("FH4 object offset"))?;
                    if kind == 1 { Action::DtorObject(f, off) } else { Action::DtorPointer(f, off) }
                }
                _ => Action::Funclet(self.image.code(m, r.u32()?)?),
            };
            if i == index {
                return Ok((first, back, action));
            }
        }
        Err(Error::Table("FH4 unwind index"))
    }

    fn check_state(&self, s: i64) -> Result<i32> {
        if (-1..self.states as i64).contains(&s) { Ok(s as i32) } else { Err(Error::Table("FH4 state out of range")) }
    }
}

impl Tables for FuncInfo4 {
    fn ehs(&self) -> bool {
        self.header & header::EHS != 0
    }

    fn noexcept(&self) -> bool {
        self.header & header::NOEXCEPT != 0
    }

    fn state_from_ip<M: Mem + ?Sized>(&self, m: &M, pc: u64) -> Result<i32> {
        let mut r = Reader::new(m, self.image, self.ip_map);
        let n = r.count()?;
        let mut ip = self.start;
        let mut state = -1i64;
        for _ in 0..n {
            ip = ip.checked_add(r.compressed()? as u64).ok_or(Error::Table("FH4 IP overflow"))?;
            let s = r.compressed()? as i64 - 1;
            if ip > pc {
                break;
            }
            state = s;
        }
        self.check_state(state)
    }

    fn unwind_entry<M: Mem + ?Sized>(&self, m: &M, state: i32) -> Result<(i32, Action)> {
        if state < 0 || state as u32 >= self.states {
            return Err(Error::Table("FH4 unwind state out of range"));
        }
        let (first, back, action) = self.unwind_raw(m, state as u32)?;
        if back == 0 {
            return Err(Error::Table("FH4 back distance 0"));
        }
        let target = first.checked_sub(back as u64).ok_or(Error::Table("FH4 back distance"))?;
        if target == self.unwind_map {
            return Ok((-1, action));
        }
        for i in 0..state as u32 {
            if self.unwind_raw(m, i)?.0 == target {
                return Ok((i as i32, action));
            }
        }
        Err(Error::Table("FH4 back distance hits no earlier entry"))
    }

    fn try_count(&self) -> u32 {
        self.tries
    }

    fn try_block<M: Mem + ?Sized>(&self, m: &M, i: u32) -> Result<TryBlock> {
        if i >= self.tries {
            return Err(Error::Table("FH4 try index"));
        }
        let mut r = Reader::new(m, self.image, self.try_map);
        r.count()?;
        for k in 0..=i {
            let (low, high, catch_high) = (r.compressed()?, r.compressed()?, r.compressed()?);
            let p = r.u32()?;
            if k == i {
                if !(low <= high && high < catch_high && catch_high < self.states) {
                    return Err(Error::Table("FH4 try block states"));
                }
                let map = self.image.at(p, 1)?;
                let handlers = Reader::new(m, self.image, map).count()?;
                return Ok(TryBlock {
                    low: low as i32,
                    high: high as i32,
                    catch_high: catch_high as i32,
                    handlers,
                    map,
                });
            }
        }
        Err(Error::Table("FH4 try index"))
    }

    fn handler<M: Mem + ?Sized>(&self, m: &M, t: &TryBlock, j: u32) -> Result<Handler> {
        if j >= t.handlers {
            return Err(Error::Table("FH4 handler index"));
        }
        let mut r = Reader::new(m, self.image, t.map);
        r.count()?;
        for k in 0..=j {
            let flags = r.byte()?;
            if flags & 0xC0 != 0 {
                return Err(Error::Table("FH4 reserved handler flags"));
            }
            if flags & 0x08 != 0 {
                return Err(Error::Table("FH4 RVA continuations are unsupported (D165)"));
            }
            let adjectives = if flags & 0x01 != 0 { r.compressed()? } else { 0 };
            let p_type = if flags & 0x02 != 0 { r.u32()? } else { 0 };
            let disp = if flags & 0x04 != 0 { Some(r.compressed()?) } else { None };
            let funclet = self.image.code(m, r.u32()?)?;
            let continuation = match (flags >> 4) & 3 {
                0 => None,
                1 => Some(self.start.checked_add(r.compressed()? as u64).ok_or(Error::Table("FH4 continuation"))?),
                _ => return Err(Error::Table("FH4 two continuations are unsupported (D165)")),
            };
            if k == j {
                let type_descriptor = if p_type == 0 { 0 } else { self.image.at(p_type, 16)? };
                let catch_object = match disp {
                    Some(d) => Some(i32::try_from(d).map_err(|_| Error::Table("FH4 catch object offset"))?),
                    None => None,
                };
                if let Some(c) = continuation
                    && !self.image.is_code(m, c)?
                {
                    return Err(Error::Table("FH4 continuation outside an executable section"));
                }
                return Ok(Handler { adjectives, type_descriptor, catch_object, funclet, disp_frame: 0, continuation });
            }
        }
        Err(Error::Table("FH4 handler index"))
    }

    fn classify<M: Mem + ?Sized>(&self, _m: &M, _start: u64) -> Result<Kind> {
        Ok(if self.is_catch() { Kind::OwnCatch { disp_frame: self.disp_frame } } else { Kind::Parent })
    }
}
