use super::*;

extern crate std;
use std::string::String;
use std::vec::Vec;

use pe_core::image::{ImageDosHeader, ImageFileHeader, ImageNtHeaders64, ImageOptionalHeader64, ImageSectionHeader};

use crate::unwind::tests::{BASE, Img, Mem, STACK, STACK_SIZE, code};

/// The loader data, a TEB and a PEB, in one region.
const LDR: u64 = 0x3000_0000;
const ENTRY: u64 = LDR + 0x100;
const NAME: u64 = LDR + 0x800;
const TEB: u64 = LDR + 0x2000;
const PEB: u64 = LDR + 0x5000;
const TABLE: u64 = BASE + 0x6000;
const SP0: u64 = STACK + 0x1000;
const SP1: u64 = SP0 + 0x30;
const SP2: u64 = SP1 + 0x30;
const HOST: u64 = 0x7FFF_0000_0000;
const NT: u64 = BASE + 0x80;

/// `test.exe` at [`BASE`]: PE32+ headers with one executable section
/// (0x1000..0x2000) and an exception directory at [`TABLE`] for F1, F2
/// and F3 at 0x1000, 0x1100, 0x1200 (`sub rsp, 0x28` each). F1 at 0x1008
/// was called by F2, called by F3, called from host code. The module is
/// the only entry of the load-order list at [`LDR`].
fn process() -> Mem {
    let mut img = Img::new();
    let mut entries = Vec::new();
    for i in 0..3u32 {
        let start = 0x1000 + 0x100 * i;
        img.mem.put(BASE + u64::from(start), &[0x48, 0x83, 0xEC, 0x28]);
        let rva = img.info(0, 4, 0, &[code(4, 2, 4)], &[]);
        entries.push((start, start + 0x100, rva));
    }
    let mut m = img.mem;
    for (i, (b, e, u)) in entries.iter().enumerate() {
        let at = TABLE + 12 * i as u64;
        m.put_u32(at, *b);
        m.put_u32(at + 4, *e);
        m.put_u32(at + 8, *u);
    }
    // The headers.
    m.put(BASE + offset_of!(ImageDosHeader, e_magic) as u64, &IMAGE_DOS_SIGNATURE.to_le_bytes());
    m.put_u32(BASE + offset_of!(ImageDosHeader, e_lfanew) as u64, (NT - BASE) as u32);
    m.put_u32(NT, IMAGE_NT_SIGNATURE);
    let file = NT + offset_of!(ImageNtHeaders64, file_header) as u64;
    m.put(file + offset_of!(ImageFileHeader, number_of_sections) as u64, &1u16.to_le_bytes());
    m.put(file + offset_of!(ImageFileHeader, size_of_optional_header) as u64, &240u16.to_le_bytes());
    let opt = NT + offset_of!(ImageNtHeaders64, optional_header) as u64;
    m.put(opt + offset_of!(ImageOptionalHeader64, magic) as u64, &IMAGE_NT_OPTIONAL_HDR64_MAGIC.to_le_bytes());
    m.put_u32(opt + offset_of!(ImageOptionalHeader64, number_of_rva_and_sizes) as u64, 16);
    let dir = opt + offset_of!(ImageOptionalHeader64, data_directory) as u64 + 8 * 3;
    m.put_u32(dir, (TABLE - BASE) as u32);
    m.put_u32(dir + 4, 12 * entries.len() as u32);
    let sec = opt + 240;
    m.put_u32(sec + offset_of!(ImageSectionHeader, virtual_size) as u64, 0x1000);
    m.put_u32(sec + offset_of!(ImageSectionHeader, virtual_address) as u64, 0x1000);
    m.put_u32(sec + offset_of!(ImageSectionHeader, characteristics) as u64, 0x6000_0020);
    // The loader data: one entry, `test.exe`.
    m.map(LDR, 0x1_0000);
    let head = LDR + offset_of!(PebLdrData, in_load_order_module_list) as u64;
    m.put_u64(head, ENTRY);
    m.put_u64(ENTRY, head);
    m.put_u64(ENTRY + offset_of!(LdrDataTableEntry, dll_base) as u64, BASE);
    m.put_u32(ENTRY + offset_of!(LdrDataTableEntry, size_of_image) as u64, 0x1_0000);
    let name: Vec<u8> = "test.exe".encode_utf16().flat_map(u16::to_le_bytes).collect();
    m.put(NAME, &name);
    let us = ENTRY + offset_of!(LdrDataTableEntry, base_dll_name) as u64;
    m.put(us + offset_of!(UnicodeString, length) as u64, &(name.len() as u16).to_le_bytes());
    m.put_u64(us + offset_of!(UnicodeString, buffer) as u64, NAME);
    // The stack.
    m.put_u64(SP0 + 0x28, BASE + 0x1108);
    m.put_u64(SP1 + 0x28, BASE + 0x1208);
    m.put_u64(SP2 + 0x28, HOST);
    m
}

fn ctx(rip: u64, rsp: u64) -> Context {
    Context { rip, rsp, ..Context::default() }
}

/// The report's lines for `c`, with the stack's base `stack_base`.
fn lines(m: &Mem, c: &Context, stack_base: u64) -> Vec<String> {
    let find = |pc: u64| lookup(m, LDR, pc);
    let module = |a: u64| module_at(m, LDR, a);
    let p = Process { mem: m, lookup: &find, module: &module, stack_base };
    let mut out = Vec::new();
    report(&p, c, &mut |l| out.push(String::from_utf8(l.to_vec()).unwrap()));
    out
}

fn frames(lines: &[String]) -> Vec<&str> {
    lines.iter().filter(|l| l.starts_with(" #")).map(String::as_str).collect()
}

fn ended(lines: &[String]) -> &str {
    lines.iter().find(|l| l.starts_with(" walk ended: ")).expect("an end line")
}

#[test]
fn the_report_names_each_frame_by_module_and_offset() {
    let m = process();
    let mut c = ctx(BASE + 0x1008, SP0);
    c.rax = 0x1234;
    c.r15 = 0xFFFF_0000_0000_0001;
    c.eflags = 0x246;
    let l = lines(&m, &c, STACK + STACK_SIZE as u64);
    assert_eq!(l[0], "guest context and call stack (D843):");
    assert!(l[1].starts_with(" rax=0x0000000000001234 rcx=0x0000000000000000"), "{}", l[1]);
    assert!(l[4].ends_with("r15=0xFFFF000000000001"), "{}", l[4]);
    assert_eq!(l[5], " rip=0x0000000010001008 eflags=0x00000246");
    assert_eq!(
        frames(&l),
        [" #0 test.exe+0x1008 (0x10001008)", " #1 test.exe+0x1108 (0x10001108)", " #2 test.exe+0x1208 (0x10001208)"]
    );
    assert_eq!(ended(&l), " walk ended: host code (the thread's start)");
    assert!(!l.iter().any(|l| l.contains("scan")), "a complete walk has no scan");
}

#[test]
fn a_call_through_null_is_a_leaf_outside_every_module() {
    let mut m = process();
    m.put_u64(SP0 - 8, BASE + 0x1008);
    let l = lines(&m, &ctx(0, SP0 - 8), 0);
    assert_eq!(frames(&l)[..2], [" #0 ? (0x0)", " #1 test.exe+0x1008 (0x10001008)"]);
    assert_eq!(frames(&l).len(), 4);
}

#[test]
fn an_unmapped_stack_ends_the_walk_and_the_scan_gracefully() {
    let m = process();
    let rsp = 0x5000_0000;
    let l = lines(&m, &ctx(BASE + 0x1008, rsp), 0);
    assert_eq!(frames(&l), [" #0 test.exe+0x1008 (0x10001008)"]);
    assert_eq!(ended(&l), " walk ended: unwinding failed: unreadable memory at 0x50000028");
    assert_eq!(
        l[l.len() - 2],
        " stack scan from rsp=0x50000000 (heuristic: words pointing into loaded code, not frames):"
    );
    assert_eq!(l[l.len() - 1], " scan found nothing");
    // A stack pointer at the top of the address space wraps nothing.
    let l = lines(&m, &ctx(0, u64::MAX - 3), 0);
    assert_eq!(l.last().unwrap(), " scan found nothing");
}

#[test]
fn bad_unwind_data_falls_back_to_a_scan_of_code_addresses() {
    let mut m = process();
    // F2's unwind info gets version 7.
    let f2_info = BASE + u64::from(m.get_u32(TABLE + 12 + 8));
    m.put(f2_info, &[7]);
    // Words that are not code: the image's headers and its exception
    // directory (inside the module, outside its executable section), a host
    // address, a stack address.
    m.put_u64(SP1, BASE + 0x80);
    m.put_u64(SP1 + 8, TABLE);
    m.put_u64(SP1 + 0x10, HOST);
    m.put_u64(SP1 + 0x18, SP0);
    let l = lines(&m, &ctx(BASE + 0x1008, SP0), STACK + STACK_SIZE as u64);
    assert_eq!(frames(&l), [" #0 test.exe+0x1008 (0x10001008)", " #1 test.exe+0x1108 (0x10001108)"]);
    assert_eq!(ended(&l), " walk ended: unwinding failed: bad unwind data");
    let scan: Vec<&str> = l.iter().filter(|l| l.starts_with(" scan rsp+")).map(String::as_str).collect();
    assert_eq!(scan, [" scan rsp+0x28: test.exe+0x1208 (0x10001208)"]);
}

#[test]
fn the_stack_base_and_the_frame_limit_end_the_walk() {
    let m = process();
    let l = lines(&m, &ctx(BASE + 0x1008, SP0), SP2);
    assert_eq!(frames(&l).len(), 2);
    assert_eq!(ended(&l), " walk ended: the stack's base");
    // A leaf (no unwind data at 0x1800) that returns to itself forever.
    let mut m = process();
    let leaf = BASE + 0x1800;
    for i in 0..(2 * MAX_FRAMES as u64) {
        m.put_u64(SP0 + 8 * i, leaf);
    }
    let l = lines(&m, &ctx(leaf, SP0), 0);
    assert_eq!(frames(&l).len(), MAX_FRAMES);
    assert_eq!(ended(&l), " walk ended: 64 frames, the most shown");
    // A return address of 0 ends it too.
    let mut m = process();
    m.put_u64(SP0 + 0x28, 0);
    let l = lines(&m, &ctx(BASE + 0x1008, SP0), 0);
    assert_eq!(ended(&l), " walk ended: a zero return address");
}

#[test]
fn a_frame_that_does_not_move_the_stack_ends_the_walk() {
    let mut m = process();
    // F1 with a frame register (RBP, offset 0) whose value is below RSP.
    let info = img_info_with_frame(&mut m);
    m.put_u32(TABLE + 8, info);
    let mut c = ctx(BASE + 0x1008, SP0);
    c.rbp = SP0 - 0x100;
    m.put_u64(SP0 - 0x100, BASE + 0x1108);
    let l = lines(&m, &c, 0);
    assert_eq!(ended(&l), " walk ended: unwinding failed: the stack did not grow");
}

/// Unwind info with RBP as the frame register and `UWOP_SET_FPREG`, at
/// RVA 0x9000.
fn img_info_with_frame(m: &mut Mem) -> u32 {
    let rva = 0x9000u32;
    let codes = code(1, 3, 0).to_le_bytes();
    m.put(BASE + u64::from(rva), &[1, 1, 1, 5, codes[0], codes[1], 0, 0]);
    rva
}

#[test]
fn a_corrupt_module_list_ends_the_lookup() {
    let mut m = process();
    assert_eq!(
        module_at(&m, LDR, BASE + 0x10).map(|x| (x.base, x.size, x.name().to_vec())),
        Some((BASE, 0x1_0000, b"test.exe".to_vec()))
    );
    assert_eq!(module_at(&m, LDR, HOST), None);
    assert_eq!(module_at(&m, 0, BASE), None);
    // A name that cannot be read is empty, and prints as `?`.
    let us = ENTRY + offset_of!(LdrDataTableEntry, base_dll_name) as u64;
    m.put_u64(us + offset_of!(UnicodeString, buffer) as u64, 0x6000_0000);
    assert_eq!(module_at(&m, LDR, BASE).unwrap().name(), b"");
    let l = lines(&m, &ctx(BASE + 0x1008, SP0), 0);
    assert_eq!(frames(&l)[0], " #0 ?+0x1008 (0x10001008)");
    // A list that loops on itself, and one that leads off the map.
    m.put_u64(ENTRY, ENTRY);
    assert_eq!(module_at(&m, LDR, HOST), None);
    m.put_u64(ENTRY, 0x6000_0000);
    assert_eq!(module_at(&m, LDR, HOST), None);
    assert_eq!(lookup(&m, LDR, HOST), Ok(Lookup::Outside));
    assert_eq!(lookup(&m, LDR, 0x10), Ok(Lookup::Leaf));
}

#[test]
fn code_is_an_executable_section_of_the_image() {
    let m = process();
    let module = module_at(&m, LDR, BASE).unwrap();
    assert!(in_code(&m, &module, BASE + 0x1000));
    assert!(in_code(&m, &module, BASE + 0x1FFF));
    assert!(!in_code(&m, &module, BASE + 0x2000));
    assert!(!in_code(&m, &module, BASE));
    assert!(!in_code(&m, &module, BASE - 1));
    let headless = Module { base: STACK, size: 0x1000, ..module };
    assert!(!in_code(&m, &headless, STACK + 8));
}

#[test]
fn a_thread_is_found_from_its_teb() {
    let mut m = process();
    m.put_u64(TEB + offset_of!(Teb, stack_base) as u64, STACK + STACK_SIZE as u64);
    m.put_u64(TEB + offset_of!(Teb, process_environment_block) as u64, PEB);
    m.put_u64(PEB + offset_of!(Peb, ldr) as u64, LDR);
    assert_eq!(thread_of(&m, TEB), (STACK + STACK_SIZE as u64, LDR));
    assert_eq!(thread_of(&m, 0x6000_0000), (0, 0));
}

#[test]
fn lines_format_numbers_and_cut_at_capacity() {
    let mut l = Line::new();
    l.hex(0, 1).push(b" ").hex(0xAB, 4).push(b" ").dec(0).push(b" ").dec(1234).push(b" ").hex(u64::MAX, 16);
    assert_eq!(l.as_bytes(), b"0x0 0x00AB 0 1234 0xFFFFFFFFFFFFFFFF");
    let mut l = Line::new();
    for _ in 0..100 {
        l.push(b"abc");
    }
    assert_eq!(l.as_bytes().len(), 192);
}
