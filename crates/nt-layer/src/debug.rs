//! Debug objects (D1326): the debugger's side.
//!
//! - A debug object listens for its debuggees ([`wire`]). Each comes over a
//!   connection of its own ([`link`]), whose thread puts its events in the
//!   object's queue; the event of the object is set while one can be taken.
//! - `NtWaitForDebugEvent` takes the first event of a debuggee that has none
//!   to be continued, `NtDebugContinue` answers it.
//! - What a debugger does to a debuggee's threads goes over the connection
//!   ([`threads`]), and is done there as for one of its own ([`serve`]).
//! - A debugger that ends, or closes its object, ends the connections: the
//!   debuggee then ends or goes on, by the flag it was given last.

use std::os::unix::net::UnixListener;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use guest_mem::GuestPtr;
use nt_abi::debug::DebugRequest;
use nt_abi::{CreateFile, NtReply, ObjectAttributes, Output};
use nt_types::debug::{self as dbg, WaitStateChange, info, state};
use nt_types::file::{access as acc, disposition, options as opt, share};
use nt_types::sync::process as pr;
use nt_types::{Handle, NtStatus};

pub mod link;
pub mod serve;
mod threads;
pub mod wire;

use link::{Link, lock};
use wire::{Message, op};

use crate::base::{BaseObject, check_attributes, reply};
use crate::family::{DebuggerPlace, MemberRef};
use crate::process::{Proc, process_of};
use crate::sync::{Engine, SyncBackend, SyncObject, Timeout};
use crate::waits::{WaitOp, new_entry, timeout};
use crate::{Blocking, CallCtx, Finish, Handled, NtLayer, Object, Unblocked};

pub(crate) use threads::{intercept, open_thread};

/// How long a running process has to come to its debugger.
const COME: Duration = Duration::from_secs(10);

#[derive(Debug)]
struct Event {
    link: Arc<Link>,
    message: Message,
    /// Taken by a wait, and not continued yet.
    taken: bool,
    /// The debuggee waits for another event's answer, not this one's.
    first_of_two: bool,
}

#[derive(Debug, Default)]
struct State {
    /// Where the debuggees come to, once one is expected.
    listening: Option<(Arc<UnixListener>, DebuggerPlace)>,
    links: Vec<Arc<Link>>,
    events: Vec<Event>,
    /// The debuggees end with the object.
    kill: bool,
    closed: bool,
}

impl State {
    /// The event a wait takes: the first of a debuggee none of whose events
    /// is still to be continued.
    fn next(&self) -> Option<usize> {
        let stopped = |l: &Arc<Link>| self.events.iter().any(|e| e.taken && Arc::ptr_eq(&e.link, l));
        self.events.iter().position(|e| !e.taken && !stopped(&e.link))
    }
}

/// A debug object.
#[derive(Debug)]
pub struct DebugObject {
    engine: Engine,
    /// It is a 32-bit process's.
    narrow: bool,
    /// Set while there is an event to take.
    pub ready: SyncObject,
    state: Mutex<State>,
    /// A debuggee has come.
    came: Condvar,
}

impl DebugObject {
    pub fn new(engine: &Engine, kill: bool, narrow: bool) -> Result<DebugObject, NtStatus> {
        let ready = engine.create_event(true, false).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        let state = Mutex::new(State { kill, ..State::default() });
        Ok(DebugObject { engine: engine.clone(), narrow, ready, state, came: Condvar::new() })
    }

    /// Where a debuggee of this object, debugged by process `pid`, comes to.
    pub fn place(self: &Arc<DebugObject>, pid: u32) -> Result<DebuggerPlace, NtStatus> {
        let mut s = lock(&self.state);
        if s.closed {
            return Err(NtStatus::DEBUGGER_INACTIVE);
        }
        if let Some((_, p)) = &s.listening {
            return Ok(*p);
        }
        let failed = |_| NtStatus::INSUFFICIENT_RESOURCES;
        let (listener, place) = wire::listen(pid).map_err(failed)?;
        let listener = Arc::new(listener);
        let (object, l) = (self.clone(), listener.clone());
        std::thread::Builder::new()
            .name("minwine-debug".into())
            .spawn(move || {
                while let Some(conn) = wire::accept(&l) {
                    let o = object.clone();
                    let serve = move || Link::serve(&o, conn, place.nonce);
                    // Without a thread the connection ends here.
                    let _ = std::thread::Builder::new().name("minwine-debuggee".into()).spawn(serve);
                }
            })
            .map_err(failed)?;
        s.listening = Some((listener, place));
        Ok(place)
    }

    /// Take in the debuggee `link`: false if the object is gone.
    fn join(&self, link: &Arc<Link>) -> bool {
        let mut s = lock(&self.state);
        if s.closed {
            link.close();
            return false;
        }
        link.tell(&Message::new(op::WELCOME, 0, &[u64::from(s.kill)]));
        s.links.push(link.clone());
        self.came.notify_all();
        true
    }

    /// The debuggee `pid`.
    pub fn link(&self, pid: u32) -> Option<Arc<Link>> {
        lock(&self.state).links.iter().find(|l| l.pid == pid).cloned()
    }

    /// Wait until the debuggee `pid` has come.
    pub fn wait_for(&self, pid: u32) -> bool {
        let limit = Instant::now() + COME;
        let mut s = lock(&self.state);
        while !s.links.iter().any(|l| l.pid == pid) {
            let left = limit.saturating_duration_since(Instant::now());
            if s.closed || left.is_zero() {
                return false;
            }
            s = self.came.wait_timeout(s, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        true
    }

    fn changed(&self, s: &State) {
        let _ =
            if s.next().is_some() { self.engine.set_event(&self.ready) } else { self.engine.reset_event(&self.ready) };
    }

    fn push(&self, link: &Arc<Link>, mut message: Message) {
        let mut s = lock(&self.state);
        if s.closed || link.detached.load(Ordering::Relaxed) {
            return;
        }
        let event = |message, first_of_two| Event { link: link.clone(), message, taken: false, first_of_two };
        if link.wow64() && !self.narrow {
            let (native, again) = link.native_break(&message);
            if native {
                let mut m = message.clone();
                m.args[wire::event::NATIVE] = 1;
                if again {
                    s.events.push(event(m, true));
                } else {
                    message = m;
                }
            }
        }
        s.events.push(event(message, false));
        self.changed(&s);
    }

    /// The next event, which then waits to be continued.
    fn take(&self) -> Option<(Arc<Link>, Message)> {
        let mut s = lock(&self.state);
        let i = s.next()?;
        s.events[i].taken = true;
        let e = &s.events[i];
        let taken = (e.link.clone(), e.message.clone());
        self.changed(&s);
        Some(taken)
    }

    /// Continue the event of thread `tid` of process `pid` that a wait took.
    fn go_on(&self, pid: u64, tid: u64, status: NtStatus) -> Result<(), NtStatus> {
        let mut s = lock(&self.state);
        let of = |e: &Event| e.taken && (u64::from(e.link.pid), u64::from(e.message.tid)) == (pid, tid);
        let i = s.events.iter().position(of).ok_or(NtStatus::INVALID_PARAMETER)?;
        let e = s.events.remove(i);
        if e.first_of_two {
            self.changed(&s);
            return Ok(());
        }
        if e.message.state() == Some(state::EXIT_PROCESS) {
            // Nothing comes after it.
            s.links.retain(|l| !Arc::ptr_eq(l, &e.link));
        }
        if e.message.state() == Some(state::EXIT_THREAD) {
            e.link.thread_ended(e.message.tid, e.message.args[0] as u32);
        }
        e.link.tell(&Message::new(op::CONTINUE, e.message.tid, &[u64::from(status.to_raw())]));
        self.changed(&s);
        Ok(())
    }

    /// Whether the debuggees end with the object.
    fn set_kill(&self, kill: bool) {
        let mut s = lock(&self.state);
        s.kill = kill;
        for l in &s.links {
            l.tell(&Message::new(op::KILL_ON_CLOSE, 0, &[u64::from(kill)]));
        }
    }

    /// The last handle went.
    pub(crate) fn closing(&self) {
        let mut s = lock(&self.state);
        s.closed = true;
        s.events.clear();
        if let Some((l, _)) = s.listening.take() {
            sys::socket::shut_listener(&*l);
        }
        for l in s.links.drain(..) {
            l.close();
        }
        self.changed(&s);
        self.came.notify_all();
    }
}

/// A debug call that waits for a debuggee, without the NT layer's lock.
#[derive(Debug)]
pub enum DebugOp {
    Wait { object: Arc<DebugObject>, tid: u32, alertable: bool, timeout: Timeout, out: GuestPtr<WaitStateChange> },
    Attach { object: Arc<DebugObject>, engine: Engine, pid: u32, member: MemberRef, own_pid: u32 },
    Detach { object: Arc<DebugObject>, link: Arc<Link> },
    Thread(threads::ThreadOp),
}

/// What a debug call leaves for the NT layer's lock.
#[derive(Debug)]
pub enum DebugFinish {
    Event { link: Arc<Link>, message: Message, out: GuestPtr<WaitStateChange> },
    Thread(threads::Found),
}

impl DebugOp {
    pub(crate) fn run(self) -> Unblocked {
        let r = match self {
            DebugOp::Wait { object, tid, alertable, timeout, out } => {
                return wait(&object, tid, alertable, timeout, out);
            }
            DebugOp::Attach { object, engine, pid, member, own_pid } => attach(&object, &engine, pid, &member, own_pid),
            DebugOp::Detach { object, link } => {
                {
                    let mut s = lock(&object.state);
                    link.detached.store(true, Ordering::Relaxed);
                    s.links.retain(|l| !Arc::ptr_eq(l, &link));
                    s.events.retain(|e| !Arc::ptr_eq(&e.link, &link));
                    object.changed(&s);
                }
                link.call(&Message::new(op::DETACH, 0, &[])).map(|_| ())
            }
            DebugOp::Thread(t) => return t.run(),
        };
        Unblocked::Reply(NtReply::Status(r.err().unwrap_or(NtStatus::SUCCESS)))
    }
}

/// `NtWaitForDebugEvent`: the first event there is, or one that comes within
/// `timeout`.
fn wait(
    object: &Arc<DebugObject>,
    tid: u32,
    alertable: bool,
    timeout: Timeout,
    out: GuestPtr<WaitStateChange>,
) -> Unblocked {
    let limit = match timeout {
        Timeout::Relative(d) => Instant::now().checked_add(d),
        _ => None,
    };
    loop {
        if lock(&object.state).closed {
            return Unblocked::Reply(NtReply::Status(NtStatus::DEBUGGER_INACTIVE));
        }
        if let Some((link, message)) = object.take() {
            return Unblocked::Finish(Finish::Debug(DebugFinish::Event { link, message, out }));
        }
        let left = match limit {
            Some(l) => Timeout::Relative(l.saturating_duration_since(Instant::now())),
            None => timeout,
        };
        let mut op = WaitOp::new(object.engine.clone(), vec![object.ready.clone()], false, tid, left);
        op.alertable = alertable;
        match op.run() {
            None => return Unblocked::Cancelled,
            // Another thread may have taken it.
            Some(NtReply::Status(NtStatus::SUCCESS)) => {}
            Some(r) => return Unblocked::Reply(r),
        }
    }
}

fn attach(
    object: &Arc<DebugObject>,
    engine: &Engine,
    pid: u32,
    member: &MemberRef,
    own_pid: u32,
) -> Result<(), NtStatus> {
    let family = engine.family().ok_or(NtStatus::NOT_SUPPORTED)?;
    let place = object.place(own_pid)?;
    family.ask_to_debug(member, &place)?;
    // One that took the request as it was withdrawn is on its way.
    if object.wait_for(pid) || !family.withdraw_debug(member, &place) && object.wait_for(pid) {
        object.link(pid).ok_or(NtStatus::PROCESS_IS_TERMINATING)?.wait_ready()
    } else {
        Err(NtStatus::UNSUCCESSFUL)
    }
}

/// A handle to a debug object nothing can be done with: what a process with a
/// debugger is given for the debugger's.
pub(crate) fn closed_object(b: &mut NtLayer) -> Result<Handle, NtStatus> {
    let d = DebugObject::new(&b.engine, false, false)?;
    lock(&d.state).closed = true;
    let object = Object::Base(Arc::new(BaseObject::Debug(Arc::new(d))));
    b.handles.insert_entry(new_entry(object, dbg::ALL_ACCESS, 0))
}

/// The debug object behind `h`, whose handle needs `needed`.
fn object_of(b: &NtLayer, h: Handle, needed: u32) -> Result<Arc<BaseObject>, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let Object::Base(o) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if !matches!(&**o, BaseObject::Debug(_)) {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    if e.access.0 & needed != needed {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(o.clone())
}

fn debug_of(b: &NtLayer, h: Handle, needed: u32) -> Result<Arc<DebugObject>, NtStatus> {
    match &*object_of(b, h, needed)? {
        BaseObject::Debug(d) => Ok(d.clone()),
        _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
}

/// The debug object calls.
pub(crate) fn dispatch(b: &mut NtLayer, ctx: &CallCtx, r: DebugRequest) -> Result<Handled, NtStatus> {
    let block = |op| Ok(Handled::Block(Blocking::Debug(Box::new(op))));
    match r {
        DebugRequest::Create { handle_out, access, object, kill_on_close } => {
            let attributes = object.as_ref().map_or(0, |o| o.attributes);
            check_attributes(attributes)?;
            // One with a name could be opened by another process, which the
            // connections do not serve.
            if object.is_some_and(|o| o.name.is_some_and(|n| !n.is_empty())) {
                return Err(NtStatus::NOT_SUPPORTED);
            }
            let d = Arc::new(DebugObject::new(&b.engine, kill_on_close, b.wow64_peb != 0)?);
            b.debug_objects.retain(|w| w.strong_count() > 0);
            b.debug_objects.push(Arc::downgrade(&d));
            let o = Arc::new(BaseObject::Debug(d));
            reply(b, NtStatus::SUCCESS, o, access, attributes, handle_out).map(Handled::Reply)
        }
        DebugRequest::Attach { process, debug } => {
            let target = match process_of(b, process, pr::SUSPEND_RESUME)? {
                // A process cannot debug itself.
                Proc::Current => return Err(NtStatus::ACCESS_DENIED),
                Proc::Child(c) => c,
            };
            let object = debug_of(b, debug, dbg::PROCESS_ASSIGN)?;
            if !target.running() {
                return Err(NtStatus::PROCESS_IS_TERMINATING);
            }
            let f = b.engine.family().ok_or(NtStatus::NOT_SUPPORTED)?;
            let member = f.live_member_of_pid(target.pid).ok_or(NtStatus::PROCESS_IS_TERMINATING)?;
            // A 32-bit debugger has 64-bit debuggees neither here nor on
            // Windows.
            if b.wow64_peb != 0 && f.wow64_peb_of_pid(target.pid) == 0 {
                return Err(NtStatus::NOT_SUPPORTED);
            }
            let (engine, own_pid) = (b.engine.clone(), b.process_id as u32);
            block(DebugOp::Attach { object, engine, pid: target.pid, member, own_pid })
        }
        DebugRequest::Detach { process, debug } => {
            let target = match process_of(b, process, pr::SUSPEND_RESUME)? {
                Proc::Current => return Err(NtStatus::PORT_NOT_SET),
                Proc::Child(c) => c,
            };
            let object = debug_of(b, debug, dbg::PROCESS_ASSIGN)?;
            let link = object.link(target.pid).ok_or(NtStatus::PORT_NOT_SET)?;
            block(DebugOp::Detach { object, link })
        }
        DebugRequest::Continue { debug, process_id, thread_id, status } => {
            let object = debug_of(b, debug, dbg::READ_EVENT)?;
            let status = match status {
                // They end nothing: the thread goes on as after DBG_CONTINUE
                // (native run 52106714478, D1417).
                NtStatus::DBG_TERMINATE_THREAD | NtStatus::DBG_TERMINATE_PROCESS => NtStatus::DBG_CONTINUE,
                NtStatus::DBG_CONTINUE
                | NtStatus::DBG_EXCEPTION_HANDLED
                | NtStatus::DBG_EXCEPTION_NOT_HANDLED
                | NtStatus::DBG_REPLY_LATER => status,
                _ => return Err(NtStatus::INVALID_PARAMETER),
            };
            object.go_on(process_id, thread_id, status)?;
            Ok(Handled::Reply(NtReply::Status(NtStatus::SUCCESS)))
        }
        DebugRequest::KillOnClose { debug, kill } => {
            debug_of(b, debug, dbg::SET_INFORMATION)?.set_kill(kill);
            Ok(Handled::Reply(NtReply::Status(NtStatus::SUCCESS)))
        }
        DebugRequest::Wait { debug, alertable, timeout: t, out } => {
            let object = debug_of(b, debug, dbg::READ_EVENT)?;
            block(DebugOp::Wait { object, tid: ctx.tid, alertable, timeout: timeout(t), out })
        }
        // A debuggee's was taken by [`intercept`]; no other thread has one.
        DebugRequest::GetContext32 { .. } | DebugRequest::SetContext32 { .. } => Err(NtStatus::NOT_IMPLEMENTED),
    }
}

/// Finish a debug call under the NT layer's lock.
pub(crate) fn finish(b: &mut NtLayer, ctx: &CallCtx, f: DebugFinish) -> Result<NtReply, NtStatus> {
    match f {
        DebugFinish::Event { link, message, out } => {
            let e = deliver(b, ctx, &link, &message);
            Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::of(out, &e)] })
        }
        DebugFinish::Thread(found) => found.insert(b),
    }
}

/// The `DBGUI_WAIT_STATE_CHANGE` of an event, with the handles it gives the
/// debugger. One that cannot be made is NULL, as a file's is on Windows.
fn deliver(b: &mut NtLayer, ctx: &CallCtx, link: &Arc<Link>, m: &Message) -> WaitStateChange {
    let mut e = WaitStateChange {
        new_state: m.state().unwrap_or(state::IDLE),
        process_id: u64::from(link.pid),
        thread_id: u64::from(m.tid),
        ..WaitStateChange::default()
    };
    match e.new_state {
        state::EXCEPTION => {
            for (to, from) in e.info.iter_mut().zip(m.data.as_chunks::<8>().0) {
                *to = u64::from_le_bytes(*from);
            }
            e.info[info::FIRST_CHANCE] = m.args[wire::event::FIRST_CHANCE];
            let code = e.info[info::EXCEPTION_CODE] as u32;
            // A 64-bit debugger has 32-bit code's own codes (ntstatus.h's
            // STATUS_WX86_BREAKPOINT and STATUS_WX86_SINGLE_STEP).
            let theirs = link.wow64() && b.wow64_peb == 0 && m.args[wire::event::NATIVE] == 0;
            let (new_state, code) = match NtStatus(code) {
                NtStatus::BREAKPOINT if theirs => (state::EXCEPTION, NtStatus::WX86_BREAKPOINT.to_raw()),
                NtStatus::SINGLE_STEP if theirs => (state::EXCEPTION, NtStatus::WX86_SINGLE_STEP.to_raw()),
                NtStatus::BREAKPOINT => (state::BREAKPOINT, code),
                NtStatus::SINGLE_STEP => (state::SINGLE_STEP, code),
                _ => (state::EXCEPTION, code),
            };
            e.new_state = new_state;
            let at = &mut e.info[info::EXCEPTION_CODE];
            *at = *at >> 32 << 32 | u64::from(code);
        }
        state::CREATE_THREAD => {
            e.info[info::THREAD_HANDLE] = thread_handle(b, link, m.tid);
            e.info[info::THREAD_START] = m.args[wire::event::START];
        }
        state::CREATE_PROCESS => {
            e.info[info::PROCESS_HANDLE] = process_handle(b, link);
            e.info[info::PROCESS_THREAD] = thread_handle(b, link, m.tid);
            e.info[info::PROCESS_FILE] = image_file(b, ctx, &m.data);
            e.info[info::PROCESS_BASE] = m.args[wire::event::BASE];
            e.info[info::PROCESS_DEBUG_INFO] = m.args[wire::event::DEBUG_INFO];
            e.info[info::PROCESS_START] = m.args[wire::event::START];
        }
        state::LOAD_DLL => {
            e.info[info::DLL_FILE] = image_file(b, ctx, &m.data);
            e.info[info::DLL_BASE] = m.args[wire::event::BASE];
            e.info[info::DLL_DEBUG_INFO] = m.args[wire::event::DEBUG_INFO];
            // A 4-byte pointer is none to a 64-bit debugger.
            if link.wow64() == (b.wow64_peb != 0) {
                e.info[info::DLL_NAME] = m.args[wire::event::NAME];
            }
        }
        // An exit's status, an unloaded DLL's base.
        _ => {
            e.info[0] = m.args[0];
            if matches!(e.new_state, state::EXIT_THREAD | state::EXIT_PROCESS) {
                link.thread_ending(m.tid, m.args[0] as u32);
            }
        }
    }
    e
}

fn thread_handle(b: &mut NtLayer, link: &Arc<Link>, tid: u32) -> u64 {
    let Ok(t) = link.thread(tid) else { return 0 };
    let object = Object::Base(Arc::new(BaseObject::RemoteThread(t)));
    b.handles.insert_entry(new_entry(object, nt_types::sync::thread::ALL_ACCESS, 0)).map_or(0, |h| h.0)
}

fn process_handle(b: &mut NtLayer, link: &Link) -> u64 {
    crate::process::object_of_pid(b, link.pid)
        .ok()
        .and_then(|o| b.handles.insert_entry(new_entry(o, pr::ALL_ACCESS, 0)).ok())
        .map_or(0, |h| h.0)
}

/// A handle to the image file at the UTF-16 `path`, for reading, or 0.
fn image_file(b: &mut NtLayer, ctx: &CallCtx, path: &[u8]) -> u64 {
    if path.is_empty() {
        return 0;
    }
    let name = r"\??\".encode_utf16().chain(wire::units(path)).collect();
    let made = b.create_file(
        ctx,
        CreateFile {
            handle_out: GuestPtr::null(),
            access: acc::FILE_GENERIC_READ,
            object: ObjectAttributes {
                root: Handle::NULL,
                name: Some(name),
                attributes: nt_types::file::OBJ_CASE_INSENSITIVE,
            },
            io_status: GuestPtr::null(),
            allocation_size: None,
            file_attributes: 0,
            share_access: share::READ | share::WRITE | share::DELETE,
            disposition: disposition::FILE_OPEN,
            options: opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_NON_DIRECTORY_FILE,
            ea: Vec::new(),
        },
    );
    match made {
        Ok(NtReply::Created { handle, .. }) => handle.0,
        _ => 0,
    }
}

impl NtLayer {
    /// The debuggee `pid`, if this process debugs it.
    pub(crate) fn debuggee(&self, pid: u32) -> Option<Arc<Link>> {
        self.debug_objects.iter().filter_map(Weak::upgrade).find_map(|d| d.link(pid))
    }

    /// Has the debuggee `pid` an event that is not continued? Every thread of
    /// it is held then.
    pub(crate) fn event_pending(&self, pid: u32) -> bool {
        let mut objects = self.debug_objects.iter().filter_map(Weak::upgrade);
        objects.any(|d| lock(&d.state).events.iter().any(|e| e.link.pid == pid))
    }

    /// Every debuggee of this process.
    fn debuggees(&self) -> impl Iterator<Item = Arc<Link>> {
        let objects = self.debug_objects.iter().filter_map(Weak::upgrade);
        objects.flat_map(|d| lock(&d.state).links.clone())
    }

    /// The debuggee behind the process handle `h`, whose memory or threads a
    /// call acts on: `None` for this process, `STATUS_NOT_SUPPORTED` for one
    /// this process does not debug.
    pub fn debuggee_of(&self, h: Handle, needed: u32) -> Result<Option<Arc<Link>>, NtStatus> {
        match process_of(self, h, needed)? {
            Proc::Current => Ok(None),
            Proc::Child(c) => self.debuggee(c.pid).map(Some).ok_or(if c.running() {
                NtStatus::NOT_SUPPORTED
            } else {
                NtStatus::PROCESS_IS_TERMINATING
            }),
        }
    }

    /// Is the process of `h` a 64-bit one while this one is not? Windows gives
    /// 32-bit code no thread in it (native run 52106714478, D1417).
    pub fn wider(&self, h: Handle) -> bool {
        let narrow = |pid| self.engine.family().is_some_and(|f| f.wow64_peb_of_pid(pid) != 0);
        self.wow64_peb != 0 && matches!(process_of(self, h, 0), Ok(Proc::Child(c)) if !narrow(c.pid))
    }

    /// The debug object `h` a child is created with, and where the child comes
    /// to; needs `DEBUG_PROCESS_ASSIGN`.
    pub fn debugger(&self, h: Handle) -> Result<(Arc<DebugObject>, DebuggerPlace), NtStatus> {
        let object = debug_of(self, h, dbg::PROCESS_ASSIGN)?;
        let place = object.place(self.process_id as u32)?;
        Ok((object, place))
    }

    /// This process's threads in the order of their ids, each with its start
    /// address and whether it is hidden from debuggers.
    pub fn debug_threads(&self) -> Vec<(u32, u64, bool)> {
        self.threads.all().iter().map(|t| t.for_debugger()).collect()
    }

    /// Is the thread `tid` hidden from debuggers?
    pub fn hidden_thread(&self, tid: u32) -> bool {
        self.threads.find(tid).is_some_and(|t| t.for_debugger().2)
    }

    /// A handle to the thread `tid` that a request made in the debuggee.
    pub fn insert_remote_thread(
        &mut self,
        link: &Arc<Link>,
        tid: u32,
        access: u32,
        attributes: u32,
    ) -> Result<Handle, NtStatus> {
        use nt_types::sync::thread as th;
        let object = Object::Base(Arc::new(BaseObject::RemoteThread(link.thread(tid)?)));
        self.handles.insert_entry(new_entry(object, th::with_implied(th::MAPPING.map(access)), attributes))
    }
}
