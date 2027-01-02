//! Stopping guest threads: parked at process exit (M6, D72, D75), and
//! suspended, ended, read and changed by another thread (D1106).
//!
//! A thread is only ever stopped where it holds no lock of the runtime's or
//! of a host library's. One signal, [`park_signal`], and one word per
//! thread, [`ParkState`]'s `request`, serve every purpose: the word says
//! what is wanted, the signal makes the thread look at it. The handler,
//! [`on_park`], runs on the alternate signal stack:
//! - in guest code it acts at once, on the registers in the signal frame:
//!   the thread is parked for good, sleeps in the handler until it is
//!   resumed, is sent to the entry frame to end, or publishes or takes a
//!   `CONTEXT`;
//! - in host Rust code it only acknowledges, publishing the guest registers
//!   of the gate call. The thread runs on and stops as it leaves host code
//!   ([`leave`], called by the gate and before entering guest code): it
//!   cannot run a guest instruction before that, so to the program it is
//!   suspended;
//! - in the few instructions between the two (the gate's assembly) it
//!   answers "again", and the requester signals once more;
//! - in a direct Vulkan call (D827), or while the guest holds one of
//!   minwine's own spin locks (the TEB block's `no_stop`), it leaves a mark
//!   the guest acts on by entering the gate.
//!
//! "Runs host Rust code" is tracked per thread by the gate and the entry
//! path. A thread parked for good reports [`PARKED`] in its [`ParkState`]
//! and sleeps in `pause` until the process exits.
//!
//! The handler reads thread-locals and the thread's TEB, loads and stores
//! atomics, and makes futex, `tgkill`, `pause` and `arch_prctl` calls that
//! leave `errno` alone: it is async-signal-safe.
//!
//! `getpid`, `pause` and the futex calls come from `rustix`. Installing a
//! handler (`sigaction`) is glibc's to do, and `rustix` 1.1.6 has no
//! `tgkill`, so those two go through `libc` (D724).

use std::cell::Cell;
use std::io;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, compiler_fence};
use std::sync::{Arc, Mutex, OnceLock};

use core::mem::{offset_of, size_of};

use nt_types::abi::{Context, Context32, Plain, TebBlock, XmmSaveArea32};
use nt_types::layout::{GUEST_END, GUEST_START};

use crate::debug_registers::DebugRegisters;
use crate::futex;
use crate::signals::frame::SignalFrame;

/// The thread runs (guest code or the runtime).
pub const RUNNING: u32 = 0;
/// The thread waits for a broker reply; after `NtTerminateProcess(NULL)`
/// that reply never comes, so it counts as parked.
pub const IN_BROKER: u32 = 1;
/// The thread is parked for good.
pub const PARKED: u32 = 2;
/// The thread is suspended and asleep.
pub const STOPPED: u32 = 3;
/// The thread has unregistered ([`ParkGuard`]): it runs no more guest code.
pub const GONE: u32 = 4;

// The request word's bits. The first three stay until they are carried out
// or withdrawn.
/// Park for good.
const EXIT: u32 = 1;
/// Stay stopped while it is set.
const SUSPEND: u32 = 2;
/// End with the exit code in `code`.
const KILL: u32 = 4;
/// `pending` holds a `CONTEXT` for the gate call `pending_frame`.
const EDITED: u32 = 8;
/// Acknowledge: the thread runs no more guest code (with `SUSPEND`), or is
/// certain to end (with `KILL`). The thread clears it.
const SYNC: u32 = 0x10;
/// Publish the guest registers in `snap`. The thread clears it.
const CAPTURE: u32 = 0x20;
/// Take the parts `edit_flags` of `edit`. The thread clears it.
const EDIT: u32 = 0x40;
/// The thread's answer: signal me again.
const AGAIN: u32 = 0x80;
/// The thread's answer to a `CAPTURE` or `EDIT` it cannot carry out.
const REFUSED: u32 = 0x100;
/// The thread has gone or is parked: nothing will be answered any more.
const LEFT: u32 = 0x200;
/// Stay stopped while it is set: a debug event of the process waits for its
/// debugger (D1326). Apart from `SUSPEND`, whose count belongs to the program:
/// a debugger suspends and resumes threads that are held.
const HOLD: u32 = 0x400;
/// What a thread stops for.
const STOP: u32 = SUSPEND | HOLD;

/// A `CONTEXT` another thread reads or writes, a word at a time. The word
/// `request` orders the accesses: the side that sets or clears the bit has
/// finished with the image.
struct Image([AtomicU64; Image::WORDS]);

impl Image {
    const WORDS: usize = size_of::<Context>() / 8;

    fn store(&self, c: &Context) {
        let mut bytes = [0u8; size_of::<Context>()];
        c.write_to(&mut bytes);
        for (w, b) in self.0.iter().zip(bytes.as_chunks::<8>().0) {
            w.store(u64::from_ne_bytes(*b), Ordering::Relaxed);
        }
    }

    fn load(&self) -> Context {
        let mut bytes = [0u8; size_of::<Context>()];
        for (w, b) in self.0.iter().zip(bytes.as_chunks_mut::<8>().0) {
            *b = w.load(Ordering::Relaxed).to_ne_bytes();
        }
        Context::read_from(&bytes).unwrap_or_default()
    }
}

impl Default for Image {
    fn default() -> Image {
        Image([const { AtomicU64::new(0) }; Image::WORDS])
    }
}

/// Why a request to a thread was not carried out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopError {
    /// The thread runs no more guest code.
    Gone,
    /// The thread has no guest registers to give or change now (it has not
    /// entered guest code or has left it), or a change made in an outer
    /// call still waits.
    Refused,
}

/// Where a 32-bit process's TEB32 is from the TEB64 (D1124).
const TEB32_OFFSET: usize = 0x2000;

/// One thread's park state, shared with the threads that stop it.
#[derive(Default)]
pub struct ParkState {
    state: AtomicU32,
    request: AtomicU32,
    /// The host thread to signal, 0 before [`register`].
    tid: AtomicU32,
    /// The exit code of a `KILL`.
    code: AtomicU32,
    snap: Image,
    edit: Image,
    edit_flags: AtomicU32,
    /// What `EDIT`s asked of the gate call at `pending_frame`, or of the
    /// thread's start (0), applied as the thread leaves host code. Only the
    /// thread itself touches the three.
    pending: Image,
    pending_flags: AtomicU32,
    pending_frame: AtomicU64,
    /// The registers the thread starts with ([`ParkState::set_start`]).
    start: Image,
    /// The start registers may still be changed.
    starting: AtomicBool,
    /// One reader or writer of a `CONTEXT` at a time.
    control: Mutex<()>,
    /// Its debug registers (D1656), which need no stop to be read or set.
    debug: DebugRegisters,
    /// Ends the thread's sleeps the request word does not ([`ParkState::on_kill`]).
    waker: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl std::fmt::Debug for ParkState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParkState")
            .field("state", &self.state)
            .field("request", &self.request)
            .field("tid", &self.tid)
            .finish_non_exhaustive()
    }
}

impl ParkState {
    /// [`RUNNING`], [`IN_BROKER`], [`PARKED`], [`STOPPED`] or [`GONE`].
    pub fn state(&self) -> u32 {
        self.state.load(Ordering::Acquire)
    }

    /// The thread enters (`true`) or leaves a broker call. A parked thread
    /// stays parked.
    pub fn set_in_broker(&self, on: bool) {
        let (from, to) = if on { (RUNNING, IN_BROKER) } else { (IN_BROKER, RUNNING) };
        let _ = self.state.compare_exchange(from, to, Ordering::AcqRel, Ordering::Acquire);
    }

    /// Ask the thread to park (before signalling it). A suspended thread
    /// wakes and parks.
    pub fn request(&self) {
        self.request.fetch_or(EXIT, Ordering::SeqCst);
        futex::wake(&self.request, u32::MAX);
    }

    pub fn requested(&self) -> bool {
        self.request.load(Ordering::Acquire) & EXIT != 0
    }

    /// The thread's debug registers (D1656).
    pub fn debug_registers(&self) -> &DebugRegisters {
        &self.debug
    }

    /// The registers the thread starts guest code with, which another
    /// thread may read, and change until the thread is there.
    pub fn set_start(&self, c: &Context) {
        self.start.store(c);
        self.starting.store(true, Ordering::Release);
    }

    /// `wake` ends a sleep of the thread's on a word other than its own
    /// request word; [`ParkState::kill`] calls it. The first one stays.
    pub fn on_kill(&self, wake: Box<dyn Fn() + Send + Sync>) {
        let _ = self.waker.set(wake);
    }

    /// Ask the thread to stop. It has once [`ParkState::sync`] returns. The
    /// caller orders this against [`ParkState::resume`] under its own lock.
    pub fn suspend(&self) {
        self.request.fetch_or(SUSPEND | SYNC, Ordering::SeqCst);
    }

    /// The calling thread stops as it leaves host code.
    pub fn suspend_self(&self) {
        self.request.fetch_or(SUSPEND, Ordering::SeqCst);
    }

    /// Withdraw a suspension and wake the thread.
    pub fn resume(&self) {
        self.request.fetch_and(!SUSPEND, Ordering::SeqCst);
        futex::wake(&self.request, u32::MAX);
    }

    /// Ask the thread to stop for a debug event (D1326). It has once
    /// [`ParkState::sync`] returns, which is not to be waited for if this is
    /// false: the thread is not registered yet, and stops as it first enters
    /// guest code.
    pub fn hold(&self) -> bool {
        self.request.fetch_or(HOLD, Ordering::SeqCst);
        let registered = self.tid.load(Ordering::SeqCst) != 0;
        if registered {
            self.request.fetch_or(SYNC, Ordering::SeqCst);
        }
        registered
    }

    /// Withdraw a [`ParkState::hold`] and wake the thread.
    pub fn release(&self) {
        self.request.fetch_and(!HOLD, Ordering::SeqCst);
        futex::wake(&self.request, u32::MAX);
    }

    /// The calling thread, in host code, sleeps while it is suspended
    /// (`DBG_REPLY_LATER`, D1326). It may be ended or parked meanwhile.
    pub fn sleep_while_suspended(&self) {
        loop {
            let r = self.request.load(Ordering::SeqCst);
            if r & SUSPEND == 0 || r & (EXIT | KILL) != 0 {
                return;
            }
            futex::wait(&self.request, r, None);
        }
    }

    /// Ask the thread to end with `code`, wherever it is; the first code
    /// stays. The caller lets no two of these run at once.
    pub fn kill(&self, code: u32) {
        if self.killed().is_none() {
            self.code.store(code, Ordering::Release);
        }
        self.request.fetch_or(KILL | SYNC, Ordering::SeqCst);
        futex::wake(&self.request, u32::MAX);
        if let Some(wake) = self.waker.get() {
            wake();
        }
    }

    /// The exit code of a [`ParkState::kill`], if one came.
    pub fn killed(&self) -> Option<u32> {
        (self.request.load(Ordering::Acquire) & KILL != 0).then(|| self.code.load(Ordering::Acquire))
    }

    /// Wait until the thread has acknowledged [`ParkState::suspend`] (it
    /// runs no more guest code until it is resumed) or [`ParkState::kill`]
    /// (it ends as soon as it leaves host code). `Err` if it is gone. The
    /// caller holds no lock the thread may take in host code.
    pub fn sync(&self) -> Result<(), StopError> {
        self.wait_clear(SYNC)
    }

    /// The thread's guest registers now: of a thread in a gate call, those
    /// at the call. `context_flags` has [`Context::SERVICE_ACTIVE`] then.
    pub fn capture(&self) -> Result<Context, StopError> {
        let _turn = self.control.lock().unwrap_or_else(|p| p.into_inner());
        self.ask(CAPTURE)?;
        let mut c = self.snap.load();
        c.set_debug_registers(self.debug.get());
        Ok(c)
    }

    /// Change the parts `flags` of the thread's guest registers to `c`'s:
    /// at once in guest code, else as the thread leaves host code. Not its
    /// debug registers, which [`ParkState::debug_registers`] sets.
    pub fn change(&self, c: &Context, flags: u32) -> Result<(), StopError> {
        let _turn = self.control.lock().unwrap_or_else(|p| p.into_inner());
        self.edit.store(c);
        self.edit_flags.store(flags, Ordering::Relaxed);
        self.ask(EDIT)
    }

    fn ask(&self, bit: u32) -> Result<(), StopError> {
        self.request.fetch_and(!REFUSED, Ordering::SeqCst);
        self.request.fetch_or(bit, Ordering::SeqCst);
        self.wait_clear(bit)?;
        if self.request.load(Ordering::SeqCst) & REFUSED != 0 { Err(StopError::Refused) } else { Ok(()) }
    }

    /// Make the thread look at its request word. The bits were set before
    /// (`SeqCst`): a thread seen [`STOPPED`] re-reads the word after it has
    /// left that state, so none is missed.
    fn kick(&self) {
        if self.state.load(Ordering::SeqCst) == STOPPED {
            futex::wake(&self.request, u32::MAX);
            return;
        }
        // The signal queue may be full for a moment (`EAGAIN`).
        while signal_thread(self.tid.load(Ordering::Acquire)).is_err_and(|e| e.raw_os_error() == Some(libc::EAGAIN)) {
            rustix::thread::sched_yield();
        }
    }

    fn wait_clear(&self, bit: u32) -> Result<(), StopError> {
        self.kick();
        loop {
            let r = self.request.load(Ordering::SeqCst);
            if r & bit == 0 {
                return Ok(());
            }
            if r & LEFT != 0 {
                return Err(StopError::Gone);
            }
            if r & AGAIN != 0 {
                if self.request.fetch_and(!AGAIN, Ordering::SeqCst) & AGAIN != 0 {
                    rustix::thread::sched_yield();
                    self.kick();
                }
                continue;
            }
            futex::wait(&self.request, r, None);
        }
    }

    // ---- the thread's own side

    /// Clear `done`, set `answer`, and tell the requesters.
    fn answer(&self, done: u32, answer: u32) {
        self.request.fetch_or(answer, Ordering::SeqCst);
        self.request.fetch_and(!done, Ordering::SeqCst);
        futex::wake(&self.request, u32::MAX);
    }

    /// The thread is in state `state` and answers no request again.
    fn left(&self, state: u32) {
        self.state.store(state, Ordering::SeqCst);
        self.request.fetch_or(LEFT, Ordering::SeqCst);
        futex::wake(&self.request, u32::MAX);
    }

    /// Sleep while the thread is suspended, and `serve` the requests that
    /// come meanwhile. The caller reads the request word again afterwards.
    fn stop(&self, mut serve: impl FnMut(u32)) {
        self.state.store(STOPPED, Ordering::SeqCst);
        loop {
            let r = self.request.load(Ordering::SeqCst);
            if r & (EXIT | KILL) != 0 || r & STOP == 0 {
                break;
            }
            if r & (SYNC | CAPTURE | EDIT) != 0 {
                serve(r);
                if r & SYNC != 0 {
                    self.answer(SYNC, 0);
                }
                continue;
            }
            futex::wait(&self.request, r, None);
        }
        self.state.store(RUNNING, Ordering::SeqCst);
    }

    /// Serve a `CAPTURE` or `EDIT` for the gate call in progress, or for
    /// the thread's start outside one. `fx` is the live x87 and SSE state.
    fn serve_in_host(&self, r: u32, fx: impl FnOnce() -> XmmSaveArea32) {
        let frame = crate::gate::frame_address();
        if r & EDIT != 0 {
            let free = self.request.load(Ordering::SeqCst) & EDITED == 0;
            if (free || self.pending_frame.load(Ordering::Relaxed) == frame)
                && (frame != 0 || self.starting.load(Ordering::Acquire))
            {
                let flags = self.edit_flags.load(Ordering::Relaxed);
                let (mut c, old) = if free {
                    (Context::default(), 0)
                } else {
                    (self.pending.load(), self.pending_flags.load(Ordering::Relaxed))
                };
                c.copy_parts(&self.edit.load(), flags);
                self.pending.store(&c);
                self.pending_flags.store(old | flags, Ordering::Relaxed);
                self.pending_frame.store(frame, Ordering::Relaxed);
                self.answer(EDIT, EDITED);
            } else {
                self.answer(EDIT, REFUSED);
            }
        }
        if r & CAPTURE != 0 {
            let base = if frame != 0 {
                crate::gate::call_context(&fx())
            } else {
                Some(self.start.load()).filter(|c| c.context_flags != 0)
            };
            match base {
                Some(mut c) => {
                    if self.request.load(Ordering::SeqCst) & EDITED != 0
                        && self.pending_frame.load(Ordering::Relaxed) == frame
                    {
                        c.copy_parts(&self.pending.load(), self.pending_flags.load(Ordering::Relaxed));
                    }
                    self.snap.store(&c);
                    self.answer(CAPTURE, 0);
                }
                None => self.answer(CAPTURE, REFUSED),
            }
        }
    }

    /// Serve a `CAPTURE` or `EDIT` in guest code, on the signal frame.
    fn serve_in_guest(&self, r: u32, f: &mut SignalFrame) {
        if r & EDIT != 0 {
            let from = f.context();
            let mut to = from;
            to.copy_parts(&self.edit.load(), self.edit_flags.load(Ordering::Relaxed));
            f.set_context(&to);
            abandon_wait(&from, &to);
            self.answer(EDIT, 0);
        }
        if r & CAPTURE != 0 {
            self.snap.store(&f.context());
            self.answer(CAPTURE, 0);
        }
    }

    /// Does a change wait for the gate call at `frame` (0: the start)?
    fn change_waits(&self, r: u32, frame: u64) -> bool {
        r & EDITED != 0 && self.pending_frame.load(Ordering::Relaxed) == frame
    }

    /// Take the change that waits.
    fn take_change(&self) -> (Context, u32) {
        let c = (self.pending.load(), self.pending_flags.load(Ordering::Relaxed));
        self.request.fetch_and(!EDITED, Ordering::SeqCst);
        c
    }
}

/// The registers a thread goes on with instead of returning from its gate
/// call: [`on_park`] puts them in the signal frame of the signal the thread
/// sends itself.
struct Apply {
    context: Context,
    /// The gate stack's top and the outer gate call's frame, as the gate's
    /// assembly and the dispatcher put them back.
    stack_top: u64,
    outer: u64,
}

thread_local! {
    /// This thread's park state (NULL: not a guest thread).
    static PARK: Cell<*const ParkState> = const { Cell::new(core::ptr::null()) };
    /// This thread runs host Rust code (the default for every host thread).
    static IN_HOST: Cell<bool> = const { Cell::new(true) };
    /// [`settle`] is at work: the handler leaves the request word to it.
    static SETTLING: Cell<bool> = const { Cell::new(false) };
    /// What the handler puts in the signal frame (NULL: nothing).
    static APPLY: Cell<*const Apply> = const { Cell::new(core::ptr::null()) };
}

/// The current thread's park state, if it is registered.
fn current() -> Option<&'static ParkState> {
    let p = PARK.with(Cell::get);
    if p.is_null() {
        return None;
    }
    // SAFETY: `p` was registered by `register` from an `Arc` the guard
    // keeps alive; the guard clears `PARK` on this thread before it lets go
    // of it, and no caller keeps the reference beyond its own frame.
    Some(unsafe { &*p })
}

/// Mark the thread as running guest code (false) or host Rust code (true);
/// returns the previous mode.
pub(crate) fn set_in_host(on: bool) -> bool {
    IN_HOST.with(|h| h.replace(on))
}

/// Is the current thread running host Rust code (the fault handler's
/// test, M7)?
pub(crate) fn in_host() -> bool {
    IN_HOST.with(Cell::get)
}

/// The current thread's debug registers, for its signal handler. `None` for no
/// guest thread.
pub(crate) fn debug_registers() -> Option<&'static DebugRegisters> {
    current().map(|p| &p.debug)
}

/// Does the current thread hold one of ntdll's own spin locks? A program's
/// handler must not run inside one.
pub(crate) fn in_guest_lock() -> bool {
    guest_counts().0 != 0
}

/// Was the current thread asked to park (a fault then parks instead of
/// dispatching, D76)?
pub(crate) fn park_requested() -> bool {
    current().is_some_and(ParkState::requested)
}

/// The exit code another thread ends this one with, if it does (D1106).
/// Host code that would wait again returns instead: the thread ends as it
/// leaves host code.
pub fn killed() -> Option<u32> {
    current().and_then(ParkState::killed)
}

/// The calling thread's request will not be answered: its exit code, if
/// another thread ends it (D1106); otherwise the process exits, and the
/// thread parks for good.
pub fn killed_or_park() -> u32 {
    match current() {
        Some(p) if !p.requested() => p.killed().unwrap_or_else(|| park_now()),
        _ => park_now(),
    }
}

/// Sleep for `timeout`, or for good, as a thread that waits for nothing but
/// its end. True once [`killed`] says so.
pub fn sleep_unless_killed(timeout: Option<std::time::Duration>) -> bool {
    let Some(p) = current() else {
        match timeout {
            Some(t) => std::thread::sleep(t),
            None => loop {
                std::thread::park();
            },
        }
        return false;
    };
    let end = timeout.and_then(|t| std::time::Instant::now().checked_add(t));
    loop {
        let r = p.request.load(Ordering::SeqCst);
        if r & KILL != 0 {
            return true;
        }
        let left = end.map(|e| e.saturating_duration_since(std::time::Instant::now()));
        if left.is_some_and(|l| l.is_zero()) {
            return false;
        }
        futex::wait(&p.request, r, left);
    }
}

/// The current thread's registration. Dropping it unregisters the thread.
#[derive(Debug)]
pub struct ParkGuard {
    state: Arc<ParkState>,
    _not_send: PhantomData<*const ()>,
}

/// Register the current thread's park state.
/// A thread with a TEB has it by now.
pub fn register(state: Arc<ParkState>) -> ParkGuard {
    let tid = crate::thread::gettid();
    state.tid.store(tid, Ordering::Release);
    PARK.with(|p| p.set(Arc::as_ptr(&state)));
    let flag = block_word(offset_of!(TebBlock, debug_registers), TebBlock::DEBUG_REGISTERS_32);
    if let Err(e) = state.debug.attach(tid, flag)
        && let (_, Some(why)) = e.report()
    {
        crate::signals::fatal_line(why.as_bytes());
    }
    ParkGuard { state, _not_send: PhantomData }
}

impl Drop for ParkGuard {
    fn drop(&mut self) {
        self.state.debug.detach();
        PARK.with(|p| p.set(core::ptr::null()));
        self.state.left(GONE);
    }
}

/// The reserved real-time signal (glibc's `SIGRTMIN`).
pub fn park_signal() -> i32 {
    libc::SIGRTMIN()
}

/// Park the current thread for good.
pub fn park_now() -> ! {
    if let Some(p) = current() {
        p.left(PARKED);
    }
    loop {
        rustix::event::pause();
    }
}

/// Where a thread leaves host code.
#[derive(Clone, Copy)]
pub(crate) enum Place {
    /// At the end of its gate call, which returns `status` in RAX; `outer`
    /// is the outer call's frame.
    Gate { status: u32, outer: u64 },
    /// At the end of a gate call that leaves guest code: it only parks.
    Exit,
    /// To call guest code.
    Enter,
    /// To call the thread's start, whose registers may still be changed.
    Start,
}

/// How [`leave`] ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leave {
    /// The thread is marked as `to` said.
    Go,
    /// The thread is to end with this code; it is still marked as in host
    /// code.
    End(u32),
    /// [`Place::Start`]: the start registers were changed
    /// ([`take_start_change`]); still marked as in host code.
    Changed,
}

/// Leave host code: mark the thread as running guest code (`to` false), or
/// as it was, unless another thread wants something of it, which is done
/// first. The caller holds no lock.
///
/// The mark comes before the check: a request that comes after the check
/// finds the thread outside host code, so its signal is acted on or
/// answered with "again", never only noted.
#[inline]
pub(crate) fn leave(to: bool, place: Place) -> Leave {
    IN_HOST.with(|h| h.set(to));
    compiler_fence(Ordering::SeqCst);
    match current() {
        // An answer nobody has taken back asks for nothing.
        Some(p) if p.request.load(Ordering::Relaxed) & !(AGAIN | REFUSED) != 0 => settle(p, to, place),
        _ => Leave::Go,
    }
}

/// Does the calling thread run 32-bit code? Its TEB64 then holds the host's
/// FS base, from before it first enters guest code.
pub(crate) fn runs_32() -> bool {
    crate::vulkan::teb_word(offset_of!(TebBlock, wow64_host_fs)).is_some_and(|w| w.load(Ordering::Relaxed) != 0)
}

/// A word of the TEB block the guest's code uses: at `at`, or for 32-bit
/// code at `at32` of the TEB32 (D1154).
fn block_word(at: usize, at32: usize) -> Option<&'static AtomicU64> {
    crate::vulkan::teb_word(if runs_32() { TEB32_OFFSET + at32 } else { at })
}

/// The TEB block's `no_stop` and `no_kill` (D1106), 0 on a thread without a
/// TEB.
fn guest_counts() -> (u32, u32) {
    const { assert!(offset_of!(TebBlock, no_kill) == offset_of!(TebBlock, no_stop) + 4) };
    let w = block_word(offset_of!(TebBlock, no_stop), TebBlock::NO_STOP_32);
    let w = w.map_or(0, |w| w.load(Ordering::Relaxed));
    (w as u32, (w >> 32) as u32)
}

/// The thread goes on at `to` instead of `from`. If it was in a wait on an
/// address, nothing says that it ever comes back there to give up `no_kill`,
/// and until it did it could not be ended (D1190): the mark goes. The thread
/// may come back all the same, so ntdll takes the mark for no more than a
/// wish, and the entry it leaves in the wait table outlives it (D1218).
fn abandon_wait(from: &Context, to: &Context) {
    if (from.rip, from.rsp) != (to.rip, to.rsp)
        && let Some(w) = block_word(offset_of!(TebBlock, no_stop), TebBlock::NO_STOP_32)
    {
        // No change is taken while `no_stop` counts, and only this thread
        // writes the two.
        w.store(0, Ordering::Relaxed);
    }
}

/// Have the guest enter the gate as it gives up the count that put a stop
/// off.
fn put_off() {
    if let Some(w) = block_word(offset_of!(TebBlock, stop_pending), TebBlock::STOP_PENDING_32) {
        w.store(1, Ordering::Relaxed);
    }
}

/// [`leave`] with something in the request word.
#[cold]
fn settle(p: &'static ParkState, to: bool, place: Place) -> Leave {
    loop {
        SETTLING.with(|s| s.set(true));
        IN_HOST.with(|h| h.set(true));
        compiler_fence(Ordering::SeqCst);
        let mut r = p.request.load(Ordering::SeqCst);
        let (no_stop, no_kill) = guest_counts();
        if r & EXIT != 0 {
            if no_stop == 0 {
                park_now();
            }
            put_off();
        }
        if r & (CAPTURE | EDIT) != 0 {
            p.serve_in_host(may_serve(r, no_stop), crate::fp::save);
            r = p.request.load(Ordering::SeqCst);
        }
        let stays = matches!(place, Place::Exit);
        if r & KILL != 0 && !stays {
            if r & SYNC != 0 {
                p.answer(SYNC, 0);
                r &= !SYNC;
            }
            if no_stop == 0 && no_kill == 0 {
                SETTLING.with(|s| s.set(false));
                return Leave::End(p.code.load(Ordering::Acquire));
            }
            // The thread is to finish its wait and end there. What another
            // thread changed of it before would send it past that, and once
            // it runs guest code nothing asks it to end any more (D1218).
            if p.change_waits(r, crate::gate::frame_address()) {
                p.take_change();
                r &= !EDITED;
            }
            put_off();
        } else if r & STOP != 0 && !stays {
            if no_stop == 0 {
                p.stop(|r| p.serve_in_host(r, crate::fp::save));
                continue;
            }
            put_off();
        } else if r & SYNC != 0 {
            p.answer(SYNC, 0);
            r &= !SYNC;
        }
        match place {
            Place::Gate { status, outer } if p.change_waits(r, crate::gate::frame_address()) && !runs_32() => {
                go_on_changed(p, status, outer)
            }
            Place::Start if p.change_waits(r, 0) => {
                SETTLING.with(|s| s.set(false));
                return Leave::Changed;
            }
            Place::Start => p.starting.store(false, Ordering::SeqCst),
            _ => {}
        }
        SETTLING.with(|s| s.set(false));
        IN_HOST.with(|h| h.set(to));
        compiler_fence(Ordering::SeqCst);
        // Whatever came since `r` was read was left to this function, or
        // answered by the handler.
        if p.request.load(Ordering::SeqCst) == r {
            if let Place::Gate { status, outer } = place
                && p.change_waits(r, crate::gate::frame_address())
            {
                go_on_changed_32(p, status, outer);
            }
            return Leave::Go;
        }
    }
}

/// The change made to the current thread's start registers and its parts,
/// after [`Leave::Changed`].
pub(crate) fn take_start_change() -> Option<(Context, u32)> {
    let p = current()?;
    p.change_waits(p.request.load(Ordering::SeqCst), 0).then(|| p.take_change())
}

/// The registers after `call`, which ended with `status`, and a change to its
/// parts `flags`. The result stays in RAX unless the change goes on somewhere
/// else: whoever writes back what they read of a thread in a call, where RAX
/// reads as 0, does not take its result from it (D1192).
///
/// A 32-bit thread takes what a system call keeps: EBX, ESI, EDI, EBP, ESP, EIP
/// and EFLAGS. EAX is the result wherever it goes on, and ECX, EDX, the x87 and
/// the SSE state are the call's, whatever the change says (native run
/// 51756426351, D1251).
fn changed(call: &Context, status: u32, (change, flags): (Context, u32)) -> Context {
    let rax = u64::from(status);
    let mut c = Context { rax, ..*call };
    if Context::is_x86(flags) {
        const FLOATING: u32 = (Context32::FLOATING_POINT | Context32::EXTENDED_REGISTERS) & !Context32::I386;
        c.copy_parts(&change, flags & !FLOATING);
        return Context { rax, rcx: call.rcx, rdx: call.rdx, ..c };
    }
    c.copy_parts(&change, flags);
    if c.rip == call.rip { Context { rax, ..c } } else { c }
}

/// Leave the gate call in progress with the registers a change left it,
/// through a signal frame: `sigreturn` loads every one of them.
fn go_on_changed(p: &ParkState, status: u32, outer: u64) -> ! {
    let call = crate::gate::call_context(&crate::fp::save()).unwrap_or_default();
    let context = changed(&call, status, p.take_change());
    abandon_wait(&call, &context);
    let apply = Apply { context, stack_top: crate::gate::frame_stack_top(), outer };
    APPLY.with(|a| a.set(&apply));
    // The handler must find the registers once it is let in.
    compiler_fence(Ordering::SeqCst);
    SETTLING.with(|s| s.set(false));
    compiler_fence(Ordering::SeqCst);
    loop {
        // The handler does not come back here.
        if signal_thread(crate::thread::gettid()).is_err() {
            rustix::thread::sched_yield();
        }
    }
}

/// [`go_on_changed`] for 32-bit code (D1190): no signal, the gate's own way
/// out with other registers. The thread is marked as outside host code and
/// nothing is asked of it; until it runs 32-bit code again the handler
/// answers "again", so what comes next finds the changed registers.
fn go_on_changed_32(p: &ParkState, status: u32, outer: u64) -> ! {
    let call = crate::gate::call_context(&crate::fp::save()).unwrap_or_default();
    let context = changed(&call, status, p.take_change());
    abandon_wait(&call, &context);
    crate::gate::abandon_call(crate::gate::frame_stack_top(), outer);
    // SAFETY: the call was given up just now, on this thread's gate stack;
    // the frames up to the dispatcher's own hold plain values only.
    unsafe { crate::wow64::load(&context) }
}

/// The part of the requests `r` a thread in a call may serve: while it holds
/// or waits for one of the guest's own spin locks (`no_stop`), a change
/// waits for the end of that, as a stop does (D1190).
fn may_serve(r: u32, no_stop: u32) -> u32 {
    if no_stop != 0 && r & EDIT != 0 {
        put_off();
        return r & !EDIT;
    }
    r
}

/// The park signal's handler. The kernel hands it its signal frame's
/// `ucontext_t`, which is this thread's alone until `sigreturn`.
extern "C" fn on_park(_sig: i32, _info: *mut core::ffi::c_void, uc: *mut core::ffi::c_void) {
    let Some(p) = current() else { return };
    // SAFETY: `uc` is the kernel's `ucontext_t` for the signal this very
    // call handles, and `f` ends with it.
    let mut f = unsafe { SignalFrame::new(uc) };
    let apply = APPLY.with(|a| a.replace(core::ptr::null()));
    if !apply.is_null() {
        // SAFETY: `go_on_changed`'s local on this thread's gate stack; that
        // frame waits for this handler and is abandoned after it.
        let apply = unsafe { &*apply };
        f.set_context(&apply.context);
        crate::gate::abandon_call(apply.stack_top, apply.outer);
        IN_HOST.with(|h| h.set(false));
        // Another thread's signal may come before `go_on_changed` clears
        // this. It would stay set in guest code, which would then answer no
        // signal until its next gate call (D1194).
        SETTLING.with(|s| s.set(false));
    }
    if SETTLING.with(Cell::get) {
        return;
    }
    if IN_HOST.with(Cell::get) {
        in_host_code(p, &f);
        return;
    }
    if p.request.load(Ordering::SeqCst) & (EXIT | STOP | KILL | SYNC | CAPTURE | EDIT) == 0 {
        return;
    }
    // A direct Vulkan call (D827) runs the host's driver without the gate:
    // the thread stops as the call returns, through the gate.
    if crate::vulkan::defer_park() {
        let r = p.request.load(Ordering::SeqCst);
        if r & SYNC != 0 && (r & KILL != 0 || r & STOP == 0) {
            p.answer(SYNC, 0);
        }
        return;
    }
    if !(GUEST_START..GUEST_END).contains(&f.rip()) || !f.is_32() && crate::wow64::on_page(f.rip()) {
        // The gate's or the entry's assembly, the transition page's 64-bit
        // half included (D1190).
        let r = p.request.load(Ordering::SeqCst);
        if r & EXIT != 0 {
            park_now();
        }
        if r & (SYNC | CAPTURE | EDIT) != 0 {
            p.answer(0, AGAIN);
        }
        return;
    }
    in_guest_code(p, &mut f);
}

/// The handler's part in host Rust code, which may hold any lock: answer,
/// and leave the rest to [`leave`].
fn in_host_code(p: &ParkState, f: &SignalFrame) {
    let r = p.request.load(Ordering::SeqCst);
    if r & (CAPTURE | EDIT) != 0 {
        p.serve_in_host(may_serve(r, guest_counts().0), || f.context().flt_save);
    }
    if r & SYNC != 0 {
        // Inside one of the guest's own spin locks the thread still has
        // guest code to run before it can stop.
        if r & KILL == 0 && r & STOP != 0 && guest_counts().0 != 0 {
            put_off();
        } else {
            p.answer(SYNC, 0);
        }
    }
}

/// The handler's part in guest code: do what the request word asks.
fn in_guest_code(p: &ParkState, f: &mut SignalFrame) {
    loop {
        let r = p.request.load(Ordering::SeqCst);
        let (no_stop, no_kill) = guest_counts();
        if no_stop != 0 {
            if r & CAPTURE != 0 {
                p.serve_in_guest(CAPTURE, f);
            }
            if r & (EXIT | STOP | KILL | EDIT) != 0 {
                put_off();
            }
            if r & SYNC != 0 && (r & KILL != 0 || r & STOP == 0) {
                p.answer(SYNC, 0);
            }
            return;
        }
        if r & EXIT != 0 {
            park_now();
        }
        if r & KILL != 0 {
            if r & SYNC != 0 {
                p.answer(SYNC, 0);
            }
            if no_kill == 0 {
                let code = u64::from(p.code.load(Ordering::Acquire)) | 3 << 32;
                if runs_32() {
                    f.redirect_from_32(crate::wow64::exit_address(), code);
                } else {
                    f.redirect(crate::entry::exit_address(), code);
                }
                return;
            }
            put_off();
        }
        if r & (CAPTURE | EDIT) != 0 {
            p.serve_in_guest(r, f);
            continue;
        }
        if r & STOP != 0 && r & KILL == 0 {
            p.stop(|r| p.serve_in_guest(r, f));
            continue;
        }
        if r & SYNC != 0 && r & KILL == 0 {
            p.answer(SYNC, 0);
        }
        return;
    }
}

/// Install the park signal's handler for the process. Each guest thread
/// needs an alternate signal stack (`crate::signals::install_fault_handlers`).
pub fn install_handler() -> io::Result<()> {
    let handler: extern "C" fn(i32, *mut core::ffi::c_void, *mut core::ffi::c_void) = on_park;
    // SAFETY: all-zero bytes are a valid `struct sigaction`: no handler, an
    // empty mask, no flags, no restorer.
    let mut act: libc::sigaction = unsafe { std::mem::zeroed() };
    // Behind the WoW64 prologue, which gives the handler the host's FS base
    // when 32-bit code was interrupted (D1125).
    act.sa_sigaction = crate::wow64::hook(park_signal(), handler) as libc::sighandler_t;
    act.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_RESTART;
    // SAFETY: `act` is a valid `struct sigaction` whose handler is the
    // prologue, which calls an async-signal-safe `extern "C"` function with
    // the SA_SIGINFO signature.
    let r = unsafe { libc::sigaction(park_signal(), &act, core::ptr::null_mut()) };
    if r != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Send the park signal to host thread `tid` of this process.
pub fn signal_thread(tid: u32) -> io::Result<()> {
    let pid = rustix::process::getpid().as_raw_nonzero().get();
    // SAFETY: tgkill only sends a signal to a thread of this process.
    let r = unsafe { libc::syscall(libc::SYS_tgkill, pid, tid as libc::pid_t, park_signal()) };
    if r != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(test)]
mod tests;
