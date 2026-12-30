use core::mem::offset_of;

use super::*;

extern crate std;
use std::vec;
use std::vec::Vec;

/// Mock guest memory: a few mapped regions; everything else faults.
#[derive(Default)]
pub(crate) struct Mem {
    pub regions: Vec<(u64, Vec<u8>)>,
}

impl Mem {
    pub fn map(&mut self, base: u64, len: usize) {
        self.regions.push((base, vec![0; len]));
    }

    fn find(&self, addr: u64, len: usize) -> Option<(usize, usize)> {
        self.regions.iter().enumerate().find_map(|(i, (b, v))| {
            let off = addr.checked_sub(*b)? as usize;
            (off.checked_add(len)? <= v.len()).then_some((i, off))
        })
    }

    pub fn put(&mut self, addr: u64, bytes: &[u8]) {
        assert!(Memory::write(self, addr, bytes), "unmapped mock write at {addr:#x}");
    }

    pub fn put_u32(&mut self, addr: u64, v: u32) {
        self.put(addr, &v.to_le_bytes());
    }

    pub fn put_u64(&mut self, addr: u64, v: u64) {
        self.put(addr, &v.to_le_bytes());
    }

    /// The `CONTEXT` `c` at `addr`, as its bytes.
    pub fn put_context(&mut self, addr: u64, c: &Context) {
        let mut b = [0u8; size_of::<Context>()];
        c.write_to(&mut b);
        self.put(addr, &b);
    }

    pub fn get_u32(&self, addr: u64) -> u32 {
        read_u32(self, addr).unwrap()
    }
}

impl Memory for Mem {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        let Some((i, off)) = self.find(addr, buf.len()) else { return false };
        buf.copy_from_slice(&self.regions[i].1[off..off + buf.len()]);
        true
    }

    fn write(&mut self, addr: u64, buf: &[u8]) -> bool {
        let Some((i, off)) = self.find(addr, buf.len()) else { return false };
        self.regions[i].1[off..off + buf.len()].copy_from_slice(buf);
        true
    }
}

pub(crate) const BASE: u64 = 0x1000_0000;
pub(crate) const STACK: u64 = 0x2000_0000;
pub(crate) const STACK_SIZE: usize = 0x10_0000;

/// An image at [`BASE`]: code at 0x1000, unwind info from 0x8000.
pub(crate) struct Img {
    pub mem: Mem,
    next_info: u64,
}

impl Img {
    pub fn new() -> Img {
        let mut mem = Mem::default();
        mem.map(BASE, 0x1_0000);
        mem.map(STACK, STACK_SIZE);
        Img { mem, next_info: 0x8000 }
    }

    /// Write unwind info (version 1 unless `version` says otherwise);
    /// `codes` are (offset, op, info) slots and raw u16 slots; `tail` follows
    /// the codes (handler RVA and data, or a chained entry). Returns its RVA.
    pub fn info(&mut self, flags: u8, prolog: u8, frame: u8, codes: &[u16], tail: &[u8]) -> u32 {
        self.info_v(1, flags, prolog, frame, codes, tail)
    }

    pub fn info_v(&mut self, version: u8, flags: u8, prolog: u8, frame: u8, codes: &[u16], tail: &[u8]) -> u32 {
        let rva = self.next_info as u32;
        let at = BASE + self.next_info;
        let mut b = vec![version | flags << 3, prolog, codes.len() as u8, frame];
        for c in codes {
            b.extend(c.to_le_bytes());
        }
        if codes.len() % 2 == 1 {
            b.extend([0, 0]);
        }
        b.extend(tail);
        self.mem.put(at, &b);
        self.next_info += (b.len() as u64).next_multiple_of(16);
        rva
    }
}

/// One unwind code slot.
pub(crate) fn code(offset: u8, op: u8, info: u8) -> u16 {
    offset as u16 | ((op | info << 4) as u16) << 8
}

pub(crate) fn func(begin: u32, end: u32, unwind_data: u32) -> RuntimeFunction {
    RuntimeFunction { begin_address: begin, end_address: end, unwind_data }
}

const RBX: usize = 3;
const RBP: usize = 5;
const R12: usize = 12;

fn ctx_at(rip: u64, rsp: u64) -> Context {
    Context { rip, rsp, ..Context::default() }
}

/// `push rbp; push rbx; sub rsp, 0x28`, then the body.
fn push_push_alloc(img: &mut Img, flags: u8, tail: &[u8]) -> RuntimeFunction {
    img.mem.put(BASE + 0x1000, &[0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x90, 0x90, 0x90, 0x90]);
    let codes =
        [code(6, UWOP_ALLOC_SMALL, 4), code(2, UWOP_PUSH_NONVOL, RBX as u8), code(1, UWOP_PUSH_NONVOL, RBP as u8)];
    let rva = img.info(flags, 6, 0, &codes, tail);
    func(0x1000, 0x1100, rva)
}

/// A stack as `push_push_alloc` leaves it at RSP `sp`.
fn push_push_stack(img: &mut Img, sp: u64) {
    img.mem.put_u64(sp + 0x28, 0xB0B0);
    img.mem.put_u64(sp + 0x30, 0xBEBE);
    img.mem.put_u64(sp + 0x38, 0x4242_4242);
}

#[test]
fn unwinds_pushes_and_an_allocation() {
    let mut img = Img::new();
    let f = push_push_alloc(&mut img, 0, &[]);
    let sp = STACK + 0x1000;
    push_push_stack(&mut img, sp);
    let mut c = ctx_at(BASE + 0x1007, sp);
    let mut p = Pointers::default();
    let u = virtual_unwind(&img.mem, UNW_FLAG_EHANDLER, BASE, c.rip, f, &mut c, Some(&mut p)).unwrap();
    assert_eq!((c.rip, c.rsp), (0x4242_4242, sp + 0x40));
    assert_eq!((c.reg(RBX), c.reg(RBP)), (0xB0B0, 0xBEBE));
    assert_eq!((p.int[RBX], p.int[RBP]), (sp + 0x28, sp + 0x30));
    assert_eq!(u, Unwound { handler: None, handler_data: 0, establisher: sp, machine_frame: false });
}

#[test]
fn inside_the_prologue_only_executed_codes_apply() {
    let mut img = Img::new();
    let f = push_push_alloc(&mut img, UNW_FLAG_EHANDLER as u8, &0x1234u32.to_le_bytes());
    // After `push rbp; push rbx`, before the allocation.
    let sp = STACK + 0x1000 + 0x28;
    push_push_stack(&mut img, sp - 0x28);
    let mut c = ctx_at(BASE + 0x1002, sp);
    let u = virtual_unwind(&img.mem, UNW_FLAG_EHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    assert_eq!((c.rip, c.rsp, c.reg(RBX), c.reg(RBP)), (0x4242_4242, sp + 0x18, 0xB0B0, 0xBEBE));
    assert_eq!(u.handler, None, "no handler inside the prologue");
}

#[test]
fn returns_the_handler_of_the_requested_type() {
    let mut img = Img::new();
    let mut tail = 0x3000u32.to_le_bytes().to_vec();
    tail.extend([0xAA; 8]);
    let f = push_push_alloc(&mut img, UNW_FLAG_EHANDLER as u8, &tail);
    let sp = STACK + 0x1000;
    push_push_stack(&mut img, sp);
    let mut c = ctx_at(BASE + 0x1008, sp);
    let u = virtual_unwind(&img.mem, UNW_FLAG_EHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    assert_eq!(u.handler, Some(BASE + 0x3000));
    assert_eq!(u.handler_data, BASE + f.unwind_data as u64 + 4 + 8 + 4);
    let mut c = ctx_at(BASE + 0x1008, sp);
    let u = virtual_unwind(&img.mem, UNW_FLAG_UHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    assert_eq!(u.handler, None, "an exception handler is not an unwind handler");
}

#[test]
fn a_frame_register_sets_the_establisher_and_rsp() {
    // push rbp; sub rsp, 0x40; lea rbp, [rsp + 0x20]; save r12 at [frame+0x10]
    let mut img = Img::new();
    img.mem.put(BASE + 0x1000, &[0x90; 0x20]);
    let codes = [
        code(12, UWOP_SAVE_NONVOL, R12 as u8),
        2,
        code(9, UWOP_SET_FPREG, 0),
        code(5, UWOP_ALLOC_SMALL, 7),
        code(1, UWOP_PUSH_NONVOL, RBP as u8),
    ];
    let rva = img.info(0, 12, RBP as u8 | 2 << 4, &codes, &[]);
    let f = func(0x1000, 0x1100, rva);
    let sp = STACK + 0x2000; // after the prologue; rbp = sp + 0x20
    img.mem.put_u64(sp + 0x10, 0x1212);
    img.mem.put_u64(sp + 0x40, 0xBEBE);
    img.mem.put_u64(sp + 0x48, 0x5151_0000);
    // RSP moved further down in the body; the frame register still holds.
    let mut c = ctx_at(BASE + 0x1010, sp - 0x100);
    c.set_reg(RBP, sp + 0x20);
    let u = virtual_unwind(&img.mem, UNW_FLAG_EHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    assert_eq!(u.establisher, sp);
    assert_eq!((c.rip, c.rsp, c.reg(RBP), c.reg(R12)), (0x5151_0000, sp + 0x50, 0xBEBE, 0x1212));
}

#[test]
fn large_allocations_far_saves_and_xmm() {
    let mut img = Img::new();
    img.mem.put(BASE + 0x1000, &[0x90; 0x40]);
    let codes = [
        code(30, UWOP_SAVE_XMM128, 6),
        1, // [rsp + 0x10]
        code(25, UWOP_SAVE_XMM128_FAR, 7),
        0x20,
        0,
        code(20, UWOP_SAVE_NONVOL_FAR, RBX as u8),
        0x30,
        0,
        code(15, UWOP_ALLOC_LARGE, 1),
        0x0000,
        0x0001, // 0x10000
        code(8, UWOP_ALLOC_LARGE, 0),
        0x20, // 0x100
    ];
    let rva = img.info(0, 30, 0, &codes, &[]);
    let f = func(0x1000, 0x1100, rva);
    let sp = STACK + 0x1000;
    img.mem.put(sp + 0x10, &0x6666u128.to_le_bytes());
    img.mem.put(sp + 0x20, &0x7777u128.to_le_bytes());
    img.mem.put_u64(sp + 0x30, 0xB0B0);
    img.mem.put_u64(sp + 0x1_0100, 0xCAFE);
    let mut c = ctx_at(BASE + 0x1030, sp);
    c.set_xmm(8, 0x8888);
    virtual_unwind(&img.mem, UNW_FLAG_NHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    assert_eq!((c.rip, c.rsp, c.reg(RBX)), (0xCAFE, sp + 0x1_0108, 0xB0B0));
    assert_eq!((c.xmm(6), c.xmm(7)), (0x6666, 0x7777));
    assert_eq!(c.xmm(8), 0x8888, "a register that the frame did not save");
}

#[test]
fn a_machine_frame_supplies_rip_and_rsp() {
    let mut img = Img::new();
    img.mem.put(BASE + 0x1000, &[0x90; 0x10]);
    let codes = [code(0, UWOP_ALLOC_LARGE, 0), 0x590 / 8, code(0, UWOP_PUSH_MACHFRAME, 0)];
    let rva = img.info(0, 0, 0, &codes, &[]);
    let f = func(0x1000, 0x1100, rva);
    let sp = STACK + 0x1000;
    img.mem.put_u64(sp + 0x590, 0x7777_0000);
    img.mem.put_u64(sp + 0x590 + 0x18, 0x8888_0000);
    let mut c = ctx_at(BASE + 0x1004, sp);
    let u = virtual_unwind(&img.mem, UNW_FLAG_NHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    assert!(u.machine_frame);
    assert_eq!((c.rip, c.rsp), (0x7777_0000, 0x8888_0000));
}

#[test]
fn chained_info_is_followed_and_its_handler_comes_from_the_last() {
    let mut img = Img::new();
    img.mem.put(BASE + 0x1000, &[0x90; 0x200]);
    let mut primary_tail = 0x3300u32.to_le_bytes().to_vec();
    primary_tail.extend([0; 4]);
    let primary = img.info(UNW_FLAG_EHANDLER as u8, 1, 0, &[code(1, UWOP_PUSH_NONVOL, RBX as u8)], &primary_tail);
    let mut chain = Vec::new();
    for v in [0x1000u32, 0x1080, primary] {
        chain.extend(v.to_le_bytes());
    }
    let secondary = img.info(UNW_FLAG_CHAININFO as u8, 0, 0, &[code(0, UWOP_ALLOC_SMALL, 1)], &chain);
    let f = func(0x1100, 0x1180, secondary);
    let sp = STACK + 0x1000;
    img.mem.put_u64(sp + 0x10, 0xB0B0);
    img.mem.put_u64(sp + 0x18, 0x9999);
    let mut c = ctx_at(BASE + 0x1110, sp);
    let u = virtual_unwind(&img.mem, UNW_FLAG_EHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    assert_eq!((c.rip, c.rsp, c.reg(RBX)), (0x9999, sp + 0x20, 0xB0B0));
    assert_eq!(u.handler, Some(BASE + 0x3300));
}

#[test]
fn an_epilog_is_emulated() {
    let mut img = Img::new();
    // body: nop; then the epilog: add rsp, 0x28; pop rbx; pop rbp; ret
    img.mem.put(BASE + 0x1000, &[0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x90, 0x48, 0x83, 0xC4, 0x28, 0x5B, 0x5D, 0xC3]);
    let codes =
        [code(6, UWOP_ALLOC_SMALL, 4), code(2, UWOP_PUSH_NONVOL, RBX as u8), code(1, UWOP_PUSH_NONVOL, RBP as u8)];
    let rva = img.info(UNW_FLAG_EHANDLER as u8, 6, 0, &codes, &0x3000u32.to_le_bytes());
    let f = func(0x1000, 0x100E, rva);
    let sp = STACK + 0x1000;
    push_push_stack(&mut img, sp);
    // At `add rsp, 0x28`: the whole epilog is still to run.
    let mut c = ctx_at(BASE + 0x1007, sp);
    let u = virtual_unwind(&img.mem, UNW_FLAG_EHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    assert_eq!((c.rip, c.rsp, c.reg(RBX), c.reg(RBP)), (0x4242_4242, sp + 0x40, 0xB0B0, 0xBEBE));
    assert_eq!(u.handler, None, "no handler in an epilog");
    // At `pop rbp`: RBX is already restored and only RBP is popped.
    let mut c = ctx_at(BASE + 0x100C, sp + 0x30);
    c.set_reg(RBX, 0x1111);
    virtual_unwind(&img.mem, UNW_FLAG_EHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    assert_eq!((c.rip, c.rsp, c.reg(RBX), c.reg(RBP)), (0x4242_4242, sp + 0x40, 0x1111, 0xBEBE));
}

#[test]
fn the_wide_epilog_forms_are_emulated() {
    // `add rsp, imm32`, the pops, then `ret imm16`.
    let mut img = Img::new();
    img.mem.put(BASE + 0x1000, &[0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x90]);
    img.mem.put(BASE + 0x1007, &[0x48, 0x81, 0xC4, 0x28, 0, 0, 0, 0x5B, 0x5D, 0xC2, 0x10, 0x00]);
    let codes =
        [code(6, UWOP_ALLOC_SMALL, 4), code(2, UWOP_PUSH_NONVOL, RBX as u8), code(1, UWOP_PUSH_NONVOL, RBP as u8)];
    let rva = img.info(0, 6, 0, &codes, &[]);
    let f = func(0x1000, 0x1013, rva);
    let sp = STACK + 0x1000;
    push_push_stack(&mut img, sp);
    let mut c = ctx_at(BASE + 0x1007, sp);
    virtual_unwind(&img.mem, UNW_FLAG_NHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    assert_eq!((c.rip, c.rsp, c.reg(RBX), c.reg(RBP)), (0x4242_4242, sp + 0x40 + 0x10, 0xB0B0, 0xBEBE));
    // `lea rsp, [rbp + disp32]` (RBP the frame register), `pop rbp`, then a
    // tail call: `jmp rel32` out of the function.
    let mut img = Img::new();
    img.mem.put(BASE + 0x1000, &[0x55, 0x48, 0x8B, 0xEC, 0x90]);
    img.mem.put(BASE + 0x1005, &[0x48, 0x8D, 0xA5, 0x00, 0x01, 0, 0, 0x5D, 0xE9, 0x00, 0x10, 0, 0]);
    let codes = [code(4, UWOP_SET_FPREG, 0), code(1, UWOP_PUSH_NONVOL, RBP as u8)];
    let rva = img.info(0, 4, RBP as u8, &codes, &[]);
    let f = func(0x1000, 0x1012, rva);
    let frame = STACK + 0x2000;
    img.mem.put_u64(frame, 0xBEBE);
    img.mem.put_u64(frame + 8, 0x5151_0000);
    let mut c = ctx_at(BASE + 0x1005, frame - 0x200);
    c.set_reg(RBP, frame - 0x100);
    virtual_unwind(&img.mem, UNW_FLAG_NHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    assert_eq!((c.rip, c.rsp, c.reg(RBP)), (0x5151_0000, frame + 0x10, 0xBEBE));
    // The same `lea` with an 8-bit displacement, and a `jmp rel32` back
    // into the function: not an epilog, so the codes apply.
    img.mem.put(BASE + 0x1005, &[0x48, 0x8D, 0x65, 0x10, 0x5D, 0xE9, 0xF8, 0xFF, 0xFF, 0xFF]);
    let mut c = ctx_at(BASE + 0x1005, frame - 0x200);
    c.set_reg(RBP, frame - 0x8);
    virtual_unwind(&img.mem, UNW_FLAG_NHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    // The codes: RSP from the frame register, then the push of RBP.
    assert_eq!((c.rip, c.rsp, c.reg(RBP)), (0xBEBE, frame + 0x8, 0));
}

#[test]
fn a_jump_inside_the_function_is_not_an_epilog() {
    let mut img = Img::new();
    // pop rbx; jmp short back into the function.
    img.mem.put(BASE + 0x1000, &[0x53, 0x90, 0x5B, 0xEB, 0xFB]);
    let rva = img.info(0, 1, 0, &[code(1, UWOP_PUSH_NONVOL, RBX as u8)], &[]);
    let f = func(0x1000, 0x1010, rva);
    let sp = STACK + 0x1000;
    img.mem.put_u64(sp, 0xB0B0);
    img.mem.put_u64(sp + 8, 0x4444);
    let mut c = ctx_at(BASE + 0x1002, sp);
    virtual_unwind(&img.mem, UNW_FLAG_NHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    // The prologue's codes applied: RBX from [sp], return from [sp + 8].
    assert_eq!((c.rip, c.rsp, c.reg(RBX)), (0x4444, sp + 16, 0xB0B0));
}

// ------------------------------------------------------------ malformed data

fn unwind_err(img: &Img, f: RuntimeFunction) -> Error {
    let sp = STACK + 0x1000;
    let mut c = ctx_at(BASE + f.begin_address as u64 + 0x10, sp);
    let before = c;
    let e = virtual_unwind(&img.mem, UNW_FLAG_EHANDLER, BASE, c.rip, f, &mut c, None).unwrap_err();
    assert_eq!(c, before, "an error leaves the context alone");
    e
}

#[test]
fn bad_versions_and_opcodes_are_errors() {
    let mut img = Img::new();
    img.mem.put(BASE + 0x1000, &[0x90; 0x40]);
    let v3 = img.info_v(3, 0, 0, 0, &[], &[]);
    assert_eq!(unwind_err(&img, func(0x1000, 0x1100, v3)), Error::Version(3));
    let v0 = img.info_v(0, 0, 0, 0, &[], &[]);
    assert_eq!(unwind_err(&img, func(0x1000, 0x1100, v0)), Error::Version(0));
    let spare = img.info(0, 0, 0, &[code(0, 7, 0)], &[]);
    assert_eq!(unwind_err(&img, func(0x1000, 0x1100, spare)), Error::Opcode(7));
    let epilog_v1 = img.info(0, 0, 0, &[code(0, UWOP_EPILOG, 0), 0], &[]);
    assert_eq!(unwind_err(&img, func(0x1000, 0x1100, epilog_v1)), Error::Opcode(UWOP_EPILOG));
    let large2 = img.info(0, 0, 0, &[code(0, UWOP_ALLOC_LARGE, 2), 0, 0], &[]);
    assert_eq!(unwind_err(&img, func(0x1000, 0x1100, large2)), Error::Opcode(UWOP_ALLOC_LARGE));
    let fp = img.info(0, 0, 0, &[code(0, UWOP_SET_FPREG, 0)], &[]);
    assert_eq!(unwind_err(&img, func(0x1000, 0x1100, fp)), Error::Opcode(UWOP_SET_FPREG), "no frame register");
    let mach = img.info(0, 0, 0, &[code(0, UWOP_PUSH_MACHFRAME, 0), code(0, UWOP_ALLOC_SMALL, 0)], &[]);
    assert_eq!(unwind_err(&img, func(0x1000, 0x1100, mach)), Error::Opcode(UWOP_PUSH_MACHFRAME), "not last");
}

#[test]
fn codes_that_overrun_their_count_are_errors() {
    let mut img = Img::new();
    img.mem.put(BASE + 0x1000, &[0x90; 0x40]);
    for c in [code(0, UWOP_ALLOC_LARGE, 0), code(0, UWOP_SAVE_NONVOL, 3), code(0, UWOP_SAVE_XMM128_FAR, 6)] {
        let rva = img.info(0, 0, 0, &[c], &[]);
        assert_eq!(unwind_err(&img, func(0x1000, 0x1100, rva)), Error::Overrun);
    }
    let far = img.info(0, 0, 0, &[code(0, UWOP_ALLOC_LARGE, 1), 0], &[]);
    assert_eq!(unwind_err(&img, func(0x1000, 0x1100, far)), Error::Overrun);
}

#[test]
fn a_chain_loop_ends_at_the_depth_limit() {
    let mut img = Img::new();
    img.mem.put(BASE + 0x1000, &[0x90; 0x40]);
    // The info chains to an entry whose unwind data is the info itself.
    let rva = img.next_info as u32;
    let mut chain = Vec::new();
    for v in [0x1000u32, 0x1100, rva] {
        chain.extend(v.to_le_bytes());
    }
    assert_eq!(img.info(UNW_FLAG_CHAININFO as u8, 0, 0, &[], &chain), rva);
    assert_eq!(unwind_err(&img, func(0x1000, 0x1100, rva)), Error::ChainTooDeep);
}

#[test]
fn failed_reads_are_errors() {
    let mut img = Img::new();
    img.mem.put(BASE + 0x1000, &[0x90; 0x40]);
    // Unwind data past the image.
    assert_eq!(unwind_err(&img, func(0x1000, 0x1100, 0x2_0000)), Error::Fault(BASE + 0x2_0000));
    // A push whose slot is past the stack.
    let rva = img.info(0, 0, 0, &[code(0, UWOP_PUSH_NONVOL, 3)], &[]);
    let mut c = ctx_at(BASE + 0x1010, STACK + STACK_SIZE as u64);
    let e = virtual_unwind(&img.mem, UNW_FLAG_NHANDLER, BASE, c.rip, func(0x1000, 0x1100, rva), &mut c, None);
    assert_eq!(e, Err(Error::Fault(STACK + STACK_SIZE as u64)));
    // Codes cut off by the end of the image.
    let end = 0x1_0000 - 6;
    img.mem.put(BASE + end, &[1, 0, 40, 0, 0, 0]);
    assert_eq!(unwind_err(&img, func(0x1000, 0x1100, end as u32)), Error::Fault(BASE + end + 4));
}

// ------------------------------------------------------------ tables

fn table(img: &mut Img, at: u64, entries: &[RuntimeFunction]) {
    for (i, f) in entries.iter().enumerate() {
        let a = at + 12 * i as u64;
        img.mem.put_u32(a, f.begin_address);
        img.mem.put_u32(a + 4, f.end_address);
        img.mem.put_u32(a + 8, f.unwind_data);
    }
}

#[test]
fn the_table_search_finds_covering_entries_only() {
    let mut img = Img::new();
    let entries = [func(0x1000, 0x1010, 0x8000), func(0x1020, 0x1040, 0x8010), func(0x1040, 0x1100, 0x8020)];
    let t = BASE + 0x6000;
    table(&mut img, t, &entries);
    for (pc, want) in [(0x1000, Some(0)), (0x100F, Some(0)), (0x1010, None), (0x1030, Some(1)), (0x1040, Some(2))] {
        let got = search_table(&img.mem, t, 3, BASE, BASE + pc).unwrap();
        assert_eq!(got, want.map(|i: usize| (t + 12 * i as u64, entries[i])), "pc {pc:#x}");
        let scanned = scan_table(&img.mem, t, 3, BASE, BASE + pc).unwrap();
        assert_eq!(scanned, got);
    }
    assert_eq!(search_table(&img.mem, t, 3, BASE, BASE - 1).unwrap(), None);
    assert_eq!(search_table(&img.mem, t, 3, BASE, BASE + (1 << 33)).unwrap(), None);
    // A count past the mapping faults instead of reading garbage.
    assert!(search_table(&img.mem, t, u32::MAX, BASE, BASE + 0xFFFF).is_err());
}

#[test]
fn an_indirect_entry_is_followed_once() {
    let mut img = Img::new();
    let t = BASE + 0x6000;
    table(&mut img, t, &[func(0x1000, 0x1100, 0x6101)]);
    table(&mut img, BASE + 0x6100, &[func(0x1000, 0x1100, 0x8000)]);
    let got = search_table(&img.mem, t, 1, BASE, BASE + 0x1050).unwrap();
    assert_eq!(got, Some((BASE + 0x6100, func(0x1000, 0x1100, 0x8000))));
}

fn inverted(img: &mut Img, at: u64, entries: &[InvertedFunctionTableEntry], epoch: u32) {
    img.mem.put_u32(at, entries.len() as u32);
    img.mem.put_u32(at + 4, 512);
    img.mem.put_u32(at + EPOCH, epoch);
    for (i, e) in entries.iter().enumerate() {
        // Entries of 0x18 bytes from 0x10, at their Windows 10 offsets.
        let a = at + 0x10 + 0x18 * i as u64;
        img.mem.put_u64(a, e.function_table);
        img.mem.put_u64(a + 8, e.image_base);
        img.mem.put_u32(a + 16, e.size_of_image);
        img.mem.put_u32(a + 20, e.size_of_table);
    }
}

/// `Epoch`'s offset in the table.
const EPOCH: u64 = 8;

#[test]
fn the_inverted_table_finds_images_and_skips_a_busy_epoch() {
    let mut img = Img::new();
    let at = STACK + 0x8_0000;
    let e = |b: u64| InvertedFunctionTableEntry {
        function_table: b + 0x6000,
        image_base: b,
        size_of_image: 0x1_0000,
        size_of_table: 36,
    };
    let images = [e(0x10_0000), e(BASE), e(0x3000_0000)];
    inverted(&mut img, at, &images, 4);
    assert_eq!(lookup_image(&img.mem, at, BASE + 0x1234).unwrap(), Some(images[1]));
    assert_eq!(lookup_image(&img.mem, at, 0x3000_FFFF).unwrap(), Some(images[2]));
    assert_eq!(lookup_image(&img.mem, at, 0x3001_0000).unwrap(), None);
    assert_eq!(lookup_image(&img.mem, at, 0x5).unwrap(), None);
    // An odd epoch never settles: the lookup gives up instead of spinning.
    img.mem.put_u32(at + EPOCH, 5);
    assert_eq!(lookup_image(&img.mem, at, BASE + 0x1234).unwrap(), None);
    // A size past the maximum is clamped, not trusted.
    img.mem.put_u32(at + EPOCH, 6);
    img.mem.put_u32(at, u32::MAX);
    assert!(lookup_image(&img.mem, at, BASE + 0x1234).is_ok());
}

#[test]
fn read_context_reads_the_windows_layout() {
    let mut mem = Mem::default();
    mem.map(STACK, 0x1000);
    let at = STACK + 0x100;
    mem.put_u64(at + offset_of!(Context, rsp) as u64, 0x1234);
    mem.put_u64(at + offset_of!(Context, rip) as u64, 0x5678);
    mem.put_u64(at + (XMM0 + 15 * 16) as u64, 0xABCD);
    let mut c = Context::default();
    assert_eq!(read_context(&mem, at, &mut c), Ok(()));
    assert_eq!((c.reg(RSP), c.rip, c.xmm(15)), (0x1234, 0x5678, 0xABCD));
    let before = c;
    assert_eq!(read_context(&mem, STACK + 0xF00, &mut c), Err(Error::Fault(STACK + 0xF00)));
    assert_eq!(c, before, "a failed read leaves the context alone");
    assert_eq!(core::mem::align_of::<Context>(), 16);
}

/// `Xmm0` in a `CONTEXT`: the union's `FltSave.XmmRegisters[0]`.
const XMM0: usize = offset_of!(Context, flt_save) + offset_of!(nt_types::abi::XmmSaveArea32, xmm_registers);

/// ntdll's `minwine_consolidate` (D168): the codes `llvm-readobj --unwind`
/// shows for it, each register's slot inside the CONTEXT copy at RSP +
/// 0x20, then the allocation and the machine frame. Unwinding it gives the
/// target context's callee-saved registers, RIP and RSP.
#[test]
fn the_consolidation_frame_unwinds_to_the_target_context() {
    let mut img = Img::new();
    let at = 0x15;
    let mut codes = Vec::new();
    for x in (6..16u8).rev() {
        codes.push(code(at, UWOP_SAVE_XMM128, x));
        codes.push(((0x20 + XMM0 + 16 * x as usize) / 16) as u16);
    }
    let regs: [(u8, usize); 8] = [
        (15, offset_of!(Context, r15)),
        (14, offset_of!(Context, r14)),
        (13, offset_of!(Context, r13)),
        (12, offset_of!(Context, r12)),
        (7, offset_of!(Context, rdi)),
        (6, offset_of!(Context, rsi)),
        (5, offset_of!(Context, rbp)),
        (3, offset_of!(Context, rbx)),
    ];
    for (r, off) in regs {
        codes.push(code(at, UWOP_SAVE_NONVOL, r));
        codes.push(((0x20 + off) / 8) as u16);
    }
    codes.push(code(at, UWOP_ALLOC_LARGE, 0));
    codes.push(0x4F8 / 8);
    codes.push(code(0x0E, UWOP_PUSH_MACHFRAME, 0));
    let f = func(0x1000, 0x1058, img.info(0, 0x15, 0, &codes, &[]));
    let sp = STACK + 0x4000;
    let copy = sp + 0x20;
    for (r, off) in regs {
        img.mem.put_u64(copy + off as u64, 0x1100 + r as u64);
    }
    for x in 6..16u64 {
        img.mem.put_u64(copy + XMM0 as u64 + 16 * x, 0x2200 + x);
        img.mem.put_u64(copy + XMM0 as u64 + 16 * x + 8, 0x3300 + x);
    }
    img.mem.put_u64(sp + 0x4F8, BASE + 0x2345);
    img.mem.put_u64(sp + 0x4F8 + 0x18, STACK + 0x9000);
    // The PC: the return address of the callback's call, past the prologue.
    img.mem.put(BASE + 0x1040, &[0x48, 0x89, 0xDC]);
    let mut c = ctx_at(BASE + 0x1040, sp);
    let u = virtual_unwind(&img.mem, UNW_FLAG_UHANDLER, BASE, c.rip, f, &mut c, None).unwrap();
    assert!(u.machine_frame);
    assert_eq!((c.rip, c.rsp), (BASE + 0x2345, STACK + 0x9000));
    for (r, _) in regs {
        assert_eq!(c.reg(r as usize), 0x1100 + r as u64, "register {r}");
    }
    for x in 6..16usize {
        assert_eq!(c.xmm(x), (0x3300 + x as u128) << 64 | (0x2200 + x as u128), "xmm{x}");
    }
}
