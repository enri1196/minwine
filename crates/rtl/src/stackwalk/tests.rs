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

// ------------------------------------------------------------ D853

/// The export directory at RVA 0xC000 of [`process`]'s image: `First` at
/// F1 (0x1000), `Second` at F2 (0x1100), `Data` at 0x800 (outside the
/// executable section), and a name whose ordinal is past the functions.
fn with_exports(m: &mut Mem) {
    const DIR: u64 = BASE + 0xC000;
    let opt = NT + offset_of!(ImageNtHeaders64, optional_header) as u64;
    let dir = opt + offset_of!(ImageOptionalHeader64, data_directory) as u64;
    m.put_u32(dir, 0xC000);
    m.put_u32(dir + 4, 0x400);
    let field = |f: usize| DIR + f as u64;
    m.put_u32(field(offset_of!(ImageExportDirectory, number_of_functions)), 3);
    m.put_u32(field(offset_of!(ImageExportDirectory, number_of_names)), 4);
    m.put_u32(field(offset_of!(ImageExportDirectory, address_of_functions)), 0xC100);
    m.put_u32(field(offset_of!(ImageExportDirectory, address_of_names)), 0xC140);
    m.put_u32(field(offset_of!(ImageExportDirectory, address_of_name_ordinals)), 0xC180);
    for (i, f) in [0x1000u32, 0x1100, 0x800].into_iter().enumerate() {
        m.put_u32(BASE + 0xC100 + 4 * i as u64, f);
    }
    for (i, (ordinal, name)) in [(0u16, "First"), (1, "Second"), (2, "Data"), (7, "Past")].into_iter().enumerate() {
        let at = 0xC200 + 0x20 * i as u32;
        m.put(BASE + u64::from(at), name.as_bytes());
        m.put_u32(BASE + 0xC140 + 4 * i as u64, at);
        m.put(BASE + 0xC180 + 2 * i as u64, &ordinal.to_le_bytes());
    }
}

/// The exit report's lines for `c`, without `skip` frames.
fn exit_lines(m: &Mem, c: &Context, status: u32, skip: usize) -> Vec<String> {
    let find = |pc: u64| lookup(m, LDR, pc);
    let module = |a: u64| module_at(m, LDR, a);
    let p = Process { mem: m, lookup: &find, module: &module, stack_base: 0 };
    let mut out = Vec::new();
    exit_report(&p, c, status, skip, &mut |l| out.push(String::from_utf8(l.to_vec()).unwrap()));
    out
}

#[test]
fn the_exit_report_is_wanted_for_a_non_zero_status_under_the_flag_only() {
    let on = KuserSharedDataPage::EXIT_STACK;
    assert!(exit_report_wanted(on, 3));
    assert!(exit_report_wanted(on | 0x10, 0xFFFF_7001));
    assert!(!exit_report_wanted(on, 0), "an exit with 0 is the ordinary end");
    assert!(!exit_report_wanted(0, 3), "off without the variable");
    assert!(!exit_report_wanted(0x10, 3));
}

#[test]
fn the_exit_report_skips_its_own_frames_and_names_the_nearest_export() {
    let mut m = process();
    with_exports(&mut m);
    let l = exit_lines(&m, &ctx(BASE + 0x1008, SP0), 0xFFFF_7001, 1);
    assert_eq!(
        l,
        [
            "process exits with status 0xFFFF7001 (MINWINE_EXIT_STACK, D853):",
            " #0 test.exe+0x1108 (0x10001108) test.exe!Second+0x8",
            " #1 test.exe+0x1208 (0x10001208)",
            " walk ended: host code (the thread's start)",
        ]
    );
    // F3 (0x1200) is not exported: its unwind entry starts after `Second`,
    // so the frame gets no name. Chained to F1's entry, F3 is part of F1,
    // which starts at 0x1000: the nearest export from there is `Second`.
    let chained = 0xA000u32;
    m.put(BASE + u64::from(chained), &[1 | (UNW_FLAG_CHAININFO as u8) << 3, 0, 0, 0]);
    m.put_u32(BASE + u64::from(chained) + 4, 0x1000);
    m.put_u32(BASE + u64::from(chained) + 8, 0x1100);
    m.put_u32(BASE + u64::from(chained) + 12, m.get_u32(TABLE + 8));
    m.put_u32(TABLE + 2 * 12 + 8, chained);
    let l = exit_lines(&m, &ctx(BASE + 0x1008, SP0), 1, 1);
    assert_eq!(l[2], " #1 test.exe+0x1208 (0x10001208) test.exe!Second+0x108");
    let find = |pc: u64| lookup(&m, LDR, pc);
    assert_eq!(function_start(&m, &find, BASE + 0x1207), Some(BASE + 0x1000));
    // Without exports, module+offset only; a status is printed with 8 digits.
    let l = exit_lines(&process(), &ctx(BASE + 0x1008, SP0), 3, 0);
    assert_eq!(l[0], "process exits with status 0x00000003 (MINWINE_EXIT_STACK, D853):");
    assert_eq!(l[1], " #0 test.exe+0x1008 (0x10001008)");
    // Skipping every frame leaves the end line.
    let l = exit_lines(&process(), &ctx(BASE + 0x1008, SP0), 3, 5);
    assert_eq!(l[1..], [" walk ended: host code (the thread's start)"]);
}

#[test]
fn the_nearest_export_is_in_the_same_executable_section() {
    let mut m = process();
    with_exports(&mut m);
    let module = module_at(&m, LDR, BASE).unwrap();
    let named = |addr: u64| {
        nearest_export(&m, &module, addr, None)
            .map(|(name, n, off)| (String::from_utf8(name[..n].to_vec()).unwrap(), off))
    };
    assert_eq!(named(BASE + 0x1000), Some(("First".into(), 0)));
    assert_eq!(named(BASE + 0x10FF), Some(("First".into(), 0xFF)));
    assert_eq!(named(BASE + 0x1FFF), Some(("Second".into(), 0xEFF)));
    assert_eq!(named(BASE + 0x900), None, "Data is not code, and 0x900 is no code either");
    assert_eq!(named(BASE + 0x2000), None, "past the executable section");
    assert_eq!(named(BASE - 1), None);
    // Not below the start of the function holding the address.
    assert_eq!(nearest_export(&m, &module, BASE + 0x1208, Some(BASE + 0x1200)), None);
    let (_, _, off) = nearest_export(&m, &module, BASE + 0x1108, Some(BASE + 0x1100)).unwrap();
    assert_eq!(off, 8);
    let find = |pc: u64| lookup(&m, LDR, pc);
    assert_eq!(function_start(&m, &find, BASE + 0x1208), Some(BASE + 0x1200));
    assert_eq!(function_start(&m, &find, BASE + 0x1800), None, "a leaf");
    assert_eq!(function_start(&m, &find, HOST), None);
    // A long name is cut, a byte that is not printable shows as `?`.
    let long = [b'x'; 100];
    m.put(BASE + 0xC220, &long);
    m.put(BASE + 0xC221, &[0x01]);
    let (name, n, _) = nearest_export(&m, &module, BASE + 0x1100, None).unwrap();
    assert_eq!(n, MAX_NAME);
    assert_eq!(&name[..3], b"x?x");
}

#[test]
fn a_corrupt_export_directory_names_nothing() {
    let mut m = process();
    with_exports(&mut m);
    let module = module_at(&m, LDR, BASE).unwrap();
    // More names than the arrays hold: the read past the image ends it.
    m.put_u32(BASE + 0xC000 + offset_of!(ImageExportDirectory, number_of_names) as u64, u32::MAX);
    m.put_u32(BASE + 0xC000 + offset_of!(ImageExportDirectory, address_of_name_ordinals) as u64, 0xFFF0);
    assert_eq!(nearest_export(&m, &module, BASE + 0x1100, None), None);
    // A directory too small, or none.
    let mut m = process();
    with_exports(&mut m);
    let opt = NT + offset_of!(ImageNtHeaders64, optional_header) as u64;
    let dir = opt + offset_of!(ImageOptionalHeader64, data_directory) as u64;
    m.put_u32(dir + 4, 8);
    assert_eq!(nearest_export(&m, &module, BASE + 0x1100, None), None);
    m.put_u32(dir, 0);
    assert_eq!(nearest_export(&m, &module, BASE + 0x1100, None), None);
}

// ------------------------------------------------------------ D854

/// An `EXCEPTION_POINTERS`, its record and its context, in [`LDR`]'s region.
const POINTERS: u64 = LDR + 0x8000;
const RECORD: u64 = LDR + 0x8100;
const CONTEXT: u64 = LDR + 0x8200;

/// [`POINTERS`] to `r` at [`RECORD`] and `c` at [`CONTEXT`].
fn with_exception(m: &mut Mem, r: &ExceptionRecord, c: &Context) {
    m.put_u64(POINTERS, RECORD);
    m.put_u64(POINTERS + 8, CONTEXT);
    let mut b = [0u8; size_of::<ExceptionRecord>()];
    r.write_to(&mut b);
    m.put(RECORD, &b);
    let mut b = [0u8; size_of::<Context>()];
    c.write_to(&mut b);
    m.put(CONTEXT, &b);
}

/// The filter report's lines for the `EXCEPTION_POINTERS` at `pointers`.
fn filter_lines(m: &Mem, pointers: u64) -> Vec<String> {
    let find = |pc: u64| lookup(m, LDR, pc);
    let module = |a: u64| module_at(m, LDR, a);
    let p = Process { mem: m, lookup: &find, module: &module, stack_base: STACK + STACK_SIZE as u64 };
    let mut out = Vec::new();
    filter_report(&p, pointers, &mut |l| out.push(String::from_utf8(l.to_vec()).unwrap()));
    out
}

#[test]
fn the_filter_report_is_wanted_under_the_exit_stack_flag_only() {
    let on = KuserSharedDataPage::EXIT_STACK;
    assert!(filter_report_wanted(on));
    assert!(filter_report_wanted(on | 0x10));
    assert!(!filter_report_wanted(0), "off without the variable");
    assert!(!filter_report_wanted(0x10));
}

#[test]
fn the_filter_report_prints_the_record_then_the_context_and_its_frames() {
    let mut m = process();
    with_exports(&mut m);
    let mut r = ExceptionRecord {
        exception_code: 0xE000_1234,
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        exception_address: BASE + 0x1104,
        number_parameters: 5,
        ..ExceptionRecord::default()
    };
    r.exception_information[..5].copy_from_slice(&[1, 2, 3, 4, 0xFFFF_0000_0000_0005]);
    let mut c = ctx(BASE + 0x1008, SP0);
    c.r12 = 0x0123_4567_89AB_CDEF;
    with_exception(&mut m, &r, &c);
    let l = filter_lines(&m, POINTERS);
    assert_eq!(
        l[..5],
        [
            "exception 0xE0001234 reaches UnhandledExceptionFilter (MINWINE_EXIT_STACK, D854):",
            " flags=0x00000001 address=test.exe+0x1104 (0x10001104) test.exe!Second+0x4",
            " parameters: 5",
            " [0]=0x0000000000000001 [1]=0x0000000000000002 [2]=0x0000000000000003 [3]=0x0000000000000004",
            " [4]=0xFFFF000000000005",
        ]
    );
    // Then D843's report of the context: its registers and frames.
    assert_eq!(l[5], "guest context and call stack (D843):");
    assert!(l[9].starts_with(" r12=0x0123456789ABCDEF"), "{}", l[9]);
    assert_eq!(l[10], " rip=0x0000000010001008 eflags=0x00000000");
    assert_eq!(
        frames(&l),
        [" #0 test.exe+0x1008 (0x10001008)", " #1 test.exe+0x1108 (0x10001108)", " #2 test.exe+0x1208 (0x10001208)"]
    );
    assert_eq!(ended(&l), " walk ended: host code (the thread's start)");
}

#[test]
fn the_filter_report_bounds_the_parameters_and_names_a_chained_record() {
    let mut m = process();
    let r = ExceptionRecord {
        exception_code: 0x8000_0003,
        exception_record: 0x1234_5000,
        exception_address: HOST,
        number_parameters: 20,
        exception_information: [7; 15],
        ..ExceptionRecord::default()
    };
    with_exception(&mut m, &r, &ctx(BASE + 0x1008, SP0));
    let l = filter_lines(&m, POINTERS);
    assert_eq!(l[0], "exception 0x80000003 reaches UnhandledExceptionFilter (MINWINE_EXIT_STACK, D854):");
    assert_eq!(l[1], " flags=0x00000000 address=? (0x7FFF00000000)");
    assert_eq!(l[2], " parameters: 20 (the first 15 shown, all a record holds)");
    assert!(
        l[6].starts_with(" [12]=0x0000000000000007 [13]=") && l[6].ends_with("[14]=0x0000000000000007"),
        "{}",
        l[6]
    );
    assert_eq!(l[7], " chained record at 0x12345000");
    assert_eq!(l[8], "guest context and call stack (D843):");
}

#[test]
fn an_unreadable_pointer_record_or_context_ends_the_filter_report() {
    let mut m = process();
    let r = ExceptionRecord { exception_code: 0xC000_0005, ..ExceptionRecord::default() };
    with_exception(&mut m, &r, &ctx(BASE + 0x1008, SP0));
    let header = "exception reaches UnhandledExceptionFilter (MINWINE_EXIT_STACK, D854):";
    assert_eq!(filter_lines(&m, 0x10), [header, " EXCEPTION_POINTERS not readable at 0x10"]);
    assert_eq!(filter_lines(&m, u64::MAX - 3), [header, " EXCEPTION_POINTERS not readable at 0xFFFFFFFFFFFFFFFC"]);
    m.put_u64(POINTERS, 0x20);
    assert_eq!(filter_lines(&m, POINTERS), [header, " exception record not readable at 0x20"]);
    m.put_u64(POINTERS, RECORD);
    m.put_u64(POINTERS + 8, 0);
    let l = filter_lines(&m, POINTERS);
    assert_eq!(l[0], "exception 0xC0000005 reaches UnhandledExceptionFilter (MINWINE_EXIT_STACK, D854):");
    assert_eq!(l[2..], [" parameters: 0", " no context record"]);
    m.put_u64(POINTERS + 8, 0x30);
    assert_eq!(filter_lines(&m, POINTERS).last().unwrap(), " context record not readable at 0x30");
}

/// D981: an image read from its headers as an inverted-table entry.
#[test]
fn an_image_entry_comes_from_the_headers() {
    let mut m = process();
    let opt = NT + offset_of!(ImageNtHeaders64, optional_header) as u64;
    let size_at = opt + offset_of!(ImageOptionalHeader64, size_of_image) as u64;
    m.put_u32(size_at, 0x1_0000);
    let e = image_entry(&m, BASE).expect("an entry");
    assert_eq!((e.image_base, e.size_of_image, e.function_table, e.size_of_table), (BASE, 0x1_0000, TABLE, 36));
    assert!(e.contains(BASE + 0x1008) && !e.contains(BASE + 0x1_0000));
    // A directory past SizeOfImage is refused.
    m.put_u32(size_at, 0x6010);
    assert_eq!(image_entry(&m, BASE), None);
    // No directory: the image without a table.
    m.put_u32(size_at, 0x1_0000);
    let dir = opt + offset_of!(ImageOptionalHeader64, data_directory) as u64 + 8 * 3;
    m.put_u32(dir, 0);
    let e = image_entry(&m, BASE).expect("an entry");
    assert_eq!((e.function_table, e.size_of_table, e.size_of_image), (0, 0, 0x1_0000));
    // Not an image: no DOS signature.
    m.put(BASE, &[0, 0]);
    assert_eq!(image_entry(&m, BASE), None);
    assert_eq!(image_entry(&m, 0x7000_0000), None, "unreadable");
}
