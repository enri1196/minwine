//! A debuggee, as its debugger knows it (D1326).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use nt_types::NtStatus;
use nt_types::debug::state;

use super::DebugObject;
use super::wire::{Connection, Message, event, op};
use crate::family::MemberRef;
use crate::process::ChildProcess;
use crate::sync::{Engine, SyncBackend, SyncObject};

/// How long the exit code of a child that ended may take to be read.
const REAP: Duration = Duration::from_secs(2);

/// How often the thread of a debuggee that was let go looks for handles to its
/// threads.
const LET_GO: Duration = Duration::from_millis(500);

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A thread of a debuggee.
#[derive(Debug)]
pub struct RemoteThread {
    pub pid: u32,
    pub tid: u32,
    link: Weak<Link>,
    /// Set once it has ended.
    pub exited: SyncObject,
    code: Mutex<Option<u32>>,
}

impl RemoteThread {
    /// Its exit code, once the debugger was told of its end.
    pub fn exit_code(&self) -> Option<u32> {
        *lock(&self.code)
    }

    pub(crate) fn link(&self) -> Result<Arc<Link>, NtStatus> {
        self.link.upgrade().ok_or(NtStatus::THREAD_IS_TERMINATING)
    }
}

#[derive(Debug, Default)]
struct Answer {
    message: Option<Message>,
    /// The connection has ended.
    gone: bool,
}

/// One debuggee: its connection and what was learnt of it.
#[derive(Debug)]
pub struct Link {
    pub pid: u32,
    pub host_pid: i32,
    /// Its first thread.
    pub main_tid: u32,
    /// It is a 32-bit program; its PEB. Known once it is built.
    wow64: AtomicBool,
    peb: AtomicU64,
    conn: Connection,
    engine: Engine,
    member: Option<MemberRef>,
    /// One request at a time.
    turn: Mutex<()>,
    answer: Mutex<Answer>,
    answered: Condvar,
    /// The debugger let it go: what it does then is no event.
    pub(super) detached: AtomicBool,
    /// Its creation and its end were reported.
    created: AtomicBool,
    ended: AtomicBool,
    threads: Mutex<BTreeMap<u32, Arc<RemoteThread>>>,
    /// Whose breakpoint a 64-bit debugger has yet to find in 64-bit code: the
    /// first thread of a new 32-bit process, and those that break in.
    native: Mutex<Vec<u32>>,
    /// The child it is, if this process created it.
    child: Mutex<Option<Arc<ChildProcess>>>,
}

impl Link {
    /// The debuggee that said `hello`.
    fn new(engine: &Engine, conn: Connection, hello: &Message) -> Link {
        let [pid, host_pid, ..] = hello.args;
        let member = engine.family().and_then(|f| f.live_member_of_pid(pid as u32));
        Link {
            pid: pid as u32,
            host_pid: host_pid as i32,
            main_tid: hello.tid,
            wow64: AtomicBool::new(false),
            peb: AtomicU64::new(0),
            conn,
            engine: engine.clone(),
            member,
            turn: Mutex::default(),
            answer: Mutex::default(),
            answered: Condvar::new(),
            detached: AtomicBool::new(false),
            created: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            threads: Mutex::default(),
            native: Mutex::default(),
            child: Mutex::default(),
        }
    }

    /// It is a 32-bit program.
    pub fn wow64(&self) -> bool {
        self.wow64.load(Ordering::Relaxed)
    }

    /// Its PEB, 0 if it is not known.
    pub fn peb(&self) -> u64 {
        self.peb.load(Ordering::Relaxed)
    }

    fn learn(&self, peb: u64, wow64: bool) {
        self.wow64.store(wow64, Ordering::Relaxed);
        self.peb.store(peb, Ordering::Relaxed);
    }

    /// Wait until the process is built.
    pub fn wait_ready(&self) -> Result<(), NtStatus> {
        let m = self.call(&Message::new(op::READY, 0, &[]))?;
        self.learn(m.args[0], m.args[1] != 0);
        Ok(())
    }

    /// [`Link::ask`], with an answer that is an error as the error.
    pub fn call(&self, m: &Message) -> Result<Message, NtStatus> {
        let m = self.ask(m)?;
        if m.status().is_error() { Err(m.status()) } else { Ok(m) }
    }

    /// Ask the debuggee, and wait for its answer. Never with the NT layer's
    /// lock held.
    pub fn ask(&self, m: &Message) -> Result<Message, NtStatus> {
        let _turn = lock(&self.turn);
        lock(&self.answer).message = None;
        self.conn.send(m).map_err(|_| NtStatus::PROCESS_IS_TERMINATING)?;
        let mut a = lock(&self.answer);
        loop {
            if let Some(m) = a.message.take() {
                return Ok(m);
            }
            if a.gone {
                return Err(NtStatus::PROCESS_IS_TERMINATING);
            }
            a = self.answered.wait(a).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Tell the debuggee something it does not answer. One that is gone does
    /// not hear it.
    pub(super) fn tell(&self, m: &Message) {
        let _ = self.conn.send(m);
    }

    /// End the debuggee with `code`: it does so itself, so that its end is an
    /// event.
    pub(crate) fn terminate(&self, code: u32) {
        self.tell(&Message::new(op::TERMINATE_PROCESS, 0, &[u64::from(code)]));
    }

    /// End the connection: the debuggee ends or goes on, as it was told.
    pub(super) fn close(&self) {
        self.conn.close();
    }

    /// This process created the debuggee.
    pub(crate) fn adopt(&self, child: &Arc<ChildProcess>) {
        *lock(&self.child) = Some(child.clone());
    }

    /// The object of its thread `tid`.
    pub fn thread(self: &Arc<Link>, tid: u32) -> Result<Arc<RemoteThread>, NtStatus> {
        let mut threads = lock(&self.threads);
        if let Some(t) = threads.get(&tid) {
            return Ok(t.clone());
        }
        let exited = self.engine.create_event(true, false).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        let t =
            Arc::new(RemoteThread { pid: self.pid, tid, link: Arc::downgrade(self), exited, code: Mutex::new(None) });
        threads.insert(tid, t.clone());
        Ok(t)
    }

    /// Was its thread `tid` told of?
    pub(super) fn knows(&self, tid: u32) -> bool {
        lock(&self.threads).contains_key(&tid)
    }

    /// How often a 64-bit debugger finds the breakpoint `m` of this 32-bit
    /// process as one of 64-bit code before it is 32-bit code's, and whether
    /// it is that at all (native run 52106714478, D1417): the breakpoint a new
    /// process stops at is there in both kinds, the one of a thread that breaks
    /// in only in the first.
    pub(super) fn native_break(&self, m: &Message) -> (bool, bool) {
        let code = m.data.first_chunk::<4>().map_or(0, |c| u32::from_le_bytes(*c));
        match m.state() {
            // One that was there already has no start address.
            Some(state::CREATE_PROCESS) if m.args[event::START] != 0 => lock(&self.native).push(m.tid),
            Some(state::CREATE_THREAD) if m.args[event::START] > u32::MAX.into() => lock(&self.native).push(m.tid),
            Some(state::EXCEPTION) if code == NtStatus::BREAKPOINT.to_raw() => {
                let mut n = lock(&self.native);
                if let Some(i) = n.iter().position(|&t| t == m.tid) {
                    n.remove(i);
                    return (true, m.tid == self.main_tid);
                }
            }
            _ => {}
        }
        (false, true)
    }

    /// Its thread `tid` ends with `code`: the debugger was told.
    pub(super) fn thread_ending(&self, tid: u32, code: u32) {
        if let Some(t) = lock(&self.threads).get(&tid) {
            lock(&t.code).get_or_insert(code);
        }
    }

    /// Its thread `tid` has ended.
    pub(super) fn thread_ended(&self, tid: u32, code: u32) {
        if let Some(t) = lock(&self.threads).get(&tid) {
            lock(&t.code).get_or_insert(code);
            let _ = self.engine.set_event(&t.exited);
        }
    }

    /// The process has ended, and every thread with it.
    fn process_ended(&self, code: u32) {
        for t in lock(&self.threads).values() {
            lock(&t.code).get_or_insert(code);
            let _ = self.engine.set_event(&t.exited);
        }
    }

    /// Wait until the process has ended (true) or, if the debugger let it go,
    /// no handle to a thread of it is left: nobody asks for its end then.
    fn watched(&self) -> bool {
        let Ok(pidfd) = sys::process::pidfd_open(self.host_pid) else { return true };
        loop {
            // The debugger closes its handles after it let go.
            let held = lock(&self.threads).values().any(|t| Arc::strong_count(t) > 1);
            if self.detached.load(Ordering::Relaxed) && !held {
                return false;
            }
            let limit = self.detached.load(Ordering::Relaxed).then_some(LET_GO);
            if !matches!(sys::notify::wait_readable(&pidfd, limit), Ok(false)) {
                return true;
            }
        }
    }

    /// Wait until the process has ended: its exit code, as far as this
    /// process can know it.
    fn wait_end(&self) -> u32 {
        if let Ok(pidfd) = sys::process::pidfd_open(self.host_pid) {
            let _ = sys::notify::wait_readable(&pidfd, None);
        }
        let child = lock(&self.child).clone();
        let code = match child {
            Some(c) => {
                let limit = Instant::now() + REAP;
                while c.exit_code().is_none() && Instant::now() < limit {
                    std::thread::sleep(Duration::from_millis(1));
                }
                c.exit_code()
            }
            None => self.member.and_then(|r| self.engine.family()?.member_exit_code(&r)),
        };
        code.unwrap_or(NtStatus::UNSUCCESSFUL.to_raw())
    }

    /// Serve the connection of one debuggee until it ends.
    pub(super) fn serve(object: &DebugObject, conn: Connection, nonce: u64) {
        let Some(hello) = conn.receive().filter(|m| m.op == op::HELLO && m.args[2] == nonce) else { return };
        let link = Arc::new(Link::new(&object.engine, conn, &hello));
        if !object.join(&link) {
            return;
        }
        while let Some(m) = link.conn.receive() {
            match m.state() {
                Some(s) => {
                    match s {
                        state::CREATE_PROCESS => {
                            link.learn(m.args[event::PEB], m.args[event::WOW64] != 0);
                            link.created.store(true, Ordering::Relaxed);
                        }
                        state::EXIT_PROCESS => link.ended.store(true, Ordering::Relaxed),
                        _ => {}
                    }
                    object.push(&link, m);
                }
                None if m.op == op::ANSWER => {
                    lock(&link.answer).message = Some(m);
                    link.answered.notify_all();
                }
                None => {}
            }
        }
        lock(&link.answer).gone = true;
        link.answered.notify_all();
        if !link.watched() {
            return;
        }
        let code = link.wait_end();
        // One that was killed could not say so. Windows does not report the
        // end of a process whose creation it did not.
        let told = link.ended.load(Ordering::Relaxed) || !link.created.load(Ordering::Relaxed);
        if !told && !link.detached.load(Ordering::Relaxed) {
            object.push(&link, Message::event(state::EXIT_PROCESS, link.main_tid, &[u64::from(code)]));
        }
        link.process_ended(code);
    }
}
