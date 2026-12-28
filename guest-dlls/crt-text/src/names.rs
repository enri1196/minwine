//! Names of files and directories (D105, D182, D893, moved here from ucrtbase
//! by D1328): narrow names in the file code page of the calling runtime's
//! locale, current directories, temporary names and `_searchenv`, over
//! kernelbase's wide functions. An OS error goes through the runtime's
//! [`Crt::os_error`].

use core::sync::atomic::{AtomicU32, Ordering};

use crt::abi::Diskfree;
use crt::fileinfo;
use guest_common::field;
use guest_common::ptr::{GuestPtr, start_of, start_of_mut};

use crate::block::Block;
use crate::environ::{EnvUnit, NoMemory, own_text, with_value};
use crate::errno::{self, EACCES, EEXIST, EINVAL, ENOENT, ERANGE};
use crate::imports::*;
use crate::locale::file_codepage_in;
use crate::process::widen;
use crate::runtime::Runtime;
use crate::unit::{Unit, copy_units, length_within, touch};
use crate::{Crt, invalid};

const INVALID_ATTRIBUTES: u32 = u32::MAX;

/// `MAX_PATH`, the size `_fullpath` allocates when given no buffer.
pub const MAX_PATH: usize = 260;

/// The ANSI code page.
pub const CP_ACP: u32 = 0;

/// A block with the narrow `text`, in the code page `cp`, in UTF-16; a failure
/// is recorded in `st`.
pub fn widen_text<S: Crt>(st: S, cp: u32, text: GuestPtr<u8>) -> Option<Block<S, u16>> {
    let n = MultiByteToWideChar(cp, 0, text, -1, GuestPtr::null(), 0);
    let wide = if n > 0 { Some(Block::new(st, n as usize)?) } else { None };
    // The program may have changed the text since: then it need not fit.
    if let Some(wide) = wide
        && MultiByteToWideChar(cp, 0, text, -1, wide.ptr(), n) > 0
    {
        return Some(wide);
    }
    st.os_error(GetLastError());
    None
}

/// A block with the wide `text` in the code page `cp`; a failure is recorded in
/// `st`.
pub fn narrow_text<S: Crt>(st: S, cp: u32, text: GuestPtr<u16>) -> Option<Block<S, u8>> {
    let n = needed::<u8>(cp, text);
    let narrow = if n > 0 { Some(Block::new(st, n)?) } else { None };
    if let Some(narrow) = narrow
        && u8::store(cp, narrow.ptr(), n, text)
    {
        return Some(narrow);
    }
    st.os_error(GetLastError());
    None
}

/// The narrow name at `path` in UTF-16: the file code page of `st`'s locale, a
/// failure recorded in `st` (D888, D890).
pub fn widen_in<S: Crt>(st: S, path: GuestPtr<u8>) -> Option<Block<S, u16>> {
    widen_text(st, file_codepage_in(st), path)
}

/// Run `f` on the wide form of the narrow name `path` ([`widen_in`]).
pub fn with_wide_in<T>(st: impl Crt, path: GuestPtr<u8>, fail: T, f: impl FnOnce(GuestPtr<u16>) -> T) -> T {
    match widen_in(st, path) {
        Some(wide) => f(wide.ptr()),
        None => fail,
    }
}

/// The width of a file's name.
pub trait NameUnit: Unit {
    /// Run `f` on `name` in UTF-16: a narrow one converts as every narrow name
    /// ([`with_wide_in`]), a wide one is used as it is. `None`, recorded in `st`,
    /// when it does not convert.
    fn with_wide<T>(st: impl Crt, name: GuestPtr<Self>, f: impl FnOnce(GuestPtr<u16>) -> T) -> Option<T>;
    /// A copy of `name` in UTF-16, which the program cannot change; `None`, recorded in
    /// `st`, when it does not convert.
    fn wide_copy<S: Crt>(st: S, name: GuestPtr<Self>) -> Option<Block<S, u16>>;
    /// The units `text` takes in this width with its NUL, in the code page `cp`;
    /// 0 when it does not convert.
    fn needed(cp: u32, text: GuestPtr<u16>) -> usize;
    /// `text` into the `room` units at `to`; false when it does not fit or
    /// convert.
    fn store(cp: u32, to: GuestPtr<Self>, room: usize, text: GuestPtr<u16>) -> bool;
}

impl NameUnit for u8 {
    fn with_wide<T>(st: impl Crt, name: GuestPtr<u8>, f: impl FnOnce(GuestPtr<u16>) -> T) -> Option<T> {
        widen_in(st, name).map(|wide| f(wide.ptr()))
    }

    fn wide_copy<S: Crt>(st: S, name: GuestPtr<u8>) -> Option<Block<S, u16>> {
        widen_in(st, name)
    }

    fn needed(cp: u32, text: GuestPtr<u16>) -> usize {
        WideCharToMultiByte(cp, 0, text, -1, GuestPtr::null(), 0, GuestPtr::null(), GuestPtr::null()).max(0) as usize
    }

    fn store(cp: u32, to: GuestPtr<u8>, room: usize, text: GuestPtr<u16>) -> bool {
        // Room for 0 would ask for the size.
        let room = i32::try_from(room).unwrap_or(i32::MAX);
        room > 0 && WideCharToMultiByte(cp, 0, text, -1, to, room, GuestPtr::null(), GuestPtr::null()) > 0
    }
}

impl NameUnit for u16 {
    fn with_wide<T>(_: impl Crt, name: GuestPtr<u16>, f: impl FnOnce(GuestPtr<u16>) -> T) -> Option<T> {
        Some(f(name))
    }

    fn wide_copy<S: Crt>(st: S, name: GuestPtr<u16>) -> Option<Block<S, u16>> {
        own_text(st, name)
    }

    fn needed(_: u32, text: GuestPtr<u16>) -> usize {
        u16::length(text) + 1
    }

    fn store(cp: u32, to: GuestPtr<u16>, room: usize, text: GuestPtr<u16>) -> bool {
        let n = u16::needed(cp, text);
        if n <= room {
            copy_units(to, text, n);
        }
        n <= room
    }
}

/// [`NameUnit::needed`] for `U`.
fn needed<U: NameUnit>(cp: u32, text: GuestPtr<u16>) -> usize {
    U::needed(cp, text)
}

/// 0 if the call succeeded, else -1 with the OS error recorded in `st`.
pub fn os(st: impl Crt, ok: u32) -> i32 {
    if ok != 0 {
        0
    } else {
        st.os_error(GetLastError());
        -1
    }
}

/// A wide string from `get(n, buffer)`, a Win32 "fill this buffer or say
/// how big it must be" call; a failure is recorded in `st`.
pub fn wide_result<S: Crt>(st: S, get: impl Fn(u32, GuestPtr<u16>) -> u32) -> Option<Block<S, u16>> {
    let mut size = MAX_PATH as u32;
    loop {
        let w = Block::new(st, size as usize)?;
        let n = get(size, w.ptr());
        if n == 0 {
            drop(w);
            st.os_error(GetLastError());
            return None;
        }
        if n < size {
            return Some(w);
        }
        size = n + 1;
    }
}

pub fn getdrive_in(st: impl Crt) -> i32 {
    let Some(cwd) = wide_result(st, GetCurrentDirectoryW) else { return 0 };
    let c = cwd.ptr().read() as u8;
    if cwd.ptr().add(1).read() == u16::from(b':') && c.is_ascii_alphabetic() {
        i32::from(c.to_ascii_uppercase() - b'A') + 1
    } else {
        0
    }
}

/// `ERROR_INVALID_DRIVE`.
const ERROR_INVALID_DRIVE: u32 = 15;

/// `_chdrive` (D893, Learn "_chdrive"): drive 1 to 26 (A: to Z:) becomes
/// the current drive, its own current directory the current directory
/// (`SetCurrentDirectoryW("X:")`); 0 or -1. Any other drive is an invalid
/// parameter with `EACCES` and `_doserrno` `ERROR_INVALID_DRIVE`.
pub fn chdrive_in(st: impl Crt, drive: i32) -> i32 {
    if !(1..=26).contains(&drive) {
        return invalid::fail_dos(st, ERROR_INVALID_DRIVE, EACCES, -1);
    }
    let name = [u16::from(b'A') + drive as u16 - 1, u16::from(b':'), 0];
    os(st, SetCurrentDirectoryW(start_of(&name)))
}

const ERROR_INVALID_PARAMETER: u32 = 87;

/// `_getdiskfree` (D893, Learn "_getdiskfree"): drive 0 (the current one)
/// or 1 to 26; the clusters and sector sizes `GetDiskFreeSpaceW` gives, 0;
/// else the operating system's error, recorded in `_doserrno` and `errno`.
/// A NULL `driveinfo` or a drive above 26 is an invalid parameter
/// returning `ERROR_INVALID_PARAMETER` (native runs 52106714478 for msvcrt,
/// D1418, and C2 for both, D1461).
pub fn getdiskfree_in(st: impl Crt, drive: u32, out: GuestPtr<Diskfree>) -> u32 {
    if out.is_null() || drive > 26 {
        return invalid::fail_in(st, ERROR_INVALID_PARAMETER);
    }
    let root = [u16::from(b'A') + drive as u16 - 1, u16::from(b':'), u16::from(b'\\'), 0];
    let at = if drive == 0 { GuestPtr::null() } else { start_of(&root) };
    let mut d = Diskfree::default();
    let free = GuestPtr::of(&mut d);
    if GetDiskFreeSpaceW(
        at,
        field!(free, Diskfree.sectors_per_cluster),
        field!(free, Diskfree.bytes_per_sector),
        field!(free, Diskfree.avail_clusters),
        field!(free, Diskfree.total_clusters),
    ) == 0
    {
        let e = GetLastError();
        st.os_error(e);
        return e;
    }
    out.write(d);
    0
}

/// The wide directory `dir` into `buffer`, or into a new block of at least
/// `maxlen` units if `buffer` is NULL, a narrow one converted with the file code
/// page of `st`'s locale; `ERANGE` when it does not fit (`_getcwd`,
/// `_getdcwd` and their wide forms).
pub fn dir_into<S: Crt, U: NameUnit>(
    st: S,
    buffer: GuestPtr<U>,
    maxlen: i32,
    dir: Option<Block<S, u16>>,
) -> GuestPtr<U> {
    let Some(cwd) = dir else { return GuestPtr::null() };
    let cp = file_codepage_in(st);
    let need = U::needed(cp, cwd.ptr());
    if need == 0 {
        st.os_error(GetLastError());
        return GuestPtr::null();
    }
    let room = maxlen.max(0) as usize;
    if buffer.is_null() {
        let Some(own) = Block::new(st, need.max(room)) else { return GuestPtr::null() };
        U::store(cp, own.ptr(), need, cwd.ptr());
        return own.into_raw();
    }
    if need > room {
        errno::set_in(st, ERANGE);
        return GuestPtr::null();
    }
    U::store(cp, buffer, need, cwd.ptr());
    buffer
}

/// `GetDriveTypeW`'s `DRIVE_NO_ROOT_DIR`: no such drive.
const DRIVE_NO_ROOT_DIR: u32 = 1;

/// The current directory of `drive` (0 the current drive's) in UTF-16, or `None` with the failure reported in `st` (`_wgetdcwd`,
/// `_getdcwd`): a drive outside A: to Z: or one that does not exist is an
/// invalid parameter with `EACCES` and `_doserrno` `ERROR_INVALID_DRIVE`. Windows
/// runs the handler twice for it (native run C2), ours once.
pub fn drive_dir<S: Crt>(st: S, drive: i32) -> Option<Block<S, u16>> {
    if drive == 0 {
        return wide_result(st, GetCurrentDirectoryW);
    }
    let letter = if (1..=26).contains(&drive) { u16::from(b'A') + drive as u16 - 1 } else { 0 };
    let root = [letter, u16::from(b':'), u16::from(b'\\'), 0];
    if letter == 0 || GetDriveTypeW(start_of(&root)) <= DRIVE_NO_ROOT_DIR {
        return invalid::fail_dos(st, ERROR_INVALID_DRIVE, EACCES, None);
    }
    let name = [letter, u16::from(b':'), u16::from(b'.'), 0];
    wide_result(st, |n, b| GetFullPathNameW(start_of(&name), n, b, GuestPtr::null()))
}

/// `wchar_t *_wgetcwd(wchar_t *buffer, int maxlen)`: with a NULL buffer, a
/// new block of at least `maxlen` units the caller frees; `ERANGE` when the
/// directory does not fit. `char *_getcwd(char *buffer, int maxlen)` (D892) is
/// the same with the directory converted as every narrow name is (the file code
/// page of the state's locale, D888, D890); its `maxlen` counts bytes. For
/// msvcrt a buffer of 0 or less is one too small (native runs C2 and C11, D1461).
pub fn getcwd_in<S: Crt, U: NameUnit>(st: S, buffer: GuestPtr<U>, maxlen: i32) -> GuestPtr<U> {
    if !buffer.is_null() && !S::LEGACY_TEXT && maxlen <= 0 {
        return invalid::fail_in(st, GuestPtr::null());
    }
    dir_into(st, buffer, maxlen, wide_result(st, GetCurrentDirectoryW))
}

/// `wchar_t *_wgetdcwd(int drive, wchar_t *buffer, int maxlen)` (D892) and
/// `_getdcwd` (D893): the
/// current directory of `drive` (A: is 1, 0 the current drive's, which is
/// `_wgetcwd`). A drive outside A: to Z: or one that does not exist is an
/// invalid parameter with `EACCES` (Learn "_getdcwd, _wgetdcwd"); the rest
/// as `_wgetcwd`, but in msvcrt a buffer of 0 is one too small, `ERANGE` (native
/// run 52106714478 for the narrow form, D1418). The directory is
/// `GetFullPathNameW` of "X:.".
pub fn getdcwd_in<S: Crt, U: NameUnit>(st: S, drive: i32, buffer: GuestPtr<U>, maxlen: i32) -> GuestPtr<U> {
    if !buffer.is_null() && !S::LEGACY_TEXT && maxlen <= 0 {
        return invalid::fail_in(st, GuestPtr::null());
    }
    dir_into(st, buffer, maxlen, drive_dir(st, drive))
}

/// `_mktemp_s` and `_wmktemp_s` (D893, Learn "_mktemp_s, _wmktemp_s"): `size`
/// counts the template's units.
pub fn mktemp_at<U: NameUnit>(st: impl Crt, template: GuestPtr<U>, size: usize) -> i32 {
    if template.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    let put = |i: usize, c: u8| template.add(i).write(U::of(c.into()));
    let len = length_within(template, size);
    let tail = len.saturating_sub(fileinfo::MKTEMP_XS);
    let xs = (tail..len).filter(|&i| template.add(i).read() == U::of(b'X'.into())).count();
    let Some(at) = fileinfo::mktemp_template(len as u64, size as u64, xs) else {
        if size != 0 {
            put(0, 0);
        }
        return invalid::fail_in(st, EINVAL);
    };
    for (i, d) in fileinfo::mktemp_digits(GetCurrentThreadId()).into_iter().enumerate() {
        put(at + 1 + i, d);
    }
    let saved = errno::get_in(st);
    for letter in b'a'..=b'z' {
        put(at, letter);
        let taken = U::with_wide(st, template, |w| GetFileAttributesW(w) != INVALID_ATTRIBUTES);
        if taken != Some(true) {
            errno::set_in(st, saved);
            return 0;
        }
    }
    put(0, 0);
    errno::set_in(st, EEXIST);
    EEXIST
}

/// `_mktemp` and `_wmktemp` (D893, Learn "_mktemp, _wmktemp"): the `_s`
/// form over the template's own length; the template, or NULL (a bad form
/// `EINVAL`, all 26 names taken `EEXIST` with an empty template). The
/// invalid-parameter handler runs where the `_s` form runs it (inferred:
/// Learn names no handler).
pub fn mktemp_plain<U: NameUnit>(st: impl Crt, template: GuestPtr<U>) -> GuestPtr<U> {
    let size = if template.is_null() { 0 } else { U::length(template) + 1 };
    if mktemp_at(st, template, size) == 0 { template } else { GuestPtr::null() }
}

/// The functions that make a temporary name. Each has a letter of its own and counts for
/// itself (native run C34), its `_o_` twin with it (D897).
#[derive(Clone, Copy)]
enum Maker {
    WideChecked,
    Checked,
    Wide,
    Plain,
}

impl Maker {
    /// The next number each gives.
    fn counter(self) -> &'static AtomicU32 {
        static NEXT: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
        &NEXT[self as usize]
    }

    /// The letter that its names begin with: always `s` with [`Crt::LEGACY_NAMES`].
    fn letter<S: Crt>(self) -> u8 {
        match self {
            _ if S::LEGACY_NAMES => b's',
            Maker::WideChecked => b'x',
            Maker::Checked => b'u',
            Maker::Wide => b'v',
            Maker::Plain => b's',
        }
    }
}

/// `n` in base 32, digits `0`-`9` and `a`-`v`, into `out` from `at`;
/// returns the end.
fn base32(mut n: u32, out: &mut [u16], at: usize) -> usize {
    let mut d = [0u16; 7];
    let mut k = 0;
    loop {
        let v = (n % 32) as u8;
        d[k] = u16::from(if v < 10 { b'0' + v } else { b'a' + v - 10 });
        k += 1;
        n /= 32;
        if n == 0 {
            break;
        }
    }
    for i in 0..k {
        out[at + i] = d[k - 1 - i];
    }
    at + k
}

/// The next name `maker` gives, in `out` (NUL-terminated), its length; `None` when the
/// temporary directory cannot be read. The name is the directory `GetTempPathW` gives (Learn
/// "tmpnam_s": "unique in the designated Windows temporary directory
/// returned by GetTempPathW"), then [`crt::fileinfo::tmpnam_stem`]'s four
/// characters, a dot and the maker's counter in base 32 from 0 (D897, r3
/// `form=class:a9aa.9`, `counter=0` first); names that exist are skipped.
///
/// With [`Crt::LEGACY_NAMES`] the directory is the headers' `P_tmpdir`, a `\\`, the
/// process's number in base 32 follows the letter (native run C35), and the first name
/// has no number (Learn: "after the first call to tmpnam, a
/// file extension of sequential numbers"; native run C34).
fn next_tmpnam<S: Crt>(out: &mut [u16; 300], maker: Maker) -> Option<usize> {
    let n = if S::LEGACY_NAMES {
        out[0] = u16::from(b'\\');
        1
    } else {
        GetTempPathW(260, start_of_mut(out)) as usize
    };
    if n == 0 || n >= 260 {
        return None;
    }
    let (pid, letter) = (GetCurrentProcessId(), maker.letter::<S>());
    let dot = if S::LEGACY_NAMES {
        out[n] = u16::from(letter);
        base32(pid, out, n + 1)
    } else {
        let stem = crt::fileinfo::tmpnam_stem(pid, letter);
        for (i, &c) in stem.iter().enumerate() {
            out[n + i] = u16::from(c);
        }
        n + stem.len()
    };
    out[dot] = u16::from(b'.');
    loop {
        let k = maker.counter().fetch_add(1, Ordering::Relaxed);
        let end = if S::LEGACY_NAMES && k == 0 { dot + 1 } else { base32(k, out, dot + 1) };
        out[end] = 0;
        if GetFileAttributesW(start_of(out)) == INVALID_ATTRIBUTES {
            return Some(end);
        }
    }
}

/// `tmpnam_s` and `_wtmpnam_s` (D893, Learn "tmpnam_s, _wtmpnam_s") in CRT
/// state `st`: a NULL `str` is an invalid parameter (`EINVAL`); a buffer
/// too small for the name is `ERANGE` with an empty string and no handler
/// (native run C12). The narrow name is in the file code page of `st`'s locale.
pub fn tmpnam_s_at<S: Crt, U: NameUnit>(st: S, str: GuestPtr<U>, size: usize) -> i32 {
    temporary_name(st, if U::WIDE { Maker::WideChecked } else { Maker::Checked }, str, size)
}

/// `tmpnam` and `_wtmpnam` in CRT state `st`: a name in the `size` characters at `str`, or
/// in those at `own`, the thread's, for NULL; NULL when no name can be made.
pub fn tmpnam_at<S: Crt, U: NameUnit>(
    st: S,
    str: GuestPtr<U>,
    own: impl FnOnce() -> GuestPtr<U>,
    size: usize,
) -> GuestPtr<U> {
    let out = if str.is_null() { own() } else { str };
    let maker = if U::WIDE { Maker::Wide } else { Maker::Plain };
    if temporary_name(st, maker, out, size) == 0 { out } else { GuestPtr::null() }
}

fn temporary_name<S: Crt, U: NameUnit>(st: S, maker: Maker, str: GuestPtr<U>, size: usize) -> i32 {
    if str.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    let mut name = [0u16; 300];
    if next_tmpnam::<S>(&mut name, maker).is_none() {
        st.os_error(GetLastError());
        return errno::get_in(st);
    }
    // Asked first: a conversion that does not fit writes a part.
    let cp = file_codepage_in(st);
    let need = U::needed(cp, start_of(&name));
    // What Windows leaves of its question whether there is such a file (native run C11,
    // for a buffer that is too small).
    st.doserrno().write(ERROR_FILE_NOT_FOUND);
    if need == 0 || need > size || !U::store(cp, str, need, start_of(&name)) {
        if size > 0 {
            str.write(U::NUL);
        }
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    0
}

/// `_tempnam` and `_wtempnam` (D1272) in CRT state `st`: a `malloc` block with a name no
/// file has, or NULL. It is a directory, a backslash, the prefix and a number that counts up
/// from 1. The directory is what the `TMP` variable names if there is such a file, else
/// `dir` if there is, else the root (native runs C17, C32 and C33); what each question
/// answers stays in `errno` and `_doserrno`. ucrtbase asks for a `TMP` in quotation marks
/// a second time, without them.
pub fn tempnam_in<S: Runtime, U: EnvUnit>(st: S, dir: GuestPtr<U>, prefix: GuestPtr<U>) -> GuestPtr<U> {
    tempnam(st, dir, prefix).and_then(|name| U::from_wide(st, name.ptr())).map_or(GuestPtr::null(), Block::into_raw)
}

fn tempnam<S: Runtime, U: EnvUnit>(st: S, dir: GuestPtr<U>, prefix: GuestPtr<U>) -> Option<Block<S, u16>> {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    static NOTHING: [u16; 1] = [0];
    // The program's texts are copied, for they may change before the name is made.
    if !prefix.is_null() {
        touch(prefix);
    }
    let optional = |s: GuestPtr<U>| if s.is_null() { Some(None) } else { widen(st, s).map(Some) };
    let (dir, prefix) = (optional(dir)?, optional(prefix)?);
    let tmp = with_value(st, b"TMP", |value| value.map_or(Some(None), |value| own_text::<S, U>(st, value).map(Some)))?;
    let tmp = tmp.map_or(Some(None), |tmp| widen(st, tmp.ptr()).map(Some))?;
    let is_there = |path: &GuestPtr<u16>| {
        let there = GetFileAttributesW(*path) != INVALID_ATTRIBUTES;
        if !there {
            st.os_error(GetLastError());
        }
        there
    };
    let from_tmp = tmp.as_ref().and_then(|tmp| {
        let whole = tmp.ptr();
        if is_there(&whole) {
            return Some(whole);
        }
        let inner = u16::length(whole).checked_sub(2)?;
        let quoted = |i: usize| whole.add(i).read() == u16::from(b'"');
        if S::LEGACY_NAMES || !quoted(0) || !quoted(inner + 1) {
            return None;
        }
        whole.add(inner + 1).write(0);
        Some(whole.add(1)).filter(is_there)
    });
    let dir = from_tmp.or_else(|| dir.as_ref().map(Block::ptr).filter(is_there)).unwrap_or(start_of(&NOTHING));
    let prefix = prefix.as_ref().map_or(start_of(&NOTHING), Block::ptr);
    let (d, p) = (u16::length(dir), u16::length(prefix));
    // A backslash, ten digits and the NUL.
    let name = Block::<S, u16>::new(st, d + p + 12)?;
    let out = name.ptr();
    copy_units(out, dir, d);
    let mut n = d;
    if d == 0 || !matches!(out.add(d - 1).read(), 0x5c | 0x2f) {
        out.add(n).write(b'\\'.into());
        n += 1;
    }
    copy_units(out.add(n), prefix, p);
    let number = out.add(n + p);
    loop {
        let (digits, first) = fileinfo::decimal(NEXT.fetch_add(1, Ordering::Relaxed));
        for (i, &c) in digits[first..].iter().enumerate() {
            number.add(i).write(c.into());
        }
        number.add(digits.len() - first).write(0);
        if GetFileAttributesW(out) == INVALID_ATTRIBUTES {
            st.doserrno().write(GetLastError());
            return Some(name);
        }
    }
}

const ERROR_FILE_NOT_FOUND: u32 = 2;

/// The longest path `_searchenv` composes, in UTF-16 units.
const SEARCH_MAX: usize = 1024;

/// Look for the wide name `file` (D893, Learn "_searchenv_s"): first in
/// the current directory (its full path), then in each `;`-separated
/// directory of the wide list `dirs` (that directory, a `\` when it has no
/// separator at its end, and the name). `dirs` is NULL when the variable is
/// not defined. Whether the path is in `out`.
fn search_wide(
    file: GuestPtr<u16>,
    dirs: GuestPtr<u16>,
    out: &mut [u16; SEARCH_MAX],
    missed: &mut Option<u32>,
) -> bool {
    let at = start_of_mut(out);
    let mut there = || {
        let found = GetFileAttributesW(at) != INVALID_ATTRIBUTES;
        if !found {
            *missed = Some(GetLastError());
        }
        found
    };
    let n = GetFullPathNameW(file, SEARCH_MAX as u32, at, GuestPtr::null()) as usize;
    if n > 0 && n < SEARCH_MAX && there() {
        return true;
    }
    if dirs.is_null() {
        return false;
    }
    let flen = u16::length(file);
    let mut i = 0usize;
    loop {
        let start = i;
        while !matches!(dirs.add(i).read(), 0 | 0x3b) {
            i += 1;
        }
        let end = i;
        if end > start {
            let last = dirs.add(end - 1).read();
            let sep = usize::from(last != u16::from(b'\\') && last != u16::from(b'/'));
            let len = end - start + sep + flen;
            if len < SEARCH_MAX {
                for k in start..end {
                    out[k - start] = dirs.add(k).read();
                }
                if sep == 1 {
                    out[end - start] = u16::from(b'\\');
                }
                for k in 0..flen {
                    out[end - start + sep + k] = file.add(k).read();
                }
                out[len] = 0;
                if there() {
                    return true;
                }
            }
        }
        if dirs.add(i).read() == 0 {
            return false;
        }
        i += 1;
    }
}

/// `_searchenv_s` and `_wsearchenv_s` in `st` (D893, Learn "_searchenv_s,
/// _wsearchenv_s"). A NULL `pathname` or `filename`, or a size of 0, is an
/// invalid parameter (`EINVAL`, the buffer unchanged). An empty `filename`
/// is `ENOENT`. `value` is the variable's, a copy; `None` when that is not defined.
/// A file found nowhere, without the variable too (native runs 52106714478, D1418,
/// and C11; Learn has 0 for that), leaves an empty string and returns `ENOENT`. A
/// path too long for `pathname` leaves an empty string and is `ERANGE`, no invalid
/// parameter (native run C11).
/// Narrow names convert with the file code page of `st`'s locale (D890).
pub fn searchenv_s_at<S: Crt, U: NameUnit>(
    st: S,
    file: GuestPtr<U>,
    value: impl FnOnce() -> Result<Option<Block<S, U>>, NoMemory>,
    path: GuestPtr<U>,
    size: usize,
) -> i32 {
    if path.is_null() || file.is_null() || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let empty = || path.write(U::NUL);
    touch(file);
    if file.read() == U::NUL {
        empty();
        errno::set_in(st, ENOENT);
        return ENOENT;
    }
    let Ok(value) = value() else {
        empty();
        return errno::ENOMEM;
    };
    let mut out = [0u16; SEARCH_MAX];
    let mut missed = None;
    let found = U::with_wide(st, file, |file| match &value {
        None => Some(search_wide(file, GuestPtr::null(), &mut out, &mut missed)),
        Some(value) => U::with_wide(st, value.ptr(), |dirs| search_wide(file, dirs, &mut out, &mut missed)),
    });
    // What the last place without the file answered stays in `_doserrno`, also when a later
    // one has it (native run C22).
    if let Some(e) = missed {
        st.doserrno().write(e);
    }
    if found.flatten() != Some(true) {
        empty();
        errno::set_in(st, ENOENT);
        return ENOENT;
    }
    if !U::store(file_codepage_in(st), path, size, start_of(&out)) {
        empty();
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    0
}
