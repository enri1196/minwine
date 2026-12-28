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
//! - **Process** list: ntdll's own ([`PROCESS`]).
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
use guest_common::handle::Handle;
use guest_common::sync::SpinLock;
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, KeyBasicInformation, KeyValuePartialInformation, ObjectAttributes, Teb, UnicodeString};
use nt_types::registry::{key_class, value_class};
use rtl::uilang::{self, Form, Ids};

use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, GuestSlice, addr_of};
use crate::stubs;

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
pub struct LangBlock<const N: usize> {
    count: u16,
    ids: [u16; N],
}

/// The LANGIDs each block holds: `PreferredLanguages` (and a snapshot),
/// `UserPrefLanguages`, `MergedPrefLanguages`.
const THREAD_IDS: usize = 46;
const USER_IDS: usize = 7;
const MERGED_IDS: usize = 106;

/// `HSAVEDUILANGUAGES` points at one too.
pub type ThreadBlock = LangBlock<THREAD_IDS>;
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

/// The LANGIDs of the thread block at `b` (NULL: none): the count, then that
/// many, at most `MAX_LIST`.
fn read_block(b: GuestPtr<ThreadBlock>) -> Ids {
    let mut out = Ids::new();
    if !b.is_null() {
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

/// A slot of the TEB that holds a list block, as a slot of its type.
fn slot_of<const N: usize>(slot: GuestPtr<nt_types::Ptr>) -> GuestPtr<GuestPtr<LangBlock<N>>> {
    slot.cast()
}

/// Put a new block of `N` LANGIDs holding `ids` (none when empty) in `slot`:
/// the old block, NULL for none, which is the caller's now.
fn replace<const N: usize>(
    slot: GuestPtr<GuestPtr<LangBlock<N>>>,
    ids: &[u16],
) -> Result<GuestPtr<LangBlock<N>>, NtStatus> {
    let new = if ids.is_empty() { None } else { Some(new_block::<N>(ids).ok_or(NtStatus::NO_MEMORY)?) };
    let old = slot.read();
    // The thread's (its TEB's) until replaced or cleaned up.
    slot.write(new.map_or(GuestPtr::null(), |b| GuestPtr::new(b.into_raw())));
    Ok(old)
}

/// Free a list block that a slot of the TEB or a snapshot held.
fn free_block<const N: usize>(block: GuestPtr<LangBlock<N>>) {
    drop(HeapBlock::from_raw(block.addr()));
}

fn thread_slot() -> GuestPtr<GuestPtr<ThreadBlock>> {
    slot_of(field!(teb(), Teb.preferred_languages))
}

fn thread_list() -> Ids {
    read_block(thread_slot().read())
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
fn open(p: &mut Path) -> Option<Handle> {
    let mut name = unicode(&p.units, p.len);
    let mut oa = ObjectAttributes::new(addr_of(&mut name), OBJ_CASE_INSENSITIVE);
    let mut h = 0u64;
    let s = stubs::NtOpenKey(nt_types::narrow(addr_of(&mut h)), KEY_READ, nt_types::narrow(addr_of(&mut oa)));
    (s == 0).then_some(Handle::from_wide(h))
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
        nt_types::narrow(h.wide()),
        nt_types::narrow(addr_of(&mut us)),
        value_class::PARTIAL,
        nt_types::narrow(addr_of(&mut answer)),
        size_of::<ValueAnswer>() as u32,
        nt_types::narrow(addr_of(&mut got)),
    );
    stubs::NtClose(nt_types::narrow(h.wide()));
    // REG_SZ or REG_MULTI_SZ.
    if s != 0 || !(answer.info.type_ == 1 || answer.info.type_ == 7) {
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
            nt_types::narrow(h.wide()),
            i,
            class,
            nt_types::narrow(addr_of(&mut answer)),
            len,
            nt_types::narrow(addr_of(&mut got)),
        ) != 0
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
    stubs::NtClose(nt_types::narrow(h.wide()));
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

/// The process list, at most `MAX_SET` LANGIDs.
static PROCESS: SpinLock<Ids> = SpinLock::new(Ids::new());

fn process_list() -> Ids {
    PROCESS.with(|ids| *ids)
}

fn set_process_list(ids: &Ids) {
    let ids = Ids::from_slice(&ids.as_slice()[..ids.len().min(uilang::MAX_SET)]);
    PROCESS.with(|list| *list = ids);
}

// ------------------------------------------------------------ output

/// Where a query puts its list: how many languages, the multi-string, and its
/// size in units, in and out.
struct ListOut {
    count: GuestPtr<u32>,
    text: GuestPtr<u16>,
    units: GuestPtr<u32>,
}

impl ListOut {
    /// Must the call refuse these arguments? The text may be missing.
    fn is_bad(&self) -> bool {
        self.count.is_null() || self.units.is_null()
    }

    /// Write `ids` in `form` as a multi-string (no buffer asks for the size),
    /// its size, and the count. A buffer too small takes the whole items that fit
    /// with room for the final NUL, then two NULs at its start when it holds
    /// two units (r1 `query-GetThreadPreferredUILanguages-0x0-short`), and the
    /// status is `STATUS_BUFFER_TOO_SMALL`.
    fn put(&self, ids: &[u16], form: Form) -> NtStatus {
        let room = self.units.read() as usize;
        self.count.write(ids.len() as u32);
        self.put_text(ids, form, room)
    }

    /// [`ListOut::put`] of a list whose count is not written.
    fn put_uncounted(&self, ids: &[u16], form: Form) -> NtStatus {
        self.put_text(ids, form, self.units.read() as usize)
    }

    fn put_text(&self, ids: &[u16], form: Form, room: usize) -> NtStatus {
        let (list, need) = uilang::multi(ids, form);
        self.units.write(need as u32);
        if self.text.is_null() {
            return NtStatus::SUCCESS;
        }
        let write = |units: &[u16]| GuestSlice::new(self.text, units.len()).copy_from(units);
        if room < need {
            write(&list[..uilang::fitting_prefix(&list[..need], room)]);
            if room >= 2 {
                self.text.cast::<u32>().write(0);
            }
            return NtStatus::BUFFER_TOO_SMALL;
        }
        write(&list[..need]);
        NtStatus::SUCCESS
    }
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
fn resolved(merged: bool) -> Result<Ids, NtStatus> {
    let thread = thread_list();
    let process = process_list();
    let user = [user_language()];
    let ids = uilang::resolve(thread.as_slice(), process.as_slice(), &user, &installed(), merged);
    if merged {
        let user_slot = slot_of::<USER_IDS>(field!(teb(), Teb.user_pref_languages));
        if user_slot.read().is_null() {
            replace(user_slot, &user)?;
        }
        free_block(replace(slot_of::<MERGED_IDS>(field!(teb(), Teb.merged_pref_languages)), ids.as_slice())?);
        field!(teb(), Teb.mui_impersonation).write(1);
    }
    Ok(ids)
}

// ------------------------------------------------------------ exports

/// `NTSTATUS NtQueryDefaultUILanguage(LANGID *DefaultUILanguageId)`: the
/// user's UI language (handled in ntdll, D667 item 2).
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryDefaultUILanguage(out: GuestPtr<u16>) -> NtStatus {
    body_NtQueryDefaultUILanguage(out)
}

/// `NtQueryDefaultUILanguage` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtQueryDefaultUILanguage(out: GuestPtr<u16>) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtQueryDefaultUILanguage(out)
}

/// The body `NtQueryDefaultUILanguage` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
fn body_NtQueryDefaultUILanguage(out: GuestPtr<u16>) -> NtStatus {
    if out.is_null() {
        return NtStatus::ACCESS_VIOLATION;
    }
    out.write(user_language());
    NtStatus::SUCCESS
}

/// `NTSTATUS NtQueryInstallUILanguage(LANGID *InstallUILanguageId)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInstallUILanguage(out: GuestPtr<u16>) -> NtStatus {
    body_NtQueryInstallUILanguage(out)
}

/// `NtQueryInstallUILanguage` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtQueryInstallUILanguage(out: GuestPtr<u16>) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtQueryInstallUILanguage(out)
}

/// The body `NtQueryInstallUILanguage` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
fn body_NtQueryInstallUILanguage(out: GuestPtr<u16>) -> NtStatus {
    if out.is_null() {
        return NtStatus::ACCESS_VIOLATION;
    }
    out.write(install_language());
    NtStatus::SUCCESS
}

/// `NTSTATUS NtSetDefaultUILanguage(LANGID DefaultUILanguageId)`: the
/// current value succeeds (r1); minwine changes no other, as only the
/// install language is installed (`STATUS_INVALID_PARAMETER`).
#[unsafe(no_mangle)]
pub extern "system" fn NtSetDefaultUILanguage(id: u32) -> NtStatus {
    body_NtSetDefaultUILanguage(id)
}

/// `NtSetDefaultUILanguage` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtSetDefaultUILanguage(id: u32) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtSetDefaultUILanguage(id)
}

/// The body `NtSetDefaultUILanguage` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
fn body_NtSetDefaultUILanguage(id: u32) -> NtStatus {
    if id as u16 == user_language() { NtStatus::SUCCESS } else { NtStatus::INVALID_PARAMETER }
}

/// `NTSTATUS NtFlushInstallUILanguage(LANGID InstallUILanguage, ULONG
/// SetComittedFlag)`: an administrator's; minwine has none
/// (`STATUS_ACCESS_DENIED`, as r1's standard user got).
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushInstallUILanguage(_id: u32, _committed: u32) -> NtStatus {
    body_NtFlushInstallUILanguage(_id, _committed)
}

/// `NtFlushInstallUILanguage` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtFlushInstallUILanguage(_id: u32, _committed: u32) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtFlushInstallUILanguage(_id, _committed)
}

/// The body `NtFlushInstallUILanguage` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
fn body_NtFlushInstallUILanguage(_id: u32, _committed: u32) -> NtStatus {
    NtStatus::ACCESS_DENIED
}

/// `NTSTATUS NtIsUILanguageComitted(VOID)`: success (r1).
#[unsafe(no_mangle)]
pub extern "system" fn NtIsUILanguageComitted() -> NtStatus {
    body_NtIsUILanguageComitted()
}

/// `NtIsUILanguageComitted` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtIsUILanguageComitted() -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtIsUILanguageComitted()
}

/// The body `NtIsUILanguageComitted` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
fn body_NtIsUILanguageComitted() -> NtStatus {
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlGetThreadPreferredUILanguages(ULONG Flags, PULONG
/// NumberOfLanguages, PZZWSTR Languages, PULONG ReturnLength)` (phnt).
/// `MUI_THREAD_LANGUAGES` gives the thread's own list; otherwise the
/// resolved list, merged with `MUI_MERGE_*`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetThreadPreferredUILanguages(
    flags: u32,
    num: GuestPtr<u32>,
    buf: GuestPtr<u16>,
    len: GuestPtr<u32>,
) -> NtStatus {
    let out = ListOut { count: num, text: buf, units: len };
    let allowed = MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME | MUI_MERGE | MUI_THREAD_LANGUAGES;
    if bad_flags(flags, allowed) || flags & MUI_THREAD_LANGUAGES != 0 && flags & MUI_MERGE != 0 || out.is_bad() {
        return NtStatus::INVALID_PARAMETER;
    }
    let ids = if flags & MUI_THREAD_LANGUAGES != 0 {
        thread_list()
    } else {
        match resolved(flags & MUI_MERGE != 0) {
            Ok(ids) => ids,
            Err(s) => return s,
        }
    };
    out.put(ids.as_slice(), uilang::form(flags))
}

/// `NTSTATUS RtlGetProcessPreferredUILanguages(ULONG Flags, PULONG
/// NumberOfLanguages, PZZWSTR Languages, PULONG ReturnLength)`: an empty
/// list leaves the count alone (r1 `n=3435973836`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetProcessPreferredUILanguages(
    flags: u32,
    num: GuestPtr<u32>,
    buf: GuestPtr<u16>,
    len: GuestPtr<u32>,
) -> NtStatus {
    let out = ListOut { count: num, text: buf, units: len };
    if bad_flags(flags, MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) || out.is_bad() {
        return NtStatus::INVALID_PARAMETER;
    }
    let ids = process_list();
    let form = uilang::form(flags);
    if ids.is_empty() { out.put_uncounted(&[], form) } else { out.put(ids.as_slice(), form) }
}

/// `NTSTATUS RtlGetSystemPreferredUILanguages(ULONG Flags, PCWSTR
/// LocaleName, PULONG NumberOfLanguages, PZZWSTR Languages, PULONG
/// ReturnLength)`: the install language. `LocaleName` is not read.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSystemPreferredUILanguages(
    flags: u32,
    _locale: GuestPtr<u16>,
    num: GuestPtr<u32>,
    buf: GuestPtr<u16>,
    len: GuestPtr<u32>,
) -> NtStatus {
    let out = ListOut { count: num, text: buf, units: len };
    if bad_flags(flags, MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME | MUI_MACHINE_LANGUAGE_SETTINGS) || out.is_bad() {
        return NtStatus::INVALID_PARAMETER;
    }
    out.put(&installed(), uilang::form(flags))
}

/// `NTSTATUS RtlGetUserPreferredUILanguages(ULONG Flags, PCWSTR
/// LocaleName, PULONG NumberOfLanguages, PZZWSTR Languages, PULONG
/// ReturnLength)`: the user's language.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetUserPreferredUILanguages(
    flags: u32,
    _locale: GuestPtr<u16>,
    num: GuestPtr<u32>,
    buf: GuestPtr<u16>,
    len: GuestPtr<u32>,
) -> NtStatus {
    let out = ListOut { count: num, text: buf, units: len };
    if bad_flags(flags, MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) || out.is_bad() {
        return NtStatus::INVALID_PARAMETER;
    }
    out.put(&[user_language()], uilang::form(flags))
}

/// `NTSTATUS RtlGetUILanguageInfo(ULONG Flags, PCZZWSTR Languages, PZZWSTR
/// FallbackLanguages, PULONG NumberOfFallbackLanguages, PULONG Attributes)`
/// (phnt; the count is the fallback buffer's size in units, in and out).
/// The attributes start at 0 and the (empty) fallback list is written
/// before the languages are checked (r1 `de-DE`, `invalid`: `n=2
/// attrs=0x0`); a language not in the table is `STATUS_INVALID_PARAMETER`,
/// one not installed `STATUS_OBJECT_NAME_NOT_FOUND`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetUILanguageInfo(
    flags: u32,
    langs: GuestPtr<u16>,
    fallback: GuestPtr<u16>,
    num: GuestPtr<u32>,
    attrs: GuestPtr<u32>,
) -> NtStatus {
    if bad_flags(flags, MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) || langs.is_null() || langs.read() == 0 || num.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    if !attrs.is_null() {
        attrs.write(0);
    }
    let room = num.read();
    num.write(2);
    if !fallback.is_null() {
        if room < 2 {
            return NtStatus::BUFFER_TOO_SMALL;
        }
        fallback.cast::<u32>().write(0);
    }
    let form = uilang::form(flags);
    let mut at = langs;
    let mut status = NtStatus::SUCCESS;
    loop {
        let s = ptr::wide_str(at);
        let n = s.len();
        if n == 0 {
            break;
        }
        let mut item = [0u16; 86];
        if n > item.len() {
            return NtStatus::INVALID_PARAMETER;
        }
        s.read_into(&mut item[..n]);
        match uilang::parse_one(&item[..n], form) {
            None => return NtStatus::INVALID_PARAMETER,
            Some(id) if !installed().contains(&id) => status = NtStatus::OBJECT_NAME_NOT_FOUND,
            Some(_) => {}
        }
        at = at.add(n + 1);
    }
    if status == NtStatus::SUCCESS && !attrs.is_null() {
        attrs.write(INSTALLED_ATTRIBUTES);
    }
    status
}

/// `VOID RtlCleanUpTEBLangLists(VOID)`: free the thread's lists and clear
/// their fields (r1 `teb-cleanup`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCleanUpTEBLangLists() {
    fn clear<const N: usize>(slot: GuestPtr<GuestPtr<LangBlock<N>>>) {
        let block = slot.read();
        slot.write(GuestPtr::null());
        free_block(block);
    }
    let t = teb();
    clear(thread_slot());
    clear(slot_of::<USER_IDS>(field!(t, Teb.user_pref_languages)));
    clear(slot_of::<MERGED_IDS>(field!(t, Teb.merged_pref_languages)));
    field!(t, Teb.mui_impersonation).write(0);
}

// ------------------------------------------------------------ the set routines

/// The languages of the multi-string at `list` (at most what one holds).
fn read_list(list: GuestPtr<u16>, form: Form) -> Result<Ids, NtStatus> {
    let mut units = [0u16; 512];
    let mut n = 0;
    while n + 1 < units.len() {
        let u = list.add(n).read();
        units[n] = u;
        n += 1;
        if u == 0 && (n == 1 || units[n - 2] == 0) {
            break;
        }
    }
    uilang::parse_list(&units[..n], form).map_err(|_| NtStatus::UNSUCCESSFUL)
}

/// The thread setter: `flags`, the multi-string `list`, the count out, and
/// (`snapshot` not 0) where the previous list goes for
/// `RtlRestoreThreadPreferredUILanguages`. NULL or an empty list clears;
/// `MUI_RESET_FILTERS` without a list changes nothing; both forms, the
/// filter flags and undefined bits are `STATUS_INVALID_PARAMETER`; a
/// language not in the table `STATUS_UNSUCCESSFUL` (r1 `set-*`, r2
/// `rtlset-guess-setthread*`).
fn set_thread(
    flags: u32,
    list: GuestPtr<u16>,
    num: GuestPtr<u32>,
    snapshot: GuestPtr<GuestPtr<ThreadBlock>>,
) -> Result<(), NtStatus> {
    if bad_flags(flags, MUI_RESET_FILTERS | MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if flags & MUI_RESET_FILTERS != 0 && list.is_null() {
        return Ok(());
    }
    let ids = given_list(flags, list)?;
    let old = replace(thread_slot(), ids.as_slice())?;
    if snapshot.is_null() {
        free_block(old);
    } else {
        // The previous block is the snapshot; an empty list gets an empty
        // block, so a snapshot is never NULL (r1 `set2-null`: snap=set).
        // The caller's, for `RtlRestoreThreadPreferredUILanguages`.
        let empty = || new_block::<THREAD_IDS>(&[]).map_or(GuestPtr::null(), |b| GuestPtr::new(b.into_raw()));
        let saved = if old.is_null() { empty() } else { old };
        ptr::give(snapshot, saved, move || free_block(saved));
    }
    tell_count(num, &ids);
    Ok(())
}

/// The languages a setter is given: none for NULL or an empty list.
fn given_list(flags: u32, list: GuestPtr<u16>) -> Result<Ids, NtStatus> {
    if list.is_null() || list.read() == 0 { Ok(Ids::new()) } else { read_list(list, uilang::form(flags)) }
}

/// A setter's count, which is not written for an empty list.
fn tell_count(num: GuestPtr<u32>, ids: &Ids) {
    if !num.is_null() && !ids.is_empty() {
        num.write(ids.len() as u32);
    }
}

fn status(r: Result<(), NtStatus>) -> NtStatus {
    r.err().unwrap_or(NtStatus::SUCCESS)
}

/// `NTSTATUS RtlSetThreadPreferredUILanguages(ULONG Flags, PCZZWSTR
/// Languages, PULONG NumLanguages)` (D668 item 4)
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetThreadPreferredUILanguages(
    flags: u32,
    list: GuestPtr<u16>,
    num: GuestPtr<u32>,
) -> NtStatus {
    status(set_thread(flags, list, num, GuestPtr::null()))
}

/// `NTSTATUS RtlSetThreadPreferredUILanguages2(ULONG Flags, PCZZWSTR
/// Languages, PULONG NumLanguages, PHSAVEDUILANGUAGES Snapshot)` (D668
/// item 4)
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetThreadPreferredUILanguages2(
    flags: u32,
    list: GuestPtr<u16>,
    num: GuestPtr<u32>,
    snapshot: GuestPtr<GuestPtr<ThreadBlock>>,
) -> NtStatus {
    status(set_thread(flags, list, num, snapshot))
}

/// `BOOLEAN RtlRestoreThreadPreferredUILanguages(HSAVEDUILANGUAGES
/// Snapshot)`: the snapshot becomes the thread's list again; TRUE (r2
/// `rtlset-guess-restore ret=0x1`, D668 item 4). A NULL snapshot changes
/// nothing (FALSE).
#[unsafe(no_mangle)]
pub extern "system" fn RtlRestoreThreadPreferredUILanguages(snapshot: GuestPtr<ThreadBlock>) -> u8 {
    if snapshot.is_null() {
        return 0;
    }
    let slot = thread_slot();
    let old = slot.read();
    let keep = !read_block(snapshot).is_empty();
    slot.write(if keep { snapshot } else { GuestPtr::null() });
    if !keep {
        free_block(snapshot);
    }
    if old != snapshot {
        free_block(old);
    }
    1
}

/// `NTSTATUS RtlSetProcessPreferredUILanguages(ULONG Flags, PCZZWSTR
/// Languages, PULONG NumLanguages)`: as the thread setter, for the process
/// list (r1 `set-proc-*`, r2 `rtlset-guess-setprocess-*`; D668 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetProcessPreferredUILanguages(
    flags: u32,
    list: GuestPtr<u16>,
    num: GuestPtr<u32>,
) -> NtStatus {
    if bad_flags(flags, MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) {
        return NtStatus::INVALID_PARAMETER;
    }
    let ids = match given_list(flags, list) {
        Ok(ids) => ids,
        Err(s) => return s,
    };
    set_process_list(&ids);
    tell_count(num, &ids);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlGetThreadLangIdByIndex(ULONG Flags, ULONG Index, LANGID
/// *LangId, PULONG Count)` (D668 item 4): entry `Index` of the thread's own
/// list. A NULL `LangId` is `STATUS_INVALID_PARAMETER` with nothing
/// written; otherwise `Count` (when given) gets the list's length and
/// `LangId` the entry, or 0 and `STATUS_NOT_FOUND` past the end. Both are
/// written as 32 bits (r2 `rtlset-guess-byindex-*`: the slot's low four
/// bytes). `Flags` is not checked (r2 passed 0).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetThreadLangIdByIndex(
    _flags: u32,
    index: u32,
    langid: GuestPtr<u32>,
    count: GuestPtr<u32>,
) -> NtStatus {
    if langid.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let ids = thread_list();
    if !count.is_null() {
        count.write(ids.len() as u32);
    }
    let found = ids.as_slice().get(index as usize);
    langid.write(found.copied().unwrap_or_default().into());
    if found.is_some() { NtStatus::SUCCESS } else { NtStatus::NOT_FOUND }
}
