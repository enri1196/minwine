//! WinEvents, shell hook windows, and the hook functions older than
//! SetWindowsHookEx (M11, P13, D1316).
//!
//! user32 raises an event where it makes the change the event is about
//! ([`raise`], [`window`]); a program raises its own with NotifyWinEvent. An
//! in-context hook of this process is called there and then, on the thread
//! that raised the event. Any other hook is called on the thread that set it,
//! from its message loop: the event goes to that thread's message-only window
//! ([`CLASS`]) as `private::WIN_EVENT`, from another process of the prefix too.
//! No DLL is ever loaded into another process (D442): Learn has such events
//! delivered out of context, which is how an in-context hook gets them here.
//!
//! The same windows carry what a shell hook window is told.
//!
//! No hook is called and nothing is sent while the [`Table`] is held.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use guest_common::field;
use nt_types::abi::{CopyDataStruct, FileTime, WndClassExW};
use nt_types::window::{self as op, private};
use nt_types::winevent::{self as we, Event, Filter, event as ev, flag, objid, shell};

use crate::bridge::{Win32, ask, error, fail, last, set_last, unnoticed};
use crate::handle::{HHook, HModule, HWND_MESSAGE, HWinEventHook, Handle, Hwnd};
use crate::imports as k;
use crate::list::List;
use crate::message::{Charset, HookFn, LParam, LResult, Message, WParam, WndProc, WndProcFn};
use crate::ptr::{FnPtr, GuestPtr, Monitor, start_of, thread_id};
use crate::send::{How, send};
use crate::window::Window;
use crate::{class, focus, hooks, state};

/// The class of the windows events are sent to, one for each thread that has
/// a hook or a shell hook window.
const CLASS: [u16; 17] = {
    let name = b"MinwineWinEvents";
    let mut out = [0u16; 17];
    let mut i = 0;
    while i < name.len() {
        out[i] = name[i] as u16;
        i += 1;
    }
    out
};

/// `WINEVENTPROC`.
pub(crate) type EventFn = extern "system" fn(HWinEventHook, u32, Hwnd, i32, i32, u32, u32);

/// Handles go up, so the newest hook has the highest.
#[derive(Clone, Copy)]
struct Hook {
    handle: u32,
    filter: Filter,
    procedure: FnPtr<EventFn>,
    /// The window of the thread that set it.
    sink: Hwnd,
    /// [`shared_clock`] when it was set.
    since: u32,
}

/// A shell hook window, and the window its thread hears other processes by.
struct Shell {
    hwnd: Hwnd,
    sink: Hwnd,
}

/// An event on its way to a hook of another thread.
struct Pending {
    number: u32,
    sink: Hwnd,
    event: Event,
}

/// A hook that SetWindowsHookEx set.
struct Older {
    id: i32,
    procedure: FnPtr<HookFn>,
    /// The thread it is set on, 0 for every thread.
    thread: u32,
    /// The thread that set it.
    owner: u32,
    hook: HHook,
}

struct Table {
    next: u32,
    hooks: List<Hook>,
    shells: List<Shell>,
    /// Every thread's window.
    sinks: List<(u32, Hwnd)>,
    /// The threads in [`quietly`].
    busy: List<u32>,
    pending: List<Pending>,
    older: List<Older>,
}

static TABLE: Monitor<Table> = Monitor::new(Table {
    next: 0x1_0001,
    hooks: List::new(),
    shells: List::new(),
    sinks: List::new(),
    busy: List::new(),
    pending: List::new(),
    older: List::new(),
});

/// The hooks and shell hook windows of this process: nothing to look up
/// without any.
static MINE: AtomicU32 = AtomicU32::new(0);
/// How many threads are making or destroying a window of [`CLASS`]
/// ([`Table::busy`]), which raises nothing.
static BUSY: AtomicU32 = AtomicU32::new(0);

fn table<R>(f: impl FnOnce(&mut Table) -> R) -> Option<R> {
    TABLE.with(|t| {
        let r = f(t);
        MINE.store((t.hooks.len() + t.shells.len()) as u32, Ordering::Release);
        BUSY.store(t.busy.len() as u32, Ordering::Release);
        r
    })
}

// ------------------------------------------------------------ the windows

/// This thread's window for events; NULL when there is none to have.
fn sink() -> Hwnd {
    static REGISTERED: AtomicBool = AtomicBool::new(false);
    let me = thread_id();
    let known = |t: &mut Table| t.sinks.iter().find(|s| s.0 == me).map(|s| s.1);
    if let Some(h) = table(known).flatten() {
        if h.exists() {
            return h;
        }
        forget(h);
    }
    // Two threads that come here first both register it: the second one's is
    // refused, and none goes on before the class is there.
    if !REGISTERED.load(Ordering::Acquire) {
        let procedure = WndProc::of(crate::default::DefWindowProcW as WndProcFn);
        class::register_system(WndClassExW {
            cb_size: size_of::<WndClassExW>() as u32,
            wnd_proc: nt_types::narrow(procedure.addr()),
            instance: nt_types::narrow(state::module().wide()),
            class_name: start_of(&CLASS).arg(),
            ..WndClassExW::default()
        });
        REGISTERED.store(true, Ordering::Release);
    }
    let h = quietly(|| Hwnd::from_wide(crate::ddeml::new_window(&CLASS)));
    if !h.is_null() && table(|t| t.sinks.push((me, h))) != Some(true) {
        quietly(|| crate::create::DestroyWindow(h));
        return Hwnd::NULL;
    }
    // The other processes look again from here on.
    if !h.is_null()
        && let Some(page) = listeners()
    {
        page.fetch_add(1);
    }
    h
}

/// `f`, whose windows raise no events.
fn quietly<R>(f: impl FnOnce() -> R) -> R {
    let me = thread_id();
    table(|t| t.busy.push(me));
    let r = f();
    table(|t| t.busy.take(|b| *b == me));
    r
}

/// Window `sink` is gone, and its thread with it.
fn forget(sink: Hwnd) {
    table(|t| {
        t.hooks.retain(|h| h.sink != sink);
        t.shells.retain(|s| s.sink != sink);
        t.pending.retain(|p| p.sink != sink);
        t.sinks.retain(|s| s.1 != sink);
    });
}

/// The calling thread ends, and what it set with it.
pub(crate) fn thread_gone() {
    let me = thread_id();
    if let Some(sink) = table(|t| t.sinks.iter().find(|s| s.0 == me).map(|s| s.1)).flatten() {
        forget(sink);
    }
    while let Some(gone) = table(|t| t.older.take(|o| o.owner == me)).flatten() {
        hooks::forget(gone.id);
    }
}

/// Destroy this thread's window when nothing of the thread's needs it.
fn release_sink() {
    let me = thread_id();
    let unused = table(|t| {
        let h = t.sinks.iter().find(|s| s.0 == me)?.1;
        let used = t.hooks.iter().any(|x| x.sink == h) || t.shells.iter().any(|x| x.sink == h);
        if used {
            return None;
        }
        t.pending.retain(|p| p.sink != h);
        t.sinks.take(|s| s.1 == h).map(|_| h)
    });
    if let Some(h) = unused.flatten() {
        quietly(|| crate::create::DestroyWindow(h));
    }
}

/// The window of [`CLASS`] of another process after `after`; NULL for none.
fn next_foreign(mut after: Hwnd) -> Hwnd {
    loop {
        let title = GuestPtr::<u16>::null();
        after = ask(op::CLASS, (op::class::FIND, HWND_MESSAGE, after, start_of(&CLASS), title)).quiet();
        if after.is_null() || crate::dde::elsewhere(after.wide()) {
            return after;
        }
    }
}

/// How often a process of the prefix began to listen, in a page they all map;
/// `None` without the page. The handle stays open: its name goes with the last.
fn listeners() -> Option<GuestPtr<u32>> {
    const PAGE_READWRITE: u32 = 4;
    const FILE_MAP_WRITE: u32 = 2;
    const NONE: u64 = 1;
    static PAGE: AtomicU64 = AtomicU64::new(0);
    let mut at = PAGE.load(Ordering::Acquire);
    if at == 0 {
        let name = b"MinwineWinEvents\0".map(u16::from);
        let (h, page) = unnoticed(|| {
            let paging_file = Handle::from_wide(u64::MAX);
            let h = k::CreateFileMappingW(paging_file, GuestPtr::null(), PAGE_READWRITE, 0, 4096, start_of(&name));
            (h, if h.is_null() { GuestPtr::null() } else { k::MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0) })
        });
        at = if page.is_null() { NONE } else { page.addr() };
        // A second thread's page is the same one mapped again.
        if let Err(first) = PAGE.compare_exchange(0, at, Ordering::AcqRel, Ordering::Acquire) {
            if !page.is_null() {
                k::UnmapViewOfFile(page);
            }
            at = first;
        }
        if !h.is_null() && at != page.addr() {
            k::CloseHandle(h);
        }
    }
    (at != NONE).then(|| GuestPtr::new(at))
}

/// The first window of another process that hears events; NULL for none. An
/// answer of none holds until another process begins to listen.
fn foreign() -> Hwnd {
    /// The count at which there was none, and 1; 0 when that is not known.
    static NONE_AT: AtomicU64 = AtomicU64::new(0);
    let now = listeners().map(|page| u64::from(page.load()) + 1);
    if now == Some(NONE_AT.load(Ordering::Relaxed)) {
        return Hwnd::NULL;
    }
    let h = next_foreign(Hwnd::NULL);
    NONE_AT.store(if h.is_null() { now.unwrap_or(0) } else { 0 }, Ordering::Relaxed);
    h
}

// ------------------------------------------------------------ raising

/// Raise `event` about `object` of window `hwnd` (NULL for none). The last error
/// stays.
pub(crate) fn raise(event: u32, hwnd: Hwnd, object: i32) {
    raise_child(event, hwnd, object, 0);
}

/// [`raise`] about child `child` of the object.
pub(crate) fn raise_child(event: u32, hwnd: Hwnd, object: i32, child: i32) {
    if let Some(heard) = heard() {
        unnoticed(|| tell(heard, event, hwnd, object, child));
    }
}

/// Raise `event` about window `hwnd` itself, and tell the shell hook windows
/// `code` when it is a window a taskbar shows: top-level, without an owner,
/// and no tool window (inferred; Learn has "top-level, unowned").
pub(crate) fn window(event: u32, hwnd: Hwnd, code: u32) {
    const GW_OWNER: u32 = 4;
    let Some(heard) = heard() else { return };
    unnoticed(|| {
        if event != 0 {
            tell(heard, event, hwnd, objid::WINDOW, 0);
        }
        let shown = !hwnd.is_child()
            && hwnd.ex_style() & crate::window::ws_ex::TOOLWINDOW == 0
            && focus::GetWindow(hwnd.raw(), GW_OWNER) == 0;
        if shown {
            tell(heard, ev::SHELL | code, hwnd, objid::WINDOW, 0);
        }
    });
}

/// Who may hear an event.
#[derive(Clone, Copy)]
struct Heard {
    /// Hooks and shell hook windows of this process.
    mine: bool,
    /// The first window of another one, or NULL.
    other: Hwnd,
}

/// `None` when nobody hears events.
fn heard() -> Option<Heard> {
    if BUSY.load(Ordering::Acquire) != 0 {
        let me = thread_id();
        if table(|t| t.busy.contains(&me)) == Some(true) {
            return None;
        }
    }
    let heard = Heard { mine: MINE.load(Ordering::Acquire) != 0, other: foreign() };
    (heard.mine || !heard.other.is_null()).then_some(heard)
}

/// The system time in milliseconds, its low 32 bits: the clock two processes
/// share, whose tick counts start with them (D53). The precise one: the other
/// is a clock tick behind, in each process another part of one.
fn shared_clock() -> u32 {
    let mut t = FileTime::default();
    let t = GuestPtr::of(&mut t);
    k::GetSystemTimePreciseAsFileTime(t);
    let FileTime { low_date_time: low, high_date_time: high } = t.read();
    ((u64::from(high) << 32 | u64::from(low)) / 10_000) as u32
}

fn tell(heard: Heard, event: u32, hwnd: Hwnd, object: i32, child: i32) {
    let (thread, process) = match hwnd.thread() {
        0 => (thread_id(), k::GetCurrentProcessId()),
        // The window's thread (Learn: "or the thread that owns the current
        // window").
        t => (t, hwnd.process()),
    };
    let e = Event { event, hwnd: hwnd.wide() as u32, object, child, thread, process, time: k::GetTickCount() };
    if heard.mine {
        if event & ev::SHELL != 0 { shells(&e, None) } else { hooks_of_mine(&e) }
    }
    let mut h = heard.other;
    while !h.is_null() {
        let mut e = Event { time: shared_clock(), ..e };
        let mut cds = CopyDataStruct {
            cb_data: size_of::<Event>() as u32,
            lp_data: GuestPtr::of(&mut e).arg(),
            ..CopyDataStruct::default()
        };
        // A window that went: the event is lost, as those of a hook whose
        // thread went are. So is one its full queue has no room for.
        static SAID: AtomicBool = AtomicBool::new(false);
        let m = Message::new(h, private::WIN_EVENT, WParam::ZERO, LParam::at(GuestPtr::of(&mut cds)));
        let lost = send(m, How::Notify, Charset::Unicode).is_none() && last() != error::INVALID_WINDOW_HANDLE;
        if lost && !SAID.swap(true, Ordering::Relaxed) {
            guest_common::log::log(&[
                b"WinEvents: a hook of another process misses events: too many wait for its thread",
            ]);
        }
        h = next_foreign(h);
    }
}

/// The window an event is about.
fn window_of(e: &Event) -> Hwnd {
    Hwnd::from_wide(e.hwnd as i32 as i64 as u64)
}

/// Call this process's in-context hooks of `e` and send it to the others: from the newest
/// to the oldest (native runs D35 and D36), one at a time, by handle: a hook's procedure
/// may set and remove hooks. One it sets does not get this event, and one it removes gets
/// nothing any more.
fn hooks_of_mine(e: &Event) {
    let mut before = u32::MAX;
    while let Some(h) = table(|t| next_hook(t, before, |h| h.filter.wants(e))).flatten() {
        // The first one is the newest of all: what comes later is above it.
        before = h.handle;
        if h.filter.flags & flag::IN_CONTEXT != 0 {
            invoke(&h, e);
            continue;
        }
        let number = table(|t| {
            let number = t.next;
            t.next += 2;
            t.pending.push(Pending { number, sink: h.sink, event: *e }).then_some(number)
        });
        let Some(number) = number.flatten() else { return };
        let (wp, lp) = (WParam::number(u64::from(h.handle)), LParam::number(u64::from(number)));
        if send(Message::new(h.sink, private::WIN_EVENT, wp, lp), How::Notify, Charset::Unicode).is_none() {
            let _ = take(number, h.sink);
            if last() == error::INVALID_WINDOW_HANDLE {
                forget(h.sink);
            }
        }
    }
}

/// The newest hook older than `before` that is one of `wanted`.
fn next_hook(t: &Table, before: u32, wanted: impl Fn(&Hook) -> bool) -> Option<Hook> {
    t.hooks.iter().filter(|h| h.handle < before && wanted(h)).max_by_key(|h| h.handle).copied()
}

/// The event with that number for the window `sink`: nobody else's, and only once.
fn take(number: u32, sink: Hwnd) -> Option<Event> {
    table(|t| t.pending.take(|p| p.number == number && p.sink == sink)).flatten().map(|p| p.event)
}

fn invoke(h: &Hook, e: &Event) {
    if let Some(f) = h.procedure.get() {
        let hook = HWinEventHook::from_wide(u64::from(h.handle));
        f.call((hook, e.event, window_of(e), e.object, e.child, e.thread, e.time));
    }
}

/// Post shell event `e` to this process's shell hook windows, or to those
/// that hear other processes by window `only`.
fn shells(e: &Event, only: Option<Hwnd>) {
    let name = b"SHELLHOOK\0".map(u16::from);
    let message = crate::clipboard::RegisterWindowMessageW(start_of(&name).arg());
    let code = WParam::number(u64::from(e.event & !ev::SHELL));
    let mut told = List::<Hwnd>::new();
    // One at a time: a window may come and go meanwhile.
    while let Some(hwnd) = table(|t| {
        t.shells.iter().filter(|s| only.is_none_or(|o| o == s.sink)).map(|s| s.hwnd).find(|h| !told.contains(h))
    })
    .flatten()
    {
        if !told.push(hwnd) {
            return;
        }
        let _ = ask(op::POST, (hwnd, message, code, LParam::window(window_of(e))));
    }
}

/// A `private::WIN_EVENT` for a window of this thread.
pub(crate) fn arrived(m: Message) -> LResult {
    let sink = m.hwnd;
    if !m.wp.is_zero() {
        // Not a hook that was removed meanwhile.
        if let Some(e) = take(m.lp.uint(), sink)
            && let Some(h) = table(|t| t.hooks.iter().find(|h| h.handle == m.wp.uint()).copied()).flatten()
        {
            invoke(&h, &e);
        }
        return LResult::ZERO;
    }
    let c = m.lp.ptr::<CopyDataStruct>();
    if c.is_null() || field!(c, CopyDataStruct.cb_data).read() != size_of::<Event>() as u32 {
        return LResult::ZERO;
    }
    let mut e = GuestPtr::<Event>::new(nt_types::wide(field!(c, CopyDataStruct.lp_data).read())).read();
    // Its time on this process's clock.
    let raised = e.time;
    e.time = k::GetTickCount().wrapping_sub(shared_clock().wrapping_sub(raised));
    if e.event & ev::SHELL != 0 {
        shells(&e, Some(sink));
        return LResult::ZERO;
    }
    // A hook set after the event was raised does not get it. More than a
    // minute is the system time set back, not an event that waited.
    let mine = |h: &Hook| h.sink == sink && h.filter.wants(&e) && !(1..60_000).contains(&h.since.wrapping_sub(raised));
    let mut before = u32::MAX;
    while let Some(h) = table(|t| next_hook(t, before, mine)).flatten() {
        before = h.handle;
        invoke(&h, &e);
    }
    LResult::ZERO
}

/// The window of message `m` the focus code just sent has changed: the
/// events its new state stands for.
pub(crate) fn focus_sent(hwnd: Hwnd, m: u32, wp: WParam) {
    const WM_ACTIVATE: u32 = 0x6;
    const WM_SETFOCUS: u32 = 0x7;
    const WM_CAPTURECHANGED: u32 = 0x215;
    /// The window last told as the foreground window.
    static FOREGROUND: AtomicU64 = AtomicU64::new(0);
    match m {
        WM_SETFOCUS => raise(ev::FOCUS, hwnd, objid::CLIENT),
        WM_ACTIVATE if wp.low() == 0 => {
            let _ = FOREGROUND.compare_exchange(hwnd.wide(), 0, Ordering::AcqRel, Ordering::Relaxed);
        }
        WM_ACTIVATE => {
            if focus::GetForegroundWindow() == hwnd.wide()
                && FOREGROUND.swap(hwnd.wide(), Ordering::AcqRel) != hwnd.wide()
            {
                window(ev::FOREGROUND, hwnd, shell::WINDOW_ACTIVATED);
            }
        }
        WM_CAPTURECHANGED => raise(ev::CAPTURE_END, hwnd, objid::WINDOW),
        _ => {}
    }
}

/// Window `hwnd` has changed by `flags`: before its messages, and before those
/// of an activation, tell of it (native run r2, D1419).
pub(crate) fn moved(hwnd: Hwnd, flags: u32) {
    const GA_PARENT: u32 = 1;
    if heard().is_none() {
        return;
    }
    for (event, parent) in we::moved(flags, !hwnd.is_child()) {
        if parent {
            // The parent's children have another order; for a top-level window
            // that is the desktop window.
            let p = Hwnd::from_wide(focus::GetAncestor(hwnd.raw(), GA_PARENT));
            raise(event, p, objid::CLIENT);
        } else {
            raise(event, hwnd, objid::WINDOW);
        }
    }
}

// ------------------------------------------------------------ WinEvent functions

/// Is there a thread `id`?
fn is_thread(id: u32) -> bool {
    const THREAD_QUERY_LIMITED_INFORMATION: u32 = 0x800;
    unnoticed(|| {
        let h = k::OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, id);
        !h.is_null() && k::CloseHandle(h) != 0
    })
}

/// `HWINEVENTHOOK SetWinEventHook(DWORD min, DWORD max, HMODULE, WINEVENTPROC,
/// DWORD process, DWORD thread, DWORD flags)`. An in-context hook gets the
/// events of its own process as they happen, those of other processes out of
/// context. The errors are Windows' (native run D36): a flag that is none and a
/// process that is none are no error, a thread that is none is.
#[unsafe(no_mangle)]
pub extern "system" fn SetWinEventHook(
    min: u32,
    max: u32,
    module: HModule,
    procedure: FnPtr<EventFn>,
    process: u32,
    thread: u32,
    flags: u32,
) -> HWinEventHook {
    if procedure.is_null() {
        return failed(error::INVALID_FILTER_PROC);
    }
    if min > max {
        return failed(error::INVALID_HOOK_FILTER);
    }
    if flags & flag::IN_CONTEXT != 0 && module.is_null() {
        return failed(error::HOOK_NEEDS_HMOD);
    }
    if !module.is_null() && !hooks::is_loaded(module) {
        return HWinEventHook::NULL;
    }
    if thread != 0 && !is_thread(thread) {
        return failed(error::INVALID_THREAD_ID);
    }
    let sink = sink();
    if sink.is_null() {
        return HWinEventHook::NULL;
    }
    let filter = Filter {
        min,
        max: max.min(ev::MAX),
        process,
        thread,
        flags,
        own_process: k::GetCurrentProcessId(),
        own_thread: thread_id(),
    };
    let handle = table(|t| {
        let handle = t.next;
        t.next += 2;
        t.hooks.push(Hook { handle, filter, procedure, sink, since: shared_clock() }).then_some(handle)
    });
    match handle.flatten() {
        Some(h) => HWinEventHook::from_wide(u64::from(h)),
        None => {
            release_sink();
            failed(Win32::NOT_ENOUGH_MEMORY)
        }
    }
}

fn failed(e: Win32) -> HWinEventHook {
    set_last(e);
    HWinEventHook::NULL
}

/// `BOOL UnhookWinEvent(HWINEVENTHOOK)`: only on the thread that set the hook
/// (Learn); ERROR_INVALID_HANDLE otherwise (native run D36 for NULL). Events on their way
/// to it are dropped.
#[unsafe(no_mangle)]
pub extern "system" fn UnhookWinEvent(hook: HWinEventHook) -> u32 {
    let me = thread_id();
    let gone = table(|t| t.hooks.take(|h| u64::from(h.handle) == hook.wide() && h.filter.own_thread == me));
    if gone.flatten().is_none() {
        return fail(Win32::INVALID_HANDLE);
    }
    release_sink();
    1
}

/// `BOOL IsWinEventHookInstalled(DWORD event)`: never a false FALSE (Learn);
/// a hook of another process answers for every event.
#[unsafe(no_mangle)]
pub extern "system" fn IsWinEventHookInstalled(event: u32) -> u32 {
    let mine = table(|t| t.hooks.iter().any(|h| h.filter.covers(event))) == Some(true);
    u32::from(mine || !foreign().is_null())
}

/// `void NotifyWinEvent(DWORD event, HWND, LONG object, LONG child)`. A handle
/// that is no window raises nothing, and NULL is none (native run r2, D1419).
/// So does a number that is no event's, without an error (native run D36).
#[unsafe(no_mangle)]
pub extern "system" fn NotifyWinEvent(event: u32, hwnd: Hwnd, object: i32, child: i32) {
    if event != 0 && event <= ev::MAX && hwnd.is_valid() {
        raise_child(event, hwnd, object, child);
    }
}

// ------------------------------------------------------------ shell hook windows

/// `BOOL RegisterShellHookWindow(HWND)`: the window gets the registered
/// message "SHELLHOOK" for the taskbar windows of every program of the prefix:
/// HSHELL_WINDOWCREATED, _WINDOWDESTROYED, _WINDOWACTIVATED, _REDRAW (a new
/// title) and _FLASH. A window of another process is ERROR_ACCESS_DENIED: a
/// limit, as Windows answers otherwise. A window that is registered already is
/// FALSE (native run r2, D1419: both concluded from what a check of two calls
/// said and what came of them).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterShellHookWindow(hwnd: Hwnd) -> u32 {
    if !hwnd.is_valid() {
        return 0;
    }
    if hwnd.process() != k::GetCurrentProcessId() {
        return fail(Win32::ACCESS_DENIED);
    }
    if table(|t| t.shells.iter().any(|s| s.hwnd == hwnd)) == Some(true) {
        return 0;
    }
    let sink = sink();
    if sink.is_null() {
        return 0;
    }
    if table(|t| t.shells.push(Shell { hwnd, sink })) != Some(true) {
        release_sink();
        return fail(Win32::NOT_ENOUGH_MEMORY);
    }
    1
}

/// `BOOL DeregisterShellHookWindow(HWND)`: TRUE for a window that is not
/// registered too (native run r2, D1419).
#[unsafe(no_mangle)]
pub extern "system" fn DeregisterShellHookWindow(hwnd: Hwnd) -> u32 {
    let gone = table(|t| t.shells.take(|s| s.hwnd == hwnd));
    if gone.flatten().is_some() {
        release_sink();
        return 1;
    }
    u32::from(hwnd.is_valid())
}

/// Window `hwnd` is being destroyed: it is no shell hook window any more.
pub(crate) fn destroyed(hwnd: Hwnd) {
    if MINE.load(Ordering::Acquire) != 0 {
        table(|t| t.shells.retain(|s| s.hwnd != hwnd));
    }
}

// ------------------------------------------------------------ the older hook functions

/// SetWindowsHookEx set `hook` on `thread` (0 for every thread).
pub(crate) fn hook_set(id: i32, procedure: FnPtr<HookFn>, thread: u32, hook: HHook) {
    let owner = thread_id();
    table(|t| t.older.push(Older { id, procedure, thread, owner, hook }));
}

/// `hook` is gone.
pub(crate) fn hook_gone(hook: HHook) {
    table(|t| t.older.retain(|o| o.hook != hook));
}

/// What SetWindowsHook returns for a hook `set` sets on the calling thread:
/// NULL for the thread's first of its type, though it is set, and its handle
/// for the others (native run r2, D1419). NULL is a failure's answer too.
fn older(id: i32, set: impl FnOnce(u32) -> HHook) -> HHook {
    let me = thread_id();
    let first = table(|t| !t.older.iter().any(|o| (o.id, o.thread) == (id, me))) != Some(false);
    let h = set(me);
    if first { HHook::NULL } else { h }
}

/// `HHOOK SetWindowsHookW(int type, HOOKPROC)`. Learn has no page for it; the
/// SDK declares it, and says to use SetWindowsHookEx: that function's hook on
/// the calling thread (native run r2).
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowsHookW(id: i32, procedure: FnPtr<HookFn>) -> HHook {
    older(id, |me| hooks::SetWindowsHookExW(id, procedure, HModule::NULL, me))
}

/// `HHOOK SetWindowsHookA(int type, HOOKPROC)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowsHookA(id: i32, procedure: FnPtr<HookFn>) -> HHook {
    older(id, |me| hooks::SetWindowsHookExA(id, procedure, HModule::NULL, me))
}

/// `BOOL UnhookWindowsHook(int type, HOOKPROC)`: the calling thread's newest
/// hook with that type and procedure (native run r2); ERROR_HOOK_NOT_INSTALLED when there
/// is none (native run D36).
#[unsafe(no_mangle)]
pub extern "system" fn UnhookWindowsHook(id: i32, procedure: FnPtr<HookFn>) -> u32 {
    let me = thread_id();
    let newest = |t: &mut Table| {
        t.older.iter().rfind(|o| (o.id, o.procedure.addr(), o.thread) == (id, procedure.addr(), me)).map(|o| o.hook)
    };
    while let Some(hook) = table(newest).flatten() {
        if hooks::UnhookWindowsHookEx(hook) != 0 {
            return 1;
        }
        // One of an ended thread with this one's id is gone already.
        hook_gone(hook);
    }
    fail(error::HOOK_NOT_INSTALLED)
}
