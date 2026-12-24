//! `regsvr32`'s command line (D1139): `/s`, `/u`, `/n`, `/i[:line]` (each
//! with `/` or `-`, in either case) and the DLL. Of the exit codes, those
//! from Raymond Chen's "What are these undocumented exit codes of
//! regsvr32?".

use crate::text::Text;

/// The command line is wrong.
pub const FAIL_ARGS: u32 = 1;
/// `OleInitialize` failed.
pub const FAIL_OLE: u32 = 2;
/// `LoadLibrary` failed.
pub const FAIL_LOAD: u32 = 3;
/// The DLL has no such entry point.
pub const FAIL_ENTRY: u32 = 4;
/// The entry point failed.
pub const FAIL_REG: u32 = 5;

/// What the command line asks for: the arguments by their index.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Command {
    /// `/s`: no message boxes.
    pub silent: bool,
    /// `/u`: unregister.
    pub unregister: bool,
    /// `/n`: do not call `DllRegisterServer` or `DllUnregisterServer`.
    pub no_register: bool,
    /// `/i`: call `DllInstall`, with the text of argument `.0` after its
    /// `.1` units (the empty text without a `:`).
    pub install: Option<(usize, usize)>,
    /// The DLL's argument.
    pub dll: usize,
}

/// Is `a` the option `/s`?
pub fn is_silent(a: &impl Text) -> bool {
    matches!(a.at(0), 0x2F | 0x2D) && matches!(a.at(1), 0x53 | 0x73) && a.at(2) == 0
}

/// Read the `count` arguments `arg(0)` to `arg(count - 1)` (the program's
/// name is not one). The first that is no option is the DLL; `None` for an
/// option regsvr32 does not have, no DLL, `/n` without `/i`, or more than
/// one DLL (inferred: one is loaded here).
pub fn parse<T: Text>(count: usize, arg: impl Fn(usize) -> T) -> Option<Command> {
    let mut c = Command::default();
    let mut dll = None;
    for i in 0..count {
        let a = arg(i);
        if !matches!(a.at(0), 0x2F | 0x2D) {
            if dll.replace(i).is_some() {
                return None;
            }
            continue;
        }
        let option = u8::try_from(a.at(1)).unwrap_or(0).to_ascii_lowercase();
        match (option, a.at(2)) {
            (b's', 0) => c.silent = true,
            (b'u', 0) => c.unregister = true,
            (b'n', 0) => c.no_register = true,
            (b'i', 0) => c.install = Some((i, 2)),
            (b'i', 0x3A) => c.install = Some((i, 3)),
            // `/c`, console output, of old versions: taken, nothing to do.
            (b'c', 0) => {}
            _ => return None,
        }
    }
    if c.no_register && c.install.is_none() {
        return None;
    }
    Some(Command { dll: dll?, ..c })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Arg(&'static str);
    impl Text for Arg {
        fn at(&self, i: usize) -> u16 {
            self.0.encode_utf16().nth(i).unwrap_or(0)
        }
    }

    fn read(a: &[&'static str]) -> Option<Command> {
        parse(a.len(), |i| Arg(a[i]))
    }

    #[test]
    fn the_options_in_any_order_and_the_dll() {
        let plain = Command::default();
        assert_eq!(read(&["a.dll"]), Some(plain));
        assert_eq!(read(&["/s", "a.dll"]), Some(Command { silent: true, dll: 1, ..plain }));
        assert_eq!(read(&["a.dll", "-U", "/S"]), Some(Command { silent: true, unregister: true, ..plain }));
        assert_eq!(
            read(&["/n", "/i:user x", "a"]),
            Some(Command { no_register: true, install: Some((1, 3)), dll: 2, ..plain })
        );
        assert_eq!(read(&["/i", "a"]), Some(Command { install: Some((0, 2)), dll: 1, ..plain }));
    }

    #[test]
    fn silence_is_read_from_a_wrong_line_too() {
        assert!(is_silent(&Arg("/s")) && is_silent(&Arg("-S")));
        assert!(!is_silent(&Arg("/silent")) && !is_silent(&Arg("s")) && !is_silent(&Arg("/u")));
    }

    #[test]
    fn a_wrong_line_is_refused() {
        for a in [&[][..], &["/s"], &["/x", "a"], &["/n", "a"], &["a", "b"], &["/silent", "a"], &["/", "a"]] {
            assert_eq!(read(a), None, "{a:?}");
        }
    }
}
