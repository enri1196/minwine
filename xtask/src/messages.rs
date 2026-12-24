//! `cargo xtask message-table [--check]` (D1115): the system message texts of
//! `FORMAT_MESSAGE_FROM_SYSTEM`, `crates/win32-messages/src/table.rs`, from
//! Microsoft's "System Error Codes" and "COM Error Codes" pages.
//!
//! The pages, their commit and their hashes are in `xtask/deps.toml`; nothing
//! else is a source, not even for one odd entry. The command takes each
//! entry's code and description, removes the markup and joins the lines. It
//! corrects no wording. A code the pages do not give clearly is left out, and
//! the generated file's header counts those.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use crate::deps;
use crate::texts;
use crate::util::Result;

const OUTPUT: &str = "crates/win32-messages/src/table.rs";

/// Why an entry of the pages gives no message.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Skip {
    /// A range of codes that points to another page.
    Range,
    /// A value that is no 32-bit number.
    Value(String),
    /// Two constants with one value and different texts.
    Conflict(u32),
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Table {
    messages: BTreeMap<u32, String>,
    skipped: Vec<Skip>,
}

/// The texts between the block tags, table bars and blank lines of `md`, with
/// inline markup removed: entities and escapes decoded, links and automatic
/// links replaced by their text, white space joined.
fn blocks(md: &str) -> Result<Vec<String>> {
    let c: Vec<char> = md.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let find = |from: usize, what: char| (from..c.len()).find(|&i| c[i] == what);
    let mut out = vec![String::new()];
    let mut link = false;
    let mut i = 0;
    while i < c.len() {
        let mut text = |s: &str| out.last_mut().expect("never empty").push_str(s);
        match c[i] {
            '\\' if at(i + 1).is_ascii_punctuation() => {
                text(at(i + 1).encode_utf8(&mut [0; 4]));
                i += 2;
                continue;
            }
            '<' => {
                let end = find(i, '>').ok_or("a tag without its end")?;
                let tag: String = c[i + 1..end].iter().collect();
                match tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or("") {
                    "br" => text(" "),
                    "dl" | "dt" | "dd" => out.push(String::new()),
                    _ if tag.starts_with("https://") => text(&tag),
                    _ => return Err(format!("an unknown tag <{tag}>")),
                }
                i = end + 1;
                continue;
            }
            '&' => {
                let end = find(i, ';').filter(|e| e - i < 8);
                let name: String = end.map(|e| c[i + 1..e].iter().collect()).unwrap_or_default();
                let decoded = match name.as_str() {
                    "lt" => "<",
                    "gt" => ">",
                    "amp" => "&",
                    _ => "",
                };
                if let (Some(end), false) = (end, decoded.is_empty()) {
                    text(decoded);
                    i = end + 1;
                    continue;
                }
                text("&");
            }
            '*' if at(i + 1) == '*' => i += 1,
            '[' => link = true,
            ']' if link && at(i + 1) == '(' => {
                i = find(i, ')').ok_or("a link without its end")?;
                link = false;
            }
            '|' => out.push(String::new()),
            '\n' if (i + 1..c.len()).find(|&j| !matches!(c[j], ' ' | '\u{a0}')).is_some_and(|j| c[j] == '\n') => {
                out.push(String::new());
            }
            other => text(other.encode_utf8(&mut [0; 4])),
        }
        i += 1;
    }
    Ok(out.iter().map(|b| b.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|b| !b.is_empty()).collect())
}

/// A code as the pages write it: `5 (0x5)`, whose two numbers must agree, or
/// `0x80004005`.
fn code(block: &str) -> Result<std::result::Result<u32, Skip>> {
    let hex = |s: &str| s.strip_prefix("0x").filter(|h| !h.is_empty()).map(|h| u32::from_str_radix(h, 16));
    if let Some(v) = hex(block) {
        return Ok(v.map_err(|_| Skip::Value(block.to_string())));
    }
    let (decimal, rest) = block.split_once(" (").ok_or_else(|| format!("no code in {block:?}"))?;
    if decimal.contains(" - ") {
        return Ok(Err(Skip::Range));
    }
    let decimal: u32 = decimal.parse().map_err(|_| format!("no code in {block:?}"))?;
    match rest.strip_suffix(')').and_then(hex) {
        Some(Ok(h)) if h == decimal => Ok(Ok(h)),
        _ => Err(format!("the two numbers of {block:?} differ")),
    }
}

/// The start of an entry: anchors, then the constant's name in bold.
const ANCHOR: &str = "<span id=\"";
const ANCHOR_END: &str = "\"></span>";

/// An entry's name, which is in bold (and in a table row inside its first
/// tags), and what follows it.
fn constant(entry: &str) -> Option<(&str, &str)> {
    let (tags, entry) = entry.split_once("**")?;
    if !tags.chars().all(|c| "<dlt> ".contains(c)) {
        return None;
    }
    let line = &entry[..entry.find(['\n', '<'])?];
    let end = line.rfind("**")?;
    Some((&entry[..end], &entry[end + 2..]))
}

/// Add the entries of one page.
fn page(md: &str, table: &mut Table) -> Result<()> {
    let mut rest = md;
    let mut found = 0;
    while let Some(start) = rest.find(ANCHOR) {
        rest = &rest[start..];
        while let Some(r) = rest.strip_prefix(ANCHOR) {
            rest = r.split_once(ANCHOR_END).ok_or("an anchor without its end")?.1;
        }
        let entry = &rest[..rest.find(ANCHOR).unwrap_or(rest.len())];
        // The last entry ends where the page's next section starts.
        let entry = entry.split("\n## ").next().unwrap_or(entry);
        rest = &rest[entry.len()..];
        let (name, body) =
            constant(entry).ok_or_else(|| format!("no constant in {:?}", entry.get(..60).unwrap_or(entry)))?;
        let fail = |e: String| format!("{name}: {e}");
        let body = blocks(body).map_err(fail)?;
        let (value, text) = body.split_first().ok_or_else(|| fail("no value".into()))?;
        found += 1;
        let id = match code(value).map_err(fail)? {
            Ok(id) => id,
            Err(skip) => {
                table.skipped.push(skip);
                continue;
            }
        };
        let text = text.join(" ");
        if text.is_empty() || !text.bytes().all(|b| (0x20..0x7F).contains(&b)) {
            return Err(fail(format!("an empty or non-ASCII text {text:?}")));
        }
        match table.messages.get(&id) {
            Some(old) if *old != text => {
                table.messages.remove(&id);
                table.skipped.push(Skip::Conflict(id));
            }
            Some(_) => {}
            None if table.skipped.contains(&Skip::Conflict(id)) => {}
            None => {
                table.messages.insert(id, text);
            }
        }
    }
    if found == 0 { Err("the page has no entry".into()) } else { Ok(()) }
}

fn render(table: &Table, base: &str, pages: usize) -> String {
    let count = |f: fn(&Skip) -> bool| table.skipped.iter().filter(|s| f(s)).count();
    let mut s = String::new();
    let _ = writeln!(
        s,
        "\
// Generated by `cargo xtask message-table` (D1115). Do not edit.
//
// The texts in this file are from Microsoft's documentation, \"System Error
// Codes\" and \"COM Error Codes\", by Microsoft and contributors:
//   {base}
// They are licensed under the Creative Commons Attribution 4.0 International
// licence (CC BY 4.0), https://creativecommons.org/licenses/by/4.0/legalcode,
// which disclaims all warranties. They were CHANGED: extracted from {pages}
// Markdown pages, markup removed, lines joined, converted to this table.
// Microsoft does not endorse or sponsor minwine. This file stays under CC BY
// 4.0; minwine's own licence does not cover it. The full notice and the licence
// are in docs/third-party/win32-messages/.
//
// {n} messages. Left out: {ranges} ranges of codes that name another page,
// {values} values that are no 32-bit number, {conflicts} codes with two texts.

pub static MESSAGES: &[(u32, &str)] = &[",
        n = table.messages.len(),
        ranges = count(|s| matches!(s, Skip::Range)),
        values = count(|s| matches!(s, Skip::Value(_))),
        conflicts = count(|s| matches!(s, Skip::Conflict(_))),
    );
    for (id, text) in &table.messages {
        let _ = writeln!(s, "    ({id:#010x}, {text:?}),");
    }
    s.push_str("];\n");
    s
}

pub fn run(root: &Path, check: bool) -> Result<()> {
    let deps = deps::load(root)?;
    let source = &deps.win32_messages;
    let pages = texts::fetch(root, source)?;
    let mut table = Table::default();
    for (name, md) in &pages {
        page(md, &mut table).map_err(|e| format!("{name}: {e}"))?;
    }
    texts::emit(root, OUTPUT, &render(&table, &source.base, pages.len()), check, "message-table")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Written for the test in the two shapes the pages have.
    const LIST: &str = "# Codes\n\nText with a [link](x.md).\n\n\
        <span id=\"A\"></span><span id=\"a\"></span>**ERROR\\_A**\n   \n\n7 (0x7)\n \n\n\n\nFirst \\[%1\\]\nline.\n\n\n   \n\n\
        <span id=\"R\"></span>**ERROR\\_R\\_\\***\n\n20 - 30 (0x14)\n\n\nSee [there](x.md).\n\n\
        <span id=\"B\"></span>**ERROR\\_B**\n\n8 (0x8)\n\n\nCall [**This**](/x) &lt;now&gt; & \\\\\\\\ <https://a.example/>.\n\n\
        ## Requirements\n\n| Not | this |\n";
    const ROWS: &str = "| Constant | Text |\n|:--|:--|\n\
        | <span id=\"C\"></span><dl> <dt>**C\\_E**</dt> <dt>0x80000001</dt> </dl> | One<br/> |\n";

    #[test]
    fn both_page_shapes_give_plain_texts_and_unclear_codes_are_left_out() {
        let mut t = Table::default();
        page(LIST, &mut t).unwrap();
        let got: Vec<(u32, &str)> = t.messages.iter().map(|(k, v)| (*k, v.as_str())).collect();
        assert_eq!(got, [(7, "First [%1] line."), (8, r"Call This <now> & \\ https://a.example/.")]);
        assert_eq!(t.skipped, [Skip::Range]);

        // The rows' name is inside the list tag.
        let mut t = Table::default();
        page(ROWS, &mut t).unwrap();
        assert_eq!(t.messages[&0x8000_0001], "One");
        // The same value again: the same text is no conflict, another one is,
        // for good.
        page(ROWS, &mut t).unwrap();
        assert!(t.skipped.is_empty());
        page(&ROWS.replace("One", "Two"), &mut t).unwrap();
        page(ROWS, &mut t).unwrap();
        assert!(t.messages.is_empty());
        assert_eq!(t.skipped, [Skip::Conflict(0x8000_0001)]);
        page(&ROWS.replace("0x80000001", "0x800000010"), &mut t).unwrap();
        assert_eq!(t.skipped[1], Skip::Value("0x800000010".into()));
    }

    #[test]
    fn a_page_that_does_not_parse_is_refused() {
        let bad = |md: &str| page(md, &mut Table::default()).unwrap_err();
        assert!(bad("no entries").contains("no entry"));
        assert!(bad("<span id=\"A\"></span>**A**\n\n7 (0x8)\n\nText.\n").contains("differ"));
        assert!(bad("<span id=\"A\"></span>**A**\n\n7 (0x7)\n\n\n").contains("empty"));
        assert!(bad("<span id=\"A\"></span>**A**\n\n7 (0x7)\n\n<img>\n").contains("unknown tag"));
        assert!(bad("<span id=\"A\"></span>**A**\n\n7 (0x7)\n\ncaf\u{e9}\n").contains("non-ASCII"));
    }
}
