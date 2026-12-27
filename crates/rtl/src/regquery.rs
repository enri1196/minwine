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
use crate::mem::{At, Heap, Memory, Word};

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

/// A value of a key: by its NUL-terminated name's address, or by its index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Named(u64),
    At(u32),
}

/// The registry, and the caller's side, of a query.
pub trait Registry: Heap {
    /// Open the key named by the NUL-terminated path at `path` under `key`.
    fn open(&mut self, key: u64, path: u64) -> Result<u64, NtStatus>;
    fn close(&mut self, key: u64);
    /// The value's `KEY_VALUE_FULL_INFORMATION` into `room` bytes at `info`;
    /// the bytes it takes.
    fn query(&mut self, key: u64, which: Which, info: u64, room: u32) -> (NtStatus, u32);
    fn delete(&mut self, key: u64, name: u64) -> NtStatus;
    /// The text of `len` bytes at `text` with the variables of `environment`
    /// in place, terminated, in a new block; its bytes.
    fn expand(&mut self, environment: u64, text: u64, len: u32) -> Result<(u64, u32), NtStatus>;
    /// Call a `QueryRoutine`.
    fn call(&mut self, routine: u64, name: u64, kind: u32, data: u64, len: u32, contexts: [u64; 2]) -> NtStatus;
}

/// A value's data, or a default's.
#[derive(Clone, Copy, Debug)]
struct Data {
    name: u64,
    kind: u32,
    at: u64,
    len: u32,
    /// The registry's, and two bytes of 0 follow it.
    stored: bool,
}

/// Read a value into a new block: a terminator follows its data, and its
/// name is terminated.
fn read<R: Registry>(r: &mut R, key: u64, which: Which) -> Result<(u64, Data), NtStatus> {
    let mut room = 256;
    loop {
        // The information, two bytes of terminator, the name and its own.
        let block = r.allocate(2 * u64::from(room) + 8);
        if block == 0 {
            return Err(NtStatus::NO_MEMORY);
        }
        let (status, need) = r.query(key, which, block, room);
        if status == NtStatus::SUCCESS {
            let get = |f: At<u32>| r.get(f);
            let name_len = u64::from(get(field!(block, FullInformation, name_length)));
            let data = Data {
                name: (block + u64::from(room) + 3) & !1,
                kind: get(field!(block, FullInformation, kind)),
                at: block + u64::from(get(field!(block, FullInformation, data_offset))),
                len: get(field!(block, FullInformation, data_length)),
                stored: true,
            };
            r.copy(data.name, block + size_of::<FullInformation>() as u64, name_len);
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

/// The bytes of the NUL-terminated text at `at`, with its terminator.
fn text_len<M: Memory>(m: &M, at: u64) -> u32 {
    let mut n = 0;
    while m.get(At::<u16>::new(at).add(u64::from(n) / 2)) != 0 {
        n += 2;
    }
    n + 2
}

/// The default a table entry gives: Learn has a string's length counted
/// when it is 0.
fn default<M: Memory>(m: &M, e: &Entry<M::Ptr>) -> Option<Data> {
    let kind = e.default_type & 0xFF;
    let at = e.default_data.wide();
    let len = match (e.default_length, kind) {
        (0, SZ | EXPAND_SZ) => text_len(m, at),
        (0, MULTI_SZ) => {
            let mut n = 0;
            while m.get(At::<u16>::new(at).add(u64::from(n) / 2)) != 0 {
                n += text_len(m, at + u64::from(n));
            }
            n + 2
        }
        (n, _) => n,
    };
    (kind != NONE).then_some(Data { name: e.name.wide(), kind, at, len, stored: false })
}

/// Store a value in the buffer an entry's `EntryContext` points to.
fn store<M: Heap>(m: &mut M, to: u64, d: Data) -> Result<(), NtStatus> {
    if is_text(d.kind) {
        // An initialized `UNICODE_STRING`; without a buffer it gets one.
        let buffer_at = At::<M::Ptr>::new(to + M::Ptr::BYTES);
        let room = u32::from(m.get(At::<u16>::new(to).add(1)));
        // The terminator is stored but not counted; a value may lack it.
        let units = u64::from(d.len / 2);
        let ended = units != 0 && m.get(At::<u16>::new(d.at).add(units - 1)) == 0;
        let length = 2 * (units as u32 - u32::from(ended));
        let need = length + 2;
        if need > 0xFFFE {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        let mut buffer = m.ptr(buffer_at);
        if buffer == 0 {
            buffer = m.allocate(need.into());
            if buffer == 0 {
                return Err(NtStatus::NO_MEMORY);
            }
            m.set_ptr(buffer_at, buffer);
            m.set(At::<u16>::new(to).add(1), need as u16);
        } else if room < need {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        m.copy(buffer, d.at, length.into());
        m.set(At::<u16>::new(buffer).add(u64::from(length) / 2), 0);
        m.write_u16(to, length as u16);
        return Ok(());
    }
    if d.len <= 4 {
        m.copy(to, d.at, d.len.into());
        return Ok(());
    }
    let size = m.read_u32(to) as i32;
    let (head, room) = (if size < 0 { 0 } else { 8 }, size.unsigned_abs());
    if room < d.len.saturating_add(head) {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    if head != 0 {
        m.write_u32(to, d.len);
        m.set(At::<u32>::new(to).add(1), d.kind);
    }
    m.copy(to + u64::from(head), d.at, d.len.into());
    Ok(())
}

/// The caller's side of one query.
struct Query {
    context: u64,
    environment: u64,
}

impl Query {
    /// Hand a value to the entry's routine or buffer.
    fn deliver<R: Registry>(&self, r: &mut R, e: &Entry<R::Ptr>, d: Data) -> Result<(), NtStatus> {
        if e.flags & NOEXPAND == 0 && d.kind == EXPAND_SZ {
            let (block, len) = r.expand(self.environment, d.at, d.len)?;
            let done = self.give(r, e, Data { kind: SZ, at: block, len, ..d });
            r.free(block);
            return done;
        }
        if e.flags & NOEXPAND == 0 && d.kind == MULTI_SZ {
            if e.flags & DIRECT != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let mut n = 0;
            while n + 1 < d.len && r.get(At::<u16>::new(d.at).add(u64::from(n) / 2)) != 0 {
                let at = d.at + u64::from(n);
                let len = text_len(r, at).min(d.len - n);
                self.give(r, e, Data { kind: SZ, at, len, ..d })?;
                n += len;
            }
            return Ok(());
        }
        self.give(r, e, d)
    }

    fn give<R: Registry>(&self, r: &mut R, e: &Entry<R::Ptr>, d: Data) -> Result<(), NtStatus> {
        let done = if e.flags & DIRECT != 0 {
            store(r, e.entry_context.wide(), d)
        } else {
            let contexts = [self.context, e.entry_context.wide()];
            // The run has a list's length with one more terminator.
            let len = d.len + if d.stored && d.kind == MULTI_SZ { 2 } else { 0 };
            result(r.call(e.query_routine.wide(), d.name, d.kind, d.at, len, contexts))
        };
        // Learn: a routine's STATUS_BUFFER_TOO_SMALL is ignored. The run has
        // the success for a short buffer of DIRECT too; that the buffer is
        // left alone is inferred.
        if done == Err(NtStatus::BUFFER_TOO_SMALL) { Ok(()) } else { done }
    }

    /// One entry of the table for the key `key`.
    fn entry<R: Registry>(&self, r: &mut R, key: u64, e: &Entry<R::Ptr>) -> Result<(), NtStatus> {
        let (name, routine) = (e.name.wide(), e.query_routine.wide());
        let direct = e.flags & DIRECT != 0;
        // SUBKEY's name is the key's: its routine gets every value.
        let all = name == 0 || e.flags & SUBKEY != 0;
        if direct == (routine != 0) || (direct && all) {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        if e.flags & NOVALUE != 0 && !direct {
            return self.give(r, e, Data { name, kind: NONE, at: 0, len: 0, stored: false });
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
    fn values<R: Registry>(&self, r: &mut R, key: u64, e: &Entry<R::Ptr>) -> Result<(), NtStatus> {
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

fn load<M: Memory>(m: &M, at: u64) -> Entry<M::Ptr> {
    type E<M> = Entry<<M as Memory>::Ptr>;
    Entry {
        query_routine: m.get(field!(at, E<M>, query_routine)),
        flags: m.get(field!(at, E<M>, flags)),
        name: m.get(field!(at, E<M>, name)),
        entry_context: m.get(field!(at, E<M>, entry_context)),
        default_type: m.get(field!(at, E<M>, default_type)),
        default_data: m.get(field!(at, E<M>, default_data)),
        default_length: m.get(field!(at, E<M>, default_length)),
    }
}

/// `RtlQueryRegistryValues`' table at `table` for the open key `top`.
pub fn run<R: Registry>(r: &mut R, top: u64, table: u64, context: u64, environment: u64) -> Result<(), NtStatus> {
    let q = Query { context, environment };
    let mut key = top;
    let mut at = table;
    let mut done = Ok(());
    while done.is_ok() {
        let e = load(r, at);
        at += size_of::<Entry<R::Ptr>>() as u64;
        if e.query_routine.wide() == 0 && e.flags & (SUBKEY | DIRECT) == 0 {
            break;
        }
        if e.flags & (SUBKEY | TOPKEY) != 0 {
            close(r, key, top);
            key = top;
        }
        if e.flags & SUBKEY != 0 {
            if e.name.wide() == 0 {
                done = Err(NtStatus::INVALID_PARAMETER);
                break;
            }
            key = match r.open(top, e.name.wide()) {
                Ok(k) => k,
                Err(s) => {
                    done = Err(s);
                    break;
                }
            };
            if e.query_routine.wide() == 0 && e.flags & DIRECT == 0 {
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
    key: u64,
    name: u64,
    want: u32,
    buffer: u64,
    room: u32,
    returned: u64,
) -> Result<(), NtStatus> {
    let (block, mut d) = read(r, key, Which::Named(name))?;
    let mut done = Ok(());
    if want == DWORD && d.kind == SZ {
        let text = (0..u64::from(d.len) / 2).map(|i| r.get(At::<u16>::new(d.at).add(i))).take_while(|&u| u != 0);
        let number = crate::number::parse(text, 0).unwrap_or(0);
        r.write_u32(block, number);
        d = Data { at: block, len: 4, ..d };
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
fn put<M: Memory>(m: &mut M, d: Data, buffer: u64, room: u32, returned: u64) -> Result<(), NtStatus> {
    if returned != 0 {
        m.write_u32(returned, d.len);
    }
    if room < d.len {
        return Err(NtStatus::BUFFER_OVERFLOW);
    }
    m.copy(buffer, d.at, d.len.into());
    Ok(())
}

/// Where [`with_fallback`] stores a value: `room` bytes at `buffer`, and the
/// addresses, or 0, of its type and its length.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub buffer: u64,
    pub room: u32,
    pub kind: u64,
    pub returned: u64,
}

/// `RtlQueryRegistryValueWithFallback`: the value `name` of the first of
/// `keys` that has it; 0 is no key. A short buffer is
/// `STATUS_BUFFER_OVERFLOW` (native run 51923981536).
pub fn with_fallback<R: Registry>(r: &mut R, keys: [u64; 2], name: u64, to: Target) -> Result<(), NtStatus> {
    let mut found = Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    for key in keys.into_iter().filter(|&k| k != 0) {
        found = read(r, key, Which::Named(name));
        if !matches!(found, Err(NtStatus::OBJECT_NAME_NOT_FOUND)) {
            break;
        }
    }
    let (block, d) = found?;
    if to.kind != 0 {
        r.write_u32(to.kind, d.kind);
    }
    let done = put(r, d, to.buffer, to.room, to.returned);
    r.free(block);
    done
}

fn close<R: Registry>(r: &mut R, key: u64, top: u64) {
    if key != top {
        r.close(key);
    }
}

#[cfg(test)]
mod tests;
