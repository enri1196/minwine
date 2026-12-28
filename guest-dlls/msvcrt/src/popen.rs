//! `_popen`, `_wpopen` and `_pclose` (D1328): a command run by the interpreter
//! `ComSpec` names, with one end of a pipe as its standard input or output and
//! the other end as a stream here ([`crt_text::pipes`]).
//!
//! The rules are ucrtbase's, observed on Windows (D674, D675, D679), and native
//! run 52106714478 found them in msvcrt.dll too, but for the error without an
//! interpreter (D1418).

use crt_text::pipes::{pclose_in, popen_in};
use crt_text::stdio::FilePtr;
use guest_common::ptr::GuestPtr;

use crate::text::Vc;

text! {
    /// `FILE *_popen(const char *command, const char *mode)`: `r` or `w`, then `t`
    /// or `b`.
    _popen => popen_in(command: GuestPtr<u8>, mode: GuestPtr<u8>) -> FilePtr;
    /// `FILE *_wpopen(const wchar_t *command, const wchar_t *mode)`
    _wpopen => popen_in(command: GuestPtr<u16>, mode: GuestPtr<u16>) -> FilePtr;
    /// `int _pclose(FILE *stream)`: close the stream, wait for the interpreter and
    /// return its exit code; -1 for a stream that is not `_popen`'s, which stays
    /// open.
    _pclose => pclose_in(file: FilePtr) -> i32;
}
