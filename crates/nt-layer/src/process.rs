//! Child processes (M9 Task 14, D278): the creator's process and
//! initial-thread objects, `NtOpenProcess`, `NtGetNextProcess`, termination,
//! the suspended start and the exit code.
//!
//! The runtime launches a child (clone3/exec, the bootstrap) and gives the
//! NT layer what it got: the child's ids, its pidfd, the bootstrap socket and
//! the status pipe's read end ([`ChildSpec`]). The NT layer keeps them in one
//! [`ChildProcess`], shared by every handle to the process or its initial
//! thread. When the pidfd is readable, the runtime calls
//! [`ChildProcess::reap`] (outside the NT-layer lock): the child is reaped, its
//! exit code taken from the D94 record or its host status, and the process
//! event set. Closing a handle kills nothing.

use std::os::fd::{AsFd, OwnedFd};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use guest_mem::{GuestPtr, to_bytes};
use nt_abi::{NtReply, ObjectAttributes, Output};
use nt_types::abi::{ClientId, KernelUserTimes, Plain, ProcessBasicInformation, ThreadBasicInformation, UnicodeString};
use nt_types::file::OBJ_INHERIT;
use nt_types::sync::process as pr;
use nt_types::sync::thread as th;
use nt_types::{Handle, NtStatus};

use crate::handles::{Entry, PROCESS_ALL_ACCESS};
use crate::sync::{Engine, SyncBackend, SyncObject};
use crate::{Access, NtLayer, Object};

/// `MWRESUME`: the record that opens a suspended child's initial thread.
pub const RESUME_RECORD: [u8; 16] = *b"MWRESUME\0\0\0\0\0\0\0\0";

/// The most a thread's suspend count goes (`MAXIMUM_SUSPEND_COUNT`).
const MAX_SUSPEND: u32 = 0x7F;

/// What the runtime hands over for a child it launched and that acknowledged.
#[derive(Debug)]
pub struct ChildSpec {
    pub pid: u32,
    pub tid: u32,
    pub host_pid: i32,
    pub pidfd: Arc<OwnedFd>,
    /// The bootstrap socket: the resume record goes there.
    pub channel: OwnedFd,
    /// The status pipe's read end: the child's D94 record.
    pub status: OwnedFd,
    /// NT system time of the creation.
    pub create_time: u64,
    pub suspended: bool,
    /// The parent and the jobs its creation attributes name (D1110).
    pub links: ChildLinks,
}

/// What a child's creation attributes tie it to (D1110): the process
/// `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS` names, unless it is the creator,
/// and the jobs of `PROC_THREAD_ATTRIBUTE_JOB_LIST`, held until the child is
/// in them.
#[derive(Debug, Default)]
pub struct ChildLinks {
    parent: Option<Arc<ChildProcess>>,
    /// The named parent's family slot.
    pub parent_member: Option<crate::family::MemberRef>,
    jobs: Vec<Arc<crate::jobs::Job>>,
}

impl ChildLinks {
    /// The named parent's process id.
    pub fn parent_pid(&self) -> Option<u32> {
        self.parent.as_ref().map(|p| p.pid)
    }
}

#[derive(Debug, Default)]
struct State {
    exit: Option<u32>,
    exit_time: u64,
    /// The code of a `TerminateProcess` this process sent (the first).
    terminate: Option<u32>,
    /// User and kernel time at the reap.
    times: Option<(u64, u64)>,
    /// The I/O counters at the reap (D1112).
    io: Option<[u64; 4]>,
    /// The initial thread's suspend count before its start.
    suspend: u32,
    /// The holds of process state change objects, which are not in that count
    /// (native run 52106714478, D1417).
    frozen: u32,
    /// The resume record went (or the thread was never suspended).
    started: bool,
    /// A family member that ended without writing its exit code (D534).
    no_code: bool,
}

/// A child process this process created (D278).
#[derive(Debug)]
pub struct ChildProcess {
    pub pid: u32,
    /// The initial thread's id.
    pub tid: u32,
    /// The creator's process id.
    pub parent_pid: u32,
    pub host_pid: i32,
    pub pidfd: Arc<OwnedFd>,
    /// Set (manual reset) once the child has ended and its code is known.
    pub exited: SyncObject,
    engine: Engine,
    pub create_time: u64,
    state: Mutex<State>,
    channel: Mutex<Option<OwnedFd>>,
    status: Mutex<Option<OwnedFd>>,
    /// Set for a family member this process did not create, opened by id
    /// (D534): not waitable with `waitid`, not terminable from here.
    pub member: Option<crate::family::MemberRef>,
    /// What this process set on it (D1112).
    pub(crate) settings: Mutex<crate::procinfo::Settings>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// The Windows exit code of a child (D278): a `TerminateProcess` code this
/// process sent wins when the child died of `SIGKILL`; then the D94 record;
/// then a plain exit's code; then the signal mapping.
pub fn exit_code(exit: Option<sys::process::Exit>, record: Option<(u32, u32)>, terminate: Option<u32>) -> u32 {
    use sys::process::Exit;
    const SIGINT: i32 = 2;
    const SIGKILL: i32 = 9;
    match (exit, record, terminate) {
        (Some(Exit::Signal(SIGKILL)), _, Some(code)) => code,
        (_, Some((_, status)), _) => status,
        (Some(Exit::Code(c)), None, _) => c as u32,
        (Some(Exit::Signal(SIGINT)), None, _) => NtStatus::CONTROL_C_EXIT.to_raw(),
        _ => NtStatus::UNSUCCESSFUL.to_raw(),
    }
}

impl ChildProcess {
    pub(crate) fn new(engine: &Engine, parent_pid: u32, spec: ChildSpec) -> Result<ChildProcess, NtStatus> {
        let exited = engine.create_event(true, false).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        let state = State { suspend: spec.suspended as u32, started: !spec.suspended, ..State::default() };
        Ok(ChildProcess {
            pid: spec.pid,
            tid: spec.tid,
            parent_pid,
            host_pid: spec.host_pid,
            pidfd: spec.pidfd,
            exited,
            engine: engine.clone(),
            create_time: spec.create_time,
            state: Mutex::new(state),
            channel: Mutex::new(Some(spec.channel)),
            status: Mutex::new(Some(spec.status)),
            member: None,
            settings: Mutex::default(),
        })
    }

    /// A family member that is not this process's child (D534), with the
    /// pidfd the opener made and checked.
    pub(crate) fn of_member(
        engine: &Engine,
        pid: u32,
        r: crate::family::MemberRef,
        pidfd: OwnedFd,
    ) -> Result<ChildProcess, NtStatus> {
        let exited = engine.create_event(true, false).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        Ok(ChildProcess {
            pid,
            tid: 0,
            parent_pid: r.parent_pid,
            host_pid: r.host_pid,
            pidfd: Arc::new(pidfd),
            exited,
            engine: engine.clone(),
            create_time: sys::process::start_time_of(r.host_pid).unwrap_or(0),
            state: Mutex::new(State { started: true, ..State::default() }),
            channel: Mutex::new(None),
            status: Mutex::new(None),
            member: Some(r),
            settings: Mutex::default(),
        })
    }

    /// The exit status a query reports (D534): the code once known, that of a
    /// `TerminateProcess` of this process at once (native run 52106714478 of
    /// a debuggee held by its event, D1417), `STATUS_PENDING` while running,
    /// `STATUS_NOT_SUPPORTED` for a member that ended without writing one.
    pub fn exit_status(&self) -> Result<u32, NtStatus> {
        let st = lock(&self.state);
        match st.exit {
            _ if st.no_code => Err(NtStatus::NOT_SUPPORTED),
            Some(code) => Ok(code),
            None => Ok(st.terminate.unwrap_or(NtStatus::PENDING.to_raw())),
        }
    }

    /// Has the process not ended yet, as far as this process knows (D798)?
    pub fn running(&self) -> bool {
        lock(&self.state).exit.is_none()
    }

    /// Block until the process has ended: `waitid` for a child, the pidfd
    /// becoming readable for a member (D534).
    pub fn wait_end(&self) {
        if self.member.is_some() {
            let _ = sys::notify::wait_readable(self.pidfd.as_fd(), None);
        } else {
            let _ = sys::process::wait_exit(self.pidfd.as_fd(), false, true);
        }
    }

    /// The exit code, once the child has ended and been reaped.
    pub fn exit_code(&self) -> Option<u32> {
        lock(&self.state).exit
    }

    /// The child's pidfd is readable (or a blocking wait returned): reap it,
    /// take its exit code and signal its objects. `now` is the NT system
    /// time, the exit time. Returns false if the child is still running (a
    /// spurious wake). Runs without the NT-layer lock.
    pub fn reap(&self, now: u64) -> bool {
        if lock(&self.state).exit.is_some() || lock(&self.state).no_code {
            return true;
        }
        if self.member.is_some() {
            // Not our child: its code is the one it wrote in its slot, if
            // any (D534). A readable pidfd means it has ended.
            let code = self.member.as_ref().and_then(|r| self.engine.family().and_then(|f| f.member_exit_code(r)));
            {
                let mut st = lock(&self.state);
                st.exit = code;
                st.no_code = code.is_none();
                st.exit_time = now;
            }
            let _ = self.engine.set_event(&self.exited);
            return true;
        }
        let exit = match sys::process::wait_exit(self.pidfd.as_fd(), true, true) {
            Ok(None) => return false,
            Ok(Some(e)) => Some(e),
            // Not our child any more (cannot happen for a pidfd we made):
            // its status is unknown.
            Err(_) => None,
        };
        // The zombie still has its times and its counters.
        let io = sys::process::io_of(self.host_pid).ok();
        let times = sys::process::times_of(self.host_pid).ok();
        let _ = sys::process::wait_exit(self.pidfd.as_fd(), true, false);
        let record = lock(&self.status).take().and_then(|fd| sys::process::read_status(fd.as_fd()));
        lock(&self.channel).take();
        {
            let mut st = lock(&self.state);
            st.exit = Some(exit_code(exit, record, st.terminate));
            st.exit_time = now;
            st.times = times;
            st.io = io;
        }
        let _ = self.engine.set_event(&self.exited);
        true
    }

    /// `TerminateProcess` (D278): record `code` and send `SIGKILL` through
    /// the pidfd. One that has ended, or was told to, is
    /// `STATUS_PROCESS_IS_TERMINATING`.
    pub fn terminate(&self, code: u32) -> Result<(), NtStatus> {
        if self.member.is_some() {
            return Err(NtStatus::NOT_SUPPORTED);
        }
        self.terminating(code)?;
        sys::process::pidfd_kill(self.pidfd.as_fd()).map_err(|_| NtStatus::ACCESS_DENIED)
    }

    /// The process is to end with `code`, unless it has or was told to end:
    /// the first code stays (native run 52106714478, D1417).
    fn terminating(&self, code: u32) -> Result<(), NtStatus> {
        let mut st = lock(&self.state);
        // One that has ended may not have been reaped yet.
        let gone = || sys::notify::wait_readable(self.pidfd.as_fd(), Some(std::time::Duration::ZERO));
        if st.exit.is_some() || st.terminate.is_some() || matches!(gone(), Ok(true)) {
            return Err(NtStatus::PROCESS_IS_TERMINATING);
        }
        st.terminate = Some(code);
        Ok(())
    }

    /// `NtResumeThread` on the initial thread: the previous suspend count;
    /// at 0 the resume record goes (once).
    pub(crate) fn resume(&self) -> Result<u32, NtStatus> {
        let mut st = lock(&self.state);
        let prev = st.suspend;
        st.suspend = prev.saturating_sub(1);
        self.start_if_free(&mut st);
        Ok(prev)
    }

    /// Start the first thread, once, when nothing holds it any more.
    fn start_if_free(&self, st: &mut State) {
        if st.suspend == 0 && st.frozen == 0 && !st.started {
            st.started = true;
            if let Some(ch) = lock(&self.channel).as_ref() {
                // A child that has ended cannot read it: no error then.
                let _ = sys::fd::send_with_fds(ch.as_fd(), &RESUME_RECORD, &[]);
            }
        }
    }

    /// Hold the process for a state change object: only before it starts, as
    /// [`ChildProcess::suspend`], but apart from the thread's suspend count.
    pub(crate) fn freeze(&self) -> Result<(), NtStatus> {
        let mut st = lock(&self.state);
        if st.exit.is_some() {
            return Err(NtStatus::PROCESS_IS_TERMINATING);
        }
        if st.started {
            return Err(NtStatus::NOT_SUPPORTED);
        }
        st.frozen += 1;
        Ok(())
    }

    /// Take back one [`ChildProcess::freeze`].
    pub(crate) fn thaw(&self) {
        let mut st = lock(&self.state);
        st.frozen = st.frozen.saturating_sub(1);
        self.start_if_free(&mut st);
    }

    /// Its first thread was let go, or was never held.
    pub(crate) fn resumed(&self) -> bool {
        lock(&self.state).started
    }

    /// `NtSuspendThread` on the initial thread: only before it starts.
    pub(crate) fn suspend(&self) -> Result<u32, NtStatus> {
        let mut st = lock(&self.state);
        if st.exit.is_some() {
            return Err(NtStatus::THREAD_IS_TERMINATING);
        }
        if st.started {
            return Err(NtStatus::NOT_SUPPORTED);
        }
        if st.suspend >= MAX_SUSPEND {
            return Err(NtStatus::SUSPEND_COUNT_EXCEEDED);
        }
        st.suspend += 1;
        Ok(st.suspend - 1)
    }

    /// The I/O counters, the final ones once it has ended; `None` when the
    /// host no longer has them (a member that is not a child).
    pub(crate) fn io_counters(&self) -> Option<[u64; 4]> {
        let last = {
            let st = lock(&self.state);
            if st.exit.is_some() || st.no_code { Some(st.io) } else { None }
        };
        last.unwrap_or_else(|| sys::process::io_of(self.host_pid).ok())
    }

    /// `KERNEL_USER_TIMES`: creation, exit, kernel and user time.
    pub(crate) fn times(&self) -> [u64; 4] {
        let st = lock(&self.state);
        let (user, kernel) = match st.times {
            Some(t) => t,
            None if st.exit.is_none() => sys::process::times_of(self.host_pid).unwrap_or((0, 0)),
            None => (0, 0),
        };
        [self.create_time, st.exit_time, kernel, user]
    }
}

/// A process handle's object: the current process, or a child.
pub(crate) enum Proc {
    Current,
    Child(Arc<ChildProcess>),
}

/// The process behind `h` with `needed` access (`-1` is the current process
/// with all access).
pub(crate) fn process_of(b: &NtLayer, h: Handle, needed: u32) -> Result<Proc, NtStatus> {
    match h {
        Handle::CURRENT_PROCESS => return Ok(Proc::Current),
        Handle::CURRENT_THREAD => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
        _ => {}
    }
    let e = b.handles.get(h)?;
    let p = match &e.object {
        Object::Process => Proc::Current,
        Object::Child(c) => Proc::Child(c.clone()),
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    if pr::with_implied(e.access.0) & needed != needed {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(p)
}

/// The child behind a handle to its initial thread, if `h` is one, with
/// `needed` access.
pub(crate) fn child_thread(b: &NtLayer, h: Handle, needed: u32) -> Result<Option<Arc<ChildProcess>>, NtStatus> {
    if h.is_pseudo() {
        return Ok(None);
    }
    let Ok(e) = b.handles.get(h) else { return Ok(None) };
    let Object::ChildThread(c) = &e.object else { return Ok(None) };
    if th::with_implied(e.access.0) & needed != needed {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(Some(c.clone()))
}

/// `NtTerminateProcess` of a child (`None`: not a child; the caller goes
/// on with its own rules).
pub(crate) fn terminate(b: &NtLayer, h: Handle, code: u32) -> Option<Result<NtReply, NtStatus>> {
    if h.is_pseudo() || !matches!(b.handles.get(h).map(|e| &e.object), Ok(Object::Child(_))) {
        return None;
    }
    Some(match process_of(b, h, pr::TERMINATE) {
        // A debuggee ends itself, so that its debugger hears of it: only once
        // its event is continued, as on Windows (D1326).
        Ok(Proc::Child(c)) if c.running() && b.debuggee(c.pid).is_some() => c.terminating(code).map(|()| {
            if let Some(l) = b.debuggee(c.pid) {
                l.terminate(code);
            }
            NtReply::Status(NtStatus::SUCCESS)
        }),
        Ok(Proc::Child(c)) => c.terminate(code).map(|()| NtReply::Status(NtStatus::SUCCESS)),
        Ok(Proc::Current) => unreachable!("a child handle"),
        Err(s) => Err(s),
    })
}

/// `NtResumeThread`/`NtSuspendThread` on a child's initial thread (`None`:
/// not one).
pub(crate) fn suspend_resume(
    b: &NtLayer,
    h: Handle,
    resume: bool,
    out: Option<GuestPtr<u32>>,
) -> Option<Result<NtReply, NtStatus>> {
    let needed = if resume { th::RESUME } else { th::SUSPEND_RESUME };
    let c = match child_thread(b, h, needed) {
        Ok(Some(c)) => c,
        Ok(None) => return None,
        Err(NtStatus::ACCESS_DENIED) if resume => match child_thread(b, h, th::SUSPEND_RESUME) {
            Ok(Some(c)) => c,
            Ok(None) => return None,
            Err(s) => return Some(Err(s)),
        },
        Err(s) => return Some(Err(s)),
    };
    // An event of a debuggee holds its threads too.
    let held = resume && b.event_pending(c.pid);
    let prev = if resume { c.resume() } else { c.suspend() };
    let prev = prev.map(|n| n + u32::from(held && n != 0));
    Some(prev.map(|prev| match out {
        Some(p) => NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::u32(p, prev)] },
        None => NtReply::Status(NtStatus::SUCCESS),
    }))
}

/// `ThreadBasicInformation` of a child's initial thread (`None`: not one).
pub(crate) fn query_thread(b: &NtLayer, h: Handle, class: u32) -> Option<Result<Vec<u8>, NtStatus>> {
    let c = match child_thread(b, h, th::QUERY_LIMITED_INFORMATION) {
        Ok(Some(c)) => c,
        Ok(None) => return None,
        Err(s) => return Some(Err(s)),
    };
    if class != th::BASIC_INFORMATION {
        return Some(Err(NtStatus::NOT_SUPPORTED));
    }
    let v = to_bytes(&ThreadBasicInformation {
        exit_status: c.exit_code().unwrap_or(NtStatus::PENDING.to_raw()),
        client_id: ClientId { unique_process: c.pid as u64, unique_thread: c.tid as u64 },
        ..Default::default()
    });
    Some(Ok(v))
}

/// `NtQueryInformationProcess` of a child, or the current process's
/// `ProcessTimes` and `ProcessWow64Information` (`None`: the current process's other classes, for
/// `info::query_process`).
pub(crate) fn query(b: &NtLayer, h: Handle, class: u32, length: u32, buffer: u64) -> Option<Result<Vec<u8>, NtStatus>> {
    use nt_types::memory::{PROCESS_BASIC_INFORMATION, PROCESS_TIMES, PROCESS_WOW64_INFORMATION};
    let size = match class {
        PROCESS_BASIC_INFORMATION => ProcessBasicInformation::SIZE,
        PROCESS_TIMES => KernelUserTimes::SIZE,
        PROCESS_WOW64_INFORMATION => size_of::<u64>(),
        _ => {
            return match process_of(b, h, 0) {
                Ok(Proc::Child(_)) => Some(Err(NtStatus::NOT_SUPPORTED)),
                _ => None,
            };
        }
    };
    let p = match process_of(b, h, 0) {
        Ok(Proc::Current) if class == PROCESS_BASIC_INFORMATION => return None,
        Err(_) => return None,
        Ok(p) => p,
    };
    Some((|| {
        if length as usize != size {
            return Err(NtStatus::INFO_LENGTH_MISMATCH);
        }
        if !buffer.is_multiple_of(4) {
            return Err(NtStatus::DATATYPE_MISALIGNMENT);
        }
        // The rights: re-checked now that the class is known.
        if !h.is_pseudo() {
            process_of(b, h, pr::QUERY_LIMITED_INFORMATION)?;
        }
        if class == PROCESS_WOW64_INFORMATION {
            let peb32 = match &p {
                Proc::Current => b.wow64_peb,
                Proc::Child(c) => b.engine.family().map_or(0, |f| f.wow64_peb_of_pid(c.pid)),
            };
            return Ok(u64::from(peb32).to_le_bytes().to_vec());
        }
        if class == PROCESS_TIMES {
            let [create_time, exit_time, kernel_time, user_time] = match &p {
                Proc::Current => {
                    let (user, kernel) = sys::process::self_times();
                    [b.create_time, 0, kernel, user]
                }
                Proc::Child(c) => c.times(),
            };
            return Ok(to_bytes(&KernelUserTimes {
                create_time: create_time as i64,
                exit_time: exit_time as i64,
                kernel_time: kernel_time as i64,
                user_time: user_time as i64,
            }));
        }
        let Proc::Child(c) = p else { unreachable!("the current process's basic class is info's") };
        // The PEB of a debuggee (D1326), in the width of the caller; no
        // address is given for another process.
        let peb = match b.debuggee(c.pid) {
            Some(l) if l.wow64() && b.wow64_peb != 0 => {
                b.engine.family().map_or(0, |f| u64::from(f.wow64_peb_of_pid(c.pid)))
            }
            l => l.map_or(0, |l| l.peb()),
        };
        Ok(to_bytes(&ProcessBasicInformation {
            exit_status: c.exit_status()?,
            peb_base_address: peb,
            affinity_mask: crate::info::affinity_mask(b.system.number_of_processors),
            base_priority: crate::info::NORMAL_PRIORITY as i32,
            unique_process_id: c.pid as u64,
            inherited_from_unique_process_id: c.parent_pid as u64,
            ..Default::default()
        }))
    })())
}

/// `NtQueryInformationProcess(ProcessImageFileNameWin32)` (D543), and
/// `ProcessImageFileName` with `device` (D1118), which gives the path in
/// device form (Learn's `GetProcessImageFileName`): the main image's path as
/// a `UNICODE_STRING` whose buffer follows it, for the process itself or a
/// family member, with `PROCESS_QUERY_LIMITED_INFORMATION`. A buffer too
/// small is `STATUS_INFO_LENGTH_MISMATCH` with the size in `ReturnLength`; a
/// member whose path was too long to record is `STATUS_NAME_TOO_LONG`.
pub(crate) fn image_name(
    b: &NtLayer,
    h: Handle,
    device: bool,
    length: u32,
    buffer: u64,
    return_length: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let mut units = match process_of(b, h, pr::QUERY_LIMITED_INFORMATION)? {
        Proc::Current => b.image_path.clone(),
        Proc::Child(c) => {
            let f = b.engine.family().ok_or(NtStatus::UNSUCCESSFUL)?;
            f.image_path_of_pid(c.pid)?.ok_or(NtStatus::UNSUCCESSFUL)?
        }
    };
    if device {
        let path = String::from_utf16_lossy(&units);
        units = crate::vfs::Root::device_path(&path).ok_or(NtStatus::UNSUCCESSFUL)?.encode_utf16().collect();
    }
    let size = UnicodeString::SIZE + 2 * units.len() + 2;
    let mut outputs = Vec::new();
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, size as u32));
    }
    if (length as usize) < size {
        return Ok(NtReply::Out { status: NtStatus::INFO_LENGTH_MISMATCH, outputs });
    }
    if !buffer.is_multiple_of(8) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    // The string, its text right after it, then a NUL.
    let at = buffer + UnicodeString::SIZE as u64;
    let mut out = to_bytes(&crate::objects::self_relative(units.len(), at, 2, false));
    out.extend(crate::objects::utf16_le(&units));
    out.extend([0, 0]);
    outputs.insert(0, Output::new(buffer, out));
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

/// The handle entry for a new handle to `object`.
fn entry(object: Object, access: u32, attributes: u32) -> Entry {
    Entry { object, access: Access(access), inherit: attributes & OBJ_INHERIT != 0, protect: false }
}

/// The object of the process `pid`: this one, a child this process holds, or
/// another live member of its family; any other is `STATUS_INVALID_PARAMETER`,
/// and the system's own, which lists have (D832), `STATUS_ACCESS_DENIED`
/// (native run 52106714478, D1417).
pub(crate) fn object_of_pid(b: &mut NtLayer, pid: u32) -> Result<Object, NtStatus> {
    let id = u64::from(pid);
    if id == b.process_id {
        return Ok(Object::Process);
    }
    let held = b.child(id).or_else(|| b.member(id));
    let found = if held.is_some() { held } else { open_member(b, pid)? };
    const SYSTEM: u32 = 4;
    let missing = if pid == SYSTEM { NtStatus::ACCESS_DENIED } else { NtStatus::INVALID_PARAMETER };
    found.map(Object::Child).ok_or(missing)
}

/// `NtOpenProcess` (D278, D534): the current process, a child this process
/// holds, or another live member of its family; any other id is
/// `STATUS_INVALID_PARAMETER`.
pub(crate) fn open(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    access: u32,
    object: &ObjectAttributes,
    client_id: Option<(u64, u64)>,
) -> Result<NtReply, NtStatus> {
    if object.name.is_some() {
        return Err(NtStatus::INVALID_PARAMETER_MIX);
    }
    let Some((pid, _tid)) = client_id else { return Err(NtStatus::INVALID_PARAMETER_MIX) };
    if object.attributes & !nt_types::file::OBJ_VALID_ATTRIBUTES != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let access = pr::MAPPING.map(access & !nt_types::file::access::MAXIMUM_ALLOWED)
        | if access & nt_types::file::access::MAXIMUM_ALLOWED != 0 { PROCESS_ALL_ACCESS } else { 0 };
    if access & !pr::VALID != 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let found = object_of_pid(b, u32::try_from(pid).map_err(|_| NtStatus::INVALID_PARAMETER)?)?;
    let handle = b.handles.insert_entry(entry(found, access, object.attributes))?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// A member process object for the live family member `pid` (D534): the
/// pidfd is kept only if the member still holds its slot and its liveness
/// lock after it was made. `None` if there is no such member.
fn open_member(b: &mut NtLayer, pid: u32) -> Result<Option<Arc<ChildProcess>>, NtStatus> {
    let Some(f) = b.engine.family().cloned() else { return Ok(None) };
    let Some(r) = f.live_member_of_pid(pid) else { return Ok(None) };
    let Ok(pidfd) = sys::process::pidfd_open(r.host_pid) else { return Ok(None) };
    if !f.member_still_live(&r) {
        return Ok(None);
    }
    let m = Arc::new(ChildProcess::of_member(&b.engine, pid, r, pidfd)?);
    b.members.retain(|w| w.strong_count() > 0);
    b.members.push(Arc::downgrade(&m));
    b.member_watches.push(m.clone());
    Ok(Some(m))
}

/// `NtGetNextProcess` (D278): the current process, then the children this
/// process holds, in creation order (`Flags` 1 walks backwards).
pub(crate) fn get_next(
    b: &mut NtLayer,
    process: Handle,
    access: u32,
    attributes: u32,
    flags: u32,
    handle_out: GuestPtr<Handle>,
) -> Result<NtReply, NtStatus> {
    if flags & !pr::NEXT_FLAGS_VALID != 0 || attributes & !nt_types::file::OBJ_VALID_ATTRIBUTES != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut order: Vec<Option<Arc<ChildProcess>>> = vec![None];
    order.extend(b.live_children().into_iter().map(Some));
    if flags & 1 != 0 {
        order.reverse();
    }
    let start = if process == Handle::NULL {
        0
    } else {
        let at = match process_of(b, process, 0)? {
            Proc::Current => order.iter().position(Option::is_none),
            Proc::Child(c) => order.iter().position(|o| o.as_ref().is_some_and(|o| Arc::ptr_eq(o, &c))),
        };
        at.map_or(order.len(), |i| i + 1)
    };
    let Some(next) = order.get(start) else { return Err(NtStatus::NO_MORE_ENTRIES) };
    let access = pr::MAPPING.map(access);
    let object = match next {
        None => Object::Process,
        Some(c) => Object::Child(c.clone()),
    };
    let handle = b.handles.insert_entry(entry(object, access, attributes))?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

impl NtLayer {
    /// Resolve the parent and job list attributes of a creation (D1110),
    /// before anything is launched. The parent needs
    /// `PROCESS_CREATE_PROCESS` and each job `JOB_OBJECT_ASSIGN_PROCESS`
    /// (documented). The parent must be this process or a live member of its
    /// family; the handles of another process cannot be inherited here, so
    /// `inherit` with one is `STATUS_NOT_SUPPORTED`.
    pub fn child_links(&self, parent: Option<Handle>, jobs: &[Handle], inherit: bool) -> Result<ChildLinks, NtStatus> {
        let mut links = ChildLinks::default();
        if let Some(h) = parent
            && let Proc::Child(p) = process_of(self, h, pr::CREATE_PROCESS)?
        {
            if !p.running() {
                return Err(NtStatus::PROCESS_IS_TERMINATING);
            }
            if inherit {
                return Err(NtStatus::NOT_SUPPORTED);
            }
            let f = self.engine.family().ok_or(NtStatus::NOT_SUPPORTED)?;
            links.parent_member = Some(f.live_member_of_pid(p.pid).ok_or(NtStatus::PROCESS_IS_TERMINATING)?);
            links.parent = Some(p);
        }
        links.jobs = jobs.iter().map(|&h| crate::jobs::assignable(self, h)).collect::<Result<_, _>>()?;
        Ok(links)
    }

    /// Publish a child the runtime launched (D278): its process and initial
    /// thread handles with these access masks and `OBJ_INHERIT` attributes.
    pub fn insert_child(
        &mut self,
        spec: ChildSpec,
        process: (u32, u32),
        thread: (u32, u32),
    ) -> Result<(Arc<ChildProcess>, Handle, Handle), NtStatus> {
        let mut spec = spec;
        let links = std::mem::take(&mut spec.links);
        let parent_pid = links.parent_pid().unwrap_or(self.process_id as u32);
        let c = Arc::new(ChildProcess::new(&self.engine, parent_pid, spec)?);
        let ph = self.handles.insert_entry(entry(Object::Child(c.clone()), process.0, process.1))?;
        let th = match self.handles.insert_entry(entry(Object::ChildThread(c.clone()), thread.0, thread.1)) {
            Ok(h) => h,
            Err(s) => {
                let _ = self.handles.remove(ph);
                return Err(s);
            }
        };
        self.children.retain(|w| w.strong_count() > 0);
        self.children.push(Arc::downgrade(&c));
        // A job object is one of what the parent attribute's process gives
        // (documented): its jobs known here, else this process's.
        match &links.parent {
            Some(p) => crate::jobs::join_jobs_of(self, p, &c),
            None => crate::jobs::join_own(self, &c),
        }
        for j in &links.jobs {
            j.core.add(&c, &[]);
        }
        // Its end has the code this process sees (D1326).
        if let Some(l) = self.debuggee(c.pid) {
            l.adopt(&c);
        }
        Ok((c, ph, th))
    }

    /// The child with Windows process id `pid` that this process still
    /// holds an object for.
    fn child(&self, pid: u64) -> Option<Arc<ChildProcess>> {
        self.children.iter().filter_map(Weak::upgrade).find(|c| c.pid as u64 == pid)
    }

    /// A member process object (D534) this process still holds for `pid`.
    fn member(&self, pid: u64) -> Option<Arc<ChildProcess>> {
        self.members.iter().filter_map(Weak::upgrade).find(|c| c.pid as u64 == pid)
    }

    /// Member process objects opened since the last call (D534): the
    /// runtime watches their pidfds, as it does a new child's.
    pub fn take_member_watches(&mut self) -> Vec<Arc<ChildProcess>> {
        std::mem::take(&mut self.member_watches)
    }

    fn live_children(&self) -> Vec<Arc<ChildProcess>> {
        self.children.iter().filter_map(Weak::upgrade).collect()
    }

    /// The process of a runtime call on process memory (`NtReadVirtualMemory`,
    /// D988): this process, by its pseudo handle or a handle with `needed`
    /// access. A thread handle is `STATUS_OBJECT_TYPE_MISMATCH`; another
    /// process's memory is `STATUS_NOT_SUPPORTED`.
    pub fn own_process(&self, h: Handle, needed: u32) -> Result<(), NtStatus> {
        match process_of(self, h, needed)? {
            Proc::Current => Ok(()),
            Proc::Child(_) => Err(NtStatus::NOT_SUPPORTED),
        }
    }

    /// The process's creation time (an NT system time), for `ProcessTimes`;
    /// the runtime records it at start.
    pub fn set_create_time(&mut self, t: u64) {
        self.create_time = t;
    }
}
