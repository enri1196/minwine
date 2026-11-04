//! FH3 tables (D165): FuncInfo (40 bytes), UnwindMapEntry (8),
//! TryBlockMapEntry (20), HandlerType (20), IPtoStateMapEntry (8). Every
//! `p…` field is an RVA of the function's image.

use super::{Action, Error, Handler, Image, Kind, MAX_ENTRIES, Mem, Result, Tables, TryBlock, read_i32, read_u32};

/// EHFlags bits.
pub const EH_FLAG_EHS: u32 = 1;
pub const EH_FLAG_NOEXCEPT: u32 = 4;

/// A decoded FuncInfo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FuncInfo {
    pub image: Image,
    pub magic: u32,
    pub max_state: i32,
    unwind_map: u64,
    try_count: u32,
    try_map: u64,
    ip_count: u32,
    ip_map: u64,
    pub eh_flags: u32,
}

impl FuncInfo {
    /// The FuncInfo at `rva` of `image`.
    pub fn read<M: Mem + ?Sized>(m: &M, image: Image, rva: u32) -> Result<FuncInfo> {
        let at = image.at(rva, 40)?;
        let raw = read_u32(m, at)?;
        if raw >> 29 != 0 {
            return Err(Error::Table("FH3 BBT bits"));
        }
        let magic = raw & 0x1FFF_FFFF;
        if !(0x1993_0520..=0x1993_0522).contains(&magic) {
            return Err(Error::Table("FH3 magic"));
        }
        let max_state = read_i32(m, at + 4)?;
        let try_count = read_u32(m, at + 12)?;
        let ip_count = read_u32(m, at + 20)?;
        if !(0..MAX_ENTRIES as i32).contains(&max_state) || try_count > MAX_ENTRIES || ip_count > MAX_ENTRIES {
            return Err(Error::Table("FH3 count"));
        }
        let map = |off: u64, n: u64, size: u64| -> Result<u64> {
            let r = read_u32(m, at + off)?;
            if n == 0 { Ok(0) } else { image.at(r, n * size) }
        };
        let unwind_map = map(8, max_state as u64, 8)?;
        let try_map = map(16, try_count as u64, 20)?;
        let ip_map = map(24, ip_count as u64, 8)?;
        let eh_flags = if magic >= 0x1993_0522 { read_u32(m, at + 36)? } else { 0 };
        Ok(FuncInfo { image, magic, max_state, unwind_map, try_count, try_map, ip_count, ip_map, eh_flags })
    }

    fn check_state(&self, s: i32) -> Result<()> {
        if (-1..self.max_state).contains(&s) { Ok(()) } else { Err(Error::Table("FH3 state out of range")) }
    }
}

impl Tables for FuncInfo {
    fn ehs(&self) -> bool {
        self.eh_flags & EH_FLAG_EHS != 0
    }

    fn noexcept(&self) -> bool {
        self.eh_flags & EH_FLAG_NOEXCEPT != 0
    }

    fn state_from_ip<M: Mem + ?Sized>(&self, m: &M, pc: u64) -> Result<i32> {
        let rva = pc.wrapping_sub(self.image.base);
        let mut state = -1;
        let mut last = None;
        for i in 0..self.ip_count as u64 {
            let ip = read_u32(m, self.ip_map + 8 * i)? as u64;
            if last.is_some_and(|l| ip <= l) {
                return Err(Error::Table("FH3 IP map not ascending"));
            }
            last = Some(ip);
            if ip > rva {
                break;
            }
            state = read_i32(m, self.ip_map + 8 * i + 4)?;
        }
        self.check_state(state)?;
        Ok(state)
    }

    fn unwind_entry<M: Mem + ?Sized>(&self, m: &M, state: i32) -> Result<(i32, Action)> {
        if !(0..self.max_state).contains(&state) {
            return Err(Error::Table("FH3 unwind state out of range"));
        }
        let at = self.unwind_map + 8 * state as u64;
        let to = read_i32(m, at)?;
        if !(-1..state).contains(&to) {
            return Err(Error::Table("FH3 toState"));
        }
        let action = match read_u32(m, at + 4)? {
            0 => Action::None,
            r => Action::Funclet(self.image.code(m, r)?),
        };
        Ok((to, action))
    }

    fn try_count(&self) -> u32 {
        self.try_count
    }

    fn try_block<M: Mem + ?Sized>(&self, m: &M, i: u32) -> Result<TryBlock> {
        if i >= self.try_count {
            return Err(Error::Table("FH3 try index"));
        }
        let at = self.try_map + 20 * i as u64;
        let (low, high, catch_high) = (read_i32(m, at)?, read_i32(m, at + 4)?, read_i32(m, at + 8)?);
        let handlers = read_u32(m, at + 12)?;
        if !(0 <= low && low <= high && high < catch_high && catch_high < self.max_state) || handlers > MAX_ENTRIES {
            return Err(Error::Table("FH3 try block states"));
        }
        let map = if handlers == 0 { 0 } else { self.image.at(read_u32(m, at + 16)?, 20 * handlers as u64)? };
        Ok(TryBlock { low, high, catch_high, handlers, map })
    }

    fn handler<M: Mem + ?Sized>(&self, m: &M, t: &TryBlock, j: u32) -> Result<Handler> {
        if j >= t.handlers {
            return Err(Error::Table("FH3 handler index"));
        }
        let at = t.map + 20 * j as u64;
        let adjectives = read_u32(m, at)?;
        let p_type = read_u32(m, at + 4)?;
        let disp = read_i32(m, at + 8)?;
        let funclet = self.image.code(m, read_u32(m, at + 12)?)?;
        let disp_frame = read_u32(m, at + 16)?;
        let type_descriptor = if p_type == 0 { 0 } else { self.image.at(p_type, 16)? };
        let catch_object = if disp != 0 && type_descriptor != 0 { Some(disp) } else { None };
        Ok(Handler { adjectives, type_descriptor, catch_object, funclet, disp_frame, continuation: None })
    }

    fn classify<M: Mem + ?Sized>(&self, m: &M, start: u64) -> Result<Kind> {
        for i in 0..self.try_count {
            let t = self.try_block(m, i)?;
            for j in 0..t.handlers {
                let h = self.handler(m, &t, j)?;
                if h.funclet == start {
                    return Ok(Kind::Catch { try_block: t, disp_frame: h.disp_frame });
                }
            }
        }
        for s in 0..self.max_state {
            if let (_, Action::Funclet(a)) = self.unwind_entry(m, s)?
                && a == start
            {
                return Ok(Kind::Cleanup);
            }
        }
        Ok(Kind::Parent)
    }
}
