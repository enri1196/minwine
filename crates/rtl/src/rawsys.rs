//! The numbers of raw `syscall` instructions (D953).
//!
//! Code that issues `syscall` itself, as packers do, picks the number of a
//! system call from ntdll's export table: it sorts the `Zw*` exports by
//! address and takes the position of the one it wants. On Windows each
//! `Zw*` export is a stub that loads its own number, and the stubs lie in
//! number order, so the position is the number. minwine's ntdll answers
//! a raw `syscall` with the same rule over its own exports: number `n` is
//! the `n`-th `Zw*` export in address order, and calling it does what
//! calling that export does.

use core::ops::Range;

/// The `Zw*` exports of an image in address order: entry `n` of the result
/// is the function RVA that system call number `n` calls.
///
/// `exports` yields each named export's name and function RVA. An RVA in
/// `forwarders`, the export directory's own range, is a forwarder string,
/// not code, and is skipped. Exports that share an RVA keep a position
/// each, as a sort of the names by address gives them. The RVAs are written
/// to `out`; the count comes back, or `None` when `out` cannot hold them
/// all (a partial order would give later exports the wrong numbers).
pub fn zw_order<'a>(
    exports: impl IntoIterator<Item = (&'a [u8], u32)>,
    forwarders: Range<u32>,
    out: &mut [u32],
) -> Option<usize> {
    let mut n = 0;
    for (name, rva) in exports {
        if !name.starts_with(b"Zw") || forwarders.contains(&rva) {
            continue;
        }
        *out.get_mut(n)? = rva;
        n += 1;
    }
    out[..n].sort_unstable();
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_are_the_zw_exports_in_address_order() {
        // As an export table lists them: sorted by name, not by address.
        let exports: [(&[u8], u32); 7] = [
            (b"NtClose", 0x4E70),
            (b"NtCreateFile", 0x5070),
            (b"RtlFreeHeap", 0x100),
            (b"ZwClose", 0x4E70),
            (b"ZwCreateFile", 0x5070),
            (b"ZwAccessCheck", 0x9000),
            (b"ZwQueryDirectoryFile", 0x73C0),
        ];
        let mut out = [0u32; 8];
        let n = zw_order(exports, 0..0, &mut out).unwrap();
        assert_eq!(&out[..n], &[0x4E70, 0x5070, 0x73C0, 0x9000]);
    }

    #[test]
    fn forwarders_and_other_names_have_no_number() {
        let exports: [(&[u8], u32); 4] =
            [(b"ZwA", 0x2000), (b"ZwForwarded", 0x1010), (b"Zx", 0x10), (b"zwLower", 0x20)];
        let mut out = [0u32; 4];
        let n = zw_order(exports, 0x1000..0x1100, &mut out).unwrap();
        assert_eq!(&out[..n], &[0x2000]);
    }

    #[test]
    fn a_shared_address_keeps_a_number_for_each_name() {
        let exports: [(&[u8], u32); 3] = [(b"ZwB", 0x30), (b"ZwA", 0x20), (b"ZwC", 0x20)];
        let mut out = [0u32; 3];
        let n = zw_order(exports, 0..0, &mut out).unwrap();
        assert_eq!(&out[..n], &[0x20, 0x20, 0x30]);
    }

    #[test]
    fn too_many_exports_give_no_order() {
        let exports: [(&[u8], u32); 3] = [(b"ZwA", 1), (b"ZwB", 2), (b"ZwC", 3)];
        assert_eq!(zw_order(exports, 0..0, &mut [0u32; 2]), None);
        assert_eq!(zw_order([], 0..0, &mut [0u32; 0]), Some(0));
    }
}
