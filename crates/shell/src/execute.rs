//! `ShellExecute`'s rules that touch no system state (D1138): the verbs
//! that start a program, which files are programs, and the `hInstApp`
//! code of an error.

use crate::text::{COLON, DOT, Text, is_letter};

/// What `lpVerb` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    /// NULL, an empty string or `open`: start the program.
    Open,
    /// `runas`: start it elevated.
    RunAs,
    /// A verb only a registered file type could have.
    Other,
}

/// `text` is `name`, compared without case (ASCII names).
fn is(text: &(impl Text + ?Sized), name: &str) -> bool {
    let n = name.len();
    text.len() == n && ends_with(text, name)
}

fn ends_with(text: &(impl Text + ?Sized), end: &str) -> bool {
    let len = text.len();
    len >= end.len()
        && end
            .bytes()
            .enumerate()
            .all(|(i, b)| u8::try_from(text.at(len - end.len() + i)).is_ok_and(|c| c.eq_ignore_ascii_case(&b)))
}

pub fn verb(text: &(impl Text + ?Sized)) -> Verb {
    if text.is_empty() || is(text, "open") {
        Verb::Open
    } else if is(text, "runas") {
        Verb::RunAs
    } else {
        Verb::Other
    }
}

/// The file at `path` is one Windows' own `exefile` and `comfile` classes
/// start as `"%1" %*`.
pub fn is_program(path: &(impl Text + ?Sized)) -> bool {
    ends_with(path, ".exe") || ends_with(path, ".com")
}

/// `SEE_MASK_CLASSNAME`'s `lpClass` names a class of programs, whatever the
/// file's extension.
pub fn is_program_class(class: &(impl Text + ?Sized)) -> bool {
    [".exe", ".com", "exefile", "comfile"].iter().any(|c| is(class, c))
}

/// `file` is a URL (`scheme:`): a scheme has two letters or more, a drive
/// one.
pub fn is_url(file: &(impl Text + ?Sized)) -> bool {
    let end = (0..file.len()).find(|&i| {
        let c = file.at(i);
        !(is_letter(c) || (i > 0 && (c == DOT || c == u16::from(b'+') || c == u16::from(b'-'))))
    });
    end.is_some_and(|n| n >= 2 && file.at(n) == COLON)
}

/// `hInstApp` of a program that was started: greater than 32 (Learn).
pub const STARTED: u32 = 42;

pub const ERROR_FILE_NOT_FOUND: u32 = 2;
pub const ERROR_PATH_NOT_FOUND: u32 = 3;
pub const ERROR_ACCESS_DENIED: u32 = 5;
pub const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
pub const ERROR_SHARING_VIOLATION: u32 = 32;
pub const ERROR_BAD_EXE_FORMAT: u32 = 193;
pub const ERROR_NO_ASSOCIATION: u32 = 1155;
pub const ERROR_DLL_NOT_FOUND: u32 = 1157;

/// The `SE_ERR_*` code (or `ERROR_BAD_FORMAT`) of a Win32 error (Learn's
/// `ShellExecuteW` table); 0, "out of memory or resources", for one the
/// table does not name (inferred).
pub fn inst_app(error: u32) -> u32 {
    match error {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_ACCESS_DENIED | ERROR_NOT_ENOUGH_MEMORY => error,
        ERROR_BAD_EXE_FORMAT => 11,
        ERROR_SHARING_VIOLATION => 26,
        ERROR_NO_ASSOCIATION => 31,
        ERROR_DLL_NOT_FOUND => 32,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn verbs() {
        assert_eq!(verb(&w("")[..]), Verb::Open);
        assert_eq!(verb(&w("Open")[..]), Verb::Open);
        assert_eq!(verb(&w("RunAs")[..]), Verb::RunAs);
        assert_eq!(verb(&w("print")[..]), Verb::Other);
        assert_eq!(verb(&w("reopen")[..]), Verb::Other);
        assert_eq!(verb(&w("ope\u{16e}")[..]), Verb::Other);
    }

    #[test]
    fn programs() {
        for (path, yes) in [
            (r"C:\a\setup.EXE", true),
            ("more.com", true),
            (r"C:\a\is-1.tmp", false),
            ("exe", false),
            (".exe", true),
            (r"C:\a.exe\b", false),
        ] {
            assert_eq!(is_program(&w(path)[..]), yes, "{path}");
        }
        assert!(is_program_class(&w("ExeFile")[..]));
        assert!(!is_program_class(&w("txtfile")[..]));
    }

    #[test]
    fn urls() {
        for (file, yes) in [
            ("https://example.com", true),
            ("steam://run/1", true),
            ("ms-settings:display", true),
            (r"C:\x", false),
            ("notepad", false),
            ("", false),
            ("://", false),
        ] {
            assert_eq!(is_url(&w(file)[..]), yes, "{file}");
        }
    }

    #[test]
    fn codes() {
        assert_eq!([2, 3, 5, 8, 32, 193, 1155, 1157, 740].map(inst_app), [2, 3, 5, 8, 26, 11, 31, 32, 0]);
        const { assert!(STARTED > 32) }
    }
}
