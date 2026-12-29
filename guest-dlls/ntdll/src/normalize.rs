//! The Unicode normalization and internationalized domain name functions
//! (D1116) over [`rtl::normalize`] and [`rtl::idn`]. kernelbase's
//! `NormalizeString` and `IdnTo*` call them.
//!
//! Learn describes the Win32 functions only. The parameters here are those
//! the names are known by; the statuses are inferred from the Win32 errors
//! Learn lists.
//!
//! A text is copied before it is used, since it is read many times: another thread may change
//! the program's meanwhile (D1430).

use nt_types::NtStatus;
use rtl::idn::{self, Target};
use rtl::normalize::{self, Form, Wide, encode, estimate, first_invalid, retry};

use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::secdesc::code;
use crate::text;

const INVALID_PARAMETER: NtStatus = NtStatus::INVALID_PARAMETER;
const BUFFER_TOO_SMALL: NtStatus = NtStatus::BUFFER_TOO_SMALL;
/// `STATUS_INVALID_IDN_NORMALIZATION` and `STATUS_NO_UNICODE_TRANSLATION`.
const INVALID_IDN: NtStatus = NtStatus(0xC000_0716);
const NO_UNICODE: NtStatus = NtStatus(0xC000_0717);

/// The units of the string at `s`: `len` of them, or with -1 those up to its
/// NUL and the NUL.
fn units(s: GuestPtr<u16>, len: i32) -> Result<GuestSlice<u16>, NtStatus> {
    match len {
        _ if s.is_null() => Err(INVALID_PARAMETER),
        -1 => Ok(GuestSlice::new(s, ptr::wide_str(s).len() + 1)),
        0.. => Ok(GuestSlice::new(s, len as usize)),
        _ => Err(INVALID_PARAMETER),
    }
}

/// Run `f` with a copy of `text`, which is freed if the program's memory faults.
fn with_copy<R>(text: GuestSlice<u16>, f: impl FnOnce(&[u16]) -> Result<R, NtStatus>) -> Result<R, NtStatus> {
    let (_text, result) = ptr::keeping(text::copied(text)?, |text| f(text));
    result
}

/// `text` as `rtl` reads it.
fn reader(text: &[u16]) -> impl Fn(usize) -> u16 + Clone {
    move |i| text.get(i).copied().unwrap_or_default()
}

/// Give the caller the units `make` sends, once to count them and once to
/// write them. `room` is what `*dst_len` was, the room at `dst`; it becomes the units
/// written, or needed: with no room, that is the answer; with too little, the status
/// is `STATUS_BUFFER_TOO_SMALL`.
fn deliver(
    dst: GuestPtr<u16>,
    dst_len: GuestPtr<i32>,
    room: i32,
    make: impl Fn(&mut dyn FnMut(u16)) -> Result<(), NtStatus>,
) -> Result<usize, NtStatus> {
    let Ok(room) = usize::try_from(room) else { return Err(INVALID_PARAMETER) };
    if room > 0 && dst.is_null() {
        return Err(INVALID_PARAMETER);
    }
    let mut need = 0;
    make(&mut |_| need += 1)?;
    dst_len.write(need as i32);
    if room == 0 || room < need {
        return Ok(need);
    }
    let mut n = 0;
    make(&mut |u| {
        dst.add(n).write(u);
        n += 1;
    })?;
    Ok(need)
}

/// `NTSTATUS RtlNormalizeString(ULONG NormForm, PCWSTR SourceString, LONG
/// SourceStringLength, PWSTR DestinationString, PLONG
/// DestinationStringLength)`: with no room the length is an estimate, given
/// for text that is not Unicode too; with too little, the one to try next.
/// For text that is not Unicode it is where that was noticed (D1159).
#[unsafe(no_mangle)]
pub extern "system" fn RtlNormalizeString(
    form: u32,
    src: GuestPtr<u16>,
    len: i32,
    dst: GuestPtr<u16>,
    dst_len: GuestPtr<i32>,
) -> NtStatus {
    let Some(form) = Form::from_number(form) else { return INVALID_PARAMETER };
    code(units(src, len).and_then(|text| {
        if dst_len.is_null() {
            return Err(INVALID_PARAMETER);
        }
        with_copy(text, |text| {
            let (unit, n) = (reader(text), text.len());
            let room = dst_len.read_once();
            if room == 0 {
                dst_len.write(estimate(form, &unit, n) as i32);
                return Ok(());
            }
            if room > 0
                && !dst.is_null()
                && let Some(at) = first_invalid(&unit, n)
            {
                dst_len.write(at as i32);
                return Err(NO_UNICODE);
            }
            let need = deliver(dst, dst_len, room, |mut emit| {
                normalize::normalize(form, Wide::new(&unit, n), |c| encode(c, &mut emit));
                Ok(())
            })?;
            if need > room as usize {
                dst_len.write(retry(form, &unit, n, room as usize, need) as i32);
                return Err(BUFFER_TOO_SMALL);
            }
            Ok(())
        })
    }))
}

/// `NTSTATUS RtlIsNormalizedString(ULONG NormForm, PCWSTR SourceString, LONG
/// SourceStringLength, PBOOLEAN Normalized)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsNormalizedString(
    form: u32,
    src: GuestPtr<u16>,
    len: i32,
    normalized: GuestPtr<u8>,
) -> NtStatus {
    let Some(form) = Form::from_number(form) else { return INVALID_PARAMETER };
    code(units(src, len).and_then(|text| {
        if normalized.is_null() {
            return Err(INVALID_PARAMETER);
        }
        with_copy(text, |text| {
            let (unit, n) = (reader(text), text.len());
            if first_invalid(&unit, n).is_some() {
                return Err(NO_UNICODE);
            }
            normalized.write(normalize::is_normalized(form, Wide::new(&unit, n)).into());
            Ok(())
        })
    }))
}

fn convert(
    target: Target,
    flags: u32,
    src: GuestPtr<u16>,
    len: i32,
    dst: GuestPtr<u16>,
    dst_len: GuestPtr<i32>,
) -> NtStatus {
    code(units(src, len).and_then(|text| {
        if dst_len.is_null() {
            return Err(INVALID_PARAMETER);
        }
        with_copy(text, |text| {
            let room = dst_len.read_once();
            let need = deliver(dst, dst_len, room, |emit| {
                idn::convert(target, flags, reader(text), text.len(), emit).map_err(|e| match e {
                    idn::Error::Flags => INVALID_PARAMETER,
                    idn::Error::Name => INVALID_IDN,
                    idn::Error::Unicode => NO_UNICODE,
                })
            })?;
            if room != 0 && need > room as usize { Err(BUFFER_TOO_SMALL) } else { Ok(()) }
        })
    }))
}

/// `NTSTATUS RtlIdnToAscii(ULONG Flags, PCWSTR SourceString, LONG
/// SourceStringLength, PWSTR DestinationString, PLONG
/// DestinationStringLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIdnToAscii(
    flags: u32,
    src: GuestPtr<u16>,
    len: i32,
    dst: GuestPtr<u16>,
    dst_len: GuestPtr<i32>,
) -> NtStatus {
    convert(Target::Ascii, flags, src, len, dst, dst_len)
}

/// `NTSTATUS RtlIdnToNameprepUnicode(...)`: `RtlIdnToAscii`'s parameters.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIdnToNameprepUnicode(
    flags: u32,
    src: GuestPtr<u16>,
    len: i32,
    dst: GuestPtr<u16>,
    dst_len: GuestPtr<i32>,
) -> NtStatus {
    convert(Target::Nameprep, flags, src, len, dst, dst_len)
}

/// `NTSTATUS RtlIdnToUnicode(...)`: `RtlIdnToAscii`'s parameters.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIdnToUnicode(
    flags: u32,
    src: GuestPtr<u16>,
    len: i32,
    dst: GuestPtr<u16>,
    dst_len: GuestPtr<i32>,
) -> NtStatus {
    convert(Target::Unicode, flags, src, len, dst, dst_len)
}
