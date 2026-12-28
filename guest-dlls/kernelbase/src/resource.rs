//! Resource wrappers over ntdll (D181). The language order and MUI
//! satellites are ntdll's (M9 Task 41 slice 3, D668 item 3); the string
//! loaders `LoadStringA/W` are kernelbase's own (D667 item 1).

use alloc::vec::Vec;

use guest_common::field;
use nt_types::abi::{LdrEnumResourceEntry, LdrResourceInfo};
use nt_types::{NtStatus, Ptr, narrow, wide};
use pe_core::image::ImageResourceDirStringU;

use crate::ansi;
use crate::answer::*;
use crate::handle::HModule;
use crate::imports::ProcessHeap;
use crate::nt::{Param, imports as ntdll};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::text::*;

/// The type or the name of a resource as a program gives it: a number below 0x10000
/// (`MAKEINTRESOURCE`), or a text.
#[derive(Debug)]
#[repr(transparent)]
pub struct ResourceId<T>(GuestPtr<T>);

impl<T> Clone for ResourceId<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for ResourceId<T> {}
#[cfg(target_arch = "x86")]
impl<T> crate::ptr::Arg32 for ResourceId<T> {}

impl<T: Char> ResourceId<T> {
    fn number(self) -> Option<u16> {
        u16::try_from(self.0.addr()).ok()
    }

    /// Read a text to its end.
    fn touch(self) {
        if self.number().is_none() {
            touch(self.0);
        }
    }
}

/// `HRSRC`: a resource's entry in its module.
pub enum DataEntry {}

/// The type or the name that is looked for: a copy of a text, a number for `"#123"`. The
/// number ends where its digits end, and is 0 without any; `"#"` alone is refused (run B29).
enum Id {
    Number(u16),
    Named(Text),
}

impl Id {
    fn new<T: Char>(id: ResourceId<T>) -> R<Id> {
        if let Some(number) = id.number() {
            return Ok(Id::Number(number));
        }
        let text = Text::new(id.0)?;
        let digits = match text.units().split_first() {
            Some((&first, digits)) if first == u16::from(b'#') => digits,
            _ => return Ok(Id::Named(text)),
        };
        if digits.is_empty() {
            return Err(Win32::INVALID_PARAMETER);
        }
        let mut digits = digits.iter().map_while(|&c| char::from_u32(c.into())?.to_digit(10));
        let number = digits.try_fold(0u16, |n, digit| n.checked_mul(10)?.checked_add(digit as u16));
        number.map(Id::Number).ok_or(Win32::INVALID_PARAMETER)
    }

    /// As ntdll takes it.
    fn key(&self) -> Ptr {
        match self {
            Id::Number(number) => narrow((*number).into()),
            Id::Named(text) => text.ptr().arg(),
        }
    }
}

/// The module that `module` names: the executable for NULL.
fn of(module: HModule) -> HModule {
    if module.is_null() { crate::module::exe() } else { module }
}

fn find<T: Char>(module: HModule, kind: ResourceId<T>, name: ResourceId<T>, language: u16) -> R<GuestPtr<DataEntry>> {
    kind.touch();
    name.touch();
    find_id(module, &Id::new(kind)?, &Id::new(name)?, language)
}

fn find_id(module: HModule, kind: &Id, name: &Id, language: u16) -> R<GuestPtr<DataEntry>> {
    let mut info = LdrResourceInfo { type_: kind.key(), name: name.key(), language: narrow(u64::from(language)) };
    let mut entry = GuestPtr::null();
    const LEVELS: u32 = 3;
    check(ntdll::LdrFindResource_U(of(module), GuestPtr::of(&mut info), LEVELS, GuestPtr::of(&mut entry)))?;
    Ok(entry)
}

/// `HRSRC FindResourceExW(HMODULE hModule, LPCWSTR lpType, LPCWSTR lpName, WORD wLanguage)`
#[unsafe(no_mangle)]
pub extern "system" fn FindResourceExW(
    module: HModule,
    kind: ResourceId<u16>,
    name: ResourceId<u16>,
    language: u16,
) -> GuestPtr<DataEntry> {
    or(find(module, kind, name, language), GuestPtr::null())
}

/// `HRSRC FindResourceW(HMODULE hModule, LPCWSTR lpName, LPCWSTR lpType)`
#[unsafe(no_mangle)]
pub extern "system" fn FindResourceW(
    module: HModule,
    name: ResourceId<u16>,
    kind: ResourceId<u16>,
) -> GuestPtr<DataEntry> {
    or(find(module, kind, name, 0), GuestPtr::null())
}

/// `HRSRC FindResourceExA(HMODULE hModule, LPCSTR lpType, LPCSTR lpName, WORD wLanguage)`
#[unsafe(no_mangle)]
pub extern "system" fn FindResourceExA(
    module: HModule,
    kind: ResourceId<u8>,
    name: ResourceId<u8>,
    language: u16,
) -> GuestPtr<DataEntry> {
    or(find(module, kind, name, language), GuestPtr::null())
}

/// `HRSRC FindResourceA(HMODULE hModule, LPCSTR lpName, LPCSTR lpType)`
#[unsafe(no_mangle)]
pub extern "system" fn FindResourceA(
    module: HModule,
    name: ResourceId<u8>,
    kind: ResourceId<u8>,
) -> GuestPtr<DataEntry> {
    or(find(module, kind, name, 0), GuestPtr::null())
}

/// Where the resource is, and its size.
fn access(module: HModule, resource: GuestPtr<DataEntry>) -> R<GuestSlice<u8>> {
    let (mut data, mut size) = (GuestPtr::null(), 0u32);
    let resource = given(resource)?;
    check(ntdll::LdrAccessResource(of(module), resource, GuestPtr::of(&mut data), GuestPtr::of(&mut size)))?;
    Ok(GuestSlice::new(data, size as usize))
}

/// `HGLOBAL LoadResource(HMODULE hModule, HRSRC hResInfo)`: where its bytes are.
#[unsafe(no_mangle)]
pub extern "system" fn LoadResource(module: HModule, resource: GuestPtr<DataEntry>) -> GuestPtr<u8> {
    or(access(module, resource).map(GuestSlice::ptr), GuestPtr::null())
}

/// `DWORD SizeofResource(HMODULE hModule, HRSRC hResInfo)`
#[unsafe(no_mangle)]
pub extern "system" fn SizeofResource(module: HModule, resource: GuestPtr<DataEntry>) -> u32 {
    or_zero(access(module, resource).map(|data| data.len() as u32))
}

/// `LPVOID LockResource(HGLOBAL hResData)`
#[unsafe(no_mangle)]
pub extern "system" fn LockResource(data: GuestPtr<u8>) -> GuestPtr<u8> {
    data
}

/// `BOOL FreeResource(HGLOBAL hResData)`: nothing is freed, and FALSE is a success.
#[unsafe(no_mangle)]
pub extern "system" fn FreeResource(_data: GuestPtr<u8>) -> u32 {
    0
}

// ------------------------------------------------------------ what there is

/// `ENUMRESTYPEPROC`, `ENUMRESNAMEPROC` and `ENUMRESLANGPROC`.
pub type TypesProc<T> = extern "system" fn(HModule, ResourceId<T>, Param) -> i32;
pub type NamesProc<T> = extern "system" fn(HModule, ResourceId<T>, ResourceId<T>, Param) -> i32;
pub type LanguagesProc<T> = extern "system" fn(HModule, ResourceId<T>, ResourceId<T>, u16, Param) -> i32;

/// `RESOURCE_ENUM_LN`, `_MUI`, `_MUI_SYSTEM` and `_VALIDATE`.
const ENUM_LN: u32 = 1;
const ENUM_MUI: u32 = 2;
const ENUM_MUI_SYSTEM: u32 = 4;
const ENUM_VALIDATE: u32 = 8;
const ENUM_MODULE_EXACT: u32 = 0x10;

const RESOURCE_DATA_NOT_FOUND: Win32 = Win32(1812);
const RESOURCE_TYPE_NOT_FOUND: Win32 = Win32(1813);
const RESOURCE_NAME_NOT_FOUND: Win32 = Win32(1814);
const RESOURCE_ENUM_USER_STOP: Win32 = Win32(15106);

/// What is enumerated: ntdll's level of the resource tree.
#[derive(Clone, Copy, PartialEq)]
enum Level {
    Types = 0,
    Names = 1,
    Languages = 2,
}

/// A key of the resource tree: a number, or a string in the module.
#[derive(Clone, Copy, PartialEq)]
struct Key(Ptr);

/// A key as a callback gets it: a text is a copy of its own, which the callback may
/// write to.
struct Argument<T>(Vec<T, ProcessHeap>, Key);

impl<T: Char> Argument<T> {
    fn id(&self) -> ResourceId<T> {
        ResourceId(if self.0.is_empty() { GuestPtr::new(wide(self.1.0)) } else { ptr::start_of(&self.0) })
    }
}

impl Key {
    /// The units of the string.
    fn text(self) -> Option<GuestSlice<u16>> {
        let at = wide(self.0);
        if at >> 16 == 0 {
            return None;
        }
        let string = GuestPtr::<ImageResourceDirStringU>::new(at);
        let length = field!(string, ImageResourceDirStringU.length).read();
        Some(GuestSlice::new(field!(string, ImageResourceDirStringU.name_string).cast(), length.into()))
    }

    fn argument<T: Char>(self) -> R<Argument<T>> {
        let Some(units) = self.text() else { return Ok(Argument(with_room(0)?, self)) };
        let units = copy_in(units, 0)?;
        let mut text = zeroed(T::count(&units) + 1)?;
        T::put(&units, ptr::start_of_mut(&mut text))?;
        Ok(Argument(text, self))
    }

    fn language(self) -> u16 {
        wide(self.0) as u16
    }
}

/// Call `each` with the keys at `level` below `kind` and `name`, while it wants more.
fn enumerate(
    module: HModule,
    (kind, name): (&Id, &Id),
    level: Level,
    flags: u32,
    mut each: impl FnMut(Key) -> R<bool>,
) -> R<()> {
    // MUI-only/system-MUI searches cannot be satisfied by a loaded-image scan.
    if flags & ENUM_MUI_SYSTEM != 0 || flags & (ENUM_LN | ENUM_MUI) == ENUM_MUI {
        return Err(Win32::CALL_NOT_IMPLEMENTED);
    }
    let mut info = LdrResourceInfo { type_: kind.key(), name: name.key(), language: 0 };
    let info = GuestPtr::of(&mut info);
    let mut count = 0u32;
    let status = ntdll::LdrEnumResources(module, info, level as u32, GuestPtr::of(&mut count), GuestPtr::null());
    if status != NtStatus::INFO_LENGTH_MISMATCH {
        check(status)?;
    }
    if count == 0 {
        return Err(match level {
            Level::Types => RESOURCE_DATA_NOT_FOUND,
            Level::Names => RESOURCE_TYPE_NOT_FOUND,
            Level::Languages => RESOURCE_NAME_NOT_FOUND,
        });
    }
    let mut entries: Vec<LdrEnumResourceEntry, ProcessHeap> = zeroed(count as usize)?;
    let at = ptr::start_of_mut(&mut entries);
    check(ntdll::LdrEnumResources(module, info, level as u32, GuestPtr::of(&mut count), at))?;
    let mut previous = None;
    for entry in entries.iter().take(count as usize) {
        let key = Key(entry.path[level as usize]);
        // Traversal emits adjacent languages/names for each directory key.
        if level != Level::Languages && previous.replace(key) == Some(key) {
            continue;
        }
        if flags & ENUM_VALIDATE != 0 && level != Level::Languages && key.text().is_some_and(|text| text.len() > 260) {
            return Err(Win32::INVALID_DATA);
        }
        if !each(key)? {
            return Err(RESOURCE_ENUM_USER_STOP);
        }
    }
    Ok(())
}

/// The callback and the flags, checked in Windows' order.
fn asked<F: ptr::Signature>(callback: FnPtr<F>, flags: u32) -> R<ptr::GuestFn<F>> {
    let callback = callback.get().ok_or(Win32::INVALID_PARAMETER)?;
    let known = ENUM_LN | ENUM_MUI | ENUM_MUI_SYSTEM | ENUM_VALIDATE | ENUM_MODULE_EXACT;
    // Only a search of the MUI files can be one of the system's (run B29).
    if flags & !known != 0 || flags & (ENUM_MUI | ENUM_MUI_SYSTEM) == ENUM_MUI_SYSTEM {
        return Err(Win32::INVALID_PARAMETER);
    }
    Ok(callback)
}

const ALL: Id = Id::Number(0);

fn types<T: Char>(module: HModule, callback: FnPtr<TypesProc<T>>, param: Param, flags: u32) -> R<()> {
    let callback = asked(callback, flags)?;
    let module = of(module);
    enumerate(module, (&ALL, &ALL), Level::Types, flags, |key| {
        let kind = key.argument()?;
        Ok(callback.call((module, kind.id(), param)) != 0)
    })
}

fn names<T: Char>(
    module: HModule,
    kind: ResourceId<T>,
    callback: FnPtr<NamesProc<T>>,
    param: Param,
    flags: u32,
) -> R<()> {
    let callback = asked(callback, flags)?;
    let module = of(module);
    enumerate(module, (&Id::new(kind)?, &ALL), Level::Names, flags, |key| {
        let name = key.argument()?;
        Ok(callback.call((module, kind, name.id(), param)) != 0)
    })
}

fn languages<T: Char>(
    module: HModule,
    (kind, name): (ResourceId<T>, ResourceId<T>),
    callback: FnPtr<LanguagesProc<T>>,
    param: Param,
    flags: u32,
) -> R<()> {
    let callback = asked(callback, flags)?;
    let module = of(module);
    kind.touch();
    name.touch();
    enumerate(module, (&Id::new(kind)?, &Id::new(name)?), Level::Languages, flags, |key| {
        Ok(callback.call((module, kind, name, key.language(), param)) != 0)
    })
}

/// `BOOL EnumResourceTypesExA(HMODULE hModule, ENUMRESTYPEPROCA lpEnumFunc, LONG_PTR lParam,
/// DWORD dwFlags, LANGID LangId)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceTypesExA(
    module: HModule,
    callback: FnPtr<TypesProc<u8>>,
    param: Param,
    flags: u32,
    _language: u16,
) -> u32 {
    boolean(types(module, callback, param, flags))
}

/// `BOOL EnumResourceTypesA(HMODULE hModule, ENUMRESTYPEPROCA lpEnumFunc, LONG_PTR lParam)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceTypesA(module: HModule, callback: FnPtr<TypesProc<u8>>, param: Param) -> u32 {
    boolean(types(module, callback, param, 0))
}

/// `BOOL EnumResourceNamesExA(HMODULE hModule, LPCSTR lpType, ENUMRESNAMEPROCA lpEnumFunc,
/// LONG_PTR lParam, DWORD dwFlags, LANGID LangId)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceNamesExA(
    module: HModule,
    kind: ResourceId<u8>,
    callback: FnPtr<NamesProc<u8>>,
    param: Param,
    flags: u32,
    _language: u16,
) -> u32 {
    boolean(names(module, kind, callback, param, flags))
}

/// `BOOL EnumResourceNamesA(HMODULE hModule, LPCSTR lpType, ENUMRESNAMEPROCA lpEnumFunc,
/// LONG_PTR lParam)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceNamesA(
    module: HModule,
    kind: ResourceId<u8>,
    callback: FnPtr<NamesProc<u8>>,
    param: Param,
) -> u32 {
    boolean(names(module, kind, callback, param, 0))
}

/// `BOOL EnumResourceLanguagesExA(HMODULE hModule, LPCSTR lpType, LPCSTR lpName,
/// ENUMRESLANGPROCA lpEnumFunc, LONG_PTR lParam, DWORD dwFlags, LANGID LangId)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceLanguagesExA(
    module: HModule,
    kind: ResourceId<u8>,
    name: ResourceId<u8>,
    callback: FnPtr<LanguagesProc<u8>>,
    param: Param,
    flags: u32,
    _language: u16,
) -> u32 {
    boolean(languages(module, (kind, name), callback, param, flags))
}

/// `BOOL EnumResourceLanguagesA(HMODULE hModule, LPCSTR lpType, LPCSTR lpName,
/// ENUMRESLANGPROCA lpEnumFunc, LONG_PTR lParam)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceLanguagesA(
    module: HModule,
    kind: ResourceId<u8>,
    name: ResourceId<u8>,
    callback: FnPtr<LanguagesProc<u8>>,
    param: Param,
) -> u32 {
    boolean(languages(module, (kind, name), callback, param, 0))
}

/// `BOOL EnumResourceTypesExW(HMODULE hModule, ENUMRESTYPEPROCW lpEnumFunc, LONG_PTR lParam,
/// DWORD dwFlags, LANGID LangId)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceTypesExW(
    module: HModule,
    callback: FnPtr<TypesProc<u16>>,
    param: Param,
    flags: u32,
    _language: u16,
) -> u32 {
    boolean(types(module, callback, param, flags))
}

/// `BOOL EnumResourceTypesW(HMODULE hModule, ENUMRESTYPEPROCW lpEnumFunc, LONG_PTR lParam)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceTypesW(module: HModule, callback: FnPtr<TypesProc<u16>>, param: Param) -> u32 {
    boolean(types(module, callback, param, 0))
}

/// `BOOL EnumResourceNamesExW(HMODULE hModule, LPCWSTR lpType, ENUMRESNAMEPROCW lpEnumFunc,
/// LONG_PTR lParam, DWORD dwFlags, LANGID LangId)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceNamesExW(
    module: HModule,
    kind: ResourceId<u16>,
    callback: FnPtr<NamesProc<u16>>,
    param: Param,
    flags: u32,
    _language: u16,
) -> u32 {
    boolean(names(module, kind, callback, param, flags))
}

/// `BOOL EnumResourceNamesW(HMODULE hModule, LPCWSTR lpType, ENUMRESNAMEPROCW lpEnumFunc,
/// LONG_PTR lParam)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceNamesW(
    module: HModule,
    kind: ResourceId<u16>,
    callback: FnPtr<NamesProc<u16>>,
    param: Param,
) -> u32 {
    boolean(names(module, kind, callback, param, 0))
}

/// `BOOL EnumResourceLanguagesExW(HMODULE hModule, LPCWSTR lpType, LPCWSTR lpName,
/// ENUMRESLANGPROCW lpEnumFunc, LONG_PTR lParam, DWORD dwFlags, LANGID LangId)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceLanguagesExW(
    module: HModule,
    kind: ResourceId<u16>,
    name: ResourceId<u16>,
    callback: FnPtr<LanguagesProc<u16>>,
    param: Param,
    flags: u32,
    _language: u16,
) -> u32 {
    boolean(languages(module, (kind, name), callback, param, flags))
}

/// `BOOL EnumResourceLanguagesW(HMODULE hModule, LPCWSTR lpType, LPCWSTR lpName,
/// ENUMRESLANGPROCW lpEnumFunc, LONG_PTR lParam)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumResourceLanguagesW(
    module: HModule,
    kind: ResourceId<u16>,
    name: ResourceId<u16>,
    callback: FnPtr<LanguagesProc<u16>>,
    param: Param,
) -> u32 {
    boolean(languages(module, (kind, name), callback, param, 0))
}

// ------------------------------------------------------------ string tables

const RT_STRING: Id = Id::Number(6);

/// The string `id`, of which only the low 16 bits count (run B21), of `module`'s
/// RT_STRING block `id / 16 + 1` in the lookup's language order, satellites included:
/// none for an empty slot. The error is FindResource's when the block is missing.
pub(crate) fn string_of(module: HModule, id: u32) -> R<Option<GuestSlice<u16>>> {
    let id = id as u16;
    let entry = find_id(module, &RT_STRING, &Id::Number((id >> 4) + 1), 0)?;
    let block = access(module, entry)?;
    let units = GuestSlice::new(block.ptr().cast::<u16>(), block.len() / 2);
    let length_at = |at| if at < units.len() { usize::from(units.get(at)) } else { 0 };
    let at = (0..id & 15).fold(0, |at, _| at + 1 + length_at(at));
    let length = length_at(at);
    let there = length > 0 && at + 1 + length <= units.len();
    Ok(there.then(|| GuestSlice::new(units.ptr().add(at + 1), length)))
}

/// `int LoadStringW(HINSTANCE hInstance, UINT uID, LPWSTR lpBuffer, int
/// cchBufferMax)`: kernelbase's own (D667 item 1), as user32's.
///
/// A NULL buffer is `ERROR_INVALID_PARAMETER`; a missing block is 0 with FindResource's
/// error; an empty string is 0 with the last error untouched (r2
/// `fallback-*-lsw-*`: `2:0!0`); both empty the buffer (run B21). A zero size gives the
/// string's read-only address and its length.
#[unsafe(no_mangle)]
pub extern "system" fn LoadStringW(module: HModule, id: u32, buffer: GuestPtr<u16>, max: i32) -> i32 {
    if buffer.is_null() {
        return or(Err(Win32::INVALID_PARAMETER), 0);
    }
    let string = string_of(module, id);
    if max == 0 {
        let string = or(string, None);
        if let Some(string) = string {
            buffer.cast::<GuestPtr<u16>>().write(string.ptr());
        }
        return string.map_or(0, |string| string.len() as i32);
    }
    let Some(most) = usize::try_from(max).ok().and_then(|max| max.checked_sub(1)) else { return 0 };
    let mut taken = 0;
    if let Ok(Some(string)) = string {
        taken = string.len().min(most);
        string.iter().take(taken).enumerate().for_each(|(i, unit)| buffer.add(i).write(unit));
    }
    buffer.add(taken).write(0);
    or(string.map(|_| taken as i32), 0)
}

/// `int LoadStringA(HINSTANCE hInstance, UINT uID, LPSTR lpBuffer, int
/// cchBufferMax)`: the string in the ANSI code page, as many whole characters as the
/// buffer has room for (run B29).
#[unsafe(no_mangle)]
pub extern "system" fn LoadStringA(module: HModule, id: u32, buffer: GuestPtr<u8>, max: i32) -> i32 {
    let most = usize::try_from(max).ok().and_then(|max| max.checked_sub(1));
    let (false, Some(most)) = (buffer.is_null(), most) else { return or(Err(Win32::INVALID_PARAMETER), 0) };
    touch_out(buffer);
    let text = string_of(module, id).and_then(|string| match string {
        Some(string) => {
            let string = copy_in(string, 0)?;
            narrowed(&string[..ansi::fitting(&string, most)])
        }
        None => with_room(0),
    });
    let taken = text.as_ref().map_or(0, |text| text.len());
    if let Ok(text) = &text {
        put(buffer, text);
    }
    buffer.add(taken).write(0);
    or(text.map(|_| taken as i32), 0)
}
