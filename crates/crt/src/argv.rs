//! Splitting a command line into `argv`, as the CRT startup does (D104).
//!
//! The rules are those of "Parsing C command-line arguments" (Microsoft
//! Learn):
//!
//! - the program name, `argv[0]`, ends at the first space or tab outside
//!   double quotes; quotes toggle and are dropped, and backslashes are
//!   literal;
//! - other arguments are separated by spaces and tabs outside quotes;
//! - `2n` backslashes before a quote become `n` backslashes, and the quote
//!   toggles quoting; `2n + 1` become `n` and a literal quote;
//! - backslashes not before a quote are literal;
//! - inside quotes, `""` is a literal quote and quoting continues.
//!
//! The parser emits each argument's units to an [`ArgSink`], so a caller
//! can count first and fill a single allocation second.

/// Receives the parsed arguments.
pub trait ArgSink {
    /// One unit (byte or UTF-16 unit) of the current argument.
    fn unit(&mut self, c: u32);
    /// The current argument is complete.
    fn end(&mut self);
}

const QUOTE: u32 = b'"' as u32;
const BACKSLASH: u32 = b'\\' as u32;

fn blank(c: u32) -> bool {
    c == b' ' as u32 || c == b'\t' as u32
}

/// Split the command line whose unit at index `i` is `at(i)` (zero at the
/// end). Every argument, the program name included, ends with
/// [`ArgSink::end`].
pub fn split(at: impl Fn(usize) -> u32, sink: &mut impl ArgSink) {
    let mut i = 0;
    let mut quoted = false;
    // The program name.
    loop {
        let c = at(i);
        if c == 0 || (blank(c) && !quoted) {
            break;
        }
        i += 1;
        if c == QUOTE {
            quoted = !quoted;
        } else {
            sink.unit(c);
        }
    }
    sink.end();
    quoted = false;
    loop {
        while blank(at(i)) {
            i += 1;
        }
        if at(i) == 0 {
            return;
        }
        loop {
            let mut slashes = 0;
            while at(i) == BACKSLASH {
                slashes += 1;
                i += 1;
            }
            let c = at(i);
            let mut literal = true;
            if c == QUOTE {
                if slashes % 2 == 0 {
                    if quoted && at(i + 1) == QUOTE {
                        i += 1;
                    } else {
                        literal = false;
                        quoted = !quoted;
                    }
                }
                slashes /= 2;
            }
            for _ in 0..slashes {
                sink.unit(BACKSLASH);
            }
            if c == 0 || (blank(c) && !quoted) {
                break;
            }
            if literal {
                sink.unit(c);
            }
            i += 1;
        }
        sink.end();
    }
}

/// Where the command line whose unit at index `i` is `at(i)` continues
/// after the program name and the blanks after it: WinMain's `lpCmdLine`
/// (Learn: the command line without the program name), as
/// `_get_narrow_winmain_command_line` and `_get_wide_winmain_command_line`
/// give it. The program name ends as [`split`]'s `argv[0]` does; that the
/// UCRT uses the same rule is inferred (D790).
pub fn winmain_start(at: impl Fn(usize) -> u32) -> usize {
    let mut i = 0;
    let mut quoted = false;
    loop {
        let c = at(i);
        if c == 0 || (blank(c) && !quoted) {
            break;
        }
        if c == QUOTE {
            quoted = !quoted;
        }
        i += 1;
    }
    while blank(at(i)) {
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    #[derive(Default)]
    struct Collect {
        args: Vec<String>,
        cur: String,
    }

    impl ArgSink for Collect {
        fn unit(&mut self, c: u32) {
            self.cur.push(char::from_u32(c).unwrap());
        }
        fn end(&mut self) {
            self.args.push(core::mem::take(&mut self.cur));
        }
    }

    fn parse(line: &str) -> Vec<String> {
        let b = line.as_bytes();
        let mut c = Collect::default();
        split(|i| b.get(i).copied().map_or(0, u32::from), &mut c);
        c.args
    }

    #[test]
    fn microsoft_learn_examples() {
        // The table of "Parsing C command-line arguments".
        assert_eq!(parse(r#"p "abc" d e"#), ["p", "abc", "d", "e"]);
        assert_eq!(parse(r#"p a\\b d"e f"g h"#), ["p", r"a\\b", "de fg", "h"]);
        assert_eq!(parse(r#"p a\\\"b c d"#), ["p", r#"a\"b"#, "c", "d"]);
        assert_eq!(parse(r#"p a\\\\"b c" d e"#), ["p", r"a\\b c", "d", "e"]);
        assert_eq!(parse(r#"p a"b"" c d"#), ["p", r#"ab" c d"#]);
    }

    #[test]
    fn program_name_rules() {
        assert_eq!(parse(r#""C:\Program Files\x.exe" a"#), [r"C:\Program Files\x.exe", "a"]);
        assert_eq!(parse(r"C:\a\b.exe"), [r"C:\a\b.exe"]);
        assert_eq!(parse(r#"x"y z"w v"#), ["xy zw", "v"]);
        assert_eq!(parse(""), [""]);
    }

    #[test]
    fn blanks_and_empty_arguments() {
        assert_eq!(parse("p \t a  \t"), ["p", "a"]);
        assert_eq!(parse(r#"p "" b"#), ["p", "", "b"]);
        assert_eq!(parse(r#"p a\b\ c"#), ["p", r"a\b\", "c"]);
        assert_eq!(parse(r#"p "a b"#), ["p", "a b"]);
    }

    #[test]
    fn winmain_command_line_follows_the_program_name() {
        let start = |s: &str| {
            let b = s.as_bytes();
            winmain_start(|i| b.get(i).map_or(0, |&c| u32::from(c)))
        };
        assert_eq!(start(r#"game.exe -a b"#), 9);
        assert_eq!(start("\"C:\\a b\\game.exe\"  \t-x"), 20);
        assert_eq!(start(r#"a"b c"d e"#), 8);
        assert_eq!(start("game.exe"), 8);
        assert_eq!(start("game.exe   "), 11);
        assert_eq!(start(""), 0);
    }
}
