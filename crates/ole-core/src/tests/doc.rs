use std::alloc::System;
use std::string::String;
use std::vec::Vec;
use std::{format, vec};

use com::hr;

use super::{Mem, Rng, new_file, pattern, w};
use crate::cfb::{File, Kind};
use crate::doc::*;
use crate::names::Name;

const RW: u32 = STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
const RD: u32 = STGM_READ | STGM_SHARE_EXCLUSIVE;

type D = Doc<Mem, System>;

fn new(mode: u32) -> (Mem, D) {
    let (m, f) = new_file(false);
    (m, Doc::new(f, System, mode).unwrap())
}
fn reopen(m: &Mem, mode: u32) -> D {
    Doc::new(File::open(m.clone(), System).unwrap(), System, mode).unwrap()
}
fn put(d: &mut D, s: usize, name: &str, data: &[u8]) {
    let (i, _) = d.create(s, &w(name), RW | STGM_CREATE, Kind::Stream, 5).unwrap();
    d.write(i, 0, data).unwrap();
    d.release(i).unwrap();
}
fn read(d: &mut D, s: usize, name: &str) -> Result<Vec<u8>, u32> {
    let i = d.open(s, &w(name), RD, Kind::Stream)?;
    let mut v = vec![0; d.size(i)? as usize];
    d.read(i, 0, &mut v)?;
    d.release(i)?;
    Ok(v)
}
fn names(d: &mut D, s: usize) -> Vec<String> {
    let mut v = Vec::new();
    while let Some(e) = d.nth(s, v.len()).unwrap() {
        v.push(String::from_utf16(e.meta.name.units()).unwrap());
    }
    v
}

#[test]
fn modes_of_the_root() {
    let bad = Err(hr::STG_E_INVALIDFLAG);
    for (mode, create, want) in [
        (RW, true, Ok(())),
        (RD, true, bad),
        (RW, false, Ok(())),
        (RD, false, Ok(())),
        (STGM_READ | STGM_SHARE_DENY_WRITE, false, Ok(())),
        (STGM_READWRITE | STGM_SHARE_DENY_WRITE, false, bad),
        (STGM_READWRITE, false, bad),
        (STGM_READWRITE | STGM_TRANSACTED, false, Ok(())),
        (STGM_READ | STGM_TRANSACTED | STGM_SHARE_DENY_NONE, false, Ok(())),
        (STGM_PRIORITY, false, Ok(())),
        (STGM_PRIORITY | STGM_READWRITE, false, bad),
        (STGM_DIRECT_SWMR | STGM_READWRITE | STGM_SHARE_DENY_WRITE, false, Ok(())),
        (STGM_DIRECT_SWMR | STGM_SHARE_DENY_NONE, false, Ok(())),
        (STGM_DIRECT_SWMR | STGM_READWRITE | STGM_SHARE_DENY_WRITE, true, bad),
        (STGM_DIRECT_SWMR | STGM_SHARE_DENY_WRITE, false, bad),
        (STGM_DIRECT_SWMR | RW, false, bad),
        (RW | STGM_CREATE, false, bad),
        (RW | STGM_CREATE | STGM_CONVERT, true, bad),
        (RW | STGM_CONVERT | STGM_DELETEONRELEASE, true, bad),
        (RW | STGM_SIMPLE | STGM_TRANSACTED, true, bad),
        (RW | STGM_NOSCRATCH, true, bad),
        (RW | STGM_CREATE | STGM_TRANSACTED | STGM_NOSNAPSHOT, true, bad),
        (RW | 3, true, bad),
        (STGM_READWRITE | 0x50, true, bad),
        (RW | 0x8000_0000, true, bad),
    ] {
        assert_eq!(check_root(mode, create), want, "{mode:#x} {create}");
    }
}

/// The rows of run r1's [elements]: `OpenStream`, `CreateStream`,
/// `OpenStorage` and `CreateStorage`, in a storage to write and in one to
/// read.
#[test]
fn modes_of_elements() {
    const F: u32 = hr::STG_E_INVALIDFLAG;
    const U: u32 = hr::STG_E_INVALIDFUNCTION;
    const D: u32 = hr::STG_E_ACCESSDENIED;
    let rows = [
        (0, [F; 4], [F; 4]),
        (0x2, [F; 4], [F; 4]),
        (0x40, [F; 4], [F; 4]),
        (0x42, [F; 4], [F; 4]),
        (0x20, [U; 4], [U; 4]),
        (0x22, [F; 4], [F; 4]),
        (0x30, [F; 4], [F; 4]),
        (0x10, [0; 4], [0, D, 0, D]),
        (0x11, [0; 4], [F, D, F, D]),
        (0x12, [0; 4], [F, D, F, D]),
        (0x1_0012, [U, U, 0, 0], [U, U, F, D]),
        (0x1_0042, [U; 4], [U; 4]),
        (0x4_0000, [U; 4], [U; 4]),
        (0x400_0012, [U; 4], [U; 4]),
        (0x800_0012, [0; 4], [F, D, F, D]),
        (0x2_0012, [F, U, F, 0], [F, U, F, D]),
    ];
    for (root, read) in [(RW, false), (RW | STGM_TRANSACTED, false), (STGM_SHARE_DENY_WRITE, true)] {
        for (mode, there, reading) in rows {
            let (m, mut d) = new(RW);
            put(&mut d, ROOT, "s", b"x");
            let (sub, _) = d.create(ROOT, &w("d"), RW, Kind::Storage, 0).unwrap();
            d.release(sub).unwrap();
            d.release(ROOT).unwrap();
            let mut d = reopen(&m, root);
            let mut code = |create: bool, kind| {
                let name = w(match (create, kind) {
                    (true, _) => "new",
                    (false, Kind::Stream) => "s",
                    (false, _) => "d",
                });
                let r = if create {
                    d.create(ROOT, &name, mode, kind, 0).map(|r| r.0)
                } else {
                    d.open(ROOT, &name, mode, kind)
                };
                let Ok(i) = r else { return r.unwrap_err() };
                d.release(i).unwrap();
                if create {
                    d.destroy(ROOT, &name, 0).unwrap();
                }
                0
            };
            let got = [(false, Kind::Stream), (true, Kind::Stream), (false, Kind::Storage), (true, Kind::Storage)]
                .map(|(create, kind)| code(create, kind));
            assert_eq!(got, if read { reading } else { there }, "{mode:#x} in {root:#x}");
        }
    }
    let (_, mut d) = new(RW);
    assert_eq!(d.create(ROOT, &w("e"), RW | 0x8000, Kind::Stream, 0).unwrap_err(), F);
    assert_eq!(d.create(ROOT, &w(""), RW, Kind::Stream, 0).unwrap_err(), hr::STG_E_INVALIDNAME);
    assert_eq!(d.open(ROOT, &w("none"), RW, Kind::Stream).unwrap_err(), hr::STG_E_FILENOTFOUND);
}

#[test]
fn an_element_opens_once_and_as_what_it_is() {
    let (_, mut d) = new(RW);
    put(&mut d, ROOT, "s", b"data");
    let i = d.open(ROOT, &w("S"), RD, Kind::Stream).unwrap();
    assert_eq!(d.open(ROOT, &w("s"), RD, Kind::Stream).unwrap_err(), hr::STG_E_ACCESSDENIED);
    assert_eq!(d.open(ROOT, &w("s"), RD, Kind::Storage).unwrap_err(), hr::STG_E_FILENOTFOUND);
    assert_eq!(d.rename(ROOT, &w("s"), &w("t"), 0), Err(hr::STG_E_ACCESSDENIED));
    assert_eq!(d.write(i, 0, b"x"), Err(hr::STG_E_ACCESSDENIED));
    assert_eq!(d.create(ROOT, &w("s"), RW, Kind::Stream, 0).unwrap_err(), hr::STG_E_FILEALREADYEXISTS);
    d.release(i).unwrap();
    // Replaced: what was open of it ends.
    let i = d.open(ROOT, &w("s"), RW, Kind::Stream).unwrap();
    let (k, _) = d.create(ROOT, &w("s"), RW | STGM_CREATE, Kind::Stream, 0).unwrap();
    assert_eq!(d.write(i, 0, b"x"), Err(hr::STG_E_REVERTED));
    assert_eq!(d.size(k), Ok(0));
    d.destroy(ROOT, &w("s"), 0).unwrap();
    assert_eq!(d.check(k), Err(hr::STG_E_REVERTED));
    d.release(i).unwrap();
    d.release(k).unwrap();
    assert_eq!(d.destroy(ROOT, &w("s"), 0), Err(hr::STG_E_FILENOTFOUND));
}

#[test]
fn a_reader_changes_nothing() {
    let (m, mut d) = new(RW);
    put(&mut d, ROOT, "s", b"data");
    d.release(ROOT).unwrap();
    let mut d = reopen(&m, RD);
    let denied = hr::STG_E_ACCESSDENIED;
    assert_eq!(d.open(ROOT, &w("s"), RW, Kind::Stream).unwrap_err(), hr::STG_E_INVALIDFLAG);
    assert_eq!(d.create(ROOT, &w("t"), RW, Kind::Stream, 0).unwrap_err(), denied);
    assert_eq!(d.destroy(ROOT, &w("s"), 0), Err(denied));
    assert_eq!(d.set_class(ROOT, [1; 16]), Err(denied));
    assert_eq!(read(&mut d, ROOT, "s").unwrap(), b"data");
    assert_eq!(d.commit(ROOT, 0), Ok(()));
}

#[test]
fn a_transaction_shows_only_after_its_commit() {
    let (m, mut d) = new(RW | STGM_TRANSACTED);
    put(&mut d, ROOT, "s", &pattern(5000, 1));
    assert_eq!(names(&mut reopen(&m, RD), ROOT), Vec::<String>::new());
    assert_eq!(d.commit(ROOT, 16), Err(hr::STG_E_INVALIDFLAG));
    d.commit(ROOT, 0).unwrap();
    assert_eq!(read(&mut reopen(&m, RD), ROOT, "s").unwrap(), pattern(5000, 1));
    d.destroy(ROOT, &w("s"), 0).unwrap();
    put(&mut d, ROOT, "t", b"new");
    assert_eq!(names(&mut d, ROOT), ["t"]);
    d.revert(ROOT).unwrap();
    assert_eq!(names(&mut d, ROOT), ["s"]);
    // Without a commit the release forgets.
    d.destroy(ROOT, &w("s"), 0).unwrap();
    d.release(ROOT).unwrap();
    assert_eq!(names(&mut reopen(&m, RD), ROOT), ["s"]);
}

#[test]
fn a_transacted_reader_may_change_its_view_but_not_commit() {
    let (m, mut d) = new(RW);
    put(&mut d, ROOT, "s", b"data");
    d.release(ROOT).unwrap();
    let mut d = reopen(&m, STGM_READ | STGM_TRANSACTED | STGM_SHARE_DENY_NONE);
    put(&mut d, ROOT, "t", b"mine");
    assert_eq!(names(&mut d, ROOT), ["s", "t"]);
    assert_eq!(d.commit(ROOT, 0), Err(hr::STG_E_ACCESSDENIED));
}

#[test]
fn nested_transactions_commit_one_level_at_a_time() {
    let (m, mut d) = new(RW | STGM_TRANSACTED);
    let (a, _) = d.create(ROOT, &w("a"), RW | STGM_TRANSACTED, Kind::Storage, 3).unwrap();
    let (b, _) = d.create(a, &w("b"), RW | STGM_TRANSACTED, Kind::Storage, 3).unwrap();
    put(&mut d, b, "s", b"deep");
    d.commit(ROOT, 0).unwrap();
    d.commit(b, 0).unwrap();
    assert_eq!(names(&mut d, a), ["b"]);
    d.commit(a, 0).unwrap();
    // Changing what was committed, once more through all levels.
    let s = d.open(b, &w("s"), RW, Kind::Stream).unwrap();
    d.write(s, 4, b"er").unwrap();
    d.set_size(s, 5).unwrap();
    assert_eq!(d.revert(a), Ok(()));
    assert_eq!(d.write(s, 0, b"x"), Err(hr::STG_E_REVERTED));
    assert_eq!(d.commit(b, 0), Err(hr::STG_E_REVERTED));
    d.release(b).unwrap();
    d.release(s).unwrap();
    d.commit(ROOT, 0).unwrap();
    let mut r = reopen(&m, RD);
    let a = r.open(ROOT, &w("a"), RD, Kind::Storage).unwrap();
    let b = r.open(a, &w("b"), RD, Kind::Storage).unwrap();
    assert_eq!(read(&mut r, b, "s").unwrap(), b"deep");
}

#[test]
fn releasing_a_storage_ends_what_was_opened_from_it() {
    let (_, mut d) = new(RW);
    let (a, _) = d.create(ROOT, &w("a"), RW, Kind::Storage, 3).unwrap();
    let (s, _) = d.create(a, &w("s"), RW, Kind::Stream, 3).unwrap();
    d.release(a).unwrap();
    assert_eq!(d.write(s, 0, b"x"), Err(hr::STG_E_REVERTED));
    let a = d.open(ROOT, &w("a"), RW, Kind::Storage).unwrap();
    assert_eq!(names(&mut d, a), ["s"]);
    d.release(s).unwrap();
    d.check(a).unwrap();
}

#[test]
fn renames_swap_through_a_transaction() {
    let (m, mut d) = new(RW | STGM_TRANSACTED);
    put(&mut d, ROOT, "one", b"1");
    put(&mut d, ROOT, "two", b"2");
    d.commit(ROOT, 0).unwrap();
    assert_eq!(d.rename(ROOT, &w("one"), &w("TWO"), 0), Err(hr::STG_E_ACCESSDENIED));
    d.rename(ROOT, &w("one"), &w("x"), 0).unwrap();
    d.rename(ROOT, &w("two"), &w("one"), 0).unwrap();
    d.rename(ROOT, &w("x"), &w("two"), 0).unwrap();
    d.commit(ROOT, 0).unwrap();
    let mut r = reopen(&m, RD);
    assert_eq!(read(&mut r, ROOT, "one").unwrap(), b"2");
    assert_eq!(read(&mut r, ROOT, "two").unwrap(), b"1");
    // The case alone may change.
    d.rename(ROOT, &w("two"), &w("Two"), 0).unwrap();
    d.commit(ROOT, 0).unwrap();
    assert_eq!(names(&mut reopen(&m, RD), ROOT), ["one", "Two"]);
}

#[test]
fn a_stream_converts_to_a_storage_that_holds_it() {
    let (_, mut d) = new(RW);
    put(&mut d, ROOT, "s", &pattern(6000, 2));
    let (s, converted) = d.create(ROOT, &w("s"), RW | STGM_CONVERT, Kind::Storage, 9).unwrap();
    assert!(converted);
    assert_eq!(names(&mut d, s), ["CONTENTS"]);
    assert_eq!(read(&mut d, s, "CONTENTS").unwrap(), pattern(6000, 2));
}

#[test]
fn classes_bits_and_times() {
    let (m, mut d) = new(RW);
    let (a, _) = d.create(ROOT, &w("a"), RW, Kind::Storage, 100).unwrap();
    d.set_class(a, [7; 16]).unwrap();
    d.set_state(a, 0xF0F0, 0xFF).unwrap();
    d.set_times(ROOT, Some(&w("a")), Some(1), None).unwrap();
    d.release(a).unwrap();
    d.empty(ROOT, &w("a")).unwrap();
    d.empty(ROOT, &w("missing")).unwrap();
    d.release(ROOT).unwrap();
    let s = reopen(&m, RD).nth(ROOT, 0).unwrap().unwrap();
    assert_eq!((s.meta.clsid, s.meta.state, s.meta.ctime, s.meta.mtime), ([7; 16], 0xF0, 1, 100));
}

/// A transacted view of a file answers as a file changed directly.
#[test]
fn a_transaction_and_direct_changes_agree() {
    for seed in 1..=10 {
        let (m1, mut a) = new(RW);
        let (m2, mut b) = new(RW | STGM_TRANSACTED);
        let mut rng = Rng(seed * 991);
        for step in 0..300u32 {
            let name = format!("s{}", rng.below(8));
            let (at, n, op) = (rng.below(15_000) as u64, rng.below(6000), rng.below(12));
            let to = w(&format!("s{}", rng.below(8)));
            let run = |d: &mut D| -> Result<Vec<u8>, u32> {
                match op {
                    0..=5 => {
                        let i = match d.open(ROOT, &w(&name), RW, Kind::Stream) {
                            Ok(i) => i,
                            Err(_) => d.create(ROOT, &w(&name), RW, Kind::Stream, 0)?.0,
                        };
                        d.write(i, at, &pattern(n, step))?;
                        d.release(i)?;
                    }
                    6 | 7 => {
                        let i = d.open(ROOT, &w(&name), RW, Kind::Stream)?;
                        d.set_size(i, at)?;
                        d.release(i)?;
                    }
                    8 => d.destroy(ROOT, &w(&name), 0)?,
                    9 => d.rename(ROOT, &w(&name), &to, 0)?,
                    10 => return read(d, ROOT, &name),
                    _ => d.commit(ROOT, 0)?,
                }
                Ok(Vec::new())
            };
            assert_eq!(run(&mut a), run(&mut b), "seed {seed} step {step}");
        }
        a.commit(ROOT, 0).unwrap();
        b.commit(ROOT, 0).unwrap();
        let (mut a, mut b) = (reopen(&m1, RD), reopen(&m2, RD));
        let all = names(&mut a, ROOT);
        assert_eq!(all, names(&mut b, ROOT));
        for n in all {
            assert!(read(&mut a, ROOT, &n) == read(&mut b, ROOT, &n), "seed {seed} {n}");
        }
    }
}

#[test]
fn peeking_does_not_mind_an_open_element() {
    let (_, mut d) = new(RW);
    let (s, _) = d.create(ROOT, &w("s"), RW, Kind::Stream, 0).unwrap();
    d.write(s, 0, b"abc").unwrap();
    let p = d.peek(ROOT, &Name::ascii("s")).unwrap();
    let mut b = [0; 3];
    assert_eq!(d.read(p, 0, &mut b), Ok(3));
    d.release(p).unwrap();
    assert_eq!(d.is_element_open(ROOT, &Name::ascii("s")), Ok(true));
}
