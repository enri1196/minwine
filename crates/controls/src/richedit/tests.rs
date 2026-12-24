extern crate std;
use std::string::String;
use std::vec::Vec;

use super::*;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// The document's text, bytes shown as `<cp:hex>` outside ASCII.
fn text(rtf: &[u8]) -> Option<String> {
    let mut s = String::new();
    let mut units = Vec::new();
    rtf_text(rtf, &mut |p| match p {
        Piece::Unit(u) => units.push(u),
        Piece::Byte(b, _) if b < 0x80 => units.push(u16::from(b)),
        Piece::Byte(b, cp) => units.extend(w(&std::format!("<{cp}:{b:02x}>"))),
    })
    .then(|| s.push_str(&String::from_utf16_lossy(&units)))?;
    Some(s)
}

#[test]
fn a_document_gives_its_text() {
    let doc = br"{\rtf1\ansi\ansicpg1250\deff0{\fonttbl{\f0\fswiss Arial;}{\f1\froman\fcharset204{\*\panose 02}Times;}}
{\colortbl;\red0\green0\blue255;}{\stylesheet{\s0 Normal;}}{\info{\title Hidden}{\author X}}
{\*\generator Riched20 10.0;}\viewkind4\uc1\pard\b\f0\fs20 GNU \b0 GENERAL\par
Version\~3\tab x\line \'e1 \f1\'e1{\f0\'e1}\f9\'e1\par}ignored";
    assert_eq!(text(doc).unwrap(), "GNU GENERAL\r\nVersion\u{A0}3\tx\r\n<1250:e1> <1251:e1><1250:e1><1250:e1>\r\n");
}

#[test]
fn unicode_and_its_stand_ins() {
    assert_eq!(
        text(br"{\rtf1 \u8364?\u-10179?\u-8704? \uc0\u233 e\uc2\u233\'e9ab\u233{x}}").unwrap(),
        "€😀 ée\u{E9}b\u{E9}x"
    );
    assert_eq!(text(br"{\rtf1\ldblquote a\rdblquote\endash\emdash\bullet\lquote\rquote}").unwrap(), "“a”–—•‘’");
    // A group's `\uc` ends with it.
    assert_eq!(text(br"{\rtf1{\uc0\u65 b}\u65 bc}").unwrap(), "AbAc");
}

#[test]
fn what_is_not_text_is_passed_over() {
    assert_eq!(text(br"{\rtf1 a{\pict\wmetafile8 0102}b{\header h}c{\v d}{\*\unknown{e}f}g}").unwrap(), "abcg");
    assert_eq!(text(b"{\\rtf1 a{\\pict\\bin4 }}}}}b\\bin2 {{c}").unwrap(), "abc");
    assert_eq!(
        text(br#"{\rtf1{\field{\*\fldinst{HYPERLINK "http://x"}}{\fldrslt{link}}}{\pntext\'B7\tab}}"#).unwrap(),
        "link<1252:b7>\t"
    );
    assert_eq!(text(br"{\rtf1{\object\objemb{\*\objdata 00}{\result{r}}}s}").unwrap(), "rs");
    assert_eq!(text(br"{\rtf1{\fonttbl{\f2\fcharset2 Symbol;}}\f2\'b7\'20\'e0}").unwrap(), "\u{2022} \u{F0E0}");
    assert_eq!(text(br"{\rtf1 a\cell b\cell\row\{\\\}\-\_}").unwrap(), "a\tb\t\r\n{\\}\u{2011}");
}

#[test]
fn a_broken_document_ends_with_what_it_has() {
    for (doc, want) in [
        (&b"{\\rtf1 a{b"[..], "ab"),
        (b"{\\rtf1 a\\", "a"),
        (b"{\\rtf1 a\\'e", "ae"),
        (b"{\\rtf1 a\\bin99999999999 bcd", "a"),
        (b"{\\rtf1 a\\bin-3 b", "ab"),
        (b"{\\rtf1 a\\u", "a\0"),
        (b"{\\rtf", ""),
    ] {
        assert_eq!(text(doc).unwrap(), want);
    }
    assert_eq!(text(b"plain {\\rtf1 a}"), None);
    let mut deep = b"{\\rtf1 ".to_vec();
    deep.extend(b"{".repeat(300));
    deep.push(b'x');
    deep.extend(b"}".repeat(300));
    deep.extend(b"y}z");
    assert_eq!(text(&deep).unwrap(), "xy");
}

#[test]
fn positions_count_a_paragraph_end_once() {
    let t = w("ab\r\ncd\r\n\r\ne\nf");
    let pairs = [(0, 0), (2, 2), (3, 4), (5, 6), (6, 8), (7, 10), (8, 11), (9, 12), (10, 13)];
    for (rich, edit) in pairs {
        assert_eq!((to_edit(&t, rich), to_rich(&t, edit)), (edit, rich));
    }
    // Inside a paragraph end, and past the text.
    assert_eq!((to_rich(&t, 3), to_rich(&t, 99), to_edit(&t, 99)), (3, 10, 13));
    assert_eq!(String::from_utf16_lossy(&units(&t).collect::<Vec<_>>()), "ab\rcd\r\re\nf");
}

#[test]
fn every_line_end_makes_a_paragraph() {
    let mut out = Vec::new();
    paragraphs(w("a\rb\nc\r\nd\n\re\r\r\0f").into_iter(), &mut |u| out.push(u));
    assert_eq!(out, w("a\r\nb\r\nc\r\nd\r\n\r\ne\r\n\r\n"));
}

#[test]
fn find_goes_both_ways() {
    let t = w("one\r\nOne done\r\none");
    let mut same = |a: u16, b: u16| (a | 0x20) == (b | 0x20);
    let mut f = |what: &str, flags, range| find(&t, &w(what), flags, range, &mut same);
    assert_eq!(f("one", FR_DOWN, (0, usize::MAX)), Some((0, 3)));
    assert_eq!(f("one", FR_DOWN, (1, usize::MAX)), Some((4, 7)));
    assert_eq!(f("one", FR_DOWN | FR_MATCHCASE, (1, usize::MAX)), Some((9, 12)));
    assert_eq!(f("one", FR_DOWN | FR_MATCHCASE | FR_WHOLEWORD, (1, usize::MAX)), Some((13, 16)));
    assert_eq!(f("one", 0, (usize::MAX, 0)), Some((13, 16)));
    assert_eq!(f("one", 0, (12, 0)), Some((9, 12)));
    assert_eq!(f("one", FR_DOWN, (0, 2)), None);
    assert_eq!(f("", FR_DOWN, (0, 2)), None);
}

#[test]
fn written_rtf_reads_back() {
    let t = "a{b}\\c\td\r\n€😀é\r\n";
    let mut rtf = Vec::new();
    write_rtf(&w(t), &w("MS Shell Dlg"), &mut |b| rtf.extend_from_slice(b));
    assert_eq!(text(&rtf).unwrap(), t);
    assert!(rtf.windows(8).any(|s| s == b"\\u8364?a" || s == b"\\u8364?\\"), "{}", String::from_utf8_lossy(&rtf));
}
