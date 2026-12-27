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

use guest_common::ptr::{self, GuestPtr, addr_of, wcslen};
use nt_types::abi::Win32FindDataW;
use nt_types::{Ptr, wide};

use crate::imports::{self as k, HeapBlock};
use crate::secinfo::{
    self, DACL, GROUP, Kind, LABEL, OWNER, Opened, Part, READ_CONTROL, SACL, SE_DACL_PRESENT, UNPROTECTED_DACL, Within,
};

const SUCCESS: u32 = 0;
const NOT_ENOUGH_MEMORY: u32 = 8;
const NO_MORE_FILES: u32 = 18;
const CALL_NOT_IMPLEMENTED: u32 = 120;
const INVALID_PARAMETER: u32 = 87;
const INVALID_NAME: u32 = 123;
const FILENAME_EXCED_RANGE: u32 = 206;
const NO_MORE_ITEMS: u32 = 259;
/// `ERROR_ACCESS_DENIED`, not `ERROR_CANCELLED` (native run 52106714478, D1417).
const CANCELLED: u32 = 5;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
/// `KEY_ENUMERATE_SUB_KEYS`.
const KEY_ENUMERATE: u32 = 8;

/// `TREE_SEC_INFO_SET`, `_RESET` and `_RESET_KEEP_EXPLICIT`.
const SET: u32 = 1;
const RESET: u32 = 2;
const RESET_KEEP_EXPLICIT: u32 = 3;

/// `PROG_INVOKE_SETTING`.
const NEVER: u32 = 1;
const EVERY_OBJECT: u32 = 2;
const ON_ERROR: u32 = 3;
const CANCEL: u32 = 4;
const RETRY: u32 = 5;
const PRE_POST_ERROR: u32 = 6;

/// Units of the longest name, and the deepest tree walked: Windows' limit
/// for keys. What is below it is reported as `ERROR_FILENAME_EXCED_RANGE`.
const PATH: usize = 0x8000;
const DEPTH: u32 = 512;
const SLASH: u16 = b'\\' as u16;

struct Parts {
    info: u32,
    owner: u64,
    group: u64,
    dacl: u64,
    sacl: u64,
}

struct Walk {
    kind: Kind,
    ty: u32,
    parts: Parts,
    action: u32,
    /// The current object's name.
    path: HeapBlock,
    len: usize,
    /// The root's name starts with `\\?\`: names are taken as they are.
    literal: bool,
    progress: u64,
    setting: u32,
    args: u64,
}

/// Call the program's `FN_PROGRESS`. The SDK gives it no convention, which is
/// `__cdecl` in a program and `__stdcall` in Windows' own code: a 32-bit
/// program with a `__cdecl` one crashed (run 52106714478, D1417; the cause is
/// inferred). Either will do here: the stack comes back as it was.
fn call_progress(f: u64, a: [u64; 5]) {
    #[cfg(target_arch = "x86")]
    ptr::frame32::call_this(nt_types::narrow(f), 0, &a.map(nt_types::narrow));
    #[cfg(not(target_arch = "x86"))]
    ptr::call5(f, a[0], a[1], a[2], a[3], a[4]);
}

impl Walk {
    fn units(&self) -> GuestPtr<u16> {
        GuestPtr::new(self.path.addr())
    }

    /// The name with `part` after it; `false` when it does not fit.
    fn push(&mut self, part: &[u16]) -> bool {
        let slash = self.len == 0 || self.units().add(self.len - 1).read() != SLASH;
        let at = self.len + usize::from(slash && self.len != 0);
        if at + part.len() + 1 > PATH {
            return false;
        }
        if at != self.len {
            self.units().add(self.len).write(SLASH);
        }
        for (i, &u) in part.iter().enumerate() {
            self.units().add(at + i).write(u);
        }
        self.truncate(at + part.len());
        true
    }

    fn truncate(&mut self, len: usize) {
        self.len = len;
        self.units().add(len).write(0);
    }

    /// Tell the program, which may change the setting.
    fn report(&mut self, status: u32, set: bool) {
        if self.progress != 0 {
            let setting = addr_of(&mut self.setting);
            call_progress(self.progress, [self.path.addr(), status.into(), setting, self.args, set.into()]);
        }
    }

    /// Set the current object's parts and report it as the setting says;
    /// `Err` ends the walk. Only what failed is done again (inferred).
    fn apply(&mut self, within: Option<Within>) -> Result<u32, u32> {
        loop {
            let before = self.setting;
            if before == PRE_POST_ERROR {
                self.report(SUCCESS, false);
            }
            match self.setting {
                CANCEL => return Err(CANCELLED),
                RETRY => self.setting = before,
                _ => {}
            }
            let setting = self.setting;
            let e = self.set(within);
            if matches!(setting, EVERY_OBJECT | PRE_POST_ERROR) || (setting == ON_ERROR && e != SUCCESS) {
                self.report(e, e == SUCCESS);
            }
            match self.setting {
                CANCEL => return Err(CANCELLED),
                RETRY => self.setting = setting,
                _ => return Ok(e),
            }
            if e == SUCCESS {
                return Ok(e);
            }
        }
    }

    /// The root gets the parts as given. An object below it gets the same
    /// owner, group and label; its DACL is worked out again from its own
    /// explicit entries, or from none for a reset, and what it inherits.
    fn set(&self, within: Option<Within>) -> u32 {
        let p = &self.parts;
        let name = self.path.addr();
        let set =
            |info: u32, dacl: u64| secinfo::set_by_name(name, within, self.ty, info, p.owner, p.group, dacl, p.sacl);
        let Some(place) = within else { return set(p.info, p.dacl) };
        if p.info & DACL == 0 {
            return set(p.info, 0);
        }
        let others = p.info & (OWNER | GROUP | LABEL);
        if self.action == RESET {
            // An empty ACL: revision 2, 8 bytes, no entries.
            let mut empty = [2u32 | 8 << 16, 0];
            let info = others | DACL | UNPROTECTED_DACL;
            return set(info, addr_of(&mut empty));
        }
        let current = secinfo::open_own(name, place, self.ty, READ_CONTROL).and_then(|o| secinfo::query(&o, DACL));
        let current = match current {
            Ok(sd) => sd,
            Err(e) => return e,
        };
        let there = secinfo::control_of(current.addr()) & SE_DACL_PRESENT != 0;
        let dacl = if there { secinfo::part(current.addr(), Part::Dacl) } else { 0 };
        // A NULL DACL has no entries to work out again.
        let info = if dacl == 0 { others } else { others | DACL };
        if info == 0 {
            return SUCCESS;
        }
        set(info, dacl)
    }

    /// An object below the root, and what it holds. What an object that could
    /// not be set holds is left alone (Learn).
    fn object(&mut self, place: Within, depth: u32) -> Result<(), u32> {
        if depth > DEPTH {
            return self.stuck(depth, FILENAME_EXCED_RANGE);
        }
        if self.apply(Some(place))? != SUCCESS {
            return Ok(());
        }
        self.below(Some(place), depth)
    }

    fn below(&mut self, place: Option<Within>, depth: u32) -> Result<(), u32> {
        if self.kind == Kind::Key { self.keys(place, depth) } else { self.files(place, depth) }
    }

    /// The current container, held open for what it holds.
    fn hold(&self, place: Option<Within>, access: u32) -> Result<Opened, u32> {
        match place {
            Some(place) => secinfo::open_own(self.path.addr(), place, self.ty, access),
            None => secinfo::open_named(self.path.addr(), self.kind, self.ty, access),
        }
    }

    /// What the current object holds, or one object of it, is not reached
    /// because of `e`: the object's failure, which is the call's at the root
    /// (`depth` 0). A retry would not mend it and is not made.
    fn stuck(&mut self, depth: u32, e: u32) -> Result<(), u32> {
        if matches!(self.setting, EVERY_OBJECT | ON_ERROR | PRE_POST_ERROR) {
            let setting = self.setting;
            self.report(e, false);
            match self.setting {
                CANCEL => return Err(CANCELLED),
                RETRY => self.setting = setting,
                _ => {}
            }
        }
        if depth == 0 { Err(e) } else { Ok(()) }
    }

    /// The object `name` of the container `dir`. A Win32 name loses the dots
    /// and spaces at its end (Learn, "Naming Files, Paths, and Namespaces"),
    /// so a file with such a name cannot be reached by it: it would be another
    /// file, or the directory itself.
    fn child(&mut self, dir: &Opened, name: &[u16], depth: u32) -> Result<(), u32> {
        let len = self.len;
        let cut = matches!(name.last(), Some(&u) if u == u16::from(b'.') || u == u16::from(b' '));
        let done = if !self.push(name) {
            self.stuck(depth + 1, FILENAME_EXCED_RANGE)
        } else if cut && self.kind != Kind::Key && !self.literal {
            self.stuck(depth + 1, INVALID_NAME)
        } else {
            let leaf = self.units().add(self.len - name.len()).addr();
            self.object(Within { dir, leaf }, depth + 1)
        };
        self.truncate(len);
        done
    }

    /// A directory's entries; a root that is a reparse point has none. They
    /// are listed by its name, but each is set only where it stands in the
    /// directory held open.
    fn files(&mut self, place: Option<Within>, depth: u32) -> Result<(), u32> {
        let attributes = k::GetFileAttributesW(self.path.addr());
        if attributes == INVALID_FILE_ATTRIBUTES {
            return self.stuck(depth, k::GetLastError());
        }
        let link = place.is_none() && attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0;
        if link || attributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return Ok(());
        }
        let dir = match self.hold(place, READ_CONTROL) {
            Ok(dir) => dir,
            Err(e) => return self.stuck(depth, e),
        };
        // The data is on the heap, as this recurses.
        let data = HeapBlock::new(size_of::<Win32FindDataW>() as u64).ok_or(NOT_ENOUGH_MEMORY)?;
        let len = self.len;
        if !self.push(&[u16::from(b'*')]) {
            return self.stuck(depth, FILENAME_EXCED_RANGE);
        }
        let find = k::FindFirstFileW(self.path.addr(), data.addr());
        self.truncate(len);
        if find == INVALID_HANDLE_VALUE {
            return self.stuck(depth, k::GetLastError());
        }
        let mut done = Ok(());
        while done.is_ok() {
            let name = data.addr() + core::mem::offset_of!(Win32FindDataW, file_name) as u64;
            let name = ptr::units(name, wcslen(name));
            const DOT: u16 = b'.' as u16;
            if name != [DOT] && name != [DOT, DOT] {
                done = self.child(&dir, name, depth);
            }
            if done.is_ok() && k::FindNextFileW(find, data.addr()) == 0 {
                match k::GetLastError() {
                    NO_MORE_FILES => {}
                    e => done = self.stuck(depth, e),
                }
                break;
            }
        }
        k::FindClose(find);
        done
    }

    fn keys(&mut self, place: Option<Within>, depth: u32) -> Result<(), u32> {
        let key = match self.hold(place, READ_CONTROL | KEY_ENUMERATE) {
            Ok(key) => key,
            Err(e) => return self.stuck(depth, e),
        };
        let name = HeapBlock::new(2 * 256).ok_or(NOT_ENOUGH_MEMORY)?;
        for index in 0.. {
            let mut size = 256u32;
            match k::RegEnumKeyExW(key.handle(), index, name.addr(), addr_of(&mut size), 0, 0, 0, 0) {
                SUCCESS => self.child(&key, ptr::units(name.addr(), size as usize), depth)?,
                NO_MORE_ITEMS => break,
                e => return self.stuck(depth, e),
            }
        }
        Ok(())
    }
}

/// The root's failure is the call's; one below it is only told to the
/// progress function. An initial setting that does not say when to call that
/// function (to cancel or to retry an operation not begun) is
/// `ERROR_INVALID_PARAMETER` (inferred).
#[allow(clippy::too_many_arguments)]
fn tree(name: u64, ty: u32, parts: Parts, action: u32, progress: Ptr, setting: u32, args: Ptr) -> u32 {
    let given = |bit: u32, p: u64| parts.info & bit == 0 || p != 0;
    let whole = given(OWNER, parts.owner)
        && given(GROUP, parts.group)
        && given(DACL, parts.dacl)
        && given(SACL | LABEL, parts.sacl);
    if name == 0 || !whole || !matches!(action, SET | RESET | RESET_KEEP_EXPLICIT) {
        return INVALID_PARAMETER;
    }
    let setting = if progress == 0 { NEVER } else { setting };
    if !matches!(setting, NEVER | EVERY_OBJECT | ON_ERROR | PRE_POST_ERROR) {
        return INVALID_PARAMETER;
    }
    let kind = match secinfo::kind_of(ty, true) {
        Ok(kind) => kind,
        Err(e) => return e,
    };
    let Some(path) = HeapBlock::new(2 * PATH as u64) else { return NOT_ENOUGH_MEMORY };
    let units = ptr::units(name, wcslen(name));
    let literal = units.starts_with(&[SLASH, SLASH, u16::from(b'?'), SLASH]);
    let progress = wide(progress);
    let mut walk = Walk { kind, ty, parts, action, path, len: 0, literal, progress, setting, args: wide(args) };
    if !walk.push(units) {
        return FILENAME_EXCED_RANGE;
    }
    match walk.apply(None) {
        Err(e) => return e,
        Ok(SUCCESS) => {}
        Ok(e) => return e,
    }
    walk.below(None, 0).err().unwrap_or(SUCCESS)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TreeSetNamedSecurityInfoW(
    name: Ptr,
    ty: u32,
    info: u32,
    owner: Ptr,
    group: Ptr,
    dacl: Ptr,
    sacl: Ptr,
    action: u32,
    progress: Ptr,
    setting: u32,
    args: Ptr,
) -> u32 {
    let parts = Parts { info, owner: wide(owner), group: wide(group), dacl: wide(dacl), sacl: wide(sacl) };
    tree(wide(name), ty, parts, action, progress, setting, args)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TreeResetNamedSecurityInfoW(
    name: Ptr,
    ty: u32,
    info: u32,
    owner: Ptr,
    group: Ptr,
    dacl: Ptr,
    sacl: Ptr,
    keep: u32,
    progress: Ptr,
    setting: u32,
    args: Ptr,
) -> u32 {
    let action = if keep == 0 { RESET } else { RESET_KEEP_EXPLICIT };
    TreeSetNamedSecurityInfoW(name, ty, info, owner, group, dacl, sacl, action, progress, setting, args)
}

/// Windows has only the UTF-16 forms: these do nothing and fail (run
/// 52106714478, D1417). The error was seen of `GetInheritanceSourceA`; that it
/// is theirs too is inferred.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TreeSetNamedSecurityInfoA(
    _name: Ptr,
    _ty: u32,
    _info: u32,
    _owner: Ptr,
    _group: Ptr,
    _dacl: Ptr,
    _sacl: Ptr,
    _action: u32,
    _progress: Ptr,
    _setting: u32,
    _args: Ptr,
) -> u32 {
    CALL_NOT_IMPLEMENTED
}

/// As [`TreeSetNamedSecurityInfoA`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TreeResetNamedSecurityInfoA(
    _name: Ptr,
    _ty: u32,
    _info: u32,
    _owner: Ptr,
    _group: Ptr,
    _dacl: Ptr,
    _sacl: Ptr,
    _keep: u32,
    _progress: Ptr,
    _setting: u32,
    _args: Ptr,
) -> u32 {
    CALL_NOT_IMPLEMENTED
}
