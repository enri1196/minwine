//! The Formatted data type (Microsoft's "Formatted"): every Formatted
//! column, and `MsiFormatRecord`.
//!
//! The documented rules:
//! - Brackets or braces with no matching pair stay in the text.
//! - `[name]` is the property's value; a name that is not a valid property
//!   name is blank. Brackets nest and resolve from the inside out:
//!   `[[A]]` is the value of the property that `A`'s value names.
//! - `[%name]` is the environment variable's value.
//! - `[\x]` is the one character `x`, with no further processing; anything
//!   after it in the brackets is dropped.
//! - `[~]` is the null character (`REG_MULTI_SZ` values).
//! - `[#key]` is the file's full path, `[!key]` its full short path (only
//!   in the Value column of the Registry and IniFile tables; elsewhere it
//!   is `[#key]`), and `[$key]` the component's directory. Which path
//!   depends on the component's state, which the guest's [`Env`] knows.
//! - `{text}` with no property name in brackets stays as it is, braces
//!   included. With property names in it, all of them valid, it is the
//!   text without the braces.
//!
//! Inferred, not stated (D922):
//! - A brace group with a property that is blank (nonexistent or empty)
//!   is removed whole.
//! - Only `[name]` references count as property names in a brace group;
//!   `[%..]`, `[#..]`, `[!..]`, `[$..]`, `[\x]` and `[~]` resolve but do
//!   not count. Record fields count.
//! - `[n]`, decimal digits, is field `n` of the record being formatted
//!   (`MsiFormatRecord`); with no record it is blank.
//! - Brackets nest at most 16 deep, and a nested name is at most 255
//!   bytes; deeper or longer is blank.

use crate::text::{Count, Fixed, Sink};
use crate::{Env, is_identifier};

/// The fields of the record `MsiFormatRecord` formats.
pub trait Record {
    /// Write field `index`; nothing for a null field or one past the end.
    fn field(&self, index: usize, out: &mut dyn Sink);
}

/// Where the text is formatted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The Value column of the Registry or IniFile table, where `[!key]` is
    /// the short path.
    pub short_file_paths: bool,
}

/// Format `template` into `out`.
pub fn format(template: &str, env: &dyn Env, record: Option<&dyn Record>, options: Options, out: &mut dyn Sink) {
    let cx = Context { env, record, options };
    cx.text(template, out, &mut Names::default(), 0);
}

const MAX_DEPTH: usize = 16;
const MAX_NAME: usize = 255;

/// The property names a piece of text referred to, and how many of them
/// were blank.
#[derive(Clone, Copy, Debug, Default)]
struct Names {
    seen: usize,
    blank: usize,
}

struct Context<'a> {
    env: &'a dyn Env,
    record: Option<&'a dyn Record>,
    options: Options,
}

impl Context<'_> {
    fn text(&self, s: &str, out: &mut dyn Sink, names: &mut Names, depth: usize) {
        let mut at = 0;
        let mut literal = 0;
        while at < s.len() {
            let byte = s.as_bytes()[at];
            let close = match byte {
                b'[' => close_bracket(s, at),
                b'{' => close_brace(s, at),
                _ => None,
            };
            let Some(end) = close else {
                at += 1;
                continue;
            };
            out.push_str(&s[literal..at]);
            let inner = &s[at + 1..end];
            if byte == b'[' {
                self.group(inner, out, names, depth);
            } else {
                self.braces(inner, out, names, depth);
            }
            at = end + 1;
            literal = at;
        }
        out.push_str(&s[literal..]);
    }

    fn braces(&self, inner: &str, out: &mut dyn Sink, names: &mut Names, depth: usize) {
        let mut found = Names::default();
        self.text(inner, &mut Count::default(), &mut found, depth);
        names.seen += found.seen;
        names.blank += found.blank;
        if found.seen == 0 {
            out.push_str("{");
            self.text(inner, out, &mut Names::default(), depth);
            out.push_str("}");
        } else if found.blank == 0 {
            self.text(inner, out, &mut Names::default(), depth);
        }
    }

    /// The text between a pair of brackets.
    fn group(&self, inner: &str, out: &mut dyn Sink, names: &mut Names, depth: usize) {
        if let Some(escaped) = inner.strip_prefix('\\') {
            if let Some(c) = escaped.chars().next() {
                out.push_str(c.encode_utf8(&mut [0; 4]));
            }
            return;
        }
        if inner == "~" {
            out.push_str("\0");
            return;
        }
        if depth >= MAX_DEPTH {
            names.seen += 1;
            names.blank += 1;
            return;
        }
        let mut nested = Fixed::<MAX_NAME>::default();
        let name = if inner.contains('[') {
            self.text(inner, &mut nested, names, depth + 1);
            nested.get()
        } else {
            Some(inner)
        };
        let Some(name) = name else {
            names.seen += 1;
            names.blank += 1;
            return;
        };
        let (first, rest) = match name.chars().next() {
            Some(c) => (c, &name[c.len_utf8()..]),
            None => ('\0', ""),
        };
        match first {
            '%' => out.push_str(self.env.environment(rest).unwrap_or("")),
            '#' => self.env.file_path(rest, false, out),
            '!' => self.env.file_path(rest, self.options.short_file_paths, out),
            '$' => self.env.component_directory(rest, out),
            '0'..='9' if name.bytes().all(|b| b.is_ascii_digit()) => {
                let mut written = Count::default();
                if let (Some(record), Ok(index)) = (self.record, name.parse::<usize>()) {
                    record.field(index, &mut Tee { a: out, b: &mut written });
                }
                names.seen += 1;
                names.blank += usize::from(written.0 == 0);
            }
            _ => {
                let value = if is_identifier(name) { self.env.property(name).unwrap_or("") } else { "" };
                out.push_str(value);
                names.seen += 1;
                names.blank += usize::from(value.is_empty());
            }
        }
    }
}

/// Writes to two sinks.
struct Tee<'a> {
    a: &'a mut dyn Sink,
    b: &'a mut dyn Sink,
}

impl Sink for Tee<'_> {
    fn push_str(&mut self, s: &str) {
        self.a.push_str(s);
        self.b.push_str(s);
    }
}

/// The position just after `[\x` when `at` is a `[` followed by `\`.
fn skip_escape(s: &str, at: usize) -> Option<usize> {
    let rest = s.get(at + 1..)?;
    let escaped = rest.strip_prefix('\\')?;
    let c = escaped.chars().next()?;
    Some(at + 2 + c.len_utf8())
}

/// The `]` that closes the `[` at `open`, counting nested pairs; an
/// escape `[\x]` holds whatever `x` is.
fn close_bracket(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut at = open;
    while at < s.len() {
        match s.as_bytes()[at] {
            b'[' => {
                depth += 1;
                at = skip_escape(s, at).unwrap_or(at + 1);
                continue;
            }
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
        at += 1;
    }
    None
}

/// The `}` that closes the `{` at `open`, counting nested pairs and
/// skipping escapes.
fn close_brace(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut at = open;
    while at < s.len() {
        match s.as_bytes()[at] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            b'[' => {
                if let Some(next) = skip_escape(s, at) {
                    at = next;
                    continue;
                }
            }
            _ => {}
        }
        at += 1;
    }
    None
}

#[cfg(test)]
mod tests;
