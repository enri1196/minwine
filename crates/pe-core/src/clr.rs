//! Managed images with native code ("mixed mode", C++/CLI): what
//! mscoree.dll needs of them in memory (M11, D1621).
//!
//! - [`ImageCor20Header`] and [`VtFixup`]: the CLR header and the table of
//!   the image's v-table slots (ECMA-335 II.25.3.3). A slot holds the token
//!   of a managed method and, once the runtime has the image, the address
//!   native code calls the method at.
//! - [`stub32`] and [`stub64`]: the code a slot points to until then. It asks
//!   for the address at the first call, when nobody holds the loader's lock
//!   any more, and goes on there with the caller's arguments.

use crate::image::{ImageDataDirectory, assert_layout, field_size};
use core::mem::{offset_of, size_of};

/// `IMAGE_COR20_HEADER`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageCor20Header {
    pub cb: u32,
    pub major_runtime_version: u16,
    pub minor_runtime_version: u16,
    pub meta_data: ImageDataDirectory,
    pub flags: u32,
    /// A method's token or, with [`NATIVE_ENTRYPOINT`], the RVA of a
    /// `DllMain`.
    pub entry_point: u32,
    pub resources: ImageDataDirectory,
    pub strong_name_signature: ImageDataDirectory,
    pub code_manager_table: ImageDataDirectory,
    pub vtable_fixups: ImageDataDirectory,
    pub export_address_table_jumps: ImageDataDirectory,
    pub managed_native_header: ImageDataDirectory,
}

assert_layout!(ImageCor20Header, size = 72, {
    cb: 0, major_runtime_version: 4, minor_runtime_version: 6, meta_data: 8, flags: 16,
    entry_point: 20, resources: 24, strong_name_signature: 32, code_manager_table: 40,
    vtable_fixups: 48, export_address_table_jumps: 56, managed_native_header: 64,
});

/// `IMAGE_DIRECTORY_ENTRY_COM_DESCRIPTOR`: the CLR header.
pub const IMAGE_DIRECTORY_ENTRY_COM_DESCRIPTOR: u16 = 14;
/// `COMIMAGE_FLAGS_ILONLY`.
pub const ILONLY: u32 = 0x1;
/// `COMIMAGE_FLAGS_NATIVE_ENTRYPOINT`.
pub const NATIVE_ENTRYPOINT: u32 = 0x10;

/// `IMAGE_COR_VTABLEFIXUP`: `count` slots in a row at `rva`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VtFixup {
    pub rva: u32,
    pub count: u16,
    pub kind: u16,
}

assert_layout!(VtFixup, size = 8, { rva: 0, count: 4, kind: 6 });

impl VtFixup {
    /// `COR_VTABLE_32BIT` and `COR_VTABLE_64BIT`.
    const SLOTS_32: u16 = 0x1;
    const SLOTS_64: u16 = 0x2;

    /// Do the slots have the width of the process's pointers? Others hold no
    /// address the process can call.
    pub fn fits(&self, pointer: usize) -> bool {
        let of = if pointer == 8 { Self::SLOTS_64 } else { Self::SLOTS_32 };
        self.kind & (Self::SLOTS_32 | Self::SLOTS_64) == of
    }
}

/// The bytes one slot's stub takes, in either width.
pub const STUB: usize = 128;

/// Code being written.
struct Code {
    bytes: [u8; STUB],
    len: usize,
}

impl Code {
    fn put(&mut self, more: &[u8]) {
        self.bytes[self.len..self.len + more.len()].copy_from_slice(more);
        self.len += more.len();
    }
}

/// The stub of a 32-bit slot: `resolve(slot)`, a `__stdcall` function,
/// returns the address to go on at. EAX, ECX and EDX may hold arguments
/// (`__thiscall`, `__fastcall`), so the call leaves them as they were; the
/// others `resolve` keeps itself.
pub fn stub32(resolve: u32, slot: u32) -> [u8; STUB] {
    let mut c = Code { bytes: [0xCC; STUB], len: 0 };
    // push eax (its place becomes the target's); push ecx; push edx; push eax
    c.put(&[0x50, 0x51, 0x52, 0x50]);
    // push slot
    c.put(&[0x68]);
    c.put(&slot.to_le_bytes());
    // mov eax, resolve; call eax
    c.put(&[0xB8]);
    c.put(&resolve.to_le_bytes());
    c.put(&[0xFF, 0xD0]);
    // mov [esp+12], eax; pop eax; pop edx; pop ecx; ret
    c.put(&[0x89, 0x44, 0x24, 0x0C, 0x58, 0x5A, 0x59, 0xC3]);
    c.bytes
}

/// The stub of a 64-bit slot (Win64): RCX, RDX, R8, R9 and XMM0 to XMM3 may
/// hold arguments.
pub fn stub64(resolve: u64, slot: u64) -> [u8; STUB] {
    let mut c = Code { bytes: [0xCC; STUB], len: 0 };
    // push rcx; push rdx; push r8; push r9
    c.put(&[0x51, 0x52, 0x41, 0x50, 0x41, 0x51]);
    // sub rsp, 0x68: 32 bytes for the callee, four XMM registers, alignment
    c.put(&[0x48, 0x83, 0xEC, 0x68]);
    // movups [rsp + 0x20 + 16 * n], xmm<n>
    for n in 0..4u8 {
        c.put(&[0x0F, 0x11, 0x44 | n << 3, 0x24, 0x20 + 16 * n]);
    }
    // mov rcx, slot; mov rax, resolve; call rax
    c.put(&[0x48, 0xB9]);
    c.put(&slot.to_le_bytes());
    c.put(&[0x48, 0xB8]);
    c.put(&resolve.to_le_bytes());
    c.put(&[0xFF, 0xD0]);
    for n in 0..4u8 {
        c.put(&[0x0F, 0x10, 0x44 | n << 3, 0x24, 0x20 + 16 * n]);
    }
    // add rsp, 0x68; pop r9; pop r8; pop rdx; pop rcx; jmp rax
    c.put(&[0x48, 0x83, 0xC4, 0x68, 0x41, 0x59, 0x41, 0x58, 0x5A, 0x59, 0xFF, 0xE0]);
    c.bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_of_the_other_width_do_not_fit() {
        let of = |kind| VtFixup { rva: 0x1000, count: 1, kind };
        assert!(of(0x5).fits(4) && !of(0x5).fits(8));
        assert!(of(0x6).fits(8) && !of(0x6).fits(4));
        assert!(!of(0x4).fits(4) && !of(0x4).fits(8) && !of(0x3).fits(8));
    }

    #[test]
    fn a_32_bit_stub_keeps_the_stack_and_the_argument_registers() {
        let s = stub32(0x1122_3344, 0x5566_7788);
        let code = [
            0x50, 0x51, 0x52, 0x50, 0x68, 0x88, 0x77, 0x66, 0x55, 0xB8, 0x44, 0x33, 0x22, 0x11, 0xFF, 0xD0, 0x89, 0x44,
            0x24, 0x0C, 0x58, 0x5A, 0x59, 0xC3,
        ];
        assert_eq!(s[..code.len()], code);
        assert!(s[code.len()..].iter().all(|&b| b == 0xCC));
    }

    #[test]
    fn a_64_bit_stub_fits_its_room_and_names_both_addresses() {
        let s = stub64(0x1122_3344_5566_7788, 0x99AA_BBCC_DDEE_FF00);
        assert_eq!(s[30..40], [0x48, 0xB9, 0x00, 0xFF, 0xEE, 0xDD, 0xCC, 0xBB, 0xAA, 0x99]);
        assert_eq!(s[40..50], [0x48, 0xB8, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11]);
        // movups [rsp+0x50], xmm3 is the last save; jmp rax the end.
        assert_eq!(s[25..30], [0x0F, 0x11, 0x5C, 0x24, 0x50]);
        let end = s.iter().rposition(|&b| b != 0xCC).unwrap();
        assert_eq!(s[end - 1..=end], [0xFF, 0xE0]);
        assert!(end < STUB);
    }
}
