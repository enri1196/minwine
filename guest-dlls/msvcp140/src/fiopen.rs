//! `FILE *_Fiopen(const char *name, ios_base::openmode mode, int prot)`
//! (`__msvc_filebuf.hpp`, D169): the C stream a program's inlined
//! `basic_filebuf::open` uses, opened by ucrtbase.

use nt_types::NtStatus;

use crate::imports;
use crate::layout::File;
use crate::ptr::GuestPtr;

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

/// The `fopen` mode of [filebuf.members]'s table for the open mode `mode`,
/// NUL-terminated; `None` if there is none.
fn c_mode<T: From<u8>>(mode: i32) -> Option<[T; 8]> {
    let base = base_mode(mode)?;
    if mode & NOREPLACE != 0 && base[0] != b'w' {
        return None;
    }
    let binary = (mode & BINARY != 0).then_some(b'b');
    let exclusive = (mode & NOREPLACE != 0).then_some(b'x');
    let mut text = base.iter().copied().chain(binary).chain(exclusive);
    Some(core::array::from_fn(|_| text.next().unwrap_or(0).into()))
}

/// Open a file in the open mode `mode` with `open`, which takes the C mode:
/// null if it cannot be.
fn open_with<T: From<u8>>(mode: i32, open: impl Fn(GuestPtr<T>) -> GuestPtr<File>) -> GuestPtr<File> {
    let Some(mut text) = c_mode::<T>(mode) else { return GuestPtr::null() };
    let reads = base_mode(mode).is_some_and(|base| base[0] == b'r');
    if mode & NOCREATE != 0 && !reads {
        // The file must exist.
        let mut read = [T::from(b'r'), T::from(0)];
        let probe = open(GuestPtr::of(&mut read).cast());
        if probe.is_null() {
            return probe;
        }
        imports::fclose(probe);
    }
    let f = open(GuestPtr::of(&mut text).cast());
    if !f.is_null() && mode & ATE != 0 && imports::_fseeki64(f, 0, SEEK_END) != 0 {
        imports::fclose(f);
        return GuestPtr::null();
    }
    f
}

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
pub extern "C" fn fiopen(name: GuestPtr<u8>, mode: i32, prot: i32) -> GuestPtr<File> {
    if prot != SH_DENYNO {
        // Another sharing mode needs `_fsopen`, which our ucrtbase lacks.
        guest_common::rt::fail_fast(NtStatus::NOT_IMPLEMENTED);
    }
    open_with::<u8>(mode, |text| imports::fopen(name, text))
}

/// `FILE *_Fiopen(const wchar_t *name, ios_base::openmode mode, int prot)`
/// (D773): the narrow one's rules, through `_wfsopen` with `prot` as its
/// sharing flag.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Fiopen@std@@YAPEAU_iobuf@@PEB_WHH@Z"))]
pub extern "C" fn fiopen_wide(name: GuestPtr<u16>, mode: i32, prot: i32) -> GuestPtr<File> {
    open_with::<u16>(mode, |text| imports::_wfsopen(name, text, prot))
}
