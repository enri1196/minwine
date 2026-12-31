//! What a key has below it: `RegEnumKeyEx`, `RegEnumValue`, `RegQueryInfoKey`, and the trees
//! that are deleted and copied. A key of the user's half of `HKEY_CLASSES_ROOT` has the
//! machine's keys and values too (D307): they are one list, sorted by name, in which the
//! user's comes before the machine's of the same name and hides it.

use alloc::vec::Vec;
use core::ops::Range;

use nt_types::abi::{
    FileTime, KeyBasicInformation, KeyFullInformation, KeyNodeInformation, KeyValueBasicInformation, SecurityDescriptor,
};
use nt_types::registry::{access as ka, key_class as kc, options as ko, value_class as vc};

use super::key::{Info, Key, New, OpenKey, Predefined, name_of, push, query};
use super::security::key_security;
use super::value::{Form, Value, delete, name, room_of, store, tell};
use crate::answer::*;
use crate::handle::HKey;
use crate::imports::ProcessHeap;
use crate::nt::imports as ntdll;
use crate::ptr::{GuestPtr, GuestSlice, keeping, start_of};
use crate::text::*;
use crate::touch;

/// The information `class` of the key `index` below `key`.
pub fn nth_key(key: HKey, index: u32, class: u32) -> R<Info> {
    Info::ask(|to, room, needed| ntdll::NtEnumerateKey(key, index, class, to, room, needed))
}

/// What is listed: a key's keys or its values.
#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Keys,
    Values,
}

impl What {
    /// Add the name of `key`'s entry `index` to `names`: `ERROR_NO_MORE_ITEMS` behind the last.
    fn name(self, key: HKey, index: u32, names: &mut Units) -> R<()> {
        let info = match self {
            What::Keys => nth_key(key, index, kc::BASIC)?,
            What::Values => {
                Info::ask(|to, room, needed| ntdll::NtEnumerateValueKey(key, index, vc::BASIC, to, room, needed))?
            }
        };
        let name = match self {
            What::Keys => info.behind::<KeyBasicInformation>(info.head::<KeyBasicInformation>().name_length),
            What::Values => {
                info.behind::<KeyValueBasicInformation>(info.head::<KeyValueBasicInformation>().name_length)
            }
        };
        names.try_reserve(name.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        names.extend_from_slice(name);
        Ok(())
    }

    /// The access that the machine's key is opened with.
    fn access(self) -> u32 {
        match self {
            What::Keys => ka::ENUMERATE_SUB_KEYS,
            What::Values => ka::QUERY_VALUE,
        }
    }
}

/// An entry of the two halves' list.
struct Entry {
    /// Its name, in the list's names.
    name: Range<usize>,
    /// The machine's, not the user's.
    machine: bool,
    /// Its index among its own key's.
    index: u32,
}

/// The keys or the values of `user` and `machine` as one list.
fn merged(user: HKey, machine: HKey, what: What) -> R<Vec<Entry, ProcessHeap>> {
    let (mut names, mut entries): (Units, _) = (with_room(0)?, with_room(0)?);
    for (key, machine) in [(user, false), (machine, true)] {
        for index in 0.. {
            let from = names.len();
            match what.name(key, index, &mut names) {
                Ok(()) => push(&mut entries, Entry { name: from..names.len(), machine, index })?,
                Err(NO_MORE_ITEMS) => break,
                Err(e) => return Err(e),
            }
        }
    }
    let upcased = |entry: &Entry| names[entry.name.clone()].iter().map(|&unit| rtl::case::upcase(unit));
    entries.sort_unstable_by(|a, b| upcased(a).cmp(upcased(b)).then(a.machine.cmp(&b.machine)));
    entries.dedup_by(|b, a| upcased(a).eq(upcased(b)));
    Ok(entries)
}

impl Key {
    /// Read the entry `index` of the key's list with `read`, which gets the key that has it and
    /// its index there.
    fn entry<T>(&self, what: What, index: u32, read: impl Fn(HKey, u32) -> R<T>) -> R<T> {
        let Some(machine) = self.counterpart(what.access()) else { return read(self.handle(), index) };
        let entries = merged(self.handle(), machine.handle(), what)?;
        let entry = entries.get(index as usize).ok_or(NO_MORE_ITEMS)?;
        read(if entry.machine { machine.handle() } else { self.handle() }, entry.index)
    }

    /// The value `index`.
    pub fn nth_value(&self, index: u32) -> R<Value> {
        self.entry(What::Values, index, Value::nth)
    }
}

/// `name` and a NUL to `room`, whose size at `size` becomes the name's: `ERROR_MORE_DATA`
/// when they do not fit (run r3).
fn give<T: Form>(name: &[u16], room: GuestSlice<T>, size: GuestPtr<u32>) -> R<()> {
    if T::count(name) >= room.len() {
        T::cut(name, room)?;
        return Err(Win32::MORE_DATA);
    }
    size.write(answer(name, room)?);
    Ok(())
}

/// The program's room for a name and its class, and the places of their sizes.
#[derive(Clone, Copy)]
pub struct Room<T> {
    pub name: GuestPtr<T>,
    pub name_size: GuestPtr<u32>,
    pub class: GuestPtr<T>,
    pub class_size: GuestPtr<u32>,
}

/// The key `index` below `key` as `RegEnumKeyEx` gives it.
pub fn enum_key<T: Form>(
    key: HKey,
    index: u32,
    to: Room<T>,
    reserved: GuestPtr<u32>,
    time: GuestPtr<FileTime>,
) -> R<()> {
    let no_class_size = !to.class.is_null() && to.class_size.is_null();
    if to.name.is_null() || to.name_size.is_null() || !reserved.is_null() || no_class_size {
        return Err(Win32::INVALID_PARAMETER);
    }
    touch_out(to.name_size);
    touch_out(to.class_size);
    let (name, room) = (room_of(to.name, to.name_size), room_of(to.class, to.class_size));
    let info = Key::of(key)?.entry(What::Keys, index, |key, index| nth_key(key, index, kc::NODE));
    if info.as_ref().err() == Some(&NO_MORE_ITEMS) && !to.class_size.is_null() {
        // Past the last key there is a class of no length (run B43).
        to.class_size.write(0);
    }
    let info = info?;
    // The places are not looked at before there is a key for them (run B32).
    keeping(info, |info| {
        let head: KeyNodeInformation = info.head();
        let class = info.units(head.class_offset, head.class_length);
        let class_fits = to.class.is_null() || T::count(class) < room.len();
        if class_fits || T::NAME_WITHOUT_CLASS {
            give(info.behind::<KeyNodeInformation>(head.name_length), name, to.name_size)?;
        }
        if !class_fits {
            if !T::NAME_WITHOUT_CLASS {
                to.class_size.write(0);
            } else if !room.is_empty() {
                T::cut_class(class, room)?;
            }
            return Err(Win32::MORE_DATA);
        }
        if !to.class.is_null() {
            to.class_size.write(answer(class, room)?);
        }
        if !time.is_null() {
            time.cast::<i64>().write(head.last_write_time);
        }
        Ok(())
    })
    .1
}

/// `LSTATUS RegEnumKeyExW(HKEY hKey, DWORD dwIndex, LPWSTR lpName, LPDWORD lpcchName,
/// LPDWORD lpReserved, LPWSTR lpClass, LPDWORD lpcchClass, PFILETIME lpftLastWriteTime)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegEnumKeyExW(
    key: HKey,
    index: u32,
    name: GuestPtr<u16>,
    name_size: GuestPtr<u32>,
    reserved: GuestPtr<u32>,
    class: GuestPtr<u16>,
    class_size: GuestPtr<u32>,
    time: GuestPtr<FileTime>,
) -> Win32 {
    enum_key(key, index, Room { name, name_size, class, class_size }, reserved, time).into()
}

/// `LSTATUS RegEnumKeyExA(HKEY hKey, DWORD dwIndex, LPSTR lpName, LPDWORD lpcchName,
/// LPDWORD lpReserved, LPSTR lpClass, LPDWORD lpcchClass, PFILETIME lpftLastWriteTime)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegEnumKeyExA(
    key: HKey,
    index: u32,
    name: GuestPtr<u8>,
    name_size: GuestPtr<u32>,
    reserved: GuestPtr<u32>,
    class: GuestPtr<u8>,
    class_size: GuestPtr<u32>,
    time: GuestPtr<FileTime>,
) -> Win32 {
    enum_key(key, index, Room { name, name_size, class, class_size }, reserved, time).into()
}

/// The program's places for a value's name, type and data.
#[derive(Clone, Copy)]
struct Places<T> {
    name: GuestPtr<T>,
    name_size: GuestPtr<u32>,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
}

fn enum_value<T: Form>(key: HKey, index: u32, to: Places<T>, reserved: GuestPtr<u32>) -> R<()> {
    let no_size = !to.data.is_null() && to.size.is_null();
    if to.name.is_null() || to.name_size.is_null() || !reserved.is_null() || no_size {
        return Err(Win32::INVALID_PARAMETER);
    }
    touch_out(to.name_size);
    touch_out(to.kind);
    touch_out(to.size);
    let (name, room) = (room_of(to.name, to.name_size), room_of(to.data, to.size));
    let value = Key::of(key)?.nth_value(index);
    if value.as_ref().err() == Some(&NO_MORE_ITEMS) && T::NOTHING_PAST_THE_END {
        // Past the last value W tells of one without a type, and without data if only its size
        // is asked for (run B43).
        tell(to.kind, 0);
        if to.data.is_null() {
            tell(to.size, 0);
        }
    }
    let value = value?;
    // The places are not looked at before there is a value for them (run B32).
    keeping(value, |value| {
        keeping(T::data(value)?, |data| {
            tell(to.kind, value.kind);
            tell(to.size, data.len() as u32);
            // The name stays when only the data does not fit (run B30), and the data when only
            // the end of the name does not (run B31).
            let named = if T::count(value.name()) < name.len() {
                to.name_size.write(answer(value.name(), name)?);
                true
            } else if T::cut(value.name(), name)? {
                false
            } else {
                return Err(Win32::MORE_DATA);
            };
            if !to.data.is_null() {
                value.put(data, room)?;
            }
            if named { Ok(()) } else { Err(Win32::MORE_DATA) }
        })
        .1
    })
    .1
}

/// `LSTATUS RegEnumValueW(HKEY hKey, DWORD dwIndex, LPWSTR lpValueName,
/// LPDWORD lpcchValueName, LPDWORD lpReserved, LPDWORD lpType, LPBYTE lpData,
/// LPDWORD lpcbData)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegEnumValueW(
    key: HKey,
    index: u32,
    name: GuestPtr<u16>,
    name_size: GuestPtr<u32>,
    reserved: GuestPtr<u32>,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> Win32 {
    enum_value(key, index, Places { name, name_size, kind, data, size }, reserved).into()
}

/// `LSTATUS RegEnumValueA(HKEY hKey, DWORD dwIndex, LPSTR lpValueName,
/// LPDWORD lpcchValueName, LPDWORD lpReserved, LPDWORD lpType, LPBYTE lpData,
/// LPDWORD lpcbData)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegEnumValueA(
    key: HKey,
    index: u32,
    name: GuestPtr<u8>,
    name_size: GuestPtr<u32>,
    reserved: GuestPtr<u32>,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> Win32 {
    enum_value(key, index, Places { name, name_size, kind, data, size }, reserved).into()
}

// ------------------------------------------------------------ RegQueryInfoKey

/// What `RegQueryInfoKey` tells of a key beside its class. Names' lengths are in units, in
/// the A form too.
#[derive(Clone, Copy, Default)]
struct Counts {
    keys: u32,
    longest_key: u32,
    longest_class: u32,
    values: u32,
    longest_name: u32,
    longest_data: u32,
    /// The bytes of its security descriptor.
    security: u32,
    written: i64,
}

impl Counts {
    /// Those of `key` alone, and its class.
    fn read(key: HKey) -> R<(Counts, Units)> {
        let info = query(key, kc::FULL)?;
        let head: KeyFullInformation = info.head();
        let counts = Counts {
            keys: head.sub_keys,
            longest_key: head.max_name_len / 2,
            longest_class: head.max_class_len / 2,
            values: head.values,
            longest_name: head.max_value_name_len / 2,
            longest_data: head.max_value_data_len,
            security: 0,
            written: head.last_write_time,
        };
        Ok((counts, units_of(info.units(head.class_offset, head.class_length))?))
    }

    /// Those of `key` as the program sees it.
    fn of(key: HKey) -> R<(Counts, Units)> {
        if Predefined::of(key) == Some(Predefined::Performance) {
            // Nothing at all (run r3).
            return Ok((Counts::default(), with_room(0)?));
        }
        let key = Key::of(key)?;
        let (mut counts, class) = Counts::read(key.handle())?;
        if let Some(machine) = key.counterpart(ka::READ) {
            let (other, _) = Counts::read(machine.handle())?;
            counts = Counts {
                keys: merged(key.handle(), machine.handle(), What::Keys)?.len() as u32,
                longest_key: counts.longest_key.max(other.longest_key),
                longest_class: counts.longest_class.max(other.longest_class),
                values: merged(key.handle(), machine.handle(), What::Values)?.len() as u32,
                longest_name: counts.longest_name.max(other.longest_name),
                longest_data: counts.longest_data.max(other.longest_data),
                ..counts
            };
        }
        // `OWNER`, `GROUP` and `DACL_SECURITY_INFORMATION`: how much room it needs is all that
        // is asked.
        key_security(key.handle(), 7, GuestPtr::<SecurityDescriptor>::null(), 0, GuestPtr::of(&mut counts.security));
        Ok((counts, class))
    }
}

/// The program's places for a key's class and [`Counts`].
#[derive(Clone, Copy)]
struct InfoPlaces<T> {
    class: GuestPtr<T>,
    class_size: GuestPtr<u32>,
    /// In the order of the function's arguments.
    counts: [GuestPtr<u32>; 7],
    written: GuestPtr<FileTime>,
}

impl<T: Form> InfoPlaces<T> {
    fn fill(self, key: HKey, reserved: GuestPtr<u32>) -> R<()> {
        if !reserved.is_null() || (!self.class.is_null() && self.class_size.is_null()) {
            return Err(Win32::INVALID_PARAMETER);
        }
        touch_out(self.class_size);
        self.counts.into_iter().for_each(touch_out);
        touch_out(self.written);
        let room = room_of(self.class, self.class_size);
        touch_room(room);
        let (counts, class) = Counts::of(key)?;
        let Counts { keys, longest_key, longest_class, values, longest_name, longest_data, security, written } = counts;
        let numbers = [keys, longest_key, longest_class, values, longest_name, longest_data, security];
        self.counts.into_iter().zip(numbers).for_each(|(to, n)| tell(to, n));
        if !self.written.is_null() {
            self.written.cast::<i64>().write(written);
        }
        self.give_class(&class, room)
    }

    /// The class; no room for it is no failure (run B30).
    fn give_class(self, class: &[u16], room: GuestSlice<T>) -> R<()> {
        if self.class_size.is_null() || (!self.class.is_null() && room.is_empty()) {
            return Ok(());
        }
        if self.class.is_null() || T::count(class) < room.len() {
            self.class_size.write(T::count(class) as u32);
            return if self.class.is_null() { Ok(()) } else { answer(class, room).map(|_| ()) };
        }
        self.class_size.write(T::cut_class(class, room)? as u32);
        Err(Win32::MORE_DATA)
    }
}

/// `LSTATUS RegQueryInfoKeyW(HKEY hKey, LPWSTR lpClass, LPDWORD lpcchClass, LPDWORD
/// lpReserved, LPDWORD lpcSubKeys, LPDWORD lpcbMaxSubKeyLen, LPDWORD lpcbMaxClassLen,
/// LPDWORD lpcValues, LPDWORD lpcbMaxValueNameLen, LPDWORD lpcbMaxValueLen,
/// LPDWORD lpcbSecurityDescriptor, PFILETIME lpftLastWriteTime)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegQueryInfoKeyW(
    key: HKey,
    class: GuestPtr<u16>,
    class_size: GuestPtr<u32>,
    reserved: GuestPtr<u32>,
    keys: GuestPtr<u32>,
    longest_key: GuestPtr<u32>,
    longest_class: GuestPtr<u32>,
    values: GuestPtr<u32>,
    longest_name: GuestPtr<u32>,
    longest_data: GuestPtr<u32>,
    security: GuestPtr<u32>,
    written: GuestPtr<FileTime>,
) -> Win32 {
    let counts = [keys, longest_key, longest_class, values, longest_name, longest_data, security];
    InfoPlaces { class, class_size, counts, written }.fill(key, reserved).into()
}

/// `LSTATUS RegQueryInfoKeyA(HKEY hKey, LPSTR lpClass, LPDWORD lpcchClass, LPDWORD
/// lpReserved, LPDWORD lpcSubKeys, LPDWORD lpcbMaxSubKeyLen, LPDWORD lpcbMaxClassLen,
/// LPDWORD lpcValues, LPDWORD lpcbMaxValueNameLen, LPDWORD lpcbMaxValueLen,
/// LPDWORD lpcbSecurityDescriptor, PFILETIME lpftLastWriteTime)`: the longest data in UTF-16
/// bytes (run r3).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegQueryInfoKeyA(
    key: HKey,
    class: GuestPtr<u8>,
    class_size: GuestPtr<u32>,
    reserved: GuestPtr<u32>,
    keys: GuestPtr<u32>,
    longest_key: GuestPtr<u32>,
    longest_class: GuestPtr<u32>,
    values: GuestPtr<u32>,
    longest_name: GuestPtr<u32>,
    longest_data: GuestPtr<u32>,
    security: GuestPtr<u32>,
    written: GuestPtr<FileTime>,
) -> Win32 {
    let counts = [keys, longest_key, longest_class, values, longest_name, longest_data, security];
    InfoPlaces { class, class_size, counts, written }.fill(key, reserved).into()
}

// ------------------------------------------------------------ trees

/// Delete every key and value below `key`, depth first.
fn clear(key: HKey) -> R<()> {
    let mut names: Units = with_room(0)?;
    loop {
        names.clear();
        match What::Keys.name(key, 0, &mut names) {
            Ok(()) => {}
            Err(NO_MORE_ITEMS) => break,
            Err(e) => return Err(e),
        }
        let below = OpenKey::open(key, &names, ka::ALL, ko::OPEN_LINK)?;
        let cleared = clear(below.handle());
        let deleted = check(ntdll::NtDeleteKey(below.handle()));
        cleared.and(deleted)?;
    }
    loop {
        names.clear();
        match What::Values.name(key, 0, &mut names) {
            Ok(()) => delete(key, &names)?,
            Err(NO_MORE_ITEMS) => return Ok(()),
            Err(e) => return Err(e),
        }
    }
}

fn delete_tree<T: Form>(key: HKey, sub: GuestPtr<T>) -> R<()> {
    touch!(sub);
    // A long name is not refused as elsewhere (run B30).
    let sub = name(sub).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    let key = Key::of(key)?.at(sub.units(), ka::ALL)?;
    clear(key.handle())?;
    if sub.units().is_empty() { Ok(()) } else { check(ntdll::NtDeleteKey(key.handle())) }
}

/// `LSTATUS RegDeleteTreeW(HKEY hKey, LPCWSTR lpSubKey)`: the subkey and everything below it;
/// with no subkey, the key's subkeys and values.
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteTreeW(key: HKey, sub: GuestPtr<u16>) -> Win32 {
    delete_tree(key, sub).into()
}

/// `LSTATUS RegDeleteTreeA(HKEY hKey, LPCSTR lpSubKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteTreeA(key: HKey, sub: GuestPtr<u8>) -> Win32 {
    delete_tree(key, sub).into()
}

fn delete_key<T: Form>(key: HKey, sub: GuestPtr<T>, access: u32, reserved: u32) -> R<()> {
    if sub.is_null() || reserved != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    touch!(sub);
    let sub = name(sub)?;
    let (key, _) = Key::of(key)?.open(sub.units(), ka::DELETE | access & ka::WOW64_RES, 0)?;
    check(ntdll::NtDeleteKey(key.handle()))
}

/// `LSTATUS RegDeleteKeyExW(HKEY hKey, LPCWSTR lpSubKey, REGSAM samDesired, DWORD Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyExW(key: HKey, sub: GuestPtr<u16>, access: u32, reserved: u32) -> Win32 {
    delete_key(key, sub, access, reserved).into()
}

/// `LSTATUS RegDeleteKeyExA(HKEY hKey, LPCSTR lpSubKey, REGSAM samDesired, DWORD Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyExA(key: HKey, sub: GuestPtr<u8>, access: u32, reserved: u32) -> Win32 {
    delete_key(key, sub, access, reserved).into()
}

/// Is `path` the key `of`, or below it?
fn is_in(path: &[u16], of: &[u16]) -> bool {
    let same = |a: &[u16], b: &[u16]| a.iter().zip(b).all(|(&a, &b)| rtl::case::upcase(a) == rtl::case::upcase(b));
    path.len() >= of.len() && same(path, of) && path.get(of.len()).is_none_or(|&next| next == super::key::BACKSLASH)
}

/// Copy the values and the keys of `from` to `to`, whose full name is `place`. A key that
/// `to` is in cannot be copied there: each copy would have another below it.
fn copy_tree(from: HKey, to: HKey, place: &[u16]) -> R<()> {
    for index in 0.. {
        let value = match Value::nth(from, index) {
            Ok(value) => value,
            Err(NO_MORE_ITEMS) => break,
            Err(e) => return Err(e),
        };
        let data = value.bytes();
        store(to, value.name(), value.kind, start_of(data), data.len() as u32)?;
    }
    for index in 0.. {
        let info = match nth_key(from, index, kc::NODE) {
            Ok(info) => info,
            Err(NO_MORE_ITEMS) => break,
            Err(e) => return Err(e),
        };
        let head: KeyNodeInformation = info.head();
        let name = info.behind::<KeyNodeInformation>(head.name_length);
        let class = Some(info.units(head.class_offset, head.class_length)).filter(|class| !class.is_empty());
        let source = OpenKey::open(from, name, ka::READ, 0)?;
        let (copy, _) = OpenKey::create(to, name, &New { access: ka::ALL, class, ..New::default() })?;
        // Windows has made the key when it says so (run B32).
        if is_in(place, &name_of(source.handle())?) {
            return Err(Win32::INVALID_PARAMETER);
        }
        copy_tree(source.handle(), copy.handle(), place)?;
    }
    Ok(())
}

/// Do the keys have one class, but for its case, or both none? One that cannot be asked has
/// any (inferred).
fn of_one_class(a: HKey, b: HKey) -> R<bool> {
    let (a, b) = match (query(a, kc::FULL), query(b, kc::FULL)) {
        (Err(Win32::ACCESS_DENIED), _) | (_, Err(Win32::ACCESS_DENIED)) => return Ok(true),
        (a, b) => (a?, b?),
    };
    fn class(info: &Info) -> impl Iterator<Item = u16> {
        let head: KeyFullInformation = info.head();
        info.units(head.class_offset, head.class_length).iter().map(|&c| rtl::case::upcase(c))
    }
    Ok(class(&a).eq(class(&b)))
}

/// Windows copies between keys of one class only (runs B33 and B34).
fn copy<T: Form>(from: HKey, sub: GuestPtr<T>, to: HKey) -> R<()> {
    touch!(sub);
    let sub = name(sub)?;
    let to = Key::of(to)?;
    let from = Key::of(from)?.at(sub.units(), ka::READ)?;
    if !of_one_class(from.handle(), to.handle())? {
        return Err(Win32::INVALID_PARAMETER);
    }
    let place = name_of(to.handle())?;
    copy_tree(from.handle(), to.handle(), &place)
}

/// `LSTATUS RegCopyTreeW(HKEY hKeySrc, LPCWSTR lpSubKey, HKEY hKeyDest)`
#[unsafe(no_mangle)]
pub extern "system" fn RegCopyTreeW(from: HKey, sub: GuestPtr<u16>, to: HKey) -> Win32 {
    copy(from, sub, to).into()
}
