use std::alloc::System;
use std::vec::Vec;

use com::hr;

use super::propset::{Latin, sys};
use super::{Rng, w};
use crate::Result;
use crate::moniker::*;

/// The bytes one after another; `STG_E_READFAULT` past the end.
fn input<'a>(b: &'a [u8], at: &'a mut usize) -> impl FnMut(&mut [u8]) -> Result<()> + 'a {
    move |buf| {
        let part = b.get(*at..*at + buf.len()).ok_or(hr::STG_E_READFAULT)?;
        buf.copy_from_slice(part);
        *at += buf.len();
        Ok(())
    }
}

/// Reading takes the written bytes exactly, and every shorter input fails.
fn round<T: PartialEq + std::fmt::Debug>(b: &[u8], want: &T, read: impl Fn(Input) -> Result<T>) {
    round_to(b, b.len(), want, read);
}

/// The same with only the first `need` bytes needed.
fn round_to<T: PartialEq + std::fmt::Debug>(b: &[u8], need: usize, want: &T, read: impl Fn(Input) -> Result<T>) {
    let mut longer = b.to_vec();
    longer.extend([9; 40]);
    let mut at = 0;
    assert_eq!(read(&mut input(&longer, &mut at)).as_ref(), Ok(want));
    assert_eq!(at, b.len());
    for n in 0..need {
        assert_eq!(read(&mut input(&b[..n], &mut 0)), Err(hr::STG_E_READFAULT), "{n}");
    }
    // Changed bytes are an error or another moniker, never a panic.
    let mut rng = Rng(7);
    for _ in 0..2000 {
        let mut c = longer.clone();
        c[rng.below(b.len())] = rng.below(256) as u8;
        let _ = read(&mut input(&c, &mut 0));
    }
}

#[test]
fn file_monikers() {
    for (up, path, server) in [
        (0, "C:\\maps\\north.dat", 0xFFFF),
        (2, "sheets\\a.dat", 0xFFFF),
        (0, "\\\\host\\share\\x", 12),
        (0, "\\\\host\\share", 12),
        (0, "C:\\\u{3b4}\u{3b5}.dat", 0xFFFF),
        (0, "", 0xFFFF),
    ] {
        let path = w(path);
        let b = FileData { up, path: &path[..] }.write(&System, &Latin).unwrap();
        let at = 2 + 4 + path.len() + 1;
        assert_eq!(u16::from_le_bytes([b[at], b[at + 1]]), server as u16);
        // The path in UTF-16 may be short (native run r2).
        let wide = if path.iter().any(|&c| c > 0xFF) { 2 * path.len() } else { 0 };
        let need = b.len() - wide;
        round_to(&b, need, &FileData { up, path: sys(&path) }, |i| FileData::read(&System, &Latin, i));
        for n in need..b.len() {
            let got = FileData::read(&System, &Latin, &mut input(&b[..n], &mut 0)).unwrap();
            assert_eq!(got.path[..], path[..(n - need) / 2]);
        }
    }
}

#[test]
fn a_huge_length_takes_no_memory() {
    let b = [0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 1, 2, 3];
    assert_eq!(FileData::read(&System, &Latin, &mut input(&b, &mut 0)), Err(hr::STG_E_READFAULT));
}

#[test]
fn item_class_and_objref_monikers() {
    for (d, i) in [("!", "Row 7"), ("", "x"), ("\u{3b4}", "\u{3b5}!"), ("/", "")] {
        let b = write_item(&System, &Latin, &w(d), &w(i)).unwrap();
        round(&b, &(sys(&w(d)), sys(&w(i))), |r| read_item(&System, &Latin, r));
    }
    let b = write_class(&System, &[7; 16], &w(";a=1")).unwrap();
    round(&b, &([7; 16], sys(&w(";a=1"))), |r| read_class(&System, r));
    let b = write_block(&System, &[1, 2, 3]).unwrap();
    round(&b, &sys(&[1, 2, 3]), |r| read_block(&System, r));
}

const NAME: &str = "clsid:01020304-0506-0708-090A-0B0C0D0E0F10";
const GUID: [u8; 16] = [4, 3, 2, 1, 6, 5, 8, 7, 9, 10, 11, 12, 13, 14, 15, 16];

#[test]
fn class_names() {
    let named = |s: &str| parse_class_name(&w(s)).map(|(g, p, n)| (g, p.len(), n));
    assert_eq!(class_name(&System, &GUID, &w(";v=2")).unwrap()[..], w(&std::format!("{NAME};v=2:")));
    assert_eq!(named(&std::format!("{NAME}:")), Some((GUID, 0, 43)));
    assert_eq!(named(NAME), Some((GUID, 0, 42)));
    assert_eq!(named(&std::format!("CLSID{};v=2:!rest", &NAME[5..])), Some((GUID, 4, 47)));
    assert_eq!(named(&std::format!("{NAME}x:")), None);
    assert_eq!(named("clsid:0102"), None);
    assert_eq!(named("classid:"), None);
}

#[test]
fn objref_names() {
    for n in 0..70usize {
        let b: Vec<u8> = (0..n).map(|i| (i * 37) as u8).collect();
        let name = objref_name(&System, &b).unwrap();
        assert_eq!(parse_objref_name(&System, &name).unwrap(), Some((sys(&b), name.len())));
    }
    for bad in ["objref:abc:", "objref:ab?=:", "objref:a===:", "objref:ab=c:", "object:"] {
        assert_eq!(parse_objref_name(&System, &w(bad)).unwrap(), None, "{bad}");
    }
}

#[test]
fn file_type_patterns() {
    let parse = |s: &str| Pattern::parse(&System, &w(s)).unwrap();
    let p = parse("0, 4, FFFF00FF, 4d5a0001").unwrap();
    assert_eq!(p.place(4), Some(0));
    assert_eq!(p.place(3), None);
    assert!(p.matches(&[0x4D, 0x5A, 0, 1]));
    assert!(!p.matches(&[0x4D, 0x5A, 9, 2]));
    let p = parse("-4,4,,FEFEFEFE").unwrap();
    assert_eq!(p.place(100), Some(96));
    assert_eq!(p.place(2), None);
    assert!(p.matches(&[0xFE; 4]) && !p.matches(&[0xFE; 3]));
    for bad in
        ["", "0,4,,FE", "x,1,,FE", "0,1,,F", "0,1,,G0", "0,0,,", "0,99999,,00", "0,1,FE", "0,1,,FE,0", "0,1,00FF,FE"]
    {
        assert_eq!(parse(bad), None, "{bad}");
    }
}

/// \[MS-OSHARED\] 2.3.7.4 has 1048576 as the most, which Windows refuses
/// (native run r2).
#[test]
fn an_anti_moniker_has_a_most() {
    round(&1_048_575u32.to_le_bytes(), &1_048_575, |i| read_anti(i));
    for n in [1_048_576, u32::MAX] {
        assert_eq!(read_anti(&mut input(&n.to_le_bytes(), &mut 0)), Err(hr::E_INVALIDARG));
    }
}
