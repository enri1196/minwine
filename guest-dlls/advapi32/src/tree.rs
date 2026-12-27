//! `TreeSetNamedSecurityInfo` and `TreeResetNamedSecurityInfo` (M11,
//! D1281): the parts set on a file or key and on everything below it, each
//! object through `SetNamedSecurityInfo`'s code, which gives it its parent's
//! inheritable entries. So a container is done before what it holds.
//!
//! A link below the root is not followed: a link key gets the parts itself,
//! a link to a file or directory cannot hold a descriptor here and is
//! reported as `ERROR_NOT_SUPPORTED` (D1282). The root is the object
//! `SetNamedSecurityInfo` sets under that name. Each container is held open
//! while what it holds is set, and only an object that stands in it is: a
//! container replaced by a link meanwhile leads nowhere (D1284).

use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::Win32FindDataW;
use rtl::descriptor::{DACL, GROUP, LABEL, OWNER, SACL, UNPROTECTED_DACL};

use crate::error::{self, Win32};
use crate::handle::Handle;
use crate::imports::{self as k, HeapBlock};
use crate::object::{
    self, FILE_ATTRIBUTE_DIRECTORY, INVALID_HANDLE_VALUE, Kind, ObjectType, Opened, READ_CONTROL, Within, open_named,
    open_own,
};
use crate::ptr::{self, Acl, GuestPtr, Sid};
use crate::secinfo::{Change, set_by_name};
use crate::store::{self, Units};

/// `ERROR_ACCESS_DENIED`, not `ERROR_CANCELLED` (native run 52106714478, D1417).
const CANCELLED: Win32 = Win32::ACCESS_DENIED;

/// Units of the longest name with its NUL, and the deepest tree walked:
/// Windows' limit for keys. What is below it is reported as
/// `ERROR_FILENAME_EXCED_RANGE`.
const PATH: usize = 0x8000;
const DEPTH: u32 = 512;
const SLASH: u16 = b'\\' as u16;

/// `TREE_SEC_INFO`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Set,
    Reset,
    KeepExplicit,
}

impl Action {
    /// `TREE_SEC_INFO_SET`, `_RESET` and `_RESET_KEEP_EXPLICIT`.
    fn new(n: u32) -> Option<Action> {
        Some(match n {
            1 => Action::Set,
            2 => Action::Reset,
            3 => Action::KeepExplicit,
            _ => return None,
        })
    }
}

/// `PROG_INVOKE_SETTING`: when the progress function is called, and what it
/// answers. The program writes it, so it may be any number.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Setting(u32);

#[cfg(target_arch = "x86")]
impl ptr::Arg32 for Setting {}

impl Setting {
    const NEVER: Setting = Setting(1);
    const EVERY_OBJECT: Setting = Setting(2);
    const ON_ERROR: Setting = Setting(3);
    const CANCEL: Setting = Setting(4);
    const RETRY: Setting = Setting(5);
    const PRE_POST_ERROR: Setting = Setting(6);
}

/// `FN_PROGRESS`: the object's name, its status, the setting, the program's
/// own argument and whether the parts were set.
pub type Progress = extern "system" fn(GuestPtr<u16>, Win32, GuestPtr<Setting>, Ptr, u32); // raw-address: its own argument

/// The program's progress function with its argument. The SDK gives it no
/// convention, which is `__cdecl` in a program and `__stdcall` in Windows' own
/// code: a 32-bit program with a `__cdecl` one crashed (run 52106714478, D1417;
/// the cause is inferred). Either will do here: the stack comes back as it was.
#[derive(Clone, Copy)]
struct Watcher {
    f: GuestPtr<Progress>,
    args: Ptr, // raw-address: the program's own, passed on
}

impl Watcher {
    fn call(self, name: GuestPtr<u16>, status: Win32, setting: GuestPtr<Setting>, set: bool) {
        #[cfg(target_arch = "x86")]
        ptr::frame32::call_this(self.f.arg(), 0, &[name.arg(), status.0, setting.arg(), self.args, set.into()]);
        #[cfg(not(target_arch = "x86"))]
        ptr::GuestFn::<Progress>::new(self.f.addr()).call((name, status, setting, self.args, set.into()));
    }
}

struct Walk {
    ty: ObjectType,
    kind: Kind,
    change: Change,
    action: Action,
    /// The current object's name with its NUL.
    path: Units,
    /// The root's name starts with `\\?\`: names are taken as they are.
    literal: bool,
    watcher: Option<Watcher>,
    setting: Setting,
}

impl Walk {
    /// The name's length without its NUL.
    fn len(&self) -> usize {
        self.path.len() - 1
    }

    /// The name with `part` after it.
    fn push(&mut self, part: &[u16]) -> Result<(), Win32> {
        let len = self.len();
        let slash = len != 0 && self.path[len - 1] != SLASH;
        if len + usize::from(slash) + part.len() + 1 > PATH {
            return Err(error::FILENAME_EXCED_RANGE);
        }
        self.path.try_reserve(part.len() + 1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        self.path.truncate(len);
        self.path.extend(slash.then_some(SLASH));
        self.path.extend_from_slice(part);
        self.path.push(0);
        Ok(())
    }

    fn truncate(&mut self, len: usize) {
        self.path.truncate(len);
        self.path.push(0);
    }

    /// Tell the program, which may change the setting.
    fn report(&mut self, status: Win32, set: bool) {
        if let Some(watcher) = self.watcher {
            let (name, setting) = (ptr::start_of_mut(&mut self.path), GuestPtr::of(&mut self.setting));
            watcher.call(name, status, setting, set);
        }
    }

    /// Set the current object's parts and report it as the setting says;
    /// `Err` ends the walk. Only what failed is done again (inferred).
    fn apply(&mut self, within: Option<Within>) -> Result<Result<(), Win32>, Win32> {
        loop {
            let before = self.setting;
            if before == Setting::PRE_POST_ERROR {
                self.report(Win32::SUCCESS, false);
            }
            match self.setting {
                Setting::CANCEL => return Err(CANCELLED),
                Setting::RETRY => self.setting = before,
                _ => {}
            }
            let setting = self.setting;
            let done = self.set(within);
            let told = match setting {
                Setting::EVERY_OBJECT | Setting::PRE_POST_ERROR => true,
                Setting::ON_ERROR => done.is_err(),
                _ => false,
            };
            if told {
                self.report(done.into(), done.is_ok());
            }
            match self.setting {
                Setting::CANCEL => return Err(CANCELLED),
                Setting::RETRY => self.setting = setting,
                _ => return Ok(done),
            }
            if done.is_ok() {
                return Ok(done);
            }
        }
    }

    /// The root gets the parts as given. An object below it gets the same
    /// owner, group and label; its DACL is worked out again from its own
    /// explicit entries, or from none for a reset, and what it inherits.
    fn set(&self, within: Option<Within>) -> Result<(), Win32> {
        let c = &self.change;
        let set =
            |info: u32, dacl: GuestPtr<Acl>| set_by_name(&self.path, within, self.ty, &Change { info, dacl, ..*c });
        let Some(place) = within else { return set(c.info, c.dacl) };
        if c.info & DACL == 0 {
            return set(c.info, GuestPtr::null());
        }
        let others = c.info & (OWNER | GROUP | LABEL);
        if self.action == Action::Reset {
            // No entries.
            let mut empty = Acl { revision: 2, size: size_of::<Acl>() as u16, ..Default::default() };
            return set(others | DACL | UNPROTECTED_DACL, GuestPtr::of(&mut empty));
        }
        let current = open_own(&self.path, place, self.ty, READ_CONTROL)?.query(DACL)?;
        let dacl = current.dacl();
        // A NULL DACL has no entries to work out again.
        let info = if dacl.is_null() { others } else { others | DACL };
        if info == 0 { Ok(()) } else { set(info, dacl) }
    }

    /// An object below the root, and what it holds. What an object that could
    /// not be set holds is left alone (Learn).
    fn object(&mut self, place: Within, depth: u32) -> Result<(), Win32> {
        if depth > DEPTH {
            return self.stuck(depth, error::FILENAME_EXCED_RANGE);
        }
        match self.apply(Some(place))? {
            Ok(()) => self.below(Some(place), depth),
            Err(_) => Ok(()),
        }
    }

    fn below(&mut self, place: Option<Within>, depth: u32) -> Result<(), Win32> {
        if self.kind == Kind::Key { self.keys(place, depth) } else { self.files(place, depth) }
    }

    /// The current container, held open for what it holds.
    fn hold(&self, place: Option<Within>, access: u32) -> Result<Opened, Win32> {
        match place {
            Some(place) => open_own(&self.path, place, self.ty, access),
            None => open_named(&self.path, self.ty, access),
        }
    }

    /// What the current object holds, or one object of it, is not reached
    /// because of `e`: the object's failure, which is the call's at the root
    /// (`depth` 0). A retry would not mend it and is not made.
    fn stuck(&mut self, depth: u32, e: Win32) -> Result<(), Win32> {
        if matches!(self.setting, Setting::EVERY_OBJECT | Setting::ON_ERROR | Setting::PRE_POST_ERROR) {
            let setting = self.setting;
            self.report(e, false);
            match self.setting {
                Setting::CANCEL => return Err(CANCELLED),
                Setting::RETRY => self.setting = setting,
                _ => {}
            }
        }
        if depth == 0 { Err(e) } else { Ok(()) }
    }

    /// The object `name` of the container `dir`. A Win32 name loses the dots
    /// and spaces at its end (Learn, "Naming Files, Paths, and Namespaces"),
    /// so a file with such a name cannot be reached by it: it would be another
    /// file, or the directory itself.
    fn child(&mut self, dir: &Opened, name: &[u16], depth: u32) -> Result<(), Win32> {
        let len = self.len();
        let cut = matches!(name.last(), Some(&u) if u == u16::from(b'.') || u == u16::from(b' '));
        let done = match self.push(name) {
            Err(e) => self.stuck(depth + 1, e),
            Ok(()) if cut && self.kind != Kind::Key && !self.literal => self.stuck(depth + 1, Win32::INVALID_NAME),
            Ok(()) => {
                let leaf = self.len() - name.len();
                self.object(Within { dir, leaf }, depth + 1)
            }
        };
        self.truncate(len);
        done
    }

    /// A directory's entries; a root that is a reparse point has none. They
    /// are listed by its name, but each is set only where it stands in the
    /// directory held open.
    fn files(&mut self, place: Option<Within>, depth: u32) -> Result<(), Win32> {
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        let attributes = match object::attributes(&self.path) {
            Ok(a) => a,
            Err(e) => return self.stuck(depth, e),
        };
        let link = place.is_none() && attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0;
        if link || attributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return Ok(());
        }
        let dir = match self.hold(place, READ_CONTROL) {
            Ok(dir) => dir,
            Err(e) => return self.stuck(depth, e),
        };
        let len = self.len();
        if let Err(e) = self.push(&[u16::from(b'*')]) {
            return self.stuck(depth, e);
        }
        let first = Find::first(&self.path);
        self.truncate(len);
        let mut find = match first {
            Ok(find) => find,
            Err(e) => return self.stuck(depth, e),
        };
        loop {
            const DOT: u16 = b'.' as u16;
            let name = find.name()?;
            if name[..] != [DOT] && name[..] != [DOT, DOT] {
                self.child(&dir, &name, depth)?;
            }
            match find.next() {
                Ok(()) => {}
                Err(error::NO_MORE_FILES) => return Ok(()),
                Err(e) => return self.stuck(depth, e),
            }
        }
    }

    fn keys(&mut self, place: Option<Within>, depth: u32) -> Result<(), Win32> {
        /// `KEY_ENUMERATE_SUB_KEYS`.
        const KEY_ENUMERATE: u32 = 8;
        let dir = match self.hold(place, READ_CONTROL | KEY_ENUMERATE) {
            Ok(dir) => dir,
            Err(e) => return self.stuck(depth, e),
        };
        let Some(key) = dir.key() else { return self.stuck(depth, Win32::INVALID_HANDLE) };
        for index in 0.. {
            match store::subkey(key, index) {
                Ok(name) => self.child(&dir, &name, depth)?,
                Err(Win32::NO_MORE_ITEMS) => break,
                Err(Win32::NOT_ENOUGH_MEMORY) => return Err(Win32::NOT_ENOUGH_MEMORY),
                Err(e) => return self.stuck(depth, e),
            }
        }
        Ok(())
    }
}

/// A search for files, closed when dropped, and the entry it is at, which is on
/// the heap as the walk recurses.
struct Find {
    handle: Handle,
    data: HeapBlock,
}

impl Find {
    /// The first entry of the pattern `name` (with its NUL).
    fn first(name: &[u16]) -> Result<Find, Win32> {
        let data = HeapBlock::new(size_of::<Win32FindDataW>() as u64).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        let handle = k::FindFirstFileW(ptr::start_of(name), ptr::block_at(&data));
        if handle == INVALID_HANDLE_VALUE { Err(k::GetLastError()) } else { Ok(Find { handle, data }) }
    }

    fn next(&mut self) -> Result<(), Win32> {
        if k::FindNextFileW(self.handle, self.at()) == 0 { Err(k::GetLastError()) } else { Ok(()) }
    }

    fn at(&self) -> GuestPtr<Win32FindDataW> {
        ptr::block_at(&self.data)
    }

    /// The entry's name, without its NUL.
    fn name(&self) -> Result<Units, Win32> {
        let name = field!(self.at(), Win32FindDataW.file_name).cast();
        store::Text::Wide(name).copy(usize::MAX, Win32::INVALID_NAME)?.ok_or(Win32::INVALID_NAME)
    }
}

impl Drop for Find {
    fn drop(&mut self) {
        k::FindClose(self.handle);
    }
}

/// The root's failure is the call's; one below it is only told to the
/// progress function. An initial setting that does not say when to call that
/// function (to cancel or to retry an operation not begun) is
/// `ERROR_INVALID_PARAMETER` (inferred).
fn tree(
    name: GuestPtr<u16>,
    ty: ObjectType,
    change: Change,
    action: u32,
    watcher: Watcher,
    setting: Setting,
) -> Result<(), Win32> {
    let given = |bit: u32, null: bool| change.info & bit == 0 || !null;
    let whole = given(OWNER, change.owner.is_null())
        && given(GROUP, change.group.is_null())
        && given(DACL, change.dacl.is_null())
        && given(SACL | LABEL, change.sacl.is_null());
    let action = Action::new(action).filter(|_| whole && !name.is_null()).ok_or(Win32::INVALID_PARAMETER)?;
    let watcher = (!watcher.f.is_null()).then_some(watcher);
    let setting = if watcher.is_none() { Setting::NEVER } else { setting };
    if !matches!(setting, Setting::NEVER | Setting::EVERY_OBJECT | Setting::ON_ERROR | Setting::PRE_POST_ERROR) {
        return Err(Win32::INVALID_PARAMETER);
    }
    let kind = ty.kind(true)?;
    let path = object::name(name.into())?;
    if path.len() > PATH {
        return Err(error::FILENAME_EXCED_RANGE);
    }
    let literal = path.starts_with(&[SLASH, SLASH, u16::from(b'?'), SLASH]);
    let mut walk = Walk { ty, kind, change, action, path, literal, watcher, setting };
    walk.apply(None)??;
    walk.below(None, 0)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TreeSetNamedSecurityInfoW(
    name: GuestPtr<u16>,
    ty: ObjectType,
    info: u32,
    owner: GuestPtr<Sid>,
    group: GuestPtr<Sid>,
    dacl: GuestPtr<Acl>,
    sacl: GuestPtr<Acl>,
    action: u32,
    progress: GuestPtr<Progress>,
    setting: Setting,
    args: Ptr, // raw-address: the program's own, passed on
) -> Win32 {
    let change = Change { info, owner, group, dacl, sacl };
    tree(name, ty, change, action, Watcher { f: progress, args }, setting).into()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TreeResetNamedSecurityInfoW(
    name: GuestPtr<u16>,
    ty: ObjectType,
    info: u32,
    owner: GuestPtr<Sid>,
    group: GuestPtr<Sid>,
    dacl: GuestPtr<Acl>,
    sacl: GuestPtr<Acl>,
    keep: u32,
    progress: GuestPtr<Progress>,
    setting: Setting,
    args: Ptr, // raw-address: the program's own, passed on
) -> Win32 {
    let change = Change { info, owner, group, dacl, sacl };
    let action = if keep == 0 { 2 } else { 3 };
    tree(name, ty, change, action, Watcher { f: progress, args }, setting).into()
}

/// Windows has only the UTF-16 forms: these do nothing and fail (run
/// 52106714478, D1417). The error was seen of `GetInheritanceSourceA`; that it
/// is theirs too is inferred.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TreeSetNamedSecurityInfoA(
    _name: GuestPtr<u8>,
    _ty: ObjectType,
    _info: u32,
    _owner: GuestPtr<Sid>,
    _group: GuestPtr<Sid>,
    _dacl: GuestPtr<Acl>,
    _sacl: GuestPtr<Acl>,
    _action: u32,
    _progress: GuestPtr<Progress>,
    _setting: Setting,
    _args: Ptr, // raw-address: the program's own, not read
) -> Win32 {
    Win32::CALL_NOT_IMPLEMENTED
}

/// As [`TreeSetNamedSecurityInfoA`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TreeResetNamedSecurityInfoA(
    _name: GuestPtr<u8>,
    _ty: ObjectType,
    _info: u32,
    _owner: GuestPtr<Sid>,
    _group: GuestPtr<Sid>,
    _dacl: GuestPtr<Acl>,
    _sacl: GuestPtr<Acl>,
    _keep: u32,
    _progress: GuestPtr<Progress>,
    _setting: Setting,
    _args: Ptr, // raw-address: the program's own, not read
) -> Win32 {
    Win32::CALL_NOT_IMPLEMENTED
}
