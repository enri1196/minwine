//! `tmpnam`, `_tempnam` and their wide forms (D1271), over
//! [`crt_text::names`].

use crt_text::names::{tempnam_in, tmpnam_at};
use guest_common::field;
use guest_common::ptr::GuestPtr;

use crate::errno::{self, Ptd, State};

/// `L_tmpnam`, `_MAX_PATH`: what a caller's buffer holds.
const ROOM: usize = 260;

/// `char *tmpnam(char *str)` (Learn "_wtempnam, _tempnam, _wtmpnam, tmpnam"):
/// the next name in `str`, `L_tmpnam` characters, or in the
/// thread's own buffer for NULL; NULL when no name can be made.
#[unsafe(no_mangle)]
pub extern "C" fn tmpnam(str: GuestPtr<u8>) -> GuestPtr<u8> {
    tmpnam_at(State::App, str, || field!(errno::ptd(), Ptd.tmpnam).cast(), ROOM)
}

/// `wchar_t *_wtmpnam(wchar_t *str)`: see [`tmpnam`].
#[unsafe(no_mangle)]
pub extern "C" fn _wtmpnam(str: GuestPtr<u16>) -> GuestPtr<u16> {
    tmpnam_at(State::App, str, || field!(errno::ptd(), Ptd.wtmpnam).cast(), ROOM)
}

/// `char *_tempnam(const char *dir, const char *prefix)`: see [`tempnam_in`].
#[unsafe(no_mangle)]
pub extern "C" fn _tempnam(dir: GuestPtr<u8>, prefix: GuestPtr<u8>) -> GuestPtr<u8> {
    tempnam_in(State::App, dir, prefix)
}

/// `wchar_t *_wtempnam(const wchar_t *dir, const wchar_t *prefix)`: see
/// [`tempnam_in`].
#[unsafe(no_mangle)]
pub extern "C" fn _wtempnam(dir: GuestPtr<u16>, prefix: GuestPtr<u16>) -> GuestPtr<u16> {
    tempnam_in(State::App, dir, prefix)
}
