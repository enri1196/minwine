//! `tmpnam`, `_tempnam` and their wide forms (D1271), over the names
//! [`tmpnam_s_at`] makes (D893, D897) and the application's
//! environment.

use guest_common::field;
use guest_common::ptr::{GuestPtr, start_of};

use crt_text::block::Block;
use crt_text::environ::{EnvUnit, own_text, with_value};
use crt_text::names::{NameUnit, narrow_text, tmpnam_s_at};
use crt_text::process::widen;
use crt_text::unit::{Unit, copy_units, touch};

use crate::errno::{self, EINVAL, Ptd, State};
use crate::imports::GetFileAttributesW;

/// `L_tmpnam`, `_MAX_PATH`: what a caller's buffer holds.
const ROOM: usize = 260;

/// `char *tmpnam(char *str)` (Learn "_wtempnam, _tempnam, _wtmpnam, tmpnam"):
/// `tmpnam_s`'s next name in `str`, `L_tmpnam` characters, or in the
/// thread's own buffer for NULL; NULL when no name can be made.
#[unsafe(no_mangle)]
pub extern "C" fn tmpnam(str: GuestPtr<u8>) -> GuestPtr<u8> {
    tmpnam_at(str, || field!(errno::ptd(), Ptd.tmpnam).cast())
}

/// `wchar_t *_wtmpnam(wchar_t *str)`: see [`tmpnam`].
#[unsafe(no_mangle)]
pub extern "C" fn _wtmpnam(str: GuestPtr<u16>) -> GuestPtr<u16> {
    tmpnam_at(str, || field!(errno::ptd(), Ptd.wtmpnam).cast())
}

fn tmpnam_at<U: NameUnit>(str: GuestPtr<U>, own: impl FnOnce() -> GuestPtr<U>) -> GuestPtr<U> {
    let out = if str.is_null() { own() } else { str };
    if tmpnam_s_at(State::App, out, ROOM) == 0 { out } else { GuestPtr::null() }
}

const INVALID_ATTRIBUTES: u32 = u32::MAX;
const DIRECTORY: u32 = 0x10;

/// Is the NUL-terminated `path` a directory?
fn is_directory(path: GuestPtr<u16>) -> bool {
    let a = GetFileAttributesW(path);
    a != INVALID_ATTRIBUTES && a & DIRECTORY != 0
}

/// `char *_tempnam(const char *dir, const char *prefix)`: see [`tempnam`].
#[unsafe(no_mangle)]
pub extern "C" fn _tempnam(dir: GuestPtr<u8>, prefix: GuestPtr<u8>) -> GuestPtr<u8> {
    let cp = crate::locale::file_codepage_in(State::App);
    tempnam(dir, prefix)
        .and_then(|name| narrow_text(State::App, cp, name.ptr()))
        .map_or(GuestPtr::null(), Block::into_raw)
}

/// `wchar_t *_wtempnam(const wchar_t *dir, const wchar_t *prefix)`: see
/// [`tempnam`].
#[unsafe(no_mangle)]
pub extern "C" fn _wtempnam(dir: GuestPtr<u16>, prefix: GuestPtr<u16>) -> GuestPtr<u16> {
    tempnam(dir, prefix).map_or(GuestPtr::null(), Block::into_raw)
}

type Name = Block<State, u16>;

/// A copy in UTF-16 of the argument `s`, which may be NULL; `None` when there is
/// no memory or it does not convert.
fn optional<U: EnvUnit>(s: GuestPtr<U>) -> Option<Option<Name>> {
    if s.is_null() { Some(None) } else { widen(State::App, s).map(Some) }
}

/// A `malloc` block with a name no file has: the directory, a backslash, the
/// prefix and a number. Learn's rules give the directory: the one the `TMP`
/// variable names if it exists, else `dir` if it does; when both name
/// directories that do not exist the call fails (`EINVAL`, inferred).
/// Otherwise it is "the current working directory", for which the name
/// starts with a backslash, as `stdio.h`'s `_P_tmpdir` (inferred from Learn's
/// `\fname21`, D1272). The number counts up from 1 in one sequence for the
/// process, the names of files skipped (inferred: Learn says only that it is
/// sequential).
fn tempnam<U: EnvUnit>(dir: GuestPtr<U>, prefix: GuestPtr<U>) -> Option<Name> {
    static NOTHING: [u16; 1] = [0];
    if !prefix.is_null() {
        touch(prefix);
    }
    let (dir, prefix) = (optional(dir)?, optional(prefix)?);
    // A copy: another thread may change the variable meanwhile.
    let tmp = with_value(State::App, b"TMP", |value| match value {
        Some(value) => own_text(State::App, value).map(Some),
        None => Some(None),
    })?;
    let given = tmp.is_some() && dir.is_some();
    let dir = [tmp, dir].into_iter().flatten().find(|d| is_directory(d.ptr()));
    if dir.is_none() && given {
        errno::set_in(State::App, EINVAL);
        return None;
    }
    let text = |name: &Option<Name>| name.as_ref().map_or(start_of(&NOTHING), Block::ptr);
    let (dir, prefix) = (text(&dir), text(&prefix));
    let (d, p) = (u16::length(dir), u16::length(prefix));
    // A backslash, ten digits and the NUL.
    let name = Name::new(State::App, d + p + 12)?;
    let out = name.ptr();
    copy_units(out, dir, d);
    let mut n = d;
    if d == 0 || !matches!(out.add(d - 1).read(), 0x5c | 0x2f) {
        out.add(n).write(b'\\'.into());
        n += 1;
    }
    copy_units(out.add(n), prefix, p);
    n += p;
    for _ in 0..i32::MAX {
        let (digits, first) = crt::fileinfo::decimal(NUMBER.fetch_add(1, core::sync::atomic::Ordering::Relaxed));
        for (i, &c) in digits[first..].iter().enumerate() {
            out.add(n + i).write(c.into());
        }
        out.add(n + digits.len() - first).write(0);
        if GetFileAttributesW(out) == INVALID_ATTRIBUTES {
            return Some(name);
        }
    }
    errno::set_in(State::App, EINVAL);
    None
}

/// `_tempnam`'s next number.
static NUMBER: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);
