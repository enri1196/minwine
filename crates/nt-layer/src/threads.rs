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
//!   Another thread can be terminated or suspended only before it runs
//!   guest code; one that runs gets `STATUS_NOT_IMPLEMENTED` (plan §1).
//! - The transitional ring path alone enables legacy slots and the private
//!   wire calls. A retired slot is reused only once the gateway says it is free
//!   ([`Threads::set_slot_check`]: the ring checks that the old thread has
//!   let go of it), with its counters reset.
//! - Priority, affinity, ideal processor, priority boost and the
//!   description are recorded and reported back, never applied to the host
//!   (D75).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use nt_abi::{NtReply, ObjectAttributes, Output};
use nt_types::file::{OBJ_INHERIT, OBJ_VALID_ATTRIBUTES};
use nt_types::sync::thread::{self as th, basic_information as tbi};
use nt_types::{Handle, NtStatus};

use crate::handles::Entry;
use crate::sync::{Engine, SyncBackend, SyncObject};
use crate::{Access, CallCtx, NtLayer, Object, ThreadRegistration};

/// Thread slots: the ring's (D64).
pub const SLOTS: u32 = sys::ring::SLOTS;

/// `MAXIMUM_SUSPEND_COUNT`.
const MAX_SUSPEND: u32 = 0x7F;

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
    /// `MinwineThreadStart` has been called.
    start_called: bool,
    /// The start gate is open: the thread runs (or will, without blocking).
    running: bool,
    /// Terminated before it ever ran.
    killed: bool,
    suspend: u32,
    /// The base-priority increment: -2..=2, or ±16 (saturation).
    priority: i32,
    affinity: u64,
    ideal: u32,
    boost_disabled: bool,
    hidden: bool,
    name: Vec<u16>,
    start_address: u64,
    /// The handle `MinwineCreateThread` returned, until the thread starts.
    create_handle: Option<Handle>,
}

impl ThreadState {
    /// The thread runs guest code: it has passed its open start gate.
    fn has_run(&self) -> bool {
        self.start_called && self.running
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

    /// The TEB its `MinwineThreadStart` reported (0 before).
    pub fn teb(&self) -> u64 {
        self.state().teb
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Free,
    Used,
    /// Its thread exited; reusable once the gateway agrees.
    Retired,
}

/// Is a retired slot free to reuse?
pub type SlotCheck = Box<dyn Fn(u32) -> bool + Send>;

/// The threads of the process.
pub struct Threads {
    /// Threads that have not exited.
    live: BTreeMap<u32, Arc<ThreadObject>>,
    /// Every thread whose object still exists, for `NtOpenThread`.
    all: BTreeMap<u32, Weak<ThreadObject>>,
    slots: Vec<Slot>,
    /// Transitional ring allocation only. Empty on the slot-free path.
    slot_ids: BTreeMap<u32, u32>,
    /// Slots assigned since the gateway last looked: (slot, thread id).
    new: Vec<(u32, u32)>,
    check: Option<SlotCheck>,
}

impl std::fmt::Debug for Threads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Threads").field("live", &self.live.keys()).field("slots", &self.slots).finish_non_exhaustive()
    }
}

impl Threads {
    /// The main thread `tid`, running. No transport allocation (D93).
    pub(crate) fn new(e: &Engine, tid: u32, affinity: u64) -> Threads {
        let main = ThreadObject::new(e, tid, false, affinity).expect("a fresh engine");
        let mut t = Threads {
            live: BTreeMap::new(),
            all: BTreeMap::new(),
            slots: Vec::new(),
            slot_ids: BTreeMap::new(),
            new: Vec::new(),
            check: None,
        };
        t.all.insert(tid, Arc::downgrade(&main));
        t.live.insert(tid, main);
        t
    }

    /// Temporary ring comparison setup, before any worker registration.
    /// The direct runtime never enables this allocator.
    pub fn enable_legacy_slots(&mut self) {
        assert!(self.slots.is_empty() && self.live.len() == 1);
        self.slots = vec![Slot::Free; SLOTS as usize];
        self.slots[0] = Slot::Used;
        self.slot_ids.insert(*self.live.keys().next().expect("the main thread"), 0);
    }

    /// How the gateway tells whether a retired slot is free again (the
    /// ring: the old thread has released it). Without one, a retired slot
    /// is free at once.
    pub fn set_slot_check(&mut self, check: SlotCheck) {
        self.check = Some(check);
    }

    /// The slots assigned since the last call, for the ring server to
    /// start their workers: (slot, thread id).
    pub fn take_new(&mut self) -> Vec<(u32, u32)> {
        std::mem::take(&mut self.new)
    }

    /// Threads that have not exited.
    pub fn live(&self) -> usize {
        self.live.len()
    }

    fn alloc_slot(&mut self) -> Result<Option<u32>, NtStatus> {
        if self.slots.is_empty() {
            return Ok(None);
        }
        for (i, s) in self.slots.iter_mut().enumerate() {
            let free = match *s {
                Slot::Free => true,
                Slot::Retired => self.check.as_ref().is_none_or(|c| c(i as u32)),
                Slot::Used => false,
            };
            if free {
                *s = Slot::Used;
                return Ok(Some(i as u32));
            }
        }
        Err(NtStatus::INSUFFICIENT_RESOURCES)
    }

    /// The calling thread.
    pub(crate) fn current(&self, ctx: &CallCtx) -> Result<Arc<ThreadObject>, NtStatus> {
        self.live.get(&ctx.tid).cloned().ok_or(NtStatus::THREAD_IS_TERMINATING)
    }

    /// Thread `tid` has exited: it is no longer live and its slot retires.
    fn retire(&mut self, t: &ThreadObject) {
        self.live.remove(&t.tid);
        if let Some(slot) = self.slot_ids.remove(&t.tid) {
            let s = &mut self.slots[slot as usize];
            *s = Slot::Retired;
        }
        self.all.retain(|_, w| w.strong_count() > 0);
    }
}

/// The affinity mask of the process: one bit per processor.
pub(crate) fn process_affinity(processors: u32) -> u64 {
    if processors >= 64 { u64::MAX } else { (1u64 << processors.max(1)) - 1 }
}

/// The thread behind `h` (`-2` is the caller), with `needed` access.
fn thread_of(b: &NtLayer, ctx: &CallCtx, h: Handle, needed: u32) -> Result<Arc<ThreadObject>, NtStatus> {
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

/// `MinwineCreateThread`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn create(
    b: &mut NtLayer,
    handle_out: guest_mem::GuestPtr<Handle>,
    access: u32,
    attributes: u32,
    flags: u32,
    start_address: u64,
    info_out: guest_mem::GuestPtr<u8>,
) -> Result<NtReply, NtStatus> {
    let r = register(b, access, attributes, flags, start_address)?;
    // Only the legacy wire reply contains a slot. Direct setup never reads it.
    let slot = b.threads.slot_ids.get(&r.tid).copied().unwrap_or(0);
    let mut info = (r.tid as u64).to_le_bytes().to_vec();
    info.extend(slot.to_le_bytes());
    info.extend([0; 4]);
    let extra = vec![Output::new(info_out.addr(), info)];
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle: r.handle, handle_out, extra })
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
    let slot = b.threads.alloc_slot()?;
    let made = (|| {
        let tid = u32::try_from(b.client_ids.allocate()?).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        let affinity = process_affinity(b.system.number_of_processors);
        let t = ThreadObject::new(&b.engine, tid, flags & th::CREATE_SUSPENDED != 0, affinity)?;
        t.state().start_address = start_address;
        t.state().hidden = flags & th::HIDE_FROM_DEBUGGER != 0;
        let granted = th::with_implied(th::MAPPING.map(access));
        let entry = Entry {
            object: Object::Thread(t.clone()),
            access: Access(granted),
            inherit: attributes & OBJ_INHERIT != 0,
            protect: false,
        };
        let handle = b.handles.insert_entry(entry)?;
        t.state().create_handle = Some(handle);
        Ok((t, handle))
    })();
    let (t, handle) = match made {
        Ok(v) => v,
        Err(s) => {
            if let Some(slot) = slot {
                b.threads.slots[slot as usize] = Slot::Free;
            }
            return Err(s);
        }
    };
    b.threads.all.insert(t.tid, Arc::downgrade(&t));
    b.threads.live.insert(t.tid, t.clone());
    if let Some(slot) = slot {
        b.threads.slot_ids.insert(t.tid, slot);
        b.threads.new.push((slot, t.tid));
    }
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

/// A thread waiting at its start gate (`MinwineThreadStart`), outside the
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

/// `MinwineThreadStart(Teb)`: accepted once per thread.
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
    }
    Ok(StartOp { engine: b.engine.clone(), thread: t })
}

/// The calling thread ends with `code` (D71).
fn exit_current(b: &mut NtLayer, t: &Arc<ThreadObject>, code: u32) -> NtReply {
    t.state().exit_code = Some(code);
    let _ = b.engine.set_event(&t.exited);
    b.engine.abandon(t.tid);
    b.threads.retire(t);
    if b.threads.live.is_empty() {
        // The last thread: the process ends with its code.
        let code = sys::terminal::select(sys::terminal::Kind::Guest, code);
        b.exit_status = Some(code);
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
        t.state().exit_code = Some(code);
        let _ = b.engine.set_event(&t.exited);
        b.engine.abandon(t.tid);
        b.threads.retire(&t);
    }
}

/// `NtTerminateThread`.
pub(crate) fn terminate(b: &mut NtLayer, ctx: &CallCtx, h: Handle, code: u32) -> Result<NtReply, NtStatus> {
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
        return Ok(exit_current(b, &t, code));
    }
    let st = t.state();
    if st.exit_code.is_some() {
        return Err(NtStatus::THREAD_IS_TERMINATING);
    }
    if st.has_run() {
        // Ending a thread that runs guest code is a non-goal (plan §1).
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    drop(st);
    kill_unstarted(b, &t, code);
    Ok(NtReply::Status(NtStatus::SUCCESS))
}

/// A thread that never ran ends at its start gate with `code`.
fn kill_unstarted(b: &mut NtLayer, t: &ThreadObject, code: u32) {
    {
        let mut st = t.state();
        st.killed = true;
        st.exit_code = Some(code);
    }
    let _ = b.engine.set_event(&t.exited);
    let _ = b.engine.set_event(&t.gate);
    b.threads.retire(t);
}

/// Handle `h` to `t` never reached the guest. If it was the one
/// `MinwineCreateThread` made, the runtime will not start the thread: it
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

/// `NtResumeThread` and `NtSuspendThread`. Only a thread that has not run
/// guest code yet can be suspended (plan §1): its start gate closes.
pub(crate) fn suspend_resume(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    resume: bool,
    out: Option<guest_mem::GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let needed = if resume { th::RESUME } else { th::SUSPEND_RESUME };
    let t = thread_of(b, ctx, h, needed).or_else(|e| match e {
        // THREAD_SUSPEND_RESUME also allows resuming.
        NtStatus::ACCESS_DENIED if resume => thread_of(b, ctx, h, th::SUSPEND_RESUME),
        e => Err(e),
    })?;
    let mut st = t.state();
    // Resuming a thread that ended does nothing (the oracle); suspending
    // one fails.
    if st.exit_code.is_some() && !resume {
        return Err(NtStatus::THREAD_IS_TERMINATING);
    }
    let prev = st.suspend;
    if st.exit_code.is_some() {
        return Ok(match out {
            Some(p) => NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::u32(p, prev)] },
            None => NtReply::Status(NtStatus::SUCCESS),
        });
    }
    if resume {
        if st.suspend > 0 {
            st.suspend -= 1;
            if st.suspend == 0 && !st.running {
                st.running = true;
                drop(st);
                let _ = b.engine.set_event(&t.gate);
            }
        }
    } else {
        if st.has_run() {
            return Err(NtStatus::NOT_IMPLEMENTED);
        }
        if st.suspend >= MAX_SUSPEND {
            return Err(NtStatus::SUSPEND_COUNT_EXCEEDED);
        }
        st.suspend += 1;
        if std::mem::replace(&mut st.running, false) {
            let _ = b.engine.reset_event(&t.gate);
        }
    }
    Ok(match out {
        Some(p) => NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::u32(p, prev)] },
        None => NtReply::Status(NtStatus::SUCCESS),
    })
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

/// The dynamic priority a base-priority increment gives.
fn priority_of(increment: i32) -> i32 {
    match increment {
        i if i >= th::SATURATION => 15,
        i if i <= -th::SATURATION => 1,
        i => th::PROCESS_BASE_PRIORITY + i,
    }
}

/// `NtQueryInformationThread`: the data for the buffer, and the status
/// (`STATUS_BUFFER_TOO_SMALL` with the needed length for a short name
/// buffer).
pub(crate) fn query(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    class: u32,
    length: u32,
    buffer: u64,
) -> Result<(NtStatus, Vec<u8>, u32), NtStatus> {
    let (size, needed) = match class {
        th::BASIC_INFORMATION => (tbi::SIZE, th::QUERY_LIMITED_INFORMATION),
        th::QUERY_SET_WIN32_START_ADDRESS => (8, th::QUERY_INFORMATION),
        th::AM_I_LAST_THREAD | th::PRIORITY_BOOST | th::IS_IO_PENDING | th::IS_TERMINATED | th::SUSPEND_COUNT => {
            (4, th::QUERY_LIMITED_INFORMATION)
        }
        th::HIDE_FROM_DEBUGGER_CLASS => (1, th::QUERY_INFORMATION),
        th::NAME_INFORMATION => (0, th::QUERY_LIMITED_INFORMATION),
        c if c < th::MAX_CLASS => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    if class != th::NAME_INFORMATION && length as usize != size {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(if size == 1 { 1 } else { 4 }) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let t = thread_of(b, ctx, h, needed)?;
    let last = b.threads.live() == 1 && b.threads.live.contains_key(&t.tid);
    let st = t.state();
    let u32_data = |v: u32| v.to_le_bytes().to_vec();
    let data = match class {
        th::BASIC_INFORMATION => {
            let mut v = vec![0u8; tbi::SIZE];
            let exit = st.exit_code.unwrap_or(NtStatus::PENDING.to_raw());
            v[tbi::EXIT_STATUS..tbi::EXIT_STATUS + 4].copy_from_slice(&exit.to_le_bytes());
            v[tbi::TEB_BASE_ADDRESS..tbi::TEB_BASE_ADDRESS + 8].copy_from_slice(&st.teb.to_le_bytes());
            v[tbi::CLIENT_ID..tbi::CLIENT_ID + 8].copy_from_slice(&b.process_id.to_le_bytes());
            v[tbi::CLIENT_ID + 8..tbi::CLIENT_ID + 16].copy_from_slice(&(t.tid as u64).to_le_bytes());
            v[tbi::AFFINITY_MASK..tbi::AFFINITY_MASK + 8].copy_from_slice(&st.affinity.to_le_bytes());
            v[tbi::PRIORITY..tbi::PRIORITY + 4].copy_from_slice(&priority_of(st.priority).to_le_bytes());
            v[tbi::BASE_PRIORITY..tbi::BASE_PRIORITY + 4].copy_from_slice(&st.priority.to_le_bytes());
            v
        }
        th::QUERY_SET_WIN32_START_ADDRESS => st.start_address.to_le_bytes().to_vec(),
        th::AM_I_LAST_THREAD => u32_data(last as u32),
        th::PRIORITY_BOOST => u32_data(st.boost_disabled as u32),
        th::IS_IO_PENDING => u32_data(0),
        th::IS_TERMINATED => u32_data(st.exit_code.is_some() as u32),
        th::SUSPEND_COUNT => u32_data(st.suspend),
        th::HIDE_FROM_DEBUGGER_CLASS => vec![st.hidden as u8],
        _ => {
            // THREAD_NAME_INFORMATION: a UNICODE_STRING, then the text.
            let units: Vec<u8> = st.name.iter().flat_map(|u| u.to_le_bytes()).collect();
            let needed_len = (16 + units.len()) as u32;
            if length < needed_len {
                return Ok((NtStatus::BUFFER_TOO_SMALL, Vec::new(), needed_len));
            }
            let mut v = vec![0u8; 16];
            v[0..2].copy_from_slice(&(units.len() as u16).to_le_bytes());
            v[2..4].copy_from_slice(&(units.len() as u16).to_le_bytes());
            if !units.is_empty() {
                v[8..16].copy_from_slice(&(buffer + 16).to_le_bytes());
            }
            v.extend(units);
            v
        }
    };
    let n = data.len() as u32;
    Ok((NtStatus::SUCCESS, data, n))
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
    let (size, needed) = match class {
        th::PRIORITY | th::BASE_PRIORITY | th::IDEAL_PROCESSOR | th::PRIORITY_BOOST => (4, th::SET_INFORMATION),
        th::AFFINITY_MASK | th::QUERY_SET_WIN32_START_ADDRESS => (8, th::SET_INFORMATION),
        th::HIDE_FROM_DEBUGGER_CLASS => (0, th::SET_INFORMATION),
        th::NAME_INFORMATION => (16, th::SET_LIMITED_INFORMATION),
        // Zeroing a TLS cell in every thread is done in the guest (D75).
        c if c < th::MAX_CLASS => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    if data.len() != size {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    let t = thread_of(b, ctx, h, needed)?;
    let processors = b.system.number_of_processors;
    let mut st = t.state();
    let u32_at = || u32::from_le_bytes(data[..4].try_into().unwrap_or([0; 4]));
    let u64_at = || u64::from_le_bytes(data[..8].try_into().unwrap_or([0; 8]));
    match class {
        th::PRIORITY => match u32_at() as i32 {
            p @ 1..=15 => st.priority = p - th::PROCESS_BASE_PRIORITY,
            16..=31 => return Err(NtStatus::PRIVILEGE_NOT_HELD),
            _ => return Err(NtStatus::INVALID_PARAMETER),
        },
        th::BASE_PRIORITY => match u32_at() as i32 {
            p if (-2..=2).contains(&p) || p.abs() == th::SATURATION => st.priority = p,
            _ => return Err(NtStatus::INVALID_PARAMETER),
        },
        th::AFFINITY_MASK => {
            let m = u64_at();
            if m == 0 || m & !process_affinity(processors) != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            st.affinity = m;
        }
        th::QUERY_SET_WIN32_START_ADDRESS => st.start_address = u64_at(),
        th::IDEAL_PROCESSOR => {
            let n = u32_at();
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
        th::PRIORITY_BOOST => st.boost_disabled = u32_at() != 0,
        th::HIDE_FROM_DEBUGGER_CLASS => st.hidden = true,
        _ => st.name = name.ok_or(NtStatus::INVALID_PARAMETER)?.to_vec(),
    }
    Ok(NtStatus::SUCCESS)
}
