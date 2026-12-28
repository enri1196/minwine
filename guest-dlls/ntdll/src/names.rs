//! Text of GUIDs, computer names, 8.3 file names and locales, the Unicode
//! test and string searches and buffers (D1277) over `rtl` and `com`'s GUID
//! text.

use com::guid;
use nt_types::abi::{AnsiString, BuffPtr, UnicodeString};
use nt_types::{NtStatus, Ptr, narrow, wide};
use rtl::localename::{self, MAX_NAME, NAME_FLAGS, NEUTRAL};
use rtl::uilang::Lang;
use rtl::{shortname, strbuf, textuni};

use crate::mem::Guest;
use crate::ptr::{self, GuestPtr, GuestSlice, write_u32};
use crate::strings::{caller_buffer, compare_unicode, set, units, us_units};
use crate::text;

const PARAMETER_1: NtStatus = NtStatus::INVALID_PARAMETER_1;
const PARAMETER_2: NtStatus = NtStatus::INVALID_PARAMETER_2;
const PARAMETER_3: NtStatus = NtStatus::INVALID_PARAMETER_3;

fn raw(r: Result<(), NtStatus>) -> u32 {
    r.err().unwrap_or(NtStatus::SUCCESS).to_raw()
}

fn string(at: Ptr) -> UnicodeString {
    GuestPtr::<UnicodeString>::new(wide(at)).read()
}

/// Answer `text` with its terminator: in a new buffer, which the caller
/// frees with `RtlFreeUnicodeString`, or in `dst`'s own.
fn answer(dst: Ptr, text: impl ExactSizeIterator<Item = u16>, allocate: bool, small: NtStatus) -> Result<(), NtStatus> {
    let at = GuestPtr::<UnicodeString>::new(wide(dst));
    let length = 2 * text.len() as u16;
    let mut d = at.read();
    if allocate {
        let buffer = caller_buffer(u64::from(length) + 2).ok_or(NtStatus::NO_MEMORY)?;
        d = UnicodeString { length, maximum_length: length + 2, buffer: BuffPtr::new(buffer) };
    } else if d.maximum_length < length + 2 {
        return Err(small);
    }
    let out = GuestPtr::from(d.buffer);
    for (i, u) in text.chain([0]).enumerate() {
        out.add(i).write(u);
    }
    set(at, UnicodeString { length, ..d });
    Ok(())
}

// ------------------------------------------------------------------- GUIDs

/// `NTSTATUS RtlGUIDFromString(PCUNICODE_STRING GuidString, GUID *Guid)`:
/// `{8-4-4-4-12}`; what follows the brace is not looked at, as Wine has it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGUIDFromString(s: Ptr, guid: Ptr) -> u32 {
    let s = string(s);
    let len = (usize::from(s.length) / 2).min(guid::TEXT_UNITS - 1);
    let text = GuestSlice::new(GuestPtr::from(s.buffer), len);
    let mut g = [0; 16];
    if !guid::parse_braced(|i| if i < len { text.get(i) } else { 0 }, &mut g) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    GuestPtr::<[u8; 16]>::new(wide(guid)).write(g);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlStringFromGUID(REFGUID Guid, PUNICODE_STRING GuidString)`:
/// in a new buffer.
#[unsafe(no_mangle)]
pub extern "system" fn RtlStringFromGUID(guid: Ptr, s: Ptr) -> u32 {
    RtlStringFromGUIDEx(guid, s, 1)
}

/// `NTSTATUS RtlStringFromGUIDEx(PCGUID Guid, PUNICODE_STRING GuidString,
/// BOOLEAN AllocateGuidString)`: 38 units and a terminator (phnt), with small
/// letters (native run 51923981536, D1400).
#[unsafe(no_mangle)]
pub extern "system" fn RtlStringFromGUIDEx(guid: Ptr, s: Ptr, allocate: u8) -> u32 {
    let text = guid::format(&GuestPtr::new(wide(guid)).read());
    let text =
        text[..guid::TEXT_UNITS - 1].iter().map(|&u| if u < 0x80 { (u as u8).to_ascii_lowercase().into() } else { u });
    raw(answer(s, text, allocate != 0, NtStatus::BUFFER_TOO_SMALL))
}

// ---------------------------------------------------------- computers, files

/// Do two strings hold the same name, whatever its case? An empty string is
/// no name, and equal to none (native run 51923981536, D1400).
fn same_name(a: Ptr, b: Ptr) -> u8 {
    let (a, b) = (string(a), string(b));
    (a.length != 0 && compare_unicode(us_units(a), us_units(b), 1) == 0).into()
}

/// `BOOLEAN RtlEqualComputerName(PCUNICODE_STRING ComputerName1,
/// PCUNICODE_STRING ComputerName2)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualComputerName(a: Ptr, b: Ptr) -> u8 {
    same_name(a, b)
}

/// `BOOLEAN RtlEqualDomainName(PCUNICODE_STRING DomainName1,
/// PCUNICODE_STRING DomainName2)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualDomainName(a: Ptr, b: Ptr) -> u8 {
    same_name(a, b)
}

/// `NTSTATUS RtlDnsHostNameToComputerName(PUNICODE_STRING
/// ComputerNameString, PCUNICODE_STRING DnsHostNameString, BOOLEAN
/// AllocateComputerNameString)`: Learn's `DnsHostnameToComputerName`. Its
/// statuses are inferred: `STATUS_INVALID_COMPUTER_NAME` for a name without
/// a computer name, `STATUS_BUFFER_OVERFLOW` for a short buffer (Learn's
/// `ERROR_MORE_DATA`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDnsHostNameToComputerName(computer: Ptr, host: Ptr, allocate: u8) -> u32 {
    let Some((name, n)) = shortname::computer_name(us_units(string(host))) else {
        return NtStatus::INVALID_COMPUTER_NAME.to_raw();
    };
    raw(answer(computer, name[..n].iter().copied(), allocate != 0, NtStatus::BUFFER_OVERFLOW))
}

/// `BOOLEAN RtlIsNameLegalDOS8Dot3(PCUNICODE_STRING Name, POEM_STRING
/// OemName, PBOOLEAN NameContainsSpaces)`: a buffer of fewer than 12 bytes
/// for the OEM name takes what fits *(inferred)*.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsNameLegalDOS8Dot3(name: Ptr, oem: Ptr, spaces: Ptr) -> u8 {
    let Some(legal) = shortname::legal(us_units(string(name))) else { return 0 };
    let oem = GuestPtr::<AnsiString>::new(wide(oem));
    if !oem.is_null() {
        let d = oem.read();
        let text = legal.oem();
        let text = &text[..text.len().min(d.maximum_length.into())];
        ptr::write_bytes(GuestPtr::from(d.buffer), text);
        set(oem, AnsiString { length: text.len() as u16, ..d });
    }
    if spaces != 0 {
        ptr::write_u8(wide(spaces), legal.spaces.into());
    }
    1
}

/// `NTSTATUS RtlGenerate8dot3Name(PCUNICODE_STRING Name, BOOLEAN
/// AllowExtendedCharacters, PGENERATE_NAME_CONTEXT Context, PUNICODE_STRING
/// Name8dot3)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGenerate8dot3Name(name: Ptr, extended: u8, context: Ptr, short: Ptr) -> u32 {
    let long = match text::copied(text::counted(string(name))) {
        Ok(long) => long,
        Err(s) => return s.to_raw(),
    };
    let (_, r) = ptr::keeping(long, |long| {
        let mut state = shortname::Context::load(&Guest, wide(context));
        let r = shortname::generate(long, extended != 0, &mut state);
        state.store(&mut Guest, wide(context));
        r
    });
    let (text, n) = match r {
        Ok(v) => v,
        Err(s) => return s.to_raw(),
    };
    let at = GuestPtr::<UnicodeString>::new(wide(short));
    let d = at.read();
    if usize::from(d.maximum_length) < 2 * n {
        return NtStatus::BUFFER_TOO_SMALL.to_raw();
    }
    GuestSlice::new(GuestPtr::from(d.buffer), n).copy_from(&text[..n]);
    set(at, UnicodeString { length: 2 * n as u16, ..d });
    NtStatus::SUCCESS.to_raw()
}

/// `BOOLEAN RtlIsNameInUnUpcasedExpression(PCUNICODE_STRING Expression,
/// PCUNICODE_STRING Name, BOOLEAN IgnoreCase, PWCH UpcaseTable)`:
/// `RtlIsNameInExpression` for an expression in any case; without a table,
/// the system's upper case.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsNameInUnUpcasedExpression(expr: Ptr, name: Ptr, ignore_case: u8, table: Ptr) -> u8 {
    let (expr, name) = (string(expr), string(name));
    let Ok(texts) = text::copied_all([expr, name].map(text::counted)) else { return 0 };
    let own = ignore_case != 0 && table != 0;
    let table = GuestPtr::<u16>::new(wide(table));
    let ([expr, name], ()) = ptr::keeping(texts, |texts| {
        if own {
            texts.iter_mut().flatten().for_each(|u| *u = table.add((*u).into()).read());
        }
    });
    rtl::wildcard::matches(&expr, &name, ignore_case != 0 && !own).into()
}

// ----------------------------------------------------------------- locales

/// The NUL-terminated name at `at`, up to one unit more than a name has.
fn locale_units(at: Ptr) -> impl Iterator<Item = u16> {
    let at = GuestPtr::<u16>::new(wide(at));
    (0..=MAX_NAME).map(move |i| at.add(i).read()).take_while(|&u| u != 0)
}

fn locale_named(name: Ptr, flags: u32, allowed: u32) -> Result<Lang, NtStatus> {
    if name == 0 {
        return Err(PARAMETER_1);
    }
    if flags & !allowed != 0 {
        return Err(PARAMETER_3);
    }
    localename::by_name(locale_units(name), flags).ok_or(PARAMETER_1)
}

/// `NTSTATUS RtlLocaleNameToLcid(PCWSTR LocaleName, PLCID lcid, ULONG
/// Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLocaleNameToLcid(name: Ptr, lcid: Ptr, flags: u32) -> u32 {
    if lcid == 0 {
        return PARAMETER_2.to_raw();
    }
    raw(locale_named(name, flags, NAME_FLAGS).map(|l| write_u32(wide(lcid), l.id.into())))
}

/// `BOOLEAN RtlIsValidLocaleName(PCWSTR LocaleName, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsValidLocaleName(name: Ptr, flags: u32) -> u8 {
    locale_named(name, flags, NEUTRAL).is_ok().into()
}

/// `NTSTATUS RtlLcidToLocaleName(LCID lcid, PUNICODE_STRING LocaleName,
/// ULONG Flags, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLcidToLocaleName(lcid: u32, name: Ptr, flags: u32, allocate: u8) -> u32 {
    if name == 0 {
        return PARAMETER_2.to_raw();
    }
    if flags & !NEUTRAL != 0 {
        return PARAMETER_3.to_raw();
    }
    let Some(l) = localename::by_lcid(lcid, flags) else { return PARAMETER_1.to_raw() };
    raw(answer(name, l.name.bytes().map(u16::from), allocate != 0, NtStatus::BUFFER_TOO_SMALL))
}

/// `NTSTATUS RtlGetParentLocaleName(PCWSTR LocaleName, PUNICODE_STRING
/// ParentLocaleName, ULONG Flags, BOOLEAN AllocateDestinationString)`: the
/// string and its buffer may not be null even when a new one is made (phnt).
/// A neutral locale is only a name with `RTL_LOCALE_ALLOW_NEUTRAL_NAMES`
/// (native run 51923981536, D1400).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetParentLocaleName(name: Ptr, parent: Ptr, flags: u32, allocate: u8) -> u32 {
    if parent == 0 || string(parent).buffer.addr() == 0 {
        return PARAMETER_2.to_raw();
    }
    raw(locale_named(name, flags, NEUTRAL).and_then(|l| {
        let text = localename::parent(l).bytes().map(u16::from);
        answer(parent, text, allocate != 0, NtStatus::BUFFER_TOO_SMALL)
    }))
}

/// `BOOLEAN RtlCultureNameToLCID(PCUNICODE_STRING String, PLCID Lcid)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCultureNameToLCID(name: Ptr, lcid: Ptr) -> u8 {
    if name == 0 || lcid == 0 {
        return 0;
    }
    let Some(l) = localename::by_name(us_units(string(name)), NEUTRAL) else { return 0 };
    write_u32(wide(lcid), l.id.into());
    1
}

/// `BOOLEAN RtlLCIDToCultureName(LCID Lcid, PUNICODE_STRING String)`: into
/// the string's own buffer (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlLCIDToCultureName(lcid: u32, name: Ptr) -> u8 {
    if name == 0 || string(name).buffer.addr() == 0 {
        return 0;
    }
    let Some(l) = localename::by_lcid(lcid, NEUTRAL) else { return 0 };
    answer(name, l.name.bytes().map(u16::from), false, NtStatus::BUFFER_TOO_SMALL).is_ok().into()
}

/// `NTSTATUS RtlConvertLCIDToString(LCID LcidValue, ULONG Base, ULONG
/// Padding, PWSTR pResultBuf, ULONG Size)`: `RtlIntegerToUnicode`'s digits
/// after zeroes up to `Padding` digits (phnt). A buffer without room for
/// them and the terminator is `STATUS_BUFFER_OVERFLOW`, as in
/// `RtlIntegerToChar` *(inferred)*.
#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertLCIDToString(lcid: u32, base: u32, padding: u32, out: Ptr, size: u32) -> u32 {
    let mut digits = [0; 64];
    let digits = match rtl::number::format(lcid.into(), base, &mut digits) {
        Ok(d) => d,
        Err(s) => return s.to_raw(),
    };
    let pad = (padding as usize).saturating_sub(digits.len());
    if pad + digits.len() >= size as usize {
        return NtStatus::BUFFER_OVERFLOW.to_raw();
    }
    let to = GuestPtr::<u16>::new(wide(out));
    for (i, b) in core::iter::repeat_n(b'0', pad).chain(digits.iter().copied()).chain([0]).enumerate() {
        to.add(i).write(b.into());
    }
    NtStatus::SUCCESS.to_raw()
}

// ------------------------------------------------------------ tests, search

/// `BOOLEAN RtlIsTextUnicode(PVOID Buffer, ULONG Size, PULONG Result)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsTextUnicode(buffer: Ptr, size: u32, result: Ptr) -> u8 {
    let text = if buffer == 0 { &[][..] } else { ptr::bytes(wide(buffer), size as usize) };
    let result = GuestPtr::<u32>::new(wide(result));
    let (yes, passed) = textuni::is_unicode(text, (!result.is_null()).then(|| result.read()));
    if !result.is_null() {
        result.write(passed);
    }
    yes.into()
}

/// `PWCHAR RtlFindUnicodeSubstring(PCUNICODE_STRING FullString,
/// PCUNICODE_STRING SearchString, BOOLEAN CaseInSensitive)`: where it first
/// stands, or NULL. The empty string stands at the start *(inferred)*.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindUnicodeSubstring(full: Ptr, search: Ptr, ignore_case: u8) -> Ptr {
    let (full, search) = (string(full), string(search));
    let (len, n) = (usize::from(full.length) / 2, usize::from(search.length) / 2);
    let found = (0..(len + 1).saturating_sub(n))
        .map(|i| full.buffer.add(i).addr())
        .find(|&at| compare_unicode(units(at, n), us_units(search), ignore_case) == 0);
    narrow(found.unwrap_or(0))
}

/// `NTSTATUS RtlMultiAppendUnicodeStringBuffer(PRTL_UNICODE_STRING_BUFFER
/// Buffer, ULONG BufferCount, PCUNICODE_STRING Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlMultiAppendUnicodeStringBuffer(buffer: Ptr, count: u32, source: Ptr) -> u32 {
    raw(strbuf::append_strings(&mut Guest, wide(buffer), wide(source), count))
}

/// `NTSTATUS RtlAppendPathElement(ULONG Flags, PRTL_UNICODE_STRING_BUFFER
/// Buffer, PCUNICODE_STRING Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendPathElement(flags: u32, buffer: Ptr, source: Ptr) -> u32 {
    raw(strbuf::append_path(&mut Guest, flags, wide(buffer), wide(source)))
}
