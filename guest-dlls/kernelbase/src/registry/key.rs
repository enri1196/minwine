//! The keys behind the handles that the registry functions get (D307, D1447): keys
//! of kernelbase's own, the predefined ones, and `HKEY_CLASSES_ROOT`, which is two
//! keys in one: the user's classes and the machine's.

use alloc::vec::Vec;

use guest_common::atomic::Atomic;
use guest_common::field;
use guest_common::sync::SpinLock;
use nt_types::abi::{KeyNameInformation, ObjectAttributes, SecurityAttributes, UnicodeString};
use nt_types::registry::{access as ka, disposition, key_class as kc, options as ko, set_class};
use nt_types::{NtStatus, Ptr, narrow, token};

use crate::answer::*;
use crate::handle::{HKey, Handle};
use crate::imports::ProcessHeap;
use crate::list::{List, Node};
use crate::nt::{self, CURRENT_PROCESS, OBJ_CASE_INSENSITIVE, Sid, imports as ntdll};
use crate::owned::Owned;
use crate::ptr::{self, GuestPtr, start_of_mut};
use crate::security::SidCopy;
use crate::text::{Units, with_room, zeroed};
use crate::tokens::TOKEN_QUERY;

pub const BACKSLASH: u16 = b'\\' as u16;

/// `ERROR_BADKEY`.
pub const BADKEY: Win32 = Win32(1010);

/// Add `item` to `list`, when there is memory for it.
pub fn push<T>(list: &mut Vec<T, ProcessHeap>, item: T) -> R<()> {
    list.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    list.push(item);
    Ok(())
}

/// The parts of a path, which have their separators.
pub fn joined(parts: &[&[u16]]) -> R<Units> {
    let mut path = with_room(parts.iter().map(|part| part.len()).sum())?;
    parts.iter().for_each(|part| path.extend_from_slice(part));
    Ok(path)
}

/// `path` and `name` below it; one of them may be empty.
pub fn below(path: &[u16], name: &[u16]) -> R<Units> {
    let separator: &[u16] = if path.is_empty() || name.is_empty() { &[] } else { &[BACKSLASH] };
    joined(&[path, separator, name])
}

/// The ASCII text `s` in UTF-16.
pub fn units(s: &str) -> R<Units> {
    let mut units = with_room(s.len())?;
    units.extend(s.encode_utf16());
    Ok(units)
}

/// A key's or a value's information as an NT call writes it: a structure, and the
/// texts and data that its offsets name.
pub struct Info(Units);

impl Info {
    /// What `call` writes to the room of that many bytes, asked again with more while it
    /// says that it needs more: another thread may make the key's value longer meanwhile.
    pub fn ask(call: impl Fn(GuestPtr<u8>, u32, GuestPtr<u32>) -> NtStatus) -> R<Info> {
        let (mut room, mut needed) = (512, 0);
        loop {
            let mut info: Units = zeroed(room / 2)?;
            match call(start_of_mut(&mut info).cast(), 2 * info.len() as u32, GuestPtr::of(&mut needed)) {
                NtStatus::BUFFER_OVERFLOW | NtStatus::BUFFER_TOO_SMALL => room = (needed as usize + 8).max(room),
                status => return check(status).map(|()| Info(info)),
            }
        }
    }

    /// The structure that the information begins with.
    pub fn head<T: ptr::Pod>(&self) -> T {
        debug_assert!(size_of::<T>() <= 2 * self.0.len());
        ptr::start_of(&self.0).cast::<T>().read()
    }

    /// The text of `bytes` at `offset`; a key without a class has no offset.
    pub fn units(&self, offset: u32, bytes: u32) -> &[u16] {
        let from = offset as usize / 2;
        self.0.get(from..from + bytes as usize / 2).unwrap_or(&[])
    }

    /// The `length` bytes at `offset`.
    pub fn bytes(&self, offset: u32, length: u32) -> &[u8] {
        let (from, length) = (offset as usize, length as usize);
        if from + length > 2 * self.0.len() {
            return &[];
        }
        ptr::bytes(ptr::start_of(&self.0).cast::<u8>().add(from).addr(), length)
    }

    /// The text of `bytes` behind the structure `T`.
    pub fn behind<T>(&self, bytes: u32) -> &[u16] {
        self.units(size_of::<T>() as u32, bytes)
    }
}

/// The information `class` of `key`.
pub fn query(key: HKey, class: u32) -> R<Info> {
    Info::ask(|to, room, needed| ntdll::NtQueryKey(key, class, to, room, needed))
}

/// The full name of `key`.
pub fn name_of(key: HKey) -> R<Units> {
    let info = query(key, kc::NAME)?;
    // The structure is the name's length alone.
    joined(&[info.behind::<KeyNameInformation>(info.head::<u32>())])
}

/// What a key is made with.
#[derive(Clone, Copy, Debug, Default)]
pub struct New<'a> {
    pub access: u32,
    /// `REG_OPTION_*`.
    pub options: u32,
    pub class: Option<&'a [u16]>,
    pub security: Security,
}

/// What the program's security attributes say, read once.
#[derive(Clone, Copy, Debug, Default)]
pub struct Security {
    /// `OBJ_INHERIT`, or nothing.
    inherit: u32,
    /// The security descriptor, which only the NT layer reads.
    descriptor: Ptr,
}

impl Security {
    pub fn read(at: GuestPtr<SecurityAttributes>) -> Security {
        if at.is_null() {
            return Security::default();
        }
        let descriptor = field!(at, SecurityAttributes.security_descriptor).read();
        Security { inherit: nt::inherit(at), descriptor }
    }
}

/// The attributes that name the key `name` below `root`, or that `name` is the
/// absolute path of when `root` is NULL.
fn attributes(root: HKey, name: &mut UnicodeString, flags: u32) -> ObjectAttributes {
    let mut attributes = ObjectAttributes::new(GuestPtr::of(name).addr(), OBJ_CASE_INSENSITIVE | flags);
    attributes.root_directory = narrow(root.wide());
    attributes
}

/// `NtOpenKeyEx` of `name` below `root`. The call itself stores the key at `to`, so that
/// a bad pointer there leaves no key open.
pub fn open_to(to: GuestPtr<HKey>, root: HKey, name: &[u16], access: u32, options: u32) -> R<()> {
    let mut name = nt::string(name).map_err(of_status)?;
    let mut attributes = attributes(root, &mut name, 0);
    check(ntdll::NtOpenKeyEx(to, access, GuestPtr::of(&mut attributes), options))
}

/// A key of kernelbase's own, closed when dropped; a predefined one stays.
#[derive(Debug)]
pub struct OpenKey(HKey);

impl Drop for OpenKey {
    fn drop(&mut self) {
        if Predefined::of(self.0).is_none() {
            ntdll::NtClose(self.0.object());
        }
    }
}

impl OpenKey {
    /// The key that a call has just opened.
    pub fn new(key: HKey) -> OpenKey {
        OpenKey(key)
    }

    /// Open `name` below `root`, or the absolute path `name` when `root` is NULL.
    pub fn open(root: HKey, name: &[u16], access: u32, options: u32) -> R<OpenKey> {
        let mut key = HKey::NULL;
        open_to(GuestPtr::of(&mut key), root, name, access, options).map(|()| OpenKey(key))
    }

    /// Open or make the key `name`, whose parent is there: the key, and its
    /// `REG_*_KEY` disposition.
    pub fn create(root: HKey, name: &[u16], new: &New<'_>) -> R<(OpenKey, u32)> {
        let mut name = nt::string(name).map_err(of_status)?;
        let mut class = new.class.map(nt::string).transpose().map_err(of_status)?;
        let mut attributes = attributes(root, &mut name, new.security.inherit);
        attributes.security_descriptor = new.security.descriptor;
        let (mut key, mut disposition) = (HKey::NULL, 0);
        check(ntdll::NtCreateKey(
            GuestPtr::of(&mut key),
            new.access,
            GuestPtr::of(&mut attributes),
            0,
            class.as_mut().map_or(GuestPtr::null(), GuestPtr::of),
            new.options,
            GuestPtr::of(&mut disposition),
        ))?;
        Ok((OpenKey(key), disposition))
    }

    /// Open or make `path` below `root`, and the keys above it that are not there, which get
    /// its class too (run B34).
    pub fn create_path(root: HKey, path: &[u16], new: &New<'_>) -> R<(OpenKey, u32)> {
        // The whole path first: the common case, and links and views stay the NT layer's.
        match OpenKey::create(root, path, new) {
            // No keys are made above a link (run B31).
            Err(Win32::FILE_NOT_FOUND | Win32::PATH_NOT_FOUND) if new.options & ko::CREATE_LINK == 0 => {}
            made => return made,
        }
        let access = ka::CREATE_SUB_KEY | new.access & ka::WOW64_RES;
        let above = New { access, options: new.options, class: new.class, ..New::default() };
        let mut parent: Option<OpenKey> = None;
        let mut names = path.split(|&c| c == BACKSLASH).filter(|name| !name.is_empty()).peekable();
        while let Some(name) = names.next() {
            let at = parent.as_ref().map_or(root, OpenKey::handle);
            if names.peek().is_none() {
                return OpenKey::create(at, name, new);
            }
            let (made, _) = OpenKey::create(at, name, &above)?;
            parent = Some(made);
        }
        Err(Win32::FILE_NOT_FOUND)
    }

    /// Another handle of the key `key`, with the same rights. A predefined one is itself.
    pub fn duplicate(key: HKey) -> R<OpenKey> {
        const SAME_ACCESS: u32 = 2;
        if Predefined::of(key).is_some() {
            return Ok(OpenKey(key));
        }
        let mut own = Handle::NULL;
        let to = GuestPtr::of(&mut own);
        check(ntdll::NtDuplicateObject(CURRENT_PROCESS, key.object(), CURRENT_PROCESS, to, 0, 0, SAME_ACCESS))?;
        Ok(OpenKey(HKey::from_wide(own.wide())))
    }

    pub fn handle(&self) -> HKey {
        self.0
    }

    /// The key, to be closed by who gets it.
    pub fn into_handle(self) -> HKey {
        core::mem::ManuallyDrop::new(self).0
    }
}

/// The keys that the predefined handles stand for, and the machine's half of
/// `HKEY_CLASSES_ROOT`, whose user half is the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    UserClasses,
    User,
    Machine,
    Users,
    Profile,
    MachineClasses,
}

/// Each root's key, opened when it is first needed and kept until the process ends.
static KEPT: [Atomic<Handle>; 6] = [const { Atomic::zero() }; 6];

const USERS: [u16; 15] = nt::units(r"\REGISTRY\USER\");
const MACHINE: [u16; 17] = nt::units(r"\REGISTRY\MACHINE");
const SOFTWARE_CLASSES: [u16; 17] = nt::units(r"\SOFTWARE\Classes");
const CURRENT_PROFILE: [u16; 51] = nt::units(r"\SYSTEM\CurrentControlSet\Hardware Profiles\Current");

/// The SID of the process's user as text, once it has been asked for.
static USER: SpinLock<Option<UserSid>> = SpinLock::new(None);

/// `S-1-5-21-…`, at most 52 characters.
#[derive(Clone, Copy)]
struct UserSid {
    text: [u16; 64],
    length: usize,
}

impl UserSid {
    fn get() -> R<UserSid> {
        if let Some(sid) = USER.with(|sid| *sid) {
            return Ok(sid);
        }
        let sid = UserSid::ask()?;
        USER.with(|kept| *kept = Some(sid));
        Ok(sid)
    }

    /// The user of the process's token, whose key below `HKEY_USERS` is the current user's
    /// (D794), whatever other users' keys a program loads there.
    fn ask() -> R<UserSid> {
        let (mut token, mut needed) = (Handle::NULL, 0);
        check(ntdll::NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, GuestPtr::of(&mut token)))?;
        let token = Owned::new(token);
        // A `TOKEN_USER`, which begins with the pointer to its SID.
        let mut user = [0u64; 16];
        let (to, room) = (GuestPtr::of(&mut user), size_of_val(&user) as u32);
        check(ntdll::NtQueryInformationToken(
            token.handle(),
            token::class::USER,
            to.cast(),
            room,
            GuestPtr::of(&mut needed),
        ))?;
        let sid = SidCopy::read(to.cast::<GuestPtr<Sid>>().read()).ok_or(Win32::INVALID_DATA)?;
        let mut kept = UserSid { text: [0; 64], length: 0 };
        let mut fits = true;
        let formatted = rtl::sidstr::format(sid.bytes(), &mut |unit| match kept.text.get_mut(kept.length) {
            Some(to) => (*to, kept.length) = (unit, kept.length + 1),
            None => fits = false,
        });
        if formatted.is_ok() && fits { Ok(kept) } else { Err(Win32::INVALID_DATA) }
    }
}

/// The path of the user's key, and `rest` behind it.
pub fn user_path(rest: &[u16]) -> R<Units> {
    let sid = UserSid::get()?;
    joined(&[&USERS, &sid.text[..sid.length], rest])
}

impl Root {
    /// The key's full name.
    pub fn path(self) -> R<Units> {
        match self {
            Root::UserClasses => user_path(&nt::units::<8>("_Classes")),
            Root::User => user_path(&[]),
            Root::Machine => joined(&[&MACHINE]),
            Root::Users => joined(&[&USERS[..USERS.len() - 1]]),
            Root::Profile => joined(&[&MACHINE, &CURRENT_PROFILE]),
            Root::MachineClasses => joined(&[&MACHINE, &SOFTWARE_CLASSES]),
        }
    }

    /// The kept key.
    pub fn handle(self) -> R<HKey> {
        let kept = &KEPT[self as usize];
        let key = kept.load();
        if !key.is_null() {
            return Ok(HKey::from_wide(key.wide()));
        }
        let key = OpenKey::open(HKey::NULL, &self.path()?, ka::ALL, 0)?;
        match self {
            Root::UserClasses => Half::User.mark(&key),
            Root::MachineClasses => Half::Machine.mark(&key),
            _ => {}
        }
        // Of two threads that open it at once, one's key stays.
        match kept.compare_exchange(Handle::NULL, key.handle().object()) {
            Ok(()) => Ok(key.into_handle()),
            Err(other) => Ok(HKey::from_wide(other.wide())),
        }
    }
}

/// What a predefined handle's number names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Predefined {
    Root(Root),
    /// The performance data, which minwine has none of.
    Performance,
    /// `HKEY_DYN_DATA`, which Windows NT never had.
    Dynamic,
    Unknown,
}

impl Predefined {
    /// The predefined key that `key` is, if it is one.
    pub fn of(key: HKey) -> Option<Predefined> {
        let (high, low) = ((key.wide() >> 32) as u32, key.wide() as u32);
        if !matches!(high, 0 | u32::MAX) || low & 0xFFFF_FF00 != 0x8000_0000 {
            return None;
        }
        Some(match low & 0xFF {
            0 => Predefined::Root(Root::UserClasses),
            1 => Predefined::Root(Root::User),
            2 => Predefined::Root(Root::Machine),
            3 => Predefined::Root(Root::Users),
            5 => Predefined::Root(Root::Profile),
            4 | 0x50 | 0x60 => Predefined::Performance,
            6 => Predefined::Dynamic,
            _ => Predefined::Unknown,
        })
    }
}

/// A key that `RegOverridePredefKey` has put in the place of `root`.
struct Override {
    root: Root,
    key: OpenKey,
    /// The calls that use it at the moment, and one while it is `current`: the last of them
    /// closes it.
    users: u32,
    /// Another one has not taken its place yet.
    current: bool,
}

/// All that are used. Nothing but the counts is changed while this is held: a key is closed
/// behind it.
static OVERRIDES: SpinLock<List<Override>> = SpinLock::new(List::new());

/// Put `key` in the place of `root`, or take away what is there.
pub fn set_override(root: Root, key: Option<OpenKey>) -> R<()> {
    let new = key.map(|key| Node::new(Override { root, key, users: 1, current: true })).transpose()?;
    let before = OVERRIDES.with(|all| {
        let before = all.iter_mut().find(|one| one.current && one.root == root).map(|one| {
            one.current = false;
            one.key.handle()
        });
        if let Some(new) = new {
            all.push(new);
        }
        before
    });
    drop(before.map(InUse));
    Ok(())
}

/// One use of an override. The key stays open until this is dropped, whatever other threads
/// put in its place.
struct InUse(HKey);

impl InUse {
    /// What is in the place of `root` now.
    fn of(root: Root) -> Option<InUse> {
        OVERRIDES.with(|all| {
            let one = all.iter_mut().find(|one| one.current && one.root == root)?;
            one.users += 1;
            Some(InUse(one.key.handle()))
        })
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        let unused = OVERRIDES.with(|all| {
            let one = all.iter_mut().find(|one| one.key.handle() == self.0)?;
            one.users -= 1;
            if one.users == 0 { all.take(|one| one.key.handle() == self.0) } else { None }
        });
        drop(unused);
    }
}

/// Which half of `HKEY_CLASSES_ROOT` a key is of. A handle has it as its tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    /// It is no key of `HKEY_CLASSES_ROOT`.
    None = 0,
    User = 1,
    Machine = 2,
}

impl Half {
    fn of(key: HKey) -> Half {
        let (mut tag, mut needed) = (0u32, 0);
        let to = GuestPtr::of(&mut tag).cast();
        let status = ntdll::NtQueryKey(key, kc::HANDLE_TAGS, to, size_of::<u32>() as u32, GuestPtr::of(&mut needed));
        match tag & 3 {
            1 if status == NtStatus::SUCCESS => Half::User,
            2 if status == NtStatus::SUCCESS => Half::Machine,
            _ => Half::None,
        }
    }

    /// Mark `key` as one of this half.
    fn mark(self, key: &OpenKey) {
        let mut tag = self as u32;
        let at = GuestPtr::of(&mut tag).cast();
        ntdll::NtSetInformationKey(key.handle(), set_class::SET_HANDLE_TAGS, at, size_of::<u32>() as u32);
    }
}

/// Open `path` below `HKEY_CLASSES_ROOT`: the user's key if it is there, else the
/// machine's (D307). An override does not matter: the path is of a key that is below the
/// halves themselves.
fn open_class(path: &[u16], access: u32, options: u32) -> R<(OpenKey, Half)> {
    for (half, root) in [(Half::User, Root::UserClasses), (Half::Machine, Root::MachineClasses)] {
        let opened = root.handle().and_then(|root| OpenKey::open(root, path, access, options));
        match opened {
            Ok(key) => {
                half.mark(&key);
                return Ok((key, half));
            }
            Err(Win32::FILE_NOT_FOUND) => {}
            Err(e) => return Err(e),
        }
    }
    Err(Win32::FILE_NOT_FOUND)
}

/// The key that a function was given, or one below it that the function has opened.
pub struct Key {
    held: Held,
    /// `None` until it is asked for, which only some functions need.
    half: Option<Half>,
}

enum Held {
    /// The program's, or a kept one.
    Given(HKey),
    Own(OpenKey),
    /// An override, which another thread may replace meanwhile.
    Override(InUse),
}

impl Key {
    /// The key behind the program's handle `key`.
    pub fn of(key: HKey) -> R<Key> {
        if key.is_null() {
            return Err(Win32::INVALID_HANDLE);
        }
        let root = match Predefined::of(key) {
            None => return Ok(Key { held: Held::Given(key), half: None }),
            Some(Predefined::Root(root)) => root,
            Some(Predefined::Dynamic) => return Err(Win32::CALL_NOT_IMPLEMENTED),
            Some(Predefined::Performance | Predefined::Unknown) => return Err(Win32::INVALID_HANDLE),
        };
        if let Some(key) = InUse::of(root) {
            return Ok(Key { held: Held::Override(key), half: Some(Half::None) });
        }
        let half = if root == Root::UserClasses { Half::User } else { Half::None };
        Ok(Key { held: Held::Given(root.handle()?), half: Some(half) })
    }

    /// For the NT calls.
    pub fn handle(&self) -> HKey {
        match &self.held {
            Held::Given(key) => *key,
            Held::Own(key) => key.handle(),
            Held::Override(key) => key.0,
        }
    }

    fn half(&self) -> Half {
        self.half.unwrap_or_else(|| Half::of(self.handle()))
    }

    /// The path below the half `half`, which the key is of, and `name` below it.
    fn class_path(&self, half: Half, name: &[u16]) -> R<Units> {
        let root = if half == Half::User { Root::UserClasses } else { Root::MachineClasses };
        let (own, root) = (name_of(self.handle())?, root.path()?);
        below(own.get(root.len() + 1..).unwrap_or(&[]), name)
    }

    /// Open `name` below the key, or the key itself once more for an empty name.
    pub fn open(&self, name: &[u16], access: u32, options: u32) -> R<(OpenKey, Half)> {
        match self.half() {
            Half::None => OpenKey::open(self.handle(), name, access, options).map(|key| (key, Half::None)),
            half => open_class(&self.class_path(half, name)?, access, options),
        }
    }

    /// The key itself for an empty name, else `name` opened below it.
    pub fn at(self, name: &[u16], access: u32) -> R<Key> {
        if name.is_empty() {
            return Ok(self);
        }
        let (key, half) = self.open(name, access, 0)?;
        Ok(Key { held: Held::Own(key), half: Some(half) })
    }

    /// Open or make `name` below the key. One that `HKEY_CLASSES_ROOT` does not have is made
    /// in the machine's half (run r4 of D307).
    pub fn create(&self, name: &[u16], new: &New<'_>) -> R<(OpenKey, u32)> {
        let half = self.half();
        if half == Half::None {
            return OpenKey::create_path(self.handle(), name, new);
        }
        let path = self.class_path(half, name)?;
        match open_class(&path, new.access, 0) {
            Ok((key, _)) => return Ok((key, disposition::OPENED_EXISTING_KEY)),
            Err(Win32::FILE_NOT_FOUND) => {}
            Err(e) => return Err(e),
        }
        let made = OpenKey::create_path(Root::MachineClasses.handle()?, &path, new)?;
        Half::Machine.mark(&made.0);
        Ok(made)
    }

    /// The machine's key of the same path as this one, which is of the user's half of
    /// `HKEY_CLASSES_ROOT`, if there is one.
    pub fn counterpart(&self, access: u32) -> Option<OpenKey> {
        if self.half() != Half::User {
            return None;
        }
        let path = self.class_path(Half::User, &[]).ok()?;
        OpenKey::open(Root::MachineClasses.handle().ok()?, &path, access, 0).ok()
    }
}

/// Call `f` with the attributes that name the absolute path `path`.
pub fn with_path(path: &[u16], f: impl FnOnce(GuestPtr<ObjectAttributes>) -> NtStatus) -> R<()> {
    let mut name = nt::string(path).map_err(of_status)?;
    let mut attributes = attributes(HKey::NULL, &mut name, 0);
    check(f(GuestPtr::of(&mut attributes)))
}
