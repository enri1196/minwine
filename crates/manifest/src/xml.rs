//! A namespace-aware walk over `xmlparser`'s tokens, with Windows' limits
//! (D313): every element start, text run and end reaches a [`Handler`]
//! with its resolved namespace. DTDs, undefined entities, mismatched or
//! missing end tags, a second root and unbound prefixes are refused.

use crate::Error;
use xmlparser::{ElementEnd, Token, Tokenizer};

/// The deepest element nesting Windows accepts, the root included (run r3:
/// 1,636 elements inside `<assembly>` passed, 1,637 failed).
pub const MAX_DEPTH: usize = 1637;
/// Attributes on one element (a bound of this parser, not a measured
/// Windows limit).
pub const MAX_ATTRS: usize = 128;
/// Namespace bindings in scope at once (likewise).
pub const MAX_BINDINGS: usize = 256;

pub const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// One attribute: its resolved namespace ("" for none), local name and raw
/// value (entities still escaped; [`units`] decodes them).
#[derive(Clone, Copy, Debug, Default)]
pub struct Attr<'a> {
    pub ns: &'a str,
    pub local: &'a str,
    pub value: &'a str,
}

/// The attributes of the element being started.
#[derive(Debug)]
pub struct Attrs<'a> {
    list: [Attr<'a>; MAX_ATTRS],
    n: usize,
}

impl<'a> Attrs<'a> {
    pub fn iter(&self) -> impl Iterator<Item = &Attr<'a>> {
        self.list[..self.n].iter()
    }

    /// The raw value of the unqualified attribute `local`.
    pub fn get(&self, local: &str) -> Option<&'a str> {
        self.iter().find(|a| a.ns.is_empty() && a.local == local).map(|a| a.value)
    }
}

/// Receives the document's elements and text.
pub trait Handler<'a> {
    /// An element starts at `depth` (the root is 1).
    fn start(&mut self, depth: usize, ns: &'a str, local: &'a str, attrs: &Attrs<'a>) -> Result<(), Error>;
    /// Character data inside the element at `depth`, raw (entities escaped,
    /// already checked); CDATA arrives with `cdata` set.
    fn text(&mut self, depth: usize, text: &'a str, cdata: bool) -> Result<(), Error>;
    /// The element at `depth` ends.
    fn end(&mut self, depth: usize) -> Result<(), Error>;
}

#[derive(Clone, Copy, Default)]
struct Open {
    /// Byte offset and lengths of the element's prefix and local name.
    start: u32,
    prefix: u16,
    local: u16,
    /// Bindings in scope before it.
    mark: u16,
}

/// Check that every `&...;` in `s` is a predefined entity or a character
/// reference to a valid character.
pub fn check_refs(s: &str) -> Result<(), Error> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'&' {
            let rest = &s[i + 1..];
            let end = rest.find(';').ok_or(Error::Malformed)?;
            reference(&rest[..end])?;
            i += end + 2;
        } else {
            i += 1;
        }
    }
    Ok(())
}

fn reference(name: &str) -> Result<char, Error> {
    Ok(match name {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "apos" => '\'',
        "quot" => '"',
        _ => {
            let v = if let Some(h) = name.strip_prefix("#x") {
                u32::from_str_radix(h, 16).map_err(|_| Error::Malformed)?
            } else if let Some(d) = name.strip_prefix('#') {
                d.parse::<u32>().map_err(|_| Error::Malformed)?
            } else {
                return Err(Error::Entity);
            };
            char::from_u32(v).filter(|&c| c != '\0').ok_or(Error::Malformed)?
        }
    })
}

/// The characters of a checked raw value, entities decoded.
pub fn chars(s: &str) -> impl Iterator<Item = char> + '_ {
    let mut rest = s;
    core::iter::from_fn(move || {
        let mut it = rest.chars();
        let c = it.next()?;
        if c == '&'
            && let Some(end) = rest.find(';')
        {
            let r = reference(&rest[1..end]).unwrap_or('\u{FFFD}');
            rest = &rest[end + 1..];
            return Some(r);
        }
        rest = it.as_str();
        Some(c)
    })
}

/// The UTF-16 units of a checked raw value, entities decoded.
pub fn units(s: &str) -> impl Iterator<Item = u16> + '_ {
    chars(s).flat_map(|c| {
        let mut b = [0u16; 2];
        let n = c.encode_utf16(&mut b).len();
        let [x, y] = b;
        [Some(x), if n == 2 { Some(y) } else { None }].into_iter().flatten()
    })
}

/// Does the raw value `s` decode to exactly `want` (ASCII case folded when
/// `fold`)?
pub fn value_is(s: &str, want: &str, fold: bool) -> bool {
    let mut a = chars(s);
    let mut b = want.chars();
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x == y || (fold && x.eq_ignore_ascii_case(&y)) => {}
            _ => return false,
        }
    }
}

/// Walk `doc`, reporting to `h`.
pub fn walk<'a>(doc: &'a str, h: &mut impl Handler<'a>) -> Result<(), Error> {
    let mut stack = [Open::default(); MAX_DEPTH];
    let mut depth = 0usize;
    let mut bindings: [(&'a str, &'a str); MAX_BINDINGS] = [("", ""); MAX_BINDINGS];
    let mut nb = 0usize;
    let mut attrs = Attrs { list: [Attr::default(); MAX_ATTRS], n: 0 };
    // Raw (prefix, local) of attributes until the start tag closes.
    let mut raw: [(&'a str, &'a str, &'a str); MAX_ATTRS] = [("", "", ""); MAX_ATTRS];
    let mut pending: Option<(&'a str, &'a str, usize)> = None;
    let mut root_done = false;

    let lookup = |bindings: &[(&'a str, &'a str)], prefix: &str| -> Option<&'a str> {
        if prefix == "xml" {
            return Some(XML_NS);
        }
        match bindings.iter().rev().find(|(p, _)| *p == prefix) {
            Some((_, u)) => Some(*u),
            // No default namespace in scope: no namespace.
            None if prefix.is_empty() => Some(""),
            None => None,
        }
    };

    for tok in Tokenizer::from(doc) {
        let tok = tok.map_err(|_| Error::Malformed)?;
        match tok {
            Token::Declaration { .. } | Token::ProcessingInstruction { .. } | Token::Comment { .. } => {}
            Token::DtdStart { .. }
            | Token::EmptyDtd { .. }
            | Token::EntityDeclaration { .. }
            | Token::DtdEnd { .. } => {
                return Err(Error::Dtd);
            }
            Token::ElementStart { prefix, local, span } => {
                if depth == 0 && root_done {
                    return Err(Error::Malformed);
                }
                if depth + 1 > MAX_DEPTH {
                    return Err(Error::TooDeep);
                }
                pending = Some((prefix.as_str(), local.as_str(), span.start()));
                attrs.n = 0;
            }
            Token::Attribute { prefix, local, value, .. } => {
                if attrs.n == MAX_ATTRS {
                    return Err(Error::TooMany);
                }
                check_refs(value.as_str())?;
                raw[attrs.n] = (prefix.as_str(), local.as_str(), value.as_str());
                attrs.n += 1;
            }
            Token::ElementEnd { end, .. } => match end {
                ElementEnd::Open | ElementEnd::Empty => {
                    let (prefix, local, start) = pending.take().ok_or(Error::Malformed)?;
                    let mark = nb;
                    for &(p, l, v) in &raw[..attrs.n] {
                        let bind = if p.is_empty() && l == "xmlns" {
                            Some("")
                        } else if p == "xmlns" {
                            Some(l)
                        } else {
                            None
                        };
                        if let Some(bp) = bind {
                            if nb == MAX_BINDINGS {
                                return Err(Error::TooMany);
                            }
                            bindings[nb] = (bp, v);
                            nb += 1;
                        }
                    }
                    let ns = lookup(&bindings[..nb], prefix).ok_or(Error::Malformed)?;
                    for (i, &(p, l, v)) in raw[..attrs.n].iter().enumerate() {
                        // Unprefixed attributes are in no namespace; bindings
                        // themselves are reported as namespace "xmlns".
                        let ans = if p == "xmlns" || (p.is_empty() && l == "xmlns") {
                            "xmlns"
                        } else if p.is_empty() {
                            ""
                        } else {
                            lookup(&bindings[..nb], p).ok_or(Error::Malformed)?
                        };
                        attrs.list[i] = Attr { ns: ans, local: l, value: v };
                    }
                    stack[depth] = Open {
                        start: start as u32,
                        prefix: prefix.len() as u16,
                        local: local.len() as u16,
                        mark: mark as u16,
                    };
                    depth += 1;
                    h.start(depth, ns, local, &attrs)?;
                    if matches!(end, ElementEnd::Empty) {
                        h.end(depth)?;
                        depth -= 1;
                        nb = mark;
                        if depth == 0 {
                            root_done = true;
                        }
                    }
                }
                ElementEnd::Close(prefix, local) => {
                    if depth == 0 {
                        return Err(Error::Malformed);
                    }
                    let o = stack[depth - 1];
                    // `<` then the name: prefix, ':' when there is one, local.
                    let name_at = o.start as usize + 1;
                    let (p, l) = if o.prefix == 0 {
                        ("", &doc[name_at..name_at + o.local as usize])
                    } else {
                        let p = &doc[name_at..name_at + o.prefix as usize];
                        let ls = name_at + o.prefix as usize + 1;
                        (p, &doc[ls..ls + o.local as usize])
                    };
                    if p != prefix.as_str() || l != local.as_str() {
                        return Err(Error::Malformed);
                    }
                    h.end(depth)?;
                    depth -= 1;
                    nb = o.mark as usize;
                    if depth == 0 {
                        root_done = true;
                    }
                }
            },
            Token::Text { text } => {
                let t = text.as_str();
                if depth == 0 {
                    if !t.trim().is_empty() {
                        return Err(Error::Malformed);
                    }
                    continue;
                }
                check_refs(t)?;
                h.text(depth, t, false)?;
            }
            Token::Cdata { text, .. } => {
                if depth == 0 {
                    return Err(Error::Malformed);
                }
                h.text(depth, text.as_str(), true)?;
            }
        }
    }
    if depth != 0 || !root_done || pending.is_some() {
        return Err(Error::Malformed);
    }
    Ok(())
}
