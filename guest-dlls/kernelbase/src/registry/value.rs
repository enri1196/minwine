//! The values of keys: `RegQueryValueEx`, `RegGetValue`, `RegSetValueEx` and their
//! relatives. One function serves both forms of an export; what a form does with a name
//! and with a text's data is [`Form`]'s. The rules are those that Windows showed (runs r3
//! and r7 of D307, run B30 of D1447).

use core::ops::Deref;

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{
    KeyValueEntry, KeyValueFullInformation, KeyValuePartialInformation, UnicodeString, ValentA, ValentW,
};
use nt_types::registry::{access as ka, value_class as vc, value_type as ty};
use nt_types::{narrow, wide};

use super::key::{Info, Key, New, OpenKey, units};
use crate::answer::*;
use crate::env;
use crate::handle::HKey;
use crate::nt::{self, imports as ntdll};
use crate::ptr::{self, GuestPtr, GuestSlice, keeping, start_of, start_of_mut};
use crate::text::*;
use crate::touch;

const UNSUPPORTED_TYPE: Win32 = Win32(1630);
/// `ERROR_OUTOFMEMORY`, which only `RegQueryMultipleValues` says.
const OUTOFMEMORY: Win32 = Win32(14);

/// Is a value of the type `kind` text, which the A functions convert?
pub fn is_text(kind: u32) -> bool {
    matches!(kind, ty::SZ | ty::EXPAND_SZ | ty::MULTI_SZ)
}

/// A form of the registry functions: ANSI or UTF-16.
pub trait Form: Char {
    /// What a name is refused with that has 32,767 characters or more.
    const TOO_LONG: Win32;

    /// Does `RegEnumKeyEx` give the name of a key whose class does not fit? The W form gives
    /// nothing then, and 0 as the class's size (run B32).
    const NAME_WITHOUT_CLASS: bool;
    /// `RegEnumValue` past the last value tells of one of no type, and `RegEnumKeyEx` past the
    /// last key of a class of no length: the W form's alone (runs B43, B44).
    const NOTHING_PAST_THE_END: bool;

    /// The data of a text value in this form.
    fn data(value: &Value) -> R<Data<'_>>;

    /// The room in bytes that the expanded `text` takes with its NUL, as
    /// `ExpandEnvironmentStrings` says it of `room`.
    fn expanded(text: &[u16], room: usize) -> usize;

    /// What `ExpandEnvironmentStrings` leaves in a `room` that is too small for `text`.
    fn cut_expanded(text: &[u16], room: GuestSlice<Self>);

    /// As much of `name`, which does not fit `room`, as Windows leaves there: whether it is
    /// anything, and the value's data is given too (run B31).
    fn cut(name: &[u16], room: GuestSlice<Self>) -> R<bool>;

    /// The same of a key's class, and the size that the program is told (run B30).
    fn cut_class(class: &[u16], room: GuestSlice<Self>) -> R<usize>;

    /// Store the text of `size` bytes at `data`, both its ends of which can be read. A NUL
    /// that is behind it, and not in its size, is stored too.
    fn store(key: HKey, name: &[u16], kind: u32, data: GuestPtr<u8>, size: u32) -> R<()>;
}

impl Form for u16 {
    const TOO_LONG: Win32 = FILENAME_EXCED_RANGE;
    const NAME_WITHOUT_CLASS: bool = false;
    const NOTHING_PAST_THE_END: bool = true;

    fn data(value: &Value) -> R<Data<'_>> {
        Ok(Data::Stored(value.bytes()))
    }

    fn expanded(text: &[u16], _room: usize) -> usize {
        2 * (text.len() + 1)
    }

    fn cut_expanded(text: &[u16], room: GuestSlice<u16>) {
        // Only the NUL that does not fit is missing.
        if room.len() == text.len() {
            put(room.ptr(), text);
        } else if !room.is_empty() {
            room.set(0, 0);
        }
    }

    fn cut(_name: &[u16], _room: GuestSlice<u16>) -> R<bool> {
        Ok(false)
    }

    fn cut_class(class: &[u16], _room: GuestSlice<u16>) -> R<usize> {
        Ok(class.len())
    }

    fn store(key: HKey, name: &[u16], kind: u32, data: GuestPtr<u8>, size: u32) -> R<()> {
        let n = size as usize;
        let ended = !n.is_multiple_of(2) || data.add(n - 2).cast::<u16>().read() == 0;
        let more = !ended && nt::peek(data.add(n).cast::<u16>()) == Some(0);
        store(key, name, kind, data, if more { size.saturating_add(2) } else { size })
    }
}

impl Form for u8 {
    const TOO_LONG: Win32 = Win32::NOT_ENOUGH_MEMORY;
    const NAME_WITHOUT_CLASS: bool = true;
    const NOTHING_PAST_THE_END: bool = false;

    fn data(value: &Value) -> R<Data<'_>> {
        if is_text(value.kind) { narrowed(value.units()).map(Data::Converted) } else { Ok(Data::Stored(value.bytes())) }
    }

    fn expanded(text: &[u16], room: usize) -> usize {
        u8::count(text) + 1 + usize::from(room <= text.len() + 1)
    }

    fn cut_expanded(_text: &[u16], room: GuestSlice<u8>) {
        if !room.is_empty() {
            room.set(0, 0);
        }
    }

    fn cut(name: &[u16], room: GuestSlice<u8>) -> R<bool> {
        let some = !room.is_empty() && room.len() >= name.len();
        if some {
            u8::cut_class(name, room)?;
        }
        Ok(some)
    }

    fn cut_class(class: &[u16], room: GuestSlice<u8>) -> R<usize> {
        let start = u8::start_of(class, room.len() - 1);
        answer(start, room).map(|n| n as usize)
    }

    fn store(key: HKey, name: &[u16], kind: u32, data: GuestPtr<u8>, size: u32) -> R<()> {
        let n = size as usize;
        let mut text = widened(&copy_in(GuestSlice::new(data, n), 0)?, 1)?;
        if text.last() != Some(&0) && nt::peek(data.add(n)) == Some(0) {
            text.push(0);
        }
        let size = u32::try_from(2 * text.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        store(key, name, kind, start_of(&text).cast(), size)
    }
}

/// A value's data in one form.
pub enum Data<'a> {
    Stored(&'a [u8]),
    Converted(Bytes),
}

impl Deref for Data<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Data::Stored(bytes) => bytes,
            Data::Converted(bytes) => bytes,
        }
    }
}

/// A value that has been read, with its name when it was asked for by its index.
pub struct Value {
    /// `REG_*`.
    pub kind: u32,
    info: Info,
    name_bytes: u32,
    data: u32,
    length: u32,
}

impl Value {
    /// The value `name` of `key`.
    pub fn read(key: HKey, name: &[u16]) -> R<Value> {
        let mut name = nt::string(name).map_err(of_status)?;
        let name = GuestPtr::of(&mut name);
        let info = Info::ask(|to, room, needed| ntdll::NtQueryValueKey(key, name, vc::PARTIAL, to, room, needed))?;
        let head: KeyValuePartialInformation = info.head();
        let data = size_of::<KeyValuePartialInformation>() as u32;
        Ok(Value { kind: head.type_, info, name_bytes: 0, data, length: head.data_length })
    }

    /// The value `index` of `key`, and its name.
    pub fn nth(key: HKey, index: u32) -> R<Value> {
        let info = Info::ask(|to, room, needed| ntdll::NtEnumerateValueKey(key, index, vc::FULL, to, room, needed))?;
        let head: KeyValueFullInformation = info.head();
        let (name_bytes, data, length) = (head.name_length, head.data_offset, head.data_length);
        Ok(Value { kind: head.type_, info, name_bytes, data, length })
    }

    pub fn name(&self) -> &[u16] {
        self.info.behind::<KeyValueFullInformation>(self.name_bytes)
    }

    pub fn bytes(&self) -> &[u8] {
        self.info.bytes(self.data, self.length)
    }

    /// The data as text; an odd last byte is none of it.
    pub fn units(&self) -> &[u16] {
        self.info.units(self.data, self.length)
    }

    /// The value's data in its form `shown` to `room`: `ERROR_MORE_DATA` when it does not fit.
    /// A text is converted in place there, as Windows does it when its UTF-16 fits: what is
    /// behind the shorter bytes is the end of that.
    pub fn put(&self, shown: &Data<'_>, room: GuestSlice<u8>) -> R<()> {
        if matches!(shown, Data::Converted(_)) && self.bytes().len() <= room.len() {
            put(room.ptr(), self.bytes());
        }
        if shown.len() > room.len() {
            return Err(Win32::MORE_DATA);
        }
        put(room.ptr(), shown);
        Ok(())
    }

    /// The text up to its first NUL.
    pub fn text(&self) -> &[u16] {
        let units = self.units();
        &units[..units.iter().position(|&unit| unit == 0).unwrap_or(units.len())]
    }

    /// The number of a `REG_DWORD`.
    pub fn number(&self) -> Option<u32> {
        let number = self.bytes().try_into().map(u32::from_le_bytes).ok();
        number.filter(|_| self.kind == ty::DWORD)
    }
}

/// Set the value `name` of `key` to the `size` bytes at `data`, as they are.
pub fn store(key: HKey, name: &[u16], kind: u32, data: GuestPtr<u8>, size: u32) -> R<()> {
    let mut name = nt::string(name).map_err(of_status)?;
    check(ntdll::NtSetValueKey(key, GuestPtr::of(&mut name), 0, kind, data, size))
}

impl OpenKey {
    /// The string `name`: its units in `out`, without the NUL. Another type or a longer
    /// string is none.
    pub fn text(&self, name: &str, out: &mut [u16]) -> Option<usize> {
        let value = Value::read(self.handle(), &units(name).ok()?).ok()?;
        let text = value.text();
        if value.kind != ty::SZ {
            return None;
        }
        out.get_mut(..text.len())?.copy_from_slice(text);
        Some(text.len())
    }

    /// Set the string `name`.
    pub fn set_text(&self, name: &str, text: &[u16]) -> R<()> {
        let text = Text::ended(units_with(text, 1)?);
        let size = 2 * (text.units().len() as u32 + 1);
        store(self.handle(), &units(name)?, ty::SZ, text.ptr().cast(), size)
    }
}

impl Key {
    /// The value `name`; of a key of the user's half of `HKEY_CLASSES_ROOT` that has none,
    /// the machine's.
    pub fn value(&self, name: &[u16]) -> R<Value> {
        match Value::read(self.handle(), name) {
            Err(Win32::FILE_NOT_FOUND) => {
                let machine = self.counterpart(ka::QUERY_VALUE).ok_or(Win32::FILE_NOT_FOUND)?;
                Value::read(machine.handle(), name)
            }
            value => value,
        }
    }

    /// Delete the value `name`, found as [`Key::value`] finds it.
    pub fn delete_value(&self, name: &[u16]) -> R<()> {
        match delete(self.handle(), name) {
            Err(Win32::FILE_NOT_FOUND) => {
                let machine = self.counterpart(ka::SET_VALUE).ok_or(Win32::FILE_NOT_FOUND)?;
                delete(machine.handle(), name)
            }
            deleted => deleted,
        }
    }
}

/// Delete the value `name` of `key` alone.
pub fn delete(key: HKey, name: &[u16]) -> R<()> {
    let mut name = nt::string(name).map_err(of_status)?;
    check(ntdll::NtDeleteValueKey(key, GuestPtr::of(&mut name)))
}

/// The program's name of a key or a value; NULL is an empty one.
pub fn name<T: Form>(at: GuestPtr<T>) -> R<Text> {
    let length = if at.is_null() { 0 } else { T::length(at) };
    if length >= 0x7FFF {
        return Err(T::TOO_LONG);
    }
    Text::counted(GuestSlice::new(at, length))
}

/// Store `v` where the program asked for it.
pub fn tell(to: GuestPtr<u32>, v: u32) {
    if !to.is_null() {
        to.write(v);
    }
}

/// The program's room for an answer of `size` elements, NULL and a size without a place
/// being none.
pub fn room_of<T: ptr::Pod>(to: GuestPtr<T>, size: GuestPtr<u32>) -> GuestSlice<T> {
    room_at(to, if size.is_null() { 0 } else { size.read() })
}

/// The value `value` of `key` as `RegQueryValueEx` gives it.
pub fn query<T: Form>(
    key: HKey,
    value: GuestPtr<T>,
    reserved: GuestPtr<u32>,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> R<()> {
    if !reserved.is_null() || (!data.is_null() && size.is_null()) {
        return Err(Win32::INVALID_PARAMETER);
    }
    touch!(value);
    touch_out(kind);
    touch_out(size);
    let room = room_of(data, size);
    let value = Key::of(key)?.value(name(value)?.units()).inspect_err(|&e| {
        if e == Win32::FILE_NOT_FOUND {
            tell(kind, ty::NONE);
        }
    })?;
    // The room is not looked at before there is a value for it (run B31).
    keeping(value, |value| {
        tell(kind, value.kind);
        keeping(T::data(value)?, |shown| {
            let done = if data.is_null() { Ok(()) } else { value.put(shown, room) };
            tell(size, shown.len() as u32);
            if data.is_null() || done.is_err() {
                return done;
            }
            // A converted text that is not empty gets a NUL that it does not have, where there
            // is room, and its size does not count it.
            let open = shown.last().is_some_and(|&last| last != 0);
            if open && matches!(shown, Data::Converted(_)) && shown.len() < room.len() {
                room.set(shown.len(), 0);
            }
            Ok(())
        })
        .1
    })
    .1
}

/// `LSTATUS RegQueryValueExW(HKEY hKey, LPCWSTR lpValueName, LPDWORD lpReserved,
/// LPDWORD lpType, LPBYTE lpData, LPDWORD lpcbData)`: `ERROR_MORE_DATA` copies nothing and
/// tells the size needed (run r3).
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryValueExW(
    key: HKey,
    name: GuestPtr<u16>,
    reserved: GuestPtr<u32>,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> Win32 {
    query(key, name, reserved, kind, data, size).into()
}

/// `LSTATUS RegQueryValueExA(HKEY hKey, LPCSTR lpValueName, LPDWORD lpReserved,
/// LPDWORD lpType, LPBYTE lpData, LPDWORD lpcbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryValueExA(
    key: HKey,
    name: GuestPtr<u8>,
    reserved: GuestPtr<u32>,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> Win32 {
    query(key, name, reserved, kind, data, size).into()
}

// ------------------------------------------------------------ RegGetValue

/// `RRF_*` flags.
pub mod rrf {
    /// Any type; each bit of it is a type.
    pub const RT_ANY: u32 = 0xFFFF;
    pub const RT_REG_SZ: u32 = 0x02;
    pub const RT_REG_DWORD: u32 = 0x10;
    pub const SUBKEY_WOW6464KEY: u32 = 0x0001_0000;
    pub const SUBKEY_WOW6432KEY: u32 = 0x0002_0000;
    pub const NOEXPAND: u32 = 0x1000_0000;
    pub const ZEROONFAILURE: u32 = 0x2000_0000;
}

/// Does the program take a value of the type `kind`?
fn taken(flags: u32, kind: u32) -> bool {
    let types = flags & rrf::RT_ANY;
    let bit = match kind {
        ty::NONE => 0x01,
        ty::SZ => rrf::RT_REG_SZ,
        ty::EXPAND_SZ => 0x04,
        ty::BINARY => 0x08,
        ty::DWORD => rrf::RT_REG_DWORD,
        ty::MULTI_SZ => 0x20,
        ty::QWORD => 0x40,
        _ => 0,
    };
    types == rrf::RT_ANY || types & bit != 0
}

/// How `RegGetValue` ends a text that is stored without its NUL: how many bytes of `data`
/// it keeps, and how many there are with the NUL behind them. A `REG_MULTI_SZ` that ends in
/// only one gets another.
fn terminated<T>(kind: u32, data: &[u8]) -> (usize, usize) {
    if !is_text(kind) {
        return (data.len(), data.len());
    }
    let character = size_of::<T>();
    let mut characters = data.chunks_exact(character).rev().map(|c| c.iter().all(|&byte| byte == 0));
    let last = characters.next() == Some(true);
    let ended = last && (kind != ty::MULTI_SZ || characters.next() == Some(true));
    let kept = data.len() / character * character;
    (kept, if ended { kept } else { kept + character })
}

/// What `RegGetValue` is asked for beside the names.
#[derive(Clone, Copy)]
struct Wanted {
    flags: u32,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    room: GuestSlice<u8>,
    size: GuestPtr<u32>,
}

impl Wanted {
    /// The value `value` of `sub` below `key`.
    fn find<T: Form>(self, key: HKey, sub: GuestPtr<T>, value: GuestPtr<T>) -> R<Value> {
        let mut access = ka::QUERY_VALUE;
        if self.flags & rrf::SUBKEY_WOW6464KEY != 0 {
            access |= ka::WOW64_64KEY;
        }
        if self.flags & rrf::SUBKEY_WOW6432KEY != 0 {
            access |= ka::WOW64_32KEY;
        }
        let (sub, value) = (name(sub)?, name(value)?);
        Key::of(key)?.at(sub.units(), access)?.value(value.units()).inspect_err(|&e| {
            // A missing key leaves the type as it was.
            if e == Win32::FILE_NOT_FOUND {
                tell(self.kind, ty::NONE);
            }
        })
    }

    fn get<T: Form>(self, key: HKey, sub: GuestPtr<T>, value: GuestPtr<T>) -> R<()> {
        let value = self.find(key, sub, value)?;
        keeping(value, |value| self.answer::<T>(value)).1
    }

    fn answer<T: Form>(self, value: &Value) -> R<()> {
        let expand = value.kind == ty::EXPAND_SZ && self.flags & rrf::NOEXPAND == 0;
        let expanded = if expand { Some(env::expanded(value.text())?) } else { None };
        let given = keeping((T::data(value)?, expanded), |(data, expanded)| {
            let (kind, room) = (if expand { ty::SZ } else { value.kind }, self.room.len());
            tell(self.kind, kind);
            let fits = !self.data.is_null() && data.len() <= room;
            let (kept, whole) = terminated::<T>(kind, data);
            let needed = match expanded {
                // As large as what is stored, or as what it becomes when that is more. One that
                // does not fit is expanded elsewhere, with room for a NUL more than it has.
                Some(text) => {
                    let room = if fits { room } else { data.len() + size_of::<T>() };
                    data.len().max(T::expanded(text.units(), room))
                }
                None if fits => whole,
                // One that does not fit is not looked at: it may need the NULs.
                None => {
                    let nuls = if kind == ty::MULTI_SZ { 2 } else { usize::from(is_text(kind)) };
                    data.len() + nuls * size_of::<T>()
                }
            };
            tell(self.size, needed as u32);
            // The data is there before its type is looked at (run B32).
            let put = if self.data.is_null() { Ok(()) } else { value.put(data, self.room) };
            if !taken(self.flags, kind) {
                return Err(UNSUPPORTED_TYPE);
            }
            put?;
            if self.data.is_null() {
                return Ok(());
            }
            let characters = GuestSlice::new(self.data.cast::<T>(), room / size_of::<T>());
            match expanded {
                Some(text) if needed > room => T::cut_expanded(text.units(), characters),
                Some(text) => {
                    T::put(text.units(), characters.ptr())?;
                    characters.set(T::count(text.units()), T::default());
                }
                None if whole <= room => GuestSlice::new(self.data.add(kept), whole - kept).fill(0),
                None => {}
            }
            if needed > room { Err(Win32::MORE_DATA) } else { Ok(()) }
        });
        given.1
    }
}

#[allow(clippy::too_many_arguments)]
fn get<T: Form>(
    key: HKey,
    sub: GuestPtr<T>,
    value: GuestPtr<T>,
    flags: u32,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> R<()> {
    let views = rrf::SUBKEY_WOW6464KEY | rrf::SUBKEY_WOW6432KEY;
    if flags & rrf::RT_ANY == 0 || flags & views == views || (!data.is_null() && size.is_null()) {
        return Err(Win32::INVALID_PARAMETER);
    }
    touch!(sub, value);
    touch_out(kind);
    touch_out(size);
    let room = room_of(data, size);
    Wanted { flags, kind, data, room, size }.get(key, sub, value).inspect_err(|_| {
        if flags & rrf::ZEROONFAILURE != 0 {
            room.fill(0);
        }
    })
}

/// `LSTATUS RegGetValueW(HKEY hkey, LPCWSTR lpSubKey, LPCWSTR lpValue, DWORD dwFlags,
/// LPDWORD pdwType, PVOID pvData, LPDWORD pcbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegGetValueW(
    key: HKey,
    sub: GuestPtr<u16>,
    value: GuestPtr<u16>,
    flags: u32,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> Win32 {
    get(key, sub, value, flags, kind, data, size).into()
}

/// `LSTATUS RegGetValueA(HKEY hkey, LPCSTR lpSubKey, LPCSTR lpValue, DWORD dwFlags,
/// LPDWORD pdwType, PVOID pvData, LPDWORD pcbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegGetValueA(
    key: HKey,
    sub: GuestPtr<u8>,
    value: GuestPtr<u8>,
    flags: u32,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> Win32 {
    get(key, sub, value, flags, kind, data, size).into()
}

// ------------------------------------------------------------ several values

/// The most values that are looked at; the NT call takes fewer (D305).
const MOST_VALUES: u32 = 0xFFFF;

/// The values that `RegQueryMultipleValues` is asked for.
struct Several {
    /// Copies of their names.
    names: alloc::vec::Vec<Text, crate::imports::ProcessHeap>,
}

/// The program's entry `i`, whose name alone it has set.
fn entry_name<T: Form>(list: GuestPtr<ValentW>, i: usize) -> GuestPtr<T> {
    GuestPtr::new(wide(field!(list.add(i), ValentW.valuename).read()))
}

impl Several {
    fn read<T: Form>(list: GuestPtr<ValentW>, count: u32) -> R<Several> {
        if count > MOST_VALUES {
            return Err(OUTOFMEMORY);
        }
        // Both what is read and what will be written, before the first name is copied.
        for i in 0..count as usize {
            field!(list.add(i), ValentW.type_).probe_write();
            touch!(entry_name::<T>(list, i));
        }
        let mut names = with_room(count as usize)?;
        for i in 0..count as usize {
            names.push(name(entry_name::<T>(list, i))?);
        }
        Ok(Several { names })
    }

    /// The values of `key`, packed into the `length` bytes at `to`: where each is, and how
    /// many bytes they need when those are too few.
    fn ask(&self, key: HKey, to: GuestPtr<u8>, length: &mut u32) -> R<Entries> {
        let mut strings = with_room(self.names.len())?;
        for name in &self.names {
            strings.push(nt::string(name.units()).map_err(of_status)?);
        }
        let mut entries: Entries = zeroed(self.names.len())?;
        for (i, entry) in entries.iter_mut().enumerate() {
            entry.value_name = start_of::<UnicodeString>(&strings).add(i).arg();
        }
        let (at, count, mut needed) = (start_of_mut(&mut entries), self.names.len() as u32, 0);
        let status =
            ntdll::NtQueryMultipleValueKey(key, at, count, to, GuestPtr::of(length), GuestPtr::of(&mut needed));
        if status == NtStatus::BUFFER_OVERFLOW {
            *length = needed;
            return Err(Win32::MORE_DATA);
        }
        check(status)?;
        Ok(entries)
    }
}

type Entries = alloc::vec::Vec<KeyValueEntry, crate::imports::ProcessHeap>;

/// Tell the program of its entry `i`: the three fields in this order, never the name or the
/// holes.
fn tell_entry(list: GuestPtr<ValentW>, i: usize, at: GuestPtr<u8>, length: u32, kind: u32) {
    let entry = list.add(i);
    field!(entry, ValentW.valuelen).write(length);
    field!(entry, ValentW.valueptr).write(narrow(at.addr()));
    field!(entry, ValentW.type_).write(kind);
}

/// `LSTATUS RegQueryMultipleValuesW(HKEY hKey, PVALENTW val_list, DWORD num_vals,
/// LPWSTR lpValueBuf, LPDWORD ldwTotsize)`: `NtQueryMultipleValueKey`'s packing (D305), all
/// of one moment. Without a buffer or a size it is `ERROR_MORE_DATA` (run B30).
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryMultipleValuesW(
    key: HKey,
    list: GuestPtr<ValentW>,
    count: u32,
    buffer: GuestPtr<u8>,
    total: GuestPtr<u32>,
) -> Win32 {
    let ask = || {
        if total.is_null() {
            return Err(Win32::MORE_DATA);
        }
        touch_out(total);
        let mut length = if buffer.is_null() { 0 } else { total.read() };
        let asked = Several::read::<u16>(list, count)?.ask(Key::of(key)?.handle(), buffer, &mut length);
        if matches!(asked, Ok(_) | Err(Win32::MORE_DATA)) {
            total.write(length);
        }
        for (i, entry) in asked?.iter().enumerate() {
            tell_entry(list, i, buffer.add(entry.data_offset as usize), entry.data_length, entry.type_);
        }
        Ok(())
    };
    ask().into()
}

/// `LSTATUS RegQueryMultipleValuesA(HKEY hKey, PVALENTA val_list, DWORD num_vals,
/// LPSTR lpValueBuf, LPDWORD ldwTotsize)`: the W form's values, all of one moment, their
/// texts converted, each at a multiple of 4. A short buffer is told the size that they have in
/// UTF-16, as on Windows, or the bytes' when that is more.
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryMultipleValuesA(
    key: HKey,
    list: GuestPtr<ValentA>,
    count: u32,
    buffer: GuestPtr<u8>,
    total: GuestPtr<u32>,
) -> Win32 {
    let ask = || {
        if total.is_null() {
            return Err(Win32::MORE_DATA);
        }
        // One layout, whatever the names are.
        let list = list.cast::<ValentW>();
        touch_out(total);
        let room = room_at(buffer, total.read());
        touch_room(room);
        let several = Several::read::<u8>(list, count)?;
        let key = Key::of(key)?;
        let mut length = 512;
        let (values, entries) = loop {
            let mut values: Units = zeroed(length as usize / 2)?;
            length = 2 * values.len() as u32;
            match several.ask(key.handle(), start_of_mut(&mut values).cast(), &mut length) {
                Ok(entries) => break (values, entries),
                // Whole units; another thread may make them longer meanwhile.
                Err(Win32::MORE_DATA) => length = length.next_multiple_of(4).max(2 * values.len() as u32),
                Err(e) => return Err(e),
            }
        };
        // The last one needs no room for the bytes that make its length a multiple of 4.
        let (mut all, mut needed): (Bytes, _) = (with_room(0)?, 0);
        let mut places = with_room(entries.len())?;
        for entry in &entries {
            // A text may begin at an odd byte, behind data of an odd size.
            let (from, n) =
                (start_of(&values).cast::<u8>().add(entry.data_offset as usize), entry.data_length as usize);
            let data: Bytes = if is_text(entry.type_) {
                narrowed(&copy_in(GuestSlice::new(from.cast::<u16>(), n / 2), 0)?)?
            } else {
                copy_in(GuestSlice::new(from, n), 0)?
            };
            places.push((all.len(), data.len()));
            needed = all.len() + data.len();
            let end = needed.next_multiple_of(4);
            all.try_reserve(end - all.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            all.extend_from_slice(&data);
            all.resize(end, 0);
        }
        if needed > room.len() {
            let stored = entries.iter().fold(0, |at: u32, entry| at.next_multiple_of(4) + entry.data_length);
            total.write(stored.max(needed as u32));
            return Err(Win32::MORE_DATA);
        }
        total.write(all.len() as u32);
        for (i, (entry, &(at, length))) in entries.iter().zip(&places).enumerate() {
            put(buffer.add(at), &all[at..at + length]);
            tell_entry(list, i, buffer.add(at), length as u32, entry.type_);
        }
        Ok(())
    };
    ask().into()
}

// ------------------------------------------------------------ setting and deleting

/// The data that the program gives a value.
#[derive(Clone, Copy)]
pub struct Given {
    /// `REG_*`.
    pub kind: u32,
    pub at: GuestPtr<u8>,
    pub size: u32,
}

impl Given {
    /// `ERROR_NOACCESS` for a size without data. A text is read here at both its ends, which
    /// faults at a bad place, as on Windows; other data only by the NT layer, which says that
    /// it cannot be.
    pub fn look(self) -> R<Given> {
        if self.at.is_null() && self.size != 0 {
            return Err(NOACCESS);
        }
        if is_text(self.kind) && self.size != 0 {
            self.at.read_once();
            self.at.add(self.size as usize - 1).read_once();
        }
        Ok(self)
    }

    /// Set the value `name` of `key` to it, once it has been [looked](Given::look) at.
    pub fn store<T: Form>(self, key: HKey, name: &[u16]) -> R<()> {
        if is_text(self.kind) && self.size != 0 {
            T::store(key, name, self.kind, self.at, self.size)
        } else {
            store(key, name, self.kind, self.at, self.size)
        }
    }
}

fn set<T: Form>(key: HKey, value: GuestPtr<T>, reserved: u32, data: Given) -> R<()> {
    if reserved != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    touch!(value);
    let data = data.look()?;
    data.store::<T>(Key::of(key)?.handle(), name(value)?.units())
}

/// `LSTATUS RegSetValueExW(HKEY hKey, LPCWSTR lpValueName, DWORD Reserved, DWORD dwType,
/// const BYTE *lpData, DWORD cbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSetValueExW(
    key: HKey,
    name: GuestPtr<u16>,
    reserved: u32,
    kind: u32,
    data: GuestPtr<u8>,
    size: u32,
) -> Win32 {
    set(key, name, reserved, Given { kind, at: data, size }).into()
}

/// `LSTATUS RegSetValueExA(HKEY hKey, LPCSTR lpValueName, DWORD Reserved, DWORD dwType,
/// const BYTE *lpData, DWORD cbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSetValueExA(
    key: HKey,
    name: GuestPtr<u8>,
    reserved: u32,
    kind: u32,
    data: GuestPtr<u8>,
    size: u32,
) -> Win32 {
    set(key, name, reserved, Given { kind, at: data, size }).into()
}

fn set_below<T: Form>(key: HKey, sub: GuestPtr<T>, value: GuestPtr<T>, data: Given) -> R<()> {
    touch!(sub, value);
    let data = data.look()?;
    let (sub, value, key) = (name(sub)?, name(value)?, Key::of(key)?);
    if sub.units().is_empty() {
        return data.store::<T>(key.handle(), value.units());
    }
    let new = New { access: ka::SET_VALUE, ..New::default() };
    let (key, _) = key.create(sub.units(), &new)?;
    data.store::<T>(key.handle(), value.units())
}

/// `LSTATUS RegSetKeyValueW(HKEY hKey, LPCWSTR lpSubKey, LPCWSTR lpValueName, DWORD dwType,
/// LPCVOID lpData, DWORD cbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSetKeyValueW(
    key: HKey,
    sub: GuestPtr<u16>,
    name: GuestPtr<u16>,
    kind: u32,
    data: GuestPtr<u8>,
    size: u32,
) -> Win32 {
    set_below(key, sub, name, Given { kind, at: data, size }).into()
}

/// `LSTATUS RegSetKeyValueA(HKEY hKey, LPCSTR lpSubKey, LPCSTR lpValueName, DWORD dwType,
/// LPCVOID lpData, DWORD cbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSetKeyValueA(
    key: HKey,
    sub: GuestPtr<u8>,
    name: GuestPtr<u8>,
    kind: u32,
    data: GuestPtr<u8>,
    size: u32,
) -> Win32 {
    set_below(key, sub, name, Given { kind, at: data, size }).into()
}

fn delete_below<T: Form>(key: HKey, sub: GuestPtr<T>, value: GuestPtr<T>) -> R<()> {
    touch!(sub, value);
    let (sub, value) = (name(sub)?, name(value)?);
    Key::of(key)?.at(sub.units(), ka::SET_VALUE)?.delete_value(value.units())
}

/// `LSTATUS RegDeleteValueW(HKEY hKey, LPCWSTR lpValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteValueW(key: HKey, name: GuestPtr<u16>) -> Win32 {
    delete_below(key, GuestPtr::null(), name).into()
}

/// `LSTATUS RegDeleteValueA(HKEY hKey, LPCSTR lpValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteValueA(key: HKey, name: GuestPtr<u8>) -> Win32 {
    delete_below(key, GuestPtr::null(), name).into()
}

/// `LSTATUS RegDeleteKeyValueW(HKEY hKey, LPCWSTR lpSubKey, LPCWSTR lpValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyValueW(key: HKey, sub: GuestPtr<u16>, name: GuestPtr<u16>) -> Win32 {
    delete_below(key, sub, name).into()
}

/// `LSTATUS RegDeleteKeyValueA(HKEY hKey, LPCSTR lpSubKey, LPCSTR lpValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyValueA(key: HKey, sub: GuestPtr<u8>, name: GuestPtr<u8>) -> Win32 {
    delete_below(key, sub, name).into()
}
