//! Fail-closed import thunks and synthesized modules (plan M4, §8
//! invariant 7).
//!
//! A static import the loader cannot resolve is bound to a thunk instead of
//! failing the load. Calling it reports `dll!Function` and terminates the
//! process with `STATUS_NOT_IMPLEMENTED`: each thunk loads its id into ECX
//! and jumps to a common stub, which builds a `RawCall` for the runtime's
//! private `MinwineFailClosedThunk` call on the stack and calls through the
//! gate page (D54). The call never returns. A 32-bit process has its own
//! stub ([`stub32`], D1135).
//!
//! A statically imported DLL that we do not ship, but whose name has the
//! `synth` flag in `docs/known-dlls.txt`, is synthesized: a module with a minimal PE header
//! and no exports, so every import from it becomes a thunk. `LoadLibrary`
//! never synthesizes, and `GetProcAddress` never returns a thunk.
//!
//! An absent DLL, named in `docs/absent-dlls.txt`, is a real file with no
//! exports that `cargo xtask guest-dlls` writes into System32 (D735,
//! [`pe::absent_dll_image`]): it loads like any DLL, and its imports become
//! thunks through the same missing-export path.

use core::mem::offset_of;

use nt_types::layout::GATE_PAGE;
use nt_types::{MAX_ARGS, RawCall};

/// Bytes per thunk: `mov ecx, id; jmp stub`, padded with `int3`.
pub const THUNK_SIZE: usize = 16;

/// Bytes reserved for the common stub at the start of a thunk region.
pub const STUB_SIZE: usize = 64;

/// The DLL names with a loader rule, from `docs/known-dlls.txt`: each line
/// a name (lowercase, with `.dll`) and its flags.
const KNOWN_DLLS: &str = include_str!("../../../docs/known-dlls.txt");

/// Does `docs/known-dlls.txt` give `name` the flag `flag`? The list is
/// parsed once: every bare-name `LoadLibrary` asks.
fn has_flag(name: &str, flag: &str) -> bool {
    static ROWS: std::sync::OnceLock<std::collections::HashMap<&'static str, Vec<&'static str>>> =
        std::sync::OnceLock::new();
    ROWS.get_or_init(|| {
        KNOWN_DLLS
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .filter_map(|l| {
                let mut w = l.split_whitespace();
                Some((w.next()?, w.collect()))
            })
            .collect()
    })
    .get(name)
    .is_some_and(|flags| flags.contains(&flag))
}

/// Is `name` (a [`crate::module_key`]) a DLL the loader may synthesize
/// (flag `synth`)?
pub fn is_known_dll(name: &str) -> bool {
    has_flag(name, "synth")
}

/// Is `name` (a [`crate::module_key`]) one of Windows' KnownDLLs (flag
/// `knowndll`, D769)? A load of it by bare name searches System32 only.
pub fn is_system_known_dll(name: &str) -> bool {
    has_flag(name, "knowndll")
}

/// The absent DLLs, from `docs/absent-dlls.txt` (D735).
const ABSENT_DLLS: &str = include_str!("../../../docs/absent-dlls.txt");

/// The absent DLLs' file names (lowercase), in the list's order.
pub fn absent_dlls() -> impl Iterator<Item = &'static str> {
    ABSENT_DLLS.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// Is `name` (a [`crate::module_key`]) an absent DLL (D735)?
pub fn is_absent_dll(name: &str) -> bool {
    absent_dlls().any(|l| l == name)
}

/// Where the stub builds its `RawCall`: above the gate entry's 32-byte
/// shadow space.
const CALL_AT: usize = 0x20;
/// The stub's frame: the shadow space and the `RawCall`, rounded so `rsp`
/// is 16-byte aligned again (it is 8 off on entry, after the call).
const FRAME: usize = 0xB8;
/// `[rsp+disp8]` displacements of the `RawCall`'s fields (D700): `nr`,
/// `argc`, `args[0]` and `args[1]`, from the struct, so the machine code
/// cannot drift from it.
const NR_AT: usize = CALL_AT + offset_of!(RawCall, nr);
const ARGC_AT: usize = CALL_AT + offset_of!(RawCall, argc);
const ARG0_AT: usize = CALL_AT + offset_of!(RawCall, args);
const ARG1_AT: usize = ARG0_AT + size_of::<u64>();
/// The arguments after the first, zeroed by `rep stosq`.
const ZEROED: usize = MAX_ARGS - 1;

/// [`stub32`]'s frame: the `RawCall`, 16-byte aligned.
const FRAME32: usize = RawCall::SIZE.next_multiple_of(16);
const _: () = assert!(offset_of!(RawCall, nr) == 0 && GATE_PAGE < 1 << 32);

// Today's bytes (`rsp+0x20/0x24/0x28/0x30`, 15 qwords, a 0xB8 frame); a
// change to `RawCall` fails here, not in the guest.
const _: () = {
    assert!(NR_AT == 0x20 && ARGC_AT == 0x24 && ARG0_AT == 0x28 && ARG1_AT == 0x30);
    assert!(ZEROED == 15);
    assert!(ARG1_AT + 8 * ZEROED == CALL_AT + RawCall::SIZE, "the zeroed qwords end the record");
    assert!(CALL_AT + RawCall::SIZE <= FRAME && FRAME % 16 == 8);
    assert!(ARG1_AT < 0x80, "every displacement fits a disp8");
};

/// The common stub: builds `RawCall { nr: sysno, argc: 1, args: [ecx,
/// 0...] }` on the stack, calls the gate entry from [`GATE_PAGE`], and
/// traps if that ever returns.
pub fn stub(sysno: u32) -> Vec<u8> {
    let mut c = vec![0x48, 0x81, 0xEC]; // sub rsp, FRAME (16-byte aligned again)
    c.extend((FRAME as u32).to_le_bytes());
    c.extend([0xC7, 0x44, 0x24, NR_AT as u8]); // mov dword [rsp+NR_AT], sysno
    c.extend(sysno.to_le_bytes());
    c.extend([
        0xC7,
        0x44,
        0x24,
        ARGC_AT as u8,
        0x01,
        0x00,
        0x00,
        0x00, // mov dword [rsp+ARGC_AT], 1 (argc)
        0x48,
        0x89,
        0x4C,
        0x24,
        ARG0_AT as u8, // mov [rsp+ARG0_AT], rcx (args[0], ECX zero-extended)
        0x31,
        0xC0, // xor eax, eax
        0x48,
        0x8D,
        0x7C,
        0x24,
        ARG1_AT as u8, // lea rdi, [rsp+ARG1_AT]
        0xB9,          // mov ecx, ZEROED
    ]);
    c.extend((ZEROED as u32).to_le_bytes());
    c.extend([
        0xF3,
        0x48,
        0xAB, // rep stosq (args[1..16] = 0)
        0x48,
        0x8D,
        0x4C,
        0x24,
        CALL_AT as u8, // lea rcx, [rsp+CALL_AT] (the RawCall)
        0x48,
        0xA1, // movabs rax, [GATE_PAGE]
    ]);
    c.extend(GATE_PAGE.to_le_bytes());
    c.extend([
        0xFF, 0xD0, // call rax
        0x0F, 0x0B, // ud2
    ]);
    debug_assert!(c.len() <= STUB_SIZE);
    c.resize(STUB_SIZE, 0xCC);
    c
}

/// [`stub`] for a 32-bit process (D1135): the same `RawCall`, through the
/// transition page's 32-bit entry, which the word at [`GATE_PAGE`] names and
/// which takes the call in ECX (D1128). `mov ecx, imm32` and `jmp rel32` are
/// the same bytes in 32-bit code, so [`thunk`] serves both.
pub fn stub32(sysno: u32) -> Vec<u8> {
    let mut c = vec![
        0x89, 0xCA, // mov edx, ecx (the id)
        0x83, 0xE4, 0xF0, // and esp, -16
        0x81, 0xEC, // sub esp, FRAME32
    ];
    c.extend((FRAME32 as u32).to_le_bytes());
    c.extend([
        0x31, 0xC0, // xor eax, eax
        0x89, 0xE7, // mov edi, esp
        0xB9, // mov ecx, the record's dwords
    ]);
    c.extend((RawCall::SIZE as u32 / 4).to_le_bytes());
    c.extend([
        0xF3, 0xAB, // rep stosd
        0xC7, 0x04, 0x24, // mov dword [esp], sysno (nr)
    ]);
    c.extend(sysno.to_le_bytes());
    c.extend([
        0xC7,
        0x44,
        0x24,
        offset_of!(RawCall, argc) as u8,
        0x01,
        0x00,
        0x00,
        0x00, // mov dword [esp+argc], 1
        0x89,
        0x54,
        0x24,
        offset_of!(RawCall, args) as u8, // mov [esp+args], edx
        0x89,
        0xE1, // mov ecx, esp
        0xFF,
        0x15, // call dword [GATE_PAGE]
    ]);
    c.extend((GATE_PAGE as u32).to_le_bytes());
    c.extend([0x0F, 0x0B]); // ud2
    debug_assert!(c.len() <= STUB_SIZE);
    c.resize(STUB_SIZE, 0xCC);
    c
}

/// The thunk at `at` for id `id`, jumping to the stub at `stub`. Both lie in
/// one region, so the displacement fits in 32 bits.
pub fn thunk(at: u64, stub: u64, id: u32) -> [u8; THUNK_SIZE] {
    let mut t = [0xCC; THUNK_SIZE];
    t[0] = 0xB9; // mov ecx, imm32
    t[1..5].copy_from_slice(&id.to_le_bytes());
    t[5] = 0xE9; // jmp rel32
    let rel = stub.wrapping_sub(at + 10) as i64;
    debug_assert!(i32::try_from(rel).is_ok());
    t[6..10].copy_from_slice(&(rel as i32).to_le_bytes());
    t
}

/// The header page of a synthesized DLL, and of one in a 32-bit process
/// (D1172): `crates/pe` builds it from pe-core's header structs.
pub use pe::{synthetic_header, synthetic_header32};

#[cfg(test)]
mod tests {
    use super::*;

    /// D735: the list is sorted, lowercase, without duplicates, and every
    /// entry is a file name the loader can look up.
    #[test]
    fn absent_dlls_come_from_the_doc() {
        let all: Vec<&str> = absent_dlls().collect();
        assert!(all.contains(&"wldap32.dll") && all.contains(&"normaliz.dll"));
        assert!(all.windows(2).all(|w| w[0] < w[1]), "sorted, no duplicates");
        for n in &all {
            assert_eq!(*n, crate::module_key(n));
            assert!(crate::process::image_path(n).is_ok());
        }
        assert!(is_absent_dll("normaliz.dll"));
        assert!(!is_absent_dll("kernel32.dll") && !is_absent_dll("msimg32.dll") && !is_absent_dll("dsound.dll"));
        assert!(!is_absent_dll("opengl32.dll"), "Mesa's (D1087)");
    }

    #[test]
    fn known_dlls_come_from_the_doc() {
        assert!(is_known_dll("user32.dll"));
        assert!(is_known_dll("advapi32.dll"));
        assert!(!is_known_dll("kernel32.dll"));
        assert!(!is_known_dll("evil.dll"));
        assert!(!is_known_dll("# dll names with a loader rule, one per line, sorted: the name and its flags."));
        assert!(!is_known_dll("synth"));
        assert!(!is_known_dll("normaliz.dll"), "a KnownDLL, never synthesized");
        assert!(is_known_dll("d3d12.dll"), "the 32-bit nvapi.dll imports it (D1172)");
    }

    #[test]
    fn windows_known_dlls_come_from_the_doc() {
        for n in ["wldap32.dll", "normaliz.dll", "kernel32.dll", "user32.dll", "ws2_32.dll"] {
            assert!(is_system_known_dll(n), "{n}");
        }
        for n in ["dbghelp.dll", "comctl32.dll", "evil.dll", "knowndll", "kernelbase.dll"] {
            assert!(!is_system_known_dll(n), "{n}");
        }
        // Every line is a lowercase file name and known flags, sorted.
        let rows: Vec<Vec<&str>> = KNOWN_DLLS
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .map(|l| l.split_whitespace().collect())
            .collect();
        assert!(rows.windows(2).all(|w| w[0][0] < w[1][0]), "sorted, no duplicates");
        for r in &rows {
            assert_eq!(r[0], crate::module_key(r[0]));
            assert!(r.len() > 1 && r[1..].iter().all(|f| matches!(*f, "synth" | "knowndll")), "{r:?}");
        }
    }

    #[test]
    fn thunks_jump_to_the_stub() {
        let s = stub(22);
        assert_eq!(s.len(), STUB_SIZE);
        assert_eq!(&s[11..15], &22u32.to_le_bytes(), "the syscall number");
        let gate = s.windows(8).position(|w| w == GATE_PAGE.to_le_bytes()).unwrap();
        assert_eq!(&s[gate - 2..gate], &[0x48, 0xA1]);
        let (region, at) = (0x1_0000u64, 0x1_0000u64 + 0x100);
        let t = thunk(at, region, 0x1234);
        assert_eq!(t[0], 0xB9);
        assert_eq!(u32::from_le_bytes(t[1..5].try_into().unwrap()), 0x1234);
        assert_eq!(t[5], 0xE9);
        let rel = i32::from_le_bytes(t[6..10].try_into().unwrap()) as i64;
        assert_eq!((at as i64 + 10 + rel) as u64, region, "lands on the stub");
        assert!(t[10..].iter().all(|&b| b == 0xCC));
    }

    #[test]
    fn the_32_bit_stub_keeps_its_bytes() {
        let mut want = vec![0x89, 0xCA, 0x83, 0xE4, 0xF0, 0x81, 0xEC, 0x90, 0, 0, 0, 0x31, 0xC0, 0x89, 0xE7];
        want.extend([0xB9, 34, 0, 0, 0, 0xF3, 0xAB, 0xC7, 0x04, 0x24, 22, 0, 0, 0]);
        want.extend([0xC7, 0x44, 0x24, 0x04, 1, 0, 0, 0, 0x89, 0x54, 0x24, 0x08, 0x89, 0xE1, 0xFF, 0x15]);
        want.extend((GATE_PAGE as u32).to_le_bytes());
        want.extend([0x0F, 0x0B]);
        want.resize(STUB_SIZE, 0xCC);
        assert_eq!(stub32(22), want);
    }

    #[test]
    fn the_stub_keeps_its_bytes() {
        // The machine code as written by hand before D700 took its
        // displacements from `RawCall`.
        let mut want = vec![0x48, 0x81, 0xEC, 0xB8, 0x00, 0x00, 0x00, 0xC7, 0x44, 0x24, 0x20, 22, 0, 0, 0];
        want.extend([0xC7, 0x44, 0x24, 0x24, 0x01, 0x00, 0x00, 0x00, 0x48, 0x89, 0x4C, 0x24, 0x28, 0x31, 0xC0]);
        want.extend([0x48, 0x8D, 0x7C, 0x24, 0x30, 0xB9, 0x0F, 0x00, 0x00, 0x00, 0xF3, 0x48, 0xAB]);
        want.extend([0x48, 0x8D, 0x4C, 0x24, 0x20, 0x48, 0xA1]);
        want.extend(GATE_PAGE.to_le_bytes());
        want.extend([0xFF, 0xD0, 0x0F, 0x0B]);
        want.resize(STUB_SIZE, 0xCC);
        assert_eq!(stub(22), want);
    }

    #[test]
    fn synthetic_header_is_a_pe_with_no_exports() {
        // Only guest code reads it (our own parser refuses an image with no
        // sections); goblin is the independent reader.
        let base = 0x7_0000_0000u64;
        let img = synthetic_header(base, 0x2000);
        let h = goblin::pe::header::Header::parse(&img).unwrap();
        assert_eq!(h.coff_header.machine, 0x8664);
        assert_eq!(h.coff_header.number_of_sections, 0);
        assert!(h.coff_header.characteristics & 0x2000 != 0, "a DLL");
        let opt = h.optional_header.unwrap();
        assert_eq!(opt.windows_fields.image_base, base);
        assert_eq!(opt.windows_fields.size_of_image, 0x2000);
        assert_eq!(opt.standard_fields.address_of_entry_point, 0);
        assert!(opt.data_directories.get_export_table().is_none());
    }

    #[test]
    fn the_32_bit_synthetic_header_is_an_i386_pe_with_no_exports() {
        let img = synthetic_header32(0x7F0_0000, 0x1_0000);
        let h = goblin::pe::header::Header::parse(&img).unwrap();
        assert_eq!((h.coff_header.machine, h.coff_header.number_of_sections), (0x14C, 0));
        assert_eq!(h.coff_header.characteristics, 0x2102, "an executable 32-bit DLL");
        assert_eq!(h.coff_header.size_of_optional_header, 224);
        let opt = h.optional_header.unwrap();
        assert_eq!(opt.standard_fields.magic, 0x10B);
        assert_eq!(opt.windows_fields.image_base, 0x7F0_0000);
        assert_eq!(opt.windows_fields.section_alignment, 0x1000);
        assert_eq!(opt.windows_fields.size_of_image, 0x1_0000);
        assert_eq!(opt.windows_fields.size_of_headers, 0x1000);
        assert_eq!(opt.windows_fields.number_of_rva_and_sizes, 16);
        assert_eq!(opt.standard_fields.address_of_entry_point, 0);
        assert!(opt.data_directories.get_export_table().is_none());
    }

    /// Every byte of the header page at `winnt.h`'s literal offsets: no
    /// case reads more of it than `RtlImageNtHeader` does (D688 rule 13).
    #[test]
    fn synthetic_header_keeps_its_bytes() {
        let img = synthetic_header(0x7_1234_0000, 0x5000);
        let mut want = vec![0u8; 0x1000];
        let mut put = |at: usize, v: &[u8]| want[at..at + v.len()].copy_from_slice(v);
        put(0, b"MZ");
        put(0x3C, &0x40u32.to_le_bytes()); // e_lfanew
        put(0x40, b"PE\0\0");
        put(0x44, &0x8664u16.to_le_bytes()); // Machine
        put(0x44 + 16, &240u16.to_le_bytes()); // SizeOfOptionalHeader
        put(0x44 + 18, &0x2022u16.to_le_bytes()); // Characteristics
        let opt = 0x44 + 20;
        put(opt, &0x20Bu16.to_le_bytes()); // Magic
        put(opt + 24, &0x7_1234_0000u64.to_le_bytes()); // ImageBase
        put(opt + 32, &0x1000u32.to_le_bytes()); // SectionAlignment
        put(opt + 36, &0x200u32.to_le_bytes()); // FileAlignment
        put(opt + 40, &6u16.to_le_bytes()); // MajorOperatingSystemVersion
        put(opt + 48, &6u16.to_le_bytes()); // MajorSubsystemVersion
        put(opt + 56, &0x5000u32.to_le_bytes()); // SizeOfImage
        put(opt + 60, &0x1000u32.to_le_bytes()); // SizeOfHeaders
        put(opt + 68, &3u16.to_le_bytes()); // Subsystem
        put(opt + 70, &0x0160u16.to_le_bytes()); // DllCharacteristics
        put(opt + 108, &16u32.to_le_bytes()); // NumberOfRvaAndSizes
        assert_eq!(img, want);
    }
}
