//! `lstr*`, and `uaw_*` for texts at odd addresses. As on Windows the 64-bit `lstrlen`,
//! `lstrcpy`, `lstrcpyn` and `lstrcat` catch the fault of a bad pointer and answer 0 or
//! NULL; the 32-bit ones and `lstrcmp` leave it to the program (runs B34 and B35). NULL is
//! such a pointer, but for `lstrlen` and `lstrcmp`.

use core::cmp::Ordering;

use crate::ansi::Page;
use crate::answer::*;
use crate::nls::{Compared, compare};
use crate::ptr::{GuestPtr, GuestSlice, copy_places, or_fault, wide_str};
use crate::text::Char;

#[cfg(all(windows, not(target_arch = "x86")))]
use {crate::nt::imports as ntdll, crate::ptr::caught_landing, guest_common::field, nt_types::abi::ExceptionRecord};

const NORM_IGNORECASE: u32 = 1;

/// `body`'s answer, or NULL when a place of the program's is bad.
fn caught<T>(body: impl FnOnce() -> GuestPtr<T>) -> GuestPtr<T> {
    or_fault(body).unwrap_or(GuestPtr::null())
}

/// The characters of the text at `at`; NULL has none.
fn length<T: Char>(at: GuestPtr<T>) -> i32 {
    if at.is_null() { 0 } else { or_fault(|| T::length(at) as i32).unwrap_or(0) }
}

/// `n` characters of `from` and a NUL to `to`. The text may lie over itself.
fn copy<T: Char>(to: GuestPtr<T>, from: GuestPtr<T>, n: usize) {
    copy_places(to, from, n);
    to.add(n).write(T::default());
}

/// The text `from` to `to`, behind the text that is there with `append`.
fn copy_text<T: Char>(to: GuestPtr<T>, from: GuestPtr<T>, append: bool) -> GuestPtr<T> {
    caught(|| {
        let end = if append { to.add(T::length(to)) } else { to };
        copy(end, from, T::length(from));
        to
    })
}

/// The start of `from` that fits in `room` characters with its NUL. No room is no copy, and
/// a negative one is all the room there is (run B34).
fn copy_start<T: Char>(to: GuestPtr<T>, from: GuestPtr<T>, room: i32) -> GuestPtr<T> {
    let Some(most) = (room as u32 as usize).checked_sub(1) else { return to };
    caught(|| {
        // Not a character behind what is wanted is read.
        let n = (0..most).find(|&i| from.add(i).read() == T::default()).unwrap_or(most);
        copy(to, from, n);
        to
    })
}

/// The order of NULL and a text, if one of the two is NULL: NULL is the first.
fn order_of_null<T>(a: GuestPtr<T>, b: GuestPtr<T>) -> Option<Ordering> {
    (a.is_null() || b.is_null()).then(|| b.is_null().cmp(&a.is_null()))
}

/// The order that `CompareString` gives two texts, for NULL with an error.
fn order<T: Compared>(a: GuestPtr<T>, b: GuestPtr<T>, flags: u32) -> i32 {
    let order = match order_of_null(a, b) {
        Some(order) => or(Err(Win32::INVALID_PARAMETER), order),
        None => or(compare(flags, Page::process(), (a, -1), (b, -1)), Ordering::Equal),
    };
    order as i32
}

/// `int lstrlenW(LPCWSTR lpString)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrlenW(text: GuestPtr<u16>) -> i32 {
    length(text)
}

/// `int lstrlenA(LPCSTR lpString)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrlenA(text: GuestPtr<u8>) -> i32 {
    length(text)
}

/// `LPWSTR lstrcpyW(LPWSTR lpString1, LPCWSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcpyW(to: GuestPtr<u16>, from: GuestPtr<u16>) -> GuestPtr<u16> {
    copy_text(to, from, false)
}

/// `LPSTR lstrcpyA(LPSTR lpString1, LPCSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcpyA(to: GuestPtr<u8>, from: GuestPtr<u8>) -> GuestPtr<u8> {
    copy_text(to, from, false)
}

/// `LPWSTR lstrcpynW(LPWSTR lpString1, LPCWSTR lpString2, int iMaxLength)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcpynW(to: GuestPtr<u16>, from: GuestPtr<u16>, room: i32) -> GuestPtr<u16> {
    copy_start(to, from, room)
}

/// `LPSTR lstrcpynA(LPSTR lpString1, LPCSTR lpString2, int iMaxLength)`: it counts bytes, in
/// a UTF-8 process too (run B35).
#[unsafe(no_mangle)]
pub extern "system" fn lstrcpynA(to: GuestPtr<u8>, from: GuestPtr<u8>, room: i32) -> GuestPtr<u8> {
    copy_start(to, from, room)
}

/// `LPWSTR lstrcatW(LPWSTR lpString1, LPCWSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcatW(to: GuestPtr<u16>, from: GuestPtr<u16>) -> GuestPtr<u16> {
    copy_text(to, from, true)
}

/// `LPSTR lstrcatA(LPSTR lpString1, LPCSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcatA(to: GuestPtr<u8>, from: GuestPtr<u8>) -> GuestPtr<u8> {
    copy_text(to, from, true)
}

/// `int lstrcmpW(LPCWSTR lpString1, LPCWSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcmpW(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    order(a, b, 0)
}

/// `int lstrcmpiW(LPCWSTR lpString1, LPCWSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcmpiW(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    order(a, b, NORM_IGNORECASE)
}

/// `int lstrcmpA(LPCSTR lpString1, LPCSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcmpA(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32 {
    order(a, b, 0)
}

/// `int lstrcmpiA(LPCSTR lpString1, LPCSTR lpString2)`
#[unsafe(no_mangle)]
pub extern "system" fn lstrcmpiA(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32 {
    order(a, b, NORM_IGNORECASE)
}

// ------------------------------------------------------------ uaw_*

/// `int uaw_lstrlenW(PCUWSTR String)`: every text may be at an odd address here.
#[unsafe(no_mangle)]
pub extern "system" fn uaw_lstrlenW(text: GuestPtr<u16>) -> i32 {
    length(text)
}

/// `int uaw_lstrcmpW(PCUWSTR String1, PCUWSTR String2)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_lstrcmpW(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    order(a, b, 0)
}

/// `int uaw_lstrcmpiW(PCUWSTR String1, PCUWSTR String2)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_lstrcmpiW(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    order(a, b, NORM_IGNORECASE)
}

/// `size_t uaw_wcslen(PCUWSTR String)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_wcslen(text: GuestPtr<u16>) -> usize {
    wide_str(text).len()
}

/// `PUWSTR uaw_wcscpy(PUWSTR Destination, PCUWSTR Source)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_wcscpy(to: GuestPtr<u16>, from: GuestPtr<u16>) -> GuestPtr<u16> {
    copy_text(to, from, false)
}

/// `int uaw_wcsicmp(PCUWSTR String1, PCUWSTR String2)`: the order of the units' upper case.
#[unsafe(no_mangle)]
pub extern "system" fn uaw_wcsicmp(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    let upper = |text| wide_str(text).iter().map(rtl::case::upcase);
    order_of_null(a, b).unwrap_or_else(|| upper(a).cmp(upper(b))) as i32
}

/// The text at `at` with its NUL, which the two searches look for too.
fn with_nul(at: GuestPtr<u16>) -> GuestSlice<u16> {
    GuestSlice::new(at, u16::length(at) + 1)
}

/// `PUWSTR uaw_wcschr(PCUWSTR String, WCHAR Character)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_wcschr(text: GuestPtr<u16>, unit: u16) -> GuestPtr<u16> {
    with_nul(text).iter().position(|u| u == unit).map_or(GuestPtr::null(), |i| text.add(i))
}

/// `PUWSTR uaw_wcsrchr(PCUWSTR String, WCHAR Character)`
#[unsafe(no_mangle)]
pub extern "system" fn uaw_wcsrchr(text: GuestPtr<u16>, unit: u16) -> GuestPtr<u16> {
    let last = with_nul(text).iter().enumerate().filter(|&(_, u)| u == unit).last();
    last.map_or(GuestPtr::null(), |(i, _)| text.add(i))
}

/// The language handler of [`or_fault`]'s frame, which `ptr.rs`'s assembly names: every
/// exception ends the call.
#[cfg(all(windows, not(target_arch = "x86")))]
pub(crate) extern "system" fn catch(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<u8>,
    context: GuestPtr<u8>,
    _dispatcher: GuestPtr<u8>,
) -> u32 {
    const CONTINUE_SEARCH: u32 = 1;
    if field!(record, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND == 0 {
        ntdll::RtlUnwindEx(frame, caught_landing(), record, GuestPtr::null(), context, GuestPtr::null());
    }
    CONTINUE_SEARCH
}
