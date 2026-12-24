use super::*;

extern crate std;
use std::string::String;
use std::vec::Vec;

use core::mem::offset_of;
use pe_core::image::{
    IMAGE_DOS_SIGNATURE, IMAGE_NT_OPTIONAL_HDR32_MAGIC, IMAGE_NT_SIGNATURE, ImageDosHeader, ImageFileHeader,
    ImageNtHeaders32, ImageOptionalHeader32, ImageSectionHeader,
};

use crate::unwind::tests::{BASE, Mem, STACK, STACK_SIZE};

const LDR: u64 = 0x3000_0000;
const ENTRY: u64 = LDR + 0x100;
const NAME: u64 = LDR + 0x800;
const TEB: u64 = LDR + 0x2000;
const PEB: u64 = LDR + 0x5000;
const ESP0: u64 = STACK + 0x1000;
const EBP0: u64 = ESP0 + 0x20;
const EBP1: u64 = EBP0 + 0x20;
const END: u64 = STACK + STACK_SIZE as u64;

/// `test.exe` at [`BASE`], a PE32 image with one executable section
/// (0x1000..0x2000), the only entry of the 32-bit loader data; a TEB and a
/// PEB; and a stack where 0x1008 was called from 0x1108, by 0x1208, by a
/// frame without a return address.
fn process() -> Mem {
    let mut m = Mem::default();
    m.map(BASE, 0x1_0000);
    m.map(STACK, STACK_SIZE);
    m.map(LDR, 0x1_0000);
    let nt = BASE + 0x80;
    m.put(BASE + offset_of!(ImageDosHeader, e_magic) as u64, &IMAGE_DOS_SIGNATURE.to_le_bytes());
    m.put_u32(BASE + offset_of!(ImageDosHeader, e_lfanew) as u64, 0x80);
    m.put_u32(nt, IMAGE_NT_SIGNATURE);
    let file = nt + offset_of!(ImageNtHeaders32, file_header) as u64;
    m.put(file + offset_of!(ImageFileHeader, number_of_sections) as u64, &1u16.to_le_bytes());
    m.put(file + offset_of!(ImageFileHeader, size_of_optional_header) as u64, &224u16.to_le_bytes());
    let opt = nt + offset_of!(ImageNtHeaders32, optional_header) as u64;
    m.put(opt + offset_of!(ImageOptionalHeader32, magic) as u64, &IMAGE_NT_OPTIONAL_HDR32_MAGIC.to_le_bytes());
    let sec = opt + 224;
    m.put_u32(sec + offset_of!(ImageSectionHeader, virtual_size) as u64, 0x1000);
    m.put_u32(sec + offset_of!(ImageSectionHeader, virtual_address) as u64, 0x1000);
    m.put_u32(sec + offset_of!(ImageSectionHeader, characteristics) as u64, 0x6000_0020);

    let head = LDR + at!(PebLdrData, in_load_order_module_list);
    m.put_u32(head, ENTRY as u32);
    m.put_u32(ENTRY, head as u32);
    m.put_u32(ENTRY + at!(LdrDataTableEntry, dll_base), BASE as u32);
    m.put_u32(ENTRY + at!(LdrDataTableEntry, size_of_image), 0x1_0000);
    let name: Vec<u8> = "test.exe".encode_utf16().flat_map(u16::to_le_bytes).collect();
    m.put(NAME, &name);
    let us = ENTRY + at!(LdrDataTableEntry, base_dll_name);
    m.put(us, &(name.len() as u16).to_le_bytes());
    m.put_u32(us + UNICODE_STRING_BUFFER, NAME as u32);

    m.put_u32(EBP0, EBP1 as u32);
    m.put_u32(EBP0 + 4, BASE as u32 + 0x1108);
    m.put_u32(EBP1, EBP1 as u32 + 0x20);
    m.put_u32(EBP1 + 4, BASE as u32 + 0x1208);
    m
}

fn regs(eip: u64, ebp: u64) -> Regs {
    let mut r = Regs { eip: eip as u32, eflags: 0x246, ..Regs::default() };
    r.gpr[ESP] = ESP0 as u32;
    r.gpr[EBP] = ebp as u32;
    r
}

fn lines(m: &Mem, r: &Regs, stack_base: u64) -> Vec<String> {
    let mut out = Vec::new();
    report(m, &|a| module_at(m, LDR, a), stack_base, r, &mut |l| out.push(String::from_utf8(l.to_vec()).unwrap()));
    out
}

fn starting<'a>(l: &'a [String], with: &str) -> Vec<&'a str> {
    l.iter().filter(|l| l.starts_with(with)).map(String::as_str).collect()
}

#[test]
fn the_report_names_the_registers_and_each_saved_ebp() {
    let l = lines(&process(), &regs(BASE + 0x1008, EBP0), END);
    assert_eq!(l[0], "32-bit guest context and call stack (D843, D1125):");
    assert!(l[1].starts_with(" eax=0x00000000 ecx=0x00000000"), "{}", l[1]);
    assert_eq!(l[3], " eip=0x10001008 eflags=0x00000246");
    assert_eq!(
        starting(&l, " #"),
        [" #0 test.exe+0x1008 (0x10001008)", " #1 test.exe+0x1108 (0x10001108)", " #2 test.exe+0x1208 (0x10001208)"]
    );
    assert_eq!(starting(&l, " walk"), [" walk by saved EBPs ended: a zero return address"]);
    // The return addresses, and not the saved EBPs beside them.
    assert_eq!(
        starting(&l, " scan esp"),
        [" scan esp+0x24: test.exe+0x1108 (0x10001108)", " scan esp+0x44: test.exe+0x1208 (0x10001208)"]
    );
}

#[test]
fn a_walk_ends_at_the_base_at_bad_memory_and_where_the_stack_does_not_grow() {
    let mut m = process();
    let end = |m: &Mem, ebp: u64, base: u64| {
        let l = lines(m, &regs(0, ebp), base);
        String::from(starting(&l, " walk")[0].rsplit(": ").next().unwrap())
    };
    assert_eq!(end(&m, END - 4, END), "the stack's base");
    assert_eq!(end(&m, END + 0x1000, 0), "unreadable memory");
    assert_eq!(end(&m, ESP0 - 8, END), "the stack did not grow");
    assert_eq!(end(&m, 0, END), "the stack did not grow");
    // A frame that names itself.
    m.put_u32(EBP1, EBP1 as u32);
    assert_eq!(end(&m, EBP0, END), "the stack did not grow");
}

#[test]
fn a_function_without_a_frame_is_found_by_the_scan() {
    let mut m = process();
    m.put_u32(ESP0, BASE as u32 + 0x1010);
    // A word into the headers is no code.
    m.put_u32(ESP0 + 4, BASE as u32 + 0x10);
    let l = lines(&m, &regs(0, 0x1234_5678), END);
    assert_eq!(starting(&l, " #"), [" #0 ? (0x0)"]);
    assert_eq!(starting(&l, " scan esp")[0], " scan esp+0x0: test.exe+0x1010 (0x10001010)");
    assert_eq!(starting(&l, " scan esp").len(), 3);
}

#[test]
fn the_thread_names_its_stack_and_loader_data() {
    let mut m = process();
    assert_eq!(thread_of(&m, TEB), (0, 0));
    m.put_u32(TEB + at!(Teb, stack_base), END as u32);
    m.put_u32(TEB + at!(Teb, process_environment_block), PEB as u32);
    m.put_u32(PEB + at!(Peb, ldr), LDR as u32);
    assert_eq!(thread_of(&m, TEB), (END, LDR));
    assert_eq!(thread_of(&m, 0x7000_0000), (0, 0));
}

#[test]
fn a_broken_module_list_finds_nothing() {
    let mut m = process();
    assert_eq!(module_at(&m, 0, BASE), None);
    assert_eq!(module_at(&m, LDR, BASE + 0x1_0000), None);
    m.put_u32(LDR + at!(PebLdrData, in_load_order_module_list), 0x7000_0000);
    assert_eq!(module_at(&m, LDR, BASE), None);
}
