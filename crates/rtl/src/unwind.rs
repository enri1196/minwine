//! x64 unwind data: the unwind-code interpreter behind `RtlVirtualUnwind`,
//! the `.pdata` search behind `RtlLookupFunctionEntry`, and the reader of
//! ntdll's `KiUserInvertedFunctionTable` (M7, D77).
//!
//! Unwind data is guest-controlled, so every read goes through the
//! fallible [`Memory`] trait and every malformed input is an [`Error`],
//! never a panic or an endless loop:
//!
//! - codes that overrun their count, unknown opcodes and versions, a
//!   `UWOP_PUSH_MACHFRAME` that is not the last code, a frame register
//!   used without one;
//! - chained unwind information more than [`MAX_CHAIN`] deep;
//! - reads that fail.
//!
//! The frame checks (stack limits, alignment, progress, [`MAX_FRAMES`])
//! are the dispatcher's, in [`crate::except`].

use core::mem::{offset_of, size_of};
use core::sync::atomic::{Ordering, fence};

use nt_types::abi::{InvertedFunctionTable, MachineFrame, Plain, UnwindInfoHeader};

/// Guest memory as the unwinder sees it: reads and writes that may fail.
pub trait Memory {
    /// Fill `buf` from `addr`; false if any byte is unreadable.
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool;
    /// Write `buf` at `addr`; false if any byte is unwritable.
    fn write(&mut self, addr: u64, buf: &[u8]) -> bool;
    /// A `u32` another thread writes (the inverted table's epoch): a load
    /// with acquire ordering.
    fn load_acquire_u32(&self, addr: u64) -> Result<u32, Error> {
        let v = read_u32(self, addr);
        fence(Ordering::Acquire);
        v
    }
}

/// Why unwinding stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A read or write at this address failed.
    Fault(u64),
    /// `UNWIND_INFO` version other than 1 or 2.
    Version(u8),
    /// An unknown or misused unwind opcode.
    Opcode(u8),
    /// A code's slots run past `CountOfCodes`.
    Overrun,
    /// Chained unwind information deeper than [`MAX_CHAIN`].
    ChainTooDeep,
    /// A frame outside the stack limits or misaligned.
    BadFrame(u64),
    /// RSP did not grow from one frame to the next.
    NoProgress,
    /// More than [`MAX_FRAMES`] frames.
    TooManyFrames,
    /// A scope table with more than [`crate::except::MAX_SCOPES`] records.
    TooManyScopes,
}

/// Deepest chain of `UNW_FLAG_CHAININFO` entries followed.
pub const MAX_CHAIN: usize = 32;
/// Most frames one dispatch or unwind walks.
pub const MAX_FRAMES: usize = 4096;
/// Pops an epilog may have (there are 16 registers).
const MAX_EPILOG_POPS: usize = 16;

pub fn read_u8<M: Memory + ?Sized>(m: &M, addr: u64) -> Result<u8, Error> {
    let mut b = [0u8; 1];
    if m.read(addr, &mut b) { Ok(b[0]) } else { Err(Error::Fault(addr)) }
}

pub fn read_u16<M: Memory + ?Sized>(m: &M, addr: u64) -> Result<u16, Error> {
    let mut b = [0u8; 2];
    if m.read(addr, &mut b) { Ok(u16::from_le_bytes(b)) } else { Err(Error::Fault(addr)) }
}

pub fn read_u32<M: Memory + ?Sized>(m: &M, addr: u64) -> Result<u32, Error> {
    let mut b = [0u8; 4];
    if m.read(addr, &mut b) { Ok(u32::from_le_bytes(b)) } else { Err(Error::Fault(addr)) }
}

pub fn read_u64<M: Memory + ?Sized>(m: &M, addr: u64) -> Result<u64, Error> {
    let mut b = [0u8; 8];
    if m.read(addr, &mut b) { Ok(u64::from_le_bytes(b)) } else { Err(Error::Fault(addr)) }
}

pub fn read_u128<M: Memory + ?Sized>(m: &M, addr: u64) -> Result<u128, Error> {
    let mut b = [0u8; 16];
    if m.read(addr, &mut b) { Ok(u128::from_le_bytes(b)) } else { Err(Error::Fault(addr)) }
}

/// Read a value with a fixed layout (at most 32 bytes) from memory.
pub fn read_value<T: Plain, M: Memory + ?Sized>(m: &M, addr: u64) -> Result<T, Error> {
    const { assert!(T::SIZE <= 32) };
    let mut b = [0u8; 32];
    let b = &mut b[..T::SIZE];
    if !m.read(addr, b) {
        return Err(Error::Fault(addr));
    }
    T::read_from(b).ok_or(Error::Fault(addr))
}

pub fn write_u32<M: Memory + ?Sized>(m: &mut M, addr: u64, v: u32) -> Result<(), Error> {
    if m.write(addr, &v.to_le_bytes()) { Ok(()) } else { Err(Error::Fault(addr)) }
}

// ------------------------------------------------------------ CONTEXT

/// An x64 `CONTEXT` ([`nt_types::abi::Context`]): a plain value the
/// unwinder changes; its address is a valid `PCONTEXT` (ntdll passes it to
/// handlers).
pub use nt_types::abi::Context;

pub const RAX: usize = 0;
pub const RDX: usize = 2;
pub const RSP: usize = 4;

/// Read a `CONTEXT` from memory.
pub fn read_context<M: Memory + ?Sized>(m: &M, addr: u64, out: &mut Context) -> Result<(), Error> {
    let mut b = [0u8; size_of::<Context>()];
    if !m.read(addr, &mut b) {
        return Err(Error::Fault(addr));
    }
    *out = Context::read_from(&b).ok_or(Error::Fault(addr))?;
    Ok(())
}

// ------------------------------------------------------------ function tables

/// `RUNTIME_FUNCTION`: RVAs of the function's start, end and unwind data
/// ([`nt_types::abi::RuntimeFunction`]), read with [`read_value`].
pub use nt_types::abi::RuntimeFunction;

/// A `RUNTIME_FUNCTION`'s size: the stride of a function table.
const ENTRY: u64 = size_of::<RuntimeFunction>() as u64;

/// Search a sorted function table of `count` entries at `table` for the
/// entry covering `pc`: the entry's address and value. An entry whose
/// `UnwindData` has bit 0 set points at the real entry (one level).
pub fn search_table<M: Memory + ?Sized>(
    m: &M,
    table: u64,
    count: u32,
    image_base: u64,
    pc: u64,
) -> Result<Option<(u64, RuntimeFunction)>, Error> {
    let Some(rva) = pc.checked_sub(image_base).filter(|r| *r <= u32::MAX as u64) else { return Ok(None) };
    let rva = rva as u32;
    let (mut lo, mut hi) = (0u64, count as u64);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let at = table + mid * ENTRY;
        let f: RuntimeFunction = read_value(m, at)?;
        if rva < f.begin_address {
            hi = mid;
        } else if rva >= f.end_address {
            lo = mid + 1;
        } else {
            return indirect(m, image_base, at, f).map(Some);
        }
    }
    Ok(None)
}

/// Linear search of an unsorted table (`RtlAddFunctionTable` does not
/// require sorting).
pub fn scan_table<M: Memory + ?Sized>(
    m: &M,
    table: u64,
    count: u32,
    image_base: u64,
    pc: u64,
) -> Result<Option<(u64, RuntimeFunction)>, Error> {
    let Some(rva) = pc.checked_sub(image_base).filter(|r| *r <= u32::MAX as u64) else { return Ok(None) };
    for i in 0..count as u64 {
        let at = table + i * ENTRY;
        let f: RuntimeFunction = read_value(m, at)?;
        if (f.begin_address as u64..f.end_address as u64).contains(&rva) {
            return indirect(m, image_base, at, f).map(Some);
        }
    }
    Ok(None)
}

fn indirect<M: Memory + ?Sized>(
    m: &M,
    image_base: u64,
    at: u64,
    f: RuntimeFunction,
) -> Result<(u64, RuntimeFunction), Error> {
    if f.unwind_data & 1 == 0 {
        return Ok((at, f));
    }
    let real = image_base + (f.unwind_data & !1) as u64;
    Ok((real, read_value(m, real)?))
}

/// One image in `KiUserInvertedFunctionTable`.
pub use nt_types::abi::InvertedFunctionTableEntry;

/// How often a reader retries a table that changed under it.
const EPOCH_RETRIES: usize = 1000;

/// The image covering `pc` in the inverted function table at `table`
/// (D77). The runtime keeps the epoch odd while it writes; a reader that
/// sees it odd, or changed by the end of its search, retries. A table that
/// stays busy reads as a miss.
pub fn lookup_image<M: Memory + ?Sized>(
    m: &M,
    table: u64,
    pc: u64,
) -> Result<Option<InvertedFunctionTableEntry>, Error> {
    let epoch_at = table + offset_of!(InvertedFunctionTable, epoch) as u64;
    for _ in 0..EPOCH_RETRIES {
        let epoch = m.load_acquire_u32(epoch_at)?;
        if epoch & 1 != 0 {
            core::hint::spin_loop();
            continue;
        }
        let found = search_images(m, table, pc);
        fence(Ordering::Acquire);
        if m.load_acquire_u32(epoch_at)? == epoch {
            return found;
        }
    }
    Ok(None)
}

fn search_images<M: Memory + ?Sized>(m: &M, table: u64, pc: u64) -> Result<Option<InvertedFunctionTableEntry>, Error> {
    let current_size = read_u32(m, table + offset_of!(InvertedFunctionTable, current_size) as u64)?;
    let count = (current_size as usize).min(InvertedFunctionTable::MAX_ENTRIES) as u64;
    let entries = table + offset_of!(InvertedFunctionTable, table_entry) as u64;
    let entry = |i: u64| {
        read_value::<InvertedFunctionTableEntry, M>(m, entries + i * size_of::<InvertedFunctionTableEntry>() as u64)
    };
    let (mut lo, mut hi) = (0u64, count);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let e = entry(mid)?;
        if pc < e.image_base {
            hi = mid;
        } else if e.contains(pc) {
            return Ok(Some(e));
        } else {
            lo = mid + 1;
        }
    }
    Ok(None)
}

// ------------------------------------------------------------ virtual unwind

pub const UNW_FLAG_NHANDLER: u32 = 0;
pub const UNW_FLAG_EHANDLER: u32 = 1;
pub const UNW_FLAG_UHANDLER: u32 = 2;
pub const UNW_FLAG_CHAININFO: u32 = 4;

const UWOP_PUSH_NONVOL: u8 = 0;
const UWOP_ALLOC_LARGE: u8 = 1;
const UWOP_ALLOC_SMALL: u8 = 2;
const UWOP_SET_FPREG: u8 = 3;
const UWOP_SAVE_NONVOL: u8 = 4;
const UWOP_SAVE_NONVOL_FAR: u8 = 5;
const UWOP_EPILOG: u8 = 6;
const UWOP_SAVE_XMM128: u8 = 8;
const UWOP_SAVE_XMM128_FAR: u8 = 9;
const UWOP_PUSH_MACHFRAME: u8 = 10;

/// `KNONVOLATILE_CONTEXT_POINTERS`: where each register was found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pointers {
    pub xmm: [u64; 16],
    pub int: [u64; 16],
}

/// What [`virtual_unwind`] found besides the caller's context.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unwound {
    /// The language handler of the requested type, if the function has
    /// one and the PC is past its prologue.
    pub handler: Option<u64>,
    /// The handler's data (follows its RVA in the unwind information).
    pub handler_data: u64,
    /// The function's establisher frame.
    pub establisher: u64,
    /// A `UWOP_PUSH_MACHFRAME` was unwound (RIP and RSP came from it).
    pub machine_frame: bool,
}

/// The registers the unwinder changes, apart from the rest of the context.
struct Regs {
    int: [u64; 16],
    /// Those that `xmm_found` has a bit for.
    xmm: [u128; 16],
    xmm_found: u16,
    rip: u64,
}

impl Regs {
    fn of(c: &Context) -> Regs {
        Regs { int: core::array::from_fn(|n| c.reg(n)), xmm: [0; 16], xmm_found: 0, rip: c.rip }
    }

    fn store(&self, c: &mut Context) {
        for (n, &v) in self.int.iter().enumerate() {
            c.set_reg(n, v);
        }
        let mut left = self.xmm_found;
        while left != 0 {
            let n = left.trailing_zeros() as usize;
            left &= left - 1;
            c.set_xmm(n, self.xmm[n]);
        }
        c.rip = self.rip;
    }

    fn pop<M: Memory + ?Sized>(&mut self, m: &M, reg: usize, ptrs: &mut Option<&mut Pointers>) -> Result<(), Error> {
        let at = self.int[RSP];
        self.load(m, reg, at, ptrs)?;
        self.int[RSP] = at.wrapping_add(8);
        Ok(())
    }

    fn load<M: Memory + ?Sized>(
        &mut self,
        m: &M,
        reg: usize,
        at: u64,
        ptrs: &mut Option<&mut Pointers>,
    ) -> Result<(), Error> {
        self.int[reg] = read_u64(m, at)?;
        if let Some(p) = ptrs {
            p.int[reg] = at;
        }
        Ok(())
    }
}

/// `RtlVirtualUnwind`: unwind one frame of the function `f` at `pc` in
/// the image at `image_base`, turning `ctx` into its caller's context.
/// `handler_type` is `UNW_FLAG_EHANDLER`, `UNW_FLAG_UHANDLER` or
/// `UNW_FLAG_NHANDLER`. On an error `ctx` is unchanged.
pub fn virtual_unwind<M: Memory + ?Sized>(
    m: &M,
    handler_type: u32,
    image_base: u64,
    pc: u64,
    f: RuntimeFunction,
    ctx: &mut Context,
    mut ptrs: Option<&mut Pointers>,
) -> Result<Unwound, Error> {
    let mut r = Regs::of(ctx);
    let mut out = Unwound { establisher: r.int[RSP], ..Unwound::default() };
    let mut f = f;
    let mut prolog_offset = None;
    let mut flags = 0;
    let mut info_end = 0;
    for depth in 0..=MAX_CHAIN {
        if depth == MAX_CHAIN {
            return Err(Error::ChainTooDeep);
        }
        let info = image_base + f.unwind_data as u64;
        let head: UnwindInfoHeader = read_value(m, info)?;
        let version = head.version();
        if version != 1 && version != 2 {
            return Err(Error::Version(version));
        }
        flags = head.flags() as u32;
        let (prolog, count) = (head.size_of_prolog as u64, head.count_of_codes as usize);
        let (frame_reg, frame_off) = (head.frame_register() as usize, head.frame_offset() as u64);
        // The codes follow the head.
        let codes_at = info + size_of::<UnwindInfoHeader>() as u64;
        let (mut few, mut many);
        let codes = if count <= 16 {
            few = [0u8; 32];
            &mut few[..2 * count]
        } else {
            many = [0u8; 512];
            &mut many[..2 * count]
        };
        if !m.read(codes_at, codes) {
            return Err(Error::Fault(codes_at));
        }
        let frame = if frame_reg != 0 { r.int[frame_reg].wrapping_sub(frame_off * 16) } else { r.int[RSP] };
        let start = image_base + f.begin_address as u64;
        // Only the function the PC is in can be inside its prologue or an
        // epilog; chained entries are always complete.
        if depth == 0 {
            if pc >= start && pc - start < prolog {
                prolog_offset = Some(pc - start);
            } else if count != 0 && in_epilog(m, pc, image_base, f, frame_reg, None)? {
                in_epilog(m, pc, image_base, f, frame_reg, Some((&mut r, &mut ptrs)))?;
                out.establisher = frame_or_rsp(frame_reg, frame, &out);
                r.store(ctx);
                return Ok(out);
            }
        }
        let slot = |i: usize| u16::from_le_bytes([codes[2 * i], codes[2 * i + 1]]) as u64;
        let mut i = 0;
        while i < count {
            let (offset, op, op_info) = (codes[2 * i] as u64, codes[2 * i + 1] & 15, (codes[2 * i + 1] >> 4) as usize);
            let size = match op {
                UWOP_PUSH_NONVOL | UWOP_ALLOC_SMALL | UWOP_SET_FPREG | UWOP_PUSH_MACHFRAME => 1,
                UWOP_ALLOC_LARGE if op_info == 0 => 2,
                UWOP_ALLOC_LARGE if op_info == 1 => 3,
                UWOP_SAVE_NONVOL | UWOP_SAVE_XMM128 => 2,
                UWOP_SAVE_NONVOL_FAR | UWOP_SAVE_XMM128_FAR => 3,
                UWOP_EPILOG if version == 2 => 2,
                _ => return Err(Error::Opcode(op)),
            };
            if i + size > count {
                return Err(Error::Overrun);
            }
            if prolog_offset.is_some_and(|p| offset > p) {
                i += size;
                continue;
            }
            let far = || slot(i + 1) | slot(i + 2) << 16;
            match op {
                UWOP_PUSH_NONVOL => r.pop(m, op_info, &mut ptrs)?,
                UWOP_ALLOC_LARGE => {
                    let n = if op_info == 0 { slot(i + 1) * 8 } else { far() };
                    r.int[RSP] = r.int[RSP].wrapping_add(n);
                }
                UWOP_ALLOC_SMALL => r.int[RSP] = r.int[RSP].wrapping_add(op_info as u64 * 8 + 8),
                UWOP_SET_FPREG => {
                    if frame_reg == 0 {
                        return Err(Error::Opcode(op));
                    }
                    r.int[RSP] = frame;
                    if depth == 0 {
                        out.establisher = frame;
                    }
                }
                UWOP_SAVE_NONVOL => r.load(m, op_info, frame.wrapping_add(slot(i + 1) * 8), &mut ptrs)?,
                UWOP_SAVE_NONVOL_FAR => r.load(m, op_info, frame.wrapping_add(far()), &mut ptrs)?,
                UWOP_SAVE_XMM128 | UWOP_SAVE_XMM128_FAR => {
                    let at = frame.wrapping_add(if op == UWOP_SAVE_XMM128 { slot(i + 1) * 16 } else { far() });
                    r.xmm[op_info] = read_u128(m, at)?;
                    r.xmm_found |= 1 << op_info;
                    if let Some(p) = &mut ptrs {
                        p.xmm[op_info] = at;
                    }
                }
                UWOP_PUSH_MACHFRAME => {
                    if i + size != count || flags & UNW_FLAG_CHAININFO != 0 || op_info > 1 {
                        return Err(Error::Opcode(op));
                    }
                    // The MACHINE_FRAME, past an error code if `op_info`.
                    let at = r.int[RSP].wrapping_add(op_info as u64 * 8);
                    r.rip = read_u64(m, at.wrapping_add(offset_of!(MachineFrame, rip) as u64))?;
                    r.int[RSP] = read_u64(m, at.wrapping_add(offset_of!(MachineFrame, rsp) as u64))?;
                    out.machine_frame = true;
                }
                _ => {} // UWOP_EPILOG: describes epilogs, nothing to undo
            }
            i += size;
        }
        // After the codes (padded to an even count): the chained entry, or
        // the handler's RVA and its data.
        info_end = codes_at + 2 * (count as u64).next_multiple_of(2);
        if flags & UNW_FLAG_CHAININFO == 0 {
            break;
        }
        f = read_value(m, info_end)?;
    }
    if !out.machine_frame {
        r.pop_rip(m)?;
    }
    if flags & handler_type & (UNW_FLAG_EHANDLER | UNW_FLAG_UHANDLER) != 0 && prolog_offset.is_none() {
        out.handler = Some(image_base + read_u32(m, info_end)? as u64);
        out.handler_data = info_end + 4;
    }
    r.store(ctx);
    Ok(out)
}

fn frame_or_rsp(frame_reg: usize, frame: u64, out: &Unwound) -> u64 {
    if frame_reg != 0 { frame } else { out.establisher }
}

impl Regs {
    fn pop_rip<M: Memory + ?Sized>(&mut self, m: &M) -> Result<(), Error> {
        self.rip = read_u64(m, self.int[RSP])?;
        self.int[RSP] = self.int[RSP].wrapping_add(8);
        Ok(())
    }
}

type Apply<'a, 'b> = (&'a mut Regs, &'a mut Option<&'b mut Pointers>);

/// Machine code from `at`, decoded as [`in_epilog`] reads it (D688 rule
/// 12: an instruction stream is a format). Each read takes exactly the
/// bytes of one field, as the decoder asks for them, so an epilog that ends
/// at the last readable byte still decodes; a failed read is the
/// [`Error::Fault`] of that field's address.
struct Code<'m, M: ?Sized> {
    m: &'m M,
    at: u64,
}

impl<M: Memory + ?Sized> Code<'_, M> {
    /// The `N` bytes `i` bytes in.
    fn bytes<const N: usize>(&self, i: u64) -> Result<[u8; N], Error> {
        let addr = self.at.wrapping_add(i);
        let mut b = [0; N];
        if self.m.read(addr, &mut b) { Ok(b) } else { Err(Error::Fault(addr)) }
    }

    fn u8(&self, i: u64) -> Result<u8, Error> {
        self.bytes::<1>(i).map(|b| b[0])
    }

    /// An 8-bit displacement or immediate, sign-extended.
    fn i8(&self, i: u64) -> Result<u64, Error> {
        self.u8(i).map(|b| b as i8 as i64 as u64)
    }

    fn u16(&self, i: u64) -> Result<u16, Error> {
        self.bytes(i).map(u16::from_le_bytes)
    }

    /// A 32-bit displacement or immediate, sign-extended.
    fn i32(&self, i: u64) -> Result<u64, Error> {
        self.bytes(i).map(|b| i32::from_le_bytes(b) as i64 as u64)
    }

    /// Past the `n` bytes of an instruction.
    fn skip(&mut self, n: u64) {
        self.at = self.at.wrapping_add(n);
    }
}

/// Is `pc` in an epilog of `f` (`add rsp, n` or `lea rsp, [frame + n]`,
/// then pops of non-volatile registers, then `ret` or a jump out of the
/// function)? With `apply`, also run the rest of the epilog on the
/// registers, as Windows does for a fault in an epilog.
fn in_epilog<M: Memory + ?Sized>(
    m: &M,
    pc: u64,
    image_base: u64,
    f: RuntimeFunction,
    frame_reg: usize,
    mut apply: Option<Apply<'_, '_>>,
) -> Result<bool, Error> {
    let mut c = Code { m, at: pc };
    let rex = c.u8(0)?;
    if rex & 0xF8 == 0x48 {
        let (op, modrm) = (c.u8(1)?, c.u8(2)?);
        if rex == 0x48 && op == 0x83 && modrm == 0xC4 {
            let n = c.i8(3)?;
            if let Some((r, _)) = &mut apply {
                r.int[RSP] = r.int[RSP].wrapping_add(n);
            }
            c.skip(4);
        } else if rex == 0x48 && op == 0x81 && modrm == 0xC4 {
            let n = c.i32(3)?;
            if let Some((r, _)) = &mut apply {
                r.int[RSP] = r.int[RSP].wrapping_add(n);
            }
            c.skip(7);
        } else if op == 0x8D && rex & 4 == 0 && (modrm >> 3) & 7 == 4 && modrm & 7 != 4 {
            // lea rsp, [base + disp]: base must be the frame register.
            let base = (modrm & 7) as usize | ((rex & 1) as usize) << 3;
            let (disp, len) = match modrm >> 6 {
                1 => (c.i8(3)?, 4),
                2 => (c.i32(3)?, 7),
                _ => return Ok(false),
            };
            if frame_reg == 0 || base != frame_reg {
                return Ok(false);
            }
            if let Some((r, _)) = &mut apply {
                r.int[RSP] = r.int[base].wrapping_add(disp);
            }
            c.skip(len);
        }
    }
    for _ in 0..MAX_EPILOG_POPS {
        let op = c.u8(0)?;
        let (reg, len) = match op {
            0x58..=0x5F => ((op - 0x58) as usize, 1),
            0x41 if (0x58..=0x5F).contains(&c.u8(1)?) => ((c.u8(1)? - 0x58) as usize + 8, 2),
            _ => break,
        };
        if let Some((r, ptrs)) = &mut apply {
            r.pop(m, reg, ptrs)?;
        }
        c.skip(len);
    }
    let start = image_base + f.begin_address as u64;
    let end = image_base + f.end_address as u64;
    let outside = |t: u64| t < start || t >= end;
    // A jump's target is relative to the end of the jump.
    let p = c.at;
    let extra = match c.u8(0)? {
        0xC3 => 0,
        0xF3 if c.u8(1)? == 0xC3 => 0,
        0xC2 => c.u16(1)? as u64,
        0xE9 if outside((p + 5).wrapping_add(c.i32(1)?)) => 0,
        0xEB if outside((p + 2).wrapping_add(c.i8(1)?)) => 0,
        0xFF if c.u8(1)? == 0x25 => 0,
        0x48 if c.u8(1)? == 0xFF && c.u8(2)? == 0x25 => 0,
        _ => return Ok(false),
    };
    if let Some((r, _)) = &mut apply {
        r.pop_rip(m)?;
        r.int[RSP] = r.int[RSP].wrapping_add(extra);
    }
    Ok(true)
}

#[cfg(test)]
pub(crate) mod tests;
