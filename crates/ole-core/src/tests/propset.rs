use std::alloc::System;
use std::vec;
use std::vec::Vec;

use com::hr;
use msi_package::Package;

use super::{Mem, Rng, pattern, w};
use crate::Result;
use crate::cfb::File;
use crate::names::{FMTID_DOC_SUMMARY, FMTID_SUMMARY, FMTID_USER_DEFINED, from_fmtid};
use crate::propset::*;

/// Latin-1 for every code page: enough to see that text is converted.
pub struct Latin;
impl Text<System> for Latin {
    fn wide(&self, _: u16, b: &[u8]) -> Result<Vec<u16, System>> {
        let mut v = Vec::new_in(System);
        v.extend(b.iter().map(|&c| u16::from(c)));
        Ok(v)
    }
    fn bytes(&self, _: u16, u: &[u16]) -> Result<Vec<u8, System>> {
        Ok(sys(&u.iter().map(|&c| u8::try_from(c).unwrap_or(b'?')).collect::<Vec<_>>()))
    }
    fn ansi(&self) -> u16 {
        1252
    }
}

type V = Value<System>;

pub fn sys<T: Clone>(s: &[T]) -> Vec<T, System> {
    let mut v = Vec::new_in(System);
    v.extend_from_slice(s);
    v
}
fn fixed(t: u16, b: &[u8]) -> V {
    let mut v = [0; 16];
    v[..b.len()].copy_from_slice(b);
    Value::Fixed(t, v)
}
fn ansi(b: &[u8]) -> V {
    Value::Ansi(sys(b))
}
fn wide(t: u16, s: &str) -> V {
    Value::Wide(t, sys(&w(s)))
}

/// One of every kind.
fn values() -> Vec<V> {
    vec![
        Value::None(vt::EMPTY),
        Value::None(vt::NULL),
        fixed(vt::I1, &[0x80]),
        fixed(vt::I2, &[1, 2]),
        fixed(vt::BOOL, &[0xFF, 0xFF]),
        fixed(vt::I4, &[1, 2, 3, 4]),
        fixed(vt::R8, &[1, 2, 3, 4, 5, 6, 7, 8]),
        fixed(vt::FILETIME, &[9; 8]),
        fixed(vt::DECIMAL, &[3; 16]),
        fixed(vt::CLSID, &[4; 16]),
        ansi(b"ansi\xE9"),
        ansi(b""),
        wide(vt::LPWSTR, "wide é"),
        wide(vt::BSTR, "bstr"),
        wide(vt::BSTR, "in\0side\0"),
        Value::Blob(vt::BLOB, sys(&pattern(37, 1))),
        Value::Clip(0xFFFF_FFFF, sys(&pattern(13, 2))),
        Value::Element(vt::STREAM, [0; 16], sys(&w("prop7"))),
        Value::Element(vt::VERSIONED_STREAM, [8; 16], sys(&w("prop8"))),
        Value::Vector(vt::I2, sys(&[fixed(vt::I2, &[1]), fixed(vt::I2, &[2]), fixed(vt::I2, &[3])])),
        Value::Vector(vt::LPSTR, sys(&[ansi(b"one"), ansi(b"three")])),
        Value::Vector(vt::LPWSTR, sys(&[wide(vt::LPWSTR, "ab"), wide(vt::LPWSTR, "")])),
        Value::Vector(vt::VARIANT, sys(&[ansi(b"Title"), fixed(vt::I4, &[7])])),
        Value::Vector(vt::UI1, sys(&[])),
        Value::Array(vt::I4, sys(&[(2, 0), (1, -3)]), sys(&[fixed(vt::I4, &[1]), fixed(vt::I4, &[2])])),
    ]
}

#[test]
fn every_type_goes_there_and_back() {
    for codepage in [CP_UNICODE, 1252] {
        let c = Codec { a: &System, text: &Latin, codepage };
        for v in values() {
            let mut b = Vec::new_in(System);
            c.write(&mut b, &v).unwrap();
            assert_eq!(b.len() % 4, 0);
            assert_eq!(c.read(&b), Ok((v, b.len())));
            for n in 0..b.len() {
                let _ = c.read(&b[..n]);
            }
        }
    }
}

/// Bytes written by hand from [MS-OLEPS]: what is read does not depend on
/// our own writer.
#[test]
fn values_as_the_specification_lays_them_out() {
    let c = Codec { a: &System, text: &Latin, codepage: 1252 };
    let padded = b"\x1E\x10\0\0\x02\0\0\0\x02\0\0\0a\0\0\0\x03\0\0\0bc\0\0";
    let packed = b"\x1E\x10\0\0\x02\0\0\0\x02\0\0\0a\0\x03\0\0\0bc\0\0\0\0";
    let want = Value::Vector(vt::LPSTR, sys(&[ansi(b"a"), ansi(b"bc")]));
    assert_eq!(c.read(padded).unwrap().0, want);
    assert_eq!(c.read(packed).unwrap().0, want);
    assert_eq!(c.read(b"\x03\0\0\0\x2A\0\0\0").unwrap(), (fixed(vt::I4, &[42]), 8));
    let u = Codec { a: &System, text: &Latin, codepage: CP_UNICODE };
    assert_eq!(u.read(b"\x1E\0\0\0\x04\0\0\0h\0\0\0").unwrap().0, ansi(b"h"));
    for bad in
        [&b"\x1E\0\0\0\xFF\xFF\xFF\xFF"[..], b"\x02\x10\0\0\xFF\xFF\xFF\x7F\0\0", b"\x03\0", b"\x47\0\0\0\x02\0\0\0ab"]
    {
        assert_eq!(c.read(bad).unwrap_err(), hr::STG_E_INVALIDHEADER);
    }
    for t in [9u32, 13, 12, 0x4003, 0x100C | 0x2000] {
        assert_eq!(c.read(&[t.to_le_bytes(), [0; 4]].concat()).unwrap_err(), UNSUPPORTED, "{t:#x}");
    }
}

#[test]
fn a_whole_set_and_its_dictionary() {
    for codepage in [CP_UNICODE, 1252] {
        let mut set = Set::new(&System, [5; 16], 0x2000A);
        let mut s = Section::new(&System, FMTID_DOC_SUMMARY, codepage, Some(0x409));
        for (i, v) in values().into_iter().enumerate() {
            s.set(i as u32 + 2, v).unwrap();
        }
        let mut u = Section::new(&System, FMTID_USER_DEFINED, codepage, None);
        u.set_name(&System, 2, &w("One")).unwrap();
        u.set_name(&System, 3, &w("Second")).unwrap();
        u.set(2, fixed(vt::I4, &[1])).unwrap();
        set.sections = sys(&[s, u]);
        let b = set.write(&System, &Latin).unwrap();
        assert_eq!(&b[..4], [0xFE, 0xFF, 1, 0]);
        assert_eq!(Set::parse(&System, &Latin, &b), Ok(set.clone()));
        assert_eq!(set.section(&FMTID_USER_DEFINED), Some(1));
    }
}

/// The bytes run r1 shows for the same three calls: five properties, then two
/// by their names from 100 on.
#[test]
fn a_set_as_windows_writes_it() {
    fn hex(s: &str) -> std::vec::Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }
    let run = include_str!("../../../../docs/m11-evidence/base-api-waves/r1/probes/m11_waves_ole_probe-stdout.txt");
    let dump = |after: &str| {
        let part = &run[run.find(after).unwrap()..];
        let lines = part.lines().skip_while(|l| !l.ends_with(" bytes:")).skip(1);
        hex(&lines.take_while(|l| l.starts_with("    ")).collect::<std::vec::Vec<_>>().join(" "))
    };
    let mut some = [0; 16];
    some.copy_from_slice(&hex("30 2c 1d 5a 41 7b 0f 4e 9a 11 22 33 44 55 66 77"));
    for (after, codepage, behavior) in
        [("-- a set, Unicode", CP_UNICODE, 0), ("-- a set, ANSI", 1252, 0), ("-- a set, case", CP_UNICODE, 1)]
    {
        let mut s = Section::new(&System, some, codepage, Some(0x409));
        s.behavior = behavior;
        for (id, v) in [
            (2, Value::Vector(vt::LPSTR, sys(&[ansi(b"a"), ansi(b"bcd"), ansi(b"efghi")]))),
            (3, Value::Vector(vt::LPWSTR, sys(&[wide(vt::LPWSTR, "a"), wide(vt::LPWSTR, "bcd")]))),
            (4, ansi(b"hello")),
            (5, wide(vt::LPWSTR, "hell")),
            (6, fixed(vt::I2, &[0x34, 0x12])),
        ] {
            s.set(id, v).unwrap();
        }
        for (id, name) in [(100, "first"), (101, "second")] {
            s.set_name(&System, id, &w(name)).unwrap();
            s.set(id, fixed(vt::I4, &[id as u8 - 99])).unwrap();
        }
        let mut set = Set::new(&System, [0; 16], 0x2000A);
        set.sections = sys(&[s]);
        let want = dump(after);
        assert_eq!(set.write(&System, &Latin).unwrap(), want, "{after}");
        let again = Set::parse(&System, &Latin, &want).unwrap();
        assert_eq!(again, set);
        assert_eq!(again.write(&System, &Latin).unwrap(), want, "{after}, once more");
    }
    // The user's own properties, which make a summary too.
    let mut set = Set::new(&System, [0; 16], 0x2000A);
    let mut user = Section::new(&System, FMTID_USER_DEFINED, 1252, Some(0x409));
    user.dictionary = Dictionary::First;
    set.sections = sys(&[Section::new(&System, FMTID_DOC_SUMMARY, 1252, Some(0x409)), user]);
    let want = dump("-- the user's own");
    assert_eq!(set.write(&System, &Latin).unwrap(), want);
    assert_eq!(Set::parse(&System, &Latin, &want).unwrap().write(&System, &Latin).unwrap(), want);
}

#[test]
fn names_and_free_numbers() {
    let mut s = Section::new(&System, [1; 16], CP_UNICODE, None);
    assert!(s.is_empty());
    s.set_name(&System, 5, &w("Color")).unwrap();
    s.set(6, Value::None(vt::NULL)).unwrap();
    assert_eq!(s.id_of(&w("COLOR")), Some(5));
    assert_eq!((s.free_id(0), s.free_id(5), s.free_id(PID_LOCALE)), (Some(2), Some(7), None));
    s.set(0xFFFF_FFFE, Value::None(vt::NULL)).unwrap();
    assert_eq!((s.free_id(PID_MAX_READONLY + 1), s.free_id(0xFFFF_FFFE)), (Some(0xC000_0000), None));
    // The name moves to another property.
    s.set_name(&System, 6, &w("color")).unwrap();
    assert_eq!((s.name_of(5), s.id_of(&w("Color"))), (None, Some(6)));
    s.behavior = 1;
    assert_eq!(s.id_of(&w("COLOR")), None);
    assert!(s.remove(6).is_some() && s.remove(6).is_none());
}

/// The summary information another program (the `msi` crate) wrote.
#[test]
fn a_summary_from_another_writer() {
    let bytes: &[u8] = include_bytes!("../../../../tests/conformance/m11_msi_database/package.msi");
    let mut f = File::open(Mem::of(bytes.to_vec()), System).unwrap();
    let name = from_fmtid(&FMTID_SUMMARY);
    let id = f.children(0).iter().copied().find(|&c| f.meta(c).name == name).unwrap();
    let mut b = vec![0; f.size(id) as usize];
    f.read(id, 0, &mut b).unwrap();
    let set = Set::parse(&System, &Latin, &b).unwrap();
    // PIDSI_WORDCOUNT holds the package's flags.
    let count = match set.sections[0].get(15) {
        Some(Value::Fixed(vt::I4, b)) => i32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        v => panic!("{v:?}"),
    };
    let p = Package::open(bytes.to_vec()).unwrap();
    assert_eq!(p.flags(), msi_package::Flags::from_word_count(count));
    let again = set.write(&System, &Latin).unwrap();
    assert_eq!(Set::parse(&System, &Latin, &again), Ok(set));
}

#[test]
fn damaged_sets_never_panic() {
    let mut set = Set::new(&System, [0; 16], 0);
    let mut s = Section::new(&System, FMTID_SUMMARY, 1252, Some(1));
    for (i, v) in values().into_iter().enumerate() {
        s.set(i as u32 + 2, v).unwrap();
    }
    s.set_name(&System, 40, &w("name")).unwrap();
    set.sections = sys(&[s]);
    let good = set.write(&System, &Latin).unwrap();
    let mut rng = Rng(3);
    let mut parsed = 0;
    for _ in 0..40_000 {
        let mut b = good.clone();
        for _ in 0..1 + rng.below(3) {
            let at = rng.below(b.len());
            b[at] = [0, 1, 0x7F, 0xFF, rng.below(256) as u8][rng.below(5)];
        }
        if rng.below(10) == 0 {
            b.truncate(rng.below(b.len()));
        }
        parsed += u32::from(Set::parse(&System, &Latin, &b).is_ok());
    }
    assert!(parsed > 1000, "{parsed}");
    // The mark, the version, the count of sets, a set's place and size.
    for (at, v) in [(0, 0), (2, 2), (24, 0), (24, 3), (46, 0xFF), (50, 0xFF)] {
        let mut b = good.clone();
        b[at] = v;
        assert_eq!(Set::parse(&System, &Latin, &b), Err(hr::STG_E_INVALIDHEADER), "{at}");
    }
}

/// A set of `n` entries, all at one value: a blob of `size` bytes, and what
/// is after the entries when `own` has a value for each.
fn shared(n: u32, blob: &[u8], own: bool) -> Vec<u8> {
    let mut set = Set::new(&System, [0; 16], 0);
    set.sections = sys(&[Section::new(&System, FMTID_SUMMARY, 1252, None)]);
    let mut b = set.write(&System, &Latin).unwrap()[..48].to_vec();
    let one = [&65u32.to_le_bytes()[..], &(blob.len() as u32).to_le_bytes(), blob].concat();
    let first = 8 + 8 * n;
    b.extend((first + one.len() as u32 * if own { n } else { 1 }).to_le_bytes());
    b.extend(n.to_le_bytes());
    for i in 0..n {
        b.extend((i + 2).to_le_bytes());
        b.extend((first + if own { i * one.len() as u32 } else { 0 }).to_le_bytes());
    }
    for _ in 0..if own { n } else { 1 } {
        b.extend(&one);
    }
    b
}

#[test]
fn entries_that_share_a_value_are_damage() {
    let blob = pattern(4096, 1);
    let parse = |b: Vec<u8>| Set::parse(&System, &Latin, &b).map(|s| s.sections[0].properties.len());
    assert_eq!(parse(shared(50, &blob, true)), Ok(50));
    assert_eq!(parse(shared(1, &blob, false)), Ok(1));
    assert_eq!(parse(shared(8000, &blob, false)), Err(hr::STG_E_INVALIDHEADER));
}
