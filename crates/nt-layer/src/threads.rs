//! Threads in the NT layer (M6, D71, D72; M8a, D93): ids, thread objects
//! and their calls.
//!
//! - The runtime creates threads (`NtCreateThreadEx` is `Local`); the
//!   NT layer returns a typed thread id and handle to a new waitable object.
//!   The direct path has no slot allocation or ring-derived thread ceiling.
//! - Before its first guest instruction, typed host setup records the TEB;
//!   a thread created
//!   suspended blocks there on its start gate until `NtResumeThread` opens
//!   it.
//! - `NtTerminateThread` of the current thread records the exit code,
//!   signals the thread object and abandons its mutexes; the last thread
//!   to exit ends the process with its code.
//! - Another thread is terminated, suspended, read and changed at its start
//!   gate if it has not passed it, else through its park state
//!   ([`control`], D1106).
//! - Priority, affinity, ideal processor, priority boost, the description,
//!   the selected CPU sets and the memory priority (D1107) are recorded and
//!   reported back, never applied to the host (D75).
//! - User APCs (D245) queue FIFO on their thread. Queueing, taking and
//!   dropping them hold the thread's state lock and set or take the
//!   engine's alert for that thread in the same step, so the alert is
//!   pending exactly while APCs wait to be delivered. Only the thread itself
//!   takes them (the runtime runs them); its exit drops them.
//! - The thread's alert (`NtAlertThread`, D246) is a flag beside the APC
//!   queue, under the same lock, with the same engine alert as its wake: the
//!   engine's alert is pending while the flag is set or APCs are queued. The
//!   thread takes the flag, one shot, at an alertable wait or `NtTestAlert`.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use guest_mem::to_bytes;
use nt_abi::{NtReply, ObjectAttributes, Output};
use nt_types::abi::{
    ClientId, GroupAffinity, KernelUserTimes, Plain, ProcessorNumber, SystemThreadInformation, Teb,
    ThreadBasicInformation, UnicodeString,
};
use nt_types::file::{OBJ_INHERIT, OBJ_VALID_ATTRIBUTES};
use nt_types::sync::thread as th;
use nt_types::{Handle, NtStatus};

use crate::classes::{Data, Place};
use crate::handles::Entry;
use crate::sync::{Engine, SyncBackend, SyncObject};
use crate::tokens::TokenObject;
use crate::{Access, CallCtx, NtLayer, Object, ThreadRegistration};
use control::{Done, Wanted};

pub(crate) mod control;

/// `MAXIMUM_SUSPEND_COUNT`.
const MAX_SUSPEND: u32 = 0x7F;
/// `MEMORY_PRIORITY_VERY_LOW` and `MEMORY_PRIORITY_NORMAL`, the default.
const MEMORY_PRIORITY_VERY_LOW: u32 = 1;
const MEMORY_PRIORITY_NORMAL: u32 = 5;

/// A queued user APC (D245): `routine(context, argument1, argument2)`
/// runs on the target thread at a delivery point. Guest values only: the
/// routine is never a host callable, and the runtime checks it when it
/// runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UserApc {
    pub routine: u64,
    pub context: u64,
    pub argument1: u64,
    pub argument2: u64,
}

/// How `ThreadZeroTlsCell` reaches the threads' TLS cells (D1216): the
/// runtime's, which knows every live TEB and may write to guest memory.
pub trait TlsCells: Send + Sync + std::fmt::Debug {
    /// Write 0 to TLS cell `cell` (below [`TLS_CELLS`]) of every live
    /// thread: one of `TlsSlots`, or of its `TlsExpansionSlots` if it has
    /// them. Called with the NT layer's lock held.
    fn zero(&self, cell: u32) -> Result<(), NtStatus>;
}

/// The TLS cells of a thread: `TLS_MINIMUM_AVAILABLE` in its TEB, then
/// `TLS_EXPANSION_SLOTS`.
pub const TLS_CELLS: u32 = (Teb::TLS_SLOT_COUNT + Teb::TLS_EXPANSION_SLOT_COUNT) as u32;

/// What the broker knows about a thread.
#[derive(Debug)]
pub struct ThreadObject {
    pub tid: u32,
    /// Set when the thread has exited: what waits on the thread wait for.
    pub exited: SyncObject,
    /// Opened when the thread may run (not suspended, or resumed).
    gate: SyncObject,
    state: Mutex<ThreadState>,
}

#[derive(Debug, Default)]
struct ThreadState {
    exit_code: Option<u32>,
    teb: u64,
    /// typed host startup has been called.
    start_called: bool,
    /// The start gate is open: the thread runs (or will, without blocking).
    running: bool,
    /// Terminated before it ever ran.
    killed: bool,
    /// How another thread stops it (D1106), given by the runtime; `None`
    /// for a thread without one, which only its start gate stops.
    park: Option<Arc<sys::park::ParkState>>,
    /// Another thread ended it with this code while it ran; its exit is
    /// recorded once it has left guest code.
    dying: Option<u32>,
    suspend: u32,
    /// The base-priority increment: -2..=2, or ±16 (saturation).
    priority: i32,
    affinity: u64,
    ideal: u32,
    boost_disabled: bool,
    hidden: bool,
    name: Vec<u16>,
    start_address: u64,
    /// The handle host thread registration returned, until the thread starts.
    create_handle: Option<Handle>,
    /// User APCs not delivered yet, oldest first (D245), each with its
    /// source: 0, the set generation of the timer that queued it (D253), so
    /// a cancel or a new set can take it back, or a reserve object's
    /// (D1301).
    apcs: VecDeque<(UserApc, u64)>,
    /// Alerted by `NtAlertThread` and not yet taken (D246).
    alerted: bool,
    /// The context the thread starts with (D792): its initial one, which
    /// the runtime gives once the thread's stack exists, with what
    /// `NtSetContextThread` changed before the thread passed its start
    /// gate. `None` for a thread the runtime gave none.
    start_context: Option<Box<nt_types::abi::Context>>,
    /// `NtSetContextThread` changed it: the thread starts through it.
    context_set: bool,
    /// When it was created, an NT system time (0: the main thread, whose
    /// creation is the process's); the host thread that runs it, once it
    /// started (D907).
    create_time: u64,
    host_tid: u32,
    /// Its exit time, kernel and user time, kept when it ended.
    end_times: Option<(u64, u64, u64)>,
    /// Its CPU time in nanoseconds, kept with `end_times` (D1107).
    end_cpu_ns: u64,
    /// The selected CPU sets, a bit per processor, and the memory priority
    /// (`None`: normal), both recorded, not applied (D1107).
    cpu_sets: u64,
    memory_priority: Option<u32>,
    /// Alerted by `NtAlertResumeThread` and not yet taken (D349): an
    /// alertable wait or delay takes it after any queued APC; `NtTestAlert`
    /// neither reports nor takes it (Task 07 follow-up apc-ex probe run r2).
    kernel_alerted: bool,
    /// Its impersonation token, while it has one (D909):
    /// `ImpersonateSelf`'s `NtImpersonateThread`, or a token set through
    /// `ThreadImpersonationToken`.
    impersonation: Option<Arc<TokenObject>>,
}

impl ThreadState {
    /// The thread runs guest code: it has passed its open start gate.
    fn has_run(&self) -> bool {
        self.start_called && self.running
    }

    /// The thread has not begun its guest start yet: suspended since its
    /// creation, or created and not yet at its start gate (D349). The main
    /// thread has always begun.
    fn not_started(&self) -> bool {
        !self.running || (!self.start_called && self.create_handle.is_some())
    }
}

impl ThreadObject {
    fn new(e: &Engine, tid: u32, suspended: bool, affinity: u64) -> Result<Arc<ThreadObject>, NtStatus> {
        let err = |_| NtStatus::INSUFFICIENT_RESOURCES;
        let exited = e.create_event(true, false).map_err(err)?;
        let gate = e.create_event(true, !suspended).map_err(err)?;
        let state = ThreadState { running: !suspended, suspend: suspended as u32, affinity, ..ThreadState::default() };
        Ok(Arc::new(ThreadObject { tid, exited, gate, state: Mutex::new(state) }))
    }

    fn state(&self) -> MutexGuard<'_, ThreadState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The exit code, once the thread has exited.
    pub fn exit_code(&self) -> Option<u32> {
        self.state().exit_code
    }

    /// Its id, start address and whether it is hidden from debuggers (D1326).
    pub(crate) fn for_debugger(&self) -> (u32, u64, bool) {
        let s = self.state();
        (self.tid, s.start_address, s.hidden)
    }

    /// Its TEB, once the runtime or its typed host startup gave it (0 before).
    pub fn teb(&self) -> u64 {
        self.state().teb
    }
}

/// The threads of the process.
pub struct Threads {
    /// Threads that have not exited.
    live: BTreeMap<u32, Arc<ThreadObject>>,
    /// Every thread whose object still exists, for `NtOpenThread`.
    all: BTreeMap<u32, Weak<ThreadObject>>,
}

impl std::fmt::Debug for Threads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Threads").field("live", &self.live.keys()).finish_non_exhaustive()
    }
}

impl Threads {
    /// The main thread `tid`, running. No transport allocation (D93).
    pub(crate) fn new(e: &Engine, tid: u32, affinity: u64) -> Threads {
        let main = ThreadObject::new(e, tid, false, affinity).expect("a fresh engine");
        let mut t = Threads { live: BTreeMap::new(), all: BTreeMap::new() };
        t.all.insert(tid, Arc::downgrade(&main));
        t.live.insert(tid, main);
        t
    }

    /// Threads that have not exited.
    pub fn live(&self) -> usize {
        self.live.len()
    }

    /// Thread `tid`, if it has not exited.
    pub(crate) fn find(&self, tid: u32) -> Option<Arc<ThreadObject>> {
        self.live.get(&tid).cloned()
    }

    /// The threads that have not exited, in thread-id order.
    pub(crate) fn all(&self) -> Vec<Arc<ThreadObject>> {
        self.live.values().cloned().collect()
    }

    /// Each thread that has not exited, in thread-id order (D832, for
    /// `SystemProcessInformation`): its id, its priority (base and dynamic
    /// are the same, minwine applies no boost) and its start address.
    pub(crate) fn listing(&self) -> Vec<(u32, i32, u64)> {
        self.live
            .iter()
            .map(|(&tid, t)| {
                let st = t.state();
                (tid, priority_of(st.priority), st.start_address)
            })
            .collect()
    }

    /// The calling thread.
    pub(crate) fn current(&self, ctx: &CallCtx) -> Result<Arc<ThreadObject>, NtStatus> {
        self.live.get(&ctx.tid).cloned().ok_or(NtStatus::THREAD_IS_TERMINATING)
    }

    /// Thread `tid` has exited: it is no longer live and its live identity retires.
    fn retire(&mut self, t: &ThreadObject) {
        self.live.remove(&t.tid);
        self.all.retain(|_, w| w.strong_count() > 0);
    }
}

/// The affinity mask of the process: one bit per processor.
pub(crate) fn process_affinity(processors: u32) -> u64 {
    if processors >= 64 { u64::MAX } else { (1u64 << processors.max(1)) - 1 }
}

/// The thread behind `h` (`-2` is the caller), with `needed` access.
pub(crate) fn thread_of(b: &NtLayer, ctx: &CallCtx, h: Handle, needed: u32) -> Result<Arc<ThreadObject>, NtStatus> {
    match h {
        Handle::CURRENT_THREAD => b.threads.current(ctx),
        Handle::CURRENT_PROCESS => Err(NtStatus::OBJECT_TYPE_MISMATCH),
        h => {
            let e = b.handles.get(h)?;
            let Object::Thread(t) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
            if th::with_implied(e.access.0) & needed != needed {
                return Err(NtStatus::ACCESS_DENIED);
            }
            Ok(t.clone())
        }
    }
}

/// The impersonation token of the thread behind `h`, if it has one (D909);
/// the handle needs `needed`.
pub(crate) fn impersonation(
    b: &NtLayer,
    ctx: &CallCtx,
    h: Handle,
    needed: u32,
) -> Result<Option<Arc<TokenObject>>, NtStatus> {
    Ok(thread_of(b, ctx, h, needed)?.state().impersonation.clone())
}

/// Give the thread behind `h` an impersonation token, or end its
/// impersonation (`None`) (D909); the handle needs `needed`.
pub(crate) fn set_impersonation(
    b: &NtLayer,
    ctx: &CallCtx,
    h: Handle,
    needed: u32,
    impersonate: Option<Arc<TokenObject>>,
) -> Result<(), NtStatus> {
    thread_of(b, ctx, h, needed)?.state().impersonation = impersonate;
    Ok(())
}

/// The id of the thread behind `h`, a thread of this process, if the
/// handle grants `needed` (D362).
pub(crate) fn tid_of(b: &NtLayer, ctx: &CallCtx, h: Handle, needed: u32) -> Result<u32, NtStatus> {
    thread_of(b, ctx, h, needed).map(|t| t.tid)
}

pub(crate) fn register(
    b: &mut NtLayer,
    access: u32,
    attributes: u32,
    flags: u32,
    start_address: u64,
) -> Result<ThreadRegistration, NtStatus> {
    if b.exiting.is_some() || b.exit_status.is_some() {
        return Err(NtStatus::PROCESS_IS_TERMINATING);
    }
    if flags & !th::CREATE_FLAGS_VALID != 0 || attributes & !OBJ_VALID_ATTRIBUTES != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let tid = u32::try_from(b.client_ids.allocate()?).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
    let affinity = process_affinity(b.system.number_of_processors);
    let t = ThreadObject::new(&b.engine, tid, flags & th::CREATE_SUSPENDED != 0, affinity)?;
    t.state().start_address = start_address;
    t.state().hidden = flags & th::HIDE_FROM_DEBUGGER != 0;
    t.state().create_time = nt_now();
    let granted = th::with_implied(th::MAPPING.map(access));
    let entry = Entry {
        object: Object::Thread(t.clone()),
        access: Access(granted),
        inherit: attributes & OBJ_INHERIT != 0,
        protect: false,
    };
    let handle = b.handles.insert_entry(entry)?;
    t.state().create_handle = Some(handle);
    b.threads.all.insert(t.tid, Arc::downgrade(&t));
    b.threads.live.insert(t.tid, t.clone());
    Ok(ThreadRegistration { handle, tid: t.tid })
}

pub(crate) fn abort(b: &mut NtLayer, r: ThreadRegistration, code: u32) -> Result<(), NtStatus> {
    let t = b.threads.live.get(&r.tid).cloned().ok_or(NtStatus::INVALID_CID)?;
    let st = t.state();
    if st.start_called || st.create_handle != Some(r.handle) {
        return Err(NtStatus::ACCESS_DENIED);
    }
    // Outputs may already be visible to another guest thread when host
    // spawning fails. It may have closed/reused this numeric handle: still
    // retire our registration, but never close the replacement object.
    let still_ours =
        b.handles.get(r.handle).is_ok_and(|e| matches!(&e.object, Object::Thread(object) if Arc::ptr_eq(object, &t)));
    drop(st);
    kill_unstarted(b, &t, code);
    if still_ours {
        b.handles.remove(r.handle)?;
    }
    Ok(())
}

/// A thread waiting at its start gate (typed host startup), outside the
/// broker lock.
#[derive(Debug)]
pub struct StartOp {
    engine: Engine,
    thread: Arc<ThreadObject>,
}

impl StartOp {
    /// Wait for the gate; `None` if cancelled. A thread terminated before
    /// it ran gets its exit instead of a start.
    pub fn run(&self) -> Option<NtReply> {
        self.engine.wait(&[&self.thread.gate], false, self.thread.tid, crate::sync::Timeout::Infinite).ok()?;
        let st = self.thread.state();
        Some(match (st.killed, st.exit_code) {
            (true, Some(code)) => NtReply::ExitThread { exit_status: code },
            _ => NtReply::Status(NtStatus::SUCCESS),
        })
    }
}

/// Typed host thread start: accepted once per thread.
pub(crate) fn start(b: &mut NtLayer, ctx: &CallCtx, teb: u64) -> Result<StartOp, NtStatus> {
    let t = b.threads.current(ctx).or_else(|_| {
        // A thread terminated before it ran still comes here, to learn so.
        b.threads.all.get(&ctx.tid).and_then(Weak::upgrade).filter(|t| t.state().killed).ok_or(NtStatus::ACCESS_DENIED)
    })?;
    {
        let mut st = t.state();
        if std::mem::replace(&mut st.start_called, true) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        st.teb = teb;
        st.create_handle = None;
        // The runtime starts a thread on its own host thread (D907).
        st.host_tid = sys::thread::gettid();
    }
    Ok(StartOp { engine: b.engine.clone(), thread: t })
}

/// Queue `apc` on `t` and wake its alertable wait, or leave the alert
/// pending for its next one. A thread that has exited (or is exiting) takes
/// none: `STATUS_UNSUCCESSFUL`, as Windows' `QueueUserAPC` documents.
fn push_apc(e: &Engine, t: &ThreadObject, apc: UserApc, source: u64) -> Result<(), NtStatus> {
    let mut st = t.state();
    if st.exit_code.is_some() {
        return Err(NtStatus::UNSUCCESSFUL);
    }
    st.apcs.push_back((apc, source));
    // Under the state lock, so the engine's mark, the alert and the queue
    // agree: the thread's next alertable wait delivers before it takes any
    // object (D247).
    e.set_user_apcs(t.tid, true);
    Ok(())
}

/// `NtQueueApcThread`: the thread needs `THREAD_SET_CONTEXT`.
pub(crate) fn queue_apc(b: &mut NtLayer, ctx: &CallCtx, h: Handle, apc: UserApc) -> Result<(), NtStatus> {
    let t = thread_of(b, ctx, h, th::SET_CONTEXT)?;
    push_apc(&b.engine, &t, apc, 0)
}

/// `NtQueueApcThreadEx` with a reserve object (D1301), whose APC is the one of
/// `source`: `STATUS_INVALID_PARAMETER_2` while a thread has it queued.
pub(crate) fn queue_reserved_apc(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    source: u64,
    apc: UserApc,
) -> Result<(), NtStatus> {
    let t = thread_of(b, ctx, h, th::SET_CONTEXT)?;
    if b.threads.all().iter().any(|t| t.state().apcs.iter().any(|&(_, s)| s == source)) {
        return Err(NtStatus::INVALID_PARAMETER_2);
    }
    push_apc(&b.engine, &t, apc, source)
}

/// `NtQueueApcThreadEx`'s thread checks before its reserve handle (D349):
/// `THREAD_SET_CONTEXT`, a live thread (`STATUS_UNSUCCESSFUL` for one that
/// exited, apc-ex probe run r1 qex-exited-thread).
pub(crate) fn check_apc_target(b: &mut NtLayer, ctx: &CallCtx, h: Handle) -> Result<(), NtStatus> {
    let t = thread_of(b, ctx, h, th::SET_CONTEXT)?;
    if t.state().exit_code.is_some() {
        return Err(NtStatus::UNSUCCESSFUL);
    }
    Ok(())
}

/// Queue on thread `tid` by id (the typed producer API, D245).
pub(crate) fn queue_apc_to(b: &mut NtLayer, tid: u32, apc: UserApc) -> Result<(), NtStatus> {
    let t = b.threads.all.get(&tid).and_then(Weak::upgrade).ok_or(NtStatus::INVALID_CID)?;
    push_apc(&b.engine, &t, apc, 0)
}

/// Queue on thread `tid` with only the engine and the thread table
/// borrowed: a pending I/O request's APC at its publication (D255).
pub(crate) fn queue_apc_in(e: &Engine, threads: &Threads, tid: u32, apc: UserApc) -> Result<(), NtStatus> {
    let t = threads.all.get(&tid).and_then(Weak::upgrade).ok_or(NtStatus::INVALID_CID)?;
    push_apc(e, &t, apc, 0)
}

/// A timer's APC for thread `tid` (D253), tagged with the timer's set
/// generation `source` (never 0). A timer has at most one APC queued, as on
/// Windows, where it owns one APC object: `Ok(false)` if one of `source` is
/// still queued, and nothing is added. `Err` if the thread is gone or ended.
pub(crate) fn queue_timer_apc(b: &mut NtLayer, tid: u32, apc: UserApc, source: u64) -> Result<bool, NtStatus> {
    let t = b.threads.all.get(&tid).and_then(Weak::upgrade).ok_or(NtStatus::INVALID_CID)?;
    if t.state().apcs.iter().any(|&(_, s)| s == source) {
        return Ok(false);
    }
    push_apc(&b.engine, &t, apc, source).map(|()| true)
}

/// Take back the APCs a timer queued for thread `tid` under set generation
/// `source` (D253): a cancel or a new set cancels the completion routine that
/// has not run yet. The marks are kept as [`next_apc`] keeps them. The
/// number taken back.
pub(crate) fn remove_timer_apcs(b: &mut NtLayer, tid: u32, source: u64) -> usize {
    let Some(t) = b.threads.all.get(&tid).and_then(Weak::upgrade) else { return 0 };
    let mut st = t.state();
    let before = st.apcs.len();
    st.apcs.retain(|&(_, s)| s != source);
    let removed = before - st.apcs.len();
    if removed > 0 && st.apcs.is_empty() {
        b.engine.set_user_apcs(t.tid, false);
        if !st.alerted && !st.kernel_alerted {
            b.engine.take_alert(t.tid);
        }
    }
    removed
}

/// The calling thread's oldest APC. The alert stays pending while more
/// wait, so an alertable wait inside this APC delivers them (nested), and
/// is taken with the last one, so no stale alert ends a later wait. A
/// thread alert set meanwhile keeps it pending (D246).
pub(crate) fn next_apc(b: &mut NtLayer, ctx: &CallCtx) -> Option<UserApc> {
    let t = b.threads.current(ctx).ok()?;
    let mut st = t.state();
    let apc = st.apcs.pop_front().map(|(apc, _)| apc);
    if st.apcs.is_empty() {
        b.engine.set_user_apcs(t.tid, false);
    }
    if st.apcs.is_empty() && !st.alerted && !st.kernel_alerted {
        b.engine.take_alert(t.tid);
    } else {
        // The wait that ended took the alert; the thread itself runs now,
        // so this only marks it pending again.
        b.engine.alert(t.tid);
    }
    apc
}

/// `NtAlertThread` (D246): the thread needs `THREAD_ALERT`. Its alertable
/// wait ends with `STATUS_ALERTED`, or the alert stays pending for its next
/// alertable wait or `NtTestAlert`. A thread that has exited (or is
/// exiting) keeps none, as nothing could take it: still `STATUS_SUCCESS`.
pub(crate) fn alert(b: &mut NtLayer, ctx: &CallCtx, h: Handle) -> Result<(), NtStatus> {
    let t = thread_of(b, ctx, h, th::ALERT)?;
    let mut st = t.state();
    // A thread that has not run yet loses it: Windows' thread start takes
    // it (Task 07 follow-up apc-ex probe run r1, alert-then-resume; D349).
    if st.exit_code.is_none() && !st.not_started() {
        st.alerted = true;
        // Under the state lock, so the alert and the flag agree.
        b.engine.alert(t.tid);
    }
    Ok(())
}

/// Take the calling thread's `NtAlertThread` alert, if set (D246): for
/// `NtTestAlert`, and for an alertable wait the engine alert ended. Queued
/// APCs stay queued and keep the engine alert pending for the next
/// delivery point; with none, it goes with the flag.
pub(crate) fn take_alert(b: &mut NtLayer, ctx: &CallCtx) -> bool {
    let Ok(t) = b.threads.current(ctx) else { return false };
    let mut st = t.state();
    if !std::mem::take(&mut st.alerted) {
        return false;
    }
    if st.apcs.is_empty() && !st.kernel_alerted {
        b.engine.take_alert(t.tid);
    } else {
        // The thread itself runs now: this only marks it pending.
        b.engine.alert(t.tid);
    }
    true
}

/// Take the calling thread's `NtAlertResumeThread` alert, if set (D349):
/// for an alertable wait the engine alert ended and that found no thread
/// alert and no APC.
pub(crate) fn take_kernel_alert(b: &mut NtLayer, ctx: &CallCtx) -> bool {
    let Ok(t) = b.threads.current(ctx) else { return false };
    let mut st = t.state();
    if !std::mem::take(&mut st.kernel_alerted) {
        return false;
    }
    if st.apcs.is_empty() && !st.alerted {
        b.engine.take_alert(t.tid);
    } else {
        b.engine.alert(t.tid);
    }
    true
}

/// `NtAlertResumeThread` (D349, apc-ex probe runs r1/r2): with
/// `THREAD_SUSPEND_RESUME`, alert the thread as the kernel does (its next
/// alertable wait or delay ends with `STATUS_ALERTED` once its APCs are
/// delivered; `NtTestAlert` does not see it), then resume it, the previous
/// suspend count written. A thread that has not run yet loses the alert
/// (Windows' thread start takes it); an exited one gets none.
pub(crate) fn alert_resume(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    out: Option<guest_mem::GuestPtr<u32>>,
) -> Result<Done, NtStatus> {
    let t = thread_of(b, ctx, h, th::SUSPEND_RESUME)?;
    {
        let mut st = t.state();
        // An exited thread: success and a count of 0 (run r1 ar-exited).
        if st.exit_code.is_some() {
            return Ok(Done::Reply(match out {
                Some(p) => NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::u32(p, 0)] },
                None => NtReply::Status(NtStatus::SUCCESS),
            }));
        }
        if !st.not_started() {
            st.kernel_alerted = true;
            b.engine.alert(t.tid);
        }
    }
    suspend_resume(b, ctx, h, true, out)
}

/// `t` has exited: its APCs are never called (D245), and its alert goes.
fn drop_apcs(e: &Engine, t: &ThreadObject, st: &mut ThreadState) {
    st.apcs.clear();
    st.alerted = false;
    st.kernel_alerted = false;
    e.set_user_apcs(t.tid, false);
    e.take_alert(t.tid);
}

/// The calling thread ends with `code` (D71).
fn exit_current(b: &mut NtLayer, t: &Arc<ThreadObject>, code: u32) -> NtReply {
    {
        let mut st = t.state();
        st.exit_code = Some(code);
        // The caller is the thread: its own host thread's times.
        let (user, kernel) = sys::process::thread_times(sys::thread::gettid()).unwrap_or((0, 0));
        st.end_times = Some((nt_now(), kernel, user));
        st.end_cpu_ns = sys::cputime::this_thread_ns();
        drop_apcs(&b.engine, t, &mut st);
        // Another thread suspended or ended it on its way here (D1106): a
        // later thread may get its id.
        if std::mem::take(&mut st.suspend) != 0 {
            b.engine.resume(t.tid);
        }
        if st.dying.take().is_some() {
            b.engine.uncancel(t.tid);
        }
    }
    let _ = b.engine.set_event(&t.exited);
    b.engine.abandon(t.tid);
    crate::sockets::overlapped::thread_ends(b, t.tid);
    b.threads.retire(t);
    if b.threads.live.is_empty() {
        // The last thread: the process ends with its code.
        let code = sys::terminal::select(sys::terminal::Kind::Guest, code);
        b.record_exit(code);
        crate::registry::hivefile::flush_all(&mut b.registry);
        return NtReply::ExitProcess { exit_status: code };
    }
    NtReply::ExitThread { exit_status: code }
}

/// `NtTerminateProcess(NULL, code)`: every thread but the caller ends now,
/// as far as the broker is concerned (D72): their objects are signaled
/// with `code`, their mutexes abandoned. The runtime parks them.
pub(crate) fn end_others(b: &mut NtLayer, ctx: &CallCtx, code: u32) {
    let others: Vec<Arc<ThreadObject>> = b.threads.live.values().filter(|t| t.tid != ctx.tid).cloned().collect();
    for t in others {
        {
            let mut st = t.state();
            st.exit_code = Some(code);
            drop_apcs(&b.engine, &t, &mut st);
        }
        let _ = b.engine.set_event(&t.exited);
        b.engine.abandon(t.tid);
        b.threads.retire(&t);
    }
}

/// `NtTerminateThread`. A thread that runs is certain to end once the call
/// returns, and its object is signaled when it has (D1106).
pub(crate) fn terminate(b: &mut NtLayer, ctx: &CallCtx, h: Handle, code: u32) -> Result<Done, NtStatus> {
    let t = if h == Handle::NULL {
        // The current thread, unless it is the last one.
        let t = b.threads.current(ctx)?;
        if b.threads.live() == 1 {
            return Err(NtStatus::CANT_TERMINATE_SELF);
        }
        t
    } else {
        thread_of(b, ctx, h, th::TERMINATE)?
    };
    if t.tid == ctx.tid {
        return Ok(Done::Reply(exit_current(b, &t, code)));
    }
    let done = Ok(Done::Reply(NtReply::Status(NtStatus::SUCCESS)));
    let mut st = t.state();
    if st.exit_code.is_some() {
        return Err(NtStatus::THREAD_IS_TERMINATING);
    }
    if st.has_run() {
        let Some(park) = st.park.clone() else { return Err(NtStatus::NOT_IMPLEMENTED) };
        if st.dying.is_some() {
            // On its way out already: the first code stays [inferred].
            return done;
        }
        st.dying = Some(code);
        control::kill(&b.engine, &t, &park, code);
        return Ok(Done::wait(park, Wanted::Killed));
    }
    drop(st);
    kill_unstarted(b, &t, code);
    done
}

/// A thread that never ran ends at its start gate with `code`.
fn kill_unstarted(b: &mut NtLayer, t: &ThreadObject, code: u32) {
    {
        let mut st = t.state();
        st.killed = true;
        st.exit_code = Some(code);
        st.end_times = Some((nt_now(), 0, 0));
        drop_apcs(&b.engine, t, &mut st);
    }
    let _ = b.engine.set_event(&t.exited);
    let _ = b.engine.set_event(&t.gate);
    b.threads.retire(t);
}

/// Handle `h` to `t` never reached the guest. If it was the one
/// host thread registration made, the runtime will not start the thread: it
/// ends before it ran, or it would keep the process alive forever.
pub(crate) fn orphaned(b: &mut NtLayer, t: &ThreadObject, h: Handle) {
    let unstarted = {
        let st = t.state();
        st.create_handle == Some(h) && !st.start_called && st.exit_code.is_none()
    };
    if unstarted && b.threads.live.contains_key(&t.tid) {
        kill_unstarted(b, t, NtStatus::ACCESS_VIOLATION.to_raw());
    }
}

/// The thread `tid`'s initial context (D792), before its handle reaches
/// the guest.
pub(crate) fn set_start_context(b: &NtLayer, tid: u32, context: &nt_types::abi::Context) {
    if let Some(t) = b.threads.all.get(&tid).and_then(Weak::upgrade) {
        t.state().start_context = Some(Box::new(*context));
    }
}

/// At the thread's start, past its gate (D792): the context it starts
/// with, if `NtSetContextThread` changed it. Taken once.
pub(crate) fn take_start_context(b: &NtLayer, tid: u32) -> Option<nt_types::abi::Context> {
    let t = b.threads.all.get(&tid).and_then(Weak::upgrade)?;
    let mut st = t.state();
    if !std::mem::replace(&mut st.context_set, false) {
        st.start_context = None;
        return None;
    }
    st.start_context.take().map(|c| *c)
}

/// The park state (D1106) and the TEB of thread `tid`, before it starts.
pub(crate) fn set_park(b: &NtLayer, tid: u32, teb: u64, park: Arc<sys::park::ParkState>) {
    if let Some(t) = b.threads.all.get(&tid).and_then(Weak::upgrade) {
        let mut st = t.state();
        st.park = Some(park);
        st.teb = teb;
    }
}

/// The thread behind `h` for `NtGetContextThread`/`NtSetContextThread`, and
/// its park state if it has passed its start gate (D1106); before that its
/// context is the one it will start with (D792). One that ended is
/// `ended`: `GetThreadContext` on a thread that exited failed with
/// `ERROR_GEN_FAILURE` (native run 48656215886, D799), which is
/// `STATUS_UNSUCCESSFUL` (native run 51756426351, D1250).
#[allow(clippy::type_complexity)]
fn context_target(
    b: &NtLayer,
    ctx: &CallCtx,
    h: Handle,
    needed: u32,
    ended: NtStatus,
) -> Result<(Arc<ThreadObject>, Option<Arc<sys::park::ParkState>>), NtStatus> {
    let t = thread_of(b, ctx, h, needed)?;
    let park = {
        let st = t.state();
        if st.exit_code.is_some() {
            return Err(ended);
        }
        match (st.has_run(), &st.park, &st.start_context) {
            (true, Some(p), _) => Some(p.clone()),
            (false, _, Some(_)) => None,
            _ => return Err(NtStatus::NOT_IMPLEMENTED),
        }
    };
    Ok((t, park))
}

/// `NtGetContextThread` on another thread: the parts `ContextFlags` names,
/// from its registers now (D1106; meaningful only while it is suspended, as
/// Microsoft documents) or from the context it will start with (D792); the
/// rest of the caller's `CONTEXT` as it was. Its debug registers need no stop
/// (D1656), and the calling thread may ask for its own. Needs
/// `THREAD_GET_CONTEXT`.
pub(crate) fn get_context(
    b: &NtLayer,
    ctx: &CallCtx,
    h: Handle,
    out: guest_mem::GuestPtr<nt_types::abi::Context>,
    given: &nt_types::abi::Context,
) -> Result<Done, NtStatus> {
    use nt_types::abi::Context;
    let (t, park) = context_target(b, ctx, h, th::GET_CONTEXT, NtStatus::UNSUCCESSFUL)?;
    let flags = given.context_flags;
    let others = Context::selects_others(flags);
    if let Some(park) = park.filter(|_| others) {
        return Ok(Done::wait(park, Wanted::Context { out, given: Box::new(*given) }));
    }
    let st = t.state();
    let mut c = *given;
    if others {
        let Some(start) = st.start_context.as_deref() else { return Err(NtStatus::NOT_IMPLEMENTED) };
        c.copy_parts(start, flags);
    }
    if Context::selects_debug_registers(flags) {
        c.set_debug_registers(st.park.as_ref().map_or([0; 6], |p| p.debug_registers().get()));
    }
    Ok(Done::Reply(NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::of(out, &c)] }))
}

/// `NtSetContextThread` on another thread: the parts `ContextFlags` names
/// replace its registers (D1106: at once in guest code, else as its system
/// call returns), or those of the context it will start with (D792). Its debug
/// registers take effect at once, wherever it is, and the calling thread sets
/// its own so; if the host refuses a breakpoint nothing changes, and the log
/// says why (D1656). Needs `THREAD_SET_CONTEXT`.
pub(crate) fn set_context(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    given: &nt_types::abi::Context,
) -> Result<Done, NtStatus> {
    use nt_types::abi::Context;
    let flags = given.context_flags;
    let ended = control::ended_for_set(flags);
    let (t, park) = context_target(b, ctx, h, th::SET_CONTEXT, ended)?;
    if park.is_some() && control::bad_context(given, flags) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if Context::selects_debug_registers(flags) {
        let park = t.state().park.clone();
        let dr = given.debug_registers();
        match park.map(|p| p.debug_registers().set(dr)) {
            Some(Ok(())) => {}
            Some(Err(e)) => {
                let (status, why) = e.report();
                let Some(why) = why else { return Err(ended) };
                b.diagnostics.message(why.as_bytes());
                return Err(status);
            }
            None if dr == [0; 6] => {}
            None => return Err(NtStatus::NOT_IMPLEMENTED),
        }
        if !Context::selects_others(flags) {
            return Ok(Done::Reply(NtReply::Status(NtStatus::SUCCESS)));
        }
    }
    let flags = Context::without_debug_registers(flags);
    if let Some(park) = park {
        return Ok(Done::wait(park, Wanted::Change { given: Box::new(*given), flags }));
    }
    let mut st = t.state();
    let Some(start) = st.start_context.as_deref_mut() else { return Err(NtStatus::NOT_IMPLEMENTED) };
    start.copy_parts(given, flags);
    st.context_set = true;
    Ok(Done::Reply(NtReply::Status(NtStatus::SUCCESS)))
}

/// `NtResumeThread` and `NtSuspendThread`. A thread that has not run guest
/// code stops at its start gate, which closes; one that runs is asked to
/// stop (D1106), and has once the call returns.
pub(crate) fn suspend_resume(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    resume: bool,
    out: Option<guest_mem::GuestPtr<u32>>,
) -> Result<Done, NtStatus> {
    let needed = if resume { th::RESUME } else { th::SUSPEND_RESUME };
    let t = thread_of(b, ctx, h, needed).or_else(|e| match e {
        // THREAD_SUSPEND_RESUME also allows resuming.
        NtStatus::ACCESS_DENIED if resume => thread_of(b, ctx, h, th::SUSPEND_RESUME),
        e => Err(e),
    })?;
    let reply = |prev| match out {
        Some(p) => NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::u32(p, prev)] },
        None => NtReply::Status(NtStatus::SUCCESS),
    };
    if resume {
        return Ok(Done::Reply(reply(resume_one(b, &t))));
    }
    Ok(match suspend_one(b, ctx.tid, &t)? {
        (prev, Some(park)) => Done::wait(park, Wanted::Suspended(reply(prev))),
        (prev, None) => Done::Reply(reply(prev)),
    })
}

/// One suspension of `t` less: the count before. Resuming a thread that ended
/// does nothing (the oracle).
pub(crate) fn resume_one(b: &NtLayer, t: &ThreadObject) -> u32 {
    let mut st = t.state();
    let prev = st.suspend;
    if st.exit_code.is_some() || st.dying.is_some() {
        return prev;
    }
    if st.suspend > 0 {
        st.suspend -= 1;
        if st.suspend == 0 && !st.running {
            st.running = true;
            drop(st);
            let _ = b.engine.set_event(&t.gate);
        } else if let (0, Some(park)) = (st.suspend, &st.park) {
            control::resume(&b.engine, t, park);
        }
    }
    prev
}

/// One suspension of `t` more, by thread `by`: the count before, and the park
/// state to wait on without the NT-layer lock. Suspending a thread that ended
/// fails.
pub(crate) fn suspend_one(
    b: &NtLayer,
    by: u32,
    t: &ThreadObject,
) -> Result<(u32, Option<Arc<sys::park::ParkState>>), NtStatus> {
    let mut st = t.state();
    let prev = st.suspend;
    if st.exit_code.is_some() || st.dying.is_some() {
        return Err(NtStatus::THREAD_IS_TERMINATING);
    }
    let ran = st.has_run();
    if ran && st.park.is_none() {
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    if st.suspend >= MAX_SUSPEND {
        return Err(NtStatus::SUSPEND_COUNT_EXCEEDED);
    }
    st.suspend += 1;
    if let (true, Some(park)) = (ran, st.park.clone()) {
        let by_itself = t.tid == by;
        if prev == 0 {
            control::suspend(&b.engine, t, &park, by_itself);
        }
        if !by_itself {
            return Ok((prev, Some(park)));
        }
    } else if std::mem::replace(&mut st.running, false) {
        let _ = b.engine.reset_event(&t.gate);
    }
    Ok((prev, None))
}

/// `NtOpenThread`, by client id.
pub(crate) fn open(
    b: &mut NtLayer,
    handle_out: guest_mem::GuestPtr<Handle>,
    access: u32,
    object: &ObjectAttributes,
    client_id: Option<(u64, u64)>,
) -> Result<NtReply, NtStatus> {
    if object.attributes & !OBJ_VALID_ATTRIBUTES != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let (Some((pid, tid)), None) = (client_id, object.name.as_ref()) else {
        return Err(NtStatus::INVALID_PARAMETER_MIX);
    };
    if pid != 0 && pid != b.process_id {
        // A debuggee's thread is opened by [`crate::debug::open_thread`].
        return Err(NtStatus::INVALID_CID);
    }
    let t = u32::try_from(tid)
        .ok()
        .and_then(|tid| b.threads.all.get(&tid))
        .and_then(Weak::upgrade)
        .ok_or(NtStatus::INVALID_CID)?;
    let entry = Entry {
        object: Object::Thread(t),
        access: Access(th::with_implied(th::MAPPING.map(access))),
        inherit: object.attributes & OBJ_INHERIT != 0,
        protect: false,
    };
    let handle = b.handles.insert_entry(entry)?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// `NtGetNextThread` (D989): the live threads of the current process in
/// creation order (thread ids rise with creation), from the first or from
/// the one after `thread`. As Windows 26100 answered in native run
/// 50495258775: any `Flags` is `STATUS_INVALID_PARAMETER` (1 too: no
/// backward walk), a thread handle as the process is
/// `STATUS_OBJECT_TYPE_MISMATCH`, `-2` as the start thread is the caller,
/// and the walk's end, or an access that maps to nothing, is
/// `STATUS_NO_MORE_ENTRIES`. A child's threads are not walked
/// (`STATUS_NOT_SUPPORTED`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn get_next(
    b: &mut NtLayer,
    ctx: &CallCtx,
    process: Handle,
    thread: Handle,
    access: u32,
    attributes: u32,
    flags: u32,
    handle_out: guest_mem::GuestPtr<Handle>,
) -> Result<NtReply, NtStatus> {
    if flags != 0 || attributes & !OBJ_VALID_ATTRIBUTES != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    match crate::process::process_of(b, process, nt_types::sync::process::QUERY_INFORMATION)? {
        crate::process::Proc::Current => {}
        crate::process::Proc::Child(_) => return Err(NtStatus::NOT_SUPPORTED),
    }
    let after = if thread == Handle::NULL { None } else { Some(thread_of(b, ctx, thread, 0)?.tid) };
    let access = th::with_implied(th::MAPPING.map(access));
    if access == 0 {
        return Err(NtStatus::NO_MORE_ENTRIES);
    }
    let next = match after {
        None => b.threads.live.values().next(),
        Some(tid) => b.threads.live.range(tid + 1..).map(|(_, t)| t).next(),
    };
    let Some(t) = next.cloned() else { return Err(NtStatus::NO_MORE_ENTRIES) };
    let entry = Entry {
        object: Object::Thread(t),
        access: Access(access),
        inherit: attributes & OBJ_INHERIT != 0,
        protect: false,
    };
    let handle = b.handles.insert_entry(entry)?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// The dynamic priority a base-priority increment gives.
fn priority_of(increment: i32) -> i32 {
    match increment {
        i if i >= th::SATURATION => 15,
        i if i <= -th::SATURATION => 1,
        i => th::PROCESS_BASE_PRIORITY + i,
    }
}

/// `NtQueryInformationThread` of `t`, for a length that the class takes and
/// with the rights it needs ([`crate::classes`], D1645).
pub(crate) fn query(
    b: &mut NtLayer,
    ctx: &CallCtx,
    t: &ThreadObject,
    class: u32,
    place: Place,
) -> Result<Data, NtStatus> {
    let last = b.threads.live() == 1 && b.threads.live.contains_key(&t.tid);
    let st = t.state();
    let priority = priority_of(st.priority);
    Ok(match class {
        th::BASIC_INFORMATION => to_bytes(&ThreadBasicInformation {
            exit_status: st.exit_code.unwrap_or(NtStatus::PENDING.to_raw()),
            teb_base_address: st.teb,
            client_id: ClientId { unique_process: b.process_id, unique_thread: t.tid as u64 },
            affinity_mask: st.affinity,
            priority,
            base_priority: st.priority,
            ..Default::default()
        })
        .into(),
        th::QUERY_SET_WIN32_START_ADDRESS => st.start_address.to_le_bytes().to_vec().into(),
        // ThreadPerformanceCount: always 0 (phnt).
        11 => vec![0; 8].into(),
        th::AM_I_LAST_THREAD => u32::from(last).into(),
        th::PRIORITY_BOOST => u32::from(st.boost_disabled).into(),
        // ThreadBreakOnTermination: no thread is critical.
        th::IS_IO_PENDING | 18 => 0.into(),
        th::IS_TERMINATED => u32::from(st.exit_code.is_some()).into(),
        th::SUSPEND_COUNT => st.suspend.into(),
        th::HIDE_FROM_DEBUGGER_CLASS => vec![st.hidden as u8].into(),
        th::TIMES => to_bytes(&thread_times(b, ctx, t, &st)).into(),
        th::CYCLE_TIME => b.cycles.information(b, cpu_ns(ctx, t, &st)).into(),
        th::SELECTED_CPU_SETS => crate::cpu_sets::set_mask(st.cpu_sets, place.length),
        // ThreadEffectivePagePriority is what was set.
        th::PAGE_PRIORITY | 55 => st.memory_priority.unwrap_or(MEMORY_PRIORITY_NORMAL).into(),
        // ThreadIoPriority and ThreadEffectiveIoPriority: normal, which
        // nothing changes.
        22 | 54 => crate::procinfo::IO_PRIORITY_NORMAL.into(),
        // ThreadActualBasePriority.
        25 => (priority as u32).into(),
        // ThreadGroupInformation and ThreadActualGroupAffinity: group 0.
        30 | 41 => to_bytes(&GroupAffinity { mask: st.affinity, ..GroupAffinity::default() }).into(),
        // ThreadCounterProfiling and ThreadCpuAccountingInformation: off.
        32 => vec![0].into(),
        34 => vec![0].into(),
        // ThreadIdealProcessorEx: its PROCESSOR_NUMBER.
        33 => to_bytes(&ProcessorNumber { number: st.ideal as u8, ..ProcessorNumber::default() }).into(),
        // ThreadSystemThreadInformation, as the process list has it.
        40 => {
            let times = thread_times(b, ctx, t, &st);
            to_bytes(&SystemThreadInformation {
                kernel_time: times.kernel_time as u64,
                user_time: times.user_time as u64,
                create_time: times.create_time as u64,
                ..crate::info::thread(b.process_id as u32, (t.tid, priority, st.start_address))
            })
            .into()
        }
        // minwine has no arbitrary-code guard, so no thread has an
        // exemption from one; nothing sets ThreadExplicitCaseSensitivity;
        // ThreadSubsystemInformation is Win32.
        th::DYNAMIC_CODE_POLICY | 43 | 45 => 0.into(),
        th::NAME_INFORMATION => {
            // THREAD_NAME_INFORMATION: a UNICODE_STRING, then the text (no
            // NUL).
            let at = place.buffer + UnicodeString::SIZE as u64;
            let mut v = to_bytes(&crate::objects::self_relative(st.name.len(), at, 0, true));
            v.extend(crate::objects::utf16_le(&st.name));
            Data::whole(v, place.length, NtStatus::BUFFER_TOO_SMALL)
        }
        _ => return Err(NtStatus::NOT_IMPLEMENTED),
    })
}

/// The current NT system time (100 ns units since 1601).
pub(crate) fn nt_now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    nt_types::sync::UNIX_EPOCH_AS_NT as u64 + (since.as_nanos() / 100) as u64
}

/// `ThreadTimes` (D907): the creation time (the process's for the main
/// thread), the exit time once it ended, and the kernel and user time of
/// its host thread: read from the host while it runs, kept at its end. A
/// thread that has not started has run for no time.
fn thread_times(b: &NtLayer, ctx: &CallCtx, t: &ThreadObject, st: &ThreadState) -> KernelUserTimes {
    let create_time = if st.create_time == 0 { b.create_time } else { st.create_time };
    let (exit_time, kernel, user) = match st.end_times {
        Some(e) => e,
        None => {
            let host = if t.tid == ctx.tid { sys::thread::gettid() } else { st.host_tid };
            let (user, kernel) = if host == 0 { (0, 0) } else { sys::process::thread_times(host).unwrap_or((0, 0)) };
            (0, kernel, user)
        }
    };
    KernelUserTimes {
        create_time: create_time as i64,
        exit_time: exit_time as i64,
        kernel_time: kernel as i64,
        user_time: user as i64,
    }
}

/// The CPU time of a thread's host thread in nanoseconds (D1107), as
/// [`thread_times`] finds it: 0 before it started, kept at its end.
fn cpu_ns(ctx: &CallCtx, t: &ThreadObject, st: &ThreadState) -> u64 {
    match st.end_times {
        Some(_) => st.end_cpu_ns,
        None if t.tid == ctx.tid => sys::cputime::this_thread_ns(),
        None if st.host_tid == 0 => 0,
        None => sys::cputime::thread_ns(st.host_tid).unwrap_or(0),
    }
}

/// `NtSetInformationThread(ThreadZeroTlsCell)`, which `TlsFree` calls: a
/// `ULONG` cell becomes 0 in every thread of the process. Microsoft documents
/// only the class's name; the calling thread as the one valid target, success
/// for a cell nobody has and the statuses are native run 51756426351's (D1216,
/// D1252).
fn zero_tls_cell(b: &NtLayer, ctx: &CallCtx, h: Handle, data: &[u8]) -> Result<NtStatus, NtStatus> {
    if data.len() != 4 {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    let cell = u32::read_from(data).unwrap_or(u32::MAX);
    if thread_of(b, ctx, h, th::SET_INFORMATION)?.tid != ctx.tid {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if cell >= TLS_CELLS {
        return Ok(NtStatus::SUCCESS);
    }
    b.tls_cells.as_ref().ok_or(NtStatus::NOT_IMPLEMENTED)?.zero(cell)?;
    Ok(NtStatus::SUCCESS)
}

/// `NtSetInformationThread`. The status of `ThreadIdealProcessor` is the
/// previous ideal processor, as on Windows.
pub(crate) fn set(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    class: u32,
    data: &[u8],
    name: Option<&[u16]>,
) -> Result<NtStatus, NtStatus> {
    if class == th::IMPERSONATION_TOKEN {
        // D909: a token handle, NULL to end the impersonation (Learn's
        // `SetThreadToken`); the thread needs `THREAD_SET_THREAD_TOKEN`.
        if data.len() != 8 {
            return Err(NtStatus::INFO_LENGTH_MISMATCH);
        }
        let t = thread_of(b, ctx, h, th::SET_THREAD_TOKEN)?;
        let token = Handle(u64::read_from(data).unwrap_or(0));
        let token = if token.0 == 0 { None } else { Some(crate::tokens::to_impersonate(b, token)?) };
        t.state().impersonation = token;
        return Ok(NtStatus::SUCCESS);
    }
    if class == th::ZERO_TLS_CELL {
        return zero_tls_cell(b, ctx, h, data);
    }
    let (size, needed) = match class {
        th::PRIORITY | th::BASE_PRIORITY | th::IDEAL_PROCESSOR | th::PRIORITY_BOOST => (4, th::SET_INFORMATION),
        th::AFFINITY_MASK | th::QUERY_SET_WIN32_START_ADDRESS => (8, th::SET_INFORMATION),
        th::HIDE_FROM_DEBUGGER_CLASS => (0, th::SET_INFORMATION),
        th::NAME_INFORMATION => (16, th::SET_LIMITED_INFORMATION),
        th::SELECTED_CPU_SETS => (8, th::SET_LIMITED_INFORMATION),
        th::PAGE_PRIORITY => (4, th::SET_INFORMATION),
        c if c < th::MAX_CLASS => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    if data.len() != size {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    let t = thread_of(b, ctx, h, needed)?;
    let processors = b.system.number_of_processors;
    let mut st = t.state();
    // Each class's value at 0: a ULONG or KPRIORITY, or a KAFFINITY or
    // address (`size` bytes, checked above).
    let u32_value = || u32::read_from(data).unwrap_or(0);
    let u64_value = || u64::read_from(data).unwrap_or(0);
    match class {
        th::PRIORITY => match u32_value() as i32 {
            p @ 1..=15 => st.priority = p - th::PROCESS_BASE_PRIORITY,
            16..=31 => return Err(NtStatus::PRIVILEGE_NOT_HELD),
            _ => return Err(NtStatus::INVALID_PARAMETER),
        },
        th::BASE_PRIORITY => match u32_value() as i32 {
            p if (-2..=2).contains(&p) || p.abs() == th::SATURATION => st.priority = p,
            _ => return Err(NtStatus::INVALID_PARAMETER),
        },
        th::AFFINITY_MASK => {
            // Processors the process lacks are dropped; a mask with none
            // of its processors fails (D1018).
            let m = u64_value() & process_affinity(processors);
            if m == 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            st.affinity = m;
        }
        th::QUERY_SET_WIN32_START_ADDRESS => st.start_address = u64_value(),
        th::IDEAL_PROCESSOR => {
            let n = u32_value();
            let prev = st.ideal;
            // MAXIMUM_PROCESSORS only asks for the current value.
            if n != 64 {
                if n >= processors {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                st.ideal = n;
            }
            return Ok(NtStatus(prev));
        }
        th::PRIORITY_BOOST => st.boost_disabled = u32_value() != 0,
        th::HIDE_FROM_DEBUGGER_CLASS => st.hidden = true,
        th::SELECTED_CPU_SETS => {
            // 0 clears the selection; a processor there is not has no set.
            let m = u64_value();
            if m & !process_affinity(processors) != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            st.cpu_sets = m;
        }
        th::PAGE_PRIORITY => match u32_value() {
            p @ MEMORY_PRIORITY_VERY_LOW..=MEMORY_PRIORITY_NORMAL => st.memory_priority = Some(p),
            _ => return Err(NtStatus::INVALID_PARAMETER),
        },
        _ => st.name = name.ok_or(NtStatus::INVALID_PARAMETER)?.to_vec(),
    }
    Ok(NtStatus::SUCCESS)
}
