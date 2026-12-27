//! FH3 tables (D165): FuncInfo (40 bytes), UnwindMapEntry (8),
//! TryBlockMapEntry (20), HandlerType (20), IPtoStateMapEntry (8), as
//! `crate::abi`'s structs, each read whole once its bytes are checked to lie
//! in the image (D688 rule 12). Every `p…` field is an RVA of the function's
//! image.

use super::{Action, Error, Handler, Image, Kind, MAX_ENTRIES, Mem, Result, Tables, TryBlock, len, read_value};
use crate::abi::{self, HandlerType, IpToStateMapEntry, TryBlockMapEntry, TypeDescriptor, UnwindMapEntry};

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
        let at = image.at(rva, len::<abi::FuncInfo>())?;
        let raw: abi::FuncInfo = read_value(m, at)?;
        if raw.magic_number >> 29 != 0 {
            return Err(Error::Table("FH3 BBT bits"));
        }
        let magic = raw.magic_number & 0x1FFF_FFFF;
        if !(0x1993_0520..=0x1993_0522).contains(&magic) {
            return Err(Error::Table("FH3 magic"));
        }
        let (max_state, try_count, ip_count) = (raw.max_state, raw.n_try_blocks, raw.n_ip_map_entries);
        if !(0..MAX_ENTRIES as i32).contains(&max_state) || try_count > MAX_ENTRIES || ip_count > MAX_ENTRIES {
            return Err(Error::Table("FH3 count"));
        }
        let map = |r: u32, n: u64, size: u64| -> Result<u64> { if n == 0 { Ok(0) } else { image.at(r, n * size) } };
        let unwind_map = map(raw.p_unwind_map, max_state as u64, len::<UnwindMapEntry>())?;
        let try_map = map(raw.p_try_block_map, try_count as u64, len::<TryBlockMapEntry>())?;
        let ip_map = map(raw.p_ip_to_state_map, ip_count as u64, len::<IpToStateMapEntry>())?;
        let eh_flags = if magic >= 0x1993_0522 { raw.eh_flags } else { 0 };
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
            let entry: IpToStateMapEntry = read_value(m, self.ip_map + i * len::<IpToStateMapEntry>())?;
            let ip = entry.ip as u64;
            // Entries may share an address: clang writes one for each empty
            // range of a function built with `-fasync-exceptions`, and the
            // last one counts (D1329).
            if last.is_some_and(|l| ip < l) {
                return Err(Error::Table("FH3 IP map not ascending"));
            }
            last = Some(ip);
            if ip > rva {
                break;
            }
            state = entry.state;
        }
        self.check_state(state)?;
        Ok(state)
    }

    fn unwind_entry<M: Mem + ?Sized>(&self, m: &M, state: i32) -> Result<(i32, Action)> {
        if !(0..self.max_state).contains(&state) {
            return Err(Error::Table("FH3 unwind state out of range"));
        }
        let entry: UnwindMapEntry = read_value(m, self.unwind_map + state as u64 * len::<UnwindMapEntry>())?;
        let to = entry.to_state;
        if !(-1..state).contains(&to) {
            return Err(Error::Table("FH3 toState"));
        }
        let action = match entry.action {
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
        let entry: TryBlockMapEntry = read_value(m, self.try_map + i as u64 * len::<TryBlockMapEntry>())?;
        let (low, high, catch_high) = (entry.try_low, entry.try_high, entry.catch_high);
        let handlers = entry.n_catches;
        if !(0 <= low && low <= high && high < catch_high && catch_high < self.max_state) || handlers > MAX_ENTRIES {
            return Err(Error::Table("FH3 try block states"));
        }
        let map = if handlers == 0 {
            0
        } else {
            self.image.at(entry.p_handler_array, handlers as u64 * len::<HandlerType>())?
        };
        Ok(TryBlock { low, high, catch_high, handlers, map })
    }

    fn handler<M: Mem + ?Sized>(&self, m: &M, t: &TryBlock, j: u32) -> Result<Handler> {
        if j >= t.handlers {
            return Err(Error::Table("FH3 handler index"));
        }
        let h: HandlerType = read_value(m, t.map + j as u64 * len::<HandlerType>())?;
        let (adjectives, p_type, disp, disp_frame) = (h.adjectives, h.p_type, h.disp_catch_obj, h.disp_frame);
        let funclet = self.image.code(m, h.address_of_handler)?;
        let type_descriptor = if p_type == 0 { 0 } else { self.image.at(p_type, len::<TypeDescriptor>())? };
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
