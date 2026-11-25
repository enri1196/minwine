//! `CommandLineToArgvW`'s splitting (D435).
//!
//! The program name is read without escapes: from a leading quote to the
//! next quote, else up to the first space or tab (D37: minwine quotes
//! argv[0] only when it holds a space or tab, and a path has no quote). The
//! other arguments follow Learn's three backslash rules: 2n backslashes and
//! a quote give n backslashes and toggle quoting, 2n+1 backslashes and a
//! quote give n backslashes and a literal quote, backslashes before
//! anything else are literal. Inside quotes, a quote followed by another
//! gives one literal quote and ends the quoted part; the CRT's own splitter
//! (`crt::argv`, the 2008 rule) stays quoted there instead.

/// Space and tab separate arguments.
fn blank(c: u16) -> bool {
    c == b' ' as u16 || c == b'\t' as u16
}

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;

/// Where the split arguments go.
pub trait Sink {
    /// One unit of the current argument.
    fn unit(&mut self, c: u16);
    /// The current argument ends.
    fn end(&mut self);
}

/// Split the non-empty command line whose unit at index `i` is `at(i)` (zero
/// at the end). The program name always ends with [`Sink::end`], empty or
/// not; an empty line is the caller's (the module's path).
pub fn split(at: impl Fn(usize) -> u16, sink: &mut impl Sink) {
    let mut i = 0;
    if at(0) == QUOTE {
        i = 1;
        loop {
            let c = at(i);
            if c == 0 {
                break;
            }
            i += 1;
            if c == QUOTE {
                break;
            }
            sink.unit(c);
        }
    } else {
        loop {
            let c = at(i);
            if c == 0 || blank(c) {
                break;
            }
            sink.unit(c);
            i += 1;
        }
    }
    sink.end();
    loop {
        while blank(at(i)) {
            i += 1;
        }
        if at(i) == 0 {
            return;
        }
        let mut quoted = false;
        loop {
            let mut slashes = 0;
            while at(i) == BACKSLASH {
                slashes += 1;
                i += 1;
            }
            let c = at(i);
            if c == QUOTE {
                for _ in 0..slashes / 2 {
                    sink.unit(BACKSLASH);
                }
                i += 1;
                if slashes % 2 == 1 {
                    sink.unit(QUOTE);
                } else if quoted && at(i) == QUOTE {
                    sink.unit(QUOTE);
                    i += 1;
                    quoted = false;
                } else {
                    quoted = !quoted;
                }
                continue;
            }
            for _ in 0..slashes {
                sink.unit(BACKSLASH);
            }
            if c == 0 || (blank(c) && !quoted) {
                break;
            }
            sink.unit(c);
            i += 1;
        }
        sink.end();
    }
}

/// What [`split`] produces, measured: the argument count and the units of
/// all arguments with one terminating NUL each.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub args: usize,
    pub units: usize,
}

impl Sink for Count {
    fn unit(&mut self, _: u16) {
        self.units += 1;
    }
    fn end(&mut self) {
        self.args += 1;
        self.units += 1;
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    #[derive(Default)]
    struct Collect {
        cur: Vec<u16>,
        args: Vec<String>,
    }

    impl Sink for Collect {
        fn unit(&mut self, c: u16) {
            self.cur.push(c);
        }
        fn end(&mut self) {
            self.args.push(String::from_utf16(&self.cur).unwrap());
            self.cur.clear();
        }
    }

    fn parse(line: &str) -> Vec<String> {
        let w: Vec<u16> = line.encode_utf16().collect();
        let mut c = Collect::default();
        split(|i| w.get(i).copied().unwrap_or(0), &mut c);
        let mut n = Count::default();
        split(|i| w.get(i).copied().unwrap_or(0), &mut n);
        assert_eq!(n.args, c.args.len());
        assert_eq!(n.units, c.args.iter().map(|a| a.encode_utf16().count() + 1).sum::<usize>());
        c.args
    }

    #[test]
    fn learn_backslash_rules() {
        // The examples of "Parsing C++ command-line arguments" (Learn),
        // after a program name.
        assert_eq!(parse(r#"p "abc" d e"#), ["p", "abc", "d", "e"]);
        assert_eq!(parse(r#"p a\\b d"e f"g h"#), ["p", r"a\\b", "de fg", "h"]);
        assert_eq!(parse(r#"p a\\\"b c d"#), ["p", r#"a\"b"#, "c", "d"]);
        assert_eq!(parse(r#"p a\\\\"b c" d e"#), ["p", r"a\\b c", "d", "e"]);
        // The CRT gives one argument `ab" c d` here (the 2008 rule).
        assert_eq!(parse(r#"p a"b"" c d"#), ["p", r#"ab""#, "c", "d"]);
    }

    #[test]
    fn the_program_name_has_no_escapes() {
        assert_eq!(parse(r#""C:\a b\x.exe" 1"#), [r"C:\a b\x.exe", "1"]);
        assert_eq!(parse(r#"C:\a\x.exe 1"#), [r"C:\a\x.exe", "1"]);
        assert_eq!(parse(r#"a\"b c"#), [r#"a\"b"#, "c"]);
        assert_eq!(parse(r#""a b"c d"#), ["a b", "c", "d"], "the name ends at its closing quote");
        assert_eq!(parse(r#""unterminated name"#), ["unterminated name"]);
        assert_eq!(parse(" x"), ["", "x"], "a leading blank is an empty name");
        assert_eq!(parse("\"\""), [""]);
        assert_eq!(parse("p\tq  "), ["p", "q"]);
    }

    #[test]
    fn doubled_quotes_inside_quotes() {
        assert_eq!(parse(r#"p "a""b""#), ["p", r#"a"b"#]);
        assert_eq!(parse(r#"p """"#), ["p", r#"""#]);
        assert_eq!(parse(r#"p """""#), ["p", r#"""#]);
        assert_eq!(parse(r#"p """""""#), ["p", r#""""#]);
        assert_eq!(parse(r#"p a""b"#), ["p", "ab"]);
        assert_eq!(parse(r#"p "" """#), ["p", "", ""]);
        assert_eq!(parse(r#"p "a b"#), ["p", "a b"], "an open quote runs to the end");
        assert_eq!(parse(r#"p a\\"#), ["p", r"a\\"]);
    }
}
