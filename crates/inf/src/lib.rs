//! Setup information files (M11, D1629), `no_std` with `alloc` and generic
//! over the allocator: the guest setupapi.dll passes its process heap (D682),
//! the host tests `std`'s. Nothing here touches a file or a guest address.
//!
//! An INF is sections of lines; a line is an optional key and values parted by
//! commas (Learn, "General Syntax Rules for INF Files"). [`Inf::parse`] keeps
//! every line's fields without quotes and comments; [`Inf::text`] puts the
//! strings of `[Strings]` and the directories of `%11%` and the like into one.
//! [`copy`] reads the sections that say which file goes where.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod copy;

#[cfg(test)]
mod tests;

use alloc::vec::Vec;
use core::alloc::Allocator;

/// An allocator the parser clones into each of its collections.
pub trait Alloc: Allocator + Clone {}
impl<T: Allocator + Clone> Alloc for T {}

/// Memory ran out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoMemory;

/// Why a text is no INF.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// A line before the first section (`ERROR_EXPECTED_SECTION_NAME`).
    ExpectedSection,
    /// A `[` without its `]` or with text after it
    /// (`ERROR_BAD_SECTION_NAME_LINE`).
    BadSection,
    /// A name of more than [`MAX_SECTION_NAME`] characters
    /// (`ERROR_SECTION_NAME_TOO_LONG`).
    SectionNameTooLong,
    NoMemory,
}

/// [`Reason`] and the number of the line, from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bad {
    pub reason: Reason,
    pub line: u32,
}

/// `MAX_SECT_NAME_LEN`'s characters (`setupapi.h`: 255 and a NUL).
pub const MAX_SECTION_NAME: usize = 255;

/// A part of [`Inf::pool`].
#[derive(Clone, Copy)]
struct Span {
    at: u32,
    len: u32,
}

struct Section {
    name: Span,
    /// Its lines in [`Inf::lines`].
    first: u32,
    count: u32,
}

#[derive(Clone, Copy)]
struct Line {
    section: u32,
    key: Option<Span>,
    /// Its values in [`Inf::fields`].
    first: u32,
    count: u32,
}

/// A parsed INF.
pub struct Inf<A: Alloc> {
    pool: Vec<u16, A>,
    sections: Vec<Section, A>,
    lines: Vec<Line, A>,
    fields: Vec<Span, A>,
    /// The `[Strings]` sections in the order they are asked, the language's
    /// own first.
    strings: [Option<u32>; 3],
    alloc: A,
}

impl<A: Alloc> core::fmt::Debug for Inf<A> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Inf").field("sections", &self.sections.len()).field("lines", &self.lines.len()).finish()
    }
}

/// Appends the directory of a number, as `%11%` names it, to a text; false if
/// there is none of that number.
pub type Dirs<'a, A> = dyn FnMut(u32, &mut Vec<u16, A>) -> Result<bool, NoMemory> + 'a;

/// Append `units` to `out`.
pub fn append<A: Alloc>(out: &mut Vec<u16, A>, units: &[u16]) -> Result<(), NoMemory> {
    out.try_reserve(units.len()).map_err(|_| NoMemory)?;
    out.extend_from_slice(units);
    Ok(())
}

fn push<T, A: Alloc>(v: &mut Vec<T, A>, x: T) -> Result<(), NoMemory> {
    v.try_reserve(1).map_err(|_| NoMemory)?;
    v.push(x);
    Ok(())
}

fn lower(c: u16) -> u16 {
    if (b'A' as u16..=b'Z' as u16).contains(&c) { c + 32 } else { c }
}

/// Whether two names are the same, the case of ASCII letters aside.
pub fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&a, &b)| lower(a) == lower(b))
}

/// Whether `a` is the ASCII name `b`, in any case.
pub fn is(a: &[u16], b: &str) -> bool {
    a.len() == b.len() && a.iter().zip(b.bytes()).all(|(&a, b)| lower(a) == lower(b as u16))
}

fn blank(c: u16) -> bool {
    c == b' ' as u16 || c == b'\t' as u16 || c == 0xFEFF || c == 0x1A
}

/// The number `s` states (`SetupGetIntField`): decimal with a sign, or
/// hexadecimal after `0x`.
pub fn number(s: &[u16]) -> Option<i32> {
    let (minus, s) = match s {
        [c, rest @ ..] if *c == b'-' as u16 => (true, rest),
        [c, rest @ ..] if *c == b'+' as u16 => (false, rest),
        _ => (false, s),
    };
    let (radix, digits) = match s {
        [z, x, rest @ ..] if *z == b'0' as u16 && lower(*x) == b'x' as u16 => (16, rest),
        _ => (10, s),
    };
    if digits.is_empty() {
        return None;
    }
    let mut n = 0u32;
    for &c in digits {
        let d = char::from_u32(c.into())?.to_digit(radix)?;
        n = n.checked_mul(radix)?.checked_add(d)?;
    }
    if radix == 10 && n > i32::MAX as u32 + minus as u32 {
        return None;
    }
    Some(if minus { (n as i32).wrapping_neg() } else { n as i32 })
}

/// The parser's state over one text.
struct Parser<'a, A: Alloc> {
    text: &'a [u16],
    at: usize,
    /// The number of the line read, from 1.
    line: u32,
    inf: Inf<A>,
}

const NL: u16 = b'\n' as u16;
const CR: u16 = b'\r' as u16;
const QUOTE: u16 = b'"' as u16;
const COMMENT: u16 = b';' as u16;
const MORE: u16 = b'\\' as u16;
const COMMA: u16 = b',' as u16;
const EQUALS: u16 = b'=' as u16;
const OPEN: u16 = b'[' as u16;
const CLOSE: u16 = b']' as u16;
const PERCENT: u16 = b'%' as u16;

/// What ended a field.
#[derive(PartialEq, Eq)]
enum End {
    Line,
    Comma,
    Equals,
}

impl<A: Alloc> Parser<'_, A> {
    fn peek(&self) -> Option<u16> {
        self.text.get(self.at).copied()
    }

    /// The end of a line, consumed: a line feed, a carriage return or both.
    fn newline(&mut self) {
        if self.peek() == Some(CR) {
            self.at += 1;
        }
        if self.peek() == Some(NL) {
            self.at += 1;
        }
        self.line += 1;
    }

    fn at_newline(&self) -> bool {
        matches!(self.peek(), None | Some(CR | NL))
    }

    fn skip_blanks(&mut self) {
        while self.peek().is_some_and(blank) {
            self.at += 1;
        }
    }

    fn skip_comment(&mut self) {
        while !self.at_newline() {
            self.at += 1;
        }
    }

    /// Whether the backslash here continues the line: nothing but blanks and
    /// a comment follows it.
    fn continues(&self) -> bool {
        let rest = self.text[self.at + 1..].iter().copied();
        match rest.clone().find(|&c| !blank(c)) {
            None | Some(CR | NL | COMMENT) => true,
            Some(_) => false,
        }
    }

    /// Read a field into the pool, without its quotes, outer blanks and
    /// comment. `=` ends it only while `key` may still come.
    fn field(&mut self, key: bool) -> Result<(Span, End), NoMemory> {
        let at = self.inf.pool.len();
        // The length up to the last character that is no outer blank.
        let mut kept = at;
        self.skip_blanks();
        let end = loop {
            let Some(c) = self.peek() else { break End::Line };
            match c {
                CR | NL => break End::Line,
                COMMENT => {
                    self.skip_comment();
                    break End::Line;
                }
                COMMA => {
                    self.at += 1;
                    break End::Comma;
                }
                EQUALS if key => {
                    self.at += 1;
                    break End::Equals;
                }
                MORE if self.continues() => {
                    self.skip_comment();
                    if self.peek().is_some() {
                        self.newline();
                    }
                    self.skip_blanks();
                }
                QUOTE => {
                    self.at += 1;
                    while !self.at_newline() {
                        let c = self.text[self.at];
                        self.at += 1;
                        if c == QUOTE {
                            if self.peek() != Some(QUOTE) {
                                break;
                            }
                            self.at += 1;
                        }
                        push(&mut self.inf.pool, c)?;
                    }
                    kept = self.inf.pool.len();
                }
                c => {
                    self.at += 1;
                    push(&mut self.inf.pool, c)?;
                    if !blank(c) {
                        kept = self.inf.pool.len();
                    }
                }
            }
        };
        self.inf.pool.truncate(kept);
        Ok((Span { at: at as u32, len: (kept - at) as u32 }, end))
    }

    /// The section line here, from its `[`: the section's index, a new one's
    /// or that of the one with this name.
    fn section(&mut self) -> Result<u32, Reason> {
        let start = self.at + 1;
        while !self.at_newline() && self.peek() != Some(CLOSE) {
            self.at += 1;
        }
        if self.peek() != Some(CLOSE) {
            return Err(Reason::BadSection);
        }
        let mut name = &self.text[start..self.at];
        self.at += 1;
        self.skip_blanks();
        if self.peek() == Some(COMMENT) {
            self.skip_comment();
        }
        if !self.at_newline() {
            return Err(Reason::BadSection);
        }
        while let [c, rest @ ..] = name
            && blank(*c)
        {
            name = rest;
        }
        while let [rest @ .., c] = name
            && blank(*c)
        {
            name = rest;
        }
        if name.len() > MAX_SECTION_NAME {
            return Err(Reason::SectionNameTooLong);
        }
        if let Some(i) = self.inf.section(name) {
            return Ok(i);
        }
        let span = Span { at: self.inf.pool.len() as u32, len: name.len() as u32 };
        append(&mut self.inf.pool, name).map_err(|_| Reason::NoMemory)?;
        push(&mut self.inf.sections, Section { name: span, first: 0, count: 0 }).map_err(|_| Reason::NoMemory)?;
        Ok(self.inf.sections.len() as u32 - 1)
    }

    /// The line of values here, in `section`.
    fn values(&mut self, section: u32) -> Result<(), NoMemory> {
        let first = self.inf.fields.len() as u32;
        let mut key = None;
        let mut may_have_key = true;
        loop {
            let (span, end) = self.field(may_have_key)?;
            may_have_key = false;
            if end == End::Equals {
                key = Some(span);
                continue;
            }
            push(&mut self.inf.fields, span)?;
            if end == End::Line {
                break;
            }
        }
        let mut count = self.inf.fields.len() as u32 - first;
        // `key =` has no value; a lone continuation or comment is no line.
        if count == 1 && self.inf.fields[first as usize].len == 0 {
            self.inf.fields.truncate(first as usize);
            count = 0;
            if key.is_none() {
                return Ok(());
            }
        }
        push(&mut self.inf.lines, Line { section, key, first, count })
    }

    fn run(&mut self) -> Result<(), Reason> {
        let mut section = None;
        while self.peek().is_some() {
            self.skip_blanks();
            match self.peek() {
                None | Some(CR | NL) => {}
                Some(COMMENT) => self.skip_comment(),
                Some(OPEN) => section = Some(self.section()?),
                Some(_) => {
                    let s = section.ok_or(Reason::ExpectedSection)?;
                    self.values(s).map_err(|_| Reason::NoMemory)?;
                }
            }
            if self.peek().is_some() {
                self.newline();
            }
        }
        Ok(())
    }
}

impl<A: Alloc> Inf<A> {
    /// The INF in `text`, its strings for the language `langid`.
    pub fn parse(text: &[u16], langid: u16, alloc: A) -> Result<Inf<A>, Bad> {
        let inf = Inf {
            pool: Vec::new_in(alloc.clone()),
            sections: Vec::new_in(alloc.clone()),
            lines: Vec::new_in(alloc.clone()),
            fields: Vec::new_in(alloc.clone()),
            strings: [None; 3],
            alloc,
        };
        let mut p = Parser { text, at: 0, line: 1, inf };
        if let Err(reason) = p.run() {
            return Err(Bad { reason, line: p.line });
        }
        let line = p.line;
        let mut inf = p.inf;
        inf.gather().map_err(|_| Bad { reason: Reason::NoMemory, line })?;
        inf.strings = [Some(langid), Some(0x400 | (langid & 0x3FF)), None].map(|lang| inf.strings_of(lang));
        Ok(inf)
    }

    /// Put the lines of each section together, in their order: a section may
    /// be written in several parts.
    fn gather(&mut self) -> Result<(), NoMemory> {
        for l in &self.lines {
            self.sections[l.section as usize].count += 1;
        }
        let mut at = 0;
        for s in &mut self.sections {
            s.first = at;
            at += s.count;
            s.count = 0;
        }
        let mut sorted: Vec<Line, A> = Vec::new_in(self.alloc.clone());
        sorted.try_reserve_exact(self.lines.len()).map_err(|_| NoMemory)?;
        sorted.extend_from_slice(&self.lines);
        for l in &self.lines {
            let s = &mut self.sections[l.section as usize];
            sorted[(s.first + s.count) as usize] = *l;
            s.count += 1;
        }
        self.lines = sorted;
        Ok(())
    }

    /// `[Strings]`, or `[Strings.LLLL]` of a language, four hexadecimal
    /// digits.
    fn strings_of(&self, lang: Option<u16>) -> Option<u32> {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut name = [0u16; 12];
        for (n, c) in name.iter_mut().zip(b"Strings.") {
            *n = *c as u16;
        }
        let Some(lang) = lang else { return self.section(&name[..7]) };
        for (i, n) in name[8..].iter_mut().enumerate() {
            *n = HEX[(lang >> (12 - 4 * i)) as usize & 0xF] as u16;
        }
        self.section(&name)
    }

    pub fn allocator(&self) -> A {
        self.alloc.clone()
    }

    fn span(&self, s: Span) -> &[u16] {
        &self.pool[s.at as usize..(s.at + s.len) as usize]
    }

    /// The number of sections.
    pub fn sections(&self) -> u32 {
        self.sections.len() as u32
    }

    /// The section called `name`.
    pub fn section(&self, name: &[u16]) -> Option<u32> {
        self.sections.iter().position(|s| same(self.span(s.name), name)).map(|i| i as u32)
    }

    /// The section with the ASCII name `name`.
    pub fn section_named(&self, name: &str) -> Option<u32> {
        self.sections.iter().position(|s| is(self.span(s.name), name)).map(|i| i as u32)
    }

    pub fn section_name(&self, section: u32) -> Option<&[u16]> {
        self.sections.get(section as usize).map(|s| self.span(s.name))
    }

    /// The number of lines of a section, 0 for none.
    pub fn line_count(&self, section: u32) -> u32 {
        self.sections.get(section as usize).map_or(0, |s| s.count)
    }

    fn line(&self, section: u32, line: u32) -> Option<&Line> {
        let s = self.sections.get(section as usize)?;
        (line < s.count).then(|| &self.lines[(s.first + line) as usize])
    }

    /// The fields of a line of [`line_count`](Self::line_count)'s, its key
    /// not counted.
    pub fn field_count(&self, section: u32, line: u32) -> Option<u32> {
        self.line(section, line).map(|l| l.count)
    }

    /// A line's field as written: its key for 0, its values from 1. The one
    /// value of a line without a key is its key too.
    pub fn raw(&self, section: u32, line: u32, field: u32) -> Option<&[u16]> {
        let l = self.line(section, line)?;
        let span = match field {
            0 if l.key.is_some() => l.key?,
            0 if l.count == 1 => self.fields[l.first as usize],
            0 => return None,
            f if f <= l.count => self.fields[(l.first + f - 1) as usize],
            _ => return None,
        };
        Some(self.span(span))
    }

    /// Whether a line was written `key = …`.
    pub fn has_key(&self, section: u32, line: u32) -> bool {
        self.line(section, line).is_some_and(|l| l.key.is_some())
    }

    /// The first line from `from` on whose key is `key`, itself possibly a
    /// `%string%`.
    pub fn find(&self, section: u32, key: &[u16], from: u32) -> Option<u32> {
        (from..self.line_count(section)).find(|&i| {
            self.raw(section, i, 0).is_some_and(|k| {
                same(k, key)
                    || matches!(k, [PERCENT, name @ .., PERCENT] if self.string(name).is_some_and(|s| same(s, key)))
            })
        })
    }

    /// [`find`](Self::find) of an ASCII key in the section of an ASCII name,
    /// with the section.
    pub fn find_named(&self, section: &str, key: &str) -> Option<(u32, u32)> {
        let s = self.section_named(section)?;
        let line = (0..self.line_count(s)).find(|&i| self.raw(s, i, 0).is_some_and(|k| is(k, key)))?;
        Some((s, line))
    }

    /// The string `name` of the `[Strings]` sections.
    pub fn string(&self, name: &[u16]) -> Option<&[u16]> {
        self.strings.iter().flatten().find_map(|&s| {
            let line = (0..self.line_count(s))
                .find(|&i| self.has_key(s, i) && same(self.raw(s, i, 0).unwrap_or(&[]), name))?;
            Some(self.raw(s, line, 1).unwrap_or(&[]))
        })
    }

    /// Append `text` to `out` with its substitutions made: `%%` is a percent
    /// sign, `%name%` the string `name`, `%number%` what `dir` appends for
    /// the directory of that number. A name neither knows stays as written.
    pub fn expand(&self, text: &[u16], dir: &mut Dirs<'_, A>, out: &mut Vec<u16, A>) -> Result<(), NoMemory> {
        let mut rest = text;
        while let Some(i) = rest.iter().position(|&c| c == PERCENT) {
            append(out, &rest[..i])?;
            let after = &rest[i + 1..];
            let Some(j) = after.iter().position(|&c| c == PERCENT) else {
                return append(out, &rest[i..]);
            };
            let name = &after[..j];
            let known = if name.is_empty() {
                append(out, &[PERCENT])?;
                true
            } else if let Some(s) = self.string(name) {
                append(out, s)?;
                true
            } else {
                match number(name) {
                    Some(n) => dir(n as u32, out)?,
                    None => false,
                }
            };
            if known {
                rest = &after[j + 1..];
            } else {
                // The second sign may begin the next name.
                append(out, &rest[i..=i + j])?;
                rest = &after[j..];
            }
        }
        append(out, rest)
    }

    /// Field `field` of a line with its substitutions made; `None` if the
    /// line has no such field.
    pub fn text(
        &self,
        section: u32,
        line: u32,
        field: u32,
        dir: &mut Dirs<'_, A>,
    ) -> Result<Option<Vec<u16, A>>, NoMemory> {
        let Some(raw) = self.raw(section, line, field) else { return Ok(None) };
        let mut out = Vec::new_in(self.alloc.clone());
        self.expand(raw, dir, &mut out)?;
        Ok(Some(out))
    }

    /// A line as one text (`SetupGetLineText`): `key=value,value`, without
    /// comments and needless blanks, a field in quotes where its characters
    /// ask for them.
    pub fn join(&self, section: u32, line: u32, dir: &mut Dirs<'_, A>) -> Result<Option<Vec<u16, A>>, NoMemory> {
        let Some(n) = self.field_count(section, line) else { return Ok(None) };
        let key = self.has_key(section, line);
        let mut out = Vec::new_in(self.alloc.clone());
        for i in !key as u32..=n {
            match i {
                1 if key => append(&mut out, &[EQUALS])?,
                0 | 1 => {}
                _ => append(&mut out, &[COMMA])?,
            }
            let Some(t) = self.text(section, line, i, dir)? else { continue };
            let special = |c: &u16| [COMMA, COMMENT, QUOTE, EQUALS].contains(c) || blank(*c);
            if !t.iter().any(special) {
                append(&mut out, &t)?;
                continue;
            }
            append(&mut out, &[QUOTE])?;
            for c in t.iter() {
                append(&mut out, if *c == QUOTE { &[QUOTE, QUOTE] } else { core::slice::from_ref(c) })?;
            }
            append(&mut out, &[QUOTE])?;
        }
        Ok(Some(out))
    }
}
