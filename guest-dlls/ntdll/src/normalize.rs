//! The Unicode normalization and internationalized domain name functions
//! (D1116) over [`rtl::normalize`] and [`rtl::idn`]. kernelbase's
//! `NormalizeString` and `IdnTo*` call them.
//!
//! Learn describes the Win32 functions only. The parameters here are those
//! the names are known by; the statuses are inferred from the Win32 errors
//! Learn lists.

use guest_common::ptr::{GuestPtr, wcslen, write_u8, write_u16, write_u32};
use nt_types::Ptr;
use rtl::idn::{self, Target};
use rtl::normalize::{self, Form, Wide, encode, estimate, first_invalid, retry};

const INVALID_PARAMETER: u32 = 0xC000_000D;
const BUFFER_TOO_SMALL: u32 = 0xC000_0023;
/// `STATUS_INVALID_IDN_NORMALIZATION` and `STATUS_NO_UNICODE_TRANSLATION`.
const INVALID_IDN: u32 = 0xC000_0716;
const NO_UNICODE: u32 = 0xC000_0717;

/// The units of the string at `s`: `len` of them, or with -1 those up to its
/// NUL and the NUL.
fn units(s: u64, len: i32) -> Option<usize> {
    match len {
        _ if s == 0 => None,
        -1 => Some(wcslen(s) + 1),
        0.. => Some(len as usize),
        _ => None,
    }
}

fn reader(s: u64) -> impl Fn(usize) -> u16 + Clone {
    move |i| GuestPtr::<u16>::new(s).add(i).read()
}

/// Give the caller the units `make` sends, once to count them and once to
/// write them. `*dst_len` is the room at `dst` and becomes the units written,
/// or needed: with no room, that is the answer; with too little, the status
/// is `STATUS_BUFFER_TOO_SMALL`.
fn deliver(dst: u64, dst_len: u64, make: impl Fn(&mut dyn FnMut(u16)) -> Result<(), u32>) -> u32 {
    let room = GuestPtr::<i32>::new(dst_len).read();
    if room < 0 || (room > 0 && dst == 0) {
        return INVALID_PARAMETER;
    }
    let mut need = 0usize;
    if let Err(s) = make(&mut |_| need += 1) {
        return s;
    }
    write_u32(dst_len, need as u32);
    if room == 0 {
        return 0;
    }
    if (room as usize) < need {
        return BUFFER_TOO_SMALL;
    }
    let mut at = dst;
    // Never past `need`, should another thread change the source meanwhile.
    let end = dst + 2 * need as u64;
    let _ = make(&mut |u| {
        if at < end {
            write_u16(at, u);
            at += 2;
        }
    });
    0
}

/// `NTSTATUS RtlNormalizeString(ULONG NormForm, PCWSTR SourceString, LONG
/// SourceStringLength, PWSTR DestinationString, PLONG
/// DestinationStringLength)`: with no room the length is an estimate, given
/// for text that is not Unicode too; with too little, the one to try next.
/// For text that is not Unicode it is where that was noticed (D1159).
#[unsafe(no_mangle)]
pub extern "system" fn RtlNormalizeString(form: u32, src: Ptr, len: i32, dst: Ptr, dst_len: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    let dst_len = nt_types::wide(dst_len);
    let (Some(form), Some(n)) = (Form::from_number(form), units(src, len)) else { return INVALID_PARAMETER };
    if dst_len == 0 {
        return INVALID_PARAMETER;
    }
    let unit = reader(src);
    let room = GuestPtr::<i32>::new(dst_len).read();
    if room == 0 {
        write_u32(dst_len, estimate(form, &unit, n) as u32);
        return 0;
    }
    if room > 0
        && dst != 0
        && let Some(at) = first_invalid(&unit, n)
    {
        write_u32(dst_len, at as u32);
        return NO_UNICODE;
    }
    let status = deliver(dst, dst_len, |mut emit| {
        normalize::normalize(form, Wide::new(&unit, n), |c| encode(c, &mut emit));
        Ok(())
    });
    if status == BUFFER_TOO_SMALL {
        let need = GuestPtr::<i32>::new(dst_len).read() as usize;
        write_u32(dst_len, retry(form, &unit, n, room as usize, need) as u32);
    }
    status
}

/// `NTSTATUS RtlIsNormalizedString(ULONG NormForm, PCWSTR SourceString, LONG
/// SourceStringLength, PBOOLEAN Normalized)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsNormalizedString(form: u32, src: Ptr, len: i32, normalized: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let normalized = nt_types::wide(normalized);
    let (Some(form), Some(n)) = (Form::from_number(form), units(src, len)) else { return INVALID_PARAMETER };
    if normalized == 0 {
        return INVALID_PARAMETER;
    }
    let unit = reader(src);
    if first_invalid(&unit, n).is_some() {
        return NO_UNICODE;
    }
    write_u8(normalized, u8::from(normalize::is_normalized(form, Wide::new(&unit, n))));
    0
}

fn convert(target: Target, flags: u32, src: u64, len: i32, dst: u64, dst_len: u64) -> u32 {
    let Some(n) = units(src, len) else { return INVALID_PARAMETER };
    if dst_len == 0 {
        return INVALID_PARAMETER;
    }
    deliver(dst, dst_len, |emit| {
        idn::convert(target, flags, reader(src), n, emit).map_err(|e| match e {
            idn::Error::Flags => INVALID_PARAMETER,
            idn::Error::Name => INVALID_IDN,
            idn::Error::Unicode => NO_UNICODE,
        })
    })
}

/// `NTSTATUS RtlIdnToAscii(ULONG Flags, PCWSTR SourceString, LONG
/// SourceStringLength, PWSTR DestinationString, PLONG
/// DestinationStringLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIdnToAscii(flags: u32, src: Ptr, len: i32, dst: Ptr, dst_len: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    let dst_len = nt_types::wide(dst_len);
    convert(Target::Ascii, flags, src, len, dst, dst_len)
}

/// `NTSTATUS RtlIdnToNameprepUnicode(...)`: `RtlIdnToAscii`'s parameters.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIdnToNameprepUnicode(flags: u32, src: Ptr, len: i32, dst: Ptr, dst_len: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    let dst_len = nt_types::wide(dst_len);
    convert(Target::Nameprep, flags, src, len, dst, dst_len)
}

/// `NTSTATUS RtlIdnToUnicode(...)`: `RtlIdnToAscii`'s parameters.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIdnToUnicode(flags: u32, src: Ptr, len: i32, dst: Ptr, dst_len: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    let dst_len = nt_types::wide(dst_len);
    convert(Target::Unicode, flags, src, len, dst, dst_len)
}
