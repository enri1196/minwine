//! `FILE *_Fiopen(const char *name, ios_base::openmode mode, int prot)`
//! (`__msvc_filebuf.hpp`, D169): the C stream a program's inlined
//! `basic_filebuf::open` uses, opened by ucrtbase.

use guest_common::ptr::addr_of;
use nt_types::{NtStatus, wide};

use crate::imports;

const IN: i32 = 0x01;
const OUT: i32 = 0x02;
const ATE: i32 = 0x04;
const APP: i32 = 0x08;
const TRUNC: i32 = 0x10;
const BINARY: i32 = 0x20;
const NOCREATE: i32 = 0x40;
const NOREPLACE: i32 = 0x80;
/// `_SH_DENYNO`, `ios_base::_Default_open_prot`.
const SH_DENYNO: i32 = 0x40;
const SEEK_END: i32 = 2;

/// The `fopen` mode of [filebuf.members]'s table, without `b` and `x`.
fn base_mode(mode: i32) -> Option<&'static [u8]> {
    Some(match mode & (IN | OUT | TRUNC | APP) {
        m if m == OUT || m == OUT | TRUNC => b"w",
        m if m == OUT | APP || m == APP => b"a",
        m if m == IN => b"r",
        m if m == IN | OUT => b"r+",
        m if m == IN | OUT | TRUNC => b"w+",
        m if m == IN | OUT | APP || m == IN | APP => b"a+",
        _ => return None,
    })
}

#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Fiopen@std@@YAPEAU_iobuf@@PEBDHH@Z"))]
pub extern "C" fn fiopen(name: u64, mode: i32, prot: i32) -> u64 {
    if prot != SH_DENYNO {
        // Another sharing mode needs `_fsopen`, which our ucrtbase lacks.
        guest_common::rt::fail_fast(NtStatus::NOT_IMPLEMENTED);
    }
    let Some(base) = base_mode(mode) else { return 0 };
    let mut m = [0u8; 8];
    let mut n = 0;
    for &c in base {
        m[n] = c;
        n += 1;
    }
    if mode & BINARY != 0 {
        m[n] = b'b';
        n += 1;
    }
    if mode & NOREPLACE != 0 {
        if base[0] != b'w' {
            return 0;
        }
        m[n] = b'x';
    }
    if mode & NOCREATE != 0 && base[0] != b'r' {
        // The file must exist.
        let mut r = *b"r\0";
        let probe = wide(imports::fopen(name, addr_of(&mut r)));
        if probe == 0 {
            return 0;
        }
        imports::fclose(probe);
    }
    let f = wide(imports::fopen(name, addr_of(&mut m)));
    if f == 0 {
        return 0;
    }
    if mode & ATE != 0 && imports::_fseeki64(f, 0, SEEK_END) != 0 {
        imports::fclose(f);
        return 0;
    }
    f
}

/// `FILE *_Fiopen(const wchar_t *name, ios_base::openmode mode, int prot)`
/// (D773): the narrow one's rules, through `_wfsopen` with `prot` as its
/// sharing flag.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Fiopen@std@@YAPEAU_iobuf@@PEB_WHH@Z"))]
pub extern "C" fn fiopen_wide(name: u64, mode: i32, prot: i32) -> u64 {
    let Some(base) = base_mode(mode) else { return 0 };
    let mut m = [0u16; 8];
    let mut n = 0;
    for &c in base {
        m[n] = u16::from(c);
        n += 1;
    }
    if mode & BINARY != 0 {
        m[n] = u16::from(b'b');
        n += 1;
    }
    if mode & NOREPLACE != 0 {
        if base[0] != b'w' {
            return 0;
        }
        m[n] = u16::from(b'x');
    }
    if mode & NOCREATE != 0 && base[0] != b'r' {
        let mut r = [u16::from(b'r'), 0];
        let probe = wide(imports::_wfsopen(name, addr_of(&mut r), prot));
        if probe == 0 {
            return 0;
        }
        imports::fclose(probe);
    }
    let f = wide(imports::_wfsopen(name, addr_of(&mut m), prot));
    if f == 0 {
        return 0;
    }
    if mode & ATE != 0 && imports::_fseeki64(f, 0, SEEK_END) != 0 {
        imports::fclose(f);
        return 0;
    }
    f
}
