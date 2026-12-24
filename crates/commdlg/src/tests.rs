extern crate std;

use std::string::String;
use std::vec;
use std::vec::Vec;

use crate::{Buf, browse, color, filter, font, name, result};

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn s(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

fn resolve(dir: &str, typed: &str) -> Option<String> {
    let mut out = Buf::<4096>::new();
    name::resolve(&w(dir), &w(typed), &mut out).then(|| s(out.units()))
}

#[test]
fn filters_pairs_and_extensions() {
    let block = w("Text files\0*.txt;*.log\0All files\0*.*\0\0");
    let f = filter::Filters::new(&block);
    assert_eq!(f.count(), 2);
    let (d, p) = f.get(0).unwrap();
    assert_eq!((s(d), s(p)), ("Text files".into(), "*.txt;*.log".into()));
    assert_eq!(filter::Filters::block_len(&block), Some(block.len()));
    assert_eq!(filter::extension_of(&w("*.txt;*.log")).map(s), Some("txt".into()));
    assert_eq!(filter::extension_of(&w(" *.fb2.zip ")).map(s), Some("fb2.zip".into()));
    assert_eq!(filter::extension_of(&w("*.*")), None);
    assert_eq!(filter::extension_of(&w("a*.txt")), None);
    assert!(filter::matches(&w("Read.Me"), &w("*.txt;read.me")));
    assert!(filter::matches(&w("noext"), &w("*.*")));
    assert!(!filter::matches(&w("a.pdf"), &w("*.txt")));
    // A block without its final empty string ends where the units do.
    let cut = w("Only\0*.x");
    assert_eq!(filter::Filters::new(&cut).count(), 1);
    assert_eq!(filter::Filters::block_len(&cut), None);
    // An empty first description is an empty list.
    assert_eq!(filter::Filters::new(&w("\0*.x\0\0")).count(), 0);
}

#[test]
fn file_titles() {
    let t = |p: &str| name::file_title(&w(p)).map(s);
    assert_eq!(t(r"C:\games\save.dat").as_deref(), Some("save.dat"));
    assert_eq!(t("dir/sub/readme").as_deref(), Some("readme"));
    assert_eq!(t("C:file.txt").as_deref(), Some("file.txt"));
    assert_eq!(t("plain.ini").as_deref(), Some("plain.ini"));
    assert_eq!(t(r"C:\games\"), None);
    assert_eq!(t(""), None);
    assert_eq!(t(r"C:\a\b*.txt"), None);
    assert_eq!(t(r"C:\a\b|c"), None);
}

#[test]
fn names_resolve_against_the_folder() {
    assert_eq!(resolve(r"C:\work", "a.txt").as_deref(), Some(r"C:\work\a.txt"));
    assert_eq!(resolve(r"C:\work\", "a.txt").as_deref(), Some(r"C:\work\a.txt"));
    assert_eq!(resolve(r"C:\", "a.txt").as_deref(), Some(r"C:\a.txt"));
    assert_eq!(resolve(r"C:\work", "sub/b.txt").as_deref(), Some(r"C:\work\sub\b.txt"));
    assert_eq!(resolve(r"C:\work\x", "..\\..\\c.txt").as_deref(), Some(r"C:\c.txt"));
    assert_eq!(resolve(r"C:\work", "..\\..\\..").as_deref(), Some(r"C:\"));
    assert_eq!(resolve(r"C:\work", r".\.\d.txt").as_deref(), Some(r"C:\work\d.txt"));
    assert_eq!(resolve(r"C:\work", r"\root.txt").as_deref(), Some(r"C:\root.txt"));
    assert_eq!(resolve(r"C:\work", r"D:\x\\y").as_deref(), Some(r"D:\x\y"));
    assert_eq!(resolve(r"C:\work", r"D:rel").as_deref(), Some(r"D:\rel"));
    assert_eq!(resolve(r"C:\work", "  spaced.txt  ").as_deref(), Some(r"C:\work\spaced.txt"));
    assert_eq!(resolve(r"C:\work", r"\\srv\share\f.txt").as_deref(), Some(r"\\srv\share\f.txt"));
    assert_eq!(resolve(r"\\srv\share\dir", "f.txt").as_deref(), Some(r"\\srv\share\dir\f.txt"));
    assert_eq!(resolve("relative", "f.txt"), None);
}

#[test]
fn quoted_names_wildcards_and_invalid_characters() {
    let typed = w(r#""a.txt" "b c.txt"  "" "d""#);
    let names: Vec<String> = name::split_names(&typed).map(s).collect();
    assert_eq!(names, ["a.txt", "b c.txt", "d"]);
    let one = w("  plain.txt ");
    assert_eq!(name::split_names(&one).map(s).collect::<Vec<_>>(), ["plain.txt"]);
    assert_eq!(name::split_names(&w("   ")).count(), 0);
    assert!(name::has_wildcard(&w("*.c")));
    assert!(!name::has_wildcard(&w("a.c")));
    assert!(name::has_invalid(&w("a|b")));
    assert!(name::has_invalid(&w("ab:c")));
    assert!(!name::has_invalid(&w(r"C:\a b\c.txt")));
}

#[test]
fn extensions_and_the_default_extension() {
    assert!(name::wants_extension(&w("report")));
    assert!(!name::wants_extension(&w("report.txt")));
    assert!(!name::wants_extension(&w("report.")));
    assert!(name::wants_extension(&w(".profile")));
    assert!(name::wants_extension(&w(r"dir.d\report")));
    let mut out = Buf::<64>::new();
    assert!(name::with_extension(&w("report"), &w(".txt"), &mut out));
    assert_eq!(s(out.units()), "report.txt");
    assert_eq!(name::extension(&w(r"C:\a.b\c")), None);
    assert_eq!(name::extension(&w(r"C:\a\c.tar.gz")).map(s), Some("gz".into()));
    assert_eq!(s(name::parent(&w(r"C:\a\c.txt"))), r"C:\a");
    assert_eq!(s(name::parent(&w(r"C:\c.txt"))), r"C:\");
    assert_eq!(s(name::file_name(&w(r"C:\a\c.txt"))), "c.txt");
}

#[test]
fn result_offsets() {
    // doc: nFileOffset is the name's index; nFileExtension the index after
    // the dot, the NUL's index for a trailing dot, 0 for none.
    assert_eq!(result::offsets(&w(r"C:\dir\file.txt")), (7, 12));
    assert_eq!(result::offsets(&w(r"C:\dir\file.")), (7, 12));
    assert_eq!(result::offsets(&w(r"C:\dir\file")), (7, 0));
    assert_eq!(result::offsets(&w(r"C:\d.x\file")), (7, 0));
    let names = [w("a.txt"), w("bb.txt")];
    assert_eq!(result::multi_len(&w(r"C:\dir"), names.iter().map(|n| &n[..])), 7 + 6 + 7 + 1);
    assert_eq!(result::multi_offset(&w(r"C:\dir")), 7);
    assert_eq!(result::too_small(10, 10), None);
    assert_eq!(result::too_small(11, 10), Some(11));
    assert_eq!(result::too_small(70_000, 10), Some(u16::MAX));
}

#[test]
fn colour_spectrum_round_trips() {
    let (sw, sh) = (200, 180);
    for hue in [0u16, 40, 120, 239] {
        for sat in [0u16, 60, 240] {
            let (x, y) = color::spectrum_point(hue, sat, sw, sh);
            let (h2, s2) = color::spectrum_at(x, y, sw, sh);
            assert!(h2.abs_diff(hue) <= 1 && s2.abs_diff(sat) <= 1, "{hue} {sat} -> {x} {y} -> {h2} {s2}");
        }
    }
    assert_eq!(color::spectrum_at(-5, -5, sw, sh), (0, 240));
    assert_eq!(color::spectrum_at(999, 999, sw, sh), (239, 0));
    assert_eq!(color::luminance_at(0, 100), 240);
    assert_eq!(color::luminance_at(99, 100), 0);
    assert_eq!(color::luminance_row(240, 100), 0);
    assert_eq!(color::luminance_row(0, 100), 99);
    assert_eq!(color::BASIC.len(), 48);
    assert_eq!(color::BASIC[8], color::rgb(0xFF, 0, 0));
    assert_eq!(color::spectrum_color(0, 240), color::rgb(0xFF, 0, 0));
    assert_eq!(color::parse_value(&w("300"), 255), Some(255));
    assert_eq!(color::parse_value(&w("42x"), 255), Some(42));
    assert_eq!(color::parse_value(&w("x"), 255), None);
}

#[test]
fn font_sizes_and_heights() {
    assert_eq!(font::sizes(false, 0, 0).count(), 16);
    assert_eq!(font::sizes(true, 10, 14).collect::<Vec<_>>(), [10, 11, 12, 14]);
    assert_eq!(font::height_of(100, 96), -13);
    assert_eq!(font::height_of(120, 96), -16);
    assert_eq!(font::tenths_of(-16, 96), 120);
    assert_eq!(font::tenths_of(-13, 96), 98);
    assert_eq!(font::mul_div(7, 3, 2), 11);
    assert_eq!(font::mul_div(-7, 3, 2), -11);
    assert_eq!(font::mul_div(1, 1, 0), -1);
    assert!(!font::listed(&w("@MS Gothic"), true));
    assert!(font::listed(&w("@MS Gothic"), false));
    assert_eq!(font::style_of(700, true), 3);
    assert_eq!(font::style_of(400, false), 0);
}

#[test]
fn the_folder_trees_paths_and_names() {
    let below = |root: &str, path: &str| {
        browse::below(&w(root), &w(path)).map(|i| i.map(String::from_utf16_lossy).collect::<Vec<_>>())
    };
    assert_eq!(below("C:\\", "c:\\Program Files\\App"), Some(vec!["Program Files".into(), "App".into()]));
    assert_eq!(below("C:\\Program Files", "C:\\program files\\App\\"), Some(vec!["App".into()]));
    assert_eq!(below("C:\\", "C:\\"), Some(vec![]));
    assert_eq!(below("C:\\", "C:"), Some(vec![]));
    assert_eq!(below("C:\\Prog", "C:\\Program"), None);
    assert_eq!(below("C:\\", "D:\\"), None);
    assert_eq!(below("C:\\Program Files", "C:\\"), None);
    let new = |n| {
        let mut b = Buf::<32>::new();
        browse::new_folder(n, &mut b);
        String::from_utf16_lossy(b.units())
    };
    assert_eq!([new(1), new(2), new(10)], ["New folder", "New folder (2)", "New folder (10)"]);
    assert!(browse::same(&w("aZ1"), &w("Az1")) && !browse::same(&w("a"), &w("ab")));
}
