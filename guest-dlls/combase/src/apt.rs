//! Apartments and initialization (D318, D1481, runs r1 to r5).
//!
//! A thread enters an apartment with `CoInitializeEx` and leaves it with its
//! last `CoUninitialize` or its end. A single-threaded apartment is its thread's
//! alone and has a queue of [`Work`] from others (D320); the multithreaded one
//! is there as long as somebody keeps it ([`MtaUser`]); the neutral one always.

use core::mem;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use com::hr;
use guest_common::class;
use guest_common::com::{Com, IUnknown};
use guest_common::field;
use guest_common::object::{Shared, create};
use guest_common::sync::SpinLock;

use crate::base::{self, List, ThreadState, ts};
use crate::call::{self, Call};
use crate::context::{Context, Place};
use crate::handle::{Event, Handle};
use crate::imports::{self as k, HeapBlock, ProcessHeap, RwLock};
use crate::ptr::GuestPtr;
use crate::{activate, context, errorinfo, stub};

// ------------------------------------------------------------ which apartment

/// An apartment. Each one, the multithreaded ones that follow each other
/// included, has a number of its own that never comes back, so what belonged
/// to one that has ended is nobody else's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct Apt(u64);

impl Apt {
    pub const NONE: Apt = Apt(0);
    pub const NEUTRAL: Apt = Apt(3);
    /// The lower bits: which kind it is.
    const KIND: u64 = 3;
    const STA: u64 = 1;
    const MTA: u64 = 2;

    fn new(kind: u64) -> Apt {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Apt((LAST.fetch_add(1, Ordering::Relaxed) + 1) << 2 | kind)
    }

    pub fn is_sta(self) -> bool {
        self.0 & Apt::KIND == Apt::STA
    }

    pub fn is_mta(self) -> bool {
        self.0 & Apt::KIND == Apt::MTA
    }

    /// Its OXID in marshal data, which nothing reads back.
    pub fn oxid(self) -> u64 {
        u64::from(CoGetCurrentProcess()) << 32 | self.0 & 0xFFFF_FFFF
    }

    fn some(self) -> Option<Apt> {
        (self != Apt::NONE).then_some(self)
    }
}

// ------------------------------------------------------------ the apartments

/// What another thread gives a single-threaded apartment to do.
#[derive(Debug)]
pub enum Work {
    Call(Shared<Call>),
    /// A reference to an object of the apartment's, to let go of there.
    Release(Com<IUnknown>),
}

#[derive(Debug)]
struct Sta {
    id: Apt,
    tid: u32,
    /// Signalled when there is work.
    wake: Event,
    queue: List<Work>,
    context: Shared<Context>,
    /// Its thread has left: calls are refused, references still taken.
    ending: bool,
}

/// The multithreaded apartment; its number is `NONE` while nobody keeps it.
#[derive(Debug)]
struct Mta {
    id: Apt,
    users: u32,
    /// How many of the users are minwine's own threads (D561).
    internal: u32,
}

#[derive(Debug)]
struct Apartments {
    stas: List<Sta>,
    /// The first single-threaded apartment of the program's, while it is
    /// there: never one of combase's hosts (run r5: a class without a threading
    /// model ran in the caller's STA while the host STA lived).
    main: Apt,
    mta: Mta,
}

static ALL: RwLock<Apartments> =
    RwLock::new(Apartments { stas: List::new(), main: Apt::NONE, mta: Mta { id: Apt::NONE, users: 0, internal: 0 } });

/// The contexts of the multithreaded and of the neutral apartment, which are
/// there for the life of the process.
static CONTEXTS: RwLock<Option<[Shared<Context>; 2]>> = RwLock::new(None);

impl Apartments {
    fn sta(&self, a: Apt) -> Option<&Sta> {
        self.stas.iter().find(|s| s.id == a)
    }

    fn sta_mut(&mut self, a: Apt) -> Option<&mut Sta> {
        self.stas.iter_mut().find(|s| s.id == a)
    }
}

pub fn init() -> bool {
    PROCESS_ID.store(k::GetCurrentProcessId().rotate_left(13) ^ 0x4D57_0001, Ordering::Relaxed);
    let (Ok(mta), Ok(neutral)) = (context::new(Place::Mta), context::new(Place::Neutral)) else { return false };
    let mut contexts = CONTEXTS.write();
    *contexts = Some([mta, neutral]);
    true
}

/// The thread's own apartment (from `CoInitializeEx`).
pub fn own() -> Option<Apt> {
    base::ts_get(ts::apt).some()
}

/// The thread's own apartment, if it is a single-threaded one.
pub fn own_sta() -> Option<Apt> {
    own().filter(|a| a.is_sta())
}

/// The multithreaded apartment, if there is one.
pub fn mta() -> Option<Apt> {
    let all = ALL.read();
    all.mta.id.some()
}

/// The thread's apartment, the implicit MTA counting.
pub fn current() -> Option<Apt> {
    own().or_else(mta)
}

pub fn is_alive(a: Apt) -> bool {
    let all = ALL.read();
    a == Apt::NEUTRAL || all.mta.id == a || all.sta(a).is_some_and(|s| !s.ending)
}

pub fn is_main(a: Apt) -> bool {
    let all = ALL.read();
    all.main == a
}

/// The program's main STA.
pub fn main() -> Option<Apt> {
    let all = ALL.read();
    all.main.some()
}

/// The thread of an STA; 0 for an apartment that has no thread of its own.
pub fn tid_of(a: Apt) -> u32 {
    let all = ALL.read();
    all.sta(a).map_or(0, |s| s.tid)
}

/// The context object of an apartment that is there.
pub fn context_of(a: Apt) -> Option<Shared<Context>> {
    if a.is_sta() {
        let all = ALL.read();
        return all.sta(a).map(|s| s.context.clone());
    }
    let contexts = CONTEXTS.read();
    let [mta, neutral] = contexts.as_ref()?;
    Some(if a == Apt::NEUTRAL { neutral.clone() } else { mta.clone() })
}

// ------------------------------------------------------------ an STA's work

/// Give apartment `a` something to do. If it cannot, that comes back with the
/// reason: whoever gave it lets go of it, with no lock held.
pub fn give(a: Apt, work: Work) -> Result<(), (u32, Work)> {
    let mut all = ALL.write();
    let taken = all.sta_mut(a).filter(|s| !s.ending || matches!(work, Work::Release(_)));
    let Some(sta) = taken else { return Err((hr::RPC_E_SERVER_DIED_DNE, work)) };
    sta.queue.push(work).map_err(|work| (hr::E_OUTOFMEMORY, work))?;
    sta.wake.set();
    Ok(())
}

/// The first of the work that apartment `a` was given that is `wanted`.
fn take(a: Apt, wanted: fn(&Work) -> bool) -> Option<Work> {
    let mut all = ALL.write();
    all.sta_mut(a)?.queue.take(wanted)
}

/// The next of the work that apartment `a`, this thread's, was given.
pub fn next_work(a: Apt) -> Option<Work> {
    take(a, |_| true)
}

/// The event that says that apartment `a`, this thread's, has work. It is good
/// until the thread leaves the apartment.
pub fn wake_of(a: Apt) -> Option<Handle> {
    let all = ALL.read();
    all.sta(a).map(|s| s.wake.handle())
}

/// Let go of `object`, which belongs to apartment `home`: on that one's thread
/// if it is an STA that is there and has another one.
pub fn release_at(home: Apt, object: Com<IUnknown>) {
    let elsewhere = home.is_sta() && {
        let all = ALL.read();
        all.sta(home).is_some_and(|s| s.tid != k::GetCurrentThreadId())
    };
    if elsewhere {
        // If it is gone by now, or has no memory: here.
        drop(give(home, Work::Release(object)));
    }
}

// ------------------------------------------------------------ joining and leaving

/// The thread, whose state is `state`, is in `a` now.
fn enter(state: GuestPtr<ThreadState>, a: Apt) {
    ts::apt(state).write(a);
    ts::init(state).write(1);
}

/// A new STA of this thread; `None` without memory.
fn new_sta(host: bool) -> Option<Apt> {
    let id = Apt::new(Apt::STA);
    let sta = Sta {
        id,
        tid: k::GetCurrentThreadId(),
        wake: Event::new()?,
        queue: List::new(),
        context: context::new(Place::Sta(id)).ok()?,
        ending: false,
    };
    let refused = {
        let mut all = ALL.write();
        let refused = all.stas.push(sta).err();
        if refused.is_none() && !host && all.main == Apt::NONE {
            all.main = id;
        }
        refused
    };
    refused.is_none().then_some(id)
}

/// The thread has left STA `a`: its calls fail, its stubs and class objects
/// go, the DLLs that nobody needs any more are freed.
fn end_sta(a: Apt) {
    {
        let mut all = ALL.write();
        if all.main == a {
            all.main = Apt::NONE;
        }
        if let Some(sta) = all.sta_mut(a) {
            sta.ending = true;
        }
    }
    // No call is let in any more; the callers of those that wait are told.
    while let Some(Work::Call(call)) = take(a, |w| matches!(w, Work::Call(_))) {
        call.fail(hr::RPC_E_SERVER_DIED_DNE);
    }
    stub::apartment_ended(a);
    activate::apartment_ended(a);
    // What other threads gave this one to release meanwhile, until there is
    // nothing and nobody can give more.
    let ended = loop {
        let work = {
            let mut all = ALL.write();
            let Some(i) = all.stas.iter().position(|s| s.id == a) else { break None };
            match all.stas[i].queue.take(|_| true) {
                None => break Some(all.stas.remove(i)),
                Some(work) => work,
            }
        };
        drop(work);
    };
    drop(ended);
    activate::free_unused();
}

/// One of those that keep the multithreaded apartment: a thread in it, a usage
/// cookie, an object that only calls hold. With the last one it ends.
#[derive(Debug)]
#[must_use = "the apartment is let go of when it drops"]
pub struct MtaUser {
    apt: Apt,
    internal: bool,
}

impl MtaUser {
    /// Keep the apartment `mta`, unless it has ended; or, for `None`, the one
    /// there is, which begins if there is none.
    pub fn join(mta: Option<Apt>, internal: bool) -> Option<MtaUser> {
        let mut all = ALL.write();
        let there = &mut all.mta;
        if mta.is_some_and(|a| a != there.id) {
            return None;
        }
        if there.id == Apt::NONE {
            there.id = Apt::new(Apt::MTA);
        }
        there.users += 1;
        there.internal += u32::from(internal);
        Some(MtaUser { apt: there.id, internal })
    }

    /// The apartment, which something else stands for from here on.
    fn stay(self) -> Apt {
        let apt = self.apt;
        mem::forget(self);
        apt
    }
}

impl Drop for MtaUser {
    fn drop(&mut self) {
        let last = {
            let mut all = ALL.write();
            let there = &mut all.mta;
            there.internal -= u32::from(self.internal);
            there.users -= 1;
            if there.users == 0 {
                there.id = Apt::NONE;
            }
            there.users == 0
        };
        // An STA's end unloads what it no longer needs; the MTA's does not
        // (run r5: the server stayed loaded after the MTA's last thread left).
        if last {
            stub::apartment_ended(self.apt);
            activate::apartment_ended(self.apt);
        }
    }
}

/// This thread is one that combase started for a call to the multithreaded
/// apartment, which whoever started it has joined for it. Without memory for
/// the thread's state that comes back, to be held to the thread's end.
pub fn begin_worker() -> Option<MtaUser> {
    let user = MtaUser { apt: mta().unwrap_or_default(), internal: true };
    let state = base::state();
    if state.is_null() {
        return Some(user);
    }
    ts::internal(state).write(1);
    ts::worker(state).write(1);
    enter(state, user.stay());
    None
}

/// Start `main` for a call to the multithreaded apartment `mta`, or for `None`
/// to any: [`begin_worker`] is the first thing it does.
pub fn start_worker(mta: Option<Apt>, main: call::Start, call: Com<IUnknown>) -> Result<(), u32> {
    let user = MtaUser::join(mta, true).ok_or(hr::RPC_E_SERVER_DIED_DNE)?;
    if !call::start(main, call) {
        return Err(hr::E_OUTOFMEMORY);
    }
    user.stay();
    Ok(())
}

/// `HRESULT CoInitializeEx(LPVOID pvReserved, DWORD dwCoInit)`
#[unsafe(no_mangle)]
pub extern "system" fn CoInitializeEx(reserved: GuestPtr<u8>, flags: u32) -> u32 {
    const COINIT_APARTMENTTHREADED: u32 = 2;
    const COINIT_DISABLE_OLE1DDE: u32 = 4;
    const COINIT_SPEED_OVER_MEMORY: u32 = 8;
    let known = COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE | COINIT_SPEED_OVER_MEMORY;
    if !reserved.is_null() || flags & !known != 0 {
        return hr::E_INVALIDARG;
    }
    let state = base::state();
    if state.is_null() {
        return hr::E_OUTOFMEMORY;
    }
    let sta = flags & COINIT_APARTMENTTHREADED != 0;
    if let Some(a) = own() {
        if a.is_sta() != sta {
            return hr::RPC_E_CHANGED_MODE;
        }
        let init = ts::init(state);
        init.write(init.read() + 1);
        return hr::S_FALSE;
    }
    let entered =
        if sta { new_sta(false) } else { MtaUser::join(None, ts::internal(state).read() != 0).map(MtaUser::stay) };
    match entered {
        Some(a) => {
            enter(state, a);
            hr::S_OK
        }
        None => hr::E_OUTOFMEMORY,
    }
}

/// Leave the thread's apartment whatever its count.
fn leave() {
    if own().is_none() {
        return;
    }
    // The thread's error object goes with the apartment, and its `Release` is
    // still in it (native runs D3, 52155311013, and D4, 52156716036).
    drop(errorinfo::taken());
    // Which that may have left.
    let Some(a) = own() else { return };
    base::ts_set(ts::apt, Apt::NONE);
    base::ts_set(ts::init, 0);
    context::uninitialized();
    if a.is_sta() {
        end_sta(a);
    } else {
        drop(MtaUser { apt: a, internal: base::ts_get(ts::internal) != 0 });
    }
}

/// `void CoUninitialize(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CoUninitialize() {
    match base::ts_get(ts::init) {
        0 => {}
        1 => leave(),
        n => base::ts_set(ts::init, n - 1),
    }
}

/// The thread ends (`DLL_THREAD_DETACH`): its apartment and state go.
pub fn thread_detach() {
    // What a thread that never entered an apartment can have too.
    context::thread_ended();
    // The program's objects are released here, and each may enter an apartment
    // or set an error object again. One that never ends doing so leaves it.
    for _ in 0..100 {
        if base::state_if_any().is_null() {
            break;
        }
        leave();
        let error = errorinfo::taken();
        base::drop_state();
        drop(error);
        context::thread_ended();
    }
}

// ------------------------------------------------------------ MTA usage

/// What a `CO_MTA_USAGE_COOKIE` points at. Its block is never freed, so that a
/// cookie that was given back is recognized.
#[repr(C)]
pub struct MtaUsage {
    mark: u32,
    /// 1 until the cookie is given back.
    live: u32,
}

const USAGE_MARK: u32 = 0x4D57_434F;

/// `HRESULT CoIncrementMTAUsage(CO_MTA_USAGE_COOKIE *pCookie)`: a NULL
/// pointer faults, as on Windows (run r5).
#[unsafe(no_mangle)]
pub extern "system" fn CoIncrementMTAUsage(out: GuestPtr<GuestPtr<MtaUsage>>) -> u32 {
    out.probe_write();
    let Some(block) = HeapBlock::new_zeroed(size_of::<MtaUsage>() as u64) else { return hr::E_OUTOFMEMORY };
    let cookie = GuestPtr::<MtaUsage>::new(block.into_raw());
    field!(cookie, MtaUsage.mark).write(USAGE_MARK);
    field!(cookie, MtaUsage.live).write(1);
    out.write(cookie);
    // The cookie stands for it.
    MtaUser::join(None, false).map(MtaUser::stay);
    hr::S_OK
}

/// `HRESULT CoDecrementMTAUsage(CO_MTA_USAGE_COOKIE Cookie)`: a NULL or
/// bogus cookie faults when read; a released one fails fast (run r5).
#[unsafe(no_mangle)]
pub extern "system" fn CoDecrementMTAUsage(cookie: GuestPtr<MtaUsage>) -> u32 {
    let ours = field!(cookie, MtaUsage.mark).read() == USAGE_MARK;
    if !ours || !field!(cookie, MtaUsage.live).compare_exchange(1, 0) {
        k::RaiseFailFastException(0, 0, 0);
        return hr::E_UNEXPECTED;
    }
    // Its number is known: the cookie kept the apartment.
    drop(MtaUser { apt: mta().unwrap_or_default(), internal: false });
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
    if base::ts_replace(ts::internal, 1) != 0 {
        return;
    }
    if own().is_some_and(Apt::is_mta) {
        let mut all = ALL.write();
        all.mta.internal += 1;
    }
}

/// `BOOL minwine_com_program_mta(void)`: minwine's private query (D561):
/// does a thread that is not one of minwine's own hold the MTA (with
/// CoInitializeEx or CoIncrementMTAUsage)? XAudio2's CreateMasteringVoice
/// accepts a caller in the implicit MTA only then (native run r3
/// `com-master-implicit-mta`).
#[unsafe(no_mangle)]
pub extern "system" fn minwine_com_program_mta() -> u32 {
    let all = ALL.read();
    u32::from(all.mta.users > all.mta.internal)
}

// ------------------------------------------------------------ queries

/// `APTTYPE` (`objidlbase.h`).
pub mod apt_type {
    pub const CURRENT: i32 = -1;
    pub const STA: i32 = 0;
    pub const MTA: i32 = 1;
    pub const NA: i32 = 2;
    pub const MAINSTA: i32 = 3;
}

/// `HRESULT CoGetApartmentType(APTTYPE *pAptType, APTTYPEQUALIFIER *pAptQualifier)`
#[unsafe(no_mangle)]
pub extern "system" fn CoGetApartmentType(kind: GuestPtr<i32>, qualifier: GuestPtr<u32>) -> u32 {
    const APTTYPEQUALIFIER_NONE: u32 = 0;
    const APTTYPEQUALIFIER_IMPLICIT_MTA: u32 = 1;
    if kind.is_null() || qualifier.is_null() {
        return hr::E_INVALIDARG;
    }
    let (k, q, r) = match own() {
        Some(a) if a.is_mta() => (apt_type::MTA, APTTYPEQUALIFIER_NONE, hr::S_OK),
        Some(a) => (if is_main(a) { apt_type::MAINSTA } else { apt_type::STA }, APTTYPEQUALIFIER_NONE, hr::S_OK),
        None if mta().is_some() => (apt_type::MTA, APTTYPEQUALIFIER_IMPLICIT_MTA, hr::S_OK),
        None => (apt_type::CURRENT, APTTYPEQUALIFIER_NONE, hr::CO_E_NOTINITIALIZED),
    };
    kind.write(k);
    qualifier.write(q);
    r
}

/// `HRESULT CoGetContextToken(ULONG_PTR *pToken)`: the address of the
/// apartment's context object, which has no reference more for it.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetContextToken(out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    match current().and_then(context_of) {
        Some(context) => {
            out.write(context.as_ptr());
            hr::S_OK
        }
        None => hr::CO_E_NOTINITIALIZED,
    }
}

/// `HRESULT CoGetCallerTID(LPDWORD lpdwTID)`: the calling thread of the
/// incoming call this thread runs; 0 outside one or for an MTA caller.
#[unsafe(no_mangle)]
pub extern "system" fn CoGetCallerTID(out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(base::ts_get(ts::caller));
    hr::S_OK
}

static PROCESS_ID: AtomicU32 = AtomicU32::new(0);
static SERVER_REFS: AtomicU32 = AtomicU32::new(0);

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

// ------------------------------------------------------------ the host threads (D319)

/// A thread of combase's with an STA, for the objects that need one that their
/// maker does not have. It lives as long as the process.
#[derive(Debug)]
struct Host {
    /// Its apartment is made, or cannot be.
    started: Event,
    apt: SpinLock<Started>,
}

class! { Host in ProcessHeap { IUnknown } }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Started {
    NotYet,
    Failed,
    In(Apt),
}

/// One for the classes that want an STA, and one that is the main STA of a
/// process without one. Whoever puts one here starts its thread, with the lock
/// let go of: that waits for the loader's, whose holder may want this one.
static HOSTS: [RwLock<Option<Shared<Host>>>; 2] = [const { RwLock::new(None) }; 2];

impl Host {
    /// Its apartment, if it is there within two seconds.
    fn apt(&self) -> Option<Apt> {
        if self.apt.with(|a| *a == Started::NotYet) {
            self.started.wait(2000);
        }
        match self.apt.with(|a| *a) {
            Started::In(a) => Some(a),
            Started::NotYet | Started::Failed => None,
        }
    }

    /// Whether it is, or still can be, of use.
    fn is_good(&self) -> bool {
        match self.apt.with(|a| *a) {
            Started::NotYet => true,
            Started::Failed => false,
            Started::In(a) => is_alive(a),
        }
    }

    fn new() -> Option<Shared<Host>> {
        create(Host { started: Event::lasting()?, apt: SpinLock::new(Started::NotYet) }).ok()
    }

    fn has_started(&self, how: Started) {
        self.apt.with(|a| *a = how);
        self.started.set();
    }
}

extern "system" fn host_main(host: GuestPtr<IUnknown>) -> u32 {
    let Some(host) = call::started_with::<Host>(host) else { return 0 };
    let state = base::state();
    let apt = if state.is_null() { None } else { new_sta(true) };
    if let Some(a) = apt {
        enter(state, a);
    }
    host.has_started(apt.map_or(Started::Failed, Started::In));
    // Serve calls for the life of the process.
    while apt.is_some() {
        call::serve(u32::MAX);
    }
    0
}

fn host(slot: &RwLock<Option<Shared<Host>>>) -> Option<Apt> {
    let there = {
        let slot = slot.read();
        slot.clone().filter(|host| host.is_good())
    };
    if let Some(host) = there {
        return host.apt();
    }
    let new = Host::new()?;
    let old = {
        let mut slot = slot.write();
        // Another thread may have put one here since.
        match slot.clone().filter(|host| host.is_good()) {
            Some(theirs) => Err(theirs),
            None => Ok(slot.replace(new.clone())),
        }
    };
    match old {
        Err(theirs) => return theirs.apt(),
        Ok(old) => drop(old),
    }
    if !call::start(host_main, new.clone().into_com()) {
        new.has_started(Started::Failed);
    }
    new.apt()
}

/// The host STA, started on first use.
pub fn host_sta() -> Option<Apt> {
    host(&HOSTS[0])
}

/// The main STA: the program's, else combase's host main STA, started on first
/// use.
pub fn main_sta() -> Option<Apt> {
    main().or_else(|| host(&HOSTS[1]))
}
