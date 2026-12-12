//! The guest call stack of a process that ends on a fatal fault or an
//! exception nothing handled (D843): minwine's own diagnostic, not a
//! Windows behaviour (Windows hands such an end to a debugger or to WER).
//!
//! [`report`] writes the faulting context's registers, then the frames the
//! x64 unwind data ([`crate::unwind`]) gives from it, each as `module+offset`
//! and the raw address. When unwinding fails before the stack ends, a
//! heuristic scan of the stack lists the words that point into an
//! executable section of a loaded module, marked as such: they may be
//! stale return addresses or function pointers.
//!
//! Everything is read through [`Memory`]: a bad stack, unwind data or
//! module list ends the walk, never faults. The lines are built in fixed
//! buffers, because the host writes them from its fault handler, where
//! nothing may allocate. The host finds the modules in `PEB.Ldr`'s
//! load-order list ([`module_at`]) and their functions in their exception
//! directories ([`lookup`]); ntdll uses its own lookup (the inverted
//! function table).

use core::mem::{offset_of, size_of};

use nt_types::abi::{LdrDataTableEntry, ListEntry, Peb, PebLdrData, Teb, UnicodeString};
use nt_types::layout::{GUEST_END, GUEST_START};
use pe_core::image::{
    Format, IMAGE_DOS_SIGNATURE, IMAGE_NT_OPTIONAL_HDR64_MAGIC, IMAGE_NT_SIGNATURE, IMAGE_SCN_MEM_EXECUTE,
    ImageHeaders, Reader,
};

use crate::except::Lookup;
use crate::unwind::{
    Context, Error, Memory, RuntimeFunction, UNW_FLAG_NHANDLER, read_u16, read_u32, read_u64, search_table,
    virtual_unwind,
};

/// Most frames walked and printed.
pub const MAX_FRAMES: usize = 64;
/// Stack words the fallback scan reads at most.
pub const SCAN_WORDS: u64 = 512;
/// Scan hits printed at most.
pub const MAX_SCAN_HITS: usize = 64;
/// Longest load-order list followed (bounds a corrupt list).
const MAX_MODULES: usize = 1024;
/// Most section headers read of one image.
const MAX_SECTIONS: u16 = 96;
/// Module name units kept at most.
pub const MAX_NAME: usize = 64;
/// `IMAGE_DIRECTORY_ENTRY_EXCEPTION`.
const IMAGE_DIRECTORY_ENTRY_EXCEPTION: u32 = 3;

/// A loaded module, from its `LDR_DATA_TABLE_ENTRY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Module {
    pub base: u64,
    pub size: u64,
    /// `BaseDllName`'s first [`MAX_NAME`] units, each printable ASCII unit
    /// as itself and any other as `?` (empty when unreadable).
    pub name: [u8; MAX_NAME],
    pub name_len: usize,
}

impl Module {
    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}

/// Image headers read through [`Memory`], a failed read an [`Error::Fault`].
struct Headers<'m, M: ?Sized>(&'m M);

impl<M: Memory + ?Sized> Reader for Headers<'_, M> {
    type Error = Error;

    fn read_u16(&self, at: u64) -> Result<u16, Error> {
        read_u16(self.0, at)
    }

    fn read_u32(&self, at: u64) -> Result<u32, Error> {
        read_u32(self.0, at)
    }
}

/// The thread whose TEB is at `teb`: its stack's base (0 if unreadable)
/// and its process's `PEB.Ldr` (0 if unreadable).
pub fn thread_of<M: Memory + ?Sized>(m: &M, teb: u64) -> (u64, u64) {
    let stack_base = read_u64(m, teb.wrapping_add(offset_of!(Teb, stack_base) as u64)).unwrap_or(0);
    let peb = read_u64(m, teb.wrapping_add(offset_of!(Teb, process_environment_block) as u64)).unwrap_or(0);
    let ldr = if peb == 0 { 0 } else { read_u64(m, peb + offset_of!(Peb, ldr) as u64).unwrap_or(0) };
    (stack_base, ldr)
}

/// The module of the load-order list of the `PEB_LDR_DATA` at `ldr` whose
/// image covers `addr`.
pub fn module_at<M: Memory + ?Sized>(m: &M, ldr: u64, addr: u64) -> Option<Module> {
    if ldr == 0 {
        return None;
    }
    let head = ldr + offset_of!(PebLdrData, in_load_order_module_list) as u64;
    let flink = |at: u64| read_u64(m, at + offset_of!(ListEntry, flink) as u64).ok();
    let mut link = flink(head)?;
    for _ in 0..MAX_MODULES {
        if link == head || link == 0 {
            return None;
        }
        let e = link.wrapping_sub(offset_of!(LdrDataTableEntry, in_load_order_links) as u64);
        let base = read_u64(m, e + offset_of!(LdrDataTableEntry, dll_base) as u64).ok()?;
        let size = u64::from(read_u32(m, e + offset_of!(LdrDataTableEntry, size_of_image) as u64).ok()?);
        if addr >= base && addr - base < size {
            let name = e + offset_of!(LdrDataTableEntry, base_dll_name) as u64;
            let length = read_u16(m, name + offset_of!(UnicodeString, length) as u64).ok()?;
            let buffer = read_u64(m, name + offset_of!(UnicodeString, buffer) as u64).ok()?;
            let mut module = Module { base, size, name: [0; MAX_NAME], name_len: 0 };
            let n = usize::from(length / 2).min(MAX_NAME);
            let mut units = [0u8; 2 * MAX_NAME];
            if m.read(buffer, &mut units[..2 * n]) {
                for (c, u) in module.name.iter_mut().zip(units[..2 * n].as_chunks::<2>().0) {
                    let u = u16::from_le_bytes(*u);
                    *c = if (0x20..0x7F).contains(&u) { u as u8 } else { b'?' };
                }
                module.name_len = n;
            }
            return Some(module);
        }
        link = flink(link)?;
    }
    None
}

/// The NT headers of the PE32+ image at `base`.
fn nt_headers<M: Memory + ?Sized>(r: &Headers<'_, M>, base: u64) -> Option<u64> {
    if ImageHeaders::dos_magic(r, base).ok()? != IMAGE_DOS_SIGNATURE {
        return None;
    }
    let nt = base.checked_add(u64::from(ImageHeaders::e_lfanew(r, base).ok()?))?;
    let h = ImageHeaders::new(r, nt);
    (h.signature().ok()? == IMAGE_NT_SIGNATURE && h.magic().ok()? == IMAGE_NT_OPTIONAL_HDR64_MAGIC).then_some(nt)
}

/// The exception directory (`.pdata`) of the image at `base`: the table's
/// address and its entry count.
fn exception_table<M: Memory + ?Sized>(m: &M, base: u64) -> Option<(u64, u32)> {
    let r = Headers(m);
    let h = ImageHeaders::new(&r, nt_headers(&r, base)?);
    if h.number_of_rva_and_sizes(Format::Pe32Plus).ok()? <= IMAGE_DIRECTORY_ENTRY_EXCEPTION {
        return None;
    }
    let d = h.data_directory(Format::Pe32Plus, IMAGE_DIRECTORY_ENTRY_EXCEPTION).ok()?;
    let count = d.size / size_of::<RuntimeFunction>() as u32;
    (d.virtual_address != 0 && count != 0).then_some((base + u64::from(d.virtual_address), count))
}

/// Where `pc` lies, for a walk over the modules of the `PEB_LDR_DATA` at
/// `ldr`: a function of a module's exception directory, a leaf (guest code
/// without unwind data, or below the guest range), or host code above it.
pub fn lookup<M: Memory + ?Sized>(m: &M, ldr: u64, pc: u64) -> Result<Lookup, Error> {
    if pc >= GUEST_END {
        return Ok(Lookup::Outside);
    }
    let Some(module) = module_at(m, ldr, pc).filter(|_| pc >= GUEST_START) else { return Ok(Lookup::Leaf) };
    let Some((table, count)) = exception_table(m, module.base) else { return Ok(Lookup::Leaf) };
    Ok(match search_table(m, table, count, module.base, pc)? {
        Some((entry_addr, entry)) => Lookup::Function { image_base: module.base, entry_addr, entry },
        None => Lookup::Leaf,
    })
}

/// Is `addr` inside an executable section of `module`'s image?
pub fn in_code<M: Memory + ?Sized>(m: &M, module: &Module, addr: u64) -> bool {
    if addr < module.base || addr - module.base >= module.size {
        return false;
    }
    let rva = addr - module.base;
    let r = Headers(m);
    let Some(nt) = nt_headers(&r, module.base) else { return false };
    let h = ImageHeaders::new(&r, nt);
    let (Ok(count), Ok(optional)) = (h.number_of_sections(), h.size_of_optional_header()) else { return false };
    let first = h.section_table(optional);
    (0..u64::from(count.min(MAX_SECTIONS))).any(|i| {
        let s = h.section(first, i);
        match (s.virtual_size(), s.virtual_address(), s.characteristics()) {
            (Ok(size), Ok(va), Ok(chars)) => {
                chars & IMAGE_SCN_MEM_EXECUTE != 0 && rva >= u64::from(va) && rva < u64::from(va) + u64::from(size)
            }
            _ => false,
        }
    })
}

/// Why a walk stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The next return address is host code (the thread's start).
    Host,
    /// The next return address is 0.
    ZeroReturn,
    /// The next frame is at or past the stack's base.
    StackBase,
    /// [`MAX_FRAMES`] frames were walked.
    Limit,
    /// Unwinding a frame failed.
    Unwind(Error),
    /// RSP did not grow from one frame to the next.
    NoProgress,
}

impl Ended {
    /// Did the walk reach the end of the stack (or the frame limit), rather
    /// than fail?
    pub fn complete(self) -> bool {
        matches!(self, Ended::Host | Ended::ZeroReturn | Ended::StackBase | Ended::Limit)
    }
}

/// One frame of a walk: the PC (the faulting instruction's in frame 0, a
/// return address in the others) and RSP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub pc: u64,
    pub sp: u64,
}

/// Walk the stack from `ctx`, calling `frame` with each frame's index and
/// [`Frame`], at most [`MAX_FRAMES`]. `stack_base` is the stack's top
/// (exclusive; 0 when unknown). Returns why the walk ended and the RSP of
/// the last frame walked.
pub fn walk<M: Memory + ?Sized>(
    m: &M,
    lookup: &dyn Fn(u64) -> Result<Lookup, Error>,
    ctx: &Context,
    stack_base: u64,
    frame: &mut dyn FnMut(usize, Frame),
) -> (Ended, u64) {
    let mut c = *ctx;
    frame(0, Frame { pc: c.rip, sp: c.rsp });
    for i in 1..MAX_FRAMES {
        let (pc, sp) = (c.rip, c.rsp);
        let step = match lookup(pc) {
            Ok(Lookup::Outside) => return (Ended::Host, sp),
            Ok(Lookup::Leaf) => read_u64(m, sp).map(|ret| {
                c.rip = ret;
                c.rsp = sp.wrapping_add(8);
            }),
            Ok(Lookup::Function { image_base, entry, .. }) => {
                virtual_unwind(m, UNW_FLAG_NHANDLER, image_base, pc, entry, &mut c, None).map(|_| ())
            }
            Err(e) => Err(e),
        };
        if let Err(e) = step {
            return (Ended::Unwind(e), sp);
        }
        if c.rip == 0 {
            return (Ended::ZeroReturn, sp);
        }
        if c.rsp <= sp {
            return (Ended::NoProgress, sp);
        }
        if stack_base != 0 && c.rsp >= stack_base {
            return (Ended::StackBase, sp);
        }
        if c.rip >= GUEST_END {
            return (Ended::Host, c.rsp);
        }
        frame(i, Frame { pc: c.rip, sp: c.rsp });
    }
    (Ended::Limit, c.rsp)
}

/// Scan at most [`SCAN_WORDS`] stack words from `from` (rounded down to 8)
/// up to `stack_base` (0: no bound), calling `hit` with the address and
/// value of each word `is_code` accepts, at most [`MAX_SCAN_HITS`]. An
/// unreadable word ends the scan. Returns the number of hits.
pub fn scan<M: Memory + ?Sized>(
    m: &M,
    from: u64,
    stack_base: u64,
    is_code: &dyn Fn(u64) -> bool,
    hit: &mut dyn FnMut(u64, u64),
) -> usize {
    let start = from & !7;
    let mut hits = 0;
    for i in 0..SCAN_WORDS {
        let at = start.wrapping_add(8 * i);
        if at < start || stack_base != 0 && at.saturating_add(8) > stack_base {
            break;
        }
        let Ok(v) = read_u64(m, at) else { break };
        if is_code(v) {
            hit(at, v);
            hits += 1;
            if hits == MAX_SCAN_HITS {
                break;
            }
        }
    }
    hits
}

/// A line built without allocating; text past its capacity is cut.
#[derive(Debug)]
pub struct Line {
    buf: [u8; 192],
    len: usize,
}

impl Default for Line {
    fn default() -> Line {
        Line::new()
    }
}

impl Line {
    pub const fn new() -> Line {
        Line { buf: [0; 192], len: 0 }
    }

    pub fn push(&mut self, s: &[u8]) -> &mut Line {
        let n = s.len().min(self.buf.len() - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s[..n]);
        self.len += n;
        self
    }

    /// `0x` and `v` in upper-case hex, at least `min` digits.
    pub fn hex(&mut self, v: u64, min: usize) -> &mut Line {
        let digits = (64 - v.leading_zeros() as usize).div_ceil(4).clamp(min.max(1), 16);
        let mut d = [0u8; 18];
        d[0] = b'0';
        d[1] = b'x';
        for i in 0..digits {
            d[2 + i] = b"0123456789ABCDEF"[(v >> (4 * (digits - 1 - i)) & 15) as usize];
        }
        self.push(&d[..2 + digits])
    }

    /// `v` in decimal.
    pub fn dec(&mut self, v: u64) -> &mut Line {
        let mut d = [0u8; 20];
        let mut n = 0;
        let mut v = v;
        loop {
            d[19 - n] = b'0' + (v % 10) as u8;
            n += 1;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.push(&d[20 - n..])
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

/// What [`report`] reads: memory, the walk's function lookup, the module
/// of an address, and the stack's base (0 when unknown).
pub struct Process<'a, M: ?Sized> {
    pub mem: &'a M,
    pub lookup: &'a dyn Fn(u64) -> Result<Lookup, Error>,
    pub module: &'a dyn Fn(u64) -> Option<Module>,
    pub stack_base: u64,
}

impl<M: ?Sized> core::fmt::Debug for Process<'_, M> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Process").field("stack_base", &self.stack_base).finish_non_exhaustive()
    }
}

/// The register names in the `CONTEXT`'s (Win64 encoding) order.
const REGS: [&[u8]; 16] = [
    b"rax", b"rcx", b"rdx", b"rbx", b"rsp", b"rbp", b"rsi", b"rdi", b"r8", b"r9", b"r10", b"r11", b"r12", b"r13",
    b"r14", b"r15",
];

/// `module+0xOFFSET (0xADDR)`, or `? (0xADDR)` outside every module.
fn push_address<M: Memory + ?Sized>(l: &mut Line, p: &Process<'_, M>, addr: u64) {
    if let Some(module) = (p.module)(addr) {
        l.push(if module.name_len == 0 { b"?" } else { module.name() });
        l.push(b"+").hex(addr - module.base, 1).push(b" ");
    } else {
        l.push(b"? ");
    }
    l.push(b"(").hex(addr, 1).push(b")");
}

/// The report of the context `ctx`, one line at a time to `out` (without
/// a prefix or a newline): the registers, the frames, how the walk ended
/// and, when unwinding failed, the scan.
pub fn report<M: Memory + ?Sized>(p: &Process<'_, M>, ctx: &Context, out: &mut dyn FnMut(&[u8])) {
    out(b"guest context and call stack (D843):");
    for (row, names) in REGS.chunks(4).enumerate() {
        let mut l = Line::new();
        for (i, name) in names.iter().enumerate() {
            l.push(b" ").push(name).push(b"=").hex(ctx.reg(4 * row + i), 16);
        }
        out(l.as_bytes());
    }
    let mut l = Line::new();
    l.push(b" rip=").hex(ctx.rip, 16).push(b" eflags=").hex(u64::from(ctx.eflags), 8);
    out(l.as_bytes());
    let (ended, sp) = walk(p.mem, p.lookup, ctx, p.stack_base, &mut |i, f| {
        let mut l = Line::new();
        l.push(b" #").dec(i as u64).push(b" ");
        push_address(&mut l, p, f.pc);
        out(l.as_bytes());
    });
    let mut l = Line::new();
    l.push(b" walk ended: ");
    match ended {
        Ended::Host => l.push(b"host code (the thread's start)"),
        Ended::ZeroReturn => l.push(b"a zero return address"),
        Ended::StackBase => l.push(b"the stack's base"),
        Ended::Limit => l.dec(MAX_FRAMES as u64).push(b" frames, the most shown"),
        Ended::Unwind(Error::Fault(a)) => l.push(b"unwinding failed: unreadable memory at ").hex(a, 1),
        Ended::Unwind(_) => l.push(b"unwinding failed: bad unwind data"),
        Ended::NoProgress => l.push(b"unwinding failed: the stack did not grow"),
    };
    out(l.as_bytes());
    if ended.complete() {
        return;
    }
    let mut l = Line::new();
    l.push(b" stack scan from rsp=").hex(sp, 1).push(b" (heuristic: words pointing into loaded code, not frames):");
    out(l.as_bytes());
    let is_code = |v: u64| (p.module)(v).is_some_and(|module| in_code(p.mem, &module, v));
    let hits = scan(p.mem, sp, p.stack_base, &is_code, &mut |at, v| {
        let mut l = Line::new();
        l.push(b" scan rsp+").hex(at.wrapping_sub(sp & !7), 1).push(b": ");
        push_address(&mut l, p, v);
        out(l.as_bytes());
    });
    if hits == 0 {
        out(b" scan found nothing");
    }
}

#[cfg(test)]
mod tests;
