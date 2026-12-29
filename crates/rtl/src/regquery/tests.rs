extern crate std;

use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

use super::*;
use crate::mem::{Word, testing::Fake};

type Values = Vec<(&'static str, u32, Vec<u8>)>;

/// An entry of a table: whether it has a routine, its flags, name, context and
/// default.
type Row<'a> = (bool, u32, &'a str, u64, u32, &'a [u8]);

/// A registry of a top key (1) and one subkey "sub" (2), and a routine that
/// writes down its calls.
struct World<P> {
    m: Fake<P>,
    keys: [Values; 2],
    open: Vec<u64>,
    calls: Vec<String>,
    answer: NtStatus,
}

macro_rules! forward {
    ($($name:ident(&self $(, $a:ident: $t:ty)*) $(-> $r:ty)?;)* | $($name2:ident(&mut self $(, $a2:ident: $t2:ty)*) $(-> $r2:ty)?;)*) => {
        $(fn $name(&self $(, $a: $t)*) $(-> $r)? { self.m.$name($($a),*) })*
        $(fn $name2(&mut self $(, $a2: $t2)*) $(-> $r2)? { self.m.$name2($($a2),*) })*
    };
}

impl<P: Word> Memory for World<P> {
    type Ptr = P;
    forward! {
        read_u8(&self, at: u64) -> u8;
        read_u16(&self, at: u64) -> u16;
        read_u32(&self, at: u64) -> u32;
        read_u64(&self, at: u64) -> u64;
        |
        write_u8(&mut self, at: u64, v: u8);
        write_u16(&mut self, at: u64, v: u16);
        write_u32(&mut self, at: u64, v: u32);
        write_u64(&mut self, at: u64, v: u64);
        copy(&mut self, dst: u64, src: u64, len: u64);
        fill(&mut self, at: u64, len: u64, byte: u8);
    }
}

impl<P: Word> Heap for World<P> {
    fn allocate(&mut self, len: u64) -> u64 {
        self.m.allocate(len)
    }
    fn free(&mut self, at: u64) {
        self.m.free(at)
    }
}

fn bytes(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

impl<P: Word> World<P> {
    fn new() -> World<P> {
        let top = vec![
            ("text", SZ, bytes("lathe\0")),
            ("open", SZ, bytes("mill")),
            ("path", EXPAND_SZ, bytes("%D%\\x\0")),
            ("list", MULTI_SZ, bytes("a\0bc\0\0")),
            ("count", 4, vec![1, 2, 3, 4]),
            ("blob", 3, (0..10).collect()),
        ];
        let sub = vec![("one", SZ, bytes("1\0")), ("two", SZ, bytes("2\0"))];
        World { m: Fake::default(), keys: [top, sub], open: vec![], calls: vec![], answer: NtStatus::SUCCESS }
    }

    fn put(&mut self, bytes: &[u8]) -> u64 {
        let at = self.m.alloc(bytes.len() as u64);
        self.m.at_mut(at, bytes.len() as u64).copy_from_slice(bytes);
        at
    }

    fn text(&self, at: At<u16>, len: u32) -> String {
        let units: Vec<u16> = (0..len / 2).map(|i| self.get(at.add(u64::from(i)))).collect();
        String::from_utf16(&units).unwrap()
    }

    fn string(&self, at: At<u16>) -> String {
        self.text(at, text_len(self, at, u32::MAX) - 2)
    }

    /// Run a table of `(routine, flags, name, context, default)`.
    fn query(&mut self, entries: &[Row<'_>]) -> Result<(), NtStatus> {
        let size = size_of::<Entry<P>>() as u64;
        let table = self.m.alloc(size * (entries.len() as u64 + 1));
        self.m.fill(table, size * (entries.len() as u64 + 1), 0);
        for (i, &(routine, flags, name, context, kind, default)) in entries.iter().enumerate() {
            let at = table + i as u64 * size;
            let name = if name.is_empty() { 0 } else { self.put(&bytes(&format!("{name}\0"))) };
            let data = self.put(default);
            self.m.set_ptr(field!(at, Entry<P>, query_routine), u64::from(routine));
            self.m.set(field!(at, Entry<P>, flags), flags);
            self.m.set_ptr(field!(at, Entry<P>, name), name);
            self.m.set_ptr(field!(at, Entry<P>, entry_context), context);
            self.m.set(field!(at, Entry<P>, default_type), kind);
            self.m.set_ptr(field!(at, Entry<P>, default_data), data);
        }
        self.calls.clear();
        let held = self.m.blocks.len();
        let r = run(self, 1, At::new(table), At::new(7), At::new(0));
        assert_eq!(self.open, [], "a key left open");
        // Only a string without a buffer keeps a block.
        assert!(self.m.blocks.len() <= held + 1);
        r
    }
}

impl<P: Word> Registry for World<P> {
    type Key = u64;

    fn open(&mut self, key: u64, path: At<u16>) -> Result<u64, NtStatus> {
        assert_eq!(key, 1);
        if self.string(path) != "sub" {
            return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
        }
        self.open.push(2);
        Ok(2)
    }

    fn close(&mut self, key: u64) {
        assert_eq!(self.open.pop(), Some(key));
    }

    fn query(&mut self, key: u64, which: Which, info: At<FullInformation>, room: u32) -> (NtStatus, u32) {
        let info = info.addr();
        let values = &self.keys[key as usize - 1];
        let found = match which {
            Which::Named(name) => {
                let name = self.string(name);
                values.iter().find(|v| v.0 == name).ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)
            }
            Which::At(i) => values.get(i as usize).ok_or(NtStatus::NO_MORE_ENTRIES),
        };
        let (name, kind, data) = match found {
            Ok(v) => v.clone(),
            Err(s) => return (s, 0),
        };
        let name = bytes(name);
        let need = 20 + name.len() + data.len();
        if room < need as u32 {
            return (NtStatus::BUFFER_OVERFLOW, need as u32);
        }
        for (i, v) in [0, kind, 20 + name.len() as u32, data.len() as u32, name.len() as u32].into_iter().enumerate() {
            self.set(At::<u32>::new(info).add(i as u64), v);
        }
        self.m.at_mut(info + 20, name.len() as u64).copy_from_slice(&name);
        self.m.at_mut(info + 20 + name.len() as u64, data.len() as u64).copy_from_slice(&data);
        (NtStatus::SUCCESS, need as u32)
    }

    fn delete(&mut self, key: u64, name: At<u16>) -> NtStatus {
        let name = self.string(name);
        self.keys[key as usize - 1].retain(|v| v.0 != name);
        NtStatus::SUCCESS
    }

    fn expand(&mut self, _: At<u16>, text: At<u16>, len: u32) -> Result<(At<u16>, u32), NtStatus> {
        let text = bytes(&self.text(text, len).replace("%D%", "drive"));
        let at = self.allocate(text.len() as u64);
        self.m.at_mut(at, text.len() as u64).copy_from_slice(&text);
        Ok((At::new(at), text.len() as u32))
    }

    fn call(&mut self, _: At<Routine>, value: Value, contexts: [At<Context>; 2]) -> NtStatus {
        assert_eq!(contexts[0].addr(), 7);
        let Value { name, kind, at, len } = value;
        let name = if name.is_null() { "-".into() } else { self.string(name) };
        let value = match kind {
            SZ | EXPAND_SZ => self.text(at.cast(), len).trim_end_matches('\0').into(),
            _ => format!("{len}"),
        };
        self.calls.push(format!("{name} {kind} {value} {}", contexts[1].addr()));
        self.answer
    }

    fn give(&mut self, at: u64) {
        assert!(self.m.blocks.contains(&at), "no block");
    }
}

const NO: &[u8] = &[];

fn both(f32: fn(World<u32>), f64: fn(World<u64>)) {
    f32(World::new());
    f64(World::new());
}

fn routines<P: Word>(mut w: World<P>) {
    w.query(&[(true, 0, "text", 3, 0, NO), (true, 0, "gone", 0, 0, NO), (true, 0, "path", 0, 0, NO)]).unwrap();
    assert_eq!(w.calls, ["text 1 lathe 3", "path 1 drive\\x 0"]);
    w.query(&[(true, 0, "list", 0, 0, NO), (true, NOEXPAND, "list", 0, 0, NO), (true, NOEXPAND, "path", 0, 0, NO)])
        .unwrap();
    assert_eq!(w.calls, ["list 1 a 0", "list 1 bc 0", "list 7 14 0", "path 2 %D%\\x 0"]);
    w.query(&[(true, 0, "", 0, 0, NO)]).unwrap();
    assert_eq!(w.calls.len(), 7, "every value, the list's strings apart");
    w.query(&[(true, NOVALUE, "", 5, 0, NO), (true, NOVALUE, "gone", 5, 0, NO)]).unwrap();
    assert_eq!(w.calls, ["- 0 0 5", "gone 0 0 5"]);
}

fn defaults<P: Word>(mut w: World<P>) {
    w.query(&[(true, 0, "gone", 0, SZ, &bytes("def\0")), (true, 0, "gone", 0, MULTI_SZ, &bytes("a\0b\0\0"))]).unwrap();
    assert_eq!(w.calls, ["gone 1 def 0", "gone 1 a 0", "gone 1 b 0"]);
    w.query(&[
        (true, REQUIRED, "gone", 0, SZ, &bytes("def\0")),
        (true, NOEXPAND, "gone", 0, MULTI_SZ, &bytes("a\0\0")),
    ])
    .unwrap();
    assert_eq!(w.calls, ["gone 1 def 0", "gone 7 6 0"]);
    let missing = Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    for flags in [REQUIRED, SUBKEY, REQUIRED | SUBKEY] {
        assert_eq!(w.query(&[(true, flags, "gone", 0, 0, NO)]), missing);
    }
}

fn subkeys<P: Word>(mut w: World<P>) {
    w.query(&[
        (false, SUBKEY, "sub", 0, 0, NO),
        (true, 0, "one", 0, 0, NO),
        (true, 0, "text", 0, SZ, &bytes("def\0")),
        (true, TOPKEY, "text", 0, 0, NO),
        (true, SUBKEY, "sub", 0, 0, NO),
        // The end of the table.
        (false, 0, "text", 0, 0, NO),
        (true, TOPKEY, "text", 0, 0, NO),
    ])
    .unwrap();
    assert_eq!(w.calls, ["one 1 1 0", "text 1 def 0", "text 1 lathe 0", "one 1 1 0", "two 1 2 0"]);
}

fn answers<P: Word>(mut w: World<P>) {
    let two = [(true, 0, "text", 0, 0, NO), (true, 0, "count", 0, 0, NO)];
    w.answer = NtStatus::BUFFER_TOO_SMALL;
    assert_eq!((w.query(&two), w.calls.len()), (Ok(()), 2));
    w.answer = NtStatus::UNSUCCESSFUL;
    assert_eq!((w.query(&two), w.calls.len()), (Err(NtStatus::UNSUCCESSFUL), 1));
    let bad = Err(NtStatus::INVALID_PARAMETER);
    assert_eq!(w.query(&[(false, DIRECT, "", 0, 0, NO)]), bad);
    assert_eq!(w.query(&[(true, DIRECT, "text", 0, 0, NO)]), bad);
    assert_eq!(w.query(&[(true, SUBKEY, "", 0, 0, NO)]), bad);
}

fn deletes<P: Word>(mut w: World<P>) {
    w.query(&[(true, DELETE, "text", 0, 0, NO), (true, SUBKEY | DELETE, "sub", 0, 0, NO)]).unwrap();
    assert_eq!(w.calls, ["text 1 lathe 0", "one 1 1 0", "two 1 2 0"]);
    assert_eq!((w.keys[0].len(), w.keys[1].len()), (5, 0));
}

/// A `UNICODE_STRING` over `room` bytes, or without a buffer.
fn target<P: Word>(w: &mut World<P>, room: u64) -> u64 {
    let at = w.m.alloc(2 * P::BYTES);
    w.m.fill(at, 2 * P::BYTES, 0);
    if room != 0 {
        let buffer = w.m.alloc(room);
        w.m.set_ptr(At::new(at + P::BYTES), buffer);
        w.set(At::<u16>::new(at).add(1), room as u16);
    }
    at
}

fn direct<P: Word>(mut w: World<P>) {
    let at = target(&mut w, 12);
    let text = |w: &World<P>, at: u64| w.string(At::new(w.m.ptr(At::new(at + P::BYTES))));
    let one = |w: &mut World<P>, name: &str, to: u64, flags: u32, kind: u32| {
        w.query(&[(false, DIRECT | flags, name, to, kind, NO)])
    };
    one(&mut w, "text", at, 0, 0).unwrap();
    assert_eq!((text(&w, at).as_str(), w.read_u16(at)), ("lathe", 10));
    one(&mut w, "open", at, 0, 0).unwrap();
    assert_eq!((text(&w, at).as_str(), w.read_u16(at)), ("mill", 8));
    one(&mut w, "path", at, 0, 0).unwrap();
    assert_eq!((text(&w, at).as_str(), w.read_u16(at)), ("mill", 8), "a short buffer is left alone");
    assert_eq!(one(&mut w, "list", at, 0, 0), Err(NtStatus::INVALID_PARAMETER));
    one(&mut w, "list", at, NOEXPAND, 0).unwrap();
    assert_eq!(w.read_u16(at), 10, "the strings and their terminators");
    let empty = target(&mut w, 0);
    one(&mut w, "path", empty, 0, 0).unwrap();
    assert_eq!((text(&w, empty).as_str(), w.get(At::<u16>::new(empty).add(1))), ("drive\\x", 16));

    let number = w.m.alloc(4);
    one(&mut w, "count", number, TYPECHECK, 4 << 24).unwrap();
    assert_eq!(w.read_u32(number), 0x0403_0201);
    assert_eq!(one(&mut w, "text", number, TYPECHECK, 4 << 24), Err(NtStatus::OBJECT_TYPE_MISMATCH));

    let buffer = w.m.alloc(18);
    w.write_u32(buffer, 18);
    one(&mut w, "blob", buffer, 0, 0).unwrap();
    assert_eq!(
        (w.read_u32(buffer), w.get(At::<u32>::new(buffer).add(1)), w.get(At::<u8>::new(buffer).add(17))),
        (10, 3, 9)
    );
    w.write_u32(buffer, 17);
    one(&mut w, "blob", buffer, 0, 0).unwrap();
    assert_eq!(w.read_u32(buffer), 17);
    w.write_u32(buffer, -10i32 as u32);
    one(&mut w, "blob", buffer, 0, 0).unwrap();
    assert_eq!((w.read_u8(buffer), w.get(At::<u8>::new(buffer).add(9))), (0, 9));
    w.write_u32(buffer, -9i32 as u32);
    one(&mut w, "blob", buffer, 0, 0).unwrap();
    assert_eq!(w.read_u32(buffer), -9i32 as u32);
}

/// A given default is read to its length and no further.
fn unended<P: Word>(mut w: World<P>) {
    let list = bytes("a\0bc");
    let at = w.put(&list);
    let list = Data { name: At::new(0), kind: MULTI_SZ, at: At::new(at), len: list.len() as u32, stored: false };
    assert_eq!(text_len(&w, list.at.cast(), 2), 2);
    assert_eq!(text_len(&w, list.at.add(4).cast(), 4), 4);
    let e = Step {
        routine: At::new(1),
        flags: 0,
        name: At::new(0),
        context: At::new(0),
        default_type: 0,
        default_data: At::new(0),
        default_length: 0,
    };
    Query { context: At::new(7), environment: At::new(0) }.deliver(&mut w, &e, list).unwrap();
    assert_eq!(w.calls, ["- 1 a 0", "- 1 bc 0"]);
}

fn no_memory<P: Word>(mut w: World<P>) {
    w.m.fail_after = Some(0);
    assert_eq!(w.query(&[(true, 0, "text", 0, 0, NO)]), Err(NtStatus::NO_MEMORY));
}

fn long_values<P: Word>(mut w: World<P>) {
    let long = "z".repeat(700);
    w.keys[0].push(("long", SZ, bytes(&format!("{long}\0"))));
    w.query(&[(true, 0, "long", 0, 0, NO)]).unwrap();
    assert_eq!(w.calls, [format!("long 1 {long} 0")]);
}

fn options<P: Word>(mut w: World<P>) {
    w.keys[0].push(("hex", SZ, bytes("0x20\0")));
    let (buffer, returned) = (w.m.alloc(16), w.m.alloc(4));
    let mut ask = |name: &str, want, room| {
        let name = w.put(&bytes(&format!("{name}\0")));
        let r = option(&mut w, 1, At::new(name), want, At::new(buffer), room, At::new(returned));
        assert!(w.m.blocks.is_empty());
        (r, w.read_u32(returned), w.read_u32(buffer))
    };
    assert_eq!(ask("count", 4, 4), (Ok(()), 4, 0x0403_0201));
    assert_eq!(ask("hex", 4, 4), (Ok(()), 4, 0x20));
    assert_eq!(ask("blob", 0, 10), (Ok(()), 10, 0x0302_0100));
    let short = Err(NtStatus::BUFFER_OVERFLOW);
    assert_eq!((ask("blob", 3, 9).0, ask("hex", 4, 3).0, ask("hex", 4, 3).1), (short, short, 4));
    assert_eq!(ask("text", 3, 16).0, Err(NtStatus::OBJECT_TYPE_MISMATCH));
    assert_eq!(ask("gone", 0, 16).0, Err(NtStatus::OBJECT_NAME_NOT_FOUND));
}

fn fallbacks<P: Word>(mut w: World<P>) {
    let to = Target {
        buffer: At::new(w.m.alloc(16)),
        room: 12,
        kind: At::new(w.m.alloc(4)),
        returned: At::new(w.m.alloc(4)),
    };
    let mut ask = |name: &str, keys, room| {
        let name = w.put(&bytes(&format!("{name}\0")));
        let r = with_fallback(&mut w, keys, At::new(name), Target { room, ..to });
        (r, w.get(to.kind), w.get(to.returned))
    };
    assert_eq!(ask("one", [Some(1), Some(2)], 12), (Ok(()), SZ, 4));
    assert_eq!(ask("blob", [Some(1), Some(2)], 12), (Ok(()), 3, 10));
    assert_eq!(ask("blob", [None, Some(1)], 9), (Err(NtStatus::BUFFER_OVERFLOW), 3, 10));
    let missing = Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!((ask("blob", [Some(2), None], 12).0, ask("blob", [None, None], 12).0), (missing, missing));
}

#[test]
fn every_rule_in_both_widths() {
    both(routines, routines);
    both(defaults, defaults);
    both(subkeys, subkeys);
    both(answers, answers);
    both(deletes, deletes);
    both(direct, direct);
    both(unended, unended);
    both(no_memory, no_memory);
    both(long_values, long_values);
    both(options, options);
    both(fallbacks, fallbacks);
}

#[test]
fn places() {
    assert_eq!(place(ABSOLUTE), Ok(""));
    assert_eq!(place(USER | OPTIONAL), Ok(""));
    assert_eq!(place(4), Ok(r"\Registry\Machine\Hardware\DeviceMap"));
    assert_eq!(place(6), Err(NtStatus::INVALID_PARAMETER));
}
