//! ntdll's registry helpers (`RtlQueryRegistryValues` and its kin, D1277)
//! over a [`Registry`]: the paths of the `RTL_REGISTRY_*` places, the query
//! table, and the forms a value takes in a caller's buffer.
//!
//! The rules are Learn's (wdm.h, "RtlQueryRegistryValues") and those of
//! native run 51923981536 (D1400), which has: a `REG_EXPAND_SZ` value is a
//! `REG_SZ` one once expanded; a missing subkey or `OPTIONAL` key is an error;
//! `REQUIRED` does not keep a default from being used; an entry without a
//! routine, `SUBKEY` or `DIRECT` is no error. *Inferred*: that such an entry
//! ends the table, and that a routine in a `SUBKEY` entry gets that key's
//! values. A call that reads a user's hive with `DIRECT` but not `TYPECHECK`
//! raises an exception on Windows; here it is answered.

use nt_types::NtStatus;
use nt_types::registry::value_type::{DWORD, EXPAND_SZ, MULTI_SZ, NONE, SZ};

use crate::field;
use crate::mem::{At, Heap, Memory};

/// `RTL_REGISTRY_*`.
pub const ABSOLUTE: u32 = 0;
pub const USER: u32 = 5;
pub const HANDLE: u32 = 0x4000_0000;
pub const OPTIONAL: u32 = 0x8000_0000;

/// `RTL_QUERY_REGISTRY_*`.
const SUBKEY: u32 = 0x1;
const TOPKEY: u32 = 0x2;
const REQUIRED: u32 = 0x4;
const NOVALUE: u32 = 0x8;
const NOEXPAND: u32 = 0x10;
const DIRECT: u32 = 0x20;
const DELETE: u32 = 0x40;
const TYPECHECK: u32 = 0x100;

/// The key each `RelativeTo` stands for, without the modifiers; the user's
/// is not a fixed one.
pub fn place(relative: u32) -> Result<&'static str, NtStatus> {
    Ok(match relative & !(HANDLE | OPTIONAL) {
        ABSOLUTE | USER => "",
        1 => r"\Registry\Machine\System\CurrentControlSet\Services",
        2 => r"\Registry\Machine\System\CurrentControlSet\Control",
        3 => r"\Registry\Machine\Software\Microsoft\Windows NT\CurrentVersion",
        4 => r"\Registry\Machine\Hardware\DeviceMap",
        _ => return Err(NtStatus::INVALID_PARAMETER),
    })
}

/// `RTL_QUERY_REGISTRY_TABLE`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Entry<P> {
    pub query_routine: P,
    pub flags: u32,
    pub name: P,
    pub entry_context: P,
    pub default_type: u32,
    pub default_data: P,
    pub default_length: u32,
}

const _: () = assert!(size_of::<Entry<u64>>() == 56 && size_of::<Entry<u32>>() == 28);

/// `KEY_VALUE_FULL_INFORMATION`, without its name.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct FullInformation {
    pub title_index: u32,
    pub kind: u32,
    pub data_offset: u32,
    pub data_length: u32,
    pub name_length: u32,
}

/// A `PRTL_QUERY_REGISTRY_ROUTINE`'s code.
#[derive(Debug)]
pub enum Routine {}

/// What a program has at a context: with `DIRECT`, the buffer of a value.
#[derive(Debug)]
pub enum Context {}

/// A value of a key: by its NUL-terminated name, or by its index.
#[derive(Clone, Copy, Debug)]
pub enum Which {
    Named(At<u16>),
    At(u32),
}

/// The registry, and the caller's side, of a query.
///
/// A call may end in the middle, by an exception of the program's memory or of its
/// routine. The registry has the keys it opened and the blocks it made, and closes and
/// frees then what [`close`](Self::close) and `free` have not (D1429).
pub trait Registry: Heap {
    /// An open key.
    type Key: Copy + PartialEq;
    /// Open the key named by the NUL-terminated path at `path` under `key`.
    fn open(&mut self, key: Self::Key, path: At<u16>) -> Result<Self::Key, NtStatus>;
    fn close(&mut self, key: Self::Key);
    /// The value's `KEY_VALUE_FULL_INFORMATION` into `room` bytes at `info`;
    /// the bytes it takes.
    fn query(&mut self, key: Self::Key, which: Which, info: At<FullInformation>, room: u32) -> (NtStatus, u32);
    fn delete(&mut self, key: Self::Key, name: At<u16>) -> NtStatus;
    /// The text of `len` bytes at `text` with the variables of `environment`
    /// in place, terminated, in a new block; its bytes.
    fn expand(&mut self, environment: At<u16>, text: At<u16>, len: u32) -> Result<(At<u16>, u32), NtStatus>;
    /// Call a `QueryRoutine`.
    fn call(&mut self, routine: At<Routine>, value: Value, contexts: [At<Context>; 2]) -> NtStatus;
    /// The program has the block at `at` from now on.
    fn give(&mut self, at: u64);
}

/// A value for a routine.
#[derive(Clone, Copy, Debug)]
pub struct Value {
    pub name: At<u16>,
    pub kind: u32,
    pub at: At<u8>,
    pub len: u32,
}

/// A value's data, or a default's.
#[derive(Clone, Copy, Debug)]
struct Data {
    name: At<u16>,
    kind: u32,
    at: At<u8>,
    len: u32,
    /// The registry's, and two bytes of 0 follow it.
    stored: bool,
}

/// Read a value into a new block: a terminator follows its data, and its
/// name is terminated.
fn read<R: Registry>(r: &mut R, key: R::Key, which: Which) -> Result<(u64, Data), NtStatus> {
    let mut room = 256;
    loop {
        // The information, two bytes of terminator, the name and its own.
        let block = r.allocate(2 * u64::from(room) + 8);
        if block == 0 {
            return Err(NtStatus::NO_MEMORY);
        }
        let (status, need) = r.query(key, which, At::new(block), room);
        if status == NtStatus::SUCCESS {
            let get = |f: At<u32>| r.get(f);
            let name_len = u64::from(get(field!(block, FullInformation, name_length)));
            let data = Data {
                name: At::new((block + u64::from(room) + 3) & !1),
                kind: get(field!(block, FullInformation, kind)),
                at: At::new(block + u64::from(get(field!(block, FullInformation, data_offset)))),
                len: get(field!(block, FullInformation, data_length)),
                stored: true,
            };
            r.copy(data.name.addr(), block + size_of::<FullInformation>() as u64, name_len);
            return Ok((block, data));
        }
        r.free(block);
        let short = status == NtStatus::BUFFER_OVERFLOW || status == NtStatus::BUFFER_TOO_SMALL;
        if !short || need <= room {
            return Err(status);
        }
        room = need;
    }
}

fn is_text(kind: u32) -> bool {
    matches!(kind, SZ | EXPAND_SZ | MULTI_SZ)
}

/// The bytes of the NUL-terminated text at `at`, with its terminator: `room` at most,
/// and nothing behind them is read.
fn text_len<M: Memory>(m: &M, at: At<u16>, room: u32) -> u32 {
    let units = (0..u64::from(room / 2)).take_while(|&i| m.get(at.add(i)) != 0).count();
    (2 * units as u32).saturating_add(2).min(room)
}

/// Is there no text at `n` bytes into the list at `list`?
fn ends<M: Memory>(m: &M, list: At<u8>, n: u32) -> bool {
    m.get(list.add(n.into()).cast::<u16>()) == 0
}

/// The default a table entry gives: Learn has a string's length counted
/// when it is 0.
fn default<M: Memory>(m: &M, e: &Step) -> Option<Data> {
    let kind = e.default_type & 0xFF;
    let at = e.default_data;
    let len = match (e.default_length, kind) {
        (0, SZ | EXPAND_SZ) => text_len(m, at.cast(), u32::MAX),
        (0, MULTI_SZ) => {
            let mut n = 0;
            while !ends(m, at, n) {
                n += text_len(m, at.add(n.into()).cast(), u32::MAX);
            }
            n + 2
        }
        (n, _) => n,
    };
    (kind != NONE).then_some(Data { name: e.name, kind, at, len, stored: false })
}

/// `UNICODE_STRING`.
#[derive(Clone, Copy)]
#[repr(C)]
struct Counted<P> {
    length: u16,
    maximum_length: u16,
    buffer: P,
}

/// Store a value in the buffer an entry's `EntryContext` points to.
fn store<R: Registry>(m: &mut R, to: At<Context>, d: Data) -> Result<(), NtStatus> {
    if is_text(d.kind) {
        // An initialized `UNICODE_STRING`; without a buffer it gets one.
        let buffer_at = field!(to.addr(), Counted<R::Ptr>, buffer);
        let room_at = field!(to.addr(), Counted<R::Ptr>, maximum_length);
        let room = u32::from(m.get(room_at));
        // The terminator is stored but not counted; a value may lack it.
        let units = u64::from(d.len / 2);
        let ended = units != 0 && m.get(d.at.cast::<u16>().add(units - 1)) == 0;
        let length = 2 * (units as u32 - u32::from(ended));
        let need = length + 2;
        if need > 0xFFFE {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        let mut buffer = m.ptr(buffer_at);
        let new = buffer == 0;
        if new {
            buffer = m.allocate(need.into());
            if buffer == 0 {
                return Err(NtStatus::NO_MEMORY);
            }
        } else if room < need {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        m.copy(buffer, d.at.addr(), length.into());
        m.set(At::<u16>::new(buffer).add(u64::from(length) / 2), 0);
        m.set(field!(to.addr(), Counted<R::Ptr>, length), length as u16);
        if new {
            m.set(room_at, need as u16);
            m.set_ptr(buffer_at, buffer);
            m.give(buffer);
        }
        return Ok(());
    }
    if d.len <= 4 {
        m.copy(to.addr(), d.at.addr(), d.len.into());
        return Ok(());
    }
    let head_at = to.cast::<u32>();
    let size = m.get(head_at) as i32;
    let (head, room) = (if size < 0 { 0 } else { 8 }, size.unsigned_abs());
    if room < d.len.saturating_add(head) {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    if head != 0 {
        m.set(head_at, d.len);
        m.set(head_at.add(1), d.kind);
    }
    m.copy(to.addr() + u64::from(head), d.at.addr(), d.len.into());
    Ok(())
}

/// The caller's side of one query.
struct Query {
    context: At<Context>,
    environment: At<u16>,
}

impl Query {
    /// Hand a value to the entry's routine or buffer.
    fn deliver<R: Registry>(&self, r: &mut R, e: &Step, d: Data) -> Result<(), NtStatus> {
        if e.flags & NOEXPAND == 0 && d.kind == EXPAND_SZ {
            let (block, len) = r.expand(self.environment, d.at.cast(), d.len)?;
            let done = self.give(r, e, Data { kind: SZ, at: block.cast(), len, ..d });
            r.free(block.addr());
            return done;
        }
        if e.flags & NOEXPAND == 0 && d.kind == MULTI_SZ {
            if e.flags & DIRECT != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let mut n = 0;
            while n + 1 < d.len && !ends(r, d.at, n) {
                let at = d.at.add(n.into());
                let len = text_len(r, at.cast(), d.len - n);
                self.give(r, e, Data { kind: SZ, at, len, ..d })?;
                n += len;
            }
            return Ok(());
        }
        self.give(r, e, d)
    }

    fn give<R: Registry>(&self, r: &mut R, e: &Step, d: Data) -> Result<(), NtStatus> {
        let done = if e.flags & DIRECT != 0 {
            store(r, e.context, d)
        } else {
            // The run has a list's length with one more terminator.
            let len = d.len + if d.stored && d.kind == MULTI_SZ { 2 } else { 0 };
            let value = Value { name: d.name, kind: d.kind, at: d.at, len };
            result(r.call(e.routine, value, [self.context, e.context]))
        };
        // Learn: a routine's STATUS_BUFFER_TOO_SMALL is ignored. The run has
        // the success for a short buffer of DIRECT too; that the buffer is
        // left alone is inferred.
        if done == Err(NtStatus::BUFFER_TOO_SMALL) { Ok(()) } else { done }
    }

    /// One entry of the table for the key `key`.
    fn entry<R: Registry>(&self, r: &mut R, key: R::Key, e: &Step) -> Result<(), NtStatus> {
        let name = e.name;
        let direct = e.flags & DIRECT != 0;
        // SUBKEY's name is the key's: its routine gets every value.
        let all = name.is_null() || e.flags & SUBKEY != 0;
        if direct != e.routine.is_null() || (direct && all) {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        if e.flags & NOVALUE != 0 && !direct {
            return self.give(r, e, Data { name, kind: NONE, at: At::new(0), len: 0, stored: false });
        }
        if all {
            return self.values(r, key, e);
        }
        let (block, d) = match read(r, key, Which::Named(name)) {
            Ok((block, d)) => (block, Data { name, ..d }),
            Err(NtStatus::OBJECT_NAME_NOT_FOUND) => match default(r, e) {
                Some(d) => return self.deliver(r, e, d),
                None if e.flags & REQUIRED == 0 => return Ok(()),
                None => return Err(NtStatus::OBJECT_NAME_NOT_FOUND),
            },
            Err(s) => return Err(s),
        };
        let wrong = direct && e.flags & TYPECHECK != 0 && e.default_type >> 24 != d.kind;
        let mut done = if wrong { Err(NtStatus::OBJECT_TYPE_MISMATCH) } else { self.deliver(r, e, d) };
        r.free(block);
        if done.is_ok() && e.flags & DELETE != 0 {
            done = result(r.delete(key, name));
        }
        done
    }

    /// Every value of `key`.
    fn values<R: Registry>(&self, r: &mut R, key: R::Key, e: &Step) -> Result<(), NtStatus> {
        let mut index = 0;
        let mut any = false;
        loop {
            let (block, d) = match read(r, key, Which::At(index)) {
                Ok(v) => v,
                Err(NtStatus::NO_MORE_ENTRIES) => break,
                Err(s) => return Err(s),
            };
            any = true;
            let mut done = self.deliver(r, e, d);
            if done.is_ok() && e.flags & DELETE != 0 {
                // The next value takes its index.
                done = result(r.delete(key, d.name));
            } else {
                index += 1;
            }
            r.free(block);
            done?;
        }
        if any || e.flags & REQUIRED == 0 { Ok(()) } else { Err(NtStatus::OBJECT_NAME_NOT_FOUND) }
    }
}

fn result(s: NtStatus) -> Result<(), NtStatus> {
    if s.is_error() { Err(s) } else { Ok(()) }
}

/// An [`Entry`], read once.
struct Step {
    routine: At<Routine>,
    flags: u32,
    name: At<u16>,
    context: At<Context>,
    default_type: u32,
    default_data: At<u8>,
    default_length: u32,
}

fn load<M: Memory>(m: &M, at: At<Entry<M::Ptr>>) -> Step {
    type E<M> = Entry<<M as Memory>::Ptr>;
    let at = at.addr();
    Step {
        routine: At::new(m.ptr(field!(at, E<M>, query_routine))),
        flags: m.get(field!(at, E<M>, flags)),
        name: At::new(m.ptr(field!(at, E<M>, name))),
        context: At::new(m.ptr(field!(at, E<M>, entry_context))),
        default_type: m.get(field!(at, E<M>, default_type)),
        default_data: At::new(m.ptr(field!(at, E<M>, default_data))),
        default_length: m.get(field!(at, E<M>, default_length)),
    }
}

/// `RtlQueryRegistryValues`' table at `table` for the open key `top`.
pub fn run<R: Registry>(
    r: &mut R,
    top: R::Key,
    table: At<Entry<R::Ptr>>,
    context: At<Context>,
    environment: At<u16>,
) -> Result<(), NtStatus> {
    let q = Query { context, environment };
    let mut key = top;
    let mut at = table;
    let mut done = Ok(());
    while done.is_ok() {
        let e = load(r, at);
        at = at.add(1);
        if e.routine.is_null() && e.flags & (SUBKEY | DIRECT) == 0 {
            break;
        }
        if e.flags & (SUBKEY | TOPKEY) != 0 {
            close(r, key, top);
            key = top;
        }
        if e.flags & SUBKEY != 0 {
            if e.name.is_null() {
                done = Err(NtStatus::INVALID_PARAMETER);
                break;
            }
            key = match r.open(top, e.name) {
                Ok(k) => k,
                Err(s) => {
                    done = Err(s);
                    break;
                }
            };
            if e.routine.is_null() && e.flags & DIRECT == 0 {
                continue;
            }
        }
        done = q.entry(r, key, &e);
    }
    close(r, key, top);
    done
}

/// `LdrQueryImageFileKeyOption`: the value `name` of `key` as `want`, a
/// `REG_*` type, or 0 for any (phnt), into `room` bytes at `buffer`; the
/// bytes it takes go to `returned`. A number may be stored as text (Wine).
/// Another type is `STATUS_OBJECT_TYPE_MISMATCH` *(inferred)*.
pub fn option<R: Registry>(
    r: &mut R,
    key: R::Key,
    name: At<u16>,
    want: u32,
    buffer: At<u8>,
    room: u32,
    returned: At<u32>,
) -> Result<(), NtStatus> {
    let (block, mut d) = read(r, key, Which::Named(name))?;
    let mut done = Ok(());
    if want == DWORD && d.kind == SZ {
        let text = (0..u64::from(d.len) / 2).map(|i| r.get(d.at.cast::<u16>().add(i))).take_while(|&u| u != 0);
        let number = crate::number::parse(text, 0).unwrap_or(0);
        r.write_u32(block, number);
        d = Data { at: At::new(block), len: 4, ..d };
    } else if want != NONE && want != d.kind {
        done = Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    if done.is_ok() {
        done = put(r, d, buffer, room, returned);
    }
    r.free(block);
    done
}

/// Copy a value's data, if it fits, and answer its length either way.
fn put<M: Memory>(m: &mut M, d: Data, buffer: At<u8>, room: u32, returned: At<u32>) -> Result<(), NtStatus> {
    if !returned.is_null() {
        m.set(returned, d.len);
    }
    if room < d.len {
        return Err(NtStatus::BUFFER_OVERFLOW);
    }
    m.copy(buffer.addr(), d.at.addr(), d.len.into());
    Ok(())
}

/// Where [`with_fallback`] stores a value: `room` bytes at `buffer`, and the
/// places, or NULL, of its type and its length.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub buffer: At<u8>,
    pub room: u32,
    pub kind: At<u32>,
    pub returned: At<u32>,
}

/// `RtlQueryRegistryValueWithFallback`: the value `name` of the first of
/// `keys` that has it. A short buffer is
/// `STATUS_BUFFER_OVERFLOW` (native run 51923981536).
pub fn with_fallback<R: Registry>(
    r: &mut R,
    keys: [Option<R::Key>; 2],
    name: At<u16>,
    to: Target,
) -> Result<(), NtStatus> {
    let mut found = Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    for key in keys.into_iter().flatten() {
        found = read(r, key, Which::Named(name));
        if !matches!(found, Err(NtStatus::OBJECT_NAME_NOT_FOUND)) {
            break;
        }
    }
    let (block, d) = found?;
    if !to.kind.is_null() {
        r.set(to.kind, d.kind);
    }
    let done = put(r, d, to.buffer, to.room, to.returned);
    r.free(block);
    done
}

fn close<R: Registry>(r: &mut R, key: R::Key, top: R::Key) {
    if key != top {
        r.close(key);
    }
}

#[cfg(test)]
mod tests;
