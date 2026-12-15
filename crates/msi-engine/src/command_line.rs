//! Command lines (Microsoft's "Command-Line Options"): msiexec's
//! arguments, and the `PROPERTY=VALUE` pairs of a command line or of
//! `MsiInstallProduct`'s `szCommandLine`.
//!
//! The documented rules:
//! - A property is set with `PROPERTY=VALUE`; "Property values that are
//!   literal strings must be enclosed in quotation marks. Include any white
//!   spaces in the string between the marks." `PROPERTY=""` clears it.
//! - Inside quotation marks, a doubled quotation mark is one literal
//!   quotation mark: `"Acme ""Widgets"" and ""Gizmos."""` is
//!   `Acme "Widgets" and "Gizmos."`.
//! - "All property names on the command line are interpreted as
//!   uppercase but the value retains case sensitivity." Only public
//!   properties can be set this way.
//! - Command-line options are not case sensitive.
//!
//! Inferred, not stated (D888):
//! - Arguments are separated by blanks (spaces and tabs) outside quotation
//!   marks; a quotation mark anywhere in an argument opens or closes a
//!   quoted part.
//! - An argument is a property when the text before its first `=` is a
//!   property name, unquoted.
//! - A quotation mark left open is an error.

use crate::Sink;
use crate::is_identifier;

/// The arguments of a command line, in order.
#[derive(Clone, Debug)]
pub struct Arguments<'a> {
    rest: &'a str,
}

/// A quotation mark that was never closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unterminated;

/// Split `line` into arguments.
pub fn arguments(line: &str) -> Arguments<'_> {
    Arguments { rest: line }
}

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

impl<'a> Iterator for Arguments<'a> {
    type Item = Result<Argument<'a>, Unterminated>;

    fn next(&mut self) -> Option<Self::Item> {
        let text = self.rest.trim_start_matches(is_blank);
        if text.is_empty() {
            self.rest = text;
            return None;
        }
        let mut quoted = false;
        let mut end = text.len();
        for (i, c) in text.char_indices() {
            match c {
                '"' => quoted = !quoted,
                c if is_blank(c) && !quoted => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        self.rest = &text[end..];
        if quoted {
            self.rest = "";
            return Some(Err(Unterminated));
        }
        Some(Ok(Argument { raw: &text[..end] }))
    }
}

/// One argument, as written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Argument<'a> {
    pub raw: &'a str,
}

impl<'a> Argument<'a> {
    /// The argument without its quoting.
    pub fn value(&self) -> Value<'a> {
        Value { raw: self.raw }
    }

    /// `NAME=VALUE`: the name as written, and the value.
    pub fn property(&self) -> Option<(&'a str, Value<'a>)> {
        let (name, value) = self.raw.split_once('=')?;
        is_identifier(name).then_some((name, Value { raw: value }))
    }

    /// An option (`/i`, `-qn`): the text after the `/` or `-`.
    pub fn option(&self) -> Option<&'a str> {
        self.raw.strip_prefix('/').or_else(|| self.raw.strip_prefix('-')).filter(|o| !o.is_empty())
    }
}

/// Write `name` as the command line means it: in uppercase.
pub fn write_name(name: &str, out: &mut dyn Sink) {
    for c in name.chars().flat_map(char::to_uppercase) {
        out.push_str(c.encode_utf8(&mut [0; 4]));
    }
}

/// A value as written, quotation marks included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value<'a> {
    pub raw: &'a str,
}

impl Value<'_> {
    /// Write the value without its quoting.
    pub fn write(&self, out: &mut dyn Sink) {
        let mut quoted = false;
        let mut piece = 0;
        let bytes = self.raw.as_bytes();
        let mut at = 0;
        while at < bytes.len() {
            if bytes[at] != b'"' {
                at += 1;
                continue;
            }
            out.push_str(&self.raw[piece..at]);
            if quoted && bytes.get(at + 1) == Some(&b'"') {
                out.push_str("\"");
                at += 2;
            } else {
                quoted = !quoted;
                at += 1;
            }
            piece = at;
        }
        out.push_str(&self.raw[piece..]);
    }
}

#[cfg(test)]
mod tests;
