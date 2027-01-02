//! A process that is debugged (D1326): the debuggee's side of the connection
//! to its debugger (`nt_layer::debug::wire`).
//!
//! - One host thread, the agent's, exists only while there is a debugger. It
//!   answers what the debugger asks: memory here, threads through the NT layer
//!   (`nt_layer::debug::serve`).
//! - The thread something happens to reports it itself. It takes the turn, so
//!   that there is one event at a time, stops the other threads where they are
//!   (`sys::park`'s hold, apart from the program's suspend counts), sends the
//!   event and waits until the debugger continues it.
//! - What a program that is not debugged pays is a load of
//!   [`Debugged::active`] where a thread starts or ends and a DLL comes or
//!   goes. ntdll asks nothing for an exception: it looks at a flag in
//!   `KUSER_SHARED_DATA`.
//! - Another process asks to debug this one through the prefix's shared state
//!   and rings the owner thread's bell ([`OwnerBell`]).

use std::collections::{BTreeMap, BTreeSet};
use std::mem::offset_of;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::Duration;

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, MemError, to_bytes};
use nt_abi::local::{CreateThread, LocalRequest};
use nt_abi::{NtReply, Output};
use nt_layer::debug::wire::{Connection, MAX_COPY, Message, event, op, text};
use nt_layer::debug::{link::Link, serve};
use nt_layer::family::DebuggerPlace;
use nt_layer::{Blocking, Handled, Unblocked};
use nt_types::abi::{
    ClientId, Context, Context32, ExceptionRecord, ExceptionRecord32, KuserSharedDataPage, Peb, Plain,
};
use nt_types::debug::{report, state};
use nt_types::sync::process as pr;
use nt_types::{Handle, NtStatus};
use pe_core::image::{ImageHeaders, Reader};
use sys::gate::GateResult;

use crate::dispatch::{Runtime, blocked, lock, reply, status};
use crate::local;
use crate::threads::{self, ThreadInfo};
use crate::vm::{Host, Protect};

/// A process's debugging, off for almost every one.
#[derive(Default)]
pub(crate) struct Debugged {
    /// There is a debugger.
    active: AtomicBool,
    agent: Mutex<Agency>,
}

#[derive(Default)]
struct Agency {
    agent: Option<Arc<Agent>>,
    built: Built,
}

/// How far the process's start has come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Built {
    #[default]
    No,
    /// Its memory and its first thread are there; the PEB.
    Yes(u64),
    /// Its first thread is on its way into guest code.
    Runs(u64),
}

/// ntdll's export where the thread starts that a debugger that came makes.
const BREAK_IN: &str = "DbgUiRemoteBreakin";

/// The headers of a loaded image.
struct Loaded<'a, M: ?Sized>(&'a M);

impl<M: GuestMemory + ?Sized> Reader for Loaded<'_, M> {
    type Error = MemError;

    fn read_u16(&self, at: u64) -> Result<u16, MemError> {
        self.0.read_u16(at)
    }

    fn read_u32(&self, at: u64) -> Result<u32, MemError> {
        self.0.read_u32(at)
    }
}

/// What the debugger was told of.
#[derive(Default)]
struct Known {
    /// The process's creation: a thread has it to report.
    created: bool,
    /// The debugger was told of it. What else happens is reported after it.
    told: bool,
    /// The process ends: no thread of the program's runs on.
    ending: bool,
    /// Its end was reported, or is about to be.
    ended: bool,
    /// What the debugger's `TerminateProcess` ends it with.
    code: Option<u32>,
    threads: BTreeSet<u32>,
    modules: Vec<u64>,
}

#[derive(Default)]
struct Answer {
    /// The thread whose event is on its way, and the debugger's answer.
    tid: u32,
    status: Option<NtStatus>,
    /// No debugger any more.
    gone: bool,
}

struct Agent {
    conn: Connection,
    /// The debugger came to a process that was there already
    /// (`DebugActiveProcess`), however far that is.
    attached: bool,
    /// The process ends with its debugger.
    kill: AtomicBool,
    /// Whose event it is.
    turn: Mutex<()>,
    known: Mutex<Known>,
    /// `known.told` was set, or there is no debugger any more.
    began: Condvar,
    answer: Mutex<Answer>,
    answered: Condvar,
    /// What [`op::READY`] answers, once it is known; asked before that.
    ready: Mutex<(Option<[u64; 2]>, bool)>,
    /// The registers of the threads whose exception the debugger looks at.
    contexts: Mutex<BTreeMap<u32, Box<Context>>>,
    /// Where the threads that a 64-bit debugger of this 32-bit process makes
    /// to break in start for it.
    break_in: AtomicU64,
}

impl Agent {
    /// The debugger answered thread `tid`'s event.
    fn go_on(&self, tid: u32, status: NtStatus) {
        let mut a = lock(&self.answer);
        if a.tid == tid {
            a.status = Some(status);
            self.answered.notify_all();
        }
    }

    fn debugger_gone(&self) {
        lock(&self.answer).gone = true;
        self.answered.notify_all();
        // Under its lock: a thread that waits for it has seen `gone` or is
        // woken.
        let _k = lock(&self.known);
        self.began.notify_all();
    }

    /// Wait until the debugger was told of the process, which is always the
    /// first event.
    fn wait_told(&self) {
        let mut k = lock(&self.known);
        while !k.told && !lock(&self.answer).gone {
            k = self.began.wait(k).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// The calling thread's turn is no more: its process ends, or it was to
    /// park while it waited (`NtTerminateProcess(0)`).
    fn over(&self) -> bool {
        lock(&self.known).ending || threads::current().is_some_and(|c| c.info.park.requested())
    }

    /// Send the event `m` and wait for the debugger. `None`: there is none.
    fn tell(&self, m: &Message) -> Option<NtStatus> {
        self.tell_then(m, || {})
    }

    /// [`Agent::tell`], with `sent` once the event is on its way.
    fn tell_then(&self, m: &Message, sent: impl FnOnce()) -> Option<NtStatus> {
        {
            let mut a = lock(&self.answer);
            if a.gone {
                return None;
            }
            (a.tid, a.status) = (m.tid, None);
        }
        // An end that cannot be told is seen by the reader too.
        self.conn.send(m).ok()?;
        if m.state() == Some(state::CREATE_PROCESS) {
            lock(&self.known).told = true;
            self.began.notify_all();
        }
        sent();
        let mut a = lock(&self.answer);
        while a.status.is_none() && !a.gone {
            a = self.answered.wait(a).unwrap_or_else(PoisonError::into_inner);
        }
        a.status.take()
    }

    /// [`Agent::tell`] with the threads held already: one to be looked at
    /// later is told of again at once.
    fn tell_held(&self, m: &Message) {
        while self.tell(m) == Some(NtStatus::DBG_REPLY_LATER) {}
    }

    fn is_ready(&self, peb: u64, wow64: bool) {
        let mut r = lock(&self.ready);
        let args = [peb, u64::from(wow64)];
        if r.0.replace(args).is_none() && r.1 {
            let _ = self.conn.send(&Message::answer(NtStatus::SUCCESS, &args, Vec::new()));
        }
    }
}

/// The threads an event stops, until it is dropped.
struct Held(Vec<Arc<ThreadInfo>>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.iter().for_each(|t| t.park.release());
    }
}

/// The bell of the process's owner thread, which a debugger rings.
struct OwnerBell<H: Host> {
    family: Arc<nt_layer::family::Family>,
    rt: Weak<Runtime<H>>,
}

impl<H: Host> ::platform::service::Bell for OwnerBell<H> {
    fn seen(&self) -> u32 {
        self.family.owner_bell()
    }
    fn ring(&self) {
        self.family.ring_owner_bell();
    }
    fn wait(&self, seen: u32, timeout: Option<Duration>) {
        const LONG: Duration = Duration::from_secs(3600);
        self.family.wait_owner_bell(seen, timeout.unwrap_or(LONG));
    }
    fn serve(&self) {
        // The process's memory is looked at on this thread too.
        if let Some(place) = self.family.take_debug_request()
            && let Ok(_alt) = sys::signals::install_fault_handlers()
            && let Some(rt) = self.rt.upgrade()
            && let Err(e) = rt.come_to_debugger(&place, true)
        {
            rt.log(&format!("DebugActiveProcess: the debugger cannot be reached: {e}"));
            self.family.debugger_gone();
        }
    }
}

impl<H: Host> Runtime<H> {
    /// The bell for the owner thread, if other processes can ring it.
    pub(crate) fn owner_bell(self: &Arc<Self>) -> Option<Arc<dyn ::platform::service::Bell>> {
        let family = self.in_process.as_ref()?.with_nt_layer(|nt| nt.engine().family().cloned())?;
        Some(Arc::new(OwnerBell { family, rt: Arc::downgrade(self) }))
    }

    fn agent(&self) -> Option<Arc<Agent>> {
        if !self.debug.active.load(Ordering::Relaxed) {
            return None;
        }
        lock(&self.debug.agent).agent.clone()
    }

    /// Connect to the debugger at `place`, which has this process from now
    /// on. One it is `attached` to is told of as it is, suspended or not, as
    /// soon as it is built.
    pub(crate) fn come_to_debugger(self: &Arc<Self>, place: &DebuggerPlace, attached: bool) -> std::io::Result<()> {
        let conn = Connection::to(place)?;
        let threads = self.debug_threads();
        let main = threads.first().map_or(self.ctx.tid, |t| t.0);
        let hello = [u64::from(self.ctx.pid), u64::from(std::process::id()), place.nonce];
        conn.send(&Message::new(op::HELLO, main, &hello))?;
        let agent = Arc::new(Agent {
            conn,
            attached,
            kill: AtomicBool::new(false),
            turn: Mutex::default(),
            known: Mutex::default(),
            began: Condvar::new(),
            answer: Mutex::default(),
            answered: Condvar::new(),
            ready: Mutex::default(),
            contexts: Mutex::default(),
            break_in: AtomicU64::new(0),
        });
        let (rt, a) = (self.clone(), agent.clone());
        std::thread::Builder::new()
            .name("minwine-debuggee".into())
            .spawn(move || rt.host_thread(|| rt.serve_debugger(&a)))?;
        let built = {
            let mut d = lock(&self.debug.agent);
            d.agent = Some(agent.clone());
            self.debug.active.store(true, Ordering::SeqCst);
            d.built
        };
        if let Built::Yes(peb) | Built::Runs(peb) = built {
            self.show_debugger(peb, true);
            self.tell_attached(agent, peb)?;
        }
        Ok(())
    }

    /// Tell the debugger that came to the process of what there is, on a
    /// thread of its own: the calling one goes on. Only then does the
    /// debugger's `DebugActiveProcess` return: the first event waits for it.
    fn tell_attached(self: &Arc<Self>, agent: Arc<Agent>, peb: u64) -> std::io::Result<()> {
        lock(&agent.known).created = true;
        let rt = self.clone();
        std::thread::Builder::new().name("minwine-attach".into()).spawn(move || {
            rt.host_thread(|| match sys::signals::install_fault_handlers() {
                Ok(_alt) => rt.report_running(&agent, peb),
                Err(_) => agent.conn.close(),
            });
        })?;
        Ok(())
    }

    /// The process has its memory, its PEB at `peb` and its first thread.
    pub(crate) fn debug_built(&self, peb: u64) {
        let agent = {
            let mut d = lock(&self.debug.agent);
            d.built = Built::Yes(peb);
            d.agent.clone()
        };
        let Some(a) = agent else { return };
        self.show_debugger(peb, true);
        if !a.attached {
            a.is_ready(peb, self.is_wow64());
        } else if let Some(rt) = self.me.get().and_then(Weak::upgrade)
            && let Err(e) = rt.tell_attached(a.clone(), peb)
        {
            self.log(&format!("DebugActiveProcess: no thread for the debugger: {e}"));
            a.conn.close();
        }
    }

    /// The first thread, the calling one, is on its way into guest code.
    pub(crate) fn debug_started(&self) {
        let (agent, peb) = {
            let mut d = lock(&self.debug.agent);
            let Built::Yes(peb) = d.built else { return };
            d.built = Built::Runs(peb);
            (d.agent.clone(), peb)
        };
        let Some(a) = agent else { return };
        if !a.attached {
            let tid = self.tid();
            {
                let mut k = lock(&a.known);
                k.created = true;
                k.threads.insert(tid);
            }
            self.report(&a, self.process_event(tid, peb, true));
        }
        self.debug_modules();
    }

    /// Tell a debugger that came to a process already running what there is,
    /// with every thread stopped.
    fn report_running(&self, a: &Agent, peb: u64) {
        let _turn = lock(&a.turn);
        let _held = self.hold_others(0);
        let threads: Vec<_> = self.debug_threads().into_iter().filter(|t| !t.2).collect();
        // One whose threads are all hidden is told of nevertheless.
        let (first, new) = {
            let mut k = lock(&a.known);
            // One that started just now waits to report itself.
            let mut new = threads.into_iter().filter(|t| !k.threads.contains(&t.0)).collect::<Vec<_>>().into_iter();
            let first = new.next().map_or(self.ctx.tid, |t| t.0);
            k.threads.insert(first);
            k.threads.extend(new.as_slice().iter().map(|t| t.0));
            (first, new)
        };
        let process = self.process_event(first, peb, false);
        if a.tell_then(&process, || a.is_ready(peb, self.is_wow64())) == Some(NtStatus::DBG_REPLY_LATER) {
            a.tell_held(&process);
        }
        // ntdll comes before the threads, the other DLLs after them, and none
        // has a name (native run 52106714478, D1417).
        let (mut loaded, _) = self.module_events(a, first);
        loaded.iter_mut().for_each(|m| m.args[event::NAME] = 0);
        let (ntdll, others) = loaded.split_at(loaded.len().min(1));
        ntdll.iter().for_each(|m| a.tell_held(m));
        for (tid, start, _) in new {
            a.tell_held(&Message::event(state::CREATE_THREAD, tid, &[0, start]));
        }
        others.iter().for_each(|m| a.tell_held(m));
    }

    fn debug_threads(&self) -> Vec<(u32, u64, bool)> {
        self.in_process.as_ref().map(|g| g.with_nt_layer(|nt| nt.debug_threads())).unwrap_or_default()
    }

    fn hidden(&self, tid: u32) -> bool {
        self.in_process.as_ref().is_some_and(|g| g.with_nt_layer(|nt| nt.hidden_thread(tid)))
    }

    /// Show the program that it is debugged, or no more: `BeingDebugged` in
    /// its PEBs, and ntdll's flag.
    fn show_debugger(&self, peb: u64, debugged: bool) {
        const AT: u64 = offset_of!(Peb, being_debugged) as u64;
        const _: () = assert!(AT == Peb::x86_offset("being_debugged") as u64);
        let peb32 = self.wow64_process.get().map(|w| w.peb32);
        for p in std::iter::once(peb).chain(peb32) {
            let _ = self.mem.write(p + AT, &[u8::from(debugged)]);
        }
        self.set_kuser_flag(KuserSharedDataPage::DEBUGGED, debugged);
    }

    /// The process goes on without the debugger `a`.
    fn let_go(&self, a: &Agent) {
        let built = {
            let mut d = lock(&self.debug.agent);
            self.debug.active.store(false, Ordering::SeqCst);
            d.agent = None;
            d.built
        };
        if let Built::Yes(peb) | Built::Runs(peb) = built {
            self.show_debugger(peb, false);
        }
        a.debugger_gone();
        if let Some(g) = &self.in_process {
            g.with_nt_layer(|nt| {
                if let Some(f) = nt.engine().family() {
                    f.debugger_gone();
                }
            });
        }
    }

    // ----- events -----

    /// Stop every thread but `me` where it is.
    fn hold_others(&self, me: u32) -> Held {
        let others = self.threads.others(me);
        let stops: Vec<bool> = others.iter().map(|t| t.park.hold()).collect();
        for (t, _) in others.iter().zip(stops).filter(|(_, stops)| *stops) {
            // One that has gone answers no more.
            let _ = t.park.sync();
        }
        Held(others)
    }

    /// Report the event `m` of the calling thread, whose answer is the
    /// debugger's continue status; `None` without a debugger. A thread of a
    /// process that ends meanwhile does not come back: nothing is reported
    /// after the end, and the program does not run on.
    fn report(&self, a: &Agent, m: Message) -> Option<NtStatus> {
        loop {
            let answer = blocked(|| {
                if m.state() != Some(state::CREATE_PROCESS) {
                    a.wait_told();
                }
                let _turn = lock(&a.turn);
                if a.over() {
                    return None;
                }
                let held = self.hold_others(m.tid);
                let answer = a.tell(&m);
                if lock(&a.known).ending {
                    // The process ends: they do not run on either.
                    std::mem::forget(held);
                }
                answer
            });
            if a.over() {
                sys::park::park_now();
            }
            if answer != Some(NtStatus::DBG_REPLY_LATER) {
                return answer;
            }
            // Again once the thread, which the debugger suspended, goes on.
            if let Some(c) = threads::current() {
                blocked(|| c.info.park.sleep_while_suspended());
            }
        }
    }

    /// Where the debug information of the image at `base` is in its file, and
    /// how much: its COFF symbols, as Windows has it.
    fn debug_info(&self, base: u64) -> u64 {
        let read = || {
            let image = Loaded(&*self.mem);
            let h = ImageHeaders::new(&image, base + u64::from(ImageHeaders::e_lfanew(&image, base)?));
            Ok::<_, MemError>(u64::from(h.pointer_to_symbol_table()?) | u64::from(h.number_of_symbols()?) << 32)
        };
        read().unwrap_or(0)
    }

    /// The creation of the process, whose first thread is `tid`. The start
    /// address is given only for a new one (Learn: the debugger finds it NULL
    /// after `DebugActiveProcess`; native run 52106714478, D1417).
    fn process_event(&self, tid: u32, peb: u64, new: bool) -> Message {
        let exe = self.with_modules(|m, _| {
            m.loaded().iter().find(|m| m.is_exe).map(|m| (m.base, m.entry.unwrap_or(0), m.path.clone()))
        });
        let (base, entry, path) = exe.unwrap_or_default();
        let start = if new { entry } else { 0 };
        let args = [base, start, self.debug_info(base), peb, u64::from(self.is_wow64())];
        Message::event(state::CREATE_PROCESS, tid, &args).with(units(&path))
    }

    /// The events, of thread `tid`, of the DLLs that came and went since the
    /// last look, which the debugger is taken to know then.
    fn module_events(&self, a: &Agent, tid: u32) -> (Vec<Message>, Vec<Message>) {
        let now: Vec<_> = self.with_modules(|m, _| {
            let dlls = m.loaded().iter().filter(|m| !m.is_exe && !m.synthetic);
            dlls.map(|d| (d.base, m.name_pointer(d), d.path.clone())).collect()
        });
        let mut k = lock(&a.known);
        let gone = k.modules.iter().filter(|b| !now.iter().any(|m| m.0 == **b));
        let unloaded = gone.map(|&b| Message::event(state::UNLOAD_DLL, tid, &[b])).collect();
        let new = now.iter().filter(|m| !k.modules.contains(&m.0));
        let loaded = new
            .map(|(base, name, path)| {
                let mut args = [0; 4];
                args[event::BASE] = *base;
                args[event::DEBUG_INFO] = self.debug_info(*base);
                args[event::NAME] = *name;
                Message::event(state::LOAD_DLL, tid, &args).with(units(path))
            })
            .collect();
        k.modules = now.iter().map(|m| m.0).collect();
        (loaded, unloaded)
    }

    /// The calling thread loaded or unloaded DLLs.
    pub(crate) fn debug_modules(&self) {
        let Some(a) = self.agent() else { return };
        let tid = self.tid();
        if !lock(&a.known).created || self.hidden(tid) {
            return;
        }
        let (loaded, unloaded) = self.module_events(&a, tid);
        for m in unloaded.into_iter().chain(loaded) {
            self.report(&a, m);
        }
    }

    /// The calling thread is about to run `start`.
    pub(crate) fn debug_thread_started(&self, start: u64) {
        let Some(a) = self.agent() else { return };
        let tid = self.tid();
        if self.hidden(tid) {
            return;
        }
        let new = {
            let mut k = lock(&a.known);
            k.created && k.threads.insert(tid)
        };
        if new {
            let theirs = a.break_in.load(Ordering::Relaxed);
            let start = if theirs != 0 && self.ntdll_export(BREAK_IN) == Some(start) { theirs } else { start };
            self.report(&a, Message::event(state::CREATE_THREAD, tid, &[0, start]));
        }
    }

    /// The calling thread `tid` has ended with `code`, and is not the last.
    pub(crate) fn debug_thread_ended(&self, tid: u32, code: u32) {
        let Some(a) = self.agent() else { return };
        let known = lock(&a.known).threads.remove(&tid);
        if known && !self.hidden(tid) {
            self.report(&a, Message::event(state::EXIT_THREAD, tid, &[u64::from(code)]));
        }
    }

    /// Thread `tid` ended the others with `code`; with `process`, the process
    /// ends too.
    fn report_ends(&self, tid: u32, code: u32, process: bool) {
        let Some(a) = self.agent() else { return };
        if !lock(&a.known).created {
            return;
        }
        let late = blocked(|| {
            a.wait_told();
            let _turn = lock(&a.turn);
            // Before the others are held: they stay so once it has ended.
            if lock(&a.known).ended {
                return true;
            }
            let held = self.hold_others(tid);
            let others: Vec<u32> = {
                let mut k = lock(&a.known);
                k.ended = process;
                k.ending |= process;
                let others = k.threads.iter().copied().filter(|&t| t != tid).collect();
                k.threads.retain(|&t| t == tid);
                others
            };
            for t in others {
                a.tell_held(&Message::event(state::EXIT_THREAD, t, &[u64::from(code)]));
            }
            if process {
                a.tell_held(&Message::event(state::EXIT_PROCESS, tid, &[u64::from(code)]));
                // The others stay where they are until the process is gone.
                std::mem::forget(held);
            }
            false
        });
        // Another thread ends the process, with its code.
        if late {
            sys::park::park_now();
        }
    }

    /// The calling thread ended every other one with `code`.
    pub(crate) fn debug_others_ended(&self, code: u32) {
        self.report_ends(self.tid(), code, false);
    }

    /// The process ends with `code`, `tid` being its last thread.
    pub(crate) fn debug_process_ended(&self, tid: u32, code: u32) {
        self.report_ends(tid, code, true);
    }

    /// `MinwineDebugReport` (D1326): the exception of the calling thread whose
    /// `EXCEPTION_RECORD` and `CONTEXT` ntdll has at `record` and `context`.
    /// `DBG_CONTINUE`: the debugger dealt with it, and the thread goes on with
    /// the context as it is now.
    pub(crate) fn debug_report(&self, record: u64, context: u64, how: u32) -> GateResult {
        const UNHANDLED: NtStatus = NtStatus::DBG_EXCEPTION_NOT_HANDLED;
        let Some(a) = self.agent() else { return status(UNHANDLED) };
        let tid = self.tid();
        if self.hidden(tid) {
            return status(UNHANDLED);
        }
        let wow64 = self.is_wow64();
        let Some((record, mut given)) = self.read_exception(record, context, wow64) else {
            return status(NtStatus::ACCESS_VIOLATION);
        };
        // The processor is past an INT3 when it reports it; a handler of the
        // program finds the address of the instruction instead.
        if how & report::AFTER_BREAKPOINT != 0 {
            given.rip += 1;
        }
        // The context of an exception the program raises has no debug registers,
        // and the debugger may ask for them (D1656).
        if let (false, Some(t)) = (Context::selects_debug_registers(given.context_flags), self.threads.get(tid)) {
            given.set_debug_registers(t.park.debug_registers().get());
        }
        lock(&a.contexts).insert(tid, given);
        let first = u64::from(how & report::FIRST_CHANCE != 0);
        let answer = self.report(&a, Message::event(state::EXCEPTION, tid, &[first]).with(record));
        let now = lock(&a.contexts).remove(&tid);
        let handled = matches!(answer, Some(NtStatus::DBG_CONTINUE | NtStatus::DBG_EXCEPTION_HANDLED));
        let (true, Some(now)) = (handled, now) else { return status(UNHANDLED) };
        let bytes = if wow64 { to_bytes(&Context32::from_wide(&now)) } else { to_bytes(&*now) };
        status(self.mem.write(context, &bytes).map_or(NtStatus::ACCESS_VIOLATION, |()| NtStatus::DBG_CONTINUE))
    }

    /// The x64 `EXCEPTION_RECORD` and the context at `record` and `context`.
    fn read_exception(&self, record: u64, context: u64, wow64: bool) -> Option<(Vec<u8>, Box<Context>)> {
        let read = |at: u64, size: usize| {
            let mut b = vec![0u8; size];
            self.mem.read(at, &mut b).ok().map(|()| b)
        };
        if !wow64 {
            let c = Context::read_from(&read(context, Context::SIZE)?)?;
            return Some((read(record, size_of::<ExceptionRecord>())?, Box::new(c)));
        }
        let c = Context32::read_from(&read(context, Context32::SIZE)?)?;
        let r = ExceptionRecord32::read_from(&read(record, ExceptionRecord32::SIZE)?)?;
        let out = ExceptionRecord {
            exception_code: r.exception_code,
            exception_flags: r.exception_flags,
            exception_record: r.exception_record.into(),
            exception_address: r.exception_address.into(),
            number_parameters: r.number_parameters,
            exception_information: r.exception_information.map(Into::into),
            ..ExceptionRecord::default()
        };
        Some((to_bytes(&out), Box::new(c.to_wide())))
    }

    // ----- what the debugger asks -----

    /// The agent's thread: serve the debugger until it lets go or is gone.
    fn serve_debugger(self: &Arc<Self>, a: &Arc<Agent>) {
        // Memory that goes away while it is copied is an answer, no crash.
        let Ok(_alt) = sys::signals::install_fault_handlers() else {
            return self.let_go(a);
        };
        while let Some(m) = a.conn.receive() {
            match m.op {
                op::WELCOME | op::KILL_ON_CLOSE => a.kill.store(m.args[0] != 0, Ordering::Relaxed),
                op::CONTINUE => a.go_on(m.tid, NtStatus(m.args[0] as u32)),
                op::TERMINATE_PROCESS => {
                    // The threads whose event is yet to be continued do not
                    // run on then.
                    let code = m.args[0] as u32;
                    {
                        let mut k = lock(&a.known);
                        k.ending = true;
                        k.code.get_or_insert(code);
                    }
                    // Its end is an event, whose answer comes here.
                    let rt = self.clone();
                    let end = move || rt.host_thread(|| rt.end_for_debugger(code));
                    let _ = std::thread::Builder::new().name("minwine-end".into()).spawn(end);
                }
                op::DETACH => {
                    self.let_go(a);
                    let _ = a.conn.send(&Message::answer(NtStatus::SUCCESS, &[], Vec::new()));
                    return;
                }
                op::READY => {
                    let mut r = lock(&a.ready);
                    match r.0 {
                        Some(args) => {
                            let _ = a.conn.send(&Message::answer(NtStatus::SUCCESS, &args, Vec::new()));
                        }
                        None => r.1 = true,
                    }
                }
                _ => {
                    let answer = self.answer_debugger(a, &m).unwrap_or_else(|s| Message::answer(s, &[], Vec::new()));
                    let _ = a.conn.send(&answer);
                }
            }
        }
        if a.kill.load(Ordering::Relaxed) {
            let (ended, code) = {
                let mut k = lock(&a.known);
                k.ending = true;
                (std::mem::replace(&mut k.ended, true), k.code)
            };
            a.debugger_gone();
            // The thread that ends the process already goes on with that.
            if ended {
                return;
            }
            // Windows ends the debuggees of a debugger that is gone so, but
            // for one that it told to end (native run 52106714478, D1417).
            self.end_from_host(code.unwrap_or(NtStatus::DEBUGGER_INACTIVE.to_raw()));
        } else {
            self.let_go(a);
        }
    }

    /// The debugger called `TerminateProcess`.
    fn end_for_debugger(&self, code: u32) {
        if self.agent().is_some_and(|a| lock(&a.known).ended) {
            return;
        }
        self.debug_process_ended(self.ctx.tid, code);
        self.end_from_host(code);
    }

    /// End the process from a thread that is none of the program's.
    fn end_from_host(&self, code: u32) {
        if let Some(g) = &self.in_process {
            g.with_nt_layer(|nt| nt.end_process(code));
            self.note_exit_recorded();
        }
        self.process_exit(code);
    }

    fn answer_debugger(&self, a: &Agent, m: &Message) -> Result<Message, NtStatus> {
        let ok = |args: &[u64], data| Ok(Message::answer(NtStatus::SUCCESS, args, data));
        let [address, size, third, ..] = m.args;
        match m.op {
            op::READ_MEMORY => {
                if !local::pages_pass(&*lock(&self.vm), address, third, Protect::readable) {
                    return Err(NtStatus::PARTIAL_COPY);
                }
                let mut data = vec![0; (size as usize).min(MAX_COPY)];
                self.mem.read(address, &mut data).map_err(|_| NtStatus::PARTIAL_COPY)?;
                ok(&[], data)
            }
            op::WRITE_MEMORY => {
                // Up to the first page that takes no write, as in the
                // process itself (D1417).
                let n = local::passing(&*lock(&self.vm), address, m.data.len() as u64, Protect::writable);
                self.mem.write(address, &m.data[..n as usize]).map_err(|_| NtStatus::PARTIAL_COPY)?;
                let whole = n == m.data.len() as u64;
                let status = if whole { NtStatus::SUCCESS } else { NtStatus::PARTIAL_COPY };
                Ok(Message::answer(status, &[n], Vec::new()))
            }
            op::QUERY_MEMORY => {
                // The caller's buffer was looked at on its side.
                let (data, needed) = local::query_bytes(&*lock(&self.vm), address, size as u32, 0, third)?;
                ok(&[needed], data)
            }
            op::MAPPED_NAME => {
                let what = crate::working_set::mapped(&*lock(&self.vm), address)?;
                ok(&[], text(&self.mapped_name(what)?))
            }
            op::ALLOCATE => {
                let [base, size, kind, protect, zero_bits, _] = m.args;
                let mut vm = lock(&self.vm);
                let (base, size) = local::allocate(&mut *vm, base, zero_bits, size, kind as u32, protect as u32)?;
                ok(&[base, size], Vec::new())
            }
            op::FREE => {
                let (base, size) = local::free(&mut *lock(&self.vm), address, size, third as u32)?;
                ok(&[base, size], Vec::new())
            }
            op::PROTECT => {
                let (base, size, old) = local::protect_range(&mut *lock(&self.vm), address, size, third as u32)?;
                ok(&[base, size, u64::from(old)], Vec::new())
            }
            op::CREATE_THREAD | op::BREAK_IN => {
                let [mut start, argument, flags, stack_size, max_stack_size, _] = m.args;
                if m.op == op::BREAK_IN {
                    a.break_in.store(start, Ordering::Relaxed);
                    start = self.ntdll_export(BREAK_IN).ok_or(NtStatus::ENTRYPOINT_NOT_FOUND)?;
                }
                let ct = CreateThread {
                    flags: flags as u32,
                    stack_size,
                    max_stack_size,
                    ..CreateThread::of(start, argument)
                };
                let (tid, teb) = self.start_thread_for_debugger(ct)?;
                ok(&[u64::from(tid), teb], Vec::new())
            }
            op::GET_CONTEXT | op::SET_CONTEXT if lock(&a.contexts).contains_key(&m.tid) => {
                let mut given = Context::read_from(&m.data).ok_or(NtStatus::INVALID_PARAMETER)?;
                let flags = given.context_flags;
                let mut contexts = lock(&a.contexts);
                let Some(c) = contexts.get_mut(&m.tid) else { return Err(NtStatus::UNSUCCESSFUL) };
                if m.op == op::SET_CONTEXT {
                    // They take effect whatever becomes of the context (D1656).
                    if let (true, Some(t)) = (Context::selects_debug_registers(flags), self.threads.get(m.tid)) {
                        t.park.debug_registers().set(given.debug_registers()).map_err(|e| {
                            let (status, why) = e.report();
                            why.inspect(|why| self.log(why));
                            status
                        })?;
                    }
                    c.copy_parts(&given, flags);
                    return ok(&[], Vec::new());
                }
                given.copy_parts(c, flags);
                ok(&[0], to_bytes(&given))
            }
            _ => {
                let g = self.in_process.as_ref().ok_or(NtStatus::NOT_SUPPORTED)?;
                let handled = g.with_nt_layer(|nt| nt.debug_request(m)).ok_or(NtStatus::NOT_IMPLEMENTED)??;
                let reply = match handled {
                    Handled::Reply(r) => r,
                    Handled::Block(op) => run_blocking(op)?,
                };
                Ok(serve::answer(m, reply))
            }
        }
    }
}

fn units(path: &str) -> Vec<u8> {
    text(&path.encode_utf16().collect::<Vec<_>>())
}

fn run_blocking(op: Blocking) -> Result<NtReply, NtStatus> {
    match op.run() {
        Unblocked::Reply(r) => Ok(r),
        _ => Err(NtStatus::UNSUCCESSFUL),
    }
}

// ----- the debugger's calls -----

/// The process whose memory `r` is about, if a debugger's call may name a
/// debuggee there, and the rights it needs.
fn memory_of(r: &LocalRequest) -> Option<(Handle, u32)> {
    Some(match r {
        LocalRequest::ReadVirtualMemory { process, .. } => (*process, pr::VM_READ),
        LocalRequest::WriteVirtualMemory { process, .. } => (*process, pr::VM_WRITE | pr::VM_OPERATION),
        LocalRequest::AllocateVirtualMemory { process, .. }
        | LocalRequest::FreeVirtualMemory { process, .. }
        | LocalRequest::ProtectVirtualMemory { process, .. } => (*process, pr::VM_OPERATION),
        LocalRequest::QueryVirtualMemory { process, .. } => (*process, pr::QUERY_LIMITED_INFORMATION),
        LocalRequest::CreateThread(ct) => (ct.process, pr::CREATE_THREAD),
        LocalRequest::FlushInstructionCache { process } => (*process, pr::VM_WRITE),
        _ => return None,
    })
}

impl<H: Host> Runtime<H> {
    /// The call `r`, if it is about a debuggee of this process; `None`: it is
    /// not, and goes on as ever.
    pub(crate) fn debugger_call(&self, r: &LocalRequest) -> Option<GateResult> {
        let (process, needed) = memory_of(r).filter(|(p, _)| *p != Handle::CURRENT_PROCESS)?;
        let link = match self.in_process.as_ref()?.with_nt_layer(|nt| nt.debuggee_of(process, needed)) {
            Ok(Some(l)) => l,
            Err(NtStatus::ACCESS_DENIED) => return Some(status(NtStatus::ACCESS_DENIED)),
            // `DebugBreakProcess` of one that has ended (native run
            // 52106714478, D1417).
            Err(s @ NtStatus::PROCESS_IS_TERMINATING) if matches!(r, LocalRequest::CreateThread(_)) => {
                return Some(status(s));
            }
            Err(_)
                if matches!(r, LocalRequest::CreateThread(_))
                    && self.in_process.as_ref()?.with_nt_layer(|nt| nt.wider(process)) =>
            {
                return Some(status(NtStatus::ACCESS_DENIED));
            }
            _ => return None,
        };
        Some(reply(blocked(|| self.ask_debuggee(&link, r)).unwrap_or_else(NtReply::Status), &*self.mem))
    }

    fn ask_debuggee(&self, link: &Arc<Link>, r: &LocalRequest) -> Result<NtReply, NtStatus> {
        let done = |outputs| Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs });
        let ask = |op, args: &[u64]| link.call(&Message::new(op, 0, args));
        match *r {
            LocalRequest::ReadVirtualMemory { address, buffer, length, bytes_read, .. } => {
                let room = local::passing(&*lock(&self.vm), buffer, length, Protect::writable);
                let read = |done: u64| {
                    let n = (length - done).min(MAX_COPY as u64);
                    // Piece by piece, as in the process itself.
                    let whole = (done - done % local::READ_CHUNK + local::READ_CHUNK).min(length) - done;
                    let m = ask(op::READ_MEMORY, &[address + done, n, whole])?;
                    let fits = (m.data.len() as u64).min(room.saturating_sub(done));
                    self.mem.write(buffer + done, &m.data[..fits as usize]).map_err(|_| NtStatus::PARTIAL_COPY)?;
                    Ok((fits, if fits < m.data.len() as u64 { NtStatus::PARTIAL_COPY } else { m.status() }))
                };
                copy((address, buffer, length), read, bytes_read)
            }
            LocalRequest::WriteVirtualMemory { address, buffer, length, bytes_written, .. } => {
                let there = local::pages_pass(&*lock(&self.vm), buffer, length, Protect::readable);
                let write = |done: u64| {
                    if !there {
                        return Err(NtStatus::PARTIAL_COPY);
                    }
                    let n = (length - done).min(MAX_COPY as u64);
                    let mut data = vec![0; n as usize];
                    self.mem.read(buffer + done, &mut data).map_err(|_| NtStatus::PARTIAL_COPY)?;
                    let m = link.ask(&Message::new(op::WRITE_MEMORY, 0, &[address + done, n]).with(data))?;
                    Ok((m.args[0], m.status()))
                };
                copy((address, buffer, length), write, bytes_written)
            }
            LocalRequest::AllocateVirtualMemory {
                base_ptr,
                base,
                zero_bits,
                size_ptr,
                size,
                allocation_type,
                protect,
                ..
            } => {
                let args = [base, size, u64::from(allocation_type), u64::from(protect), zero_bits];
                let m = ask(op::ALLOCATE, &args)?;
                done(vec![Output::u64(base_ptr, m.args[0]), Output::u64(size_ptr, m.args[1])])
            }
            LocalRequest::FreeVirtualMemory { base_ptr, base, size_ptr, size, free_type, .. } => {
                let m = ask(op::FREE, &[base, size, u64::from(free_type)])?;
                done(vec![Output::u64(base_ptr, m.args[0]), Output::u64(size_ptr, m.args[1])])
            }
            LocalRequest::ProtectVirtualMemory { base_ptr, base, size_ptr, size, new_protect, old_protect, .. } => {
                let m = ask(op::PROTECT, &[base, size, u64::from(new_protect)])?;
                let mut outputs = vec![Output::u64(base_ptr, m.args[0]), Output::u64(size_ptr, m.args[1])];
                outputs.push(Output::u32(old_protect, m.args[2] as u32));
                done(outputs)
            }
            LocalRequest::QueryVirtualMemory { address, class, buffer, length, return_length, .. } => {
                use nt_types::memory::MEMORY_MAPPED_FILENAME_INFORMATION;
                if class == MEMORY_MAPPED_FILENAME_INFORMATION {
                    let m = ask(op::MAPPED_NAME, &[address])?;
                    let answer = crate::working_set::Answer { buffer: buffer.addr(), length, return_length };
                    let name = nt_layer::debug::wire::units(&m.data);
                    return crate::working_set::name_answer(&*self.mem, &name, answer).map(NtReply::Status);
                }
                if !buffer.addr().is_multiple_of(8) {
                    return Err(NtStatus::DATATYPE_MISALIGNMENT);
                }
                let m = ask(op::QUERY_MEMORY, &[address, u64::from(class), length])?;
                let mut outputs = vec![Output::new(buffer.addr(), m.data)];
                outputs.extend(return_length.map(|l| Output::u64(l, m.args[0])));
                done(outputs)
            }
            // The processor sees what is written (D98).
            LocalRequest::FlushInstructionCache { .. } => done(Vec::new()),
            LocalRequest::CreateThread(ref ct) => {
                let args = [ct.start, ct.argument, u64::from(ct.flags), ct.stack_size, ct.max_stack_size];
                // A 32-bit debuggee has no 64-bit code for a 64-bit debugger's
                // thread to run. What `DebugActiveProcess` starts there breaks
                // in the 32-bit ntdll instead.
                let op = match (link.wow64() && ct.start > u32::MAX.into(), self.ntdll_export(BREAK_IN)) {
                    (false, _) => op::CREATE_THREAD,
                    (true, Some(at)) if at == ct.start => op::BREAK_IN,
                    _ => return Err(NtStatus::NOT_SUPPORTED),
                };
                let m = ask(op, &args)?;
                let (tid, teb) = (m.args[0], m.args[1]);
                let g = self.in_process.as_ref().ok_or(NtStatus::NOT_SUPPORTED)?;
                let handle =
                    g.with_nt_layer(|nt| nt.insert_remote_thread(link, tid as u32, ct.access, ct.attributes))?;
                let mut extra = Vec::new();
                let ids = ClientId { unique_process: u64::from(link.pid), unique_thread: tid };
                extra.extend(ct.client_id_out.map(|p| Output::of(p, &ids)));
                extra.extend(ct.teb_out.map(|p| Output::u64(p, teb)));
                let handle_out = GuestPtr::new(ct.handle_out.addr());
                Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra })
            }
            _ => Err(NtStatus::NOT_IMPLEMENTED),
        }
    }
}

/// A copy to or from a debuggee, `step` by step: how much one from an offset
/// on copied, and its status. Then the count at `count`, if one is wanted.
fn copy(
    (address, buffer, length): (u64, u64, u64),
    mut step: impl FnMut(u64) -> Result<(u64, NtStatus), NtStatus>,
    count: u64,
) -> Result<NtReply, NtStatus> {
    let beyond = |a: u64| a.checked_add(length).is_none_or(|e| e > local::HIGHEST_USER_ADDRESS + 1);
    if beyond(address) || beyond(buffer) {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    let (mut done, mut status) = (0, NtStatus::SUCCESS);
    while done < length && status == NtStatus::SUCCESS {
        match step(done) {
            Ok((0, NtStatus::SUCCESS)) => status = NtStatus::PARTIAL_COPY,
            Ok((n, s)) => (done, status) = (done + n, s),
            Err(s) => status = s,
        }
    }
    let outputs = if count == 0 { Vec::new() } else { vec![Output::u64(GuestPtr::new(count), done)] };
    Ok(NtReply::Out { status, outputs })
}
