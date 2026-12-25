//! `cargo xtask unicode-tables [--check]` (D1116): the normalization and IDNA
//! tables of `crates/rtl`, `src/unicode_data.rs`.
//!
//! The decompositions, compositions and combining classes come from the
//! `unicode-normalization` crate, which needs an allocator and so cannot be in
//! a guest DLL (D976); nameprep's tables come from RFC 3454, whose text and
//! hash are in `xtask/deps.toml`.
//!
//! The scripts of `src/script_data.rs` (D1279) come from the `unicode-script`
//! crate.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use unicode_normalization::char::{
    canonical_combining_class, compose, decompose_canonical, decompose_compatible, is_public_assigned,
};
use unicode_script::{Script, UnicodeScript};

use crate::deps;
use crate::texts;
use crate::util::Result;

const OUTPUT: &str = "crates/rtl/src/unicode_data.rs";
const SCRIPTS: &str = "crates/rtl/src/script_data.rs";

/// The Hangul syllables, which `normalize.rs` computes.
const HANGUL: std::ops::RangeInclusive<u32> = 0xAC00..=0xD7A3;

/// The tables nameprep prohibits (RFC 3491 section 5).
const PROHIBITED: [&str; 9] = ["C.1.2", "C.2.2", "C.3", "C.4", "C.5", "C.6", "C.7", "C.8", "C.9"];

/// The Unicode version of the crate's data.
pub fn version() -> String {
    let (major, minor, update) = unicode_normalization::UNICODE_VERSION;
    format!("{major}.{minor}.{update}")
}

/// Sequences of code points, each stored once.
#[derive(Default)]
struct Pool {
    units: Vec<u32>,
    seen: BTreeMap<Vec<u32>, usize>,
}

impl Pool {
    fn add(&mut self, s: &[u32]) -> usize {
        if let Some(&at) = self.seen.get(s) {
            return at;
        }
        let at = self.units.len();
        self.units.extend(s);
        self.seen.insert(s.to_vec(), at);
        at
    }
}

type Range = (u32, u32);

/// `(first, last, class)` of each run of characters with one combining class.
fn classes() -> Vec<(u32, u32, u8)> {
    let mut out: Vec<(u32, u32, u8)> = Vec::new();
    for c in (0..=0x10FFFF).filter_map(char::from_u32) {
        let class = canonical_combining_class(c);
        match out.last_mut() {
            _ if class == 0 => {}
            Some((_, last, k)) if *last + 1 == c as u32 && *k == class => *last = c as u32,
            _ => out.push((c as u32, c as u32, class)),
        }
    }
    out
}

/// The full decomposition of every character that has one: the canonical one,
/// and the compatible one where it is another.
fn decompositions() -> [BTreeMap<u32, Vec<u32>>; 2] {
    let mut out = [BTreeMap::new(), BTreeMap::new()];
    for c in (0..=0x10FFFF).filter_map(char::from_u32).filter(|&c| !HANGUL.contains(&(c as u32))) {
        let (mut canonical, mut compatible) = (Vec::new(), Vec::new());
        decompose_canonical(c, |d| canonical.push(d as u32));
        decompose_compatible(c, |d| compatible.push(d as u32));
        if compatible != canonical {
            out[1].insert(c as u32, compatible);
        }
        if canonical != [c as u32] {
            out[0].insert(c as u32, canonical);
        }
    }
    out
}

/// `(first, second, composite)` for every pair that composes. The second is
/// always a character of a decomposition; the first is one too, or a
/// composite.
fn compositions(canonical: &BTreeMap<u32, Vec<u32>>) -> Vec<(u32, u32, u32)> {
    let seconds: BTreeSet<u32> = canonical.values().flatten().copied().collect();
    let firsts: BTreeSet<u32> = seconds.iter().chain(canonical.keys()).copied().collect();
    let char = |c: u32| char::from_u32(c).expect("from a char");
    let mut out = Vec::new();
    for &a in &firsts {
        for &b in &seconds {
            // A Hangul pair is computed.
            if let Some(c) = compose(char(a), char(b)).filter(|&c| !HANGUL.contains(&(c as u32))) {
                out.push((a, b, c as u32));
            }
        }
    }
    out
}

/// The lines of RFC 3454's table `name`: the range, and the field after it.
fn table<'a>(rfc: &'a str, name: &str) -> Result<Vec<(Range, &'a str)>> {
    let after = rfc
        .split_once(&format!("----- Start Table {name} -----"))
        .and_then(|(_, t)| t.split_once(&format!("----- End Table {name} -----")))
        .ok_or_else(|| format!("RFC 3454 has no table {name}"))?
        .0;
    let mut out = Vec::new();
    // What is not indented is a page's footer or header.
    for line in after.lines().filter(|l| l.starts_with("   ") && !l.trim().is_empty()) {
        let mut fields = line.trim().split(';').map(str::trim);
        let range = fields.next().unwrap_or("");
        let (first, last) = range.split_once('-').unwrap_or((range, range));
        let hex = |s: &str| u32::from_str_radix(s, 16).map_err(|e| format!("table {name}, {line:?}: {e}"));
        out.push(((hex(first)?, hex(last)?), fields.next().unwrap_or("")));
    }
    if out.is_empty() {
        return Err(format!("RFC 3454's table {name} is empty"));
    }
    Ok(out)
}

/// The ranges of the tables `names`, sorted and joined.
fn ranges(rfc: &str, names: &[&str]) -> Result<Vec<Range>> {
    let mut all = Vec::new();
    for name in names {
        all.extend(table(rfc, name)?.into_iter().map(|(r, _)| r));
    }
    all.sort_unstable();
    let mut out: Vec<Range> = Vec::new();
    for (first, last) in all {
        match out.last_mut() {
            Some((_, end)) if first <= *end + 1 => *end = last.max(*end),
            _ => out.push((first, last)),
        }
    }
    Ok(out)
}

/// The characters of the ranges `unassigned` that the crate's Unicode version
/// has assigned since (D1159).
fn assigned_since(unassigned: &[Range]) -> Vec<Range> {
    let mut out: Vec<Range> = Vec::new();
    for c in unassigned.iter().flat_map(|&(first, last)| first..=last) {
        if !char::from_u32(c).is_some_and(is_public_assigned) {
            continue;
        }
        match out.last_mut() {
            Some((_, end)) if *end + 1 == c => *end = c,
            _ => out.push((c, c)),
        }
    }
    out
}

/// Nameprep's mappings: table B.1 to nothing, table B.2 to the folded text.
fn mappings(rfc: &str) -> Result<BTreeMap<u32, Vec<u32>>> {
    let mut out = BTreeMap::new();
    for name in ["B.1", "B.2"] {
        for ((c, last), to) in table(rfc, name)? {
            let to: std::result::Result<Vec<u32>, _> =
                to.split_whitespace().map(|h| u32::from_str_radix(h, 16)).collect();
            let to = to.map_err(|e| format!("table {name}, U+{c:04X}: {e}"))?;
            if c != last || to.is_empty() != (name == "B.1") || out.insert(c, to).is_some() {
                return Err(format!("table {name}, U+{c:04X}: not one mapping"));
            }
        }
    }
    Ok(out)
}

/// `pub static NAME: &[ty] = &[items];`, wrapped at 120 columns.
fn list(s: &mut String, doc: &str, name: &str, ty: &str, items: impl Iterator<Item = String>) {
    let _ = writeln!(s, "\n/// {doc}\npub static {name}: &[{ty}] = &[");
    let mut line = String::from("   ");
    for item in items {
        if line.len() + item.len() + 2 > 120 {
            s.push_str(&line);
            s.push('\n');
            line = String::from("   ");
        }
        let _ = write!(line, " {item},");
    }
    let _ = writeln!(s, "{line}\n];");
}

fn render(rfc: &str) -> Result<String> {
    let mut s = format!(
        "\
// Generated by `cargo xtask unicode-tables` (D1116). Do not edit.
//
// COMBINING_CLASS, CANONICAL, COMPATIBLE, COMPOSITION and ASSIGNED_SINCE are from the
// Unicode Character Database {}, taken from the unicode-normalization crate;
// Copyright (c) Unicode, Inc., under the Unicode License v3. MAPPING,
// UNASSIGNED, PROHIBITED, RAND_AL and L are tables A.1, B.1, B.2, C.1.2, C.2.2,
// C.3 to C.9, D.1 and D.2 of RFC 3454, Copyright (C) The Internet Society
// (2002), All Rights Reserved. POOL holds the texts of both. The notices are in
// docs/third-party/unicode-text/.
",
        version()
    );
    let mut pool = Pool::default();
    let [canonical, compatible] = decompositions();
    let compositions = compositions(&canonical);
    let mappings = mappings(rfc)?;
    let mut entries = |m: &BTreeMap<u32, Vec<u32>>| -> Vec<String> {
        m.iter().map(|(c, to)| format!("({c:#x}, {}, {})", pool.add(to), to.len())).collect()
    };
    let mapped = [&canonical, &compatible, &mappings].map(&mut entries);
    if pool.units.len() > usize::from(u16::MAX) {
        return Err("the pool needs offsets of more than 16 bits".into());
    }
    let hex = |r: Vec<Range>| r.into_iter().map(|(a, b)| format!("({a:#x}, {b:#x})"));
    let classes = classes().into_iter().map(|(a, b, k)| format!("({a:#x}, {b:#x}, {k})"));
    list(&mut s, "`(first, last, combining class)`.", "COMBINING_CLASS", "(u32, u32, u8)", classes);
    let of = "`(character, offset in POOL, length)`";
    let docs = [
        ("CANONICAL", format!("{of} of the full canonical decompositions.")),
        ("COMPATIBLE", format!("{of} of the compatible decompositions that are not the canonical ones.")),
        ("MAPPING", format!("{of} of nameprep's mappings (tables B.1 and B.2).")),
    ];
    for ((name, doc), items) in docs.iter().zip(mapped) {
        list(&mut s, doc, name, "(u32, u16, u8)", items.into_iter());
    }
    let compositions = compositions.into_iter().map(|(a, b, c)| format!("({a:#x}, {b:#x}, {c:#x})"));
    list(&mut s, "`(first, second, composite)`.", "COMPOSITION", "(u32, u32, u32)", compositions);
    let unassigned = ranges(rfc, &["A.1"])?;
    let since = assigned_since(&unassigned);
    list(&mut s, "Table A.1.", "UNASSIGNED", "(u32, u32)", hex(unassigned));
    list(&mut s, "What of table A.1 is assigned now.", "ASSIGNED_SINCE", "(u32, u32)", hex(since));
    list(&mut s, "What nameprep prohibits.", "PROHIBITED", "(u32, u32)", hex(ranges(rfc, &PROHIBITED)?));
    list(&mut s, "Table D.1.", "RAND_AL", "(u32, u32)", hex(ranges(rfc, &["D.1"])?));
    list(&mut s, "Table D.2.", "L", "(u32, u32)", hex(ranges(rfc, &["D.2"])?));
    list(&mut s, "The texts.", "POOL", "u32", pool.units.iter().map(|c| format!("{c:#x}")));
    Ok(s)
}

/// The scripts: their ISO 15924 codes, sorted, and `first << 8 | index` of
/// each run of characters with one script. A surrogate has none.
fn render_scripts() -> String {
    let unknown = Script::Unknown.short_name();
    let mut runs: Vec<(u32, &str)> = Vec::new();
    for c in 0..=0x10FFFF {
        let script = char::from_u32(c).map_or(unknown, |c| c.script().short_name());
        if runs.last().is_none_or(|r| r.1 != script) {
            runs.push((c, script));
        }
    }
    let names: Vec<&str> = runs.iter().map(|r| r.1).collect::<BTreeSet<_>>().into_iter().collect();
    let (major, minor, update) = unicode_script::UNICODE_VERSION;
    let mut s = format!(
        "\
// Generated by `cargo xtask unicode-tables` (D1279). Do not edit.
//
// The Script property of the Unicode Character Database {major}.{minor}.{update}, taken from
// the unicode-script crate; Copyright (c) Unicode, Inc., under the Unicode
// License v3, whose notice is in docs/third-party/unicode-text/.
"
    );
    let codes = names.iter().map(|n| format!("*b\"{n}\""));
    list(&mut s, "The ISO 15924 codes, in alphabetical order.", "NAMES", "[u8; 4]", codes);
    let index = |n: &str| names.iter().position(|x| *x == n).expect("from the runs");
    let runs = runs.iter().map(|&(c, n)| format!("{:#x}", c << 8 | index(n) as u32));
    list(&mut s, "`first character << 8 | index in NAMES` of each run.", "RUNS", "u32", runs);
    s
}

pub fn run(root: &Path, check: bool) -> Result<()> {
    texts::emit(root, SCRIPTS, &render_scripts(), check, "unicode-tables")?;
    let deps = deps::load(root)?;
    let files = texts::fetch(root, &deps.unicode_text)?;
    let [(_, rfc)] = files.as_slice() else { return Err("deps.toml's unicode-text is one file, RFC 3454".into()) };
    texts::emit(root, OUTPUT, &render(rfc)?, check, "unicode-tables")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_of_the_rfc_is_read_across_a_page_break() {
        let rfc = "x\n   ----- Start Table B.1 -----\n   00AD; ; Map to nothing\n\n\nHoffman   [Page 1]\n\x0c\nRFC 3454  \
                   2002\n\n   034F; ; Map to nothing\n   ----- End Table B.1 -----\n   ----- Start Table B.2 -----\n   \
                   0041; 0061; Case map\n   00DF; 0073 0073; Case map\n   ----- End Table B.2 -----\n   ----- Start \
                   Table C.9 -----\n   E0001; LANGUAGE TAG\n   E0002-E007F; [TAGS]\n   ----- End Table C.9 -----\n";
        let m = mappings(rfc).unwrap();
        assert_eq!(m.len(), 4);
        assert_eq!((m[&0x34F].len(), &m[&0xDF][..]), (0, &[0x73, 0x73][..]));
        assert_eq!(ranges(rfc, &["C.9"]).unwrap(), [(0xE0001, 0xE007F)]);
        assert!(table(rfc, "D.1").is_err());
        // U+0221 is Unicode 4.0's, U+0378 is not assigned.
        assert_eq!(assigned_since(&[(0x221, 0x221), (0x378, 0x379)]), [(0x221, 0x221)]);
    }
}
