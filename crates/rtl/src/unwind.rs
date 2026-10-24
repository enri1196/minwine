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

use core::sync::atomic::{Ordering, fence};

use nt_types::layout::{context as cx, inverted_function_table as ift};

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

pub fn write_u32<M: Memory + ?Sized>(m: &mut M, addr: u64, v: u32) -> Result<(), Error> {
    if m.write(addr, &v.to_le_bytes()) { Ok(()) } else { Err(Error::Fault(addr)) }
}

// ------------------------------------------------------------ CONTEXT

/// An x64 `CONTEXT`, as the bytes Windows lays out (`nt_types::layout::context`).
/// Its address is a valid `PCONTEXT` (ntdll passes it to handlers).
#[derive(Clone, Copy)]
#[repr(C, align(16))]
pub struct Context {
    pub bytes: [u8; cx::SIZE],
}

impl core::fmt::Debug for Context {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Context {{ rip: {:#x}, rsp: {:#x} }}", self.rip(), self.rsp())
    }
}

impl Default for Context {
    fn default() -> Self {
        Context { bytes: [0; cx::SIZE] }
    }
}

impl Context {
    pub fn u16_at(&self, off: usize) -> u16 {
        u16::from_le_bytes([self.bytes[off], self.bytes[off + 1]])
    }

    pub fn set_u16_at(&mut self, off: usize, v: u16) {
        self.bytes[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }

    pub fn u32_at(&self, off: usize) -> u32 {
        let mut b = [0u8; 4];
        b.copy_from_slice(&self.bytes[off..off + 4]);
        u32::from_le_bytes(b)
    }

    pub fn set_u32_at(&mut self, off: usize, v: u32) {
        self.bytes[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    pub fn u64_at(&self, off: usize) -> u64 {
        let mut b = [0u8; 8];
        b.copy_from_slice(&self.bytes[off..off + 8]);
        u64::from_le_bytes(b)
    }

    pub fn set_u64_at(&mut self, off: usize, v: u64) {
        self.bytes[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }

    /// General register `n` in unwind-code order (RAX, RCX, RDX, RBX, RSP,
    /// RBP, RSI, RDI, R8 to R15).
    pub fn reg(&self, n: usize) -> u64 {
        self.u64_at(cx::RAX + 8 * (n & 15))
    }

    pub fn set_reg(&mut self, n: usize, v: u64) {
        self.set_u64_at(cx::RAX + 8 * (n & 15), v)
    }

    pub fn xmm(&self, n: usize) -> u128 {
        let mut b = [0u8; 16];
        let off = cx::XMM0 + 16 * (n & 15);
        b.copy_from_slice(&self.bytes[off..off + 16]);
        u128::from_le_bytes(b)
    }

    pub fn set_xmm(&mut self, n: usize, v: u128) {
        let off = cx::XMM0 + 16 * (n & 15);
        self.bytes[off..off + 16].copy_from_slice(&v.to_le_bytes());
    }

    pub fn rip(&self) -> u64 {
        self.u64_at(cx::RIP)
    }

    pub fn set_rip(&mut self, v: u64) {
        self.set_u64_at(cx::RIP, v)
    }

    pub fn rsp(&self) -> u64 {
        self.reg(RSP)
    }

    pub fn set_rsp(&mut self, v: u64) {
        self.set_reg(RSP, v)
    }

    pub fn flags(&self) -> u32 {
        self.u32_at(cx::CONTEXT_FLAGS)
    }

    pub fn set_flags(&mut self, v: u32) {
        self.set_u32_at(cx::CONTEXT_FLAGS, v)
    }
}

pub const RAX: usize = 0;
pub const RDX: usize = 2;
pub const RSP: usize = 4;

/// Read a `CONTEXT` from memory.
pub fn read_context<M: Memory + ?Sized>(m: &M, addr: u64, out: &mut Context) -> Result<(), Error> {
    if m.read(addr, &mut out.bytes) { Ok(()) } else { Err(Error::Fault(addr)) }
}

// ------------------------------------------------------------ function tables

/// `RUNTIME_FUNCTION`: RVAs of the function's start, end and unwind data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RuntimeFunction {
    pub begin: u32,
    pub end: u32,
    pub unwind_data: u32,
}

impl RuntimeFunction {
    pub const SIZE: u64 = 12;

    pub fn read<M: Memory + ?Sized>(m: &M, addr: u64) -> Result<RuntimeFunction, Error> {
        Ok(RuntimeFunction {
            begin: read_u32(m, addr)?,
            end: read_u32(m, addr + 4)?,
            unwind_data: read_u32(m, addr + 8)?,
        })
    }
}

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
        let at = table + mid * RuntimeFunction::SIZE;
        let f = RuntimeFunction::read(m, at)?;
        if rva < f.begin {
            hi = mid;
        } else if rva >= f.end {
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
        let at = table + i * RuntimeFunction::SIZE;
        let f = RuntimeFunction::read(m, at)?;
        if (f.begin as u64..f.end as u64).contains(&rva) {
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
    Ok((real, RuntimeFunction::read(m, real)?))
}

/// One image in `KiUserInvertedFunctionTable`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageEntry {
    pub function_table: u64,
    pub image_base: u64,
    pub size_of_image: u32,
    /// In bytes.
    pub size_of_table: u32,
}

impl ImageEntry {
    fn read<M: Memory + ?Sized>(m: &M, at: u64) -> Result<ImageEntry, Error> {
        Ok(ImageEntry {
            function_table: read_u64(m, at + ift::entry::FUNCTION_TABLE as u64)?,
            image_base: read_u64(m, at + ift::entry::IMAGE_BASE as u64)?,
            size_of_image: read_u32(m, at + ift::entry::SIZE_OF_IMAGE as u64)?,
            size_of_table: read_u32(m, at + ift::entry::SIZE_OF_TABLE as u64)?,
        })
    }

    pub fn contains(&self, pc: u64) -> bool {
        pc >= self.image_base && pc - self.image_base < self.size_of_image as u64
    }
}

/// How often a reader retries a table that changed under it.
const EPOCH_RETRIES: usize = 1000;

/// The image covering `pc` in the inverted function table at `table`
/// (D77). The runtime keeps the epoch odd while it writes; a reader that
/// sees it odd, or changed by the end of its search, retries. A table that
/// stays busy reads as a miss.
pub fn lookup_image<M: Memory + ?Sized>(m: &M, table: u64, pc: u64) -> Result<Option<ImageEntry>, Error> {
    for _ in 0..EPOCH_RETRIES {
        let epoch = m.load_acquire_u32(table + ift::EPOCH as u64)?;
        if epoch & 1 != 0 {
            core::hint::spin_loop();
            continue;
        }
        let found = search_images(m, table, pc);
        fence(Ordering::Acquire);
        if m.load_acquire_u32(table + ift::EPOCH as u64)? == epoch {
            return found;
        }
    }
    Ok(None)
}

fn search_images<M: Memory + ?Sized>(m: &M, table: u64, pc: u64) -> Result<Option<ImageEntry>, Error> {
    let count = (read_u32(m, table + ift::CURRENT_SIZE as u64)? as usize).min(ift::MAX_ENTRIES) as u64;
    let entry = |i: u64| ImageEntry::read(m, table + ift::ENTRIES as u64 + i * ift::entry::SIZE as u64);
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
    xmm: [u128; 16],
    rip: u64,
}

impl Regs {
    fn of(c: &Context) -> Regs {
        Regs { int: core::array::from_fn(|n| c.reg(n)), xmm: core::array::from_fn(|n| c.xmm(n)), rip: c.rip() }
    }

    fn store(&self, c: &mut Context) {
        for n in 0..16 {
            c.set_reg(n, self.int[n]);
            c.set_xmm(n, self.xmm[n]);
        }
        c.set_rip(self.rip);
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
        let mut head = [0u8; 4];
        if !m.read(info, &mut head) {
            return Err(Error::Fault(info));
        }
        let version = head[0] & 7;
        if version != 1 && version != 2 {
            return Err(Error::Version(version));
        }
        flags = (head[0] >> 3) as u32;
        let (prolog, count) = (head[1] as u64, head[2] as usize);
        let (frame_reg, frame_off) = ((head[3] & 15) as usize, (head[3] >> 4) as u64);
        let mut codes = [0u8; 512];
        let codes = &mut codes[..2 * count];
        if !m.read(info + 4, codes) {
            return Err(Error::Fault(info + 4));
        }
        let frame = if frame_reg != 0 { r.int[frame_reg].wrapping_sub(frame_off * 16) } else { r.int[RSP] };
        let start = image_base + f.begin as u64;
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
                    if let Some(p) = &mut ptrs {
                        p.xmm[op_info] = at;
                    }
                }
                UWOP_PUSH_MACHFRAME => {
                    if i + size != count || flags & UNW_FLAG_CHAININFO != 0 || op_info > 1 {
                        return Err(Error::Opcode(op));
                    }
                    let at = r.int[RSP].wrapping_add(op_info as u64 * 8);
                    r.rip = read_u64(m, at)?;
                    r.int[RSP] = read_u64(m, at.wrapping_add(0x18))?;
                    out.machine_frame = true;
                }
                _ => {} // UWOP_EPILOG: describes epilogs, nothing to undo
            }
            i += size;
        }
        // After the codes (padded to an even count): the chained entry, or
        // the handler's RVA and its data.
        info_end = info + 4 + 2 * (count as u64).next_multiple_of(2);
        if flags & UNW_FLAG_CHAININFO == 0 {
            break;
        }
        f = RuntimeFunction::read(m, info_end)?;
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
    let b = |at: u64| read_u8(m, at);
    let mut p = pc;
    let rex = b(p)?;
    if rex & 0xF8 == 0x48 {
        let (op, modrm) = (b(p + 1)?, b(p + 2)?);
        if rex == 0x48 && op == 0x83 && modrm == 0xC4 {
            let n = b(p + 3)? as i8 as i64 as u64;
            if let Some((r, _)) = &mut apply {
                r.int[RSP] = r.int[RSP].wrapping_add(n);
            }
            p += 4;
        } else if rex == 0x48 && op == 0x81 && modrm == 0xC4 {
            let n = read_u32(m, p + 3)? as i32 as i64 as u64;
            if let Some((r, _)) = &mut apply {
                r.int[RSP] = r.int[RSP].wrapping_add(n);
            }
            p += 7;
        } else if op == 0x8D && rex & 4 == 0 && (modrm >> 3) & 7 == 4 && modrm & 7 != 4 {
            // lea rsp, [base + disp]: base must be the frame register.
            let base = (modrm & 7) as usize | ((rex & 1) as usize) << 3;
            let (disp, len) = match modrm >> 6 {
                1 => (b(p + 3)? as i8 as i64 as u64, 4),
                2 => (read_u32(m, p + 3)? as i32 as i64 as u64, 7),
                _ => return Ok(false),
            };
            if frame_reg == 0 || base != frame_reg {
                return Ok(false);
            }
            if let Some((r, _)) = &mut apply {
                r.int[RSP] = r.int[base].wrapping_add(disp);
            }
            p += len;
        }
    }
    for _ in 0..MAX_EPILOG_POPS {
        let op = b(p)?;
        let (reg, len) = match op {
            0x58..=0x5F => ((op - 0x58) as usize, 1),
            0x41 if (0x58..=0x5F).contains(&b(p + 1)?) => ((b(p + 1)? - 0x58) as usize + 8, 2),
            _ => break,
        };
        if let Some((r, ptrs)) = &mut apply {
            r.pop(m, reg, ptrs)?;
        }
        p += len;
    }
    let start = image_base + f.begin as u64;
    let end = image_base + f.end as u64;
    let outside = |t: u64| t < start || t >= end;
    let extra = match b(p)? {
        0xC3 => 0,
        0xF3 if b(p + 1)? == 0xC3 => 0,
        0xC2 => read_u16(m, p + 1)? as u64,
        0xE9 if outside((p + 5).wrapping_add(read_u32(m, p + 1)? as i32 as i64 as u64)) => 0,
        0xEB if outside((p + 2).wrapping_add(b(p + 1)? as i8 as i64 as u64)) => 0,
        0xFF if b(p + 1)? == 0x25 => 0,
        0x48 if b(p + 1)? == 0xFF && b(p + 2)? == 0x25 => 0,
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
