//! The report of a fault in 32-bit code (D1143): [`super::report`]'s lines
//! for an x86 context. There is no unwind data to follow, so the frames are
//! the saved EBPs, and since a function may keep none, the stack scan
//! always follows them.

use nt_types::abi::{EbpFrame32, LdrDataTableEntry, ListEntry, Peb, PebLdrData, Teb, UnicodeString32};

use super::{
    Ended, GUEST_START, Line, MAX_FRAMES, MAX_MODULES, MAX_NAME, MAX_SCAN_HITS, Module, SCAN_WORDS, in_code,
    module_name,
};
use crate::unwind::{Memory, read_u16, read_u32, read_value};

/// The registers of 32-bit code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Regs {
    /// EAX, ECX, EDX, EBX, ESP, EBP, ESI, EDI: the encoding's order.
    pub gpr: [u32; 8],
    pub eip: u32,
    pub eflags: u32,
}

const NAMES: [&[u8]; 8] = [b"eax", b"ecx", b"edx", b"ebx", b"esp", b"ebp", b"esi", b"edi"];
const ESP: usize = 4;
const EBP: usize = 5;

/// `UNICODE_STRING.Buffer` in 32-bit code, after the two USHORT lengths.
const UNICODE_STRING_BUFFER: u64 = core::mem::offset_of!(UnicodeString32, buffer) as u64;

/// The x86 offset of a structure's field.
macro_rules! at {
    ($t:ty, $f:ident) => {{
        const OFFSET: u64 = <$t>::x86_offset(stringify!($f)) as u64;
        OFFSET
    }};
}

fn pointer<M: Memory + ?Sized>(m: &M, addr: u64) -> Option<u64> {
    read_u32(m, addr).ok().map(u64::from)
}

/// The thread whose TEB32 is at `teb`: its stack's base and its process's
/// `PEB32.Ldr`, 0 where unreadable.
pub fn thread_of<M: Memory + ?Sized>(m: &M, teb: u64) -> (u64, u64) {
    let base = pointer(m, teb + at!(Teb, stack_base)).unwrap_or(0);
    let peb = pointer(m, teb + at!(Teb, process_environment_block)).unwrap_or(0);
    let ldr = if peb == 0 { 0 } else { pointer(m, peb + at!(Peb, ldr)).unwrap_or(0) };
    (base, ldr)
}

/// The module of the load-order list of the 32-bit `PEB_LDR_DATA` at `ldr`
/// whose image covers `addr`.
pub fn module_at<M: Memory + ?Sized>(m: &M, ldr: u64, addr: u64) -> Option<Module> {
    if ldr == 0 {
        return None;
    }
    let head = ldr + at!(PebLdrData, in_load_order_module_list);
    let mut link = pointer(m, head + at!(ListEntry, flink))?;
    for _ in 0..MAX_MODULES {
        if link == head || link == 0 {
            return None;
        }
        let e = link.checked_sub(at!(LdrDataTableEntry, in_load_order_links))?;
        let base = pointer(m, e + at!(LdrDataTableEntry, dll_base))?;
        let size = pointer(m, e + at!(LdrDataTableEntry, size_of_image))?;
        if addr >= base && addr - base < size {
            let name = e + at!(LdrDataTableEntry, base_dll_name);
            let length = read_u16(m, name).ok()?;
            let buffer = pointer(m, name + UNICODE_STRING_BUFFER)?;
            let mut module = Module { base, size, name: [0; MAX_NAME], name_len: 0 };
            module_name(m, &mut module, length, buffer);
            return Some(module);
        }
        link = pointer(m, link + at!(ListEntry, flink))?;
    }
    None
}

/// The report: the registers, the frames, how the walk ended and the scan,
/// one line at a time to `out`.
pub fn report<M: Memory + ?Sized>(
    m: &M,
    module: &dyn Fn(u64) -> Option<Module>,
    stack_base: u64,
    r: &Regs,
    out: &mut dyn FnMut(&[u8]),
) {
    let address = |l: &mut Line, addr: u32| {
        super::push_module(l, module(u64::from(addr)), u64::from(addr));
    };
    out(b"32-bit guest context and call stack (D843, D1143):");
    for row in 0..2 {
        let mut l = Line::new();
        for i in 4 * row..4 * row + 4 {
            l.push(b" ").push(NAMES[i]).push(b"=").hex(u64::from(r.gpr[i]), 8);
        }
        out(l.as_bytes());
    }
    let mut l = Line::new();
    l.push(b" eip=").hex(u64::from(r.eip), 8).push(b" eflags=").hex(u64::from(r.eflags), 8);
    out(l.as_bytes());

    let mut frame = |i: usize, pc: u32| {
        let mut l = Line::new();
        l.push(b" #").dec(i as u64).push(b" ");
        address(&mut l, pc);
        out(l.as_bytes());
    };
    let ended = walk(m, r, stack_base, &mut frame);
    let mut l = Line::new();
    l.push(b" walk by saved EBPs ended: ");
    match ended {
        Ended::ZeroReturn => l.push(b"a zero return address"),
        Ended::StackBase => l.push(b"the stack's base"),
        Ended::Limit => l.dec(MAX_FRAMES as u64).push(b" frames, the most shown"),
        Ended::Unwind(_) | Ended::Host => l.push(b"unreadable memory"),
        Ended::NoProgress => l.push(b"the stack did not grow"),
    };
    out(l.as_bytes());

    out(b" stack scan from esp (words pointing into loaded code, not frames):");
    let esp = u64::from(r.gpr[ESP]);
    let mut hits = 0;
    for i in 0..SCAN_WORDS {
        let sp = (esp & !3) + 4 * i;
        if stack_base != 0 && sp + 4 > stack_base {
            break;
        }
        let Ok(v) = read_u32(m, sp) else { break };
        if module(u64::from(v)).is_some_and(|image| in_code(m, &image, u64::from(v))) {
            let mut l = Line::new();
            l.push(b" scan esp+").hex(sp - (esp & !3), 1).push(b": ");
            address(&mut l, v);
            out(l.as_bytes());
            hits += 1;
            if hits == MAX_SCAN_HITS {
                break;
            }
        }
    }
    if hits == 0 {
        out(b" scan found nothing");
    }
}

/// Follow the saved EBPs: each frame has the caller's EBP and, above it,
/// the return address.
fn walk<M: Memory + ?Sized>(m: &M, r: &Regs, stack_base: u64, frame: &mut dyn FnMut(usize, u32)) -> Ended {
    frame(0, r.eip);
    let mut sp = u64::from(r.gpr[ESP]);
    let mut ebp = u64::from(r.gpr[EBP]);
    for i in 1..MAX_FRAMES {
        if stack_base != 0 && ebp + 8 > stack_base {
            return Ended::StackBase;
        }
        if ebp < sp || ebp < GUEST_START {
            return Ended::NoProgress;
        }
        let saved: EbpFrame32 = match read_value(m, ebp) {
            Ok(saved) => saved,
            Err(e) => return Ended::Unwind(e),
        };
        if saved.return_address == 0 {
            return Ended::ZeroReturn;
        }
        frame(i, saved.return_address);
        sp = ebp + 8;
        ebp = u64::from(saved.ebp);
    }
    Ended::Limit
}

#[cfg(test)]
mod tests;
