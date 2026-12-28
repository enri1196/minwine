//! The registry functions of `api-ms-win-core-registry-l1` (M9 Task 19, D307, D1447) over
//! ntdll's key calls (D305, D306, D308). [`key`] has the keys behind the handles; here are
//! opening, creating and closing, and what kernelbase's other functions read and write. The
//! functions return the error and leave the last error alone, as Windows' do.

pub mod hive;
pub mod key;
pub mod list;
pub mod security;
pub mod value;

use nt_types::abi::SecurityAttributes;
use nt_types::registry::{access as ka, options as ko};

use self::key::{BACKSLASH, BADKEY, Key, New, OpenKey, Predefined, Root, Security, below, open_to, units, user_path};
use self::value::{Form, Value, name, tell};
use crate::answer::*;
use crate::handle::{HKey, Handle};
use crate::nt::{CURRENT_PROCESS, imports as ntdll};
use crate::ptr::GuestPtr;
use crate::text::touch_out;
use crate::touch;

fn open<T: Form>(key: HKey, sub: GuestPtr<T>, options: u32, access: u32, out: GuestPtr<HKey>) -> R<()> {
    let out = given(out)?;
    touch!(sub);
    touch_out(out);
    let opened = || {
        let sub = name(sub)?;
        if sub.units().is_empty() && Predefined::of(key).is_some() {
            // The predefined value itself (run r3), if it can be opened.
            return Key::of(key).map(|_| key);
        }
        open_key(key, sub.units(), options, access).map(OpenKey::into_handle)
    };
    give(out, opened())
}

/// Open `sub` below the program's key `key`, or `key` once more for an empty name.
pub(crate) fn open_key(key: HKey, sub: &[u16], options: u32, access: u32) -> R<OpenKey> {
    let key = Key::of(key)?;
    relative(sub)?;
    key.open(sub, access, options & ko::OPEN_VALID).map(|(key, _)| key)
}

/// Open or make `sub` below the program's key `key`: the key and its disposition.
pub(crate) fn create_key(key: HKey, sub: &[u16], new: &New<'_>) -> R<(OpenKey, u32)> {
    relative(sub)?;
    Key::of(key)?.create(sub, new)
}

/// A key's name does not begin with a backslash.
fn relative(sub: &[u16]) -> R<()> {
    if sub.first() == Some(&BACKSLASH) { Err(BAD_PATHNAME) } else { Ok(()) }
}

/// The key to the program, NULL when there is none.
fn give(out: GuestPtr<HKey>, key: R<HKey>) -> R<()> {
    out.write(key.unwrap_or(HKey::NULL));
    key.map(|_| ())
}

/// `LSTATUS RegOpenKeyExW(HKEY hKey, LPCWSTR lpSubKey, DWORD ulOptions,
/// REGSAM samDesired, PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyExW(
    key: HKey,
    sub: GuestPtr<u16>,
    options: u32,
    access: u32,
    out: GuestPtr<HKey>,
) -> Win32 {
    open(key, sub, options, access, out).into()
}

/// `LSTATUS RegOpenKeyExA(HKEY hKey, LPCSTR lpSubKey, DWORD ulOptions, REGSAM samDesired,
/// PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyExA(
    key: HKey,
    sub: GuestPtr<u8>,
    options: u32,
    access: u32,
    out: GuestPtr<HKey>,
) -> Win32 {
    open(key, sub, options, access, out).into()
}

/// What `RegCreateKeyEx` is told of the key beside its name.
#[derive(Clone, Copy)]
struct Wanted<T> {
    reserved: u32,
    class: GuestPtr<T>,
    options: u32,
    access: u32,
    security: GuestPtr<SecurityAttributes>,
}

fn create<T: Form>(
    key: HKey,
    sub: GuestPtr<T>,
    wanted: Wanted<T>,
    out: GuestPtr<HKey>,
    disposition: GuestPtr<u32>,
) -> R<()> {
    if out.is_null() || sub.is_null() {
        return Err(BADKEY);
    }
    if wanted.reserved != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    touch!(sub, wanted.class);
    let security = Security::read(wanted.security);
    touch_out(out);
    touch_out(disposition);
    let created = || {
        let (sub, class) = (name(sub)?, name(wanted.class)?);
        let class = (!wanted.class.is_null()).then(|| class.units());
        let new = New { access: wanted.access, options: wanted.options, class, security };
        let (key, how) = create_key(key, sub.units(), &new)?;
        tell(disposition, how);
        Ok(key.into_handle())
    };
    give(out, created())
}

/// `LSTATUS RegCreateKeyExW(HKEY hKey, LPCWSTR lpSubKey, DWORD Reserved, LPWSTR lpClass,
/// DWORD dwOptions, REGSAM samDesired, const LPSECURITY_ATTRIBUTES lpSecurityAttributes,
/// PHKEY phkResult, LPDWORD lpdwDisposition)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegCreateKeyExW(
    key: HKey,
    sub: GuestPtr<u16>,
    reserved: u32,
    class: GuestPtr<u16>,
    options: u32,
    access: u32,
    security: GuestPtr<SecurityAttributes>,
    out: GuestPtr<HKey>,
    disposition: GuestPtr<u32>,
) -> Win32 {
    create(key, sub, Wanted { reserved, class, options, access, security }, out, disposition).into()
}

/// `LSTATUS RegCreateKeyExA(HKEY hKey, LPCSTR lpSubKey, DWORD Reserved, LPSTR lpClass,
/// DWORD dwOptions, REGSAM samDesired, const LPSECURITY_ATTRIBUTES lpSecurityAttributes,
/// PHKEY phkResult, LPDWORD lpdwDisposition)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegCreateKeyExA(
    key: HKey,
    sub: GuestPtr<u8>,
    reserved: u32,
    class: GuestPtr<u8>,
    options: u32,
    access: u32,
    security: GuestPtr<SecurityAttributes>,
    out: GuestPtr<HKey>,
    disposition: GuestPtr<u32>,
) -> Win32 {
    create(key, sub, Wanted { reserved, class, options, access, security }, out, disposition).into()
}

/// `LSTATUS RegCloseKey(HKEY hKey)`: a predefined key stays open (D307).
#[unsafe(no_mangle)]
pub extern "system" fn RegCloseKey(key: HKey) -> Win32 {
    if key.is_null() {
        return Win32::INVALID_HANDLE;
    }
    if Predefined::of(key).is_some() { Win32::SUCCESS } else { check(ntdll::NtClose(key.object())).into() }
}

/// `LSTATUS RegOverridePredefKey(HKEY hKey, HKEY hNewHKey)`: `hNewHKey` in the place of a
/// predefined key for this process; NULL takes it away (D307). It holds for the predefined
/// handle: a key of `HKEY_CLASSES_ROOT` that is open stays one.
#[unsafe(no_mangle)]
pub extern "system" fn RegOverridePredefKey(key: HKey, new: HKey) -> Win32 {
    const SAME_ACCESS: u32 = 2;
    let set = || {
        let Some(Predefined::Root(root)) = Predefined::of(key) else { return Err(Win32::INVALID_HANDLE) };
        if new.is_null() {
            return key::set_override(root, None);
        }
        let (new, mut own) = (Key::of(new)?, Handle::NULL);
        let (from, to) = (new.handle().object(), GuestPtr::of(&mut own));
        check(ntdll::NtDuplicateObject(CURRENT_PROCESS, from, CURRENT_PROCESS, to, 0, 0, SAME_ACCESS))?;
        key::set_override(root, Some(OpenKey::new(HKey::from_wide(own.wide()))))
    };
    set().into()
}

/// `LSTATUS RegDisablePredefinedCacheEx(void)`: succeeds (D307).
#[unsafe(no_mangle)]
pub extern "system" fn RegDisablePredefinedCacheEx() -> Win32 {
    Win32::SUCCESS
}

/// The user's key, or that of the user's classes, for the program. The NT call stores it: a
/// bad place is `ERROR_NOACCESS` (run B30).
fn open_user(root: Root, access: u32, out: GuestPtr<HKey>) -> R<()> {
    open_to(given(out)?, HKey::NULL, &root.path()?, access, 0)
}

/// `LSTATUS RegOpenCurrentUser(REGSAM samDesired, PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenCurrentUser(access: u32, out: GuestPtr<HKey>) -> Win32 {
    open_user(Root::User, access, out).into()
}

/// `LSTATUS RegOpenUserClassesRoot(HANDLE hToken, DWORD dwOptions, REGSAM samDesired,
/// PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenUserClassesRoot(_token: Handle, options: u32, access: u32, out: GuestPtr<HKey>) -> Win32 {
    if options != 0 {
        return Win32::INVALID_PARAMETER;
    }
    open_user(Root::UserClasses, access, out).into()
}

// ------------------------------------------------------------ for kernelbase's own functions

/// The value `name` of the program's key `key`.
pub(crate) fn value_of(key: HKey, name: &[u16]) -> R<Value> {
    Key::of(key)?.value(name)
}

/// The key `path` below `HKEY_LOCAL_MACHINE`, to read it.
pub(crate) fn machine_key(path: &str) -> R<Key> {
    Key::of(HKey::LOCAL_MACHINE)?.at(&units(path)?, ka::READ)
}

/// The key `path` of the user's, to read its values (D1279). Its whole path is opened each
/// time: it needs no predefined key.
pub(crate) fn user_key(path: &str) -> Option<OpenKey> {
    let path = below(&user_path(&[]).ok()?, &units(path).ok()?).ok()?;
    OpenKey::open(HKey::NULL, &path, ka::QUERY_VALUE, 0).ok()
}

/// Set the string `name` of the user's key `path`, which is made if it is not there.
pub(crate) fn set_user_text(path: &str, name: &str, text: &[u16]) -> R<()> {
    let user = OpenKey::open(HKey::NULL, &user_path(&[])?, ka::CREATE_SUB_KEY, 0)?;
    let new = New { access: ka::SET_VALUE, ..New::default() };
    let (key, _) = OpenKey::create_path(user.handle(), &units(path)?, &new)?;
    key.set_text(name, text)
}

/// The machine's `CurrentControlSet`.
const CONTROL_SET: &str = r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet";

/// The string `name` of the key `path` below [`CONTROL_SET`], as [`OpenKey::text`] (D1305).
pub(crate) fn system_text(path: &str, name: &str, out: &mut [u16]) -> Option<usize> {
    let path = below(&units(CONTROL_SET).ok()?, &units(path).ok()?).ok()?;
    OpenKey::open(HKey::NULL, &path, ka::QUERY_VALUE, 0).ok()?.text(name, out)
}

/// Set strings of the key `path` below [`CONTROL_SET`], which is made with `options` if it is
/// not there: its disposition (D1305). The keys above it are kept whatever `options` say.
pub(crate) fn set_system_text(path: &str, options: u32, values: &[(&str, &[u16])]) -> R<u32> {
    let root = OpenKey::open(HKey::NULL, &units(CONTROL_SET)?, ka::CREATE_SUB_KEY, 0)?;
    let (above, last) = path.rsplit_once('\\').unwrap_or(("", path));
    let parent = New { access: ka::CREATE_SUB_KEY, ..New::default() };
    let (above, _) = OpenKey::create_path(root.handle(), &units(above)?, &parent)?;
    let new = New { access: ka::SET_VALUE, options, ..New::default() };
    let (key, disposition) = OpenKey::create(above.handle(), &units(last)?, &new)?;
    values.iter().try_for_each(|(name, text)| key.set_text(name, text))?;
    Ok(disposition)
}
