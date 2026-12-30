//! Text of GUIDs, computer names, 8.3 file names and locales, the Unicode
//! test and string searches and buffers (D1277) over `rtl` and `com`'s GUID
//! text.

use com::guid;
use nt_types::abi::{AnsiString, UnicodeString};
use nt_types::{NtStatus, Ptr};
use rtl::localename::{self, MAX_NAME, NAME_FLAGS, NEUTRAL};
use rtl::mem::At;
use rtl::strbuf::{self, StringBuffer};
use rtl::uilang::Lang;
use rtl::{shortname, textuni};

use guest_common::field;

use crate::copies::{Things, copied};
use crate::mem::Guest;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::secabi::Guid;
use crate::secdesc::code;
use crate::strings::{compare_unicode, set};
use crate::text::{self, answer, counted};

const PARAMETER_1: NtStatus = NtStatus::INVALID_PARAMETER_1;
const PARAMETER_2: NtStatus = NtStatus::INVALID_PARAMETER_2;
const PARAMETER_3: NtStatus = NtStatus::INVALID_PARAMETER_3;

type Str = GuestPtr<UnicodeString>;

/// The units of the `UNICODE_STRING` at `s`, which the program has.
fn text_at(s: Str) -> GuestSlice<u16> {
    counted(s.read())
}

// ------------------------------------------------------------------- GUIDs

/// `NTSTATUS RtlGUIDFromString(PCUNICODE_STRING GuidString, GUID *Guid)`:
/// `{8-4-4-4-12}`; what follows the brace is not looked at, as Wine has it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGUIDFromString(s: Str, guid: GuestPtr<Guid>) -> NtStatus {
    let from = text_at(s);
    let mut text = [0; guid::TEXT_UNITS - 1];
    let n = from.len().min(text.len());
    GuestSlice::new(from.ptr(), n).read_into(&mut text[..n]);
    let mut g = [0; 16];
    if !guid::parse_braced(|i| text.get(i).copied().unwrap_or(0), &mut g) {
        return NtStatus::INVALID_PARAMETER;
    }
    guid.write(g);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlStringFromGUID(REFGUID Guid, PUNICODE_STRING GuidString)`:
/// in a new buffer.
#[unsafe(no_mangle)]
pub extern "system" fn RtlStringFromGUID(guid: GuestPtr<Guid>, s: Str) -> NtStatus {
    RtlStringFromGUIDEx(guid, s, 1)
}

/// `NTSTATUS RtlStringFromGUIDEx(PCGUID Guid, PUNICODE_STRING GuidString,
/// BOOLEAN AllocateGuidString)`: 38 units and a terminator (phnt), with small
/// letters (native run 51923981536, D1400).
#[unsafe(no_mangle)]
pub extern "system" fn RtlStringFromGUIDEx(guid: GuestPtr<Guid>, s: Str, allocate: u8) -> NtStatus {
    let text = guid::format(&guid.read()).map(|u| if u < 0x80 { (u as u8).to_ascii_lowercase().into() } else { u });
    code(answer(s, &text[..guid::TEXT_UNITS - 1], allocate != 0, NtStatus::BUFFER_TOO_SMALL))
}

// ---------------------------------------------------------- computers, files

/// Do two strings hold the same name, whatever its case? An empty string is
/// no name, and equal to none (native run 51923981536, D1400).
fn same_name(a: Str, b: Str) -> u8 {
    let (a, b) = (a.read(), b.read());
    (a.length != 0 && compare_unicode(counted(a).iter(), counted(b).iter(), 1) == 0).into()
}

/// `BOOLEAN RtlEqualComputerName(PCUNICODE_STRING ComputerName1,
/// PCUNICODE_STRING ComputerName2)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualComputerName(a: Str, b: Str) -> u8 {
    same_name(a, b)
}

/// `BOOLEAN RtlEqualDomainName(PCUNICODE_STRING DomainName1,
/// PCUNICODE_STRING DomainName2)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEqualDomainName(a: Str, b: Str) -> u8 {
    same_name(a, b)
}

/// `NTSTATUS RtlDnsHostNameToComputerName(PUNICODE_STRING
/// ComputerNameString, PCUNICODE_STRING DnsHostNameString, BOOLEAN
/// AllocateComputerNameString)`: Learn's `DnsHostnameToComputerName`. Its
/// statuses are inferred: `STATUS_INVALID_COMPUTER_NAME` for a name without
/// a computer name, `STATUS_BUFFER_OVERFLOW` for a short buffer (Learn's
/// `ERROR_MORE_DATA`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDnsHostNameToComputerName(computer: Str, host: Str, allocate: u8) -> NtStatus {
    let Some((name, n)) = shortname::computer_name(text_at(host).iter()) else {
        return NtStatus::INVALID_COMPUTER_NAME;
    };
    code(answer(computer, &name[..n], allocate != 0, NtStatus::BUFFER_OVERFLOW))
}

/// `BOOLEAN RtlIsNameLegalDOS8Dot3(PCUNICODE_STRING Name, POEM_STRING
/// OemName, PBOOLEAN NameContainsSpaces)`: a buffer of fewer than 12 bytes
/// for the OEM name takes what fits *(inferred)*.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsNameLegalDOS8Dot3(name: Str, oem: GuestPtr<AnsiString>, spaces: GuestPtr<u8>) -> u8 {
    let Some(legal) = shortname::legal(text_at(name).iter()) else { return 0 };
    if !oem.is_null() {
        let d = oem.read();
        let text = legal.oem();
        let text = &text[..text.len().min(d.maximum_length.into())];
        ptr::write_bytes(GuestPtr::from(d.buffer), text);
        set(oem, AnsiString { length: text.len() as u16, ..d });
    }
    if !spaces.is_null() {
        spaces.write(legal.spaces.into());
    }
    1
}

/// `NTSTATUS RtlGenerate8dot3Name(PCUNICODE_STRING Name, BOOLEAN
/// AllowExtendedCharacters, PGENERATE_NAME_CONTEXT Context, PUNICODE_STRING
/// Name8dot3)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGenerate8dot3Name(
    name: Str,
    extended: u8,
    context: GuestPtr<shortname::Context>,
    short: Str,
) -> NtStatus {
    let long = match text::copied(text_at(name)) {
        Ok(long) => long,
        Err(s) => return s,
    };
    let at = context.addr(); // raw-address: `rtl` loads the structure
    let (long, r) = ptr::keeping(long, |long| {
        let mut state = shortname::Context::load(&Guest, at);
        let r = shortname::generate(long, extended != 0, &mut state);
        state.store(&mut Guest, at);
        r
    });
    drop(long);
    let (text, n) = match r {
        Ok(made) => made,
        Err(s) => return s,
    };
    let d = short.read();
    if usize::from(d.maximum_length) < 2 * n {
        return NtStatus::BUFFER_TOO_SMALL;
    }
    GuestSlice::new(d.buffer.into(), n).copy_from(&text[..n]);
    set(short, UnicodeString { length: 2 * n as u16, ..d });
    NtStatus::SUCCESS
}

/// `BOOLEAN RtlIsNameInUnUpcasedExpression(PCUNICODE_STRING Expression,
/// PCUNICODE_STRING Name, BOOLEAN IgnoreCase, PWCH UpcaseTable)`:
/// `RtlIsNameInExpression` for an expression in any case; without a table,
/// the system's upper case.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsNameInUnUpcasedExpression(
    expr: Str,
    name: Str,
    ignore_case: u8,
    table: GuestPtr<u16>,
) -> u8 {
    let Ok(texts) = text::copied_all([expr, name].map(text_at)) else { return 0 };
    let own = ignore_case != 0 && !table.is_null();
    let ([expr, name], ()) = ptr::keeping(texts, |texts| {
        if own {
            texts.iter_mut().flatten().for_each(|u| *u = table.add((*u).into()).read());
        }
    });
    rtl::wildcard::matches(&expr, &name, ignore_case != 0 && !own).into()
}

// ----------------------------------------------------------------- locales

/// The NUL-terminated name at `at`, up to one unit more than a name has.
fn locale_units(at: GuestPtr<u16>) -> impl Iterator<Item = u16> {
    (0..=MAX_NAME).map(move |i| at.add(i).read_once()).take_while(|&u| u != 0)
}

fn locale_named(name: GuestPtr<u16>, flags: u32, allowed: u32) -> Result<Lang, NtStatus> {
    if name.is_null() {
        return Err(PARAMETER_1);
    }
    if flags & !allowed != 0 {
        return Err(PARAMETER_3);
    }
    localename::by_name(locale_units(name), flags).ok_or(PARAMETER_1)
}

/// Answer the name of a locale, which is ASCII, as [`answer`] does.
fn answer_name(dst: Str, name: &str, allocate: bool) -> Result<(), NtStatus> {
    let mut units = [0; MAX_NAME];
    let n = name.len().min(MAX_NAME);
    units.iter_mut().zip(name.bytes()).for_each(|(to, b)| *to = b.into());
    answer(dst, &units[..n], allocate, NtStatus::BUFFER_TOO_SMALL)
}

/// Has the string at `s`, which may be NULL, no buffer?
fn lacks_buffer(s: Str) -> bool {
    s.is_null() || GuestPtr::from(field!(s, UnicodeString.buffer).read_once()).is_null()
}

/// `NTSTATUS RtlLocaleNameToLcid(PCWSTR LocaleName, PLCID lcid, ULONG
/// Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLocaleNameToLcid(name: GuestPtr<u16>, lcid: GuestPtr<u32>, flags: u32) -> NtStatus {
    if lcid.is_null() {
        return PARAMETER_2;
    }
    code(locale_named(name, flags, NAME_FLAGS).map(|l| lcid.write(l.id.into())))
}

/// `BOOLEAN RtlIsValidLocaleName(PCWSTR LocaleName, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsValidLocaleName(name: GuestPtr<u16>, flags: u32) -> u8 {
    locale_named(name, flags, NEUTRAL).is_ok().into()
}

/// `NTSTATUS RtlLcidToLocaleName(LCID lcid, PUNICODE_STRING LocaleName,
/// ULONG Flags, BOOLEAN AllocateDestinationString)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLcidToLocaleName(lcid: u32, name: Str, flags: u32, allocate: u8) -> NtStatus {
    if name.is_null() {
        return PARAMETER_2;
    }
    if flags & !NEUTRAL != 0 {
        return PARAMETER_3;
    }
    let Some(l) = localename::by_lcid(lcid, flags) else { return PARAMETER_1 };
    code(answer_name(name, l.name, allocate != 0))
}

/// `NTSTATUS RtlGetParentLocaleName(PCWSTR LocaleName, PUNICODE_STRING
/// ParentLocaleName, ULONG Flags, BOOLEAN AllocateDestinationString)`: the
/// string and its buffer may not be null even when a new one is made (phnt).
/// A neutral locale is only a name with `RTL_LOCALE_ALLOW_NEUTRAL_NAMES`
/// (native run 51923981536, D1400).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetParentLocaleName(name: GuestPtr<u16>, parent: Str, flags: u32, allocate: u8) -> NtStatus {
    if lacks_buffer(parent) {
        return PARAMETER_2;
    }
    let named = locale_named(name, flags, NEUTRAL);
    code(named.and_then(|l| answer_name(parent, localename::parent(l), allocate != 0)))
}

/// `BOOLEAN RtlCultureNameToLCID(PCUNICODE_STRING String, PLCID Lcid)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCultureNameToLCID(name: Str, lcid: GuestPtr<u32>) -> u8 {
    if name.is_null() || lcid.is_null() {
        return 0;
    }
    let Some(l) = localename::by_name(text_at(name).iter(), NEUTRAL) else { return 0 };
    lcid.write(l.id.into());
    1
}

/// `BOOLEAN RtlLCIDToCultureName(LCID Lcid, PUNICODE_STRING String)`: into
/// the string's own buffer (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlLCIDToCultureName(lcid: u32, name: Str) -> u8 {
    if lacks_buffer(name) {
        return 0;
    }
    let Some(l) = localename::by_lcid(lcid, NEUTRAL) else { return 0 };
    answer_name(name, l.name, false).is_ok().into()
}

/// `NTSTATUS RtlConvertLCIDToString(LCID LcidValue, ULONG Base, ULONG
/// Padding, PWSTR pResultBuf, ULONG Size)`: `RtlIntegerToUnicode`'s digits
/// after zeroes up to `Padding` digits (phnt). A buffer without room for
/// them and the terminator is `STATUS_BUFFER_OVERFLOW`, as in
/// `RtlIntegerToChar` *(inferred)*.
#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertLCIDToString(
    lcid: u32,
    base: u32,
    padding: u32,
    out: GuestPtr<u16>,
    size: u32,
) -> NtStatus {
    let mut digits = [0; 64];
    let digits = match rtl::number::format(lcid.into(), base, &mut digits) {
        Ok(d) => d,
        Err(s) => return s,
    };
    let pad = (padding as usize).saturating_sub(digits.len());
    if pad + digits.len() >= size as usize {
        return NtStatus::BUFFER_OVERFLOW;
    }
    for (i, b) in core::iter::repeat_n(b'0', pad).chain(digits.iter().copied()).chain([0]).enumerate() {
        out.add(i).write(b.into());
    }
    NtStatus::SUCCESS
}

// ------------------------------------------------------------ tests, search

/// `BOOLEAN RtlIsTextUnicode(PVOID Buffer, ULONG Size, PULONG Result)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsTextUnicode(buffer: GuestPtr<u8>, size: u32, result: GuestPtr<u32>) -> u8 {
    let len = if buffer.is_null() { 0 } else { size as usize };
    // The text is looked at in place: nothing is written by what it says.
    let text = ptr::bytes(buffer.addr(), len); // raw-address: `ptr::bytes` has numbers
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
pub extern "system" fn RtlFindUnicodeSubstring(full: Str, search: Str, ignore_case: u8) -> GuestPtr<u16> {
    let (full, search) = (text_at(full), text_at(search));
    let n = search.len();
    let mut places = (0..(full.len() + 1).saturating_sub(n)).map(|i| full.ptr().add(i));
    let is_there =
        |at: &GuestPtr<u16>| compare_unicode(GuestSlice::new(*at, n).iter(), search.iter(), ignore_case) == 0;
    places.find(is_there).unwrap_or_default()
}

/// The program's `RTL_UNICODE_STRING_BUFFER`.
type Growing = GuestPtr<Buffer>;
type Buffer = StringBuffer<Ptr>; // raw-address: this width's layout

/// Where `rtl` finds it.
fn growing(buffer: Growing) -> At<Buffer> {
    At::new(buffer.addr()) // raw-address: `rtl` has its own kind of address
}

/// The text of `s`, for `rtl`.
fn piece(s: UnicodeString) -> strbuf::Text {
    let units = counted(s);
    strbuf::Text { at: At::new(units.ptr().addr()), units: units.len() as u32 } // raw-address: as above
}

/// `NTSTATUS RtlMultiAppendUnicodeStringBuffer(PRTL_UNICODE_STRING_BUFFER
/// Buffer, ULONG BufferCount, PCUNICODE_STRING Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlMultiAppendUnicodeStringBuffer(buffer: Growing, count: u32, source: Str) -> NtStatus {
    let texts = match copied(GuestSlice::new(source, count as usize)) {
        Ok(texts) => texts,
        Err(s) => return s,
    };
    let append = |texts: &mut Things<UnicodeString>| {
        strbuf::append_strings(&mut Guest, growing(buffer), texts.iter().copied().map(piece))
    };
    code(ptr::keeping(texts, append).1)
}

/// `NTSTATUS RtlAppendPathElement(ULONG Flags, PRTL_UNICODE_STRING_BUFFER
/// Buffer, PCUNICODE_STRING Source)`: a fault leaves the string as it was, where Windows
/// has its new length by then (run A41).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAppendPathElement(flags: u32, buffer: Growing, source: Str) -> NtStatus {
    code(strbuf::append_path(&mut Guest, flags, growing(buffer), piece(source.read())))
}
