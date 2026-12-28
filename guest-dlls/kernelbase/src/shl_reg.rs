//! shlwapi's user-specific registry keys (`api-ms-win-downlevel-shlwapi-l1-1-0`,
//! M11, D1324): kernelbase's copy, which shlwapi.dll forwards to. An `HUSKEY`
//! is a [`UsKey`] block with one path opened under `HKEY_CURRENT_USER` and
//! `HKEY_LOCAL_MACHINE`; `shell::uskey` says which of the two a flag names.
//!
//! The functions of the group that no API set names are shlwapi's own
//! (`reg.rs` there), over the same block.

use guest_common::{field, handle_types};
use nt_types::registry::{access as ka, value_type as ty};
use nt_types::{narrow, wide};
use shell::uskey::{self, Roots, UsKey};

use crate::answer::*;
use crate::env;
use crate::handle::HKey;
use crate::imports::HeapBlock;
use crate::ptr::{GuestPtr, GuestSlice};
use crate::registry::key::{Key, New, OpenKey, Predefined, below, joined};
use crate::registry::list::{self, Room};
use crate::registry::value::{self, Form, Given, Value};
use crate::registry::{self, open_key};
use crate::text::*;
use crate::touch;

handle_types! {
    /// `HUSKEY`: a [`UsKey`] block, or a predefined `HKEY`.
    HUsKey;
}

impl HUsKey {
    /// The key itself, when the handle is a predefined one.
    fn predefined(self) -> Option<HKey> {
        let key = HKey::from_wide(self.wide());
        Predefined::of(key).map(|_| key)
    }

    /// The block of a handle that is open.
    fn block(self) -> R<GuestPtr<UsKey>> {
        let block = GuestPtr::new(self.wide());
        if block.is_null() || field!(block, UsKey.magic).read() != UsKey::MAGIC {
            return Err(Win32::INVALID_HANDLE);
        }
        Ok(block)
    }

    /// Its keys. A predefined `HKEY` stands for itself under both roots (Learn allows them
    /// for `SHRegQueryUSValue`).
    fn keys(self) -> R<Keys> {
        if let Some(key) = self.predefined() {
            return Ok(Keys { user: key, machine: key });
        }
        self.block().map(Keys::of)
    }

    /// The path that it was opened with.
    fn path(self) -> R<Units> {
        if self.is_null() || self.predefined().is_some() {
            return with_room(0);
        }
        let path = GuestPtr::<u16>::new(wide(field!(self.block()?, UsKey.path).read()));
        copy_in(GuestSlice::new(path, u16::length(path)), 0)
    }
}

/// The keys of an `HUSKEY` under the two roots, NULL for one that is not there.
#[derive(Clone, Copy)]
struct Keys {
    user: HKey,
    machine: HKey,
}

impl Keys {
    const ROOTS: Keys = Keys { user: HKey::CURRENT_USER, machine: HKey::LOCAL_MACHINE };

    fn of(block: GuestPtr<UsKey>) -> Keys {
        let key = |key| HKey::from_wide(nt_types::wide_s(key));
        Keys { user: key(field!(block, UsKey.user).read()), machine: key(field!(block, UsKey.machine).read()) }
    }

    /// Those that a value is looked for in, the user's first.
    fn searched(self, ignore_user: bool) -> impl Iterator<Item = HKey> {
        [if ignore_user { HKey::NULL } else { self.user }, self.machine].into_iter().filter(|key| !key.is_null())
    }
}

/// A path opened below the two roots: closed when dropped, unless it becomes a handle.
struct Pair {
    user: Option<OpenKey>,
    machine: Option<OpenKey>,
}

impl Pair {
    /// `path` opened below the roots, or below `relative`'s keys. It is open when one of the
    /// two is; the error of none is the machine's (inferred).
    fn open(path: &[u16], access: u32, relative: HUsKey, ignore_user: bool) -> R<Pair> {
        let roots = if relative.is_null() { Keys::ROOTS } else { relative.keys()? };
        let open = |root: HKey| {
            if root.is_null() { Err(Win32::FILE_NOT_FOUND) } else { open_key(root, path, 0, access) }
        };
        let user = if ignore_user { None } else { open(roots.user).ok() };
        match open(roots.machine) {
            Err(e) if user.is_none() => Err(e),
            machine => Ok(Pair { user, machine: machine.ok() }),
        }
    }

    fn keys(&self) -> Keys {
        let key = |key: &Option<OpenKey>| key.as_ref().map_or(HKey::NULL, OpenKey::handle);
        Keys { user: key(&self.user), machine: key(&self.machine) }
    }

    /// The program's handle of the keys, whose path below the roots is `path`.
    fn into_handle(self, path: &[u16]) -> R<HUsKey> {
        let path = joined(&[path, &[0]])?;
        let text = HeapBlock::new(size_of_val(&path[..]) as u64).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        let handle = HeapBlock::new(size_of::<UsKey>() as u64).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        put(GuestPtr::new(text.addr()), &path);
        let block = GuestPtr::<UsKey>::new(handle.addr());
        let raw = |key: Option<OpenKey>| narrow(key.map_or(0, |key| key.into_handle().wide()));
        field!(block, UsKey.magic).write(UsKey::MAGIC);
        field!(block, UsKey.user).write(raw(self.user));
        field!(block, UsKey.machine).write(raw(self.machine));
        field!(block, UsKey.path).write(narrow(text.into_raw()));
        Ok(HUsKey::from_wide(handle.into_raw()))
    }
}

/// `LONG SHRegCloseUSKey(HUSKEY hUSKey)`: a predefined key stays open. Of two threads that
/// close one handle, one does it, and the other is told `ERROR_INVALID_HANDLE`.
#[unsafe(no_mangle)]
pub extern "system" fn SHRegCloseUSKey(key: HUsKey) -> Win32 {
    let close = || {
        if key.predefined().is_some() {
            return Ok(());
        }
        let block = key.block()?;
        if field!(block, UsKey.magic).swap(0) != UsKey::MAGIC {
            return Err(Win32::INVALID_HANDLE);
        }
        let Keys { user, machine } = Keys::of(block);
        drop(HeapBlock::from_raw(wide(field!(block, UsKey.path).read())));
        drop(HeapBlock::from_raw(key.wide()));
        let close = |key: HKey| if key.is_null() { Win32::SUCCESS } else { registry::RegCloseKey(key) };
        let (user, machine) = (close(user), close(machine));
        [user, machine].into_iter().find(|e| !e.is_success()).map_or(Ok(()), Err)
    };
    close().into()
}

fn open<T: Form>(path: GuestPtr<T>, access: u32, relative: HUsKey, out: GuestPtr<HUsKey>, ignore_user: bool) -> R<()> {
    given(out)?.write(HUsKey::NULL);
    let path = given(path)?;
    touch!(path);
    let path = value::name(path)?;
    let full = below(&relative.path()?, path.units())?;
    out.write(Pair::open(path.units(), access, relative, ignore_user)?.into_handle(&full)?);
    Ok(())
}

/// `LONG SHRegOpenUSKeyA(PCSTR pszPath, REGSAM samDesired, HUSKEY hRelativeUSKey,
/// HUSKEY *phNewUSKey, BOOL fIgnoreHKCU)`
#[unsafe(no_mangle)]
pub extern "system" fn SHRegOpenUSKeyA(
    path: GuestPtr<u8>,
    access: u32,
    relative: HUsKey,
    out: GuestPtr<HUsKey>,
    ignore: u32,
) -> Win32 {
    open(path, access, relative, out, ignore != 0).into()
}

/// `LONG SHRegOpenUSKeyW(PCWSTR pwzPath, REGSAM samDesired, HUSKEY hRelativeUSKey,
/// HUSKEY *phNewUSKey, BOOL fIgnoreHKCU)`
#[unsafe(no_mangle)]
pub extern "system" fn SHRegOpenUSKeyW(
    path: GuestPtr<u16>,
    access: u32,
    relative: HUsKey,
    out: GuestPtr<HUsKey>,
    ignore: u32,
) -> Win32 {
    open(path, access, relative, out, ignore != 0).into()
}

fn enum_key<T: Form>(key: HUsKey, index: u32, name: GuestPtr<T>, size: GuestPtr<u32>, flags: u32) -> R<()> {
    let keys = key.keys()?;
    let read = uskey::reads(flags, keys.user.wide(), keys.machine.wide()).ok_or(Win32::INVALID_PARAMETER)?;
    if read == 0 {
        return Err(Win32::FILE_NOT_FOUND);
    }
    let room = Room { name, name_size: size, class: GuestPtr::null(), class_size: GuestPtr::null() };
    list::enum_key(HKey::from_wide(read), index, room, GuestPtr::null(), GuestPtr::null())
}

/// `LONG SHRegEnumUSKeyA(HUSKEY hUSKey, DWORD dwIndex, PSTR pszName, LPDWORD pcchName,
/// SHREGENUM_FLAGS enumRegFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn SHRegEnumUSKeyA(
    key: HUsKey,
    index: u32,
    name: GuestPtr<u8>,
    size: GuestPtr<u32>,
    flags: u32,
) -> Win32 {
    enum_key(key, index, name, size, flags).into()
}

/// `LONG SHRegEnumUSKeyW(HUSKEY hUSKey, DWORD dwIndex, PWSTR pszName, LPDWORD pcchName,
/// SHREGENUM_FLAGS enumRegFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn SHRegEnumUSKeyW(
    key: HUsKey,
    index: u32,
    name: GuestPtr<u16>,
    size: GuestPtr<u32>,
    flags: u32,
) -> Win32 {
    enum_key(key, index, name, size, flags).into()
}

fn delete<T: Form>(key: HUsKey, name: GuestPtr<T>, flags: u32) -> R<()> {
    touch!(name);
    let (keys, name) = (key.keys()?, value::name(name)?);
    let delete = |key: HKey| {
        if key.is_null() { Err(Win32::FILE_NOT_FOUND) } else { Key::of(key)?.delete_value(name.units()) }
    };
    match uskey::roots(flags).ok_or(Win32::INVALID_PARAMETER)? {
        Roots::User => delete(keys.user),
        Roots::Machine => delete(keys.machine),
        Roots::Either => match delete(keys.user) {
            Err(Win32::FILE_NOT_FOUND) => delete(keys.machine),
            deleted => deleted,
        },
        Roots::Both => match (delete(keys.user), delete(keys.machine)) {
            (Err(Win32::FILE_NOT_FOUND), other) | (other, Err(Win32::FILE_NOT_FOUND)) => other,
            (user, machine) => user.and(machine),
        },
    }
}

/// `LONG SHRegDeleteUSValueA(HUSKEY hUSKey, PCSTR pszValue, SHREGDEL_FLAGS delRegFlags)`:
/// from both, it succeeds when one had it (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SHRegDeleteUSValueA(key: HUsKey, name: GuestPtr<u8>, flags: u32) -> Win32 {
    delete(key, name, flags).into()
}

/// `LONG SHRegDeleteUSValueW(HUSKEY hUSKey, PCWSTR pwzValue, SHREGDEL_FLAGS delRegFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn SHRegDeleteUSValueW(key: HUsKey, name: GuestPtr<u16>, flags: u32) -> Win32 {
    delete(key, name, flags).into()
}

/// The value `name` by `RegQueryValueEx`, of the user's key unless it is ignored and else of
/// the machine's, or the default data (Learn).
#[derive(Clone, Copy)]
struct Query<T> {
    name: GuestPtr<T>,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
    ignore_user: bool,
    default: GuestSlice<u8>,
}

impl<T: Form> Query<T> {
    /// Fault at a place that cannot be, before anything is opened.
    fn touch(self) -> Self {
        touch!(self.name);
        touch_out(self.kind);
        touch_out(self.size);
        touch_room(value::room_of(self.data, self.size));
        if !self.default.is_empty() {
            self.default.ptr().read_once();
        }
        self
    }

    fn from(self, keys: Keys) -> R<()> {
        let had = if self.size.is_null() { 0 } else { self.size.read() };
        let mut answer = Err(Win32::FILE_NOT_FOUND);
        for key in keys.searched(self.ignore_user) {
            value::tell(self.size, had);
            answer = value::query(key, self.name, GuestPtr::null(), self.kind, self.data, self.size);
            if answer != Err(Win32::FILE_NOT_FOUND) {
                break;
            }
        }
        answer.or_else(|e| self.otherwise(e, had))
    }

    /// The default data for the error `e`, when there is one.
    fn otherwise(self, e: Win32, had: u32) -> R<()> {
        if self.default.is_empty() || (self.size.is_null() && !self.data.is_null()) {
            return Err(e);
        }
        value::tell(self.size, self.default.len() as u32);
        if self.data.is_null() {
            return Ok(());
        }
        if (had as usize) < self.default.len() {
            return Err(Win32::MORE_DATA);
        }
        put(self.data, &copy_in(self.default, 0)?);
        Ok(())
    }

    /// The value of the key `path` below the roots.
    fn of_path(self, path: GuestPtr<T>) -> R<()> {
        let path = given(path)?;
        touch!(path);
        let query = self.touch();
        let path = value::name(path)?;
        match Pair::open(path.units(), ka::QUERY_VALUE, HUsKey::NULL, query.ignore_user) {
            Ok(pair) => query.from(pair.keys()),
            Err(e) => query.otherwise(e, if query.size.is_null() { 0 } else { query.size.read() }),
        }
    }
}

/// `LONG SHRegQueryUSValueA(HUSKEY hUSKey, PCSTR pszValue, DWORD *pdwType, void *pvData,
/// DWORD *pcbData, BOOL fIgnoreHKCU, void *pvDefaultData, DWORD dwDefaultDataSize)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SHRegQueryUSValueA(
    key: HUsKey,
    name: GuestPtr<u8>,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
    ignore: u32,
    default: GuestPtr<u8>,
    default_size: u32,
) -> Win32 {
    let query = Query { name, kind, data, size, ignore_user: ignore != 0, default: room_at(default, default_size) };
    key.keys().and_then(|keys| query.touch().from(keys)).into()
}

/// `LONG SHRegQueryUSValueW(HUSKEY hUSKey, PCWSTR pszValue, DWORD *pdwType, void *pvData,
/// DWORD *pcbData, BOOL fIgnoreHKCU, void *pvDefaultData, DWORD dwDefaultDataSize)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SHRegQueryUSValueW(
    key: HUsKey,
    name: GuestPtr<u16>,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
    ignore: u32,
    default: GuestPtr<u8>,
    default_size: u32,
) -> Win32 {
    let query = Query { name, kind, data, size, ignore_user: ignore != 0, default: room_at(default, default_size) };
    key.keys().and_then(|keys| query.touch().from(keys)).into()
}

/// `LONG SHRegGetUSValueA(PCSTR pszSubKey, PCSTR pszValue, DWORD *pdwType, void *pvData,
/// DWORD *pcbData, BOOL fIgnoreHKCU, void *pvDefaultData, DWORD dwDefaultDataSize)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SHRegGetUSValueA(
    path: GuestPtr<u8>,
    name: GuestPtr<u8>,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
    ignore: u32,
    default: GuestPtr<u8>,
    default_size: u32,
) -> Win32 {
    let query = Query { name, kind, data, size, ignore_user: ignore != 0, default: room_at(default, default_size) };
    query.of_path(path).into()
}

/// `LONG SHRegGetUSValueW(PCWSTR pwzSubKey, PCWSTR pwzValue, DWORD *pdwType, void *pvData,
/// DWORD *pcbData, BOOL fIgnoreHKCU, void *pvDefaultData, DWORD dwDefaultDataSize)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SHRegGetUSValueW(
    path: GuestPtr<u16>,
    name: GuestPtr<u16>,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    size: GuestPtr<u32>,
    ignore: u32,
    default: GuestPtr<u8>,
    default_size: u32,
) -> Win32 {
    let query = Query { name, kind, data, size, ignore_user: ignore != 0, default: room_at(default, default_size) };
    query.of_path(path).into()
}

/// The truth of a value: a string's, or whether a number is not 0 (inferred).
fn truth_of(value: &Value) -> Option<bool> {
    match value.kind {
        ty::SZ => uskey::truth(value.text()),
        ty::EXPAND_SZ => uskey::truth(env::expanded(value.text()).ok()?.units()),
        ty::BINARY | ty::DWORD if value.bytes().len() <= 4 => Some(value.bytes().iter().any(|&byte| byte != 0)),
        _ => None,
    }
}

/// The truth of the value `name` of the key `path` below the roots, if it has one.
fn truth<T: Form>(path: GuestPtr<T>, name: GuestPtr<T>, ignore_user: bool) -> Option<bool> {
    if path.is_null() {
        return None;
    }
    touch!(path, name);
    let (path, name) = (value::name(path).ok()?, value::name(name).ok()?);
    let pair = Pair::open(path.units(), ka::QUERY_VALUE, HUsKey::NULL, ignore_user).ok()?;
    let keys = [&pair.user, &pair.machine].into_iter().flatten();
    keys.filter_map(|key| Value::read(key.handle(), name.units()).ok()).find_map(|value| truth_of(&value))
}

/// `BOOL SHRegGetBoolUSValueA(PCSTR pszSubKey, PCSTR pszValue, BOOL fIgnoreHKCU,
/// BOOL fDefault)`: a value that is no Boolean counts as none (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SHRegGetBoolUSValueA(path: GuestPtr<u8>, name: GuestPtr<u8>, ignore: u32, default: u32) -> u32 {
    truth(path, name, ignore != 0).map_or(default, u32::from)
}

/// `BOOL SHRegGetBoolUSValueW(PCWSTR pszSubKey, PCWSTR pszValue, BOOL fIgnoreHKCU,
/// BOOL fDefault)`
#[unsafe(no_mangle)]
pub extern "system" fn SHRegGetBoolUSValueW(
    path: GuestPtr<u16>,
    name: GuestPtr<u16>,
    ignore: u32,
    default: u32,
) -> u32 {
    truth(path, name, ignore != 0).map_or(default, u32::from)
}

/// Set a value of the key `path` below the roots that `flags` name, or leave one that is
/// there where they do not force it; the key is made (inferred). The first error of two is
/// returned.
fn set<T: Form>(path: GuestPtr<T>, name: GuestPtr<T>, data: Given, flags: u32) -> R<()> {
    let roots = uskey::writes(flags).ok_or(Win32::INVALID_PARAMETER)?;
    let path = given(path)?;
    touch!(path, name);
    let data = data.look()?;
    let (path, name) = (value::name(path)?, value::name(name)?);
    let new = New { access: ka::QUERY_VALUE | ka::SET_VALUE, ..New::default() };
    let mut result = Ok(());
    for (root, force) in roots.into_iter().flatten() {
        let stored = registry::create_key(HKey::from_wide(root), path.units(), &new).and_then(|(key, _)| {
            let there = !force && Value::read(key.handle(), name.units()).is_ok();
            if there { Ok(()) } else { data.store::<T>(key.handle(), name.units()) }
        });
        result = result.and(stored);
    }
    result
}

/// `LONG SHRegSetUSValueA(PCSTR pszSubKey, PCSTR pszValue, DWORD dwType, const void *pvData,
/// DWORD cbData, DWORD dwFlags)`: Learn wants `REG_SZ`; any type is stored (inferred). No
/// root is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SHRegSetUSValueA(
    path: GuestPtr<u8>,
    name: GuestPtr<u8>,
    kind: u32,
    data: GuestPtr<u8>,
    size: u32,
    flags: u32,
) -> Win32 {
    set(path, name, Given { kind, at: data, size }, flags).into()
}

/// `LONG SHRegSetUSValueW(PCWSTR pwzSubKey, PCWSTR pwzValue, DWORD dwType,
/// const void *pvData, DWORD cbData, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn SHRegSetUSValueW(
    path: GuestPtr<u16>,
    name: GuestPtr<u16>,
    kind: u32,
    data: GuestPtr<u8>,
    size: u32,
    flags: u32,
) -> Win32 {
    set(path, name, Given { kind, at: data, size }, flags).into()
}
