//! Registry helpers (D1277): the `RTL_REGISTRY_*` places and
//! `RtlQueryRegistryValues` over `rtl::regquery`, the current user's key,
//! values with a fallback, and the image file execution options.

use guest_common::handle::Handle;
use nt_types::abi::{BuffPtr, ObjectAttributes, UnicodeString};
use nt_types::file::OBJ_CASE_INSENSITIVE;
use nt_types::registry::{access, value_class, value_type};
use nt_types::{NtStatus, Ptr};
use rtl::mem::{At, Heap};
use rtl::regquery::{self, Context, Entry, FullInformation, HANDLE, OPTIONAL, Registry, Target, USER, Value, Which};

use crate::copies::{Things, none, push};
use crate::env::RtlExpandEnvironmentStrings_U;
use crate::heap::HeapBlock;
use crate::mem::this_process;
use crate::ownhandle::OwnedHandle;
use crate::ptr::{self, Building, GuestFn, GuestPtr, GuestSlice};
use crate::secdesc::code;
use crate::text::{self, Text};
use crate::{stubs, uilang};

/// A key: the caller's, which stays open, or one that this closes.
struct Key {
    handle: Handle,
    owned: Option<OwnedHandle>,
}

impl Key {
    /// The caller's.
    fn of(handle: Handle) -> Key {
        Key { handle, owned: None }
    }

    fn owned(key: OwnedHandle) -> Key {
        Key { handle: key.get(), owned: Some(key) }
    }
}

/// `r` with the key `key`, which is closed when `r` is over or raises.
fn with_key<R>(key: Key, r: impl FnOnce(Handle) -> R) -> R {
    ptr::keeping(key, |key| r(key.handle)).1
}

fn counted(name: GuestPtr<u16>) -> UnicodeString {
    let units = text::terminated(name);
    UnicodeString::counted(BuffPtr::new(units.ptr().addr()), units.len()) // raw-address: `BuffPtr` is made of a number
}

fn of_units(units: &[u16]) -> UnicodeString {
    UnicodeString::counted(BuffPtr::of(units), units.len())
}

/// Open, or with `create` make, the key `name` under `root`: its handle goes to `out`.
fn key_to(out: GuestPtr<Handle>, root: Handle, mut name: UnicodeString, access: u32, create: bool) -> NtStatus {
    let name = GuestPtr::of(&mut name).addr(); // raw-address: `ObjectAttributes` has numbers
    let mut attributes =
        ObjectAttributes { root_directory: root.arg(), ..ObjectAttributes::new(name, OBJ_CASE_INSENSITIVE) };
    let attributes = GuestPtr::of(&mut attributes);
    if create {
        stubs::NtCreateKey(out, access, attributes, 0, GuestPtr::null(), 0, GuestPtr::null())
    } else {
        stubs::NtOpenKey(out, access, attributes)
    }
}

fn key(root: Handle, name: UnicodeString, access: u32, create: bool) -> Result<OwnedHandle, NtStatus> {
    OwnedHandle::made(|out| key_to(out, root, name, access, create))
}

/// `base`, a `\` when both have text, and the text of `tail`.
fn join(
    base: impl ExactSizeIterator<Item = u16> + Clone,
    tail: impl ExactSizeIterator<Item = u16> + Clone,
) -> Result<Text, NtStatus> {
    let separator = (base.len() != 0 && tail.len() != 0).then_some(b'\\'.into());
    text::collected(base.chain(separator).chain(tail))
}

fn at_path(path: &[u16], access: u32, create: bool) -> Result<Key, NtStatus> {
    if path.is_empty() {
        return Err(NtStatus::OBJECT_PATH_SYNTAX_BAD);
    }
    key(Handle::NULL, of_units(path), access, create).map(Key::owned)
}

/// The current user's key: Learn's `\Registry\User\CurrentUser`.
fn user() -> Result<([u16; 160], usize), NtStatus> {
    uilang::user_key().ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)
}

/// The `Path` of a function of `RTL_REGISTRY_*` places: text, or a key's handle with
/// `RTL_REGISTRY_HANDLE`.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct PlacePath(GuestPtr<u16>);

impl PlacePath {
    const NONE: PlacePath = PlacePath(GuestPtr::null());

    fn handle(self) -> Handle {
        Handle::from_wide(self.0.addr()) // raw-address: it is no address, but a handle
    }
}

/// The key `path` of the place `relative` stands for.
fn place(relative: u32, path: PlacePath, access: u32, create: bool) -> Result<Key, NtStatus> {
    let base = regquery::place(relative)?;
    if relative & HANDLE != 0 {
        return Ok(Key::of(path.handle()));
    }
    let path = text::terminated(path.0).iter();
    let full = match relative & !OPTIONAL {
        USER => {
            let (user, n) = user()?;
            join(user[..n].iter().copied(), path)?
        }
        _ => join(base.bytes().map(u16::from), path)?,
    };
    at_path(&full, access, create)
}

/// Delete the value `name` of the key `parent`, which may be open to read only: it is
/// opened again to change it.
fn delete(parent: Handle, name: GuestPtr<u16>) -> NtStatus {
    let mut name = counted(name);
    match key(parent, UnicodeString::default(), access::SET_VALUE, false) {
        Ok(key) => stubs::NtDeleteValueKey(key.get(), GuestPtr::of(&mut name)),
        Err(s) => s,
    }
}

/// What a query holds while the program's memory is read and written and its routines run
/// (D1429).
struct Holds {
    top: Key,
    keys: Things<OwnedHandle>,
    blocks: Things<HeapBlock>,
}

/// A query of `rtl`'s.
struct Asking<'a, 'b>(&'a mut Building<'b, Holds>);

/// Run `query` over the key `top`, which is closed with all else when it is over, or
/// when the program's memory or its routine raises.
fn ask<R>(top: Key, query: impl FnOnce(&mut Asking) -> R) -> R {
    ptr::building(Holds { top, keys: none(), blocks: none() }, |holds| query(&mut Asking(holds))).1
}

impl Asking<'_, '_> {
    /// The key that is asked about.
    fn top(&self) -> Handle {
        self.0.top.handle
    }

    /// The block at `at`, which is no longer the query's.
    fn taken(&mut self, at: u64) -> Option<HeapBlock> {
        let i = self.0.blocks.iter().position(|b| b.addr() == at)?; // raw-address: `rtl` has numbers
        Some(self.0.change(|holds| holds.blocks.swap_remove(i)))
    }
}

this_process!(Asking<'_, '_>);

impl Heap for Asking<'_, '_> {
    fn allocate(&mut self, len: u64) -> u64 {
        let Some(block) = HeapBlock::new_zeroed(len) else { return 0 };
        let at = block.addr(); // raw-address: `rtl` has numbers
        self.0.change(|holds| push(&mut holds.blocks, block)).map_or(0, |()| at)
    }
    fn free(&mut self, at: u64) {
        drop(self.taken(at));
    }
}

/// `PRTL_QUERY_REGISTRY_ROUTINE`.
type Routine =
    extern "system" fn(GuestPtr<u16>, u32, GuestPtr<u8>, u32, GuestPtr<Context>, GuestPtr<Context>) -> NtStatus;

/// The program's pointer for `rtl`, and back.
fn at<T>(p: GuestPtr<T>) -> At<T> {
    At::new(p.addr()) // raw-address: `rtl` has its own kind of address
}

fn from<T>(p: At<T>) -> GuestPtr<T> {
    GuestPtr::new(p.addr()) // raw-address: as above
}

impl Registry for Asking<'_, '_> {
    type Key = Handle;

    fn open(&mut self, parent: Handle, path: At<u16>) -> Result<Handle, NtStatus> {
        let key = key(parent, counted(from(path)), access::READ, false)?;
        let handle = key.get();
        self.0.change(|holds| push(&mut holds.keys, key)).map(|()| handle)
    }

    fn close(&mut self, key: Handle) {
        let i = self.0.keys.iter().position(|k| k.get() == key);
        drop(i.map(|i| self.0.change(|holds| holds.keys.swap_remove(i))));
    }

    fn query(&mut self, key: Handle, which: Which, info: At<FullInformation>, room: u32) -> (NtStatus, u32) {
        let mut need = 0u32;
        let (out, info) = (GuestPtr::of(&mut need), from(info).cast());
        let s = match which {
            Which::Named(name) => {
                let mut name = counted(from(name));
                let name = GuestPtr::of(&mut name);
                stubs::NtQueryValueKey(key, name, value_class::FULL, info, room, out)
            }
            Which::At(i) => stubs::NtEnumerateValueKey(key, i, value_class::FULL, info, room, out),
        };
        (s, need)
    }

    fn delete(&mut self, key: Handle, name: At<u16>) -> NtStatus {
        delete(key, from(name))
    }

    fn expand(&mut self, environment: At<u16>, text: At<u16>, len: u32) -> Result<(At<u16>, u32), NtStatus> {
        let text = GuestSlice::new(from(text), len as usize / 2);
        let n = (0..text.len()).rev().find(|&i| text.get(i) != 0).map_or(0, |i| i + 1);
        let mut source = UnicodeString::counted(BuffPtr::new(text.ptr().addr()), n); // raw-address: `BuffPtr` is made of a number
        let (mut room, mut need) = (0, 0u32);
        // First for the size; the environment may grow before the second.
        loop {
            let block = if room == 0 { 0 } else { self.allocate(room.into()) };
            if block == 0 && room != 0 {
                return Err(NtStatus::NO_MEMORY);
            }
            let mut to = UnicodeString { length: 0, maximum_length: room, buffer: BuffPtr::new(block) }; // raw-address: `BuffPtr` is made of a number
            let (source, out) = (GuestPtr::of(&mut source), GuestPtr::of(&mut to));
            let s = RtlExpandEnvironmentStrings_U(from(environment), source, out, GuestPtr::of(&mut need));
            if s == NtStatus::SUCCESS {
                return Ok((At::new(block), need));
            }
            self.free(block);
            if s != NtStatus::BUFFER_TOO_SMALL || need <= room.into() || need > 0xFFFE {
                return Err(s);
            }
            room = need as u16;
        }
    }

    fn call(&mut self, routine: At<regquery::Routine>, value: Value, contexts: [At<Context>; 2]) -> NtStatus {
        let routine = GuestFn::<Routine>::new(routine.addr()); // raw-address: the table has it as a number
        let Value { name, kind, at, len } = value;
        let [context, own] = contexts.map(from);
        routine.call((from(name), kind, from(at), len, context, own))
    }

    fn give(&mut self, at: u64) {
        if let Some(block) = self.taken(at) {
            block.into_raw();
        }
    }
}

/// `NTSTATUS RtlQueryRegistryValues(ULONG RelativeTo, PCWSTR Path,
/// PRTL_QUERY_REGISTRY_TABLE QueryTable, PVOID Context, PVOID Environment)`: a
/// missing key is an error with `RTL_REGISTRY_OPTIONAL` too (native run
/// 51923981536, D1400).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryRegistryValues(
    relative: u32,
    path: PlacePath,
    table: GuestPtr<Entry<Ptr>>, // raw-address: this width's layout
    context: GuestPtr<Context>,
    environment: GuestPtr<u16>,
) -> NtStatus {
    let key = match place(relative, path, access::READ, false) {
        Ok(k) => k,
        Err(s) => return s,
    };
    code(ask(key, |r| regquery::run(r, r.top(), at(table), at(context), at(environment))))
}

/// `NTSTATUS RtlQueryRegistryValuesEx(...)`: `RtlQueryRegistryValues` (phnt
/// gives it the same contract).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryRegistryValuesEx(
    relative: u32,
    path: PlacePath,
    table: GuestPtr<Entry<Ptr>>, // raw-address: this width's layout
    context: GuestPtr<Context>,
    environment: GuestPtr<u16>,
) -> NtStatus {
    RtlQueryRegistryValues(relative, path, table, context, environment)
}

/// `NTSTATUS RtlCheckRegistryKey(ULONG RelativeTo, PWSTR Path)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCheckRegistryKey(relative: u32, path: PlacePath) -> NtStatus {
    code(place(relative, path, access::READ, false).map(drop))
}

/// `NTSTATUS RtlCreateRegistryKey(ULONG RelativeTo, PWSTR Path)`: the last
/// key of the path only.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateRegistryKey(relative: u32, path: PlacePath) -> NtStatus {
    code(place(relative, path, access::WRITE, true).map(drop))
}

/// `NTSTATUS RtlWriteRegistryValue(ULONG RelativeTo, PCWSTR Path, PCWSTR
/// ValueName, ULONG ValueType, PVOID ValueData, ULONG ValueLength)`: makes
/// the last key of the path when it is missing (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn RtlWriteRegistryValue(
    relative: u32,
    path: PlacePath,
    name: GuestPtr<u16>,
    kind: u32,
    data: GuestPtr<u8>,
    len: u32,
) -> NtStatus {
    let key = match place(relative, path, access::SET_VALUE, true) {
        Ok(k) => k,
        Err(s) => return s,
    };
    with_key(key, |key| {
        let mut name = counted(name);
        stubs::NtSetValueKey(key, GuestPtr::of(&mut name), 0, kind, data, len)
    })
}

/// `RTL_REGISTRY_CONTROL`, and its value that marks a portable system (Windows
/// To Go; the place is inferred).
const CONTROL: u32 = 2;
/// Terminated.
static PORTABLE: [u16; 24] = {
    let (name, mut units) = (b"PortableOperatingSystem", [0; 24]);
    let mut i = 0;
    while i < name.len() {
        units[i] = name[i] as u16;
        i += 1;
    }
    units
};

/// `NTSTATUS RtlCheckPortableOperatingSystem(PBOOLEAN IsPortable)`: a DWORD
/// that is not 0. Without the value it is `STATUS_NOT_FOUND`, and `out` is left
/// alone (native run 52106714478, D1416).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCheckPortableOperatingSystem(out: GuestPtr<u8>) -> NtStatus {
    let key = match place(CONTROL, PlacePath::NONE, access::QUERY_VALUE, false) {
        Ok(k) => k,
        Err(s) => return s,
    };
    let mut name = of_units(&PORTABLE[..PORTABLE.len() - 1]);
    // `KEY_VALUE_PARTIAL_INFORMATION` with a DWORD: its index, type, length
    // and data.
    let (mut value, mut need) = ([0u32; 4], 0u32);
    let size = size_of_val(&value) as u32;
    let (info, name) = (ptr::start_of_mut(&mut value).cast(), GuestPtr::of(&mut name));
    let need = GuestPtr::of(&mut need);
    let s = stubs::NtQueryValueKey(key.handle, name, value_class::PARTIAL, info, size, need);
    drop(key);
    if s == NtStatus::OBJECT_NAME_NOT_FOUND {
        return NtStatus::NOT_FOUND;
    }
    let dword = s == NtStatus::SUCCESS && value[1] == value_type::DWORD && value[2] == 4;
    out.write((dword && value[3] != 0).into());
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlSetPortableOperatingSystem(BOOLEAN IsPortable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetPortableOperatingSystem(portable: u8) -> NtStatus {
    let mut value = u32::from(portable != 0);
    let data = GuestPtr::of(&mut value).cast();
    RtlWriteRegistryValue(CONTROL, PlacePath::NONE, ptr::start_of(&PORTABLE), value_type::DWORD, data, 4)
}

/// `NTSTATUS RtlDeleteRegistryValue(ULONG RelativeTo, PCWSTR Path, PCWSTR
/// ValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteRegistryValue(relative: u32, path: PlacePath, name: GuestPtr<u16>) -> NtStatus {
    match place(relative, path, access::SET_VALUE, false) {
        Ok(key) => with_key(key, |key| delete(key, name)),
        Err(s) => s,
    }
}

/// `NTSTATUS RtlQueryRegistryValueWithFallback(HANDLE PrimaryHandle, HANDLE
/// FallbackHandle, PCUNICODE_STRING ValueName, ULONG ValueLength, PULONG
/// ValueType, PVOID ValueData, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryRegistryValueWithFallback(
    primary: Handle,
    fallback: Handle,
    name: GuestPtr<UnicodeString>,
    room: u32,
    kind: GuestPtr<u32>,
    data: GuestPtr<u8>,
    returned: GuestPtr<u32>,
) -> NtStatus {
    // The query names a value by terminated text.
    let name = match text::collected(text::counted(name.read()).iter().chain([0])) {
        Ok(name) => name,
        Err(s) => return s,
    };
    let to = Target { buffer: at(data), room, kind: at(kind), returned: at(returned) };
    let keys = [primary, fallback].map(|k| (!k.is_null()).then_some(k));
    let find =
        |name: &mut Text| ask(Key::of(primary), |r| regquery::with_fallback(r, keys, at(ptr::start_of(name)), to));
    code(ptr::keeping(name, find).1)
}

/// `NTSTATUS RtlFormatCurrentUserKeyPath(PUNICODE_STRING
/// CurrentUserKeyPath)`: a new string, for `RtlFreeUnicodeString`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFormatCurrentUserKeyPath(out: GuestPtr<UnicodeString>) -> NtStatus {
    code(user().and_then(|(user, n)| text::answer(out, &user[..n], true, NtStatus::BUFFER_TOO_SMALL)))
}

/// `NTSTATUS RtlOpenCurrentUser(ACCESS_MASK DesiredAccess, PHANDLE
/// CurrentUserKey)`: the kernel writes the handle, so that a bad place for it is a
/// status, and no key stays open (run A42).
#[unsafe(no_mangle)]
pub extern "system" fn RtlOpenCurrentUser(access: u32, out: GuestPtr<Handle>) -> NtStatus {
    match user() {
        Ok((user, n)) => key_to(out, Handle::NULL, of_units(&user[..n]), access, false),
        Err(s) => s,
    }
}

// ------------------------------------------------ image file execution options

const IMAGE_OPTIONS: &str =
    r"\Registry\Machine\Software\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";

/// The options key of the image `path` names: its last part's.
fn image_options(path: GuestPtr<UnicodeString>) -> Result<Key, NtStatus> {
    let path = text::copied(text::counted(path.read()))?;
    let start = path.iter().rposition(|&u| u == u16::from(b'\\')).map_or(0, |i| i + 1);
    let name = &path[start..];
    if name.is_empty() {
        return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    }
    at_path(&join(IMAGE_OPTIONS.bytes().map(u16::from), name.iter().copied())?, access::READ, false)
}

/// `NTSTATUS LdrOpenImageFileOptionsKey(PCUNICODE_STRING SubKey, BOOLEAN
/// Wow64, PHANDLE NewKeyHandle)`: the flag is ignored (phnt). An image without a key
/// has the handle 0 (run A42).
#[unsafe(no_mangle)]
pub extern "system" fn LdrOpenImageFileOptionsKey(
    image: GuestPtr<UnicodeString>,
    _wow64: u8,
    out: GuestPtr<Handle>,
) -> NtStatus {
    out.write(Handle::NULL);
    let key = match image_options(image) {
        Ok(key) => key,
        Err(s) => return s,
    };
    let (key, ()) = ptr::keeping(key, |key| out.write(key.handle));
    key.owned.map(OwnedHandle::into_raw);
    NtStatus::SUCCESS
}

/// `NTSTATUS LdrQueryImageFileKeyOption(HANDLE KeyHandle, PCWSTR ValueName,
/// ULONG Type, PVOID Buffer, ULONG BufferSize, PULONG ReturnedLength)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrQueryImageFileKeyOption(
    key: Handle,
    name: GuestPtr<u16>,
    kind: u32,
    buffer: GuestPtr<u8>,
    size: u32,
    returned: GuestPtr<u32>,
) -> NtStatus {
    option(Key::of(key), name, kind, buffer, size, returned)
}

fn option(
    key: Key,
    name: GuestPtr<u16>,
    kind: u32,
    buffer: GuestPtr<u8>,
    size: u32,
    returned: GuestPtr<u32>,
) -> NtStatus {
    code(ask(key, |r| regquery::option(r, r.top(), at(name), kind, at(buffer), size, at(returned))))
}

/// `NTSTATUS LdrQueryImageFileExecutionOptions(PCUNICODE_STRING SubKey,
/// PCWSTR ValueName, ULONG Type, PVOID Buffer, ULONG BufferSize, PULONG
/// ReturnedLength)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrQueryImageFileExecutionOptions(
    image: GuestPtr<UnicodeString>,
    name: GuestPtr<u16>,
    kind: u32,
    buffer: GuestPtr<u8>,
    size: u32,
    returned: GuestPtr<u32>,
) -> NtStatus {
    match image_options(image) {
        Ok(key) => option(key, name, kind, buffer, size, returned),
        Err(s) => s,
    }
}

/// `NTSTATUS LdrQueryImageFileExecutionOptionsEx(..., BOOLEAN Wow64)`: the
/// flag is ignored (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn LdrQueryImageFileExecutionOptionsEx(
    image: GuestPtr<UnicodeString>,
    name: GuestPtr<u16>,
    kind: u32,
    buffer: GuestPtr<u8>,
    size: u32,
    returned: GuestPtr<u32>,
    _wow64: u8,
) -> NtStatus {
    LdrQueryImageFileExecutionOptions(image, name, kind, buffer, size, returned)
}

/// `NTSTATUS RtlGetPersistedStateLocation(PCWSTR SourceID, PCWSTR
/// CustomValue, PCWSTR DefaultPath, STATE_LOCATION_TYPE StateLocationType,
/// PWCHAR TargetPath, ULONG BufferLengthIn, PULONG BufferLengthOut)`: no
/// location is redirected here, so the default is the answer (Learn);
/// without one, `STATUS_OBJECT_NAME_NOT_FOUND` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetPersistedStateLocation(
    source: GuestPtr<u16>,
    _custom: GuestPtr<u16>,
    default: GuestPtr<u16>,
    kind: u32,
    target: GuestPtr<u16>,
    room: u32,
    returned: GuestPtr<u32>,
) -> NtStatus {
    /// `LocationTypeMaximum`.
    const KINDS: u32 = 2;
    if source.is_null() || kind >= KINDS || (target.is_null() && room != 0) {
        return NtStatus::INVALID_PARAMETER;
    }
    if default.is_null() {
        return NtStatus::OBJECT_NAME_NOT_FOUND;
    }
    let path = match text::copied(text::terminated(default)) {
        Ok(path) => path,
        Err(s) => return s,
    };
    let answer = |path: &mut Text| {
        let need = 2 * (path.len() as u32 + 1);
        if !returned.is_null() {
            returned.write(need);
        }
        if room < need {
            return NtStatus::BUFFER_OVERFLOW;
        }
        GuestSlice::new(target, path.len()).copy_from(path);
        target.add(path.len()).write(0);
        NtStatus::SUCCESS
    };
    ptr::keeping(path, answer).1
}
