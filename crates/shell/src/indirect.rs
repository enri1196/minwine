//! The indirect string form `@file,-id[;comment]` (D327): the interface
//! Task 41's `SHLoadIndirectString` resolution starts from. This module
//! only splits the text; finding the file (environment expansion, the
//! module search) and loading the language's string resource are Task 41's.
//!
//! The form, as Microsoft documents it for `SHLoadIndirectString`: `@`,
//! a file path (environment variables allowed), `,`, a resource ID (a
//! string resource is negative: `-12689`), then an optional `;` and text
//! that is not part of the reference (a version such as `;v2`). Package
//! resources (`@{Package?ms-resource://...}`) are told apart and not
//! split. The resource ID is the text after the *last* comma, so a path
//! may hold commas.

use crate::text::Text;

/// What an indirect string names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indirect {
    /// Not an indirect string: it is its own value.
    Literal,
    /// A string (or other) resource of a file: the path is units
    /// `file.0..file.1` of the text, `id` the resource ID as written
    /// (negative for a string resource), `rest` the units after `;` if any.
    Resource { file: (usize, usize), id: i32, rest: Option<usize> },
    /// A package resource (`@{...}`): Task 41's, not split here.
    Package,
    /// Starts with `@` but is neither form.
    Malformed,
}

/// Split an indirect string.
pub fn parse(t: &(impl Text + ?Sized)) -> Indirect {
    if t.at(0) != b'@' as u16 {
        return Indirect::Literal;
    }
    if t.at(1) == b'{' as u16 {
        return Indirect::Package;
    }
    let n = t.len();
    // The reference ends at the first `;` after the last comma.
    let Some(comma) = (1..n).rev().find(|&i| t.at(i) == b',' as u16) else { return Indirect::Malformed };
    let mut end = n;
    let mut rest = None;
    if let Some(s) = (comma + 1..n).find(|&i| t.at(i) == b';' as u16) {
        end = s;
        rest = Some(s + 1);
    }
    if comma == 1 {
        return Indirect::Malformed;
    }
    let mut i = comma + 1;
    let negative = t.at(i) == b'-' as u16;
    if negative {
        i += 1;
    }
    if i == end {
        return Indirect::Malformed;
    }
    let mut v: i64 = 0;
    while i < end {
        let c = t.at(i);
        if !(b'0' as u16..=b'9' as u16).contains(&c) {
            return Indirect::Malformed;
        }
        v = v * 10 + (c - b'0' as u16) as i64;
        if v > i32::MAX as i64 + 1 {
            return Indirect::Malformed;
        }
        i += 1;
    }
    let id = if negative { -v } else { v };
    let Ok(id) = i32::try_from(id) else { return Indirect::Malformed };
    Indirect::Resource { file: (1, comma), id, rest }
}
