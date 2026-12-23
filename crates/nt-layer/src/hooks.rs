//! Window hooks (M9 Task 46, D442): the process's hook chains, each
//! thread's hook call frames (where CallNextHookEx continues), and the
//! input held while low-level hooks look at it. Pure state, like the
//! queues: no guest memory, no clock (the caller passes `now`,
//! milliseconds), no hook procedure: user32 calls every hook procedure in
//! guest code.
//!
//! A chain is Learn's (SetWindowsHookEx, "Hooks Overview"): a thread's own
//! hooks first, then the global ones, each newest first. Every hook has an
//! install sequence; a call frame keeps the sequence of the hook it calls,
//! so CallNextHookEx finds the next hook even when the current one was
//! removed meanwhile, and a hook installed meanwhile is not called by a
//! chain already running.
use crate::messages::{Envelope, Queues, SendKind};
use std::any::Any;
use std::collections::{HashMap, VecDeque};

/// The hook types (`WH_*`).
pub mod wh {
    pub const MSGFILTER: i32 = -1;
    pub const JOURNALRECORD: i32 = 0;
    pub const JOURNALPLAYBACK: i32 = 1;
    pub const KEYBOARD: i32 = 2;
    pub const GETMESSAGE: i32 = 3;
    pub const CALLWNDPROC: i32 = 4;
    pub const CBT: i32 = 5;
    pub const SYSMSGFILTER: i32 = 6;
    pub const MOUSE: i32 = 7;
    /// WH_HARDWARE: defined in the headers, never implemented by Windows.
    pub const HARDWARE: i32 = 8;
    pub const DEBUG: i32 = 9;
    pub const SHELL: i32 = 10;
    pub const FOREGROUNDIDLE: i32 = 11;
    pub const CALLWNDPROCRET: i32 = 12;
    pub const KEYBOARD_LL: i32 = 13;
    pub const MOUSE_LL: i32 = 14;
}

/// `ERROR_ACCESS_DENIED`: the journaling hooks (Windows 11 does not support
/// them; D442).
pub const ACCESS_DENIED: u32 = 5;
/// `ERROR_INVALID_PARAMETER`: a thread id that is no thread of the process.
pub const INVALID_PARAMETER: u32 = 87;
/// `ERROR_INVALID_HOOK_HANDLE`.
pub const INVALID_HOOK_HANDLE: u32 = 1404;
/// `ERROR_INVALID_HOOK_FILTER`: an unknown hook type.
pub const INVALID_HOOK_FILTER: u32 = 1426;
/// `ERROR_INVALID_FILTER_PROC`: a NULL hook procedure.
pub const INVALID_FILTER_PROC: u32 = 1427;
/// `ERROR_HOOK_NEEDS_HMOD`: a global hook without a module.
pub const HOOK_NEEDS_HMOD: u32 = 1428;
/// `ERROR_GLOBAL_ONLY_HOOK`: a global-only type for one thread.
pub const GLOBAL_ONLY_HOOK: u32 = 1429;

/// LowLevelHooksTimeout's ceiling since Windows 10 1709 (Learn,
/// LowLevelKeyboardProc), milliseconds: minwine's timeout (D442).
pub const LOW_LEVEL_TIMEOUT: u64 = 1000;

/// Is `id` a low-level type, called in the installing thread?
pub fn low_level(id: i32) -> bool {
    matches!(id, wh::KEYBOARD_LL | wh::MOUSE_LL)
}

/// The types Learn's scope table calls "Global only".
fn global_only(id: i32) -> bool {
    matches!(id, wh::KEYBOARD_LL | wh::MOUSE_LL | wh::SYSMSGFILTER | wh::JOURNALRECORD | wh::JOURNALPLAYBACK)
}

/// An installed hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hook {
    pub handle: u64,
    pub id: i32,
    pub proc: u64,
    pub module: u64,
    /// The thread that installed it.
    pub owner: u32,
    /// The thread it watches; 0 for a global hook.
    pub thread: u32,
    pub seq: u64,
    /// SetWindowsHookExA installed it: its procedure takes ANSI text (D1085).
    pub ansi: bool,
}

impl Hook {
    pub fn global(&self) -> bool {
        self.thread == 0
    }
}

/// A hook procedure being called on a thread: its type, the thread whose
/// chain it is, and where in that chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Frame {
    id: i32,
    tid: u32,
    seq: u64,
    global: bool,
    ansi: bool,
}

/// What a chain step found: the hook, and whether a frame was pushed for
/// the calling thread (false: a low-level hook of another thread, to be
/// forwarded there). `from_ansi`: the step comes from an ANSI hook's
/// CallNextHookEx (D1085).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub hook: Hook,
    pub pushed: bool,
    pub from_ansi: bool,
}

/// One low-level input event as a low-level hook sees it: its type
/// (WH_KEYBOARD_LL or WH_MOUSE_LL), wParam (the message) and lParam's
/// structure (KBDLLHOOKSTRUCT, 24 bytes, or MSLLHOOKSTRUCT, 32).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LowLevel {
    pub id: i32,
    pub message: u32,
    pub data: [u8; 32],
    pub len: usize,
}

/// A platform event held until the low-level hooks have seen its input:
/// opaque to this module (the runtime's), with the low-level events it
/// makes. Events behind it wait too, in order.
#[derive(Debug)]
pub struct Held {
    pub id: u64,
    pub event: Box<dyn Any + Send>,
    pub low: Vec<LowLevel>,
    next: usize,
    /// The hook call in flight: a send's id in the queues.
    send: Option<u64>,
    deadline: u64,
    hook: u64,
    blocked: bool,
}

/// What [`Hooks::advance`] did.
#[derive(Debug, Default)]
pub struct Advance {
    /// Events whose input no hook blocked, to process now, in order.
    pub ready: Vec<Box<dyn Any + Send>>,
    /// Hooks that did not answer within the timeout, removed (Learn: since
    /// Windows 7 "the hook is silently removed").
    pub timed_out: Vec<Hook>,
}

/// The process's hooks.
#[derive(Debug, Default)]
pub struct Hooks {
    list: Vec<Hook>,
    next_seq: u64,
    next_handle: u64,
    frames: HashMap<u32, Vec<Frame>>,
    held: VecDeque<Held>,
    next_held: u64,
}

/// HHOOK values: a tag in the high bits of a 32-bit value, as user handles
/// keep their meaning in 32 bits.
const HANDLE_BASE: u64 = 0x7A00_0000;

impl Hooks {
    /// SetWindowsHookExW (D442): type `id`, procedure `proc` of module
    /// `module`, installed by thread `owner` for thread `thread` (0:
    /// global); `thread_ok` says whether `thread` is a thread of the
    /// process. The checks, in this order: the type, the procedure, the
    /// journaling types, a global-only type for one thread, a global hook
    /// without a module (low-level hooks need none), the thread.
    pub fn install(
        &mut self,
        id: i32,
        proc: u64,
        module: u64,
        owner: u32,
        thread: u32,
        thread_ok: bool,
    ) -> Result<u64, u32> {
        if !(wh::MSGFILTER..=wh::MOUSE_LL).contains(&id) || id == wh::HARDWARE {
            return Err(INVALID_HOOK_FILTER);
        }
        if proc == 0 {
            return Err(INVALID_FILTER_PROC);
        }
        if matches!(id, wh::JOURNALRECORD | wh::JOURNALPLAYBACK) {
            return Err(ACCESS_DENIED);
        }
        if thread != 0 && global_only(id) {
            return Err(GLOBAL_ONLY_HOOK);
        }
        if thread == 0 && module == 0 && !low_level(id) {
            return Err(HOOK_NEEDS_HMOD);
        }
        if thread != 0 && !thread_ok {
            return Err(INVALID_PARAMETER);
        }
        self.next_seq += 1;
        self.next_handle += 1;
        let handle = HANDLE_BASE | (self.next_handle & 0x00FF_FFFF);
        self.list.push(Hook { handle, id, proc, module, owner, thread, seq: self.next_seq, ansi: false });
        Ok(handle)
    }

    /// Hook `handle`, just installed, is SetWindowsHookExA's: everything
    /// about it is as for SetWindowsHookExW but the text its procedure takes
    /// (D1085).
    pub fn set_ansi(&mut self, handle: u64) {
        if let Some(h) = self.list.iter_mut().find(|h| h.handle == handle) {
            h.ansi = true;
        }
    }

    /// UnhookWindowsHookEx: the hook goes at once; a procedure being called
    /// goes on, and its CallNextHookEx still reaches the next hook (Learn:
    /// "The hook procedure can be in the state of being called by another
    /// thread even after UnhookWindowsHookEx returns"). Any thread of the
    /// process may remove it.
    pub fn remove(&mut self, handle: u64) -> Result<Hook, u32> {
        let i = self.list.iter().position(|h| h.handle == handle).ok_or(INVALID_HOOK_HANDLE)?;
        Ok(self.list.remove(i))
    }

    /// Is a hook of type `id` installed?
    pub fn any(&self, id: i32) -> bool {
        self.list.iter().any(|h| h.id == id)
    }

    pub fn get(&self, handle: u64) -> Option<Hook> {
        self.list.iter().find(|h| h.handle == handle).copied()
    }

    /// The hook of `id` in thread `tid`'s chain after position `after`
    /// (`None`: the start; `Some((global, seq))`: after the hook of that
    /// sequence in the thread or global part).
    fn after(&self, id: i32, tid: u32, after: Option<(bool, u64)>) -> Option<Hook> {
        let newest_below = |global: bool, below: u64| {
            self.list
                .iter()
                .filter(|h| h.id == id && h.seq < below)
                .filter(|h| if global { h.global() } else { !h.global() && h.thread == tid })
                .max_by_key(|h| h.seq)
                .copied()
        };
        match after {
            None => newest_below(false, u64::MAX).or_else(|| newest_below(true, u64::MAX)),
            Some((false, seq)) => newest_below(false, seq).or_else(|| newest_below(true, u64::MAX)),
            Some((true, seq)) => newest_below(true, seq),
        }
    }

    fn push(&mut self, tid: u32, chain: u32, hook: Hook) -> Step {
        // A low-level hook runs in the thread that installed it (Learn,
        // LowLevelKeyboardProc); the others in the thread of the event.
        let pushed = !low_level(hook.id) || hook.owner == tid;
        if pushed {
            let f = Frame { id: hook.id, tid: chain, seq: hook.seq, global: hook.global(), ansi: hook.ansi };
            self.frames.entry(tid).or_default().push(f);
        }
        Step { hook, pushed, from_ansi: false }
    }

    /// The first hook of `id` for thread `tid`; a frame is pushed when it
    /// is to be called on `tid`.
    pub fn begin(&mut self, tid: u32, id: i32) -> Option<Step> {
        let hook = self.after(id, tid, None)?;
        Some(self.push(tid, tid, hook))
    }

    /// The hook of `id` with sequence `seq` in the `global` part, or the
    /// first one after it: a low-level call forwarded to its thread.
    pub fn begin_at(&mut self, tid: u32, id: i32, seq: u64, global: bool) -> Option<Step> {
        let hook = self.after(id, tid, Some((global, seq.saturating_add(1))))?;
        Some(self.push(tid, tid, hook))
    }

    /// CallNextHookEx on thread `tid`: the hook after its innermost frame.
    pub fn next(&mut self, tid: u32) -> Option<Step> {
        let f = *self.frames.get(&tid)?.last()?;
        let hook = self.after(f.id, f.tid, Some((f.global, f.seq)))?;
        Some(Step { from_ansi: f.ansi, ..self.push(tid, f.tid, hook) })
    }

    /// The innermost frame of thread `tid` ends.
    pub fn end(&mut self, tid: u32) {
        if let Some(v) = self.frames.get_mut(&tid) {
            v.pop();
            if v.is_empty() {
                self.frames.remove(&tid);
            }
        }
    }

    /// Thread `tid` ended: the hooks it installed and the hooks that watch
    /// it go with it (a hook belongs to its thread), and its frames.
    pub fn end_thread(&mut self, tid: u32) -> Vec<Hook> {
        let (gone, kept): (Vec<Hook>, Vec<Hook>) =
            self.list.iter().partition(|h| h.owner == tid || (h.thread == tid && tid != 0));
        self.list = kept;
        self.frames.remove(&tid);
        gone
    }

    // ------------------------------------------------------------ held input

    /// Is any platform event held?
    pub fn holding(&self) -> bool {
        !self.held.is_empty()
    }

    /// Hold `event` behind the events already held, with the low-level
    /// events its input makes (none for an event that only keeps its place).
    pub fn hold(&mut self, event: Box<dyn Any + Send>, low: Vec<LowLevel>) -> u64 {
        self.next_held += 1;
        let id = self.next_held;
        self.held.push_back(Held { id, event, low, next: 0, send: None, deadline: 0, hook: 0, blocked: false });
        id
    }

    /// The low-level event of held event `id` whose hook call is in flight.
    pub fn low_level_event(&self, id: u64) -> Option<LowLevel> {
        let h = self.held.iter().find(|h| h.id == id)?;
        h.low.get(h.next).copied()
    }

    /// The earliest deadline of a hook call in flight.
    pub fn deadline(&self) -> Option<u64> {
        self.held.front().and_then(|h| h.send.map(|_| h.deadline))
    }

    /// Move the held events on: a hook call answered, or past `timeout`
    /// milliseconds, lets the next low-level event go to the newest hook
    /// of its type (a sync send of [`nt_types::window::private::HOOK_LL`]
    /// to the thread that installed it); an event whose low-level events
    /// all went through is ready, unless a hook answered nonzero for one of
    /// them (Learn: a nonzero value prevents "passing the message to the
    /// rest of the hook chain or the target window procedure").
    pub fn advance(&mut self, queues: &mut Queues, now: u64, timeout: u64) -> Advance {
        let mut out = Advance::default();
        loop {
            let newest = |list: &[Hook], id: i32| list.iter().filter(|h| h.id == id).max_by_key(|h| h.seq).copied();
            let Some(h) = self.held.front_mut() else { break };
            if let Some(id) = h.send {
                if let Some(r) = queues.take_reply(id) {
                    h.blocked |= r != 0;
                } else if now >= h.deadline {
                    let _ = queues.abandon(id);
                    if let Some(i) = self.list.iter().position(|x| x.handle == h.hook) {
                        out.timed_out.push(self.list.remove(i));
                    }
                } else {
                    break;
                }
                h.send = None;
                h.next += 1;
            }
            if let Some(low) = h.low.get(h.next).copied() {
                match newest(&self.list, low.id) {
                    Some(hook) => {
                        let e = Envelope::new(0, nt_types::window::private::HOOK_LL, h.id, 0, false, SendKind::Sync);
                        match queues.send(0, hook.owner, e, now) {
                            Ok(sid) => {
                                h.send = Some(sid);
                                h.deadline = now.saturating_add(timeout);
                                h.hook = hook.handle;
                                break;
                            }
                            Err(_) => h.next += 1,
                        }
                    }
                    None => h.next += 1,
                }
                continue;
            }
            let h = self.held.pop_front().expect("front");
            if !h.blocked {
                out.ready.push(h.event);
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "hooks_tests.rs"]
mod tests;
