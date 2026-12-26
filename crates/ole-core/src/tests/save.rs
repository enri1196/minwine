//! A save is whole or not at all: what is on the byte array when the program
//! ends, the power goes or a write fails, at every step of a save.

use std::alloc::System;
use std::cell::RefCell;
use std::rc::Rc;
use std::string::String;
use std::vec::Vec;
use std::{format, vec};

use com::hr;

use super::cfb::{Tree, whole};
use super::{Mem, Rng, pattern, w};
use crate::cfb::{File, Kind, Make};
use crate::doc::*;
use crate::names::Name;
use crate::{Bytes, Result};

const RW: u32 = STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
const RD: u32 = STGM_READ | STGM_SHARE_EXCLUSIVE;
const TR: u32 = RW | STGM_TRANSACTED;

#[derive(Clone, Debug)]
enum Op {
    Write(u64, Vec<u8>),
    Size(u64),
    Flush,
}

fn apply(b: &mut Vec<u8>, op: &Op) {
    match op {
        Op::Write(at, data) => {
            let end = *at as usize + data.len();
            if b.len() < end {
                b.resize(end, 0);
            }
            b[*at as usize..end].copy_from_slice(data);
        }
        Op::Size(n) => b.resize(*n as usize, 0),
        Op::Flush => {}
    }
}

#[derive(Debug, Default)]
struct Disk {
    bytes: Vec<u8>,
    log: Vec<Op>,
    /// How many more operations work before one fails.
    good: Option<usize>,
    /// Whether all after it fail as well.
    for_good: bool,
    /// The most bytes there is room for.
    room: Option<usize>,
    locked: bool,
}

/// A byte array that logs what is done to it, and fails when told to.
#[derive(Clone, Debug, Default)]
struct Array(Rc<RefCell<Disk>>);

impl Array {
    fn of(bytes: Vec<u8>) -> Self {
        Array(Rc::new(RefCell::new(Disk { bytes, ..Disk::default() })))
    }
    fn bytes(&self) -> Vec<u8> {
        self.0.borrow().bytes.clone()
    }
    /// What was done since the last call.
    fn log(&self) -> Vec<Op> {
        core::mem::take(&mut self.0.borrow_mut().log)
    }
    fn fail(&self, after: Option<usize>, for_good: bool) {
        let mut d = self.0.borrow_mut();
        (d.good, d.for_good) = (after, for_good);
    }
    fn act(&self, op: Op) -> Result<()> {
        let mut d = self.0.borrow_mut();
        let full = match (&op, d.room) {
            (Op::Write(at, b), Some(room)) => *at as usize + b.len() > room && *at as usize + b.len() > d.bytes.len(),
            (Op::Size(n), Some(room)) => *n as usize > room && *n as usize > d.bytes.len(),
            _ => false,
        };
        if full {
            return Err(hr::STG_E_MEDIUMFULL);
        }
        if let Some(n) = d.good {
            if n == 0 {
                if !d.for_good {
                    d.good = None;
                    // Half of it gets there.
                    if let Op::Write(at, b) = &op {
                        let half = Op::Write(*at, b[..b.len() / 2].to_vec());
                        apply(&mut d.bytes, &half);
                    }
                }
                return Err(hr::STG_E_WRITEFAULT);
            }
            d.good = Some(n - 1);
        }
        apply(&mut d.bytes, &op);
        d.log.push(op);
        Ok(())
    }
}

impl Bytes for Array {
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<usize> {
        let d = self.0.borrow();
        let from = (at as usize).min(d.bytes.len());
        let n = buf.len().min(d.bytes.len() - from);
        buf[..n].copy_from_slice(&d.bytes[from..from + n]);
        Ok(n)
    }
    fn write_at(&mut self, at: u64, data: &[u8]) -> Result<()> {
        self.act(Op::Write(at, data.to_vec()))
    }
    fn size(&mut self) -> Result<u64> {
        Ok(self.0.borrow().bytes.len() as u64)
    }
    fn set_size(&mut self, size: u64) -> Result<()> {
        self.act(Op::Size(size))
    }
    fn flush(&mut self) -> Result<()> {
        self.act(Op::Flush)
    }
    fn lock(&mut self, _: bool) -> Result<()> {
        assert!(!core::mem::replace(&mut self.0.borrow_mut().locked, true));
        Ok(())
    }
    fn unlock(&mut self) {
        assert!(core::mem::replace(&mut self.0.borrow_mut().locked, false));
    }
}

type D = Doc<Array, System>;

fn state(b: Vec<u8>) -> Result<Tree> {
    File::open(Mem::of(b), System).map(|mut f| whole(&mut f))
}

/// What the program sees below storage `s`.
fn seen(d: &mut D, s: usize, at: &str, out: &mut Tree) {
    let mut k = 0;
    while let Some(e) = d.nth(s, k).unwrap() {
        k += 1;
        let path = format!("{at}/{}", String::from_utf16_lossy(e.meta.name.units()));
        let i = d.peek(s, &e.meta.name).unwrap();
        if e.meta.kind == Kind::Storage {
            out.insert(path.clone(), None);
            seen(d, i, &path, out);
        } else {
            let mut v = vec![0; d.size(i).unwrap() as usize];
            assert_eq!(d.read(i, 0, &mut v), Ok(v.len()));
            out.insert(path, Some(v));
        }
        d.release(i).unwrap();
    }
}

fn view(d: &mut D) -> Tree {
    let mut t = Tree::new();
    seen(d, ROOT, "", &mut t);
    t
}

/// A few changes in the streams and storages of `d`.
fn change(d: &mut D, rng: &mut Rng, steps: usize) {
    for _ in 0..steps {
        let name = w(&format!("s{}", rng.below(8)));
        let sub = rng.below(3) == 0;
        let s = if sub {
            let dir = w(&format!("d{}", rng.below(2)));
            match d.open(ROOT, &dir, RW, Kind::Storage) {
                Ok(s) => s,
                Err(_) => d.create(ROOT, &dir, RW, Kind::Storage, 1).unwrap().0,
            }
        } else {
            ROOT
        };
        let most = [200, 9000][rng.below(2)];
        let (at, n) = (rng.below(most) as u64, rng.below(most));
        match rng.below(10) {
            0 => drop(d.destroy(s, &name, 1)),
            1 => drop(d.rename(s, &name, &w(&format!("s{}", rng.below(8))), 1)),
            op => {
                let i = match d.open(s, &name, RW, Kind::Stream) {
                    Ok(i) => i,
                    Err(_) => d.create(s, &name, RW, Kind::Stream, 1).unwrap().0,
                };
                if op < 4 {
                    d.set_size(i, at).unwrap();
                } else {
                    d.write(i, at, &pattern(n, rng.0 as u32)).unwrap();
                }
                d.release(i).unwrap();
            }
        }
        if sub {
            d.release(s).unwrap();
        }
    }
}

/// Every state the array may have had while `log` was done to `start`: ended
/// after each operation, and with any of those between two flushes missing.
fn ends(start: &[u8], log: &[Op], rng: &mut Rng, mut each: impl FnMut(Vec<u8>, bool)) {
    let mut b = start.to_vec();
    let mut kept = b.clone();
    let mut epoch: Vec<&Op> = Vec::new();
    for (i, op) in log.iter().enumerate() {
        apply(&mut b, op);
        epoch.push(op);
        let last = matches!(op, Op::Flush) || i + 1 == log.len();
        each(b.clone(), i + 1 == log.len());
        for _ in 0..if last { 12 } else { 1 } {
            let mut some = kept.clone();
            for op in &epoch {
                match op {
                    _ if rng.below(2) == 0 => {}
                    // The header is one sector: it is there or not. Of
                    // others a part may be.
                    Op::Write(at, data) if *at != 0 && data.len() > 512 && rng.below(3) == 0 => {
                        apply(&mut some, &Op::Write(*at, data[..512 * (1 + rng.below(data.len() / 512))].to_vec()));
                    }
                    op => apply(&mut some, op),
                }
            }
            each(some, false);
        }
        if last {
            kept = b.clone();
            epoch.clear();
        }
    }
}

fn make(b: &Array, big: bool, copy: bool, convert: bool, save: bool) -> File<Array, System> {
    File::make(b.clone(), System, Make { big, copy, convert, save, now: 1 }).unwrap()
}

/// A file with some contents, `extra` bytes in one stream, open in a
/// transaction.
fn open_with(big: bool, copy: bool, extra: usize, seed: u64) -> (Array, D) {
    let b = Array::default();
    let mut d = Doc::new(make(&b, big, false, false, true), System, RW).unwrap();
    change(&mut d, &mut Rng(seed), 12);
    if extra != 0 {
        let (i, _) = d.create(ROOT, &w("large"), RW, Kind::Stream, 1).unwrap();
        d.write(i, 0, &pattern(extra, 1)).unwrap();
        d.release(i).unwrap();
    }
    d.release(ROOT).unwrap();
    drop(d);
    b.log();
    (b.clone(), open(&b, copy))
}

fn open(b: &Array, copy: bool) -> D {
    let f = if copy { File::open_copy(b.clone(), System) } else { File::open(b.clone(), System) };
    Doc::new(f.unwrap(), System, TR).unwrap()
}

#[test]
fn a_commit_that_ends_anywhere_leaves_the_old_or_the_new_state() {
    for (big, copy) in [(false, false), (false, true), (true, false), (true, true)] {
        for seed in 1..=8 {
            let (b, mut d) = open_with(big, copy, 0, seed * 7919);
            let mut rng = Rng(seed * 104_729);
            for _ in 0..4 {
                let start = b.bytes();
                let old = state(start.clone()).unwrap();
                change(&mut d, &mut rng, 5);
                assert_eq!(b.log().len(), 0, "written before the commit");
                let new = view(&mut d);
                d.commit(ROOT, 0).unwrap();
                assert!(state(b.bytes()).unwrap() == new && view(&mut d) == new);
                let (mut olds, mut news) = (0, 0);
                ends(&start, &b.log(), &mut rng, |some, last| {
                    let some = state(some).expect("a file that opens");
                    assert!(some == new || (some == old && !last));
                    if some == new { news += 1 } else { olds += 1 }
                });
                assert!(old == new || (olds > 0 && news > 0));
            }
        }
    }
}

/// The same with sectors that list the sectors of the table.
#[test]
fn a_commit_that_ends_anywhere_in_a_large_file() {
    for copy in [false, true] {
        let (b, mut d) = open_with(false, copy, 7 << 20, 5);
        let mut rng = Rng(3);
        for _ in 0..2 {
            let start = b.bytes();
            let old = state(start.clone()).unwrap();
            change(&mut d, &mut rng, 2);
            let i = d.open(ROOT, &w("large"), RW, Kind::Stream).unwrap();
            let end = d.size(i).unwrap();
            d.write(i, end - 5, &pattern(300_000, 8)).unwrap();
            d.release(i).unwrap();
            let new = view(&mut d);
            d.commit(ROOT, 0).unwrap();
            ends(&start, &b.log(), &mut rng, |some, last| {
                let some = state(some).expect("a file that opens");
                assert!(some == new || (some == old && !last));
            });
        }
    }
}

/// Each operation of a commit fails once, or the array from then on. The
/// file has the old state or the new one, the program still sees its
/// changes, and may commit them again or take them back.
#[test]
fn a_commit_that_fails_loses_nothing() {
    for (big, copy) in [(false, false), (false, true), (true, false), (true, true)] {
        for seed in 1..=4 {
            for for_good in [false, true] {
                for again in [false, true] {
                    let mut failed = 0;
                    for k in 0.. {
                        let (b, mut d) = open_with(big, copy, 0, seed * 7919);
                        let old = state(b.bytes()).unwrap();
                        change(&mut d, &mut Rng(seed * 104_729), 6);
                        let new = view(&mut d);
                        b.fail(Some(k), for_good);
                        let r = d.commit(ROOT, 0);
                        let on_disk = state(b.bytes()).unwrap();
                        assert!(view(&mut d) == new);
                        if r.is_ok() {
                            // At most the tidying up failed.
                            assert!(on_disk == new);
                            if b.0.borrow().good.is_some_and(|n| n > 0) {
                                break;
                            }
                            b.fail(None, false);
                        } else {
                            failed += 1;
                            assert_eq!(r, Err(hr::STG_E_WRITEFAULT));
                            assert!(on_disk == old || (for_good && on_disk == new), "operation {k}");
                            b.fail(None, false);
                        }
                        if again {
                            d.commit(ROOT, 0).unwrap();
                            assert!(state(b.bytes()).unwrap() == new && view(&mut d) == new);
                        } else if r.is_err() {
                            d.revert(ROOT).unwrap();
                            assert!(view(&mut d) == old);
                        }
                        // And on from there.
                        change(&mut d, &mut Rng(seed), 6);
                        let next = view(&mut d);
                        d.commit(ROOT, 0).unwrap();
                        assert!(state(b.bytes()).unwrap() == next && view(&mut d) == next);
                    }
                    assert!(failed > 5, "{failed}");
                }
            }
        }
    }
}

#[test]
fn a_full_disk_keeps_the_old_state() {
    for copy in [false, true] {
        let (b, mut d) = open_with(false, copy, 50_000, 11);
        let (start, old) = (b.bytes(), view(&mut d));
        let i = d.open(ROOT, &w("large"), RW, Kind::Stream).unwrap();
        d.write(i, 0, &pattern(50_000, 77)).unwrap();
        d.release(i).unwrap();
        let new = view(&mut d);
        for room in (0..45_000).step_by(1500) {
            b.0.borrow_mut().room = Some(start.len() + room);
            assert_eq!(d.commit(ROOT, 0), Err(hr::STG_E_MEDIUMFULL));
            // Free sectors in the file may have been written to.
            assert!(state(b.bytes()).unwrap() == old && b.bytes().len() == start.len() && view(&mut d) == new);
        }
        b.0.borrow_mut().room = None;
        d.commit(ROOT, 0).unwrap();
        assert!(state(b.bytes()).unwrap() == new);
    }
}

/// Two programs commit to one file in turn. Each keeps its own view; the
/// file is what was committed last, and `STGC_ONLYIFCURRENT` sees every
/// commit of the other.
#[test]
fn two_that_have_a_file_open() {
    for (big, seed) in [(false, 1), (false, 2), (false, 3), (true, 4), (true, 5)] {
        let (b, first) = open_with(big, true, 0, seed);
        let mut both = [first, open(&b, true)];
        let mut current = [true; 2];
        let mut rng = Rng(seed * 31);
        for _ in 0..40 {
            let who = rng.below(2);
            let start = b.bytes();
            let old = state(start.clone()).unwrap();
            let d = &mut both[who];
            let steps = 1 + rng.below(4);
            change(d, &mut rng, steps);
            // A change of its own in every round.
            let (i, _) = d.create(ROOT, &w("last"), RW | STGM_CREATE, Kind::Stream, 1).unwrap();
            d.write(i, 0, &rng.0.to_le_bytes()).unwrap();
            d.release(i).unwrap();
            let new = view(d);
            if !current[who] || rng.below(2) == 0 {
                let r = d.commit(ROOT, STGC_ONLYIFCURRENT);
                assert_eq!(r, if current[who] { Ok(()) } else { Err(hr::STG_E_NOTCURRENT) });
                if r.is_err() {
                    assert!(b.bytes() == start && view(d) == new);
                    if rng.below(2) == 0 {
                        continue;
                    }
                    d.commit(ROOT, 0).unwrap();
                }
            } else {
                d.commit(ROOT, 0).unwrap();
            }
            current = [who == 0, who == 1];
            assert!(state(b.bytes()).unwrap() == new && view(d) == new);
            ends(&start, &b.log(), &mut rng, |some, last| {
                let some = state(some).expect("a file that opens");
                assert!(some == new || (some == old && !last));
            });
            // The other one's view is of when it was opened, or last
            // committed.
            view(&mut both[1 - who]);
        }
    }
}

/// `STGM_CREATE` and `STGM_CONVERT` over a file: it is what it was until the
/// new one is saved, whatever it was.
#[test]
fn a_file_is_replaced_whole() {
    let mut rng = Rng(9);
    let (small, _) = open_with(false, true, 0, 77);
    let (large, _) = open_with(true, true, 90_000, 78);
    for old in [vec![], pattern(100, 1), pattern(5000, 2), pattern(300_000, 3), small.bytes(), large.bytes()] {
        for big in [false, true] {
            for (transacted, convert) in [(false, false), (false, true), (true, false), (true, true)] {
                let b = Array::of(old.clone());
                let mut d = if transacted {
                    let f = make(&b, big, convert || !big, convert, false);
                    let mut d = Doc::new(f, System, TR).unwrap();
                    let (i, _) = d.create(ROOT, &w("new"), RW, Kind::Stream, 1).unwrap();
                    d.write(i, 0, &pattern(6000, 8)).unwrap();
                    d.release(i).unwrap();
                    assert!(b.log().is_empty() && b.bytes() == old);
                    d.commit(ROOT, 0).unwrap();
                    d
                } else {
                    Doc::new(make(&b, big, false, convert, true), System, RW).unwrap()
                };
                let new = view(&mut d);
                assert_eq!(new.len(), usize::from(transacted) + usize::from(convert && !old.is_empty()));
                if convert && !old.is_empty() {
                    assert!(new["/CONTENTS"].as_ref() == Some(&old));
                }
                let was = state(old.clone());
                ends(&old, &b.log(), &mut rng, |some, last| {
                    let is = state(some.clone());
                    assert!(is.as_ref().is_ok_and(|s| *s == new) || (!last && is == was));
                    assert!(is.is_ok() || some.starts_with(&old));
                });
                // It is not much larger than what is in it.
                let data: usize = new.values().flatten().map(|v| v.len().next_multiple_of(4096)).sum();
                assert!(b.bytes().len() < data + data / 16 + 9 * 4096, "{} for {data}", b.bytes().len());
                // The new file goes on as any other.
                change(&mut d, &mut rng, 5);
                let next = view(&mut d);
                d.commit(ROOT, 0).unwrap();
                assert!(state(b.bytes()).unwrap() == next);
            }
        }
    }
}

#[test]
fn a_conversion_without_room_changes_nothing() {
    let old = pattern(40_000, 4);
    let b = Array::of(old.clone());
    let how = Make { big: false, copy: false, convert: true, save: true, now: 1 };
    for room in [40_000, 41_000, 60_000, 80_000, 82_000] {
        b.0.borrow_mut().room = Some(room);
        assert_eq!(File::make(b.clone(), System, how).map(|_| ()), Err(hr::STG_E_MEDIUMFULL));
        assert!(b.bytes() == old, "{room}");
    }
}

/// Direct mode writes data over the old data at once. The file opens all the
/// same whenever it ends, and what was not changed since the last commit is
/// there.
#[test]
fn direct_changes_that_end_anywhere_spare_the_rest() {
    for big in [false, true] {
        for seed in 1..=10 {
            let b = Array::default();
            let mut d = Doc::new(make(&b, big, false, false, true), System, RW).unwrap();
            let mut rng = Rng(seed * 65_537);
            change(&mut d, &mut rng, 15);
            for _ in 0..3 {
                d.commit(ROOT, 0).unwrap();
                b.log();
                let start = b.bytes();
                let old = state(start.clone()).unwrap();
                change(&mut d, &mut rng, 5);
                let new = view(&mut d);
                d.commit(ROOT, 0).unwrap();
                assert!(state(b.bytes()).unwrap() == new);
                ends(&start, &b.log(), &mut rng, |some, _| {
                    let some = state(some).expect("a file that opens");
                    assert!(some.keys().eq(old.keys()) || some.keys().eq(new.keys()));
                    for (name, data) in &old {
                        // Unchanged in the end is not untouched, but nearly
                        // always is; a write puts new bytes there.
                        if new.get(name) == Some(data) && some.contains_key(name) {
                            assert!(some[name] == *data, "{name}");
                        }
                    }
                });
            }
        }
    }
}

#[test]
fn a_direct_commit_that_fails_can_be_made_again() {
    for k in 0.. {
        let b = Array::default();
        let mut d = Doc::new(make(&b, false, false, false, true), System, RW).unwrap();
        change(&mut d, &mut Rng(5), 15);
        let new = view(&mut d);
        b.fail(Some(k), false);
        let r = d.commit(ROOT, 0);
        if r.is_ok() && b.0.borrow().good.is_some() {
            return;
        }
        assert!(state(b.bytes()).is_ok());
        b.fail(None, false);
        d.commit(ROOT, 0).unwrap();
        assert!(state(b.bytes()).unwrap() == new && view(&mut d) == new);
    }
}

/// `IRootStorage::SwitchToFile`: the old file keeps what was committed, and
/// nothing after.
#[test]
fn a_file_goes_on_in_another() {
    for (big, copy, mode) in [
        (false, false, TR),
        (false, true, TR),
        (true, false, TR),
        (true, true, TR),
        (false, false, RW),
        (true, false, RW),
    ] {
        let (a, mut d) = open_with(big, copy, 9000, 3);
        if mode == RW {
            d = Doc::new(File::open(a.clone(), System).unwrap(), System, RW).unwrap();
        }
        let mut rng = Rng(8);
        change(&mut d, &mut rng, 5);
        let new = view(&mut d);
        let n = Array::default();
        n.fail(Some(1), true);
        assert_eq!(d.switch_to(n), Err(hr::STG_E_WRITEFAULT));
        assert!(view(&mut d) == new);
        let committed = state(a.bytes()).unwrap();
        let b = Array::default();
        d.switch_to(b.clone()).unwrap();
        let old = a.bytes();
        assert!(state(b.bytes()).unwrap() == committed && view(&mut d) == new);
        d.commit(ROOT, 0).unwrap();
        assert!(state(b.bytes()).unwrap() == new);
        change(&mut d, &mut rng, 5);
        let next = view(&mut d);
        d.commit(ROOT, 0).unwrap();
        assert!(state(b.bytes()).unwrap() == next && view(&mut d) == next && a.bytes() == old);
    }
    // One that was never saved.
    for convert in [false, true] {
        let old = pattern(3000, 1);
        let a = Array::of(old.clone());
        let mut d = Doc::new(make(&a, false, true, convert, false), System, TR).unwrap();
        change(&mut d, &mut Rng(4), 5);
        let new = view(&mut d);
        let b = Array::default();
        b.fail(Some(1), true);
        assert_eq!(d.switch_to(b.clone()), Err(hr::STG_E_WRITEFAULT));
        assert!(view(&mut d) == new);
        let b = Array::default();
        d.switch_to(b.clone()).unwrap();
        assert_eq!(state(b.bytes()).unwrap().len(), usize::from(convert));
        d.commit(ROOT, 0).unwrap();
        assert!(state(b.bytes()).unwrap() == new && a.bytes() == old);
    }
}

/// Many streams that claim the same sectors take no more memory than the
/// file has.
#[test]
fn streams_that_share_sectors_are_damage() {
    let b = Array::default();
    let mut f = make(&b, false, false, false, true);
    for i in 0..40 {
        let m = crate::cfb::Meta::new(Name::raw(&w(&format!("s{i:02}"))).unwrap(), Kind::Stream, 0);
        let id = f.add(0, m).unwrap();
        f.write(id, 0, &pattern(if i == 0 { 60_000 } else { 5000 }, i)).unwrap();
    }
    f.flush(false).unwrap();
    let mut bytes = b.bytes();
    // Every entry gets the first one's start and size.
    let at: Vec<usize> = (0..bytes.len() - 128)
        .step_by(128)
        .filter(|&i| bytes[i] == b's' && bytes[i + 1] == 0 && bytes[i + 64] == 8 && bytes[i + 66] == 2)
        .collect();
    assert_eq!(at.len(), 40);
    let first = at.iter().find(|&&i| bytes[i..i + 6] == *b"s\x000\x000\0").unwrap();
    let place: Vec<u8> = bytes[first + 116..first + 128].to_vec();
    for i in at {
        bytes[i + 116..i + 128].copy_from_slice(&place);
    }
    let mut f = File::open(Mem::of(bytes), System).unwrap();
    let mut buf = [0; 10];
    let ids = f.children(0).to_vec();
    let bad = ids.iter().filter(|&&id| f.read(id, 0, &mut buf).is_err()).count();
    assert!(bad >= 35, "{bad}");
}

/// Consolidating moves sectors; a write that fails there leaves the file
/// saved, and no sector that nothing uses and is not free.
#[test]
fn a_move_that_fails_loses_no_sector() {
    for (big, copy) in [(false, false), (false, true), (true, false), (true, true)] {
        for k in 0.. {
            let (b, mut d) = open_with(big, copy, 200_000, 21);
            let mut rng = Rng(5);
            let i = d.open(ROOT, &w("large"), RW, Kind::Stream).unwrap();
            d.set_size(i, 10_000).unwrap();
            d.release(i).unwrap();
            d.commit(ROOT, 0).unwrap();
            // At the end of the file, after what is free now.
            change(&mut d, &mut rng, 10);
            let new = view(&mut d);
            b.fail(Some(k), false);
            let r = d.commit(ROOT, STGC_CONSOLIDATE);
            let done = b.0.borrow().good.is_some();
            b.fail(None, false);
            assert!(view(&mut d) == new);
            if r.is_ok() {
                assert!(state(b.bytes()).unwrap() == new);
            }
            change(&mut d, &mut rng, 3);
            let next = view(&mut d);
            d.commit(ROOT, 0).unwrap();
            let mut f = File::open(Mem::of(b.bytes()), System).unwrap();
            f.audit();
            assert!(whole(&mut f) == next, "operation {k}");
            if done {
                assert!(k > 20, "{k}");
                break;
            }
        }
    }
}

/// `STGC_CONSOLIDATE`, and what it writes that ends anywhere.
#[test]
fn a_file_with_free_sectors_becomes_small() {
    for (big, copy) in [(false, false), (false, true), (true, false), (true, true)] {
        let (b, mut d) = open_with(big, copy, 7 << 20, 21);
        let mut rng = Rng(5);
        change(&mut d, &mut rng, 10);
        let i = d.open(ROOT, &w("large"), RW, Kind::Stream).unwrap();
        d.set_size(i, 100_000).unwrap();
        d.release(i).unwrap();
        d.commit(ROOT, 0).unwrap();
        // At the end of the file, after what is free now.
        change(&mut d, &mut rng, 10);
        let new = view(&mut d);
        let (start, old) = (b.bytes(), state(b.bytes()).unwrap());
        b.log();
        d.commit(ROOT, STGC_CONSOLIDATE).unwrap();
        let now = b.bytes().len();
        assert!(now < 400_000, "{big} {copy} {} {now}", start.len());
        ends(&start, &b.log(), &mut rng, |some, last| {
            let some = state(some).expect("a file that opens");
            assert!(some == new || (some == old && !last));
        });
        assert!(view(&mut d) == new);
        change(&mut d, &mut rng, 5);
        let next = view(&mut d);
        d.commit(ROOT, 0).unwrap();
        assert!(state(b.bytes()).unwrap() == next);
    }
}

#[test]
fn a_reader_of_a_shared_file_keeps_what_it_opened() {
    let (b, mut d) = open_with(false, true, 20_000, 6);
    let mut r = Doc::new(
        File::open_copy(b.clone(), System).unwrap(),
        System,
        STGM_READ | STGM_TRANSACTED | STGM_SHARE_DENY_NONE,
    )
    .unwrap();
    let old = view(&mut r);
    let mut rng = Rng(12);
    for _ in 0..10 {
        change(&mut d, &mut rng, 5);
        d.commit(ROOT, 0).unwrap();
        assert!(view(&mut r) == old);
    }
    assert_eq!(b.bytes().len() % 512, 0);
    let i = r.open(ROOT, &w("large"), RD, Kind::Stream);
    assert!(i.is_ok());
}
