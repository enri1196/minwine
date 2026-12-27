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

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use guest_common::field;
use nt_types::abi::{CopyDataStruct, WndClassExW};
use nt_types::window::{self as op, private, query as q, send as sf};
use nt_types::winevent::{self as we, Event, Filter, event as ev, flag, objid, shell};
use nt_types::{Ptr, SPtr};

use crate::hooks;
use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::ptr::{self, GuestFn, GuestPtr, Monitor};
use crate::{call_e, focus, state};

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
const ERROR_INVALID_HOOK_FILTER: u32 = 1426;
const ERROR_INVALID_FILTER_PROC: u32 = 1427;
const ERROR_HOOK_NEEDS_HMOD: u32 = 1428;

const HEAP: ProcessHeap = ProcessHeap::new();
const HWND_MESSAGE: u64 = u64::MAX - 2;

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
type Procedure = GuestFn<extern "system" fn(SPtr, u32, SPtr, i32, i32, u32, u32)>;

#[derive(Clone, Copy)]
struct Hook {
    handle: u32,
    filter: Filter,
    procedure: u64,
    /// The window of the thread that set it.
    sink: u64,
    /// [`shared_clock`] when it was set.
    since: u32,
}

/// A shell hook window, and the window its thread hears other processes by.
struct Shell {
    hwnd: u64,
    sink: u64,
}

struct Table {
    next: u32,
    hooks: Vec<Hook, ProcessHeap>,
    shells: Vec<Shell, ProcessHeap>,
    /// Every thread's window: (thread, window).
    sinks: Vec<(u32, u64), ProcessHeap>,
    /// The threads in [`quietly`].
    busy: Vec<u32, ProcessHeap>,
    /// The hooks SetWindowsHookEx set: (type, procedure, thread, handle).
    older: Vec<(i32, u64, u32, u64), ProcessHeap>,
}

static TABLE: Monitor<Option<Table>> = Monitor::new(None);

/// The hooks and shell hook windows of this process: nothing to look up
/// without any.
static MINE: AtomicU32 = AtomicU32::new(0);
/// How many threads are making or destroying a window of [`CLASS`]
/// ([`Table::busy`]), which raises nothing.
static BUSY: AtomicU32 = AtomicU32::new(0);

fn table<R>(f: impl FnOnce(&mut Table) -> R) -> Option<R> {
    TABLE.with(|t| {
        let t = t.get_or_insert_with(|| Table {
            next: 0x1_0001,
            hooks: Vec::new_in(HEAP),
            shells: Vec::new_in(HEAP),
            sinks: Vec::new_in(HEAP),
            busy: Vec::new_in(HEAP),
            older: Vec::new_in(HEAP),
        });
        let r = f(t);
        MINE.store((t.hooks.len() + t.shells.len()) as u32, Ordering::Release);
        BUSY.store(t.busy.len() as u32, Ordering::Release);
        r
    })
}

fn push<T>(v: &mut Vec<T, ProcessHeap>, x: T) -> bool {
    let ok = v.try_reserve(1).is_ok();
    if ok {
        v.push(x);
    }
    ok
}

// ------------------------------------------------------------ the windows

/// This thread's window for events; 0 when there is none to have.
fn sink() -> u64 {
    static REGISTERED: AtomicBool = AtomicBool::new(false);
    let me = k::GetCurrentThreadId();
    let known = |t: &mut Table| t.sinks.iter().find(|s| s.0 == me).map(|s| s.1);
    if let Some(h) = table(known).flatten() {
        if state::IsWindow(nt_types::narrow(h)) != 0 {
            return h;
        }
        forget(h);
    }
    // Two threads that come here first both register it: the second one's is
    // refused, and none goes on before the class is there.
    if !REGISTERED.load(Ordering::Acquire) {
        let procedure = crate::DefWindowProcW as extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64;
        let mut wc = WndClassExW {
            cb_size: size_of::<WndClassExW>() as u32,
            wnd_proc: nt_types::narrow(procedure as usize as u64),
            instance: nt_types::narrow(state::module()),
            class_name: nt_types::narrow(CLASS.as_ptr() as u64),
            ..WndClassExW::default()
        };
        // 2: a system class (op::REGISTER), Unicode.
        call_e(op::REGISTER, &[ptr::addr_of(&mut wc), 2]);
        REGISTERED.store(true, Ordering::Release);
    }
    let h = quietly(|| crate::ddeml::new_window(&CLASS));
    if h != 0 && table(|t| push(&mut t.sinks, (me, h))) != Some(true) {
        quietly(|| crate::DestroyWindow(nt_types::narrow(h)));
        return 0;
    }
    // The other processes look again from here on.
    if h != 0
        && let Some(page) = listeners()
    {
        ptr::fetch_add_u32(page, 1);
    }
    h
}

/// `f`, whose windows raise no events.
fn quietly<R>(f: impl FnOnce() -> R) -> R {
    let me = k::GetCurrentThreadId();
    table(|t| push(&mut t.busy, me));
    let r = f();
    table(|t| t.busy.iter().position(|b| *b == me).map(|i| t.busy.swap_remove(i)));
    r
}

/// Window `sink` is gone, and its thread with it.
fn forget(sink: u64) {
    table(|t| {
        t.hooks.retain(|h| h.sink != sink);
        t.shells.retain(|s| s.sink != sink);
        t.sinks.retain(|s| s.1 != sink);
    });
}

/// Destroy this thread's window when nothing of the thread's needs it.
fn release_sink() {
    let me = k::GetCurrentThreadId();
    let unused = table(|t| {
        let i = t.sinks.iter().position(|s| s.0 == me)?;
        let h = t.sinks[i].1;
        let used = t.hooks.iter().any(|x| x.sink == h) || t.shells.iter().any(|x| x.sink == h);
        (!used).then(|| t.sinks.swap_remove(i).1)
    });
    if let Some(h) = unused.flatten() {
        quietly(|| crate::DestroyWindow(nt_types::narrow(h)));
    }
}

/// The window of [`CLASS`] of another process after `after`; 0 for none.
fn next_foreign(mut after: u64) -> u64 {
    loop {
        after = call_e(op::CLASS, &[op::class::FIND, HWND_MESSAGE, after, CLASS.as_ptr() as u64, 0]).0;
        if after == 0 || crate::dde::elsewhere(after) {
            return after;
        }
    }
}

/// How often a process of the prefix began to listen, in a page they all map;
/// `None` without the page. The handle stays open: its name goes with the last.
fn listeners() -> Option<u64> {
    const PAGE_READWRITE: u32 = 4;
    const FILE_MAP_WRITE: u32 = 2;
    const NONE: u64 = 1;
    static PAGE: AtomicU64 = AtomicU64::new(0);
    let mut at = PAGE.load(Ordering::Acquire);
    if at == 0 {
        let name = b"MinwineWinEvents\0".map(u16::from);
        let error = ptr::last_error();
        let h = k::CreateFileMappingW(u64::MAX, 0, PAGE_READWRITE, 0, 4096, name.as_ptr() as u64);
        let mapped = if h != 0 { k::MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0) } else { 0 };
        ptr::set_last_error(error);
        at = if mapped != 0 { mapped } else { NONE };
        // A second thread's page is the same one mapped again.
        if let Err(first) = PAGE.compare_exchange(0, at, Ordering::AcqRel, Ordering::Acquire) {
            if mapped != 0 {
                k::UnmapViewOfFile(mapped);
            }
            at = first;
        }
        if h != 0 && at != mapped {
            k::CloseHandle(h);
        }
    }
    (at != NONE).then_some(at)
}

/// The first window of another process that hears events; 0 for none. An
/// answer of none holds until another process begins to listen.
fn foreign() -> u64 {
    /// The count at which there was none, and 1; 0 when that is not known.
    static NONE_AT: AtomicU64 = AtomicU64::new(0);
    let now = listeners().map(|p| u64::from(ptr::read_u32_volatile(p)) + 1);
    if now == Some(NONE_AT.load(Ordering::Relaxed)) {
        return 0;
    }
    let h = next_foreign(0);
    NONE_AT.store(if h == 0 { now.unwrap_or(0) } else { 0 }, Ordering::Relaxed);
    h
}

// ------------------------------------------------------------ raising

/// Raise `event` about `object` of window `hwnd` (0 for none). The last error
/// stays.
pub(crate) fn raise(event: u32, hwnd: u64, object: i32) {
    raise_child(event, hwnd, object, 0);
}

/// [`raise`] about child `child` of the object.
pub(crate) fn raise_child(event: u32, hwnd: u64, object: i32, child: i32) {
    let Some((mine, other)) = heard() else { return };
    let error = ptr::last_error();
    tell(mine, other, event, hwnd, object, child);
    ptr::set_last_error(error);
}

/// Raise `event` about window `hwnd` itself, and tell the shell hook windows
/// `code` when it is a window a taskbar shows: top-level, without an owner,
/// and no tool window (inferred; Learn has "top-level, unowned").
pub(crate) fn window(event: u32, hwnd: u64, code: u32) {
    let Some((mine, other)) = heard() else { return };
    let error = ptr::last_error();
    if event != 0 {
        tell(mine, other, event, hwnd, objid::WINDOW, 0);
    }
    const WS_CHILD: u32 = 0x4000_0000;
    const WS_EX_TOOLWINDOW: u32 = 0x80;
    const GW_OWNER: u32 = 4;
    let h = nt_types::narrow(hwnd);
    if crate::style_of(hwnd, -16) & WS_CHILD == 0
        && crate::style_of(hwnd, -20) & WS_EX_TOOLWINDOW == 0
        && focus::GetWindow(h, GW_OWNER) == 0
    {
        tell(mine, other, ev::SHELL | code, hwnd, objid::WINDOW, 0);
    }
    ptr::set_last_error(error);
}

/// Who may hear an event: whether this process does, and the first window of
/// another one. `None` when nobody does.
fn heard() -> Option<(bool, u64)> {
    if BUSY.load(Ordering::Acquire) != 0 {
        let me = k::GetCurrentThreadId();
        if table(|t| t.busy.contains(&me)) == Some(true) {
            return None;
        }
    }
    let (mine, other) = (MINE.load(Ordering::Acquire) != 0, foreign());
    (mine || other != 0).then_some((mine, other))
}

/// The system time in milliseconds, its low 32 bits: the clock two processes
/// share, whose tick counts start with them (D53). The precise one: the other
/// is a clock tick behind, in each process another part of one.
fn shared_clock() -> u32 {
    let mut t = [0u32; 2];
    k::GetSystemTimePreciseAsFileTime(t.as_mut_ptr() as u64);
    ((u64::from(t[1]) << 32 | u64::from(t[0])) / 10_000) as u32
}

fn tell(mine: bool, other: u64, event: u32, hwnd: u64, object: i32, child: i32) {
    let (thread, process) = match call_e(op::QUERY, &[hwnd, q::THREAD]).0 as u32 {
        0 => (k::GetCurrentThreadId(), k::GetCurrentProcessId()),
        // The window's thread (Learn: "or the thread that owns the current
        // window").
        t => (t, call_e(op::QUERY, &[hwnd, q::PROCESS]).0 as u32),
    };
    let e = Event { event, hwnd: hwnd as u32, object, child, thread, process, time: k::GetTickCount() };
    if mine {
        if event & ev::SHELL != 0 { shells(&e, None) } else { hooks_of_mine(&e) }
    }
    let mut h = other;
    while h != 0 {
        let mut e = Event { time: shared_clock(), ..e };
        let mut cds = CopyDataStruct {
            cb_data: size_of::<Event>() as u32,
            lp_data: nt_types::narrow(ptr::addr_of(&mut e)),
            ..CopyDataStruct::default()
        };
        // A window that went: the event is lost, as those of a hook whose
        // thread went are. So is one its full queue has no room for.
        static SAID: AtomicBool = AtomicBool::new(false);
        let sent = crate::send(h, private::WIN_EVENT, 0, ptr::addr_of(&mut cds), sf::NOTIFY, 0, 0, 0, 0, false);
        if sent.is_none() && ptr::last_error() != ERROR_INVALID_WINDOW_HANDLE && !SAID.swap(true, Ordering::Relaxed) {
            guest_common::log::log(&[
                b"WinEvents: a hook of another process misses events: too many wait for its thread",
            ]);
        }
        h = next_foreign(h);
    }
}

/// Call this process's in-context hooks of `e` and send it to the others.
fn hooks_of_mine(e: &Event) {
    let mut last = 0;
    // One at a time, by handle: a hook's procedure may set and remove hooks.
    // One it sets does not get this event.
    let end = table(|t| t.next).unwrap_or(0);
    while let Some(h) = table(|t| {
        t.hooks
            .iter()
            .filter(|h| h.handle > last && h.handle < end && h.filter.wants(e))
            .min_by_key(|h| h.handle)
            .copied()
    })
    .flatten()
    {
        last = h.handle;
        if h.filter.flags & flag::IN_CONTEXT != 0 {
            invoke(&h, e);
            continue;
        }
        let Some(block) = HeapBlock::new(size_of::<Event>() as u64) else { return };
        GuestPtr::<Event>::new(block.addr()).write(*e);
        let raw = block.into_raw();
        let sent = crate::send(h.sink, private::WIN_EVENT, u64::from(h.handle), raw, sf::NOTIFY, 0, 0, 0, 0, false);
        if sent.is_none() {
            drop(HeapBlock::from_raw(raw));
            if ptr::last_error() == ERROR_INVALID_WINDOW_HANDLE {
                forget(h.sink);
            }
        }
    }
}

fn invoke(h: &Hook, e: &Event) {
    Procedure::new(h.procedure).call((
        nt_types::narrow(u64::from(h.handle)),
        e.event,
        nt_types::narrow(e.hwnd as i32 as i64 as u64),
        e.object,
        e.child,
        e.thread,
        e.time,
    ));
}

/// Post shell event `e` to this process's shell hook windows, or to those
/// that hear other processes by window `only`.
fn shells(e: &Event, only: Option<u64>) {
    let name = b"SHELLHOOK\0".map(u16::from);
    let message = crate::clipboard::RegisterWindowMessageW(nt_types::narrow(name.as_ptr() as u64));
    let about = e.hwnd as i32 as i64 as u64;
    let mut i = 0;
    while let Some((hwnd, sink)) = table(|t| t.shells.get(i).map(|s| (s.hwnd, s.sink))).flatten() {
        i += 1;
        if only.is_none_or(|s| s == sink) {
            call_e(op::POST, &[hwnd, u64::from(message), u64::from(e.event & !ev::SHELL), about]);
        }
    }
}

/// A `private::WIN_EVENT` for window `sink` of this thread.
pub(crate) fn arrived(sink: u64, handle: u64, lp: u64) -> u64 {
    if handle != 0 {
        let Some(block) = HeapBlock::from_raw(lp) else { return 0 };
        let e = GuestPtr::<Event>::new(block.addr()).read();
        drop(block);
        // Not a hook that was removed meanwhile.
        if let Some(h) = table(|t| t.hooks.iter().find(|h| u64::from(h.handle) == handle).copied()).flatten() {
            invoke(&h, &e);
        }
        return 0;
    }
    let c = GuestPtr::<CopyDataStruct>::new(lp);
    if c.is_null() || field!(c, CopyDataStruct.cb_data).read() != size_of::<Event>() as u32 {
        return 0;
    }
    let mut e = GuestPtr::<Event>::new(nt_types::wide(field!(c, CopyDataStruct.lp_data).read())).read();
    // Its time on this process's clock.
    let raised = e.time;
    e.time = k::GetTickCount().wrapping_sub(shared_clock().wrapping_sub(raised));
    if e.event & ev::SHELL != 0 {
        shells(&e, Some(sink));
        return 0;
    }
    let mut last = 0;
    // A hook set after the event was raised does not get it. More than a
    // minute is the system time set back, not an event that waited.
    let mine = |h: &Hook| h.sink == sink && h.filter.wants(&e) && !(1..60_000).contains(&h.since.wrapping_sub(raised));
    while let Some(h) =
        table(|t| t.hooks.iter().filter(|h| h.handle > last && mine(h)).min_by_key(|h| h.handle).copied()).flatten()
    {
        last = h.handle;
        invoke(&h, &e);
    }
    0
}

/// The window of message `m` the focus code just sent has changed: the
/// events its new state stands for.
pub(crate) fn focus_sent(hwnd: u64, m: u32, wp: u64) {
    const WM_ACTIVATE: u32 = 0x6;
    const WM_SETFOCUS: u32 = 0x7;
    const WM_CAPTURECHANGED: u32 = 0x215;
    /// The window last told as the foreground window.
    static FOREGROUND: AtomicU64 = AtomicU64::new(0);
    match m {
        WM_SETFOCUS => raise(ev::FOCUS, hwnd, objid::CLIENT),
        WM_ACTIVATE if wp & 0xFFFF == 0 => {
            let _ = FOREGROUND.compare_exchange(hwnd, 0, Ordering::AcqRel, Ordering::Relaxed);
        }
        WM_ACTIVATE => {
            if focus::GetForegroundWindow() == hwnd && FOREGROUND.swap(hwnd, Ordering::AcqRel) != hwnd {
                window(ev::FOREGROUND, hwnd, shell::WINDOW_ACTIVATED);
            }
        }
        WM_CAPTURECHANGED => raise(ev::CAPTURE_END, hwnd, objid::WINDOW),
        _ => {}
    }
}

/// Window `hwnd` has changed by `flags`: before its messages, and before those
/// of an activation, tell of it (native run r2, D1419).
pub(crate) fn moved(hwnd: u64, flags: u32) {
    if heard().is_none() {
        return;
    }
    const WS_CHILD: u32 = 0x4000_0000;
    let top = crate::style_of(hwnd, -16) & WS_CHILD == 0;
    for (event, parent) in we::moved(flags, top) {
        if parent {
            // The parent's children have another order; for a top-level window
            // that is the desktop window.
            let p = focus::GetAncestor(nt_types::narrow(hwnd), 1);
            raise(event, p, objid::CLIENT);
        } else {
            raise(event, hwnd, objid::WINDOW);
        }
    }
}

// ------------------------------------------------------------ WinEvent functions

/// `HWINEVENTHOOK SetWinEventHook(DWORD min, DWORD max, HMODULE, WINEVENTPROC,
/// DWORD process, DWORD thread, DWORD flags)`. An in-context hook gets the
/// events of its own process as they happen, those of other processes out of
/// context. The errors are inferred: Learn names none.
#[unsafe(no_mangle)]
pub extern "system" fn SetWinEventHook(
    min: u32,
    max: u32,
    module: Ptr,
    procedure: Ptr,
    process: u32,
    thread: u32,
    flags: u32,
) -> u64 {
    let (module, procedure) = (nt_types::wide(module), nt_types::wide(procedure));
    let refused = if procedure == 0 {
        ERROR_INVALID_FILTER_PROC
    } else if min > max {
        ERROR_INVALID_HOOK_FILTER
    } else if flags & flag::IN_CONTEXT != 0 && module == 0 {
        ERROR_HOOK_NEEDS_HMOD
    } else if flags & !(flag::SKIP_OWN_THREAD | flag::SKIP_OWN_PROCESS | flag::IN_CONTEXT) != 0 {
        ERROR_INVALID_PARAMETER
    } else {
        0
    };
    if refused != 0 {
        ptr::set_last_error(refused);
        return 0;
    }
    let mut name = [0u16; 260];
    if module != 0 && k::GetModuleFileNameW(module, ptr::addr_of(&mut name), 260) == 0 {
        return 0;
    }
    let sink = sink();
    if sink == 0 {
        return 0;
    }
    let filter = Filter {
        min,
        max: max.min(ev::MAX),
        process,
        thread,
        flags,
        own_process: k::GetCurrentProcessId(),
        own_thread: k::GetCurrentThreadId(),
    };
    let handle = table(|t| {
        let handle = t.next;
        t.next += 2;
        push(&mut t.hooks, Hook { handle, filter, procedure, sink, since: shared_clock() }).then_some(handle)
    });
    match handle.flatten() {
        Some(h) => u64::from(h),
        None => {
            release_sink();
            ptr::set_last_error(ERROR_NOT_ENOUGH_MEMORY);
            0
        }
    }
}

/// `BOOL UnhookWinEvent(HWINEVENTHOOK)`: only on the thread that set the hook
/// (Learn); ERROR_INVALID_HANDLE otherwise (inferred). Events on their way to
/// it are dropped.
#[unsafe(no_mangle)]
pub extern "system" fn UnhookWinEvent(hook: SPtr) -> u32 {
    let hook = nt_types::wide_s(hook);
    let me = k::GetCurrentThreadId();
    let gone = table(|t| {
        let i = t.hooks.iter().position(|h| u64::from(h.handle) == hook && h.filter.own_thread == me)?;
        t.hooks.remove(i);
        Some(())
    });
    if gone.flatten().is_none() {
        ptr::set_last_error(ERROR_INVALID_HANDLE);
        return 0;
    }
    release_sink();
    1
}

/// `BOOL IsWinEventHookInstalled(DWORD event)`: never a false FALSE (Learn);
/// a hook of another process answers for every event.
#[unsafe(no_mangle)]
pub extern "system" fn IsWinEventHookInstalled(event: u32) -> u32 {
    let mine = table(|t| t.hooks.iter().any(|h| h.filter.covers(event))) == Some(true);
    u32::from(mine || foreign() != 0)
}

/// `void NotifyWinEvent(DWORD event, HWND, LONG object, LONG child)`. A handle
/// that is no window raises nothing, and NULL is none (native run r2, D1419).
/// So does a number above EVENT_MAX (inferred, as the errors are).
#[unsafe(no_mangle)]
pub extern "system" fn NotifyWinEvent(event: u32, hwnd: SPtr, object: i32, child: i32) {
    if event == 0 || event > ev::MAX {
        ptr::set_last_error(ERROR_INVALID_PARAMETER);
        return;
    }
    let h = nt_types::wide_s(hwnd);
    if state::IsWindow(hwnd) == 0 {
        ptr::set_last_error(ERROR_INVALID_WINDOW_HANDLE);
        return;
    }
    raise_child(event, h, object, child);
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
pub extern "system" fn RegisterShellHookWindow(hwnd: SPtr) -> u32 {
    if state::IsWindow(hwnd) == 0 {
        ptr::set_last_error(ERROR_INVALID_WINDOW_HANDLE);
        return 0;
    }
    let h = nt_types::wide_s(hwnd);
    if call_e(op::QUERY, &[h, q::PROCESS]).0 as u32 != k::GetCurrentProcessId() {
        ptr::set_last_error(ERROR_ACCESS_DENIED);
        return 0;
    }
    if table(|t| t.shells.iter().any(|s| s.hwnd == h)) == Some(true) {
        return 0;
    }
    let sink = sink();
    if sink == 0 {
        return 0;
    }
    if table(|t| push(&mut t.shells, Shell { hwnd: h, sink })) != Some(true) {
        release_sink();
        ptr::set_last_error(ERROR_NOT_ENOUGH_MEMORY);
        return 0;
    }
    1
}

/// `BOOL DeregisterShellHookWindow(HWND)`: TRUE for a window that is not
/// registered too (native run r2, D1419).
#[unsafe(no_mangle)]
pub extern "system" fn DeregisterShellHookWindow(hwnd: SPtr) -> u32 {
    let h = nt_types::wide_s(hwnd);
    let gone = table(|t| t.shells.iter().position(|s| s.hwnd == h).map(|i| t.shells.swap_remove(i)));
    if gone.flatten().is_some() {
        release_sink();
        return 1;
    }
    if state::IsWindow(hwnd) == 0 {
        ptr::set_last_error(ERROR_INVALID_WINDOW_HANDLE);
        return 0;
    }
    1
}

/// Window `hwnd` is being destroyed: it is no shell hook window any more.
pub(crate) fn destroyed(hwnd: u64) {
    if MINE.load(Ordering::Acquire) != 0 {
        table(|t| t.shells.retain(|s| s.hwnd != hwnd));
    }
}

// ------------------------------------------------------------ the older hook functions

/// SetWindowsHookEx set `hook` on `thread` (0 for every thread).
pub(crate) fn hook_set(id: i32, procedure: u64, thread: u32, hook: u64) {
    table(|t| push(&mut t.older, (id, procedure, thread, hook)));
}

/// `hook` is gone.
pub(crate) fn hook_gone(hook: u64) {
    table(|t| t.older.retain(|h| h.3 != hook));
}

/// What SetWindowsHook returns for a hook `set` sets on the calling thread:
/// NULL for the thread's first of its type, though it is set, and its handle
/// for the others (native run r2, D1419). NULL is a failure's answer too.
fn older(id: i32, set: impl FnOnce(u32) -> u64) -> u64 {
    let me = k::GetCurrentThreadId();
    let first = table(|t| !t.older.iter().any(|h| (h.0, h.2) == (id, me))) != Some(false);
    let h = set(me);
    if first { 0 } else { h }
}

/// `HHOOK SetWindowsHookW(int type, HOOKPROC)`. Learn has no page for it; the
/// SDK declares it, and says to use SetWindowsHookEx: that function's hook on
/// the calling thread (native run r2).
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowsHookW(id: i32, procedure: Ptr) -> u64 {
    older(id, |me| hooks::SetWindowsHookExW(id, procedure, 0, me))
}

/// `HHOOK SetWindowsHookA(int type, HOOKPROC)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowsHookA(id: i32, procedure: Ptr) -> u64 {
    older(id, |me| hooks::SetWindowsHookExA(id, procedure, 0, me))
}

/// `BOOL UnhookWindowsHook(int type, HOOKPROC)`: the calling thread's newest
/// hook with that type and procedure (native run r2). When there is none it is
/// not ERROR_INVALID_HOOK_HANDLE; that it is ERROR_HOOK_NOT_INSTALLED is
/// inferred.
#[unsafe(no_mangle)]
pub extern "system" fn UnhookWindowsHook(id: i32, procedure: Ptr) -> u32 {
    const ERROR_HOOK_NOT_INSTALLED: u32 = 1431;
    let (procedure, me) = (nt_types::wide(procedure), k::GetCurrentThreadId());
    let newest = |t: &mut Table| {
        let i = t.older.iter().rposition(|h| (h.0, h.1, h.2) == (id, procedure, me))?;
        Some(t.older.remove(i).3)
    };
    while let Some(h) = table(newest).flatten() {
        // One of an ended thread with this one's id is gone already.
        if hooks::UnhookWindowsHookEx(nt_types::narrow(h)) != 0 {
            return 1;
        }
    }
    ptr::set_last_error(ERROR_HOOK_NOT_INSTALLED);
    0
}

/// `BOOL CallMsgFilterW(LPMSG, int code)`: WH_SYSMSGFILTER, then WH_MSGFILTER.
#[unsafe(no_mangle)]
pub extern "system" fn CallMsgFilterW(msg: Ptr, code: i32) -> u32 {
    u32::from(hooks::msg_filter(nt_types::wide(msg), code))
}

/// `BOOL CallMsgFilterA(LPMSG, int code)`: the MSG's text is ANSI.
#[unsafe(no_mangle)]
pub extern "system" fn CallMsgFilterA(msg: Ptr, code: i32) -> u32 {
    u32::from(hooks::msg_filter_text(nt_types::wide(msg), code, true))
}
