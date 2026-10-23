//! Fail-closed import thunks and synthesized modules (plan M4, §8
//! invariant 7).
//!
//! A static import the loader cannot resolve is bound to a thunk instead of
//! failing the load. Calling it reports `dll!Function` and terminates the
//! process with `STATUS_NOT_IMPLEMENTED`: each thunk loads its id into ECX
//! and jumps to a common stub, which builds a `RawCall` for the runtime's
//! private `MinwineFailClosedThunk` call on the stack and calls through the
//! gate page (D54). The call never returns.
//!
//! A statically imported DLL that we do not ship, but whose name is in
//! `docs/known-dlls.txt`, is synthesized: a module with a minimal PE header
//! and no exports, so every import from it becomes a thunk. `LoadLibrary`
//! never synthesizes, and `GetProcAddress` never returns a thunk.

use nt_types::layout::GATE_PAGE;

/// Bytes per thunk: `mov ecx, id; jmp stub`, padded with `int3`.
pub const THUNK_SIZE: usize = 16;

/// Bytes reserved for the common stub at the start of a thunk region.
pub const STUB_SIZE: usize = 64;

/// The names the loader may synthesize, from `docs/known-dlls.txt`
/// (lowercase, with `.dll`).
const KNOWN_DLLS: &str = include_str!("../../../docs/known-dlls.txt");

/// Is `name` (a [`crate::module_key`]) a DLL the loader may synthesize?
pub fn is_known_dll(name: &str) -> bool {
    KNOWN_DLLS.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).any(|l| l == name)
}

/// The common stub: builds `RawCall { nr: sysno, argc: 1, args: [ecx,
/// 0...] }` on the stack, calls the gate entry from [`GATE_PAGE`], and
/// traps if that ever returns.
pub fn stub(sysno: u32) -> Vec<u8> {
    let mut c = vec![
        0x48, 0x81, 0xEC, 0xB8, 0x00, 0x00, 0x00, // sub rsp, 0xB8 (16-byte aligned again)
        0xC7, 0x44, 0x24, 0x20, // mov dword [rsp+0x20], sysno
    ];
    c.extend(sysno.to_le_bytes());
    c.extend([
        0xC7, 0x44, 0x24, 0x24, 0x01, 0x00, 0x00, 0x00, // mov dword [rsp+0x24], 1 (argc)
        0x48, 0x89, 0x4C, 0x24, 0x28, // mov [rsp+0x28], rcx (args[0], ECX zero-extended)
        0x31, 0xC0, // xor eax, eax
        0x48, 0x8D, 0x7C, 0x24, 0x30, // lea rdi, [rsp+0x30]
        0xB9, 0x0F, 0x00, 0x00, 0x00, // mov ecx, 15
        0xF3, 0x48, 0xAB, // rep stosq (args[1..16] = 0)
        0x48, 0x8D, 0x4C, 0x24, 0x20, // lea rcx, [rsp+0x20] (the RawCall)
        0x48, 0xA1, // movabs rax, [GATE_PAGE]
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

/// The header page of a synthesized DLL: a DOS header, `PE\0\0`, a COFF
/// header with no sections, and a PE32+ optional header whose data
/// directories are all empty (no exports). Enough for code that walks a
/// module's headers (`RtlImageNtHeader`) to find a valid image.
pub fn synthetic_header(base: u64, size_of_image: u32) -> Vec<u8> {
    let mut b = vec![0u8; 0x1000];
    let put16 = |b: &mut [u8], o: usize, v: u16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    let put32 = |b: &mut [u8], o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    b[0] = b'M';
    b[1] = b'Z';
    put32(&mut b, 0x3C, 0x40); // e_lfanew
    b[0x40..0x44].copy_from_slice(b"PE\0\0");
    let coff = 0x44;
    put16(&mut b, coff, 0x8664); // Machine
    put16(&mut b, coff + 2, 0); // NumberOfSections
    put16(&mut b, coff + 16, 240); // SizeOfOptionalHeader
    put16(&mut b, coff + 18, 0x2022); // EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE | DLL
    let opt = coff + 20;
    put16(&mut b, opt, 0x20B); // PE32+
    b[opt + 24..opt + 32].copy_from_slice(&base.to_le_bytes()); // ImageBase
    put32(&mut b, opt + 32, 0x1000); // SectionAlignment
    put32(&mut b, opt + 36, 0x200); // FileAlignment
    put16(&mut b, opt + 40, 6); // MajorOperatingSystemVersion
    put16(&mut b, opt + 48, 6); // MajorSubsystemVersion
    put32(&mut b, opt + 56, size_of_image); // SizeOfImage
    put32(&mut b, opt + 60, 0x1000); // SizeOfHeaders
    put16(&mut b, opt + 68, 3); // Subsystem: console
    put16(&mut b, opt + 70, 0x0160); // DllCharacteristics: HIGH_ENTROPY_VA | DYNAMIC_BASE | NX_COMPAT
    put32(&mut b, opt + 108, 16); // NumberOfRvaAndSizes
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dlls_come_from_the_doc() {
        assert!(is_known_dll("user32.dll"));
        assert!(is_known_dll("advapi32.dll"));
        assert!(!is_known_dll("kernel32.dll"));
        assert!(!is_known_dll("evil.dll"));
        assert!(!is_known_dll("# dlls the m4 loader may synthesize"));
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
}
