//! UI languages (M9 Task 41, D666 item 2, D667 items 2 and 3): the four
//! settings and the queries on them, as native run r1 of `m9_uilang_probe`
//! shows them on 10.0.26100. The rules are `rtl::uilang`'s; this module
//! keeps the state and reads the registry.
//!
//! - **System** (install) language: `Control\Nls\Language\InstallLanguage`
//!   under HKLM, else en-US. It is the one installed UI language.
//! - **User** language: the first of HKCU's `Control Panel\Desktop`
//!   `PreferredUILanguages`, then `Desktop\MuiCached`
//!   `MachinePreferredUILanguages`, that is installed; else the system
//!   language. Both are read once per process, as 26100 reads them at
//!   logon.
//! - **Process** list: ntdll's own, under the PEB lock.
//! - **Thread** list: the TEB's `PreferredLanguages` (0x17D0), a block of
//!   the default process heap. A merged query also fills
//!   `UserPrefLanguages` (0x17D8, once), a new `MergedPrefLanguages`
//!   (0x17E0) and the flag at 0x17E8 (r1 `teb-query-thread-merged`). Each
//!   block has 26100's size (94, 16 and 214 bytes, r1 `teb`); inside, the
//!   layout is minwine's ([`LangBlock`]): a count, then the LANGIDs. A list
//!   is replaced by allocating the new block before freeing the old one.
//!   [`RtlCleanUpTEBLangLists`] frees them; thread exit calls it.
//! - **Setters.** `RtlSet{Thread,Process}PreferredUILanguages(2)`,
//!   `RtlRestoreThreadPreferredUILanguages` and `RtlGetThreadLangIdByIndex`
//!   have no public declaration; native run r2's `rtlset` family fixed
//!   their ABI through the documented getters (D668 item 4). kernelbase's
//!   `Set*` and `Restore*` functions call them.

use core::mem::size_of;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::field;
use nt_types::abi::{BuffPtr, KeyBasicInformation, KeyValuePartialInformation, ObjectAttributes, Teb, UnicodeString};
use nt_types::registry::{key_class, value_class};
use rtl::uilang::{self, Form, Ids};

use crate::heap::HeapBlock;
use crate::process::{RtlAcquirePebLock, RtlReleasePebLock};
use crate::ptr::{self, GuestPtr, GuestSlice, addr_of, read_u16, read_u32, write_ptr, write_u16, write_u32};
use crate::stubs;
use nt_types::Ptr;

const SUCCESS: u32 = 0;
const UNSUCCESSFUL: u32 = 0xC000_0001;
const ACCESS_VIOLATION: u32 = 0xC000_0005;
const INVALID_PARAMETER: u32 = 0xC000_000D;
const NO_MEMORY: u32 = 0xC000_0017;
const ACCESS_DENIED: u32 = 0xC000_0022;
const BUFFER_TOO_SMALL: u32 = 0xC000_0023;
const OBJECT_NAME_NOT_FOUND: u32 = 0xC000_0034;

/// `MUI_*` flags (`winnls.h`).
const MUI_RESET_FILTERS: u32 = 0x1;
const MUI_LANGUAGE_ID: u32 = uilang::MUI_LANGUAGE_ID;
const MUI_LANGUAGE_NAME: u32 = uilang::MUI_LANGUAGE_NAME;
const MUI_MERGE: u32 = 0x30;
const MUI_THREAD_LANGUAGES: u32 = 0x40;
const MUI_MACHINE_LANGUAGE_SETTINGS: u32 = 0x400;

/// A list block: the count, then up to `N` LANGIDs, the rest zero. The
/// layout is minwine's (phnt has none); the sizes are 26100's heap blocks
/// (r1 `teb`: `size=94`, `16`, `214`), which a program can see in a heap
/// walk (D688 rule 3). The TEB reaches them, so they are read and written
/// through `GuestPtr` only.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct LangBlock<const N: usize> {
    count: u16,
    ids: [u16; N],
}

/// The LANGIDs each block holds: `PreferredLanguages` (and a snapshot),
/// `UserPrefLanguages`, `MergedPrefLanguages`.
const THREAD_IDS: usize = 46;
const USER_IDS: usize = 7;
const MERGED_IDS: usize = 106;

type ThreadBlock = LangBlock<THREAD_IDS>;
nt_types::assert_layout!(ThreadBlock, size = 94, no_padding, { count: 0, ids: 2 });
nt_types::assert_layout!(LangBlock<USER_IDS>, size = 16, no_padding, { count: 0, ids: 2 });
nt_types::assert_layout!(LangBlock<MERGED_IDS>, size = 214, no_padding, { count: 0, ids: 2 });

/// What `RtlGetUILanguageInfo` answers for an installed language (r1
/// `nt-RtlGetUILanguageInfo-en-US`: 0x171).
const INSTALLED_ATTRIBUTES: u32 = 0x171;

// ------------------------------------------------------------ list blocks

/// The calling thread's TEB.
fn teb() -> GuestPtr<Teb> {
    ptr::this_teb()
}

// A thread block holds a whole list.
const _: () = assert!(uilang::MAX_LIST <= THREAD_IDS);

/// The LANGIDs of the thread block at `p` (0: none): the count, then that
/// many, at most `MAX_LIST`.
fn read_block(p: u64) -> Ids {
    let mut out = Ids::new();
    if p != 0 {
        let b = GuestPtr::<ThreadBlock>::new(p);
        let n = usize::from(field!(b, ThreadBlock.count).read()).min(uilang::MAX_LIST);
        for id in GuestSlice::from(field!(b, ThreadBlock.ids)).iter().take(n) {
            out.push(id);
        }
    }
    out
}

/// A new block holding `ids` (at most `N`); `None` when out of memory.
fn new_block<const N: usize>(ids: &[u16]) -> Option<HeapBlock> {
    let b = HeapBlock::new_zeroed(size_of::<LangBlock<N>>() as u64)?;
    let n = ids.len().min(N);
    let mut block = LangBlock { count: n as u16, ids: [0; N] };
    block.ids[..n].copy_from_slice(&ids[..n]);
    // A fresh block, not yet in the TEB: written whole.
    GuestPtr::<LangBlock<N>>::new(b.addr()).write(block);
    Some(b)
}

/// Free a list block a TEB slot or a snapshot held.
fn free_block(p: u64) {
    drop(HeapBlock::from_raw(p));
}

/// Put a new block of `N` LANGIDs holding `ids` (none when empty) in TEB
/// slot `slot`, then free the old one unless `keep_old`; the old block.
fn replace<const N: usize>(slot: GuestPtr<nt_types::Ptr>, ids: &[u16], keep_old: bool) -> Result<u64, u32> {
    let new = if ids.is_empty() { None } else { Some(new_block::<N>(ids).ok_or(NO_MEMORY)?) };
    let old = slot.read();
    // The thread's (its TEB's) until replaced or cleaned up.
    slot.write(nt_types::narrow(new.map_or(0, HeapBlock::into_raw)));
    if !keep_old {
        free_block(nt_types::wide(old));
    }
    Ok(nt_types::wide(old))
}

fn thread_list() -> Ids {
    read_block(nt_types::wide(field!(teb(), Teb.preferred_languages).read()))
}

// ------------------------------------------------------------ the registry

/// An NT path as UTF-16 units.
struct Path {
    units: [u16; 160],
    len: usize,
}

impl Path {
    fn new() -> Self {
        Self { units: [0; 160], len: 0 }
    }

    fn push_str(&mut self, s: &str) {
        for u in s.encode_utf16() {
            self.push(u);
        }
    }

    fn push(&mut self, u: u16) {
        if self.len < self.units.len() {
            self.units[self.len] = u;
            self.len += 1;
        }
    }
}

/// A `UNICODE_STRING` over the first `len` of `units`.
fn unicode(units: &[u16], len: usize) -> UnicodeString {
    UnicodeString::counted(BuffPtr::of(&units[..len]), len)
}

const KEY_READ: u32 = 0x2_0019;
const OBJ_CASE_INSENSITIVE: u32 = 0x40;

/// Open the key at NT path `p`.
fn open(p: &mut Path) -> Option<u64> {
    let mut name = unicode(&p.units, p.len);
    let mut oa = ObjectAttributes::new(addr_of(&mut name), OBJ_CASE_INSENSITIVE);
    let mut h = 0u64;
    let s = stubs::NtOpenKey(nt_types::narrow(addr_of(&mut h)), KEY_READ, nt_types::narrow(addr_of(&mut oa)));
    (s == SUCCESS).then_some(h)
}

/// The first string of value `name` of the key at `p` (REG_SZ or
/// REG_MULTI_SZ), as a language of the table in `form`.
fn first_language(p: &mut Path, name: &str, form: Form) -> Option<u16> {
    let h = open(p)?;
    let mut n = [0u16; 64];
    let mut k = 0;
    for u in name.encode_utf16() {
        n[k] = u;
        k += 1;
    }
    let mut us = unicode(&n, k);
    let mut answer = ValueAnswer { info: KeyValuePartialInformation::default(), data: [0; 122] };
    let mut got = 0u32;
    let s = stubs::NtQueryValueKey(
        nt_types::narrow(h),
        nt_types::narrow(addr_of(&mut us)),
        value_class::PARTIAL,
        nt_types::narrow(addr_of(&mut answer)),
        size_of::<ValueAnswer>() as u32,
        nt_types::narrow(addr_of(&mut got)),
    );
    stubs::NtClose(nt_types::narrow(h));
    // REG_SZ or REG_MULTI_SZ.
    if s != SUCCESS || !(answer.info.type_ == 1 || answer.info.type_ == 7) {
        return None;
    }
    let units = (answer.info.data_length as usize / 2).min(answer.data.len());
    let first = answer.data[..units].split(|&u| u == 0).next()?;
    uilang::parse_one(first, form)
}

/// What `first_language` asks `NtQueryValueKey` for: the partial
/// information and its data, 256 bytes on this stack.
#[repr(C)]
struct ValueAnswer {
    info: KeyValuePartialInformation,
    data: [u16; 122],
}
const _: () = assert!(size_of::<ValueAnswer>() == 256);

/// What `user_root` asks `NtEnumerateKey` for: the basic information and
/// the name, 320 bytes on this stack.
#[repr(C)]
struct KeyAnswer {
    info: KeyBasicInformation,
    name: [u16; 152],
}
const _: () = assert!(size_of::<KeyAnswer>() == 320);

/// `\REGISTRY\USER\<SID>`, the user's hive: the key of `\REGISTRY\USER`
/// that is a user's (`S-1-5-21-…`), not its `_Classes` hive (kernelbase's
/// HKCU rule).
fn user_root() -> Option<Path> {
    let mut users = Path::new();
    users.push_str(r"\REGISTRY\USER");
    let h = open(&mut users)?;
    let mut found = None;
    for i in 0..64 {
        let mut answer = KeyAnswer { info: KeyBasicInformation::default(), name: [0; 152] };
        let mut got = 0u32;
        let (class, len) = (key_class::BASIC, size_of::<KeyAnswer>() as u32);
        if stubs::NtEnumerateKey(
            nt_types::narrow(h),
            i,
            class,
            nt_types::narrow(addr_of(&mut answer)),
            len,
            nt_types::narrow(addr_of(&mut got)),
        ) != SUCCESS
        {
            break;
        }
        let n = (answer.info.name_length as usize / 2).min(140);
        let unit = |j: usize| answer.name[j];
        let prefix = "S-1-5-21-".encode_utf16().enumerate().all(|(j, c)| j < n && unit(j) == c);
        let classes = n > 8 && "_Classes".encode_utf16().enumerate().all(|(j, c)| unit(n - 8 + j) == c);
        if prefix && !classes {
            let mut p = Path::new();
            p.push_str(r"\REGISTRY\USER\");
            for j in 0..n {
                p.push(unit(j));
            }
            found = Some(p);
            break;
        }
    }
    stubs::NtClose(nt_types::narrow(h));
    found
}

/// The units of [`user_root`]'s path, and how many there are.
pub(crate) fn user_key() -> Option<([u16; 160], usize)> {
    user_root().map(|p| (p.units, p.len))
}

/// The install language and the user's, once read (0: not yet).
static INSTALL: AtomicU32 = AtomicU32::new(0);
static USER: AtomicU32 = AtomicU32::new(0);

const EN_US: u16 = 0x0409;

fn install_language() -> u16 {
    let v = INSTALL.load(Ordering::Acquire);
    if v != 0 {
        return v as u16;
    }
    let mut p = Path::new();
    p.push_str(r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet\Control\Nls\Language");
    let id = first_language(&mut p, "InstallLanguage", Form::Id).unwrap_or(EN_US);
    INSTALL.store(u32::from(id), Ordering::Release);
    id
}

fn installed() -> [u16; 1] {
    [install_language()]
}

fn user_language() -> u16 {
    let v = USER.load(Ordering::Acquire);
    if v != 0 {
        return v as u16;
    }
    let install = install_language();
    let mut id = install;
    if let Some(root) = user_root() {
        for (key, value) in [
            (r"\Control Panel\Desktop", "PreferredUILanguages"),
            (r"\Control Panel\Desktop\MuiCached", "MachinePreferredUILanguages"),
        ] {
            let mut p = Path::new();
            p.units[..root.len].copy_from_slice(&root.units[..root.len]);
            p.len = root.len;
            p.push_str(key);
            if let Some(l) = first_language(&mut p, value, Form::Name).filter(|&l| l == install) {
                id = l;
                break;
            }
        }
    }
    USER.store(u32::from(id), Ordering::Release);
    id
}

// ------------------------------------------------------------ the process list

/// The process list: its count, then up to `MAX_SET` LANGIDs (under the
/// PEB lock).
static PROCESS: [AtomicU32; 1 + uilang::MAX_SET] = [const { AtomicU32::new(0) }; 1 + uilang::MAX_SET];

fn process_list() -> Ids {
    RtlAcquirePebLock();
    let n = (PROCESS[0].load(Ordering::Relaxed) as usize).min(uilang::MAX_SET);
    let mut out = Ids::new();
    for slot in PROCESS.iter().skip(1).take(n) {
        out.push(slot.load(Ordering::Relaxed) as u16);
    }
    RtlReleasePebLock();
    out
}

fn set_process_list(ids: &[u16]) {
    RtlAcquirePebLock();
    let n = ids.len().min(uilang::MAX_SET);
    for (i, &id) in ids.iter().take(n).enumerate() {
        PROCESS[1 + i].store(u32::from(id), Ordering::Relaxed);
    }
    PROCESS[0].store(n as u32, Ordering::Relaxed);
    RtlReleasePebLock();
}

// ------------------------------------------------------------ output

/// Write `ids` in `form` as a multi-string to `buf` of `*len` units
/// (`buf` 0 asks for the size): `*len` becomes the size, `*num` the count
/// (when `write_num`). A buffer too small takes the whole items that fit
/// with room for the final NUL, then two NULs at its start when it holds
/// two units (r1 `query-GetThreadPreferredUILanguages-0x0-short`), and the
/// status is `STATUS_BUFFER_TOO_SMALL`.
fn out_list(ids: &[u16], form: Form, num: u64, write_num: bool, buf: u64, len: u64) -> u32 {
    let (m, need) = uilang::multi(ids, form);
    let cap = read_u32(len) as usize;
    if write_num {
        write_u32(num, ids.len() as u32);
    }
    write_u32(len, need as u32);
    if buf == 0 {
        return SUCCESS;
    }
    let out = GuestPtr::<u16>::new(buf);
    if cap < need {
        let k = uilang::fitting_prefix(&m[..need], cap);
        for (i, &u) in m.iter().take(k).enumerate() {
            out.add(i).write(u);
        }
        if cap >= 2 {
            write_u32(buf, 0);
        }
        return BUFFER_TOO_SMALL;
    }
    for (i, &u) in m.iter().take(need).enumerate() {
        out.add(i).write(u);
    }
    SUCCESS
}

/// Both forms, or a bit outside `allowed`.
fn bad_flags(flags: u32, allowed: u32) -> bool {
    flags & !allowed != 0 || flags & (MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) == MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME
}

/// The languages a resource lookup tries (M9 Task 41 slice 3, D668 item
/// 3): the thread's resolved list, not merged, and with no TEB writes.
pub(crate) fn resource_order() -> Ids {
    let user = [user_language()];
    uilang::resolve(thread_list().as_slice(), process_list().as_slice(), &user, &installed(), false)
}

/// The thread's resolved list (`merged`: with every neutral parent); a
/// merged one is also kept in the TEB (r1 `teb-query-thread-merged`).
fn resolved(merged: bool) -> Result<Ids, u32> {
    let thread = thread_list();
    let process = process_list();
    let user = [user_language()];
    let ids = uilang::resolve(thread.as_slice(), process.as_slice(), &user, &installed(), merged);
    if merged {
        let user_slot = field!(teb(), Teb.user_pref_languages);
        if user_slot.read() == 0 {
            replace::<USER_IDS>(user_slot, &user, false)?;
        }
        replace::<MERGED_IDS>(field!(teb(), Teb.merged_pref_languages), ids.as_slice(), false)?;
        field!(teb(), Teb.mui_impersonation).write(1);
    }
    Ok(ids)
}

// ------------------------------------------------------------ exports

/// `NTSTATUS NtQueryDefaultUILanguage(LANGID *DefaultUILanguageId)`: the
/// user's UI language (handled in ntdll, D667 item 2).
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryDefaultUILanguage(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    body_NtQueryDefaultUILanguage(out)
}

/// `NtQueryDefaultUILanguage` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtQueryDefaultUILanguage(out: u64) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtQueryDefaultUILanguage(out)
}

/// The body `NtQueryDefaultUILanguage` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtQueryDefaultUILanguage(out: u64) -> u32 {
    if out == 0 {
        return ACCESS_VIOLATION;
    }
    write_u16(out, user_language());
    SUCCESS
}

/// `NTSTATUS NtQueryInstallUILanguage(LANGID *InstallUILanguageId)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInstallUILanguage(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    body_NtQueryInstallUILanguage(out)
}

/// `NtQueryInstallUILanguage` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtQueryInstallUILanguage(out: u64) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtQueryInstallUILanguage(out)
}

/// The body `NtQueryInstallUILanguage` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtQueryInstallUILanguage(out: u64) -> u32 {
    if out == 0 {
        return ACCESS_VIOLATION;
    }
    write_u16(out, install_language());
    SUCCESS
}

/// `NTSTATUS NtSetDefaultUILanguage(LANGID DefaultUILanguageId)`: the
/// current value succeeds (r1); minwine changes no other, as only the
/// install language is installed (`STATUS_INVALID_PARAMETER`).
#[unsafe(no_mangle)]
pub extern "system" fn NtSetDefaultUILanguage(id: u32) -> u32 {
    body_NtSetDefaultUILanguage(id)
}

/// `NtSetDefaultUILanguage` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtSetDefaultUILanguage(id: u32) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtSetDefaultUILanguage(id)
}

/// The body `NtSetDefaultUILanguage` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtSetDefaultUILanguage(id: u32) -> u32 {
    if id as u16 == user_language() { SUCCESS } else { INVALID_PARAMETER }
}

/// `NTSTATUS NtFlushInstallUILanguage(LANGID InstallUILanguage, ULONG
/// SetComittedFlag)`: an administrator's; minwine has none
/// (`STATUS_ACCESS_DENIED`, as r1's standard user got).
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushInstallUILanguage(_id: u32, _committed: u32) -> u32 {
    body_NtFlushInstallUILanguage(_id, _committed)
}

/// `NtFlushInstallUILanguage` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtFlushInstallUILanguage(_id: u32, _committed: u32) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtFlushInstallUILanguage(_id, _committed)
}

/// The body `NtFlushInstallUILanguage` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtFlushInstallUILanguage(_id: u32, _committed: u32) -> u32 {
    ACCESS_DENIED
}

/// `NTSTATUS NtIsUILanguageComitted(VOID)`: success (r1).
#[unsafe(no_mangle)]
pub extern "system" fn NtIsUILanguageComitted() -> u32 {
    body_NtIsUILanguageComitted()
}

/// `NtIsUILanguageComitted` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtIsUILanguageComitted() -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtIsUILanguageComitted()
}

/// The body `NtIsUILanguageComitted` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtIsUILanguageComitted() -> u32 {
    SUCCESS
}

/// `NTSTATUS RtlGetThreadPreferredUILanguages(ULONG Flags, PULONG
/// NumberOfLanguages, PZZWSTR Languages, PULONG ReturnLength)` (phnt).
/// `MUI_THREAD_LANGUAGES` gives the thread's own list; otherwise the
/// resolved list, merged with `MUI_MERGE_*`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetThreadPreferredUILanguages(flags: u32, num: Ptr, buf: Ptr, len: Ptr) -> u32 {
    let num = nt_types::wide(num);
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    let allowed = MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME | MUI_MERGE | MUI_THREAD_LANGUAGES;
    if bad_flags(flags, allowed) || flags & MUI_THREAD_LANGUAGES != 0 && flags & MUI_MERGE != 0 || num == 0 || len == 0
    {
        return INVALID_PARAMETER;
    }
    let ids = if flags & MUI_THREAD_LANGUAGES != 0 {
        thread_list()
    } else {
        match resolved(flags & MUI_MERGE != 0) {
            Ok(ids) => ids,
            Err(s) => return s,
        }
    };
    out_list(ids.as_slice(), uilang::form(flags), num, true, buf, len)
}

/// `NTSTATUS RtlGetProcessPreferredUILanguages(ULONG Flags, PULONG
/// NumberOfLanguages, PZZWSTR Languages, PULONG ReturnLength)`: an empty
/// list leaves the count alone (r1 `n=3435973836`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetProcessPreferredUILanguages(flags: u32, num: Ptr, buf: Ptr, len: Ptr) -> u32 {
    let num = nt_types::wide(num);
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    if bad_flags(flags, MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) || num == 0 || len == 0 {
        return INVALID_PARAMETER;
    }
    let ids = process_list();
    out_list(ids.as_slice(), uilang::form(flags), num, !ids.is_empty(), buf, len)
}

/// `NTSTATUS RtlGetSystemPreferredUILanguages(ULONG Flags, PCWSTR
/// LocaleName, PULONG NumberOfLanguages, PZZWSTR Languages, PULONG
/// ReturnLength)`: the install language. `LocaleName` is not read.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSystemPreferredUILanguages(flags: u32, _locale: Ptr, num: Ptr, buf: Ptr, len: Ptr) -> u32 {
    let _locale = nt_types::wide(_locale);
    let num = nt_types::wide(num);
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    if bad_flags(flags, MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME | MUI_MACHINE_LANGUAGE_SETTINGS) || num == 0 || len == 0 {
        return INVALID_PARAMETER;
    }
    out_list(&[install_language()], uilang::form(flags), num, true, buf, len)
}

/// `NTSTATUS RtlGetUserPreferredUILanguages(ULONG Flags, PCWSTR
/// LocaleName, PULONG NumberOfLanguages, PZZWSTR Languages, PULONG
/// ReturnLength)`: the user's language.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetUserPreferredUILanguages(flags: u32, _locale: Ptr, num: Ptr, buf: Ptr, len: Ptr) -> u32 {
    let _locale = nt_types::wide(_locale);
    let num = nt_types::wide(num);
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    if bad_flags(flags, MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) || num == 0 || len == 0 {
        return INVALID_PARAMETER;
    }
    out_list(&[user_language()], uilang::form(flags), num, true, buf, len)
}

/// `NTSTATUS RtlGetUILanguageInfo(ULONG Flags, PCZZWSTR Languages, PZZWSTR
/// FallbackLanguages, PULONG NumberOfFallbackLanguages, PULONG Attributes)`
/// (phnt; the count is the fallback buffer's size in units, in and out).
/// The attributes start at 0 and the (empty) fallback list is written
/// before the languages are checked (r1 `de-DE`, `invalid`: `n=2
/// attrs=0x0`); a language not in the table is `STATUS_INVALID_PARAMETER`,
/// one not installed `STATUS_OBJECT_NAME_NOT_FOUND`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetUILanguageInfo(flags: u32, langs: Ptr, fallback: Ptr, num: Ptr, attrs: Ptr) -> u32 {
    let langs = nt_types::wide(langs);
    let fallback = nt_types::wide(fallback);
    let num = nt_types::wide(num);
    let attrs = nt_types::wide(attrs);
    if bad_flags(flags, MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) || langs == 0 || read_u16(langs) == 0 || num == 0 {
        return INVALID_PARAMETER;
    }
    if attrs != 0 {
        write_u32(attrs, 0);
    }
    let cap = read_u32(num);
    write_u32(num, 2);
    if fallback != 0 {
        if cap < 2 {
            return BUFFER_TOO_SMALL;
        }
        write_u32(fallback, 0);
    }
    let form = uilang::form(flags);
    let mut at = GuestPtr::<u16>::new(langs);
    let mut status = SUCCESS;
    loop {
        let s = ptr::wide_str(at);
        let n = s.len();
        if n == 0 {
            break;
        }
        let mut item = [0u16; 86];
        if n > item.len() {
            return INVALID_PARAMETER;
        }
        s.read_into(&mut item[..n]);
        match uilang::parse_one(&item[..n], form) {
            None => return INVALID_PARAMETER,
            Some(id) if !installed().contains(&id) => status = OBJECT_NAME_NOT_FOUND,
            Some(_) => {}
        }
        at = at.add(n + 1);
    }
    if status == SUCCESS && attrs != 0 {
        write_u32(attrs, INSTALLED_ATTRIBUTES);
    }
    status
}

/// `VOID RtlCleanUpTEBLangLists(VOID)`: free the thread's lists and clear
/// their fields (r1 `teb-cleanup`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCleanUpTEBLangLists() {
    let t = teb();
    for slot in
        [field!(t, Teb.preferred_languages), field!(t, Teb.user_pref_languages), field!(t, Teb.merged_pref_languages)]
    {
        let p = slot.read();
        if p != 0 {
            slot.write(0);
            free_block(nt_types::wide(p));
        }
    }
    field!(t, Teb.mui_impersonation).write(0);
}

// ------------------------------------------------------------ the set routines

/// The languages of the multi-string at `list` (at most what one holds).
fn read_list(list: u64, form: Form) -> Result<Ids, u32> {
    let src = GuestPtr::<u16>::new(list);
    let mut units = [0u16; 512];
    let mut n = 0;
    while n + 1 < units.len() {
        let u = src.add(n).read();
        units[n] = u;
        n += 1;
        if u == 0 && (n == 1 || units[n - 2] == 0) {
            break;
        }
    }
    uilang::parse_list(&units[..n], form).map_err(|_| UNSUCCESSFUL)
}

/// The thread setter: `flags`, the multi-string `list`, the count out, and
/// (`snapshot` not 0) where the previous list goes for
/// `RtlRestoreThreadPreferredUILanguages`. NULL or an empty list clears;
/// `MUI_RESET_FILTERS` without a list changes nothing; both forms, the
/// filter flags and undefined bits are `STATUS_INVALID_PARAMETER`; a
/// language not in the table `STATUS_UNSUCCESSFUL` (r1 `set-*`, r2
/// `rtlset-guess-setthread*`).
fn set_thread(flags: u32, list: u64, num: u64, snapshot: u64) -> u32 {
    if bad_flags(flags, MUI_RESET_FILTERS | MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) {
        return INVALID_PARAMETER;
    }
    if flags & MUI_RESET_FILTERS != 0 && list == 0 {
        return SUCCESS;
    }
    let ids = if list == 0 || read_u16(list) == 0 {
        Ids::new()
    } else {
        match read_list(list, uilang::form(flags)) {
            Ok(ids) => ids,
            Err(s) => return s,
        }
    };
    let old = match replace::<THREAD_IDS>(field!(teb(), Teb.preferred_languages), ids.as_slice(), snapshot != 0) {
        Ok(old) => old,
        Err(s) => return s,
    };
    if snapshot != 0 {
        // The previous block is the snapshot; an empty list gets an empty
        // block, so a snapshot is never NULL (r1 `set2-null`: snap=set).
        // The caller's, for `RtlRestoreThreadPreferredUILanguages`.
        let snap = if old != 0 { old } else { new_block::<THREAD_IDS>(&[]).map_or(0, HeapBlock::into_raw) };
        write_ptr(snapshot, snap);
    }
    if num != 0 && !ids.is_empty() {
        write_u32(num, ids.len() as u32);
    }
    SUCCESS
}

/// `NTSTATUS RtlSetThreadPreferredUILanguages(ULONG Flags, PCZZWSTR
/// Languages, PULONG NumLanguages)` (D668 item 4)
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetThreadPreferredUILanguages(flags: u32, list: Ptr, num: Ptr) -> u32 {
    let list = nt_types::wide(list);
    let num = nt_types::wide(num);
    set_thread(flags, list, num, 0)
}

/// `NTSTATUS RtlSetThreadPreferredUILanguages2(ULONG Flags, PCZZWSTR
/// Languages, PULONG NumLanguages, PHSAVEDUILANGUAGES Snapshot)` (D668
/// item 4)
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetThreadPreferredUILanguages2(flags: u32, list: Ptr, num: Ptr, snapshot: Ptr) -> u32 {
    let list = nt_types::wide(list);
    let num = nt_types::wide(num);
    let snapshot = nt_types::wide(snapshot);
    set_thread(flags, list, num, snapshot)
}

/// `BOOLEAN RtlRestoreThreadPreferredUILanguages(HSAVEDUILANGUAGES
/// Snapshot)`: the snapshot becomes the thread's list again; TRUE (r2
/// `rtlset-guess-restore ret=0x1`, D668 item 4). A NULL snapshot changes
/// nothing (FALSE).
#[unsafe(no_mangle)]
pub extern "system" fn RtlRestoreThreadPreferredUILanguages(snapshot: Ptr) -> u8 {
    let snapshot = nt_types::wide(snapshot);
    if snapshot == 0 {
        return 0;
    }
    let slot = field!(teb(), Teb.preferred_languages);
    let old = slot.read();
    let keep = !read_block(snapshot).is_empty();
    slot.write(if keep { nt_types::narrow(snapshot) } else { 0 });
    if !keep {
        free_block(snapshot);
    }
    if old != nt_types::narrow(snapshot) {
        free_block(nt_types::wide(old));
    }
    1
}

/// `NTSTATUS RtlSetProcessPreferredUILanguages(ULONG Flags, PCZZWSTR
/// Languages, PULONG NumLanguages)`: as the thread setter, for the process
/// list (r1 `set-proc-*`, r2 `rtlset-guess-setprocess-*`; D668 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetProcessPreferredUILanguages(flags: u32, list: Ptr, num: Ptr) -> u32 {
    let list = nt_types::wide(list);
    let num = nt_types::wide(num);
    if bad_flags(flags, MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) {
        return INVALID_PARAMETER;
    }
    let ids = if list == 0 || read_u16(list) == 0 {
        Ids::new()
    } else {
        match read_list(list, uilang::form(flags)) {
            Ok(ids) => ids,
            Err(s) => return s,
        }
    };
    set_process_list(ids.as_slice());
    if num != 0 && !ids.is_empty() {
        write_u32(num, ids.len() as u32);
    }
    SUCCESS
}

const NOT_FOUND: u32 = 0xC000_0225;

/// `NTSTATUS RtlGetThreadLangIdByIndex(ULONG Flags, ULONG Index, LANGID
/// *LangId, PULONG Count)` (D668 item 4): entry `Index` of the thread's own
/// list. A NULL `LangId` is `STATUS_INVALID_PARAMETER` with nothing
/// written; otherwise `Count` (when given) gets the list's length and
/// `LangId` the entry, or 0 and `STATUS_NOT_FOUND` past the end. Both are
/// written as 32 bits (r2 `rtlset-guess-byindex-*`: the slot's low four
/// bytes). `Flags` is not checked (r2 passed 0).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetThreadLangIdByIndex(_flags: u32, index: u32, langid: Ptr, count: Ptr) -> u32 {
    let langid = nt_types::wide(langid);
    let count = nt_types::wide(count);
    if langid == 0 {
        return INVALID_PARAMETER;
    }
    let ids = thread_list();
    if count != 0 {
        write_u32(count, ids.len() as u32);
    }
    match ids.as_slice().get(index as usize) {
        Some(&id) => {
            write_u32(langid, u32::from(id));
            SUCCESS
        }
        None => {
            write_u32(langid, 0);
            NOT_FOUND
        }
    }
}
