//! Apartments and initialization (D318, runs r1 to r5).
//!
//! The table: index 0 is the MTA, 1 the neutral apartment, the others
//! STAs. Each apartment has a kind, an owning thread (an STA), a user count
//! (the MTA: its threads and usage cookies), a call queue with its event
//! (an STA, D320), a generation that makes its OXIDs unique, and a context
//! object for `CoGetContextToken`.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use com::guid::{IID_ICANCELMETHODCALLS, IID_IUNKNOWN};
use com::hr;

use crate::base::{self, lock, read_guid, ts};
use crate::f;
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{GuestPtr, read_u64, write_ptr, write_u32, write_u64};
use nt_types::Ptr;

pub const MAX: usize = 64;
pub const MTA: usize = 0;
pub const NA: usize = 1;

pub const FREE: u32 = 0;
pub const KIND_STA: u32 = 1;
pub const KIND_MTA: u32 = 2;
pub const KIND_NA: u32 = 3;

pub static KIND: [AtomicU32; MAX] = [const { AtomicU32::new(0) }; MAX];
pub static TID: [AtomicU32; MAX] = [const { AtomicU32::new(0) }; MAX];
pub static USERS: [AtomicU32; MAX] = [const { AtomicU32::new(0) }; MAX];
pub static GEN: [AtomicU32; MAX] = [const { AtomicU32::new(0) }; MAX];
/// The STA's call-queue event (auto-reset).
pub static EVENT: [AtomicU64; MAX] = [const { AtomicU64::new(0) }; MAX];
/// The STA's call queue: first and last record.
pub static QHEAD: [AtomicU64; MAX] = [const { AtomicU64::new(0) }; MAX];
pub static QTAIL: [AtomicU64; MAX] = [const { AtomicU64::new(0) }; MAX];
/// The apartment's context object (`CoGetContextToken`).
pub static CONTEXT: [AtomicU64; MAX] = [const { AtomicU64::new(0) }; MAX];
/// The main STA's index + 1.
pub static MAIN: AtomicU32 = AtomicU32::new(0);
/// The MTA's members that are minwine's own DLL worker threads (D561),
/// counted under the lock with `USERS[MTA]`.
static INTERNAL_MTA: AtomicU32 = AtomicU32::new(0);

static CONTEXT_VT: AtomicU64 = AtomicU64::new(0);
static PROCESS_ID: AtomicU32 = AtomicU32::new(0);
static SERVER_REFS: AtomicU32 = AtomicU32::new(0);

/// The OXID of apartment `i`: its index and generation, salted per
/// process.
pub fn oxid(i: usize) -> u64 {
    u64::from(PROCESS_ID.load(Ordering::Relaxed)) << 32 | u64::from(GEN[i].load(Ordering::Relaxed)) << 8 | i as u64
}

// ------------------------------------------------------------ context objects

extern "system" fn ctx_qi(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    if read_guid(iid) == IID_IUNKNOWN {
        write_ptr(out, this);
        return hr::S_OK;
    }
    write_ptr(out, 0);
    hr::E_NOINTERFACE
}
extern "system" fn ctx_ref(_this: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    1
}

/// An apartment's context object, kept for the rest of the process; 0
/// without memory.
fn new_context() -> u64 {
    HeapBlock::new_zeroed(16).map_or(0, |o| {
        write_ptr(o.addr(), CONTEXT_VT.load(Ordering::Acquire));
        o.into_raw()
    })
}

pub fn init() -> bool {
    let vt = base::vtable(&[f!(ctx_qi), f!(ctx_ref), f!(ctx_ref)]);
    CONTEXT_VT.store(vt, Ordering::Release);
    PROCESS_ID.store(k::GetCurrentProcessId().rotate_left(13) ^ 0x4D57_0001, Ordering::Relaxed);
    KIND[NA].store(KIND_NA, Ordering::Release);
    CONTEXT[NA].store(new_context(), Ordering::Release);
    vt != 0
}

// ------------------------------------------------------------ which apartment

/// The thread's own apartment (from `CoInitializeEx`).
pub fn own() -> Option<usize> {
    let a = base::ts_get(ts::apt);
    (a != 0).then(|| a as usize - 1)
}

/// The thread's apartment, the implicit MTA counting.
pub fn current() -> Option<usize> {
    own().or_else(|| (USERS[MTA].load(Ordering::Acquire) > 0).then_some(MTA))
}

pub fn is_sta(i: usize) -> bool {
    KIND[i].load(Ordering::Acquire) == KIND_STA
}

pub fn is_main(i: usize) -> bool {
    MAIN.load(Ordering::Acquire) as usize == i + 1
}

// ------------------------------------------------------------ joining and leaving

fn join_mta_locked() {
    if USERS[MTA].fetch_add(1, Ordering::AcqRel) == 0 {
        GEN[MTA].fetch_add(1, Ordering::Relaxed);
        KIND[MTA].store(KIND_MTA, Ordering::Release);
        if CONTEXT[MTA].load(Ordering::Acquire) == 0 {
            CONTEXT[MTA].store(new_context(), Ordering::Release);
        }
    }
}

/// Leave the MTA; true if it ended.
fn leave_mta_locked() -> bool {
    if USERS[MTA].fetch_sub(1, Ordering::AcqRel) == 1 {
        KIND[MTA].store(FREE, Ordering::Release);
        return true;
    }
    false
}

fn new_sta() -> Option<usize> {
    let _g = lock();
    let i = (2..MAX).find(|&i| KIND[i].load(Ordering::Acquire) == FREE)?;
    let e = k::CreateEventW(0, 0, 0, 0);
    if e == 0 {
        return None;
    }
    EVENT[i].store(e, Ordering::Release);
    QHEAD[i].store(0, Ordering::Release);
    QTAIL[i].store(0, Ordering::Release);
    TID[i].store(k::GetCurrentThreadId(), Ordering::Release);
    GEN[i].fetch_add(1, Ordering::Relaxed);
    CONTEXT[i].store(new_context(), Ordering::Release);
    KIND[i].store(KIND_STA, Ordering::Release);
    // combase's host STA is never the main STA (run r5: a class without a
    // threading model ran in the caller's STA while the host STA lived).
    let me = k::GetCurrentThreadId();
    if MAIN.load(Ordering::Acquire) == 0 && !HOST_TIDS.iter().any(|t| t.load(Ordering::Acquire) == me) {
        MAIN.store(i as u32 + 1, Ordering::Release);
    }
    Some(i)
}

/// Apartment `i` ends: its queued calls fail, its stubs and class objects
/// go, the DLLs it loaded are freed.
fn ended(i: usize) {
    crate::call::apartment_ended(i);
    crate::marshal::apartment_ended(i);
    crate::activate::apartment_ended(i);
}

fn end_sta(i: usize) {
    ended(i);
    let _g = lock();
    let e = EVENT[i].swap(0, Ordering::AcqRel);
    if e != 0 {
        k::CloseHandle(e);
    }
    if is_main(i) {
        MAIN.store(0, Ordering::Release);
    }
    TID[i].store(0, Ordering::Release);
    KIND[i].store(FREE, Ordering::Release);
}

/// `HRESULT CoInitializeEx(LPVOID pvReserved, DWORD dwCoInit)`
#[unsafe(no_mangle)]
pub extern "system" fn CoInitializeEx(reserved: Ptr, flags: u32) -> u32 {
    let reserved = nt_types::wide(reserved);
    const STA: u32 = 2;
    if reserved != 0 || flags & !(STA | 4 | 8) != 0 {
        return hr::E_INVALIDARG;
    }
    let st = base::state();
    if st == 0 {
        return hr::E_OUTOFMEMORY;
    }
    let want_sta = flags & STA != 0;
    if let Some(a) = own() {
        if is_sta(a) != want_sta {
            return hr::RPC_E_CHANGED_MODE;
        }
        base::ts_set(ts::init, base::ts_get(ts::init) + 1);
        return hr::S_FALSE;
    }
    let a = if want_sta {
        match new_sta() {
            Some(i) => i,
            None => return hr::E_OUTOFMEMORY,
        }
    } else {
        let _g = lock();
        join_mta_locked();
        if base::ts_get(ts::internal) != 0 {
            INTERNAL_MTA.fetch_add(1, Ordering::AcqRel);
        }
        MTA
    };
    let st = GuestPtr::new(st);
    ts::apt(st).write(a as u64 + 1);
    ts::init(st).write(1);
    hr::S_OK
}

/// Leave the thread's apartment whatever its count.
fn leave() {
    let Some(a) = own() else { return };
    base::ts_set(ts::apt, 0);
    base::ts_set(ts::init, 0);
    if a == MTA {
        let last = {
            let _g = lock();
            if base::ts_get(ts::internal) != 0 {
                INTERNAL_MTA.fetch_sub(1, Ordering::AcqRel);
            }
            leave_mta_locked()
        };
        if last {
            ended(MTA);
        }
    } else {
        end_sta(a);
    }
}

/// `void CoUninitialize(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CoUninitialize() {
    let n = base::ts_get(ts::init);
    if n == 0 {
        return;
    }
    if n > 1 {
        base::ts_set(ts::init, n - 1);
        return;
    }
    leave();
}

/// The thread ends (`DLL_THREAD_DETACH`): its apartment and state go.
pub fn thread_detach() {
    if base::state_if_any() == 0 {
        return;
    }
    leave();
    let e = base::ts_get(ts::errinfo);
    let c = base::ts_get(ts::cancel);
    base::drop_state();
    if e != 0 {
        base::release(e);
    }
    if c != 0 {
        base::release(c);
    }
}

// ------------------------------------------------------------ MTA usage

const COOKIE_LIVE: u64 = 0x4D57_434F_4F4B_4945;
const COOKIE_DEAD: u64 = 0x4D57_434F_4F4B_4544;

/// `HRESULT CoIncrementMTAUsage(CO_MTA_USAGE_COOKIE *pCookie)`: a NULL
/// pointer faults, as on Windows (run r5).
#[unsafe(no_mangle)]
pub extern "system" fn CoIncrementMTAUsage(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let Some(c) = HeapBlock::new_zeroed(16) else {
        return hr::E_OUTOFMEMORY;
    };
    write_u64(c.addr(), COOKIE_LIVE);
    // Never freed: a released cookie stays recognizable (below).
    write_ptr(out, c.into_raw());
    let _g = lock();
    join_mta_locked();
    hr::S_OK
}

/// `HRESULT CoDecrementMTAUsage(CO_MTA_USAGE_COOKIE Cookie)`: a NULL or
/// bogus cookie faults when read; a released one fails fast (run r5). A
/// cookie's block is never reused, so a released one stays recognizable.
#[unsafe(no_mangle)]
pub extern "system" fn CoDecrementMTAUsage(cookie: Ptr) -> u32 {
    let cookie = nt_types::wide(cookie);
    match read_u64(cookie) {
        COOKIE_LIVE => {}
        _ => {
            k::RaiseFailFastException(0, 0, 0);
            return hr::E_UNEXPECTED;
        }
    }
    write_u64(cookie, COOKIE_DEAD);
    let last = {
        let _g = lock();
        leave_mta_locked()
    };
    if last {
        ended(MTA);
    }
    hr::S_OK
}

// ------------------------------------------------------------ minwine's own threads (D561)

/// `void minwine_com_internal_thread(void)`: minwine's private call (D561)
/// by which its own DLLs' worker threads (XAudio2's engine threads,
/// mmdevapi's and winmm's workers, combase's MTA workers) say that their
/// MTA membership is not the program's. Windows has no such call; nothing
/// a program sees through Windows' functions changes.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_com_internal_thread() {
    if base::ts_get(ts::internal) != 0 {
        return;
    }
    let _g = lock();
    base::ts_set(ts::internal, 1);
    if own() == Some(MTA) {
        INTERNAL_MTA.fetch_add(1, Ordering::AcqRel);
    }
}

/// `BOOL minwine_com_program_mta(void)`: minwine's private query (D561):
/// does a thread that is not one of minwine's own hold the MTA (with
/// CoInitializeEx or CoIncrementMTAUsage)? XAudio2's CreateMasteringVoice
/// accepts a caller in the implicit MTA only then (native run r3
/// `com-master-implicit-mta`).
#[unsafe(no_mangle)]
pub extern "system" fn minwine_com_program_mta() -> u32 {
    let _g = lock();
    u32::from(USERS[MTA].load(Ordering::Acquire) > INTERNAL_MTA.load(Ordering::Acquire))
}

// ------------------------------------------------------------ queries

/// `HRESULT CoGetApartmentType(APTTYPE *pAptType, APTTYPEQUALIFIER *pAptQualifier)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetApartmentType(ty: Ptr, qualifier: Ptr) -> u32 {
    let ty = nt_types::wide(ty);
    let qualifier = nt_types::wide(qualifier);
    if ty == 0 || qualifier == 0 {
        return hr::E_INVALIDARG;
    }
    let (t, q, r) = match own() {
        Some(MTA) => (1u32, 0u32, hr::S_OK),
        Some(i) => (if is_main(i) { 3 } else { 0 }, 0, hr::S_OK),
        None if USERS[MTA].load(Ordering::Acquire) > 0 => (1, 1, hr::S_OK),
        None => (u32::MAX, 0, hr::CO_E_NOTINITIALIZED),
    };
    write_u32(ty, t);
    write_u32(qualifier, q);
    r
}

/// `HRESULT CoGetContextToken(ULONG_PTR *pToken)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetContextToken(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    match current() {
        Some(a) => {
            write_ptr(out, CONTEXT[a].load(Ordering::Acquire));
            hr::S_OK
        }
        None => hr::CO_E_NOTINITIALIZED,
    }
}

/// `HRESULT CoGetCallerTID(LPDWORD lpdwTID)`: the calling thread of the
/// incoming call this thread runs; 0 outside one or for an MTA caller.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetCallerTID(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_u32(out, base::ts_get(ts::caller));
    hr::S_OK
}

/// `DWORD CoGetCurrentProcess(void)`: a per-process number, not the pid.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetCurrentProcess() -> u32 {
    PROCESS_ID.load(Ordering::Relaxed)
}

/// `ULONG CoAddRefServerProcess(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CoAddRefServerProcess() -> u32 {
    SERVER_REFS.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
}

/// `ULONG CoReleaseServerProcess(void)`: wraps below 0, as on Windows.
#[unsafe(no_mangle)]
pub extern "system" fn CoReleaseServerProcess() -> u32 {
    SERVER_REFS.fetch_sub(1, Ordering::AcqRel).wrapping_sub(1)
}

/// `HRESULT CoSetCancelObject(IUnknown *pUnk)`: an object needs
/// ICancelMethodCalls (run r5); NULL clears.
#[unsafe(no_mangle)]
pub extern "system" fn CoSetCancelObject(obj: Ptr) -> u32 {
    let obj = nt_types::wide(obj);
    let new = if obj == 0 {
        0
    } else {
        match base::qi(obj, &IID_ICANCELMETHODCALLS) {
            Ok(p) => p,
            Err(e) => return e,
        }
    };
    let old = base::ts_get(ts::cancel);
    base::ts_set(ts::cancel, new);
    if old != 0 {
        base::release(old);
    }
    hr::S_OK
}

/// The STA host threads combase starts (D319): one host STA, and a host
/// main STA when the process has none.
static HOST_STA: AtomicU32 = AtomicU32::new(0);
/// The host threads: neither ever becomes the application's main STA
/// (D322, run r5).
static HOST_TIDS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static HOST_MAIN: AtomicU32 = AtomicU32::new(0);

/// A stub combase's MTA worker made keeps the MTA alive while it lives
/// (D322); called under the lock.
pub fn mta_user_locked(join: bool) -> bool {
    if join {
        join_mta_locked();
        false
    } else {
        leave_mta_locked()
    }
}

/// The MTA ended for want of users (after `mta_user_locked(false)`).
pub fn mta_ended() {
    ended(MTA);
}

extern "system" fn host_main(param: Ptr) -> u32 {
    let param = nt_types::wide(param);
    HOST_TIDS[param as usize].store(k::GetCurrentThreadId(), Ordering::Release);
    CoInitializeEx(0, 2);
    let me = own().map_or(0, |i| i as u32 + 1);
    if param == 0 {
        HOST_STA.store(me, Ordering::Release);
    } else {
        HOST_MAIN.store(me, Ordering::Release);
    }
    // Serve calls for the life of the process.
    loop {
        crate::call::serve(u32::MAX);
    }
}

/// The host STA's index, started on first use.
pub fn host_sta() -> Option<usize> {
    if let Some(i) = live(HOST_STA.load(Ordering::Acquire)) {
        return Some(i);
    }
    start_host(0, &HOST_STA)
}

/// The main STA's index: the application's, else combase's host main STA,
/// started on first use.
pub fn main_sta() -> Option<usize> {
    if let Some(i) = live(MAIN.load(Ordering::Acquire)) {
        return Some(i);
    }
    if let Some(i) = live(HOST_MAIN.load(Ordering::Acquire)) {
        return Some(i);
    }
    start_host(1, &HOST_MAIN)
}

fn live(v: u32) -> Option<usize> {
    (v != 0 && is_sta(v as usize - 1)).then(|| v as usize - 1)
}

fn start_host(kind: u64, slot: &AtomicU32) -> Option<usize> {
    let h = k::CreateThread(0, 0, f!(host_main), kind, 0, 0);
    if h == 0 {
        return None;
    }
    k::CloseHandle(h);
    // Wait for it to make its apartment.
    for _ in 0..2000 {
        if let Some(i) = live(slot.load(Ordering::Acquire)) {
            return Some(i);
        }
        k::Sleep(1);
    }
    None
}
