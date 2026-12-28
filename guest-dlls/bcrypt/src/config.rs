//! The CNG configuration exports (M9 Task 39 slice 2a, D630 to D637): 20
//! functions over the prefix registry, and `BCryptSetAuditingInterface`.
//!
//! The rules are `crates/cng`'s ([`cng::config`]); this module reads the
//! program's arguments, reaches the registry through ntdll's `Nt*Key` calls
//! ([`NtRegistry`]: every call opens the keys it needs and closes them, so
//! nothing is cached and every process of the prefix sees one
//! configuration, D631 item 1), and hands the answers out in the three
//! sizing forms ([`query`]): an allocated block is a process-heap block,
//! which `BCryptFreeBuffer` frees (D632 item 2, D635 item 5).
//!
//! Configuration writes succeed as for an elevated administrator (D637):
//! no token check here, only the registry's own statuses. Writes take a
//! named mutant shared by the prefix's processes ([`write`], D639 item 6)
//! and set this process's notification events; a watcher thread brings
//! other processes' changes (`BCryptRegisterConfigChangeNotify`, D639
//! item 4). Opening and enumerating through the configuration are
//! `crate`'s `BCryptOpenAlgorithmProvider` and `BCryptEnumProviders` over
//! [`cng::config::open`] (D639 item 5).

use crate::handle::{HModule, Handle, Owned};
use crate::imports::{self as im, HeapBlock};
use crate::ptr::{self, Entry, GuestPtr, GuestSlice};
use crate::{Opened, router};
use alloc::vec::Vec;
use cng::config::block::Block;
use cng::config::open::Outcome;
use cng::config::ops::{self, Action, Buffer, Query, deliver};
use cng::config::resolve::{self, Request};
use cng::config::{
    self, CryptContextConfig, CryptImageReg, CryptInterfaceReg, CryptProviderReg, Image, Interface,
    OBJECT_NAME_NOT_FOUND, Registration, Registry, W,
};
use cng::status::*;
use core::cell::Cell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use guest_common::atomic::Atomic;
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{
    AnsiString, BuffPtr, IoStatusBlock, KeyBasicInformation, KeyValueFullInformation, KeyValuePartialInformation,
    KuserSharedData, ObjectAttributes, Plain, UnicodeString,
};

const KEY_QUERY_VALUE: u32 = 0x1;
const KEY_SET_VALUE: u32 = 0x2;
const KEY_ENUMERATE_SUB_KEYS: u32 = 0x8;
const KEY_ALL_ACCESS: u32 = 0xF_003F;
const DELETE: u32 = 0x1_0000;
const KEY_BASIC_INFORMATION: u32 = 0;
const KEY_VALUE_PARTIAL_INFORMATION: u32 = 2;
const KEY_VALUE_FULL_INFORMATION: u32 = 1;
const KEY_NOTIFY: u32 = 0x10;
const OBJECT_PATH_NOT_FOUND: u32 = 0xC000_003A;
const STATUS_ABANDONED: u32 = 0x80;
const EVENT_ALL_ACCESS: u32 = 0x1F_0003;
const MUTANT_ALL_ACCESS: u32 = 0x1F_0001;
const SEMAPHORE_ALL_ACCESS: u32 = 0x1F_0003;
const THREAD_ALL_ACCESS: u32 = 0x1F_FFFF;
const SYNCHRONIZATION_EVENT: u32 = 1;
const OBJ_OPENIF: u32 = 0x80;
/// `REG_NOTIFY_CHANGE_NAME | ATTRIBUTES | LAST_SET | SECURITY`.
const NOTIFY_ANY: u32 = 0xF;
const WAIT_ANY: u32 = 1;
const CURRENT_PROCESS: u64 = u64::MAX;
const NO_MORE_ENTRIES: u32 = 0x8000_001A;
const BUFFER_OVERFLOW: u32 = 0x8000_0005;
const OBJ_CASE_INSENSITIVE: u32 = 0x40;

static ROOT: [u16; config::ROOT.len()] = crate::wide(config::ROOT);
static POLICY: [u16; config::POLICY.len()] = crate::wide(config::POLICY);
static FUNCTIONS: [u16; 9] = crate::wide("Functions");
static CONFIGURATION: [u16; 13] = crate::wide("Configuration");
static PROVIDERS: [u16; 9] = crate::wide("Providers");
static MUTANT: [u16; WRITER_LOCK.len()] = crate::wide(WRITER_LOCK);
static WRITES: [u16; WRITE_COUNT.len()] = crate::wide(WRITE_COUNT);

/// The writers' lock (D639 item 6): a named mutant in the prefix's shared
/// named-object namespace (D532), one more object than 26100 makes there.
const WRITER_LOCK: &str = r"\BaseNamedObjects\minwine-bcrypt-cng-configuration-writer";
/// The writes of every process, the count of a semaphore beside that lock,
/// which nobody waits on (D1342). It lasts as long as a process has it open.
const WRITE_COUNT: &str = r"\BaseNamedObjects\minwine-bcrypt-cng-configuration-writes";

/// `\Registry\Machine\...\Cryptography\<path joined by backslashes>`.
fn full_name(path: &[&[u16]]) -> W {
    let mut n: W = ROOT.to_vec();
    for c in path {
        n.push(u16::from(b'\\'));
        n.extend_from_slice(c);
    }
    n
}

/// `NtOpenKey` of the key at `path` (`STATUS_OBJECT_NAME_NOT_FOUND` when
/// it does not exist).
fn open(path: &[&[u16]], access: u32) -> Result<Owned, u32> {
    let name = full_name(path);
    if name.len() * 2 > usize::from(u16::MAX - 1) {
        return Err(OBJECT_NAME_NOT_FOUND);
    }
    let mut us = UnicodeString::counted(BuffPtr::of(&name), name.len());
    let mut oa = ObjectAttributes::new(ptr::addr_of(&mut us), OBJ_CASE_INSENSITIVE);
    let mut h = Handle::NULL;
    match im::NtOpenKey(GuestPtr::of(&mut h), access, GuestPtr::of(&mut oa)) {
        SUCCESS => Ok(Owned(h)),
        e => Err(e),
    }
}

/// The key that `oa` names, opened or created.
fn create_key(mut oa: ObjectAttributes) -> Result<Owned, u32> {
    let mut h = Handle::NULL;
    let (key, oa) = (GuestPtr::of(&mut h), GuestPtr::of(&mut oa));
    match im::NtCreateKey(key, KEY_ALL_ACCESS, oa, 0, GuestPtr::null(), 0, GuestPtr::null()) {
        SUCCESS => Ok(Owned(h)),
        e => Err(e),
    }
}

/// The value `name` of the open key `key` (`None` when absent).
fn query_value(key: &Owned, name: &[u16]) -> Result<Option<(u32, Vec<u8>)>, u32> {
    let mut us = UnicodeString::counted(BuffPtr::of(name), name.len());
    let mut buf: Vec<u8> = alloc::vec![0; 512];
    loop {
        let mut got = 0u32;
        let st = im::NtQueryValueKey(
            key.0,
            GuestPtr::of(&mut us),
            KEY_VALUE_PARTIAL_INFORMATION,
            ptr::start_of_mut(&mut buf),
            buf.len() as u32,
            GuestPtr::of(&mut got),
        );
        match st {
            SUCCESS => {
                let v = KeyValuePartialInformation::read_from(&buf).expect("the buffer holds the fixed part");
                let at = KeyValuePartialInformation::SIZE;
                return Ok(Some((v.type_, buf[at..at + v.data_length as usize].to_vec())));
            }
            OBJECT_NAME_NOT_FOUND => return Ok(None),
            BUFFER_OVERFLOW | BUFFER_TOO_SMALL if got as usize > buf.len() => buf.resize(got as usize, 0),
            e => return Err(e),
        }
    }
}

/// ntdll's loader for opening through a registered provider (D639 item 5).
pub struct NtLoader<'a> {
    /// Where the router's open leaves the algorithm (D641 item 2).
    pub opened: &'a Cell<Option<Opened>>,
    /// The open's `dwFlags`.
    pub flags: u32,
}

impl cng::config::open::Loader for NtLoader<'_> {
    /// `<NtSystemRoot>\System32\<name>` by full path (D643): the system
    /// directory only, never the program's or the search path.
    fn load(&mut self, name: &[u16]) -> Result<u64, u32> {
        let kusd = GuestPtr::<KuserSharedData>::new(nt_types::layout::KUSER_SHARED_DATA);
        let root = field!(kusd, KuserSharedData.nt_system_root).cast::<u16>();
        let mut path: Vec<u16> = (0..).map(|i| root.add(i).read()).take_while(|&c| c != 0).collect();
        path.extend(r"\System32\".encode_utf16());
        path.extend_from_slice(name);
        let mut us = UnicodeString::counted(BuffPtr::of(&path), path.len());
        let mut module = HModule::NULL;
        let none = (GuestPtr::null(), GuestPtr::null());
        match im::LdrLoadDll(none.0, none.1, GuestPtr::of(&mut us), GuestPtr::of(&mut module)) {
            SUCCESS => Ok(module.wide()),
            e => Err(e),
        }
    }
    fn export(&mut self, module: u64, name: &str) -> Option<u64> {
        let mut a = AnsiString {
            length: name.len() as u16,
            maximum_length: name.len() as u16,
            buffer: BuffPtr::of(name.as_bytes()),
        };
        let mut at: Ptr = 0;
        let st = im::LdrGetProcedureAddress(HModule::from_wide(module), GuestPtr::of(&mut a), 0, GuestPtr::of(&mut at));
        (st == SUCCESS && at != 0).then_some(nt_types::wide(at))
    }
    fn unload(&mut self, module: u64) {
        im::LdrUnloadDll(HModule::from_wide(module));
    }
    fn route(&mut self, module: u64, f: u64, iface: u32, provider: &[u16], alg: &[u16]) -> Outcome {
        match router::open(self.flags, HModule::from_wide(module), Entry::new(f), iface, provider, alg) {
            Ok(w) => {
                self.opened.set(Some(Opened::Routed(w)));
                Outcome::of(SUCCESS)
            }
            Err(refused) => refused,
        }
    }
    fn chosen(&mut self, alg: &[u16]) -> Option<W> {
        router::chosen(alg)
    }
    fn choose(&mut self, alg: &[u16], provider: &[u16]) {
        router::choose(alg, provider)
    }
}

/// The registry through ntdll (D631 item 1).
pub struct NtRegistry;

impl Registry for NtRegistry {
    fn subkeys(&mut self, path: &[&[u16]]) -> Result<Vec<W>, u32> {
        let k = open(path, KEY_ENUMERATE_SUB_KEYS)?;
        let mut out = Vec::new();
        let mut buf: Vec<u8> = alloc::vec![0; 1024];
        let mut i = 0u32;
        loop {
            let mut got = 0u32;
            let st = im::NtEnumerateKey(
                k.0,
                i,
                KEY_BASIC_INFORMATION,
                ptr::start_of_mut(&mut buf),
                buf.len() as u32,
                GuestPtr::of(&mut got),
            );
            match st {
                SUCCESS => {
                    let k = KeyBasicInformation::read_from(&buf).expect("the buffer holds the fixed part");
                    let at = KeyBasicInformation::SIZE;
                    let name = buf[at..at + k.name_length as usize]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_le_bytes(*c))
                        .collect();
                    out.push(name);
                    i += 1;
                }
                NO_MORE_ENTRIES => return Ok(out),
                BUFFER_OVERFLOW | BUFFER_TOO_SMALL if got as usize > buf.len() => buf.resize(got as usize, 0),
                e => return Err(e),
            }
        }
    }

    fn get(&mut self, path: &[&[u16]], name: &[u16]) -> Result<Option<(u32, Vec<u8>)>, u32> {
        let k = open(path, KEY_QUERY_VALUE)?;
        query_value(&k, name)
    }

    fn create(&mut self, path: &[&[u16]]) -> Result<(), u32> {
        let mut us = UnicodeString::counted(BuffPtr::of(&ROOT), ROOT.len());
        let oa = ObjectAttributes::new(ptr::addr_of(&mut us), OBJ_CASE_INSENSITIVE);
        let mut parent = create_key(oa)?;
        for c in path.iter().flat_map(|c| c.split(|&u| u == u16::from(b'\\'))) {
            let mut us = UnicodeString::counted(BuffPtr::of(c), c.len());
            let oa = ObjectAttributes::new(ptr::addr_of(&mut us), OBJ_CASE_INSENSITIVE);
            parent = create_key(ObjectAttributes { root_directory: nt_types::narrow(parent.0.wide()), ..oa })?;
        }
        Ok(())
    }

    fn set(&mut self, path: &[&[u16]], name: &[u16], ty: u32, data: &[u8]) -> Result<(), u32> {
        let k = open(path, KEY_SET_VALUE)?;
        let mut us = UnicodeString::counted(BuffPtr::of(name), name.len());
        match im::NtSetValueKey(k.0, GuestPtr::of(&mut us), 0, ty, ptr::start_of(data), data.len() as u32) {
            SUCCESS => Ok(()),
            e => Err(e),
        }
    }

    fn delete_value(&mut self, path: &[&[u16]], name: &[u16]) -> Result<(), u32> {
        let k = open(path, KEY_SET_VALUE)?;
        let mut us = UnicodeString::counted(BuffPtr::of(name), name.len());
        match im::NtDeleteValueKey(k.0, GuestPtr::of(&mut us)) {
            SUCCESS => Ok(()),
            e => Err(e),
        }
    }

    fn values(&mut self, path: &[&[u16]]) -> Result<Vec<(W, u32, Vec<u8>)>, u32> {
        let k = open(path, KEY_QUERY_VALUE)?;
        let mut out = Vec::new();
        let mut buf: Vec<u8> = alloc::vec![0; 1024];
        let mut i = 0u32;
        loop {
            let mut got = 0u32;
            let st = im::NtEnumerateValueKey(
                k.0,
                i,
                KEY_VALUE_FULL_INFORMATION,
                ptr::start_of_mut(&mut buf),
                buf.len() as u32,
                GuestPtr::of(&mut got),
            );
            match st {
                SUCCESS => {
                    let v = KeyValueFullInformation::read_from(&buf).expect("the buffer holds the fixed part");
                    let (off, len) = (v.data_offset as usize, v.data_length as usize);
                    let at = KeyValueFullInformation::SIZE;
                    let name = buf[at..at + v.name_length as usize]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_le_bytes(*c))
                        .collect();
                    out.push((name, v.type_, buf[off..off + len].to_vec()));
                    i += 1;
                }
                NO_MORE_ENTRIES => return Ok(out),
                BUFFER_OVERFLOW | BUFFER_TOO_SMALL if got as usize > buf.len() => buf.resize(got as usize, 0),
                e => return Err(e),
            }
        }
    }

    /// `KEY_BASIC_INFORMATION.LastWriteTime` through `NtQueryKey` (D647
    /// item 6).
    fn written(&mut self, path: &[&[u16]]) -> Result<u64, u32> {
        let k = open(path, KEY_QUERY_VALUE)?;
        let mut buf = [0u8; 600];
        let mut got = 0u32;
        let st = im::NtQueryKey(
            k.0,
            KEY_BASIC_INFORMATION,
            ptr::start_of_mut(&mut buf),
            buf.len() as u32,
            GuestPtr::of(&mut got),
        );
        match st {
            SUCCESS | BUFFER_OVERFLOW => {
                let k = KeyBasicInformation::read_from(&buf).expect("the buffer holds the fixed part");
                Ok(k.last_write_time as u64)
            }
            e => Err(e),
        }
    }

    fn policy(&mut self) -> Result<Option<(u32, Vec<u8>)>, u32> {
        let mut us = UnicodeString::counted(BuffPtr::of(&POLICY), POLICY.len());
        let mut oa = ObjectAttributes::new(ptr::addr_of(&mut us), OBJ_CASE_INSENSITIVE);
        let mut h = Handle::NULL;
        match im::NtOpenKey(GuestPtr::of(&mut h), KEY_QUERY_VALUE, GuestPtr::of(&mut oa)) {
            SUCCESS => {}
            OBJECT_NAME_NOT_FOUND | OBJECT_PATH_NOT_FOUND => return Ok(None),
            e => return Err(e),
        }
        let k = Owned(h);
        query_value(&k, &FUNCTIONS)
    }

    fn delete_tree(&mut self, path: &[&[u16]]) -> Result<(), u32> {
        for sub in self.subkeys(path)? {
            let mut p: Vec<&[u16]> = path.to_vec();
            p.push(&sub);
            self.delete_tree(&p)?;
        }
        let k = open(path, DELETE)?;
        match im::NtDeleteKey(k.0) {
            SUCCESS => Ok(()),
            e => Err(e),
        }
    }
}

/// The handle in `slot`: the named object `name`, which `create` opens, or
/// makes (`OBJ_OPENIF`), the first time.
fn shared(
    slot: &Atomic<Handle>,
    name: &[u16],
    create: impl FnOnce(GuestPtr<Handle>, GuestPtr<ObjectAttributes>) -> u32,
) -> Result<Handle, u32> {
    let h = slot.load();
    if !h.is_null() {
        return Ok(h);
    }
    let mut us = UnicodeString::counted(BuffPtr::of(name), name.len());
    let mut oa = ObjectAttributes::new(ptr::addr_of(&mut us), OBJ_CASE_INSENSITIVE);
    oa.attributes = OBJ_OPENIF;
    let mut new = Handle::NULL;
    let st = create(GuestPtr::of(&mut new), GuestPtr::of(&mut oa));
    if st & 0xC000_0000 == 0xC000_0000 {
        return Err(st);
    }
    match slot.compare_exchange(Handle::NULL, new) {
        Ok(()) => Ok(new),
        Err(winner) => {
            im::NtClose(new);
            Ok(winner)
        }
    }
}

/// The writers' lock (D639 item 6), held until this drops: no process of the
/// prefix writes the configuration meanwhile. A writer that died leaves the
/// mutant abandoned, which counts as acquired.
struct Writer {
    mutant: Handle,
    /// The semaphore whose count is the writes of every process.
    count: Handle,
}

/// How many writes there were, wrapping (D1342).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Writes {
    /// By this process.
    own: u32,
    /// By the other processes of the prefix.
    others: u32,
}

/// The writes this process counted, changed with the lock held.
static OWN_WRITES: AtomicU32 = AtomicU32::new(0);

impl Writer {
    fn lock() -> Result<Writer, u32> {
        static MUTANT_HANDLE: Atomic<Handle> = Atomic::zero();
        static COUNT_HANDLE: Atomic<Handle> = Atomic::zero();
        let count =
            shared(&COUNT_HANDLE, &WRITES, |h, oa| im::NtCreateSemaphore(h, SEMAPHORE_ALL_ACCESS, oa, 0, i32::MAX))?;
        let mutant = shared(&MUTANT_HANDLE, &MUTANT, |h, oa| im::NtCreateMutant(h, MUTANT_ALL_ACCESS, oa, 0))?;
        match im::NtWaitForSingleObject(mutant, 0, GuestPtr::null()) {
            SUCCESS | STATUS_ABANDONED => Ok(Writer { mutant, count }),
            e => Err(e),
        }
    }

    /// Count a write of this process, before it changes anything: whoever
    /// is told of the change finds it counted.
    fn count_own(&self) {
        if im::NtReleaseSemaphore(self.count, 1, GuestPtr::null()) == SUCCESS {
            OWN_WRITES.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The writes so far. None is under way.
    fn writes(&self) -> Result<Writes, u32> {
        // SEMAPHORE_BASIC_INFORMATION: the count, then its maximum.
        let mut info = [0u32; 2];
        let size = size_of_val(&info) as u32;
        match im::NtQuerySemaphore(self.count, 0, GuestPtr::of(&mut info), size, GuestPtr::null()) {
            SUCCESS => {
                let own = OWN_WRITES.load(Ordering::Relaxed);
                Ok(Writes { own, others: info[0].wrapping_sub(own) })
            }
            e => Err(e),
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        im::NtReleaseMutant(self.mutant, GuestPtr::null());
    }
}

/// A configuration write (D639 item 6): every process of the prefix takes
/// the writers' lock around its read-modify-write, so lists stay whole
/// across processes (r1 `concurrent-result`). A write that succeeds sets this
/// process's notification events at once (D639 item 4).
fn write(f: impl FnOnce(&mut NtRegistry) -> Result<(), u32>) -> u32 {
    let writer = match Writer::lock() {
        Ok(w) => w,
        Err(e) => return e,
    };
    writer.count_own();
    let r = f(&mut NtRegistry);
    drop(writer);
    match r {
        Ok(()) => {
            signal_all();
            SUCCESS
        }
        Err(e) => e,
    }
}

// ------------------------------------------------------------ notification

/// The events `BCryptRegisterConfigChangeNotify` made, NULL for a free slot.
static EVENTS: [Atomic<Handle>; 64] = [const { Atomic::zero() }; 64];
/// The watcher thread runs.
static WATCHING: AtomicBool = AtomicBool::new(false);

/// Set every registered event.
fn signal_all() {
    for e in &EVENTS {
        let h = e.load();
        if !h.is_null() {
            im::NtSetEvent(h, GuestPtr::null());
        }
    }
}

/// `KEY_NOTIFY` on `Configuration` or `Providers` below [`ROOT`].
fn notify_key(name: &[u16]) -> Option<Owned> {
    open(&[name], KEY_NOTIFY).ok()
}

/// The watcher's quiet period: completions closer together are one change.
const QUIET_100NS: i64 = -500_000;
/// `STATUS_TIMEOUT`.
const TIMEOUT: u32 = 0x102;

/// The registry's side of the watcher: `NtNotifyChangeKey` (subtree, any
/// change) on `Configuration` and `Providers`, each with an event of its own.
struct Changes {
    keys: [Option<Owned>; 2],
    events: [Handle; 2],
    iosb: [IoStatusBlock; 2],
}

impl Changes {
    fn new() -> Changes {
        let mut events = [Handle::NULL; 2];
        for e in &mut events {
            im::NtCreateEvent(GuestPtr::of(e), EVENT_ALL_ACCESS, GuestPtr::null(), SYNCHRONIZATION_EVENT, 0);
        }
        let keys = [notify_key(&CONFIGURATION), notify_key(&PROVIDERS)];
        Changes { keys, events, iosb: [IoStatusBlock::default(); 2] }
    }

    fn arm(&mut self, i: usize) {
        if let Some(k) = &self.keys[i] {
            let io = GuestPtr::of(&mut self.iosb[i]);
            im::NtNotifyChangeKey(k.0, self.events[i], 0, 0, io, NOTIFY_ANY, 1, GuestPtr::null(), 0, 1);
        }
    }

    /// Whether there is a change within `timeout` (`None`: wait for one);
    /// the next one is then watched for.
    fn wait(&mut self, timeout: Option<i64>) -> Result<bool, u32> {
        let mut t = timeout.unwrap_or_default();
        let t = if timeout.is_some() { GuestPtr::of(&mut t) } else { GuestPtr::null() };
        match im::NtWaitForMultipleObjects(2, ptr::start_of(&self.events), WAIT_ANY, 0, t) {
            i @ (0 | 1) => {
                self.arm(i as usize);
                Ok(true)
            }
            TIMEOUT => Ok(false),
            e => Err(e),
        }
    }
}

/// The watcher's thread. `others` is the other processes' count of writes
/// when the first event was registered.
extern "system" fn watcher(others: Ptr) -> u32 {
    let own = OWN_WRITES.load(Ordering::Relaxed);
    match watch(Writes { own, others: nt_types::wide(others) as u32 }) {
        Ok(never) => match never {},
        Err(st) => st,
    }
}

/// The watcher (D639 item 4, D635 item 8): it waits until the registry is
/// quiet for 50 ms (one write is several registry changes; the events are
/// auto-reset, so a change sets them once, as 26100's `notify-create-context
/// e1-again=timeout`), then sets every registered event if another process
/// wrote, which the count of writes tells (D1342): this process's own write
/// set them already, and may be mixed with another's. `seen` is the writes
/// the events were set for. A direct registry write is not counted, and sets
/// the events unless this process wrote meanwhile (a recorded difference).
fn watch(mut seen: Writes) -> Result<core::convert::Infallible, u32> {
    let mut changes = Changes::new();
    changes.arm(0);
    changes.arm(1);
    // The first round looks at the count alone: a write may have come before
    // the registry was watched.
    let mut changed = false;
    loop {
        let now = loop {
            if changes.wait(Some(QUIET_100NS))? {
                changed = true;
                continue;
            }
            let writer = Writer::lock()?;
            // No write is under way: a change that came since the quiet is a
            // counted write's, or it would be taken for a direct one later.
            if changes.wait(Some(0))? {
                changed = true;
                continue;
            }
            break writer.writes()?;
        };
        if now.others != seen.others || (changed && now.own == seen.own) {
            signal_all();
        }
        seen = now;
        changed = changes.wait(None)?;
    }
}

/// Start the watcher once per process, before the event it is started for
/// is handed out.
fn start_watcher() -> Result<(), u32> {
    if WATCHING.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    let start = || {
        let others = Writer::lock()?.writes()?.others;
        let mut t = Handle::NULL;
        let st = im::NtCreateThreadEx(
            GuestPtr::of(&mut t),
            THREAD_ALL_ACCESS,
            GuestPtr::null(),
            Handle::from_wide(CURRENT_PROCESS),
            watcher as extern "system" fn(Ptr) -> u32 as usize as u64,
            u64::from(others),
            0,
            0,
            0,
            0,
            0,
        );
        if st != SUCCESS {
            return Err(st);
        }
        im::NtClose(t);
        Ok(())
    };
    start().inspect_err(|_| WATCHING.store(false, Ordering::Release))
}

/// `NTSTATUS BCryptRegisterConfigChangeNotify(HANDLE *phEvent)` (D639 item
/// 4, r1 `notify-register`): a new unnamed auto-reset (`SynchronizationEvent`)
/// event with `EVENT_ALL_ACCESS`, not inheritable, each registration its
/// own; NULL is `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptRegisterConfigChangeNotify(out: GuestPtr<Handle>) -> u32 {
    if out.is_null() {
        return INVALID_PARAMETER;
    }
    let mut h = Handle::NULL;
    let st = im::NtCreateEvent(GuestPtr::of(&mut h), EVENT_ALL_ACCESS, GuestPtr::null(), SYNCHRONIZATION_EVENT, 0);
    if st != SUCCESS {
        return st;
    }
    if !EVENTS.iter().any(|e| e.compare_exchange(Handle::NULL, h).is_ok()) {
        im::NtClose(h);
        return NO_MEMORY;
    }
    // Without the watcher, the event is still set for this process's changes.
    let _ = start_watcher();
    ptr::give(out, h, || {
        let _ = BCryptUnregisterConfigChangeNotify(h);
    });
    SUCCESS
}

/// `NTSTATUS BCryptUnregisterConfigChangeNotify(HANDLE hEvent)` (D639 item
/// 4, r1 `notify-unregister`): the handle out of the list and closed, the
/// close's status returned, for a handle the list never held too (a second
/// call `STATUS_INVALID_HANDLE`); NULL is `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptUnregisterConfigChangeNotify(h: Handle) -> u32 {
    if h.is_null() {
        return INVALID_PARAMETER;
    }
    for e in &EVENTS {
        let _ = e.compare_exchange(h, Handle::NULL);
    }
    im::NtClose(h)
}

/// The NUL-terminated string at `p`, `None` for NULL; a bad pointer faults
/// as Windows' string read does (r1 `hazard-pointers create-name=exc:`).
pub(crate) fn string(p: GuestPtr<u16>) -> Option<W> {
    (!p.is_null()).then(|| {
        let text = ptr::wide_str(p);
        ptr::keeping(alloc::vec![0; text.len()], |copy| text.read_into(copy)).0
    })
}

/// [`string`] of each argument, in their order.
pub(crate) fn strings<const N: usize>(from: [GuestPtr<u16>; N]) -> [Option<W>; N] {
    ptr::gather(from, string)
}

/// A `CRYPT_CONTEXT_CONFIG` or `CRYPT_CONTEXT_FUNCTION_CONFIG`.
fn cfg(p: GuestPtr<CryptContextConfig>) -> Option<(u32, u32)> {
    (!p.is_null()).then(|| (field!(p, CryptContextConfig.flags).read(), field!(p, CryptContextConfig.reserved).read()))
}

/// The strings of an array of `n` string pointers, the NULL ones left out.
fn string_array(array: GuestPtr<GuestPtr<u16>>, n: u32) -> Vec<W> {
    ptr::collect(0..n as usize, |i| string(array.add(i).read()))
}

/// A `CRYPT_IMAGE_REG`.
fn image(p: GuestPtr<CryptImageReg>) -> Option<Image> {
    if p.is_null() {
        return None;
    }
    let n = field!(p, CryptImageReg.c_interfaces).read();
    let array = ptr::read_pointer::<GuestPtr<CryptInterfaceReg>>(field!(p, CryptImageReg.rgp_interfaces));
    let interfaces = ptr::collect(0..n as usize, |i| {
        let f = array.add(i).read();
        (!f.is_null()).then(|| interface(f))
    });
    let (interfaces, image) = ptr::keeping(interfaces, |_| string(ptr::read_pointer(field!(p, CryptImageReg.image))));
    Some(Image { image: image.unwrap_or_default(), interfaces })
}

/// A `CRYPT_INTERFACE_REG`.
fn interface(f: GuestPtr<CryptInterfaceReg>) -> Interface {
    let count = field!(f, CryptInterfaceReg.c_functions).read();
    let functions = string_array(ptr::read_pointer(field!(f, CryptInterfaceReg.rgpsz_functions)), count);
    let (functions, (id, flags)) = ptr::keeping(functions, |_| {
        (field!(f, CryptInterfaceReg.interface).read(), field!(f, CryptInterfaceReg.flags).read())
    });
    Interface { id, flags, functions }
}

/// A `CRYPT_PROVIDER_REG`.
fn registration(p: GuestPtr<CryptProviderReg>) -> Option<Registration> {
    if p.is_null() {
        return None;
    }
    let n = field!(p, CryptProviderReg.c_aliases).read();
    let aliases = string_array(ptr::read_pointer(field!(p, CryptProviderReg.rgpsz_aliases)), n);
    let (aliases, [um, km]) = ptr::keeping(aliases, |_| {
        ptr::gather([field!(p, CryptProviderReg.um), field!(p, CryptProviderReg.km)], |at| image(ptr::read_pointer(at)))
    });
    Some(Registration { aliases, um, km })
}

/// One query (D635 item 5): `pcbBuffer` NULL is `STATUS_INVALID_PARAMETER`;
/// `ppBuffer` NULL a size query; `*ppBuffer` NULL a process-heap block of
/// at least 384 bytes; otherwise the program's buffer of `*pcbBuffer`
/// bytes ([`deliver`]). `answer` owns the texts that the caller copied.
fn query<T>(
    q: Query,
    pcb: GuestPtr<u32>,
    pp: GuestPtr<GuestPtr<T>>,
    answer: impl FnOnce(&mut NtRegistry) -> Result<Block, u32>,
) -> u32 {
    // The answer: a `T`, then what it points at, laid out by the block.
    let pp = pp.cast::<GuestPtr<u8>>();
    if pcb.is_null() {
        return INVALID_PARAMETER;
    }
    let (answer, (buf, dst)) = ptr::keeping(answer, |_| {
        if pp.is_null() {
            return (Buffer::Size, GuestPtr::null());
        }
        let dst = pp.read();
        (if dst.is_null() { Buffer::Allocate } else { Buffer::Caller(pcb.read()) }, dst)
    });
    let a = answer(&mut NtRegistry);
    let d = deliver(q, &a, buf);
    match (d.action, a) {
        (Action::Allocate(n), Ok(b)) => {
            let Some(p) = HeapBlock::new_zeroed(u64::from(n)) else { return NO_MEMORY };
            let at = p.start();
            if let Err(e) = ptr::copy_out(at, b.bytes.len(), |o| b.write(at.addr(), o)) {
                return e;
            }
            drop(b);
            let (p, ()) = ptr::keeping(p, |_| pp.write(at));
            // The program's: BCryptFreeBuffer frees it.
            p.into_raw();
        }
        (Action::Write, Ok(b)) => {
            let (_, written) = ptr::keeping(b, |b| {
                ptr::probe_write(GuestSlice::new(dst, b.bytes.len()));
                ptr::copy_out(dst, b.bytes.len(), |o| b.write(dst.addr(), o))
            });
            if let Err(e) = written {
                return e;
            }
        }
        (Action::Prefix(n), Ok(mut b)) => {
            b.bytes.truncate(n);
            ptr::write_secret(dst, b.bytes);
        }
        _ => {}
    }
    if let Some(s) = d.size {
        pcb.write(s);
    }
    d.status
}

// ------------------------------------------------------------ contexts

/// `NTSTATUS BCryptCreateContext(ULONG dwTable, LPCWSTR pszContext,
/// PCRYPT_CONTEXT_CONFIG pConfig)` ([`ops::create_context`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptCreateContext(
    table: u32,
    ctx: GuestPtr<u16>,
    config: GuestPtr<CryptContextConfig>,
) -> u32 {
    let ([name], c) = ptr::keeping(strings([ctx]), |_| cfg(config));
    write(|r| ops::create_context(r, table, name.as_deref(), c))
}

/// `NTSTATUS BCryptDeleteContext(ULONG dwTable, LPCWSTR pszContext)`
/// ([`ops::delete_context`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDeleteContext(table: u32, ctx: GuestPtr<u16>) -> u32 {
    let name = string(ctx);
    write(|r| ops::delete_context(r, table, name.as_deref()))
}

/// `NTSTATUS BCryptConfigureContext(ULONG dwTable, LPCWSTR pszContext,
/// PCRYPT_CONTEXT_CONFIG pConfig)` ([`ops::configure_context`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptConfigureContext(
    table: u32,
    ctx: GuestPtr<u16>,
    config: GuestPtr<CryptContextConfig>,
) -> u32 {
    let ([name], c) = ptr::keeping(strings([ctx]), |_| cfg(config));
    write(|r| ops::configure_context(r, table, name.as_deref(), c))
}

/// `NTSTATUS BCryptQueryContextConfiguration(ULONG dwTable, LPCWSTR
/// pszContext, ULONG *pcbBuffer, PCRYPT_CONTEXT_CONFIG *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptQueryContextConfiguration(
    table: u32,
    ctx: GuestPtr<u16>,
    pcb: GuestPtr<u32>,
    pp: GuestPtr<GuestPtr<CryptContextConfig>>,
) -> u32 {
    let name = string(ctx);
    query(Query::ContextConfig, pcb, pp, move |r| ops::context_config(r, table, name.as_deref()))
}

/// `NTSTATUS BCryptEnumContexts(ULONG dwTable, ULONG *pcbBuffer,
/// PCRYPT_CONTEXTS *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumContexts(table: u32, pcb: GuestPtr<u32>, pp: GuestPtr<GuestPtr<u8>>) -> u32 {
    query(Query::Contexts, pcb, pp, move |r| ops::enum_contexts(r, table))
}

// ------------------------------------------------------------ functions

/// `NTSTATUS BCryptAddContextFunction(ULONG dwTable, LPCWSTR pszContext,
/// ULONG dwInterface, LPCWSTR pszFunction, ULONG dwPosition)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptAddContextFunction(
    table: u32,
    ctx: GuestPtr<u16>,
    iface: u32,
    func: GuestPtr<u16>,
    pos: u32,
) -> u32 {
    let [c, f] = strings([ctx, func]);
    write(|r| ops::add_function(r, table, c.as_deref(), iface, f.as_deref(), pos))
}

/// `NTSTATUS BCryptRemoveContextFunction(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptRemoveContextFunction(
    table: u32,
    ctx: GuestPtr<u16>,
    iface: u32,
    func: GuestPtr<u16>,
) -> u32 {
    let [c, f] = strings([ctx, func]);
    write(|r| ops::remove_function(r, table, c.as_deref(), iface, f.as_deref()))
}

/// `NTSTATUS BCryptEnumContextFunctions(ULONG dwTable, LPCWSTR pszContext,
/// ULONG dwInterface, ULONG *pcbBuffer, PCRYPT_CONTEXT_FUNCTIONS
/// *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumContextFunctions(
    table: u32,
    ctx: GuestPtr<u16>,
    iface: u32,
    pcb: GuestPtr<u32>,
    pp: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    let c = string(ctx);
    query(Query::Functions, pcb, pp, move |r| ops::enum_functions(r, table, c.as_deref(), iface))
}

/// `NTSTATUS BCryptConfigureContextFunction(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction,
/// PCRYPT_CONTEXT_FUNCTION_CONFIG pConfig)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptConfigureContextFunction(
    table: u32,
    ctx: GuestPtr<u16>,
    iface: u32,
    func: GuestPtr<u16>,
    config: GuestPtr<CryptContextConfig>,
) -> u32 {
    let ([c, f], k) = ptr::keeping(strings([ctx, func]), |_| cfg(config));
    write(|r| ops::configure_function(r, table, c.as_deref(), iface, f.as_deref(), k))
}

/// `NTSTATUS BCryptQueryContextFunctionConfiguration(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, ULONG *pcbBuffer,
/// PCRYPT_CONTEXT_FUNCTION_CONFIG *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptQueryContextFunctionConfiguration(
    table: u32,
    ctx: GuestPtr<u16>,
    iface: u32,
    func: GuestPtr<u16>,
    pcb: GuestPtr<u32>,
    pp: GuestPtr<GuestPtr<CryptContextConfig>>,
) -> u32 {
    let [c, f] = strings([ctx, func]);
    query(Query::FunctionConfig, pcb, pp, move |r| ops::function_config(r, table, c.as_deref(), iface, f.as_deref()))
}

/// `NTSTATUS BCryptEnumContextFunctionProviders(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, ULONG *pcbBuffer,
/// PCRYPT_CONTEXT_FUNCTION_PROVIDERS *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumContextFunctionProviders(
    table: u32,
    ctx: GuestPtr<u16>,
    iface: u32,
    func: GuestPtr<u16>,
    pcb: GuestPtr<u32>,
    pp: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    let [c, f] = strings([ctx, func]);
    query(Query::FunctionProviders, pcb, pp, move |r| {
        ops::enum_function_providers(r, table, c.as_deref(), iface, f.as_deref())
    })
}

/// `NTSTATUS BCryptAddContextFunctionProvider(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, LPCWSTR pszProvider,
/// ULONG dwPosition)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptAddContextFunctionProvider(
    table: u32,
    ctx: GuestPtr<u16>,
    iface: u32,
    func: GuestPtr<u16>,
    prov: GuestPtr<u16>,
    pos: u32,
) -> u32 {
    let [c, f, p] = strings([ctx, func, prov]);
    write(|r| ops::add_function_provider(r, table, c.as_deref(), iface, f.as_deref(), p.as_deref(), pos))
}

/// `NTSTATUS BCryptRemoveContextFunctionProvider(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, LPCWSTR
/// pszProvider)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptRemoveContextFunctionProvider(
    table: u32,
    ctx: GuestPtr<u16>,
    iface: u32,
    func: GuestPtr<u16>,
    prov: GuestPtr<u16>,
) -> u32 {
    let [c, f, p] = strings([ctx, func, prov]);
    write(|r| ops::remove_function_provider(r, table, c.as_deref(), iface, f.as_deref(), p.as_deref()))
}

/// `NTSTATUS BCryptSetContextFunctionProperty(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, LPCWSTR pszProperty,
/// ULONG cbValue, PUCHAR pbValue)`: `cbValue` bytes of a non-NULL value.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptSetContextFunctionProperty(
    table: u32,
    ctx: GuestPtr<u16>,
    iface: u32,
    func: GuestPtr<u16>,
    prop: GuestPtr<u16>,
    cb: u32,
    value: GuestPtr<u8>,
) -> u32 {
    let ([c, f, p], v) = ptr::keeping(strings([ctx, func, prop]), |_| {
        (!value.is_null()).then(|| ptr::copy_in(ptr::buffer(value, cb))).transpose()
    });
    let v = match v {
        Ok(v) => v,
        Err(e) => return e,
    };
    write(|r| ops::set_property(r, table, c.as_deref(), iface, f.as_deref(), p.as_deref(), v.as_deref()))
}

/// `NTSTATUS BCryptQueryContextFunctionProperty(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, LPCWSTR pszProperty,
/// ULONG *pcbValue, PUCHAR *ppbValue)`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptQueryContextFunctionProperty(
    table: u32,
    ctx: GuestPtr<u16>,
    iface: u32,
    func: GuestPtr<u16>,
    prop: GuestPtr<u16>,
    pcb: GuestPtr<u32>,
    pp: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    let [c, f, p] = strings([ctx, func, prop]);
    query(Query::Property, pcb, pp, move |r| {
        ops::query_property(r, table, c.as_deref(), iface, f.as_deref(), p.as_deref())
    })
}

// ------------------------------------------------------------ providers

/// `NTSTATUS BCryptResolveProviders(LPCWSTR pszContext, ULONG dwInterface,
/// LPCWSTR pszFunction, LPCWSTR pszProvider, ULONG dwMode, ULONG dwFlags,
/// ULONG *pcbBuffer, PCRYPT_PROVIDER_REFS *ppBuffer)`
/// ([`resolve::resolve`]).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptResolveProviders(
    ctx: GuestPtr<u16>,
    iface: u32,
    func: GuestPtr<u16>,
    prov: GuestPtr<u16>,
    mode: u32,
    flags: u32,
    pcb: GuestPtr<u32>,
    pp: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    let [c, f, p] = strings([ctx, func, prov]);
    let q = Query::Resolve { arguments_ok: resolve::mode_and_flags_ok(mode, flags) };
    query(q, pcb, pp, move |r| {
        let q = Request {
            context: c.as_deref(),
            interface: iface,
            function: f.as_deref(),
            provider: p.as_deref(),
            mode,
            flags,
        };
        resolve::resolve(r, &q)
    })
}

/// `NTSTATUS BCryptEnumRegisteredProviders(ULONG *pcbBuffer,
/// PCRYPT_PROVIDERS *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumRegisteredProviders(pcb: GuestPtr<u32>, pp: GuestPtr<GuestPtr<u8>>) -> u32 {
    query(Query::Registered, pcb, pp, ops::enum_registered)
}

/// `NTSTATUS BCryptQueryProviderRegistration(LPCWSTR pszProvider, ULONG
/// dwMode, ULONG dwInterface, ULONG *pcbBuffer, PCRYPT_PROVIDER_REG
/// *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptQueryProviderRegistration(
    prov: GuestPtr<u16>,
    mode: u32,
    iface: u32,
    pcb: GuestPtr<u32>,
    pp: GuestPtr<GuestPtr<CryptProviderReg>>,
) -> u32 {
    let p = string(prov);
    query(Query::Registration, pcb, pp, move |r| ops::query_registration(r, p.as_deref(), mode, iface))
}

/// `NTSTATUS BCryptRegisterProvider(LPCWSTR pszProvider, ULONG dwFlags,
/// PCRYPT_PROVIDER_REG pReg)` ([`ops::register_provider`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptRegisterProvider(prov: GuestPtr<u16>, flags: u32, reg: GuestPtr<CryptProviderReg>) -> u32 {
    let ([p], g) = ptr::keeping(strings([prov]), |_| registration(reg));
    write(|r| ops::register_provider(r, p.as_deref(), flags, g.as_ref()))
}

/// `NTSTATUS BCryptUnregisterProvider(LPCWSTR pszProvider)`
/// ([`ops::unregister_provider`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptUnregisterProvider(prov: GuestPtr<u16>) -> u32 {
    let p = string(prov);
    write(|r| ops::unregister_provider(r, p.as_deref()))
}

/// `BCryptSetAuditingInterface` (no published prototype): 26100 answers
/// `STATUS_PRIVILEGE_NOT_HELD` to an elevated administrator, for NULL and
/// for a table, and never calls the table (r1 `audit-*`, D635 item 10);
/// minwine's processes are that administrator (D637). A caller holding the
/// privilege is unobserved.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptSetAuditingInterface(_table: GuestPtr<u8>) -> u32 {
    config::set_auditing_interface()
}
