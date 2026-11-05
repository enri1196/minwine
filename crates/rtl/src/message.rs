//! The message text rules behind ntdll's `RtlFormatMessage` and
//! `RtlFormatMessageEx` (D183): FormatMessage's escapes and inserts,
//! line breaks and line width, without guest memory.
//!
//! [`format`] reads the message through `at(i)` (0 ends it) and sends
//! units to an [`Out`]; each insert goes to the caller, who formats its
//! argument (ntdll uses `crt::printf`). Learn's FormatMessage: `%1`..`%99`
//! with an optional `!printf!` (default `s`), `%0` ends the message, `%n`
//! is a hard line break, `%t` a tab, `%r` a carriage return, and any other
//! character after `%` stands for itself. An asterisk in the printf
//! format takes the width or precision from the insert's own argument
//! slots: with an argument array the next inserts keep their numbers;
//! with a `va_list` each extra slot shifts them (Learn's two examples).
//!
//! Width 0 keeps the message's line breaks, written CR LF (a lone CR or
//! LF too, as the oracle does); 0xFF turns them into spaces and adds none;
//! other widths break at the last space when the line reaches `width`,
//! splitting a word when necessary (Windows 26100.33674, D187).

/// Where the formatted units go.
pub trait Out {
    fn unit(&mut self, u: u16);
    /// Delimit an insert for adapters with insert-local truncation rules.
    fn begin_insert(&mut self) {}
    fn end_insert(&mut self) {}
}

/// Why formatting failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A `%` ends the message, a `!` format is unterminated or too long,
    /// or an insert has no argument list (STATUS_INVALID_PARAMETER).
    Invalid,
}

/// One insert: the slot of its first argument (the width and precision
/// of `*` come first), and its printf format without the `%`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Insert {
    pub slot: usize,
    pub spec: [u16; MAX_SPEC],
    pub len: usize,
}

/// The longest `!printf!` format accepted.
pub const MAX_SPEC: usize = 32;

/// How the message is read.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The low byte of FormatMessage's flags: 0, 0xFF or a line width.
    pub width: u32,
    pub ignore_inserts: bool,
    /// The arguments are an array (slots by insert number) rather than a
    /// `va_list`.
    pub array: bool,
    /// An argument list was given.
    pub has_args: bool,
}

const CR: u16 = 0x0d;
const LF: u16 = 0x0a;
const SPACE: u16 = 0x20;
const PERCENT: u16 = b'%' as u16;
const BANG: u16 = b'!' as u16;

/// The native width boundary includes the unit just appended (D187).
struct Wrap<'a, O: Out> {
    out: &'a mut O,
    width: usize,
    line: [u16; LINE],
    len: usize,
    /// Index of the last space in `line`.
    space: Option<usize>,
}

/// Units a line keeps before its start is written out unbroken.
const LINE: usize = 512;

impl<O: Out> Wrap<'_, O> {
    fn newline(&mut self) {
        self.out.unit(CR);
        self.out.unit(LF);
    }

    fn flush(&mut self) {
        for k in 0..self.len {
            self.out.unit(self.line[k]);
        }
        self.len = 0;
        self.space = None;
    }

    fn hard_break(&mut self) {
        self.flush();
        self.newline();
    }

    fn unit(&mut self, u: u16) {
        if u == SPACE {
            self.space = Some(self.len);
        }
        if self.len == LINE {
            self.flush();
        }
        self.line[self.len] = u;
        self.len += 1;
        if self.len >= self.width {
            let p = self.space.unwrap_or(self.len);
            let mut end = p;
            while end > 0 && self.line[end - 1] == SPACE {
                end -= 1;
            }
            for k in 0..end {
                self.out.unit(self.line[k]);
            }
            self.newline();
            let consumed = (p + 1).min(self.len);
            self.line.copy_within(consumed..self.len, 0);
            self.len -= consumed;
            self.space = self.line[..self.len].iter().rposition(|&c| c == SPACE);
        }
    }
}

/// The output stage: line-break handling by width.
struct Lines<'a, O: Out> {
    wrap: Wrap<'a, O>,
    mode: u32,
}

impl<O: Out> Lines<'_, O> {
    fn unit(&mut self, u: u16) {
        if self.mode == 0 || self.mode == 0xff {
            self.wrap.out.unit(u);
        } else {
            self.wrap.unit(u);
        }
    }

    /// A line break of the message text itself.
    fn source_break(&mut self) {
        if self.mode == 0 {
            self.wrap.newline();
        } else {
            self.unit(SPACE);
        }
    }

    /// `%n`.
    fn hard_break(&mut self) {
        if self.mode == 0 || self.mode == 0xff {
            self.wrap.newline();
        } else {
            self.wrap.hard_break();
        }
    }

    fn finish(&mut self) {
        if self.mode != 0 && self.mode != 0xff {
            self.wrap.flush();
        }
    }
}

/// Format the message. `insert` formats one insert, writing its units
/// through the function it is given.
pub fn format<O: Out>(
    at: impl Fn(usize) -> u16,
    opts: Options,
    out: &mut O,
    mut insert: impl FnMut(&Insert, &mut dyn FnMut(u16)) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut lines = Lines {
        wrap: Wrap { out, width: opts.width as usize, line: [0; LINE], len: 0, space: None },
        mode: opts.width,
    };
    let mut shift = 0usize;
    let mut i = 0;
    loop {
        let c = at(i);
        if c == 0 {
            break;
        }
        i += 1;
        if c == CR || c == LF {
            if c == CR && at(i) == LF {
                i += 1;
            }
            lines.source_break();
            continue;
        }
        if c != PERCENT {
            lines.unit(c);
            continue;
        }
        let d = at(i);
        if d == 0 {
            return Err(Error::Invalid);
        }
        i += 1;
        match u8::try_from(d).unwrap_or(0) {
            b'0' => break,
            b'n' => lines.hard_break(),
            b't' => lines.unit(0x09),
            b'r' => lines.unit(CR),
            b'1'..=b'9' => {
                let start = i - 2;
                let mut number = usize::from(d - u16::from(b'0'));
                if (u16::from(b'0')..=u16::from(b'9')).contains(&at(i)) {
                    number = number * 10 + usize::from(at(i) - u16::from(b'0'));
                    i += 1;
                }
                let mut spec = [0u16; MAX_SPEC];
                let mut len = 0;
                if at(i) == BANG {
                    let mut j = i + 1;
                    loop {
                        match at(j) {
                            0 => return Err(Error::Invalid),
                            BANG => break,
                            u => {
                                if len == MAX_SPEC {
                                    return Err(Error::Invalid);
                                }
                                spec[len] = u;
                                len += 1;
                            }
                        }
                        j += 1;
                    }
                    i = j + 1;
                } else {
                    spec[0] = u16::from(b's');
                    len = 1;
                }
                if opts.ignore_inserts {
                    // Copied as written.
                    for k in start..i {
                        lines.unit(at(k));
                    }
                    continue;
                }
                if !opts.has_args {
                    return Err(Error::Invalid);
                }
                let stars = spec[..len].iter().filter(|&&u| u == u16::from(b'*')).count();
                let slot = number - 1 + if opts.array { 0 } else { shift };
                if !opts.array {
                    shift += usize::from(stars != 0);
                }
                if opts.width == 0 {
                    lines.wrap.out.begin_insert();
                }
                insert(&Insert { slot, spec, len }, &mut |u| lines.unit(u))?;
                if opts.width == 0 {
                    lines.wrap.out.end_insert();
                }
            }
            _ => lines.unit(d),
        }
    }
    lines.finish();
    Ok(())
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    struct V(Vec<u16>);
    impl Out for V {
        fn unit(&mut self, u: u16) {
            self.0.push(u);
        }
    }

    /// Format with inserts printed as "<slot:spec>".
    fn run(msg: &str, width: u32, ignore: bool, array: bool) -> Result<String, Error> {
        let m: Vec<u16> = msg.encode_utf16().collect();
        let mut out = V(Vec::new());
        let opts = Options { width, ignore_inserts: ignore, array, has_args: true };
        format(
            |i| m.get(i).copied().unwrap_or(0),
            opts,
            &mut out,
            |ins, put| {
                let s = std::format!("<{}:{}>", ins.slot, String::from_utf16(&ins.spec[..ins.len]).unwrap());
                s.encode_utf16().for_each(put);
                Ok(())
            },
        )?;
        Ok(String::from_utf16(&out.0).unwrap())
    }

    #[test]
    fn escapes_and_inserts() {
        assert_eq!(run("a%%b%nc%td%rz%.%!%\\ e%0rest", 0, false, true).unwrap(), "a%b\r\nc\td\rz.!\\ e");
        assert_eq!(run("<%1> <%2!d!> <%12!-6s!>", 0, false, true).unwrap(), "<<0:s>> <<1:d>> <<11:-6s>>");
        assert_eq!(run("<%1> <%2!d!> %n", 0, true, true).unwrap(), "<%1> <%2!d!> \r\n");
        assert_eq!(run("abc%", 0, false, true), Err(Error::Invalid));
        assert_eq!(run("<%1!d>", 0, false, true), Err(Error::Invalid));
        assert_eq!(run("a%qb", 0, false, true).unwrap(), "aqb");
    }

    #[test]
    fn star_slots() {
        // Learn's examples: the array keeps numbers, the va_list shifts.
        assert_eq!(run("%1!*.*s! %4 %5!*s!", 0, false, true).unwrap(), "<0:*.*s> <3:s> <4:*s>");
        assert_eq!(run("%1!*.*s! %3 %4!*s!", 0, false, false).unwrap(), "<0:*.*s> <3:s> <4:*s>");
    }

    #[test]
    fn line_breaks() {
        assert_eq!(run("a\r\nb\nc\rd", 0, false, true).unwrap(), "a\r\nb\r\nc\r\nd");
        assert_eq!(run("a\r\r\nb", 0, false, true).unwrap(), "a\r\n\r\nb");
        assert_eq!(run("a\r\nb\nc %n d", 0xff, false, true).unwrap(), "a b c \r\n d");
    }

    #[test]
    fn width() {
        assert_eq!(run("aaa bbb ccc", 7, false, true).unwrap(), "aaa\r\nbbb\r\nccc");
        assert_eq!(run("aaa bbb ccc ddddddd e", 5, false, true).unwrap(), "aaa\r\nbbb\r\nccc\r\nddddd\r\ndd e");
        assert_eq!(run("ab\r\ncd ef%ngh", 5, false, true).unwrap(), "ab\r\ncd\r\nef\r\ngh");
        assert_eq!(run("one two", 20, false, true).unwrap(), "one two");
    }

    #[test]
    fn native_boundary_and_single_star() {
        assert_eq!(run("one two", 3, false, true).unwrap(), "one\r\n\r\ntwo\r\n");
        assert_eq!(run("x\ty z", 3, false, true).unwrap(), "x\ty\r\n z");
        assert_eq!(run("%1!*s! %2", 0, false, false).unwrap(), "<0:*s> <2:s>");
        assert_eq!(run("%1!*.*s! %2", 0, false, false).unwrap(), "<0:*.*s> <2:s>");
        assert_eq!(run("%1!*s! %2", 0, false, true).unwrap(), "<0:*s> <1:s>");
    }
}
