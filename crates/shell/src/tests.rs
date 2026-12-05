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
