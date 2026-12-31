//! Unit tests of the pure rules; the native evidence replay is
//! `tests/evidence.rs`.

extern crate std;

use std::vec::Vec;

use crate::indirect::{self, Indirect};
use crate::known::{self, Category, Csidl, Fixed, Guid};

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[test]
fn indirect_strings_split_at_the_last_comma() {
    let s = w("@%SystemRoot%\\system32\\shell32.dll,-12689");
    assert_eq!(indirect::parse(&s[..]), Indirect::Resource { file: (1, 34), id: -12689, rest: None });
    let s = w("@C:\\a,b\\x.dll,-5;v2");
    assert_eq!(indirect::parse(&s[..]), Indirect::Resource { file: (1, 13), id: -5, rest: Some(17) });
    let s = w("@x.dll,7");
    assert_eq!(indirect::parse(&s[..]), Indirect::Resource { file: (1, 6), id: 7, rest: None });
    for bad in ["@x.dll", "@,-1", "@x.dll,", "@x.dll,-", "@x.dll,1a", "@x.dll,-99999999999"] {
        assert_eq!(indirect::parse(&w(bad)[..]), Indirect::Malformed, "{bad}");
    }
    assert_eq!(indirect::parse(&w("plain")[..]), Indirect::Literal);
    assert_eq!(indirect::parse(&w("@{Pkg?ms-resource://x}")[..]), Indirect::Package);
    assert_eq!(indirect::parse(&w("")[..]), Indirect::Literal);
}

#[test]
fn the_table_is_consistent() {
    let f = known::folders();
    assert!(f.len() > 120);
    for (i, x) in f.iter().enumerate() {
        assert_eq!(known::by_id(&x.id), Some(i), "{} is unique", x.symbol);
        if x.parent != known::NONE {
            assert!((x.parent as usize) < f.len());
        }
        if x.category == Category::Fixed {
            assert_ne!(x.fixed, Fixed::None, "{} has a rule", x.symbol);
        }
        if !x.usf.is_empty() {
            assert!(matches!(x.category, Category::PerUser | Category::Common), "{}", x.symbol);
        }
    }
    // Downloads is redirected by its GUID, Music by its legacy name.
    let d = known::folder(known::by_symbol("Downloads").unwrap());
    assert_eq!(d.usf, "{374DE290-123F-4565-9164-39C4925E467B}");
    assert_eq!(known::folder(known::by_symbol("Music").unwrap()).usf, "My Music");
    assert_eq!(known::by_csidl(0x1a), Csidl::Folder(known::by_symbol("RoamingAppData").unwrap()));
    assert_eq!(known::by_csidl(0x11), Csidl::Virtual);
    assert_eq!(known::by_csidl(0x3d), Csidl::Virtual);
    assert_eq!(known::by_csidl(0x0c), Csidl::Invalid);
    assert_eq!(known::by_csidl(0x40), Csidl::Invalid);
}

#[test]
fn guid_text_is_uppercase_with_braces() {
    let g = known::folder(known::by_symbol("Downloads").unwrap()).id;
    let mut s = Vec::new();
    known::guid_text(&g, |c| s.push(c));
    assert_eq!(std::string::String::from_utf16(&s).unwrap(), "{374DE290-123F-4565-9164-39C4925E467B}");
    let b = [0x90, 0xE2, 0x4D, 0x37, 0x3F, 0x12, 0x65, 0x45, 0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B];
    assert_eq!(Guid::from_bytes(b), g);
}

#[test]
fn unexpanding_uses_the_profile_then_the_system_drive() {
    let mut out = Vec::new();
    let prof = w("C:\\Users\\u");
    known::unexpand(&w("C:\\Users\\u\\x"), &prof, &w("C:"), |c| out.push(c));
    assert_eq!(out, w("%USERPROFILE%\\x"));
    out.clear();
    known::unexpand(&w("c:\\other"), &prof, &w("C:"), |c| out.push(c));
    assert_eq!(out, w("%SystemDrive%\\other"));
    out.clear();
    known::unexpand(&w("C:\\Users\\uu"), &prof, &w("D:"), |c| out.push(c));
    assert_eq!(out, w("C:\\Users\\uu"), "only at a component boundary");
}

#[test]
fn flags_and_new_profile_layout() {
    assert!(known::flags_ok(0x1 | 0x10 | 0x80 | known::kf::CREATE));
    assert!(!known::flags_ok(known::kf::ALIAS_ONLY));
    assert!(!known::flags_ok(0x4000_0000));
    assert!(!known::flags_ok(known::kf::NOT_PARENT_RELATIVE));
    assert!(known::flags_ok(known::kf::NOT_PARENT_RELATIVE | known::kf::DEFAULT_PATH));
    assert!(known::set_flags_ok(known::kf::DONT_UNEXPAND) && !known::set_flags_ok(known::kf::CREATE));
    // Every folder a new prefix creates has a base.
    for i in known::new_profile_folders() {
        let mut parts = Vec::new();
        let base = known::default_rel(i, |r| parts.push(r));
        assert_ne!(base, Fixed::None, "{}", known::folder(i).symbol);
    }
    let mut parts = Vec::new();
    let base = known::default_rel(known::by_symbol("SendTo").unwrap(), |r| parts.push(r));
    assert_eq!((base, parts), (Fixed::Profile, std::vec!["AppData\\Roaming", "Microsoft\\Windows\\SendTo"]));
}

/// A NUL-terminated buffer for the in-place helpers.
struct Buf(Vec<u16>);

impl crate::text::Text for Buf {
    fn at(&self, i: usize) -> u16 {
        self.0.get(i).copied().unwrap_or(0)
    }
}

impl crate::text::TextMut for Buf {
    fn put(&mut self, i: usize, c: u16) {
        self.0[i] = c;
    }
}

fn strip(s: &str) -> std::string::String {
    let mut b = Buf(w(s));
    b.0.push(0);
    crate::legacy::strip_path(&mut b);
    let n = b.0.iter().position(|&c| c == 0).unwrap();
    std::string::String::from_utf16(&b.0[..n]).unwrap()
}

#[test]
fn strip_path_keeps_the_file_name() {
    // Learn's example.
    assert_eq!(strip("C:\\TEST\\FILE"), "FILE");
    assert_eq!(strip("C:\\TEST\\FILE.TXT"), "FILE.TXT");
    // PathFindFileName's answer: a trailing separator keeps its component.
    assert_eq!(strip("C:\\TEST\\"), "TEST\\");
    assert_eq!(strip("C:\\"), "C:\\");
    assert_eq!(strip("C:FILE"), "FILE");
    assert_eq!(strip("\\\\server\\share"), "share");
    assert_eq!(strip("a/b/c.txt"), "c.txt");
    assert_eq!(strip("FILE"), "FILE");
    assert_eq!(strip(""), "");
}

#[test]
fn remove_blanks_trims_spaces_at_both_ends() {
    let trimmed = |s: &str| {
        let mut b = Buf(w(s));
        b.0.push(0);
        crate::legacy::remove_blanks(&mut b);
        let n = b.0.iter().position(|&c| c == 0).unwrap();
        std::string::String::from_utf16(&b.0[..n]).unwrap()
    };
    // Learn's example.
    assert_eq!(trimmed("   C:\\TEST       "), "C:\\TEST");
    assert_eq!(trimmed("a b"), "a b");
    assert_eq!(trimmed("\ta "), "\ta");
    assert_eq!(trimmed("   "), "");
    assert_eq!(trimmed(""), "");
}

fn esc(s: &str, flags: u32) -> std::string::String {
    let src = w(s);
    let mut out = Vec::new();
    let n = crate::url::escape(&src[..], flags, |c| out.push(c));
    assert_eq!(n, out.len(), "{s}");
    std::string::String::from_utf16(&out).unwrap()
}

fn esc_units(src: &[u16], flags: u32) -> std::string::String {
    let mut out = Vec::new();
    crate::url::escape(src, flags, |c| out.push(c));
    std::string::String::from_utf16(&out).unwrap()
}

#[test]
fn url_escape_flags() {
    use crate::url::*;
    // Unsafe characters before the first `?` or `#`, nothing after them.
    assert_eq!(esc("http://h/a b", 0), "http://h/a%20b");
    assert_eq!(esc("http://h/a b?c d#e f", 0), "http://h/a%20b?c d#e f");
    assert_eq!(esc("http://h/<>\"{}|^[]`&", 0), "http://h/%3C%3E%22%7B%7D%7C%5E%5B%5D%60%26");
    assert_eq!(esc("http://h/\x01\x7f", 0), "http://h/%01%7F");
    assert_eq!(esc("/a%b", 0), "/a%b");
    // Spaces only, everywhere.
    assert_eq!(esc("a b?c d#e\\f", URL_ESCAPE_SPACES_ONLY), "a%20b?c%20d#e\\f");
    assert_eq!(esc("a b%", URL_ESCAPE_SPACES_ONLY | URL_ESCAPE_PERCENT), "a%20b%");
    // The whole string as one segment.
    assert_eq!(esc("a/b?c#d e", URL_ESCAPE_SEGMENT_ONLY), "a%2Fb%3Fc%23d%20e");
    assert_eq!(esc("/a%b", URL_ESCAPE_PERCENT), "/a%25b");
    assert_eq!(esc("a%b?%", URL_ESCAPE_PERCENT | URL_ESCAPE_SEGMENT_ONLY), "a%25b%3F%25");
    // Latin-1 as its code, the rest of Unicode as it is, unless UTF-8.
    assert_eq!(esc("\u{e9}\u{20ac}", 0), "%E9\u{20ac}");
    assert_eq!(esc("\u{e9}\u{20ac}\u{1f600}", URL_ESCAPE_AS_UTF8), "%C3%A9%E2%82%AC%F0%9F%98%80");
    assert_eq!(esc_units(&[0xD800, b'a' as u16], URL_ESCAPE_AS_UTF8), "%EF%BF%BDa");
    // The PS PC SDK's flags: an RFC 3986 component.
    let sdk = URL_ESCAPE_ASCII_URI_COMPONENT | URL_ESCAPE_SEGMENT_ONLY | URL_ESCAPE_PERCENT;
    assert_eq!(sdk, 0x83000);
    assert_eq!(esc("a b/c?d=e&f~g_h.i-j%#+", sdk), "a%20b%2Fc%3Fd%3De%26f~g_h.i-j%25%23%2B");
    assert_eq!(esc("AZaz09", sdk), "AZaz09");
    assert_eq!(esc("", sdk), "");
}

#[test]
fn url_escape_schemes() {
    // http: `\` reads as `/`; `/` escaped only after an opaque `scheme:`.
    assert_eq!(esc("http://h/a\\b", 0), "http://h/a/b");
    assert_eq!(esc("https:\\h\\a", 0), "https:/h/a");
    assert_eq!(esc("http:h/a", 0), "http:h%2Fa");
    // Other schemes keep `\` unsafe.
    assert_eq!(esc("foo://h/a\\b", 0), "foo://h/a%5Cb");
    assert_eq!(esc("foo:a/b", 0), "foo:a%2Fb");
    assert_eq!(esc("ftp:/a/b", 0), "ftp:/a/b");
    // No scheme: a drive letter is none, and `/` stays.
    assert_eq!(esc("c:/a b/c", 0), "c:/a%20b/c");
    assert_eq!(esc("a/b\\c", 0), "a/b%5Cc");
    // mailto: escapes `/`, `?` and `#`, and never stops.
    assert_eq!(esc("mailto:a/b?c d#e", 0), "mailto:a%2Fb%3Fc%20d%23e");
    // file: `#` escaped, slashes after the colon made canonical.
    assert_eq!(esc("file:///c:/a b#c", 0), "file:///c:/a%20b%23c");
    assert_eq!(esc("file:///c:/a?b c", 0), "file:///c:/a?b c");
    assert_eq!(esc("file:/c:\\x", 0), "file:///c:/x");
    assert_eq!(esc("file:\\\\srv\\x", 0), "file://srv/x");
    assert_eq!(esc("file://localhost/c:/x", 0), "file:///c:/x");
    assert_eq!(esc("file:////srv/x", 0), "file://srv/x");
    assert_eq!(esc("file:x/y", 0), "file:x/y");
}

/// A text that another thread writes over at one of the function's reads: it says `then`
/// from the read number `at` on. Reading or writing outside of its room fails the test.
struct Changing {
    units: core::cell::RefCell<std::vec::Vec<u16>>,
    then: std::vec::Vec<u16>,
    left: core::cell::Cell<usize>,
}

impl Changing {
    /// Both texts in a room of 32 units.
    fn new(now: &str, then: &str, at: usize) -> Changing {
        let room = |text: &str| text.encode_utf16().chain(core::iter::repeat(0)).take(32).collect::<std::vec::Vec<_>>();
        Changing { units: room(now).into(), then: room(then), left: at.into() }
    }
}

impl crate::text::Text for Changing {
    fn at(&self, i: usize) -> u16 {
        if self.left.get() == 0 {
            self.units.borrow_mut().clone_from(&self.then);
        }
        self.left.set(self.left.get().wrapping_sub(1));
        self.units.borrow()[i]
    }
}

impl crate::text::TextMut for Changing {
    fn put(&mut self, i: usize, c: u16) {
        self.units.borrow_mut()[i] = c;
    }
}

/// The functions that change a text where it is stay in its room (D1450).
#[test]
fn a_text_that_another_thread_changes() {
    for at in 0..200 {
        for (now, then) in [("b", "    a   "), ("    a   ", "b"), ("  c,12  ", "9"), ("c,1", "c,-  x")] {
            crate::strs::trim(&mut Changing::new(now, then, at), &[0x20u16][..]);
            crate::paths::icon_location(&mut Changing::new(now, then, at));
        }
        for (now, then) in [(r"\\?\C:\abc", "a"), (r"\\?\UNC\s\t", r"\\"), (r"\\?\C:", r"\\?\UNC\server\share")] {
            crate::cch::strip_prefix(&mut Changing::new(now, then, at), 32);
        }
    }
}
