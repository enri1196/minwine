//! The condition of a conditional ACE, between its text and the bytes that
//! follow the entry's SID (M11, D1281, D1331): `AddConditionalAce`,
//! `GetStringConditionFromBinary` and the `XA`, `XD`, `XU` and `ZA` entries of
//! a descriptor string; and what it says of a token ([`truth`]).
//!
//! The text is `cond-expr` of \[MS-DTYP\] 2.5.1.1 and Learn's "Security
//! Descriptor Definition Language for Conditional ACEs"; the bytes are the
//! postfix tokens of \[MS-DTYP\] 2.4.4.17.4 to 2.4.4.17.8.
//!
//! Observed (native run 51923981536, section `lists`): the text stands in
//! parentheses; `Exists` takes no `@User.` attribute; whatever is malformed is
//! `ERROR_INVALID_ACL`; the text written back has every operand of an operator
//! in parentheses, prefixes in upper case and hexadecimal digits in lower case.

use crate::sddl::{self, Error};
use crate::sidstr;

/// `ACE_CONDITION_SIGNATURE`.
pub const SIGNATURE: [u8; 4] = *b"artx";

const INT64: u8 = 0x04;
const STRING: u8 = 0x10;
const OCTETS: u8 = 0x18;
const COMPOSITE: u8 = 0x50;
const SID: u8 = 0x51;
const LOCAL: u8 = 0xF8;
const RESOURCE: u8 = 0xFA;
const DEVICE: u8 = 0xFB;
const NOT: u8 = 0xA2;
const AND: u8 = 0xA0;
const OR: u8 = 0xA1;

/// The prefixes of attribute names and their tokens, as they are written back
/// (`@USER.` observed, the others inferred from it).
const PREFIXES: [(&str, u8); 3] = [("@USER.", 0xF9), ("@RESOURCE.", RESOURCE), ("@DEVICE.", DEVICE)];

/// Between an attribute and one value (2.4.4.17.6); `<=` before `<`.
const ORDERS: [(&str, u8); 4] = [("<=", 0x83), (">=", 0x85), ("<", 0x82), (">", 0x84)];
/// Between an attribute and one value or a list of them.
const EQUALS: [(&str, u8); 2] = [("==", 0x80), ("!=", 0x81)];
const SETS: [(&str, u8); 4] = [("Contains", 0x86), ("Any_of", 0x88), ("Not_Contains", 0x8E), ("Not_Any_of", 0x8F)];
/// Before a list of SIDs.
const MEMBERS: [(&str, u8); 8] = [
    ("Member_of", 0x89),
    ("Device_Member_of", 0x8A),
    ("Member_of_Any", 0x8B),
    ("Device_Member_of_Any", 0x8C),
    ("Not_Member_of", 0x90),
    ("Not_Device_Member_of", 0x91),
    ("Not_Member_of_Any", 0x92),
    ("Not_Device_Member_of_Any", 0x93),
];
/// Before an attribute.
const EXISTS: [(&str, u8); 2] = [("Exists", 0x87), ("Not_Exists", 0x8D)];

/// How deep parentheses and `!` may nest: the parser recurses. minwine's
/// own limit, Windows' is not documented.
const DEPTH: u32 = 128;

/// `attr-char1`.
fn simple(u: u16) -> bool {
    u8::try_from(u).is_ok_and(|b| b.is_ascii_alphanumeric() || b":./_".contains(&b))
}

/// `attr-char2`, but for the `%` that starts a character's number.
fn prefixed(u: u16) -> bool {
    simple(u) || u >= 0x80 || u8::try_from(u).is_ok_and(|b| b"#$'*+-;?@[\\]^`{}~".contains(&b))
}

fn space(u: u16) -> bool {
    matches!(u, 0x09..=0x0D | 0x20)
}

fn digit(u: u16, radix: u32) -> Option<u32> {
    char::from_u32(u.into())?.to_digit(radix)
}

struct Parser<'a> {
    /// The text's units, of which `pos..end` are still to be read.
    at: &'a dyn Fn(usize) -> u16,
    pos: usize,
    end: usize,
    put: &'a mut dyn FnMut(usize, &[u8]),
    len: usize,
    depth: u32,
}

type Parsed = Result<(), Error>;

impl Parser<'_> {
    /// The unit `i` after the next one.
    fn unit(&self, i: usize) -> Option<u16> {
        self.pos.checked_add(i).filter(|&i| i < self.end).map(self.at)
    }

    /// How many of the next units `is` accepts, up to the first it does not.
    fn run(&self, is: impl Fn(u16) -> bool) -> usize {
        (self.pos..self.end).take_while(|&i| is((self.at)(i))).count()
    }

    /// Where the next `c` is.
    fn find(&self, c: u8) -> Option<usize> {
        let n = self.run(|u| u != u16::from(c));
        (self.pos + n < self.end).then_some(n)
    }

    /// Pass over `n` units.
    fn skip(&mut self, n: usize) {
        self.pos += n;
    }

    fn emit(&mut self, b: &[u8]) {
        (self.put)(self.len, b);
        self.len += b.len();
    }

    /// The length field at `at`: what was written since.
    fn close(&mut self, at: usize) -> Parsed {
        let n = u32::try_from(self.len - at - 4).map_err(|_| Error::Syntax)?;
        (self.put)(at, &n.to_le_bytes());
        Ok(())
    }

    /// A token with a length field, left open.
    fn open(&mut self, token: u8) -> usize {
        self.emit(&[token]);
        self.emit(&[0; 4]);
        self.len - 4
    }

    fn spaces(&mut self) {
        self.skip(self.run(space));
    }

    /// Is `s`, in either case, next? ABNF's strings have no case.
    fn sees(&self, s: &str) -> bool {
        s.bytes()
            .enumerate()
            .all(|(i, b)| self.unit(i).and_then(|u| u8::try_from(u).ok()).is_some_and(|u| u.eq_ignore_ascii_case(&b)))
    }

    fn eat(&mut self, s: &str) -> bool {
        let there = self.sees(s);
        if there {
            self.skip(s.len());
        }
        there
    }

    fn expect(&mut self, s: &str) -> Parsed {
        if self.eat(s) { Ok(()) } else { Err(Error::Syntax) }
    }

    fn eat_of(&mut self, table: &[(&str, u8)]) -> Option<u8> {
        table.iter().find(|(s, _)| self.eat(s)).map(|&(_, token)| token)
    }

    /// The operator of `table` whose name is the whole next word.
    fn sees_word(&self, table: &[(&str, u8)]) -> Option<(usize, u8)> {
        let n = self.run(simple);
        table.iter().find(|(s, _)| s.len() == n && self.sees(s)).map(|&(_, token)| (n, token))
    }

    /// `expr`: `||` binds less than `&&`.
    fn expr(&mut self) -> Parsed {
        self.all_of()?;
        while self.eat("||") {
            self.all_of()?;
            self.emit(&[OR]);
        }
        Ok(())
    }

    /// `super-term`.
    fn all_of(&mut self) -> Parsed {
        self.factor()?;
        while self.eat("&&") {
            self.factor()?;
            self.emit(&[AND]);
        }
        Ok(())
    }

    fn factor(&mut self) -> Parsed {
        self.depth += 1;
        if self.depth > DEPTH {
            return Err(Error::Syntax);
        }
        self.spaces();
        if self.eat("!") {
            self.factor()?;
            self.emit(&[NOT]);
        } else if self.eat("(") {
            self.expr()?;
            self.expect(")")?;
        } else {
            self.term()?;
        }
        self.spaces();
        self.depth -= 1;
        Ok(())
    }

    fn term(&mut self) -> Parsed {
        // An operator's name is an attribute's unless its operand follows.
        // The grammar has a space before the operand; Learn and 2.4.4.17.9
        // also write `Member_of{...}`.
        let after = |p: &Self, n: usize| (n..).map_while(|i| Some((i - n, p.unit(i)?))).find(|&(_, u)| !space(u));
        if let Some((n, token)) = self.sees_word(&MEMBERS)
            && after(self, n).is_some_and(|(_, u)| u == u16::from(b'{'))
        {
            self.skip(n);
            self.spaces();
            self.list(Self::sid)?;
            self.emit(&[token]);
            return Ok(());
        }
        if let Some((n, token)) = self.sees_word(&EXISTS)
            && after(self, n).is_some_and(|(gap, u)| gap != 0 && (simple(u) || u == u16::from(b'@')))
        {
            self.skip(n);
            self.spaces();
            // Only one of the object's or a local one (MS-DTYP 2.4.4.17.7).
            if !matches!(self.attribute()?, LOCAL | RESOURCE) {
                return Err(Error::Syntax);
            }
            self.emit(&[token]);
            return Ok(());
        }
        self.attribute()?;
        self.spaces();
        let (token, lists) = if let Some(token) = self.eat_of(&ORDERS) {
            (token, false)
        } else if let Some(token) = self.eat_of(&EQUALS) {
            (token, true)
        } else if let Some((n, token)) = self.sees_word(&SETS) {
            self.skip(n);
            (token, true)
        } else {
            // The attribute alone.
            return Ok(());
        };
        self.spaces();
        if self.sees("@") {
            self.attribute()?;
        } else if lists && self.sees("{") {
            self.list(Self::value)?;
        } else {
            self.value()?;
        }
        self.emit(&[token]);
        Ok(())
    }

    /// `{a, b}` as a composite.
    fn list(&mut self, item: fn(&mut Self) -> Parsed) -> Parsed {
        self.expect("{")?;
        let at = self.open(COMPOSITE);
        loop {
            self.spaces();
            item(self)?;
            self.spaces();
            if !self.eat(",") {
                break;
            }
        }
        self.expect("}")?;
        self.close(at)
    }

    fn sid(&mut self) -> Parsed {
        self.expect("SID(")?;
        let n = self.find(b')').ok_or(Error::Syntax)?;
        // The longest string of a SID has fewer units.
        let mut text = [0; 192];
        let text = text.get_mut(..n).ok_or(Error::InvalidSid)?;
        (0..n).for_each(|i| text[i] = (self.at)(self.pos + i));
        self.skip(n);
        let (sid, len) = sidstr::parse(text, None).map_err(|_| Error::InvalidSid)?;
        self.expect(")")?;
        let at = self.open(SID);
        self.emit(&sid[..len]);
        self.close(at)
    }

    /// `attr-name`: its prefix is in the token, which is given back, the rest
    /// is the string.
    fn attribute(&mut self) -> Result<u8, Error> {
        let token = self.eat_of(&PREFIXES).unwrap_or(LOCAL);
        let at = self.open(token);
        while let Some(u) = self.unit(0) {
            let mut unit = u;
            if token == LOCAL {
                if !(simple(u) || (u == u16::from(b'@') && self.len != at + 4)) {
                    break;
                }
            } else if u == u16::from(b'%') {
                let number = (1..5).try_fold(0, |v, i| Some(v << 4 | digit(self.unit(i)?, 16)?));
                unit = number.filter(|&v| v != 0).ok_or(Error::Syntax)? as u16;
                self.skip(4);
            } else if !prefixed(u) {
                break;
            }
            self.skip(1);
            self.emit(&unit.to_le_bytes());
        }
        if self.len == at + 4 {
            return Err(Error::Syntax);
        }
        self.close(at).map(|()| token)
    }

    fn value(&mut self) -> Parsed {
        if self.eat("\"") {
            let at = self.open(STRING);
            let n = self.find(b'"').ok_or(Error::Syntax)?;
            for i in self.pos..self.pos + n {
                self.emit(&(self.at)(i).to_le_bytes());
            }
            self.skip(n + 1);
            self.close(at)
        } else if self.sees("#") {
            // Learn: a `#` after the first is a 0, and so is the first when
            // the digits after it are odd in number.
            let n = self.run(|u| u == u16::from(b'#') || digit(u, 16).is_some());
            let at = self.open(OCTETS);
            for i in (n % 2..n).step_by(2) {
                let [high, low] = [i, i + 1].map(|i| digit((self.at)(self.pos + i), 16).unwrap_or(0) as u8);
                self.emit(&[high << 4 | low]);
            }
            self.skip(n);
            self.close(at)
        } else {
            self.integer()
        }
    }

    /// `int-64`, stored with its sign and base for the way back.
    fn integer(&mut self) -> Parsed {
        let sign = self.eat_of(&[("+", 1), ("-", 2)]).unwrap_or(3);
        let octal = self.sees("0") && self.unit(1).is_some_and(|d| digit(d, 10).is_some());
        let (radix, base) = if self.eat("0x") {
            (16, 3)
        } else if octal {
            (8, 1)
        } else {
            (10, 2)
        };
        let n = self.run(|u| digit(u, 16).is_some());
        let size = (self.pos..self.pos + n)
            .try_fold(0u64, |v, i| v.checked_mul(radix.into())?.checked_add(digit((self.at)(i), radix)?.into()));
        self.skip(n);
        let value = size.filter(|_| n != 0).and_then(|v| {
            let v = i128::from(v);
            i64::try_from(if sign == 2 { -v } else { v }).ok()
        });
        self.emit(&[INT64]);
        self.emit(&value.ok_or(Error::Syntax)?.to_le_bytes());
        self.emit(&[sign, base]);
        Ok(())
    }
}

/// The bytes of the condition in `text` through `put(offset, bytes)`, and how
/// many; the zeroes that fill the entry up are not among them. A SID that is
/// none is `InvalidSid`, anything else the grammar lacks `InvalidAcl`.
pub fn parse(text: &[u16], put: &mut dyn FnMut(usize, &[u8])) -> Result<usize, Error> {
    parse_at(&|i| text[i], 0..text.len(), put)
}

/// [`parse`], of the units `text` of a longer string. It starts with a
/// parenthesis: `a == 5` is refused (observed). That the parenthesis need not
/// close at the end is inferred, from \[MS-DTYP\] 2.4.4.17.9's examples.
pub fn parse_at(
    at: &dyn Fn(usize) -> u16,
    text: core::ops::Range<usize>,
    put: &mut dyn FnMut(usize, &[u8]),
) -> Result<usize, Error> {
    let mut p = Parser { at, pos: text.start, end: text.end, put, len: 0, depth: 0 };
    let mut whole = || {
        p.emit(&SIGNATURE);
        p.spaces();
        if !p.sees("(") {
            return Err(Error::Syntax);
        }
        p.expr()?;
        if p.pos == p.end { Ok(p.len) } else { Err(Error::Syntax) }
    };
    whole().map_err(|e| if e == Error::Syntax { Error::InvalidAcl } else { e })
}

/// Where [`format`] keeps [`WORDS`] numbers for each token. Without room for
/// number `i`, `set` gives `None` and the condition is refused.
pub trait Scratch {
    fn get(&self, i: usize) -> u32;
    fn set(&mut self, i: usize, v: u32) -> Option<()>;
}

impl<const N: usize> Scratch for [u32; N] {
    fn get(&self, i: usize) -> u32 {
        self[i]
    }

    fn set(&mut self, i: usize, v: u32) -> Option<()> {
        self.get_mut(i).map(|w| *w = v)
    }
}

/// Of a token: where it is, the first token of the expression it ends, and
/// the operator that expression is an operand of.
pub const WORDS: usize = 3;
const AT: usize = 0;
const START: usize = 1;
const PARENT: usize = 2;

struct Tree<'a> {
    bytes: &'a [u8],
    words: &'a mut dyn Scratch,
}

/// The data of the literal or attribute whose length field is at `b[1]`.
fn data(b: &[u8]) -> Option<&[u8]> {
    let n = u32::from_le_bytes(*b.get(1..)?.first_chunk()?) as usize;
    b.get(5..)?.get(..n)
}

/// The size of the token that starts `b`.
fn token_size(b: &[u8]) -> Option<usize> {
    match *b.first()? {
        1..=INT64 => (b.len() >= 11).then_some(11),
        STRING | OCTETS | COMPOSITE | SID | LOCAL..=DEVICE => Some(5 + data(b)?.len()),
        0x80..=0x93 | AND..=NOT => Some(1),
        _ => None,
    }
}

/// The elements of a composite, each whole; `None` for a malformed one.
fn elements(b: &[u8]) -> Option<impl Iterator<Item = &[u8]>> {
    let all = data(b)?;
    let next = |rest: &mut &'_ [u8]| -> Option<usize> {
        let n = token_size(rest).filter(|_| matches!(rest[0], 1..=INT64 | STRING | OCTETS | SID))?;
        *rest = &rest[n..];
        Some(n)
    };
    let mut rest = all;
    while !rest.is_empty() {
        next(&mut rest)?;
    }
    let mut rest = all;
    Some(core::iter::from_fn(move || {
        let whole = rest;
        next(&mut rest).map(|n| &whole[..n])
    }))
}

impl Tree<'_> {
    fn word(&self, token: usize, which: usize) -> usize {
        self.words.get(token * WORDS + which) as usize
    }

    fn set(&mut self, token: usize, which: usize, v: usize) -> Option<()> {
        self.words.set(token * WORDS + which, v as u32)
    }

    fn token(&self, i: usize) -> &[u8] {
        &self.bytes[self.word(i, AT)..]
    }

    /// Does the expression that token `i` ends have a truth value?
    fn logical(&self, i: usize) -> bool {
        self.token(i)[0] >= 0x80
    }

    /// The operand before token `end`, `back` tokens away, when `is` accepts
    /// the token.
    fn operand(&self, end: usize, back: usize, is: fn(&[u8]) -> bool) -> Option<usize> {
        end.checked_sub(back).filter(|&i| is(self.token(i)))
    }

    /// The operator `op`, token `i`: check and mark its operands, and give
    /// the first token of its expression.
    fn operator(&mut self, i: usize, op: u8) -> Option<usize> {
        let attribute = |b: &[u8]| b[0] >= LOCAL;
        let right = |b: &[u8]| b[0] > LOCAL || matches!(b[0], 1..=INT64 | STRING | OCTETS);
        let list = |b: &[u8]| b[0] == COMPOSITE && elements(b).is_some_and(|mut e| e.next().is_some());
        let sids =
            |b: &[u8]| b[0] == SID || (b[0] == COMPOSITE && elements(b).is_some_and(|mut e| e.all(|b| b[0] == SID)));
        match op {
            0x82..=0x85 => self.operand(i, 1, right).and(self.operand(i, 2, attribute)),
            0x80 | 0x81 | 0x86 | 0x88 | 0x8E | 0x8F => {
                self.operand(i, 1, right).or(self.operand(i, 1, list)).and(self.operand(i, 2, attribute))
            }
            0x87 | 0x8D => self.operand(i, 1, attribute),
            0x89..=0x8C | 0x90..=0x93 => self.operand(i, 1, sids),
            _ => {
                let mut start = i;
                for _ in 0..if op == NOT { 1 } else { 2 } {
                    let operand = start.checked_sub(1).filter(|&o| self.logical(o))?;
                    self.set(operand, PARENT, i)?;
                    start = self.word(operand, START);
                }
                Some(start)
            }
        }
    }

    /// Find the tokens and the expression each ends; the last token.
    fn read(&mut self) -> Option<usize> {
        let (mut at, mut n) = (0, 0);
        while let Some(rest) = self.bytes.get(at..).filter(|rest| rest.iter().any(|&b| b != 0)) {
            let size = token_size(rest)?;
            let first = rest[0];
            self.set(n, AT, at)?;
            let start = if (0x80..LOCAL).contains(&first) { self.operator(n, first)? } else { n };
            self.set(n, START, start)?;
            at += size;
            n += 1;
        }
        let root = n.checked_sub(1)?;
        (self.word(root, START) == 0 && self.logical(root)).then_some(root)
    }
}

type Out<'a> = &'a mut dyn FnMut(u16);

fn write(out: Out, s: &str) {
    s.bytes().for_each(|b| out(b.into()));
}

fn write_number(out: Out, mut v: u64, radix: u32, digits: usize) {
    let mut b = [0u8; 22];
    let mut n = b.len();
    while v != 0 || b.len() - n < digits {
        n -= 1;
        b[n] = b"0123456789abcdef"[(v % u64::from(radix)) as usize];
        v /= u64::from(radix);
    }
    b[n..].iter().for_each(|&d| out(d.into()));
}

fn units(b: &[u8]) -> Option<impl Iterator<Item = u16>> {
    let (pairs, rest) = b.as_chunks::<2>();
    rest.is_empty().then(|| pairs.iter().map(|&c| u16::from_le_bytes(c)))
}

/// An operand: an attribute, a literal or a list.
fn write_operand(out: Out, b: &[u8]) -> Option<()> {
    match b[0] {
        1..=INT64 => {
            let v = i64::from_le_bytes(*b[1..].first_chunk()?);
            write(out, ["+", "-", ""].get(usize::from(b[9]).checked_sub(1)?)?);
            let (prefix, radix) = [("0", 8), ("", 10), ("0x", 16)].get(usize::from(b[10]).checked_sub(1)?)?;
            write(out, prefix);
            write_number(out, v.unsigned_abs(), *radix, 1);
        }
        STRING => {
            write(out, "\"");
            for u in units(data(b)?)? {
                // The text has no way to say a quote or an end.
                if u == u16::from(b'"') || u == 0 {
                    return None;
                }
                out(u);
            }
            write(out, "\"");
        }
        OCTETS => {
            write(out, "#");
            data(b)?.iter().for_each(|&o| write_number(out, o.into(), 16, 2));
        }
        SID => {
            write(out, "SID(");
            let s = data(b)?;
            sddl::put_sid(crate::sid::first(s).filter(|f| f.len() == s.len())?, out).ok()?;
            write(out, ")");
        }
        COMPOSITE => {
            for (i, element) in elements(b)?.enumerate() {
                write(out, if i == 0 { "{" } else { ", " });
                write_operand(out, element)?;
            }
            write(out, "}");
        }
        token => {
            let prefix = PREFIXES.iter().find(|p| p.1 == token).map(|p| p.0);
            write(out, prefix.unwrap_or(""));
            let mut empty = true;
            for (i, u) in units(data(b)?)?.enumerate() {
                empty = false;
                match prefix {
                    Some(_) if prefixed(u) => out(u),
                    Some(_) if u != 0 => {
                        write(out, "%");
                        write_number(out, u.into(), 16, 4);
                    }
                    None if simple(u) || (i != 0 && u == u16::from(b'@')) => out(u),
                    _ => return None,
                }
            }
            if empty {
                return None;
            }
        }
    }
    Some(())
}

impl Tree<'_> {
    /// The term that token `i` ends, which holds no other expression.
    fn write_term(&self, out: Out, i: usize) -> Option<()> {
        let op = self.token(i)[0];
        let name = |table: &[(&'static str, u8)]| table.iter().find(|t| t.1 == op).map(|t| t.0);
        if op >= LOCAL {
            return write_operand(out, self.token(i));
        }
        if let Some(name) = name(&MEMBERS).or(name(&EXISTS)) {
            write(out, name);
            write(out, " ");
            let sids = self.token(i - 1);
            // The grammar only has lists of SIDs.
            if sids[0] == SID {
                write(out, "{");
            }
            write_operand(out, sids)?;
            write(out, if sids[0] == SID { "}" } else { "" });
            return Some(());
        }
        write_operand(out, self.token(i - 2))?;
        for s in [" ", name(&ORDERS).or(name(&EQUALS)).or(name(&SETS))?, " "] {
            write(out, s);
        }
        write_operand(out, self.token(i - 1))
    }

    /// The expression and each operand of `&&`, `||` and `!` in parentheses
    /// (observed).
    fn write(&self, out: Out, root: usize) -> Option<()> {
        let op = |i: usize| self.token(i)[0];
        let mut i = root;
        loop {
            // Down to the leftmost term of the expression that `i` ends.
            loop {
                write(out, "(");
                match op(i) {
                    AND | OR => i = self.word(i - 1, START) - 1,
                    NOT => {
                        write(out, "!");
                        i -= 1;
                    }
                    _ => break,
                }
            }
            self.write_term(out, i)?;
            // Up, until an operator still lacks its right operand.
            loop {
                write(out, ")");
                if i == root {
                    return Some(());
                }
                let parent = self.word(i, PARENT);
                if op(parent) != NOT && i + 1 != parent {
                    write(out, if op(parent) == AND { " && " } else { " || " });
                    i = parent - 1;
                    break;
                }
                i = parent;
            }
        }
    }
}

/// The text of the condition `bytes`, as [`parse`] reads it. `words` has room
/// for [`WORDS`] numbers for each byte. Bytes that are no condition, or one
/// the text has no way to say, are refused; part of the text may be written
/// by then.
pub fn format(bytes: &[u8], words: &mut dyn Scratch, out: &mut dyn FnMut(u16)) -> Result<(), Error> {
    let bytes = bytes.strip_prefix(&SIGNATURE).ok_or(Error::Syntax)?;
    let mut tree = Tree { bytes, words };
    let root = tree.read().ok_or(Error::Syntax)?;
    tree.write(out, root).ok_or(Error::Syntax)
}

/// Room for the operands that wait for their operator in [`truth`]: minwine's
/// own limit. A condition that needs more is not decided.
const WAITING: usize = 256;

#[derive(Clone, Copy)]
enum Item<'a> {
    Operand(&'a [u8]),
    Truth(Option<bool>),
}

/// What the condition `bytes` (its signature first) says of a token that holds
/// the SIDs `holds` accepts, by \[MS-DTYP\] 2.4.4.17.5 to 2.4.4.17.7; `None` is
/// its UNKNOWN, also for bytes that are no condition.
///
/// No token here has claims and no object's attributes are looked up, so a
/// comparison is never decided (observed for `@User.` attributes and for `!` and
/// `||` of one). A local attribute does not exist (observed: `Exists` of one does
/// not grant); whether one of the object's does is not decided (`limit
/// resource-attributes`). The token has no device: no SID is among its device's
/// (inferred).
pub fn truth(bytes: &[u8], holds: &dyn Fn(&[u8]) -> bool) -> Option<bool> {
    let mut rest = bytes.strip_prefix(&SIGNATURE)?;
    let mut items = [Item::Truth(None); WAITING];
    let mut n = 0;
    while rest.iter().any(|&b| b != 0) {
        let (token, after) = rest.split_at(token_size(rest)?);
        rest = after;
        let op = token[0];
        let mut pop = || {
            n = usize::checked_sub(n, 1)?;
            Some(items[n])
        };
        let logical = |item: Item| match item {
            Item::Truth(t) => Some(t),
            // An attribute alone: it has no value.
            Item::Operand(b) => (b[0] >= LOCAL).then_some(None),
        };
        let item = match op {
            AND | OR => {
                let (right, left) = (logical(pop()?)?, logical(pop()?)?);
                let decides = Some(op == OR);
                Item::Truth(if left == decides || right == decides { decides } else { left.and(right) })
            }
            NOT => Item::Truth(logical(pop()?)?.map(|t| !t)),
            0x87 | 0x8D => match pop()? {
                Item::Operand(b) if b[0] == LOCAL => Item::Truth(Some(op == 0x8D)),
                Item::Operand(b) if b[0] > LOCAL => Item::Truth(None),
                _ => return None,
            },
            0x89..=0x8C | 0x90..=0x93 => {
                let Item::Operand(sids) = pop()? else { return None };
                // The four forms and, from 0x90, their opposites.
                let (form, not) = if op >= 0x90 { (op - 0x90, true) } else { (op - 0x89, false) };
                let (device, any) = (form & 1 != 0, form & 2 != 0);
                Item::Truth(member(sids, &|s| !device && holds(s), any).map(|t| t != not))
            }
            0x80..=0x8F => {
                pop()?;
                pop()?;
                Item::Truth(None)
            }
            _ => Item::Operand(token),
        };
        *items.get_mut(n)? = item;
        n += 1;
    }
    match items[0] {
        Item::Truth(t) if n == 1 => t,
        _ => None,
    }
}

/// Is every SID of the operand `sids`, or with `any` one of them, one `holds`
/// accepts?
fn member(sids: &[u8], holds: &dyn Fn(&[u8]) -> bool, any: bool) -> Option<bool> {
    let is = |b: &[u8]| -> Option<bool> { (b[0] == SID).then(|| data(b).is_some_and(|s| holds(s))) };
    if sids[0] == SID {
        return is(sids);
    }
    if sids[0] != COMPOSITE {
        return None;
    }
    let mut all = elements(sids)?.map(is).peekable();
    all.peek()?;
    all.try_fold(!any, |so_far, one| Some(if any { so_far || one? } else { so_far && one? }))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::borrow::ToOwned;
    use std::string::String;
    use std::vec::Vec;

    impl Scratch for Vec<u32> {
        fn get(&self, i: usize) -> u32 {
            self[i]
        }
        fn set(&mut self, i: usize, v: u32) -> Option<()> {
            self.get_mut(i).map(|w| *w = v)
        }
    }

    fn bytes(s: &str) -> Result<Vec<u8>, Error> {
        let text: Vec<u16> = s.encode_utf16().collect();
        let mut b = std::vec![0; 8 * text.len() + 64];
        let n = parse(&text, &mut |at, part| b[at..at + part.len()].copy_from_slice(part))?;
        b.truncate(n);
        Ok(b)
    }

    fn text(b: &[u8]) -> Result<String, Error> {
        let mut units = Vec::new();
        format(b, &mut std::vec![0; WORDS * b.len()], &mut |u| units.push(u))?;
        Ok(String::from_utf16(&units).unwrap())
    }

    fn back(s: &str) -> String {
        let b = bytes(s).unwrap_or_else(|e| panic!("{s}: {e:?}"));
        let t = text(&b).unwrap();
        assert_eq!(bytes(&t).unwrap(), b, "{s} -> {t}");
        t
    }

    fn string(token: u8, s: &str) -> Vec<u8> {
        let mut b = std::vec![token];
        b.extend((2 * s.encode_utf16().count() as u32).to_le_bytes());
        b.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        b
    }

    fn int(v: i64, sign: u8, base: u8) -> Vec<u8> {
        [&[4][..], &v.to_le_bytes(), &[sign, base]].concat()
    }

    /// The dump of \[MS-DTYP\] 2.4.4.17.9's first example, without padding.
    #[test]
    fn the_specifications_dump() {
        let dump = [
            0x61, 0x72, 0x74, 0x78, 0xF8, 0x0A, 0, 0, 0, 0x54, 0, 0x69, 0, 0x74, 0, 0x6C, 0, 0x65, 0, 0x10, 4, 0, 0, 0,
            0x56, 0, 0x50, 0, 0x80,
        ];
        assert_eq!(bytes("(Title==\"VP\")").unwrap(), dump);
        assert_eq!(text(&dump).unwrap(), "(Title == \"VP\")");
        let padded = [&dump[..], &[0; 3]].concat();
        assert_eq!(text(&padded).unwrap(), "(Title == \"VP\")");
        // Three tokens, without room for the third.
        assert_eq!(format(&dump, &mut [0; 2 * WORDS], &mut |_| {}), Err(Error::Syntax));
    }

    /// The postfix order of its second and third examples.
    #[test]
    fn the_specifications_orders() {
        let b =
            bytes("(@User.smartcard==1 || @Device.managed==1) && (@Resource.dept Any_of{\"Sales\",\"HR\"})").unwrap();
        let list = [string(0x10, "Sales"), string(0x10, "HR")].concat();
        let want = [
            b"artx".to_vec(),
            string(0xF9, "smartcard"),
            int(1, 3, 2),
            std::vec![0x80],
            string(0xFB, "managed"),
            int(1, 3, 2),
            std::vec![0x80, 0xA1],
            string(0xFA, "dept"),
            std::vec![0x50, list.len() as u8, 0, 0, 0],
            list,
            std::vec![0x88, 0xA0],
        ];
        assert_eq!(b, want.concat());
        let s = "(@User.clearanceLevel>=@Resource.requiredClearance) || (Member_of{SID(BA)})";
        assert_eq!(back(s), "((@USER.clearanceLevel >= @RESOURCE.requiredClearance) || (Member_of {SID(BA)}))");
    }

    #[test]
    fn precedence_is_kept_and_every_operand_has_parentheses() {
        for (s, want) in [
            ("(a||b&&c)", "((a) || ((b) && (c)))"),
            ("((a||b)&&c)", "(((a) || (b)) && (c))"),
            ("(a&&(b||c))", "((a) && ((b) || (c)))"),
            ("(a||b)||c", "(((a) || (b)) || (c))"),
            ("(a||(b||c))", "((a) || ((b) || (c)))"),
            ("(a && ( b && c ) && d)", "(((a) && ((b) && (c))) && (d))"),
            ("(!(a&&b)||c)", "((!((a) && (b))) || (c))"),
            ("(! !a==1)", "(!(!(a == 1)))"),
        ] {
            assert_eq!(back(s), want);
        }
    }

    /// Native run 51923981536, section `lists`: the condition given, and the
    /// text a descriptor string has it back in.
    #[test]
    fn conditions_come_back_as_windows_writes_them() {
        for (s, want) in [
            ("(Member_of {SID(WD)})", "(Member_of {SID(WD)})"),
            ("(@User.a == 5)", "(@USER.a == 5)"),
            ("(@User.a == \"x\")", "(@USER.a == \"x\")"),
            ("(a == 5 && b != 6)", "((a == 5) && (b != 6))"),
            ("(a Contains {1, 2})", "(a Contains {1, 2})"),
            ("(Exists a)", "(Exists a)"),
            ("(!(Exists a))", "(!(Exists a))"),
            ("(a == #1234)", "(a == #1234)"),
            ("(a == 0x1F)", "(a == 0x1f)"),
            ("(a == 017)", "(a == 017)"),
            ("(a == -5)", "(a == -5)"),
            ("(a > 5 || !b)", "((a > 5) || (!(b)))"),
        ] {
            assert_eq!(back(s), want);
        }
        for s in ["(a", "", "a == 5", "(5 == a)", "(@Bad.a == 5)", "(%0061 == 1)", "(Exists @User.minwine)"] {
            assert_eq!(bytes(s), Err(Error::InvalidAcl), "{s}");
        }
        // A digit starts the name of a local attribute.
        assert_eq!(back("(1 == 1)"), "(1 == 1)");
    }

    /// The same run, section `conditions`: which conditions let an entry that
    /// allows grant, for a token that holds Everyone and no claim.
    #[test]
    fn what_a_condition_says() {
        let everyone = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        let says = |s: &str| truth(&bytes(s).unwrap(), &|sid| sid == everyone);
        for (s, want) in [
            ("(1 == 1)", None),
            ("(Member_of {SID(WD)})", Some(true)),
            ("(Member_of {SID(PS)})", Some(false)),
            ("(!(Member_of {SID(PS)}))", Some(true)),
            ("(Member_of_Any {SID(PS), SID(WD)})", Some(true)),
            ("(@User.minwine == 5)", None),
            ("(!(@User.minwine == 5))", None),
            ("(Exists minwine)", Some(false)),
            ("(@User.minwine == 5 || Member_of {SID(WD)})", Some(true)),
            // From here on by MS-DTYP's tables.
            ("(@User.minwine == 5 && Member_of {SID(WD)})", None),
            ("(@User.minwine == 5 && Member_of {SID(PS)})", Some(false)),
            ("(Member_of {SID(PS)} || a)", None),
            ("(Member_of {SID(WD), SID(PS)})", Some(false)),
            ("(Not_Member_of {SID(WD), SID(PS)})", Some(true)),
            ("(Not_Member_of_Any {SID(WD), SID(PS)})", Some(false)),
            ("(Device_Member_of {SID(WD)})", Some(false)),
            ("(Not_Device_Member_of_Any {SID(WD)})", Some(true)),
            ("(Not_Exists a)", Some(true)),
            ("(Exists @Resource.a)", None),
        ] {
            assert_eq!(says(s), want, "{s}");
        }
        let good = bytes("(Member_of {SID(WD)})").unwrap();
        assert_eq!(truth(&[&good[..], &[0; 3]].concat(), &|_| true), Some(true), "the filled up entry");
        for bad in [&good[1..], &good[..good.len() - 1], &[&good[..], &[0xA0]].concat(), &[], b"artx", b"artx\xFF"] {
            assert_eq!(truth(bad, &|_| true), None, "{bad:X?}");
        }
        // More operands wait than there is room for.
        let deep = [&b"artx"[..], &string(0xF8, "a").repeat(WAITING + 1), &[0xA1; WAITING]].concat();
        assert_eq!(truth(&deep, &|_| true), None);
    }

    #[test]
    fn every_operator_and_value() {
        for (_, token) in ORDERS.iter().chain(&EQUALS).chain(&SETS).chain(&MEMBERS).chain(&EXISTS) {
            assert!(token_size(&[*token]) == Some(1));
        }
        for (name, token) in ORDERS.iter().chain(&EQUALS).chain(&SETS) {
            let t = back(&std::format!("(x {} @resource.y)", name.to_uppercase()));
            assert_eq!(t, std::format!("(x {name} @RESOURCE.y)"));
            assert_eq!(bytes(&t).unwrap().last(), Some(token));
        }
        for (name, _) in MEMBERS {
            assert_eq!(
                back(&std::format!("({name} {{SID(S-1-5-32-546),SID(WD)}})")),
                std::format!("({name} {{SID(BG), SID(WD)}})")
            );
        }
        for (name, _) in EXISTS {
            assert_eq!(back(&std::format!("({name} @resource.k)")), std::format!("({name} @RESOURCE.k)"));
        }
        for v in
            ["7", "+7", "-7", "0", "017", "-0x1f", "0x7fffffffffffffff", "-9223372036854775808", "\"\"", "#", "#00ff"]
        {
            assert_eq!(back(&std::format!("(n=={v})")), std::format!("(n == {v})"));
        }
        assert_eq!(back("(n==#1#2)"), "(n == #0102)", "Learn's reading of # and of an odd run");
        assert_eq!(back("(n=={1 , \"b\",#0A})"), "(n == {1, \"b\", #0a})");
        assert_eq!(back("(@User.a%0028b%00e9-$ < 3)"), "(@USER.a%0028b\u{e9}-$ < 3)");
        assert_eq!(back("(Exists || Member_of == 1)"), "((Exists) || (Member_of == 1))", "names, without operands");
    }

    #[test]
    fn what_the_grammar_lacks_is_refused() {
        let deep = "(".repeat(DEPTH as usize + 1) + "a";
        for s in [
            "",
            " ",
            "()",
            "Exists @Device.a",
            "a &&",
            "|| a",
            "a b",
            "(a",
            "a) b",
            "a = 1",
            "1 ==",
            "a == ",
            "a == b",
            "a < {1}",
            "a == {}",
            "a == {1",
            "a == {1,}",
            "a == \"x",
            "a == 08",
            "a == 0x",
            "a == 1f",
            "a == 9223372036854775808",
            "a == SID(BA)",
            "Member_of {1}",
            "Exists @User.",
            "@User.%0000",
            "@User.%12",
            "@Other.x",
            "@a",
            "a & b",
            deep.as_str(),
        ] {
            assert_eq!(bytes(s), Err(Error::InvalidAcl), "{s}");
            assert_eq!(bytes(&std::format!("({s})")), Err(Error::InvalidAcl), "({s})");
        }
        assert_eq!(bytes("(Member_of {SID(ZZ)})"), Err(Error::InvalidSid));
    }

    #[test]
    fn bytes_that_are_no_condition_are_refused() {
        let good = bytes("(Member_of {SID(BA)} && @User.a == {1, 2} || !b)").unwrap();
        assert!(text(&good).is_ok());
        // Only what ends after `Member_of` and after `&&` is whole itself.
        let whole: Vec<String> = (0..good.len()).filter_map(|n| text(&good[..n]).ok()).collect();
        assert_eq!(whole, ["(Member_of {SID(BA)})", "((Member_of {SID(BA)}) && (@USER.a == {1, 2}))"]);
        let of = |parts: &[&[u8]]| text(&[b"artx", parts.concat().as_slice()].concat());
        let (a, one) = (string(0xF8, "a"), int(1, 3, 2));
        assert!(of(&[&a, &one, &[0x80]]).is_ok());
        assert!(of(&[&a, &[0x51, 0, 0, 0, 0], &[0x89]]).is_err(), "no SID, and a left over");
        for bad in [
            &[&one[..]][..],
            &[&a, &a],
            &[&a, &one, &[0xA0]],
            &[&one, &a, &[0x80]],
            &[&a, &a, &[0x80]],
            &[&a, &int(1, 0, 2), &[0x80]],
            &[&a, &int(1, 3, 4), &[0x80]],
            &[&string(0xF8, "")],
            &[&string(0xF8, "a b")],
            &[&[0xF8, 3, 0, 0, 0, 1, 2, 3]],
            &[&a, &[0xFF]],
            &[&a, &[0x94]],
            &[&a, &string(0x10, "\""), &[0x80]],
            &[&a, &[0x50, 0, 0, 0, 0], &[0x80]],
            &[&a, &[0x50, 1, 0, 0, 0, 0x80], &[0x80]],
            &[&a, &[0x50, 0xFF, 0xFF, 0xFF, 0xFF], &[0x80]],
        ] {
            assert_eq!(of(bad), Err(Error::Syntax), "{bad:X?}");
        }
        assert_eq!(text(b"arty"), Err(Error::Syntax));
    }

    /// A chain as long as an entry holds does not recurse. Its text nests
    /// deeper than [`DEPTH`], so it is not read again.
    #[test]
    fn a_long_chain_is_read_and_written() {
        let s = "(".to_owned() + &"a && ".repeat(8000) + "a)";
        assert_eq!(text(&bytes(&s).unwrap()).unwrap().len(), "(a)".len() + 8000 * "( && (a))".len());
    }
}
