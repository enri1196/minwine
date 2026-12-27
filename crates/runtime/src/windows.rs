//! Typed adapter between validated user32 calls, nt-layer state and SDL owner.
//!
//! Since M9 Task 23 no window procedure is called from here: user32 calls
//! them in guest code (DispatchMessage, sends to its own windows, sent work
//! and callback results this adapter hands it, creation and destruction
//! notifications), so an exception travels guest frames only and A/W
//! conversion stays in user32. This adapter keeps the state: windows and
//! classes, queues with sent envelopes, timers and paint (nt-layer), and
//! the waits, which are engine waits on the thread's queue source (D243)
//! plus, for MsgWaitForMultipleObjectsEx, the caller's objects.
use crate::{
    Runtime,
    dispatch::{blocked, completion, lock, status},
    inject::Event,
    vm::Host,
};
use gateway::Completion;
use guest_mem::{GuestMemoryExt, GuestPtr, Plain};
use keyboard::translate::{WM_CHAR, WM_KEYDOWN, WM_SYSCHAR, WM_SYSKEYDOWN};
use nt_layer::{
    CallCtx,
    messages::{Envelope, Filter, Message, Next, SendKind, Wake, qs},
    sync::{Engine, Timeout, WaitSpec},
    windows::{self as model, Desktop, Phase},
};
use nt_types::{
    Handle, NtStatus,
    abi::{CopyDataStruct, CreateStructW, Wow64Struct},
    window::{self as op, MessageRecord, WindowResult, private, record as rec, send as sf},
};
use platform::{
    service::Command,
    video::{Command as Video, WindowEvent},
};
use std::sync::Arc;
use std::time::Duration;
use sys::gate::GateResult;

#[derive(Debug)]
enum Error {
    Win(u32),
    Terminal(GateResult),
}
impl From<u32> for Error {
    fn from(e: u32) -> Self {
        Self::Win(e)
    }
}
type Result<T> = std::result::Result<T, Error>;

/// A WM_COPYDATA copy from another process (D540, D548): its
/// COPYDATASTRUCT and room for the largest data.
const COPY_SIZE: u64 = (CopyDataStruct::SIZE + nt_layer::family::DATA_SLOT_SIZE) as u64;
/// Freed copies the inbox thread keeps for reuse (D548).
const SPARE_COPIES: usize = 4;
const WM_CLOSE: u32 = 0x10;
const WM_NCCREATE: u32 = 0x81;
const WM_PAINT: u32 = 0x0F;
const WM_ERASEBKGND: u32 = 0x14;
const WM_TIMER: u32 = 0x113;
const HWND_BROADCAST: u64 = 0xFFFF;
/// comctl32's tooltip class: its windows are compositor tooltips (D440).
const TOOLTIP_CLASS: &str = "tooltips_class32";
/// `ERROR_MESSAGE_SYNC_ONLY`.
const SYNC_ONLY: u32 = 1159;

/// A message wait's long poll, in the host's measured wake-ups (D601): a
/// cross-process answer comes through three other hand-overs, each a
/// wake-up and some work while they sleep, and the poll must cover them for
/// both ends to stay awake (D600).
const POLL_WAKES: u32 = 8;
/// The wake-up cost assumed until a wait has measured one (D601).
const ASSUMED_WAKE: Duration = Duration::from_micros(2);
/// The longest poll, whatever the host's wake-ups cost (D601): what one
/// wait may burn on a host with slow wake-ups, such as a virtual machine.
const POLL_MAX: Duration = Duration::from_micros(50);

/// How long a message wait or the inbox thread polls before it sleeps,
/// after a wait of `last` (D600, D601): the long poll ([`POLL_WAKES`]
/// wake-ups, within the engine's default poll and [`POLL_MAX`]) when the
/// last wait ended within it, so a longer poll could have caught its
/// partner; else the engine's default ([`nt_layer::sync::SPIN`]), so a
/// partner slower than the long poll costs no CPU (D424).
fn message_poll(last: Option<Duration>) -> Duration {
    let wake = nt_layer::sync::wake_cost().unwrap_or(ASSUMED_WAKE);
    let long = (wake * POLL_WAKES).clamp(nt_layer::sync::SPIN, POLL_MAX);
    match last {
        Some(d) if d <= long => long,
        _ => nt_layer::sync::SPIN,
    }
}

thread_local! {
    /// How long this thread's last message wait lasted (D600, D601).
    static LAST_QUEUE_WAIT: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
    /// The runtime ([`Runtime::id`]) and thread whose queue this thread
    /// knows exists: a queue ends only with its thread, in
    /// [`Runtime::shutdown_windows`], which forgets it (D600).
    static QUEUE_KNOWN: std::cell::Cell<(u64, u32)> = const { std::cell::Cell::new((0, 0)) };
}

const INVALID_THREAD: u32 = 1444;
const INVALID_FLAGS: u32 = 1004;
const TIMEOUT: u32 = 1460;
/// The `SMTO_*` flags SendMessageTimeout takes; others make it return 0
/// without an error (run r1, send-timeout-bad-flags).
const SMTO_VALID: u64 = 0x2B;
const SMTO_BLOCK: u64 = 1;
const SMTO_NOTIMEOUTIFNOTHUNG: u64 = 8;

/// Messages below WM_USER whose parameters are pointers: they cannot be
/// posted or sent without waiting (`ERROR_MESSAGE_SYNC_ONLY`; run r1:
/// WM_SETTEXT and WM_GETTEXT measured, the rest Microsoft's documented
/// pointer-carrying messages, D329).
pub(crate) fn sync_only(m: u32) -> bool {
    has_system_pointer(m) || controls::pointers::has_pointer(m)
}

/// [`sync_only`]'s messages that are no control's.
fn has_system_pointer(m: u32) -> bool {
    matches!(
        m,
        0x0001 // WM_CREATE
            | 0x000C // WM_SETTEXT
            | 0x000D // WM_GETTEXT
            | 0x0024 // WM_GETMINMAXINFO
            | 0x002B // WM_DRAWITEM
            | 0x002C // WM_MEASUREITEM
            | 0x002D // WM_DELETEITEM
            | 0x0039 // WM_COMPAREITEM
            | 0x0046 // WM_WINDOWPOSCHANGING
            | 0x0047 // WM_WINDOWPOSCHANGED
            | 0x004A // WM_COPYDATA
            | 0x004E // WM_NOTIFY
            | 0x0053 // WM_HELP
            | 0x007C // WM_STYLECHANGING
            | 0x007D // WM_STYLECHANGED
            | 0x0081 // WM_NCCREATE
            | 0x0083 // WM_NCCALCSIZE
    )
}

/// What a window's procedure is, for user32 to call.
fn proc_flags(unicode: bool) -> u64 {
    if unicode { rec::FLAG_UNICODE } else { 0 }
}

type FrameMap = std::sync::Mutex<std::collections::HashMap<u64, platform::video::SharedFrame>>;

const WM_INPUTLANGCHANGEREQUEST: u32 = 0x50;
/// `WM_HOTKEY`.
const WM_HOTKEY: u32 = 0x312;
const INPUTLANGCHANGE_SYSCHARSET: u64 = 1;

/// Post the platform's window events to the windows' queues: a close
/// request is WM_CLOSE; sizes, outputs, states and the display list are
/// geometry work for the windows' threads (M9 Task 25, D341), which
/// resizes the frame when user32 commits it. Errors are returned for the
/// caller to log.
fn post_events(ui: &mut Desktop, _frames: &FrameMap, events: Vec<WindowEvent>, now: u64) -> Vec<String> {
    let mut errors = deliver_events(ui, events.into_iter().map(Event::Window).collect(), now, true);
    errors.extend(release_held(ui, now));
    errors
}

/// Deliver the held input whose low-level hook calls went through, in
/// order, until a call is in flight (D442).
pub(crate) fn release_held(ui: &mut Desktop, now: u64) -> Vec<String> {
    let mut errors = Vec::new();
    loop {
        let (ready, lines) = crate::hooks::advance_held(ui, now);
        errors.extend(lines);
        if ready.is_empty() {
            return errors;
        }
        errors.extend(deliver_events(ui, ready, now, false));
    }
}

/// Is `e` the user's keyboard or pointer input?
fn physical_input(e: &Event) -> bool {
    let Event::Window(e) = e else { return false };
    matches!(
        e,
        WindowEvent::Key { reset: false, .. }
            | WindowEvent::PointerMotion { .. }
            | WindowEvent::PointerButton { .. }
            | WindowEvent::PointerWheel { .. }
            | WindowEvent::Text { .. }
            | WindowEvent::Editing { .. }
    )
}

/// [`post_events`]'s body; with `hold`, an input event low-level hooks
/// must see first, and every event behind one, is held (D442).
pub(crate) fn deliver_events(ui: &mut Desktop, events: Vec<Event>, now: u64, hold: bool) -> Vec<String> {
    let mut errors = Vec::new();
    // A focus that moves between two of the process's toplevels is a loss
    // then a gain: only a loss nothing regains leaves the process (D367).
    let mut lost = false;
    let mut composed = false;
    // The previous event was a focus loss (for the seat's last keyboard
    // going with it, D809).
    let mut lost_just_now = false;
    for e in events {
        let was_loss = std::mem::replace(&mut lost_just_now, matches!(e, Event::Window(WindowEvent::Focus(_, false))));
        // The compositor's answer to an injected move is no input (D1208).
        if let Event::Window(w) = &e
            && hold
            && crate::mouse::injected_echo(ui, w, now)
        {
            continue;
        }
        // BlockInput (D1317): the user's keys and pointer reach no window, no
        // hook and no key state of the process; SendInput's do. The host's
        // input goes on: only what this process would do with it is left out.
        if hold && ui.input.blocked.is_some() && physical_input(&e) {
            continue;
        }
        // GetLastInputInfo's time: a key or pointer event (D798), whatever
        // a hook then does with it. A gamepad's input is not counted
        // (inferred).
        if matches!(
            e,
            Event::Injected(_)
                | Event::Window(
                    WindowEvent::Key { reset: false, .. }
                        | WindowEvent::PointerMotion { .. }
                        | WindowEvent::PointerButton { .. }
                        | WindowEvent::PointerWheel { .. }
                )
        ) {
            ui.input.last_input = Some(now);
        }
        // Low-level hooks see input before the queues (D442).
        if hold && let Some(low) = crate::hooks::hold_for(ui, &e, now) {
            ui.hooks.hold(Box::new(e), low);
            continue;
        }
        let e = match e {
            Event::Window(e) => e,
            Event::Injected(i) => {
                crate::inject::deliver(ui, &i, now, &mut errors);
                continue;
            }
        };
        // The pointer (M9 Task 28, D429).
        if crate::mouse::pointer_event(ui, &e, now, &mut errors) {
            continue;
        }
        match e {
            WindowEvent::Focus(hwnd, true) => {
                lost = false;
                ui.input.keyboard = true;
                let Desktop { keys, input, .. } = &mut *ui;
                keys.focus_gained(input);
                // Another toplevel chosen ends a menu tracked for a window
                // outside it (D370: Windows' deactivation ends it).
                let windows = &ui.windows;
                let others: Vec<u32> = ui
                    .menus
                    .tracks()
                    .into_iter()
                    .filter(|(_, t)| windows.root(t.owner).is_ok_and(|r| r != hwnd))
                    .map(|(tid, _)| tid)
                    .collect();
                for tid in others {
                    ui.menus.end_menu(tid);
                }
                errors.extend(native_focus(ui, hwnd, now));
            }
            WindowEvent::Focus(_, false) => {
                lost = true;
                ui.input.keyboard = false;
                let Desktop { keys, input, .. } = &mut *ui;
                keys.focus_lost(input);
                // No key is down for DirectInput either (D463).
                ui.dinput.keyboard_reset();
            }
            // SDL's own key-ups when the focus leaves are not Windows' (D406).
            WindowEvent::Key { reset: true, .. } => {}
            WindowEvent::Key { raw, mods, down, repeat, .. } => {
                let keyed = {
                    let Desktop { keys, input, windows, .. } = &mut *ui;
                    input.report_locks(mods & sys::sdl::LOCKS, false);
                    keys.key(input, windows, nt_layer::keys::Press { raw, mods, down, repeat }, now)
                };
                match keyed {
                    Ok(messages) => {
                        // Raw input first (D431); RIDEV_NOLEGACY leaves the
                        // key messages out, the key state still follows.
                        let legacy = !crate::rawinput::key(ui, raw, down, &messages, now, &mut errors);
                        queue_keys(ui, messages, legacy, repeat, now, &mut errors);
                    }
                    Err(nt_layer::keys::Unmapped(code)) => {
                        if ui.input.note_restriction("key-unmapped") {
                            errors.push(format!(
                                "restriction key-unmapped windows-local: evdev key {code} has no set-1 scan code; \
                                 not delivered"
                            ));
                        }
                    }
                }
            }
            WindowEvent::Keymap(entries) => {
                let entries: Vec<_> =
                    entries.into_iter().map(|(hid, keys)| keyboard::keymap::Entry { hid, keys }).collect();
                let m = keyboard::keymap::matching(&entries);
                if m.unknown() && ui.input.note_restriction("layout-unknown") {
                    errors.push(
                        "restriction layout-unknown absent: the compositor's keyboard layout matches no Windows \
                         table; reported as US (00000409)"
                            .to_string(),
                    );
                }
                // A later group change asks the foreground state's focus
                // window to take the layout (D407: DefWindowProc activates it).
                if let Some(hkl) = ui.keys.keymap_matched(m) {
                    let to = match ui.input.foreground_focus() {
                        0 => ui.input.foreground_window(),
                        f => f,
                    };
                    if let Ok(w) = ui.windows.get(to) {
                        let tid = w.owner.tid;
                        let m = Message {
                            hwnd: to,
                            message: WM_INPUTLANGCHANGEREQUEST,
                            wparam: INPUTLANGCHANGE_SYSCHARSET,
                            lparam: hkl,
                            time: now as u32,
                            ..Message::default()
                        };
                        let _ = ui.queues.post(tid, m, now);
                    }
                }
            }
            WindowEvent::Keyboard(false) => {
                // The compositor takes the keyboard focus away with the
                // seat's last keyboard (wl_keyboard.leave): Windows keeps
                // the foreground window and the focus when a keyboard goes
                // (D809, inferred: no native run removes a keyboard), so a
                // loss that came only with the keyboard is not the
                // process's. Its keys are still released below.
                if was_loss {
                    lost = false;
                }
                let Desktop { keys, input, .. } = &mut *ui;
                keys.focus_lost(input);
                ui.dinput.keyboard_reset();
                crate::rawinput::device_change(ui, nt_layer::rawinput::Kind::Keyboard, false, now);
            }
            WindowEvent::Keyboard(true) => {
                crate::rawinput::device_change(ui, nt_layer::rawinput::Kind::Keyboard, true, now)
            }
            // The locks at a focus gain: every thread's toggles (D419).
            WindowEvent::Locks(locks) => ui.input.report_locks(locks, true),
            // A key's text is TranslateMessage's (D407), kept for an unknown
            // layout (D419); the input method's preedit and commit become
            // composition messages for the foreground state's focus window
            // (D410, D418), and a commit for a window without a context its
            // characters (D419).
            WindowEvent::Text { from_key: true, text, .. } => ui.keys.key_text(&text),
            WindowEvent::Text { text, .. } => {
                if let Some((f, tid)) = ime_target(ui) {
                    if ui.imm.context_if_any(f, tid).is_none() {
                        for u in text.encode_utf16() {
                            let m = Message {
                                hwnd: f,
                                message: WM_CHAR,
                                wparam: u64::from(u),
                                lparam: 1,
                                time: now as u32,
                                ..Message::default()
                            };
                            if let Err(e) = ui.queues.post(tid, m, now) {
                                errors.push(format!("input method text for thread {tid}: error {e}"));
                            }
                        }
                        continue;
                    }
                    ui.imm.commit(f, tid, &text);
                    composed = true;
                }
            }
            WindowEvent::Editing { text, start, length, .. } => {
                if let Some((f, tid)) = ime_target(ui) {
                    ui.imm.editing(f, tid, &text, start, length);
                    composed = true;
                }
            }
            // Another client's selection (D368); this process's own echo
            // changes nothing.
            WindowEvent::Clipboard { own: false, mimes } => {
                errors.extend(crate::clipboard::foreign_selection(ui, &mimes, now));
            }
            WindowEvent::Clipboard { own: true, .. } => {}
            WindowEvent::Close(hwnd) => {
                let Ok(w) = ui.windows.get(hwnd) else { continue };
                // The compositor dismissed the popup of a tooltip or a combo
                // box's list, as some do when another program gets the focus.
                // Windows closes neither window then, and WM_CLOSE's default
                // would destroy it for good: only its picture is gone, until
                // it is shown again and gets a new popup. A menu ends (D370).
                if w.geo.popup_of != 0 {
                    continue;
                }
                let tid = w.owner.tid;
                let m = Message { hwnd, message: WM_CLOSE, time: now as u32, ..Message::default() };
                let _ = ui.queues.post(tid, m, now);
            }
            WindowEvent::Error(h, e) => errors.push(format!("SDL present {h:#x}: {e}")),
            WindowEvent::Exposed(_) => {}
            other => crate::geometry::geometry_event(ui, &other, now),
        }
    }
    if composed {
        ui.imm.batch_end();
        for (_, hwnd) in ui.imm.waiting() {
            crate::geometry::queue_private(ui, hwnd, private::IME, 0, 0, now);
        }
    }
    if lost {
        // The process lost the native focus: its menus end (D370), and its
        // cursor clip, as Windows ends it when the foreground leaves (D432,
        // r1 `clip-after-minimize reset`).
        ui.menus.end_all();
        ui.mouse.clip = None;
        let fg = ui.input.foreground_window();
        let Desktop { windows, input, .. } = &mut *ui;
        let plan = input.native_lost(windows);
        input.native_window = 0;
        if plan != 0 && fg != 0 {
            crate::geometry::queue_private(ui, fg, private::PLAN, plan, 0, now);
        }
    }
    // Foreground DirectInput devices follow the foreground (D463).
    crate::dinput::sync(ui);
    errors
}

/// Queue the messages a key event made, each for its thread; without
/// `legacy` (RIDEV_NOLEGACY, an exclusive DirectInput keyboard) only the key
/// state follows.
pub(crate) fn queue_keys(
    ui: &mut Desktop,
    messages: Vec<(u32, Message)>,
    legacy: bool,
    repeat: bool,
    now: u64,
    errors: &mut Vec<String>,
) {
    let Desktop { input, queues, mouse, display, hotkeys, windows, .. } = &mut *ui;
    for (tid, mut m) in messages {
        // A hot key of the process (D803): only from the
        // key events of its own focused window. Its
        // key-down is not delivered as a key message
        // (inferred); WM_HOTKEY goes to the window's
        // thread, or to the registering thread.
        if matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN)
            && let Some(h) = hotkeys.fired(m.wparam as u8, repeat, |vk| input.async_keys.down(vk))
        {
            input.key_removed(tid, &m);
            let to = if h.hwnd == 0 { Some(h.tid) } else { windows.get(h.hwnd).ok().map(|w| w.owner.tid) };
            let hot = Message {
                hwnd: h.hwnd,
                message: WM_HOTKEY,
                wparam: h.id as u32 as u64,
                lparam: u64::from(h.vk) << 16 | u64::from(h.modifiers & !nt_layer::hotkeys::MOD_NOREPEAT),
                time: now as u32,
                ..Message::default()
            };
            if let Some(to) = to
                && let Err(e) = queues.post(to, hot, now)
            {
                errors.push(format!("WM_HOTKEY for thread {to}: error {e}"));
            }
            continue;
        }
        if !legacy {
            input.key_removed(tid, &m);
            continue;
        }
        // The cursor's point (D429).
        (m.x, m.y) =
            display.topology.point(display::topology::View::Physical, display.thread_view(tid), mouse.x, mouse.y);
        if let Err(e) = queues.input(tid, m, now) {
            errors.push(format!("key input for thread {tid}: error {e}"));
        }
    }
}

/// The window an input method's text goes to (D418): the foreground
/// state's focus window and its thread.
fn ime_target(ui: &Desktop) -> Option<(u64, u32)> {
    let f = ui.input.foreground_focus();
    let w = ui.windows.get(f).ok()?;
    Some((f, w.owner.tid))
}

/// The compositor focused toplevel `hwnd` (D367): the process holds the
/// native focus; the window becomes the foreground window on its thread,
/// unless it is already (an acknowledgement of a raise).
fn native_focus(ui: &mut Desktop, hwnd: u64, now: u64) -> Option<String> {
    ui.input.native = true;
    ui.input.native_window = hwnd;
    let stale = ui.input.stale_focus(hwnd, now);
    if ui.input.foreground_window() == hwnd {
        return None;
    }
    // The compositor answering an older request (D367: logical changes
    // ask, never assume): the logical state stays.
    if stale {
        return None;
    }
    // A compositor may focus a toplevel minwine showed without activation
    // (seen on the nested compositor): its policy, not the user's choice.
    // Unless the window is already its thread's active window (a dialog
    // activated hidden by its WM_INITDIALOG focus, shown after the process
    // lost the focus): the activation stays as it is, and its thread gets
    // the foreground back (run r3 box-foreground-*: box).
    let tid = ui.windows.get(hwnd).map_or(0, |w| w.owner.tid);
    // A press on it waits for completion: the click activates it, with
    // WA_CLICKACTIVE after WM_MOUSEACTIVATE (M9 Task 28, D430; r3
    // `t-click-activates-b`).
    if ui.queues.queue(tid).and_then(|q| q.first_pointer()).is_some_and(|m| {
        m.pointer.is_some_and(|p| p.root == hwnd && matches!(p.kind, nt_layer::mouse::Kind::Button(_, true)))
    }) {
        return None;
    }
    let quiet = ui.input.quiet_focus(hwnd, now);
    if quiet && ui.input.state(tid).active != hwnd {
        return ui.input.note_restriction("focus-on-show").then(|| {
            "restriction focus-on-show policy: the compositor focused a window shown without activation; \
             the logical activation stays"
                .to_string()
        });
    }
    crate::geometry::queue_private(ui, hwnd, private::FOREGROUND, 0, 0, now);
    None
}

impl<H: Host> Runtime<H> {
    /// The calling thread ends: its windows go without notifications (run
    /// r1, cross-thread-ended-order: no WM_DESTROY reaches the procedure),
    /// its queue ends and sends to it are answered 0.
    pub(crate) fn shutdown_windows(&self) -> std::result::Result<(), GateResult> {
        let ctx = self.window_ctx();
        crate::clipboard::abandon_render_wait(ctx.tid);
        let owned = lock(&self.windows).windows.owned_windows(ctx);
        for hwnd in owned {
            self.rollback_window(hwnd);
        }
        let now = self.now_ms();
        let mut ui = lock(&self.windows);
        ui.queues.end_thread(ctx.tid, now);
        QUEUE_KNOWN.with(|k| k.set((0, 0)));
        // Its hooks and the hooks that watch it go with it (D442).
        ui.hooks.end_thread(ctx.tid);
        ui.hotkeys.end_thread(ctx.tid);
        ui.input.end_thread(ctx.tid);
        // Raw input registrations for its windows go (D431, r1
        // `reg-list-other-thread-gone`).
        ui.raw.end_thread(ctx.tid);
        ui.keys.end_thread(ctx.tid);
        ui.imm.end_thread(ctx.tid);
        ui.clipboard.end_thread(ctx.tid);
        // SetThreadExecutionState's requirements end with the thread (D436).
        ui.power.end_thread(ctx.tid);
        drop(ui);
        // Input held for its low-level hooks goes on (D442).
        self.release_held();
        self.sync_screen_saver();
        // Its windows and raw registrations went: relative mode may end
        // (D432).
        self.sync_pointer();
        Ok(())
    }
    fn window_ctx(&self) -> CallCtx {
        CallCtx { pid: self.ctx.pid, tid: self.tid() }
    }
    /// Milliseconds since process start: `GetTickCount`'s clock (D53, D427).
    pub(crate) fn now_ms(&self) -> u64 {
        self.tick_ms()
    }
    /// The engine queue sources and their waits belong to: the NT layer's,
    /// so a MsgWait waits on objects and the queue in one engine wait.
    fn ui_engine(&self) -> Engine {
        match &self.in_process {
            Some(g) => g.with_nt_layer(|nt| nt.engine().clone()),
            None => self.ui_engine.get_or_init(Engine::new).clone(),
        }
    }
    /// The calling thread's message queue, made at its first need (as
    /// Windows makes it at a thread's first user32 call that needs one).
    fn ensure_queue(&self, tid: u32) {
        if QUEUE_KNOWN.with(std::cell::Cell::get) == (self.id, tid) {
            return;
        }
        if !lock(&self.windows).queues.has(tid) {
            let src = self.ui_engine().ready_source();
            lock(&self.windows).queues.create(tid, src);
        }
        QUEUE_KNOWN.with(|k| k.set((self.id, tid)));
    }
    /// The record's message arm, all 64 bytes (D694).
    fn write_record(&self, at: u64, r: &MessageRecord) -> Result<()> {
        self.mem.write_pod(GuestPtr::new(at), r).map_err(|_| Error::Win(998))
    }
    fn native_window(&self, command: Video) -> Result<()> {
        if self.message_only_target(&command) {
            return Ok(());
        }
        // A layered window's show waits for its attributes (D443).
        if let Video::Show { id, visible, activate } = &command
            && self.hold_show(*id, *visible, *activate)
        {
            return Ok(());
        }
        // A render wait of the main thread on this thread ends (D368).
        crate::clipboard::abandon_render_wait(self.tid());
        let creating = matches!(command, Video::Create { .. } | Video::Popup { .. });
        let toplevel = match command {
            Video::Create { id, .. } => Some(id),
            _ => None,
        };
        let c = self.platform.get().ok_or(50u32)?;
        if toplevel.is_some() {
            self.send_identity(c);
        }
        let pending = c.submit(c.generation(), Command::Window(command)).map_err(|_| 8u32)?;
        let result = blocked(|| pending.wait(Duration::from_secs(30)));
        match result {
            Ok(completion) => {
                if creating {
                    if completion.payload != b"wayland" {
                        return Err(Error::Win(50));
                    }
                    self.log("SDL video driver: wayland");
                    self.install_waker(c);
                }
                if let Some(hwnd) = toplevel {
                    self.toplevel_made(hwnd);
                }
                Ok(())
            }
            Err(e) => {
                self.log(&format!("SDL window: {e:?}"));
                Err(Error::Win(50))
            }
        }
    }
    /// Is `command` for a message-only window? Such a window has no native
    /// window (D543), so no command for it goes to the platform: not its
    /// title, show, size or anything else.
    pub(crate) fn message_only_target(&self, command: &Video) -> bool {
        command.window().is_some_and(|id| lock(&self.windows).windows.get(id).is_ok_and(|w| w.message_only))
    }
    /// The app identity to the platform, once, before the first toplevel:
    /// SDL reads the app id when it makes a toplevel (D375).
    fn send_identity(&self, c: &platform::service::Client) {
        if self.app_sent.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return;
        }
        let Some(id) = self.app.get() else { return };
        let cmd = Video::Identity { app_id: id.app_id.clone(), name: id.name.clone(), version: id.version.clone() };
        if let Ok(p) = c.submit(c.generation(), Command::Window(cmd))
            && let Err(e) = blocked(|| p.wait(Duration::from_secs(10)))
        {
            self.log(&format!("app identity: {e:?}"));
        }
    }

    /// A toplevel was made: its icon, and for the first one the process's
    /// identity line (D375).
    fn toplevel_made(&self, hwnd: u64) {
        let first = !self.app_logged.swap(true, std::sync::atomic::Ordering::AcqRel);
        self.sync_icon(hwnd);
        if !first {
            return;
        }
        let Some(id) = self.app.get() else { return };
        let protocol = match self.icon_protocol.load(std::sync::atomic::Ordering::Acquire) {
            1 => "present",
            2 => "absent",
            _ => "not tried (no icon yet)",
        };
        let version = if id.version.is_empty() { String::new() } else { format!(", version {}", id.version) };
        self.log(&format!(
            "app identity: app id {} ({}), name {:?}{version}; xdg-toplevel-icon-v1 {protocol}",
            id.app_id,
            if id.declared { "declared" } else { "derived" },
            id.name,
        ));
    }

    /// Toplevel `hwnd`'s icon to the compositor (D375): its WM_SETICON
    /// icons, else its class's, the small one too when it differs, when
    /// they changed since the last time.
    pub(crate) fn sync_icon(&self, hwnd: u64) {
        let images = {
            let mut ui = lock(&self.windows);
            let nt_layer::windows::Desktop { windows, cursors, .. } = &mut *ui;
            let Ok(w) = windows.get(hwnd) else { return };
            // A message-only window has no native window to carry an icon (D543).
            if w.parent != 0 || w.message_only || w.geo.popup_of != 0 || w.geo.own_frame || w.native_icon.0 == u64::MAX
            {
                return;
            }
            let (ci, cs) = windows.class(w.class).map_or((0, 0), |c| (c.icon, c.small_icon));
            let big = if w.icon_big != 0 { w.icon_big } else { ci };
            let small = if w.icon_small != 0 { w.icon_small } else { cs };
            if (big, small) == w.native_icon {
                return;
            }
            let mut images: Vec<(i32, i32, Vec<u8>)> = Vec::new();
            for h in [small, big] {
                if let Ok(img) = cursors.get(h)
                    && !images.iter().any(|(w, h, _)| (*w, *h) == (img.width, img.height))
                {
                    images.push((img.width, img.height, img.argb()));
                }
            }
            images.sort_by_key(|(w, h, _)| w * h);
            if let Ok(w) = windows.get_mut(hwnd) {
                w.native_icon = (big, small);
            }
            images
        };
        if images.is_empty() {
            return;
        }
        let Some(c) = self.platform.get() else { return };
        let result = c
            .submit(c.generation(), Command::Window(Video::Icon { id: hwnd, images }))
            .map_err(|e| format!("{e:?}"))
            .and_then(|p| blocked(|| p.wait(Duration::from_secs(10))).map(|_| ()).map_err(|e| format!("{e:?}")));
        use std::sync::atomic::Ordering::AcqRel;
        match result {
            Ok(()) => {
                let _ = self.icon_protocol.compare_exchange(0, 1, AcqRel, std::sync::atomic::Ordering::Acquire);
            }
            // Without the protocol the compositor shows the desktop entry's
            // icon or a generic one: the identity line says so, once.
            Err(e) if e.contains("xdg_toplevel_icon_v1") => {
                let _ = self.icon_protocol.compare_exchange(0, 2, AcqRel, std::sync::atomic::Ordering::Acquire);
            }
            Err(e) => {
                if let Ok(w) = lock(&self.windows).windows.get_mut(hwnd) {
                    w.native_icon = (u64::MAX, u64::MAX);
                }
                self.log(&format!("window icon of {hwnd:#x}: {e}"));
            }
        }
    }

    /// The toplevels of window `hwnd`'s class, after its class icon changed.
    pub(crate) fn sync_class_icons(&self, hwnd: u64) {
        let tops: Vec<u64> = {
            let ui = lock(&self.windows);
            let Ok(class) = ui.windows.get(hwnd).map(|w| w.class) else { return };
            ui.windows
                .all_windows()
                .into_iter()
                .map(|(h, _)| h)
                .filter(|&h| ui.windows.get(h).is_ok_and(|w| w.class == class && w.parent == 0))
                .collect()
        };
        for h in tops {
            self.sync_icon(h);
        }
    }

    /// Native events reach the queues as the platform delivers them, so a
    /// waiting GetMessage wakes without polling.
    fn install_waker(&self, c: &platform::service::Client) {
        // Other clients read the clipboard through this provider (D368).
        let (clock, ticks) = (self.time(), self.ticks());
        platform::video::set_clipboard_provider(crate::clipboard::provider(self.windows.clone(), move || {
            ticks.now(&clock)
        }));
        let windows = self.windows.clone();
        let frames = self.frames.clone();
        let wsi = self.wsi.clone();
        let client = c.clone();
        let (time, ticks) = (self.time(), self.ticks());
        c.set_waker(Arc::new(move || {
            let events = client.drain_window_events();
            if events.is_empty() {
                return;
            }
            // Vulkan surfaces' size snapshots (D754): this is the owner
            // thread, so nothing here waits for it.
            wsi.observe(&events);
            let now = ticks.now(&time);
            for e in post_events(&mut lock(&windows), &frames, events, now) {
                eprintln!("minwine: {e}");
            }
        }));
    }
    pub(crate) fn native_events(&self) {
        let Some(c) = self.platform.get() else { return };
        let events = c.drain_window_events();
        if events.is_empty() {
            self.deferred_offer();
        }
        if events.is_empty() {
            return;
        }
        self.wsi.observe(&events);
        let now = self.now_ms();
        let errors = post_events(&mut lock(&self.windows), &self.frames, events, now);
        for e in errors {
            self.log(&e);
        }
        self.deferred_offer();
    }
    /// Release `hwnd` and its descendants (children go with their parent,
    /// D366); a top-level window's SDL window and frame go too.
    fn rollback_window(&self, hwnd: u64) {
        let (top, tree) = {
            let ui = lock(&self.windows);
            let top = ui.windows.get(hwnd).is_ok_and(|w| w.parent == 0);
            (top, ui.windows.subtree(hwnd))
        };
        // A message-only window has no native window or frame (D543).
        let message_only = lock(&self.windows).windows.get(hwnd).is_ok_and(|w| w.message_only);
        if top && !message_only {
            // A combo box's list has an SDL popup only while shown (D396).
            let native = lock(&self.windows).windows.get(hwnd).is_ok_and(|w| w.geo.popup_of == 0 || w.geo.popup_live);
            // A window a Vulkan surface holds is only hidden: its native
            // window goes at the last vkDestroySurfaceKHR (D754 "Destroy").
            // Decided and done in the window's turn, so that no acquisition
            // or release of it runs in between (D761).
            let turn = self.wsi.turn(hwnd);
            let held = self.wsi.destroyed(hwnd);
            if native && held {
                let _ = self.native_window(Video::Show { id: hwnd, visible: false, activate: false });
            } else if native {
                let _ = self.native_window(Video::Destroy { id: hwnd });
            }
            drop(turn);
            self.detach_frame(hwnd);
        }
        let mut ui = lock(&self.windows);
        let mut regions = Vec::new();
        for h in tree.iter().rev().copied() {
            // Its window region's handle goes with it (D443).
            if let Some((_, r)) = ui.windows.get(h).ok().and_then(|w| w.region.as_ref()) {
                regions.push(*r);
            }
            // A top-level window's menu bar and system menu go with it (D370).
            let bar = ui.windows.get(h).map_or(0, |w| if w.style & 0x4000_0000 == 0 { w.menu } else { 0 });
            ui.menus.window_gone(h, bar);
            ui.imm.window_gone(h);
            // Its double click, wheel residuals and mouse tracking (D429, D430).
            ui.mouse.forget(h);
            let _ = ui.windows.release(h);
            let Desktop { windows, input, .. } = &mut *ui;
            input.forget(windows, h);
            ui.clipboard.forget(h);
            ui.clipboard.owner_gone(h);
            if ui.input.native_window == h {
                ui.input.native_window = 0;
            }
            ui.queues.remove_window(h);
        }
        // The foreground handed on to the next window: its thread activates
        // it at its next message retrieval, as the user's choice would
        // (D367).
        let next = ui.input.take_handoff();
        if next != 0 {
            let now = self.now_ms();
            crate::geometry::queue_private(&mut ui, next, private::FOREGROUND, 0, 0, now);
        }
        drop(ui);
        lock(&self.gdi).windows_destroyed(&tree);
        self.drop_region_handles(regions);
    }

    // ------------------------------------------------------------ lifetime

    /// Start this process's inbox thread (D539, D540, D548), once, if it is
    /// in a region. It waits on the process's doorbell in the region, which
    /// rings for each record and for proxy queue work (D600), then:
    /// - moves messages other processes posted into their threads' queues;
    /// - queues their sends as local sends from the proxy queue (a
    ///   WM_COPYDATA's data copied into this process's memory first), whose
    ///   receiving threads answer them in the ring themselves (D548);
    /// - withdraws the sends whose senders gave up (D541);
    /// - frees each WM_COPYDATA copy once its procedure has returned;
    /// - completes this process's own sends to other processes with their
    ///   replies.
    ///
    /// Every step is a local queue operation, so the waits of D331 see it.
    fn start_inbox(&self) {
        if self.inbox.get().is_some() {
            return;
        }
        let Some(region) = lock(&self.windows).windows.region.clone() else { return };
        let engine = self.ui_engine();
        region.ensure_inbox();
        let Some(me) = self.me.get().cloned() else { return };
        if self.inbox.set(()).is_err() {
            return;
        }
        self.ensure_queue(nt_layer::messages::PROXY_TID);
        lock(&self.windows).queues.set_replier(region.clone());
        let started = std::thread::Builder::new().name("minwine-inbox".into()).spawn(move || {
            use nt_layer::family::Incoming;
            // A WM_COPYDATA's copy is written to guest memory from this
            // thread: the guarded copies need its alternate stack and the
            // fault handlers, as the reactor's do (D255).
            let Ok(_alt) = sys::signals::install_fault_handlers() else { return };
            use nt_layer::messages::PROXY_TID;
            // Freed WM_COPYDATA copies, reused (D548).
            let mut spare: Vec<u64> = Vec::new();
            // How long the last wait lasted (D601).
            let mut last: Option<Duration> = None;
            loop {
                // The process ends (NtTerminateProcess(NULL), D72): nothing
                // more is delivered, as when its wait was cancelled.
                if engine.is_cancelled(PROXY_TID) {
                    return;
                }
                // Read before the inbox is taken: what comes after rings it
                // again (D600).
                let seen = region.inbox_bell();
                let Some(rt) = me.upgrade() else { return };
                // The copies of the sends whose procedures returned (D548).
                loop {
                    let next = {
                        let mut ui = lock(&rt.windows);
                        let now = rt.now_ms();
                        ui.queues.next(PROXY_TID, Filter::default(), true, qs::SENDMESSAGE, now, &(), &|_| true)
                    };
                    match next {
                        Next::Callback(c) if c.proc == nt_layer::messages::PROXY_DONE => {
                            rt.free_copy(&mut spare, Some(c.data))
                        }
                        Next::Empty => break,
                        _ => {}
                    }
                }
                let now = rt.now_ms();
                for item in region.take_inbox() {
                    match item {
                        Incoming::Post(p) => {
                            let mut ui = lock(&rt.windows);
                            if ui.windows.get(p.hwnd).is_ok() {
                                let m = Message {
                                    hwnd: p.hwnd,
                                    message: p.message,
                                    wparam: p.wparam,
                                    lparam: p.lparam,
                                    time: now as u32,
                                    ..Message::default()
                                };
                                let _ = ui.queues.post(p.tid, m, now);
                            }
                        }
                        Incoming::Send { message: p, data, reply } => {
                            // WM_COPYDATA: its COPYDATASTRUCT and data in this
                            // process's memory, for the call (D540).
                            let mut copied = None;
                            let mut lparam = p.lparam;
                            if let Some(d) = data {
                                match rt.copy_in(&mut spare, p.lparam, &d) {
                                    Some(base) => {
                                        copied = Some(base);
                                        lparam = base;
                                    }
                                    None => {
                                        if let Some((r, seq)) = reply {
                                            region.reply(r, seq, 0);
                                        }
                                        continue;
                                    }
                                }
                            }
                            let e = Envelope::new(p.hwnd, p.message, p.wparam, lparam, false, SendKind::Notify);
                            let queued = {
                                let mut ui = lock(&rt.windows);
                                if ui.windows.get(p.hwnd).is_err() {
                                    Err(1400)
                                } else {
                                    match reply {
                                        Some((r, seq)) => ui.queues.send_proxy(p.tid, e, r, seq, copied, now),
                                        None => ui.queues.send(PROXY_TID, p.tid, e, now),
                                    }
                                }
                            };
                            if queued.is_err() {
                                if let Some((r, seq)) = reply {
                                    region.reply(r, seq, 0);
                                }
                                rt.free_copy(&mut spare, copied);
                            }
                        }
                        Incoming::Withdrawn(r, seq) => {
                            // Its sender timed out: if the procedure has not
                            // started, it never runs (D541); the record is
                            // answered 0 and the copy goes.
                            let withdrawn = lock(&rt.windows).queues.withdraw_proxy(r, seq);
                            if let Some(copy) = withdrawn {
                                rt.free_copy(&mut spare, copy);
                            }
                        }
                        Incoming::Reply { key, result, dead } => {
                            // A receiver that died answers 0 (D538).
                            let result = if dead { 0 } else { result };
                            lock(&rt.windows).queues.complete_proxy(key, result, now);
                        }
                    }
                }
                drop(rt);
                // The doorbell, polled as a message wait polls (D601); a
                // sleep that times out sweeps dead members, as the family
                // waits do (D272).
                let start = std::time::Instant::now();
                let spin = if nt_layer::sync::multiprocessor() { message_poll(last) } else { Duration::ZERO };
                if !region.wait_inbox(seen, nt_layer::family::MAX_SLEEP, spin) {
                    region.sweep_if_due();
                }
                last = Some(start.elapsed());
            }
        });
        if started.is_err() {
            self.log("messages from other processes: no host thread for the inbox; they are not delivered");
        }
    }

    /// A WM_COPYDATA from another process in this process's memory (D540):
    /// a COPYDATASTRUCT (`dwData`, `cbData`, `lpData`) followed by the data,
    /// in a spare copy if there is one (D548). Every copy has room for the
    /// largest data, so any spare fits.
    fn copy_in(&self, spare: &mut Vec<u64>, dw_data: u64, data: &[u8]) -> Option<u64> {
        let base = match spare.pop() {
            Some(b) => b,
            None => match lock(&self.vm).reserve_committed(
                None,
                COPY_SIZE,
                crate::vm::MemType::Private,
                crate::vm::Protect::ReadWrite,
            ) {
                Ok(b) => b,
                Err(e) => {
                    self.log(&format!(
                        "WM_COPYDATA from another process: no memory for its {} bytes: {e:?}",
                        data.len()
                    ));
                    return None;
                }
            },
        };
        let at = base + CopyDataStruct::SIZE as u64;
        let cds =
            CopyDataStruct { data: dw_data, cb_data: data.len() as u32, lp_data: at, ..CopyDataStruct::default() };
        let mut head = guest_mem::to_bytes(&cds);
        if self.is_wow64() {
            // The 32-bit receiver's form.
            let mut x86 = vec![0u8; CopyDataStruct::X86_SIZE];
            CopyDataStruct::convert(false, &head, &mut x86, &mut |p| p);
            head = x86;
        }
        if let Err(e) = self.mem.write(base, &head).and_then(|()| self.mem.write(at, data)) {
            self.log(&format!("WM_COPYDATA from another process: its copy could not be written: {e:?}"));
            let _ = lock(&self.vm).release(base);
            return None;
        }
        Some(base)
    }

    /// A copy the procedure is done with: kept for the next WM_COPYDATA,
    /// up to [`SPARE_COPIES`], else released (D548).
    fn free_copy(&self, spare: &mut Vec<u64>, base: Option<u64>) {
        let Some(b) = base else { return };
        if spare.len() < SPARE_COPIES {
            spare.push(b);
        } else {
            let _ = lock(&self.vm).release(b);
        }
    }

    fn create_window(&self, a: [u64; 12]) -> Result<u64> {
        let made = self.make_window(a);
        if let Ok(h) = made {
            // The window keeps its thread's hosting behaviour (Learn, D1314).
            let tid = self.caller_tid();
            let mut ui = lock(&self.windows);
            let hosting = ui.display.hosting.get(&tid).copied().unwrap_or(0);
            if hosting != 0
                && let Ok(w) = ui.windows.get_mut(h)
            {
                w.notes[op::note::DPI_HOSTING as usize] = hosting;
            }
        }
        // A window that is not a top-level one of its own has no other line.
        crate::window_trace::trace_window!("CreateWindowEx {} is {made:x?}", self.asked_window(a[0]));
        made
    }

    /// The class, parent and style asked of CreateWindowEx, for the trace.
    fn asked_window(&self, at: u64) -> String {
        let cs = model::bytes(&*self.mem, at, CreateStructW::SIZE).ok().and_then(|b| CreateStructW::read_from(&b));
        let Some(cs) = cs else { return "with an unreadable CREATESTRUCT".into() };
        let class = if cs.class > 0xFFFF { model::wide(&*self.mem, cs.class).ok() } else { None };
        let class = class.unwrap_or_else(|| format!("{:#x}", cs.class));
        format!("class {class:?} parent {:#x} style {:#010x} ex {:#x}", cs.hwnd_parent, cs.style, cs.ex_style)
    }

    fn make_window(&self, a: [u64; 12]) -> Result<u64> {
        // Other processes can post to this process's windows from now on.
        self.start_inbox();
        // CREATESTRUCTW is guest stack storage belonging to user32 for this call.
        let cs = CreateStructW::read_from(&model::bytes(&*self.mem, a[0], CreateStructW::SIZE)?)
            .expect("the structure's bytes");
        let ctx = self.window_ctx();
        let title = if cs.name == 0 { String::new() } else { model::wide(&*self.mem, cs.name)? };
        let instance = cs.instance;
        let atom = {
            let ui = lock(&self.windows);
            // ERROR_CANNOT_FIND_WND_CLASS, where the class functions say
            // ERROR_CLASS_DOES_NOT_EXIST.
            ui.windows.find(&*self.mem, cs.class, instance, ctx.pid).map_err(|e| if e == 1411 { 1407 } else { e })?
        };
        let style = cs.style as u32;
        let ex_style = cs.ex_style;
        // The parent of a child, the owner of a top-level window (D366, run
        // r3 own-*): WS_CHILD needs a parent (ERROR_TLW_WITH_WSCHILD), a
        // window named as parent or owner must exist. Child windows come
        // with Task 26's child-window model: refused until then.
        let parent = cs.hwnd_parent;
        if is_hwnd_message(parent) {
            return self.create_message_only(atom, style, ex_style, ctx);
        }
        let owner = if parent == crate::geometry::DESKTOP_HWND { 0 } else { parent };
        let child = style & 0x4000_0000 != 0 && parent != crate::geometry::DESKTOP_HWND;
        if style & 0x4000_0000 != 0 && parent == 0 {
            return Err(Error::Win(1406));
        }
        if owner != 0 {
            lock(&self.windows).windows.get(owner)?;
        }
        if child {
            return self.create_child(atom, style, ex_style, cs.menu, parent, &cs);
        }
        // A top-level window always clips its siblings (run r3
        // act-windowinfo-a-style 0x14cf0000 for WS_OVERLAPPEDWINDOW, Task 25
        // run r2 setparent-desktop-style; D401).
        let style = style | nt_layer::windows::WS_CLIPSIBLINGS;
        // The window rectangle (M9 Task 25, D341, run r2 cs-*): x, y, cx, cy
        // with CW_USEDEFAULT, in the calling thread's view.
        let (x, y, cx, cy) = (cs.x, cs.y, cs.cx, cs.cy);
        self.display_ready();
        let rect = self.initial_rect(style, x, y, cx, cy);
        crate::window_trace::trace_window!(
            "create tid {} style {style:#010x} ex {ex_style:#x} asked ({x}, {y}, {cx}, {cy}) rect {rect:?} owner {owner:#x}",
            ctx.tid
        );
        self.ensure_queue(ctx.tid);
        // Shown only after WM_CREATE, by user32's ShowWindow.
        // A top-level window's hMenu is its menu bar (D370).
        if style & 0x4000_0000 == 0 && cs.menu != 0 && !lock(&self.windows).menus.is_menu(cs.menu) {
            return Err(Error::Win(nt_layer::menus::INVALID_MENU));
        }
        let hwnd = lock(&self.windows).windows.reserve(
            atom,
            ctx,
            style & !0x1000_0000,
            ex_style,
            cs.menu,
            rect.width(),
            rect.height(),
        )?;
        if owner != 0 {
            lock(&self.windows).windows.set_owner(hwnd, owner)?;
        }
        // A combo box's list (ComboLBox, its combo box the creation
        // parameter): drawing its own frame, an SDL popup of the combo box's
        // toplevel made when it shows (D396). A tooltip window (comctl32's
        // tooltips_class32 with an owner) is the same, an SDL tooltip of
        // its owner's toplevel (D440).
        if let Some(combo) = self.combo_of(hwnd, cs.create_params).or_else(|| self.tooltip_of(hwnd, owner)) {
            {
                let mut ui = lock(&self.windows);
                let w = ui.windows.get_mut(hwnd)?;
                w.geo.own_frame = true;
                w.geo.popup_of = combo;
            }
            let (_, _, cw, ch, _) = self.begin_geometry(hwnd, rect);
            self.attach_frame(hwnd, cw.min(16384), ch.min(16384));
            return Ok(hwnd);
        }
        // A menu window of a tracked menu is an SDL popup of the owner's
        // toplevel, drawing its own frame (D370, D386).
        let popup = self.popup_parent(hwnd, ctx.tid);
        if popup.is_some() {
            lock(&self.windows).windows.get_mut(hwnd)?.geo.own_frame = true;
        }
        let (lw, lh, cw, ch, high_density) = self.begin_geometry(hwnd, rect);
        self.attach_frame(hwnd, cw.min(16384), ch.min(16384));
        let create = match popup {
            Some(parent) => {
                let (x, y) = self.popup_offset(hwnd, parent);
                Video::Popup { id: hwnd, parent, x, y, width: lw, height: lh, tooltip: false, high_density }
            }
            None => {
                // A window made layered gets an alpha channel (D443).
                let transparent = ex_style & nt_layer::windows::WS_EX_LAYERED != 0;
                lock(&self.windows).windows.get_mut(hwnd)?.native.transparent = transparent;
                Video::Create { id: hwnd, title, width: lw, height: lh, high_density, transparent }
            }
        };
        crate::window_trace::trace_window!("native {hwnd:#x} {create:?}");
        if let Err(e) = self.native_window(create) {
            self.rollback_window(hwnd);
            return Err(e);
        }
        Ok(hwnd)
    }
    /// A message-only window (D543): a window of the region's table with no
    /// native window, frame or place in the z-order, never shown.
    fn create_message_only(&self, atom: u16, style: u32, ex_style: u32, ctx: CallCtx) -> Result<u64> {
        self.ensure_queue(ctx.tid);
        let mut ui = lock(&self.windows);
        let hwnd = ui.windows.reserve(atom, ctx, style & !(0x1000_0000 | 0x4000_0000), ex_style, 0, 0, 0)?;
        ui.windows.make_message_only(hwnd)?;
        Ok(hwnd)
    }

    /// The SDL parent of new window `hwnd` when it is a menu window
    /// (system class `#32768`) of a menu its thread tracks: the owner's
    /// toplevel (D370, D386).
    fn popup_parent(&self, hwnd: u64, tid: u32) -> Option<u64> {
        let ui = lock(&self.windows);
        let w = ui.windows.get(hwnd).ok()?;
        let c = ui.windows.class(w.class).ok()?;
        if !(c.system && c.name == "#32768") {
            return None;
        }
        let owner = ui.menus.tracking(tid)?.owner;
        let root = ui.windows.root(owner).ok()?;
        (root != hwnd && ui.windows.get(root).is_ok_and(|r| r.parent == 0)).then_some(root)
    }

    /// The combo box of new window `hwnd` when it is a combo box's list
    /// (system class ComboLBox) created with a live window as its
    /// parameter (D396).
    fn combo_of(&self, hwnd: u64, param: u64) -> Option<u64> {
        let ui = lock(&self.windows);
        let w = ui.windows.get(hwnd).ok()?;
        let c = ui.windows.class(w.class).ok()?;
        (c.system && c.name.eq_ignore_ascii_case("ComboLBox") && param != 0 && ui.windows.get(param).is_ok())
            .then_some(param)
    }

    /// The owner of new window `hwnd` when it is a tooltip: a window of a
    /// class named `tooltips_class32` (comctl32's, D440) with a live owner.
    fn tooltip_of(&self, hwnd: u64, owner: u64) -> Option<u64> {
        let ui = lock(&self.windows);
        let w = ui.windows.get(hwnd).ok()?;
        let c = ui.windows.class(w.class).ok()?;
        (owner != 0 && c.name.eq_ignore_ascii_case(TOOLTIP_CLASS) && ui.windows.get(owner).is_ok()).then_some(owner)
    }

    /// Whether `hwnd` is a tooltip window (its SDL popup is a tooltip).
    fn is_tooltip(&self, hwnd: u64) -> bool {
        let ui = lock(&self.windows);
        let Ok(w) = ui.windows.get(hwnd) else { return false };
        ui.windows.class(w.class).is_ok_and(|c| c.name.eq_ignore_ascii_case(TOOLTIP_CLASS))
    }

    /// Show or hide a combo box's list natively (D396): its SDL popup is
    /// made over the combo box's toplevel at its rectangle when it shows
    /// and goes when it hides. False when `hwnd` is no such list.
    pub(crate) fn combo_list_native(&self, hwnd: u64, show: bool) -> bool {
        let (combo, live) = {
            let ui = lock(&self.windows);
            let Ok(w) = ui.windows.get(hwnd) else { return false };
            (w.geo.popup_of, w.geo.popup_live)
        };
        if combo == 0 {
            return false;
        }
        if !show {
            if live {
                let _ = self.native_window(Video::Destroy { id: hwnd });
                if let Ok(w) = lock(&self.windows).windows.get_mut(hwnd) {
                    w.geo.popup_live = false;
                }
            }
            return true;
        }
        let parent = {
            let ui = lock(&self.windows);
            let Ok(root) = ui.windows.root(combo) else { return true };
            root
        };
        if live {
            let _ = self.native_window(Video::Destroy { id: hwnd });
        }
        let (x, y) = self.popup_offset(hwnd, parent);
        let tooltip = self.is_tooltip(hwnd);
        let (lw, lh, hd) = {
            let ui = lock(&self.windows);
            let Ok(w) = ui.windows.get(hwnd) else { return true };
            crate::geometry::logical_size(&ui.display, w)
        };
        let ok = self
            .native_window(Video::Popup { id: hwnd, parent, x, y, width: lw, height: lh, tooltip, high_density: hd })
            .is_ok();
        if ok {
            let _ = self.native_window(Video::Show { id: hwnd, visible: true, activate: false });
        }
        if let Ok(w) = lock(&self.windows).windows.get_mut(hwnd) {
            w.geo.popup_live = ok;
        }
        true
    }

    /// Where popup `hwnd` sits from `parent`'s SDL window origin, in the
    /// parent's logical units (D370: the screen position less the parent's
    /// native rectangle's).
    pub(crate) fn popup_offset(&self, hwnd: u64, parent: u64) -> (i32, i32) {
        let ui = lock(&self.windows);
        let (Ok(m), Ok(p)) = (ui.windows.get(hwnd), ui.windows.get(parent)) else { return (0, 0) };
        let n = p.geo.native_rect();
        let (dx, dy) = (m.geo.rect.left - (p.geo.rect.left + n.left), m.geo.rect.top - (p.geo.rect.top + n.top));
        let (nw, nh) = p.geo.native_size();
        let (lw, lh) = p.geo.asked;
        let scale = |v: i32, l: i32, n: i32| if n > 0 && l > 0 { v * l / n } else { v };
        (scale(dx, lw, nw), scale(dy, lh, nh))
    }

    /// A child window (D366): drawn in its top-level window's frame, with
    /// no SDL window and no frame of its own; its rectangle is in its
    /// parent's client coordinates (CW_USEDEFAULT is 0); it goes to the
    /// bottom of its siblings.
    fn create_child(
        &self,
        atom: u16,
        style: u32,
        ex_style: u32,
        id: u64,
        parent: u64,
        cs: &CreateStructW,
    ) -> Result<u64> {
        let ctx = self.window_ctx();
        let (x, y, cx, cy) = (cs.x, cs.y, cs.cx, cs.cy);
        self.display_ready();
        let rect = self.initial_rect(style, x, y, cx, cy);
        self.ensure_queue(ctx.tid);
        let hwnd = {
            let mut ui = lock(&self.windows);
            let h = ui.windows.reserve(atom, ctx, style & !0x1000_0000, ex_style, id, rect.width(), rect.height())?;
            if let Err(e) = ui.windows.link_child(parent, h) {
                let _ = ui.windows.release(h);
                return Err(Error::Win(e));
            }
            h
        };
        self.begin_geometry(hwnd, rect);
        Ok(hwnd)
    }

    /// The creation notifications were sent: the window lives (and shows,
    /// for WS_VISIBLE), or `ok` 0 rolls it back.
    fn create_done(&self, hwnd: u64, ok: bool) -> Result<u64> {
        let ctx = self.window_ctx();
        if !ok {
            if lock(&self.windows).windows.owned(hwnd, ctx).is_ok() {
                self.rollback_window(hwnd);
            }
            return Ok(0);
        }
        let style = {
            let mut ui = lock(&self.windows);
            let w = ui.windows.owned(hwnd, ctx)?;
            if w.phase != Phase::Creating {
                return Err(Error::Win(1400));
            }
            w.phase = Phase::Live;
            let style = w.style;
            ui.windows.publish(hwnd);
            style
        };
        // WS_VISIBLE windows are shown by user32 after WM_CREATE (M9 Task
        // 25: ShowWindow's sequence, run r2 cs-trace-visible).
        let _ = style;
        Ok(hwnd)
    }
    fn destroy_begin(&self, hwnd: u64) -> Result<u64> {
        let mut ui = lock(&self.windows);
        let w = ui.windows.owned(hwnd, self.window_ctx())?;
        if w.phase == Phase::Destroying {
            return Err(Error::Win(1400));
        }
        // The descendants go with it, whatever their threads (D366).
        for h in ui.windows.subtree(hwnd) {
            if let Ok(w) = ui.windows.get_mut(h) {
                w.phase = Phase::Destroying;
            }
        }
        Ok(1)
    }
    fn show_window(&self, hwnd: u64, show: u64) -> Result<u64> {
        if !matches!(show, 0 | 1 | 4 | 5 | 8 | 9 | 10) {
            return Err(Error::Win(50));
        }
        // A message-only window is never shown (D543).
        if lock(&self.windows).windows.owned(hwnd, self.window_ctx())?.message_only {
            return Ok(0);
        }
        let old = {
            let mut ui = lock(&self.windows);
            ui.windows.owned(hwnd, self.window_ctx())?.visible
        };
        if !self.combo_list_native(hwnd, show != 0) {
            self.native_window(Video::Show { id: hwnd, visible: show != 0, activate: !matches!(show, 4 | 8) })?;
        }
        let now = self.now_ms();
        let mut ui = lock(&self.windows);
        let w = ui.windows.owned(hwnd, self.window_ctx())?;
        w.visible = show != 0;
        let mut kick = false;
        if show == 0 {
            w.style &= !0x1000_0000;
            // A hidden window keeps no update region (D336).
            w.validate_all();
            w.internal = false;
            w.frame = false;
        } else {
            w.style |= 0x1000_0000;
            // Showing a hidden window makes all of it invalid, its
            // background and frame due now (Task 23 run r1, paint-shown-*;
            // Task 24 run r1, show-trace: user32 sends WM_NCPAINT and
            // WM_ERASEBKGND before ShowWindow returns).
            if !old {
                kick = w.invalidate(None, true);
                w.frame = true;
            }
        }
        let tid = w.owner.tid;
        let live = w.phase == Phase::Live;
        ui.windows.publish(hwnd);
        if kick && live {
            ui.queues.invalidated(tid, now);
        }
        Ok(u64::from(old))
    }

    // ------------------------------------------------------------ waits

    /// Block until thread `tid`'s queue source `src` is notified or `ms`
    /// passes (`None`: no limit); `Ok(false)` on the timeout. The caller
    /// armed the source and took it in the same locked step (D600).
    fn queue_wait(&self, tid: u32, src: &nt_layer::sync::ReadySource, ms: Option<u64>) -> Result<bool> {
        let engine = self.ui_engine();
        let timeout = ms.map_or(Timeout::Infinite, |ms| Timeout::Relative(Duration::from_millis(ms)));
        let objs = [src.object()];
        let spec = WaitSpec { objs: &objs, all: false, owner: tid, timeout, alertable: false, signal: None };
        let spin = message_poll(LAST_QUEUE_WAIT.with(std::cell::Cell::get));
        let start = std::time::Instant::now();
        let r = blocked(|| engine.wait_spinning(spec, spin));
        LAST_QUEUE_WAIT.with(|l| l.set(Some(start.elapsed())));
        match r {
            Ok(_) => Ok(true),
            Err(nt_layer::sync::SyncError::Timeout) => Ok(false),
            Err(nt_layer::sync::SyncError::Cancelled) => Err(Error::Terminal(completion(Completion::Park))),
            Err(_) => Err(Error::Win(8)),
        }
    }

    /// The result of a sent message user32 served (`id`, 0 for none),
    /// handed in with its next retrieval or reply wait instead of an
    /// `op::RECEIVED` call of its own (D600): what that call does, under
    /// one lock. It comes first, before anything the call checks can fail.
    fn receipt(&self, tid: u32, id: u64, result: u64) {
        if id == 0 {
            return;
        }
        let now = self.now_ms();
        let errors = {
            let mut ui = lock(&self.windows);
            ui.queues.received(tid, id, result, now);
            // A low-level hook call answered: its input goes on (D442).
            if ui.hooks.holding() { release_held(&mut ui, now) } else { Vec::new() }
        };
        for e in errors {
            self.log(&e);
        }
    }

    /// GetMessage/PeekMessage: `[MSG*, hwnd, min, max, flags, record*,
    /// idle, served id, its result]`.
    fn next(&self, a: [u64; 12], get: bool) -> Result<u64> {
        self.receipt(self.window_ctx().tid, a[7], a[8]);
        // Probe the output before removing anything.
        let mut original = [0u8; 48];
        self.mem.read(a[0], &mut original).map_err(|_| 998u32)?;
        self.mem.write(a[0], &original).map_err(|_| 998u32)?;
        let flags = if get { 1 } else { a[4] };
        // PM_REMOVE, PM_NOYIELD and the PM_QS_* selection.
        if flags & !0xFFFF_0003 != 0 {
            return Err(Error::Win(87));
        }
        let types = if flags >> 16 == 0 { u32::MAX } else { (flags >> 16) as u32 };
        let ctx = self.window_ctx();
        let f = Filter { hwnd: a[1], min: a[2] as u32, max: a[3] as u32 };
        if f.hwnd != 0 && f.hwnd != u64::MAX {
            let ui = lock(&self.windows);
            let w = ui.windows.get(f.hwnd)?;
            if w.owner != ctx {
                return Err(Error::Win(1400));
            }
        }
        self.ensure_queue(ctx.tid);
        // The last round waited: its queue is disarmed in this round's
        // locked step, not in a step of its own (D600).
        let mut armed = false;
        loop {
            self.native_events();
            let (next, wait, now) = {
                let mut ui = lock(&self.windows);
                // A low-level hook call past its timeout lets its input go
                // on (D442).
                if ui.hooks.holding() {
                    drop(ui);
                    self.release_held();
                    ui = lock(&self.windows);
                }
                let now = self.now_ms();
                let Desktop { windows, queues, input, display, keys, .. } = &mut *ui;
                if std::mem::take(&mut armed) {
                    queues.disarm(ctx.tid);
                }
                let next = queues.next(ctx.tid, f, flags & 1 != 0, types, now, windows, &|h| windows.get(h).is_ok());
                // Removing a key message updates the input state's key
                // state; a peek that leaves it does not (D406).
                if let Next::Input(m) = &next
                    && flags & 1 != 0
                {
                    input.key_removed(ctx.tid, m);
                    keys.removed(ctx.tid, m);
                }
                // A WM_PAINT with no update region was an internal paint:
                // retrieving it, removed or not, ends it (D336).
                if let Next::Message(m) = &next
                    && m.message == WM_PAINT
                    && let Ok(w) = windows.get_mut(m.hwnd)
                    && w.update.is_empty()
                {
                    w.internal = false;
                }
                let proc = match &next {
                    // A thread-addressed send (a hook call, D442) names no
                    // procedure: user32 serves it itself.
                    Next::Sent(_, e) if e.hwnd == 0 => Some((0, proc_flags(true))),
                    Next::Sent(_, e) => windows
                        .get(e.hwnd)
                        .map(|w| (w.proc, proc_flags(w.unicode) | crate::geometry::same_dpi_flag(display, w, ctx.tid)))
                        .ok(),
                    _ => None,
                };
                // GetMessage waits for new input; a timer bounds the wait.
                let wait = (matches!(next, Next::Empty) && get).then(|| {
                    let paint = !windows.needs_paint(ctx.tid).is_empty();
                    let wake = Wake::Input { mask: qs::ALLINPUT | qs::ALLPOSTMESSAGE, available: false };
                    let ready = queues.arm(ctx.tid, wake, now, paint);
                    (ready, queues.next_timer(ctx.tid, now), queues.source(ctx.tid).cloned())
                });
                ((next, proc), wait, now)
            };
            match next {
                (Next::Sent(id, e), Some((proc, flags))) => {
                    let flags = flags | if e.ansi { rec::FLAG_ANSI_SOURCE } else { 0 };
                    self.write_record(
                        a[5],
                        &MessageRecord {
                            kind: rec::SENT,
                            hwnd: e.hwnd,
                            message: e.message.into(),
                            wparam: e.wparam,
                            lparam: e.lparam,
                            proc,
                            flags,
                            extra: id,
                        },
                    )?;
                    return Ok(2);
                }
                (Next::Sent(id, _), None) => {
                    // The window went between the step and here.
                    lock(&self.windows).queues.received(ctx.tid, id, 0, self.now_ms());
                    continue;
                }
                (Next::Callback(c), _) => {
                    self.write_record(
                        a[5],
                        &MessageRecord {
                            kind: rec::CALLBACK,
                            hwnd: c.hwnd,
                            message: c.message.into(),
                            lparam: c.result,
                            proc: c.proc,
                            extra: c.data,
                            ..MessageRecord::default()
                        },
                    )?;
                    return Ok(2);
                }
                // The caret's blink timer is user32's own (D369): consumed
                // here, also by a peek that does not remove, and handed out
                // as a caret record the program never sees.
                // TrackMouseEvent's hover timer is the host's (M9 Task 28,
                // D430): consumed here like the caret's, never seen.
                (Next::Message(m), _) if m.message == WM_TIMER && m.wparam == nt_types::window::mouse::HOVER_TIMER => {
                    if flags & 1 == 0 {
                        let mut ui = lock(&self.windows);
                        let Desktop { windows, queues, .. } = &mut *ui;
                        let only = Filter { hwnd: m.hwnd, min: WM_TIMER, max: WM_TIMER };
                        let _ = queues.next(ctx.tid, only, true, types, now, windows, &|h| windows.get(h).is_ok());
                    }
                    self.hover_timer(ctx.tid, m.hwnd);
                    continue;
                }
                (Next::Message(m), _) if m.message == WM_TIMER && m.wparam == nt_types::window::cursor::CARET_TIMER => {
                    if flags & 1 == 0 {
                        let mut ui = lock(&self.windows);
                        let Desktop { windows, queues, .. } = &mut *ui;
                        let only = Filter { hwnd: m.hwnd, min: WM_TIMER, max: WM_TIMER };
                        let _ = queues.next(ctx.tid, only, true, types, now, windows, &|h| windows.get(h).is_ok());
                    }
                    self.write_record(
                        a[5],
                        &MessageRecord { kind: rec::CARET, hwnd: m.hwnd, ..MessageRecord::default() },
                    )?;
                    return Ok(2);
                }
                (Next::Message(m), _) => {
                    self.mem.write(a[0], &m.bytes()).map_err(|_| 998u32)?;
                    self.write_record(
                        a[5],
                        &MessageRecord {
                            kind: rec::MESSAGE_KIND,
                            hwnd: m.hwnd,
                            message: m.message.into(),
                            wparam: m.wparam,
                            lparam: m.lparam,
                            ..MessageRecord::default()
                        },
                    )?;
                    return Ok(if get && m.message == nt_layer::messages::WM_QUIT { 0 } else { 1 });
                }
                // Hardware input: user32 calls WH_KEYBOARD or WH_MOUSE first
                // (D442), with its extra information.
                (Next::Input(m), _) => {
                    self.mem.write(a[0], &m.bytes()).map_err(|_| 998u32)?;
                    self.write_record(
                        a[5],
                        &MessageRecord {
                            kind: rec::MESSAGE_KIND,
                            hwnd: m.hwnd,
                            message: m.message.into(),
                            wparam: m.wparam,
                            lparam: m.lparam,
                            flags: rec::FLAG_INPUT,
                            extra: m.extra,
                            ..MessageRecord::default()
                        },
                    )?;
                    return Ok(1);
                }
                // A pointer record: user32 completes it (D430) and
                // retrieves again.
                (Next::Pointer(m), _) => {
                    let Some(p) = m.pointer else { continue };
                    let (sx, sy) = crate::mouse::view_point(&lock(&self.windows), ctx.tid, p.x, p.y);
                    let flags = if p.captured { rec::FLAG_CAPTURED } else { 0 };
                    let base = u64::from(p.base());
                    let lparam = crate::mouse::pack(sx, sy);
                    self.write_record(
                        a[5],
                        &MessageRecord {
                            kind: rec::POINTER,
                            hwnd: p.root,
                            message: base,
                            wparam: p.wparam(),
                            lparam,
                            flags,
                            extra: m.extra,
                            ..MessageRecord::default()
                        },
                    )?;
                    return Ok(2);
                }
                (Next::Empty, _) if !get => {
                    self.write_record(a[5], &MessageRecord { kind: rec::EMPTY, ..MessageRecord::default() })?;
                    return Ok(0);
                }
                // GetMessage asked to be told before it waits: user32 calls
                // WH_FOREGROUNDIDLE (D442).
                (Next::Empty, _) if a[6] != 0 => {
                    lock(&self.windows).queues.disarm(ctx.tid);
                    self.write_record(a[5], &MessageRecord { kind: rec::IDLE, ..MessageRecord::default() })?;
                    return Ok(2);
                }
                (Next::Empty, _) => {}
            }
            if self.platform.get().is_some_and(|p| p.phase() != platform::service::Phase::Running) {
                return Err(Error::Win(6));
            }
            match wait {
                Some((false, timer, Some(src))) => {
                    let r = self.queue_wait(ctx.tid, &src, timer);
                    if r.is_err() {
                        lock(&self.windows).queues.disarm(ctx.tid);
                    }
                    r?;
                    armed = true;
                }
                Some((false, _, None)) => return Err(Error::Win(1400)),
                Some(_) => armed = true,
                None => {}
            }
        }
    }

    /// SendMessage and friends: `[hwnd, message, wparam, lparam, flags,
    /// timeout, proc, data, record*]`.
    fn send(&self, a: [u64; 12]) -> Result<u64> {
        let (hwnd, message, wp, lp, flags) = (a[0], a[1] as u32, a[2], a[3], a[4]);
        let kind = (flags >> sf::KIND_SHIFT) & 0xF;
        let smto = (flags >> sf::SMTO_SHIFT) & 0xFF;
        let ansi = flags & sf::ANSI != 0;
        let out = a[8];
        if kind == sf::TIMEOUT && smto & !SMTO_VALID != 0 {
            self.write_record(out, &MessageRecord { kind: rec::DONE, ..MessageRecord::default() })?;
            return Ok(0);
        }
        if matches!(kind, sf::NOTIFY | sf::CALLBACK) && sync_only(message) {
            return Err(Error::Win(SYNC_ONLY));
        }
        let ctx = self.window_ctx();
        self.ensure_queue(ctx.tid);
        let now = self.now_ms();
        if hwnd == HWND_BROADCAST {
            // This process's windows only (D334): nobody waits for them.
            let mut ui = lock(&self.windows);
            for (h, owner) in ui.windows.all_windows() {
                let e = Envelope::new(h, message, wp, lp, ansi, SendKind::Notify);
                let _ = ui.queues.send(ctx.tid, owner.tid, e, now);
            }
            self.write_record(out, &MessageRecord { kind: rec::DONE, ..MessageRecord::default() })?;
            return Ok(1);
        }
        // Another process's window (D538, D540).
        let region = {
            let ui = lock(&self.windows);
            if ui.windows.is_foreign(hwnd) { ui.windows.region.clone() } else { None }
        };
        if let Some(region) = region {
            return self.send_foreign(&region, a, kind, smto, ansi);
        }
        let (owner, proc, flags) = {
            let ui = lock(&self.windows);
            let w = ui.windows.get(hwnd)?;
            (w.owner, w.proc, proc_flags(w.unicode) | crate::geometry::same_dpi_flag(&ui.display, w, ctx.tid))
        };
        // A WinEvent waits for the thread's message loop, whoever raised it (P13,
        // D1316).
        if owner == ctx && message != private::WIN_EVENT {
            self.write_record(
                out,
                &MessageRecord {
                    kind: rec::LOCAL,
                    hwnd,
                    message: message.into(),
                    wparam: wp,
                    lparam: lp,
                    proc,
                    flags,
                    ..MessageRecord::default()
                },
            )?;
            return Ok(1);
        }
        let sk = match kind {
            sf::NOTIFY => SendKind::Notify,
            sf::CALLBACK => SendKind::Callback { proc: a[6], data: a[7] },
            _ => SendKind::Sync,
        };
        let id =
            lock(&self.windows).queues.send(ctx.tid, owner.tid, Envelope::new(hwnd, message, wp, lp, ansi, sk), now)?;
        if !matches!(sk, SendKind::Sync) {
            self.write_record(out, &MessageRecord { kind: rec::QUEUED, extra: id, ..MessageRecord::default() })?;
            return Ok(1);
        }
        let deadline = if kind == sf::TIMEOUT && smto & SMTO_NOTIMEOUTIFNOTHUNG == 0 {
            now.saturating_add(a[5])
        } else {
            u64::MAX
        };
        let block = kind == sf::TIMEOUT && smto & SMTO_BLOCK != 0;
        self.write_record(
            out,
            &MessageRecord {
                kind: rec::PENDING,
                hwnd,
                message: message.into(),
                lparam: deadline,
                flags: u64::from(block),
                extra: id,
                ..MessageRecord::default()
            },
        )?;
        Ok(1)
    }

    /// A send to another process's window (D540): a record for its inbox;
    /// a SendMessage, SendMessageTimeout or SendMessageCallback also gets an
    /// outgoing envelope here that the reply completes, so the sender waits
    /// (and serves its own sent work) as for a send to another thread.
    /// WM_COPYDATA and user32's DDE records carry their data; any other message with pointers is
    /// ERROR_MESSAGE_SYNC_ONLY (D538).
    fn send_foreign(
        &self,
        region: &std::sync::Arc<nt_layer::family::Family>,
        a: [u64; 12],
        kind: u64,
        smto: u64,
        ansi: bool,
    ) -> Result<u64> {
        const WM_COPYDATA: u32 = 0x4A;
        let (hwnd, message, wp, lp, out) = (a[0], a[1] as u32, a[2], a[3], a[8]);
        let ctx = self.window_ctx();
        let now = self.now_ms();
        let (i, g) = model::hwnd_parts(hwnd).ok_or(Error::Win(1400))?;
        if has_system_pointer(message) && message != WM_COPYDATA {
            self.log(&format!("message {message:#x} to another process's window: not marshaled (D538)"));
            return Err(Error::Win(SYNC_ONLY));
        }
        // WM_COPYDATA: dwData goes as the record's lParam, the bytes through
        // the region's data pool. user32's DDE messages and WinEvents too
        // (D1316).
        let data = if matches!(message, WM_COPYDATA | private::DDE | private::WIN_EVENT) && lp != 0 {
            let mut head = vec![0u8; CopyDataStruct::SIZE];
            if self.is_wow64() {
                let x86 = model::bytes(&*self.mem, lp, CopyDataStruct::X86_SIZE)?;
                CopyDataStruct::convert(true, &x86, &mut head, &mut |p| p);
            } else {
                head = model::bytes(&*self.mem, lp, CopyDataStruct::SIZE)?;
            }
            let c = CopyDataStruct::read_from(&head).expect("the structure's bytes");
            let (dw, cb, at) = (c.data, c.cb_data as usize, c.lp_data);
            if cb > nt_layer::family::DATA_SLOT_SIZE {
                return Err(Error::Win(87));
            }
            let bytes = if cb > 0 { model::bytes(&*self.mem, at, cb)? } else { Vec::new() };
            Some((dw, bytes))
        } else {
            None
        };
        let lparam = data.as_ref().map_or(lp, |(dw, _)| *dw);
        let bytes = data.as_ref().map(|(_, b)| &b[..]);
        // The reply comes to this process's inbox.
        self.start_inbox();
        if kind == sf::NOTIFY {
            region.send_to_window(i as u32, g, message, wp, lparam, 0, ctx.tid, true, bytes)?;
            self.write_record(out, &MessageRecord { kind: rec::QUEUED, ..MessageRecord::default() })?;
            return Ok(1);
        }
        let sk = if kind == sf::CALLBACK { SendKind::Callback { proc: a[6], data: a[7] } } else { SendKind::Sync };
        let id = lock(&self.windows).queues.outgoing(ctx.tid, Envelope::new(hwnd, message, wp, lp, ansi, sk));
        match region.send_to_window(i as u32, g, message, wp, lparam, id, ctx.tid, false, bytes) {
            // A withdrawal names the record (D548).
            Ok((r, seq)) => lock(&self.windows).queues.set_remote(id, r, seq),
            Err(e) => {
                lock(&self.windows).queues.abandon(id);
                return Err(Error::Win(e));
            }
        }
        if kind == sf::CALLBACK {
            self.write_record(out, &MessageRecord { kind: rec::QUEUED, extra: id, ..MessageRecord::default() })?;
            return Ok(1);
        }
        let deadline = if kind == sf::TIMEOUT && smto & SMTO_NOTIMEOUTIFNOTHUNG == 0 {
            now.saturating_add(a[5])
        } else {
            u64::MAX
        };
        let block = kind == sf::TIMEOUT && smto & SMTO_BLOCK != 0;
        self.write_record(
            out,
            &MessageRecord {
                kind: rec::PENDING,
                hwnd,
                message: message.into(),
                lparam: deadline,
                flags: u64::from(block),
                extra: id,
                ..MessageRecord::default()
            },
        )?;
        Ok(1)
    }

    /// A sender waits: `[id, deadline, block, record*, served id, its
    /// result]`. Sent work to this thread is handed out meanwhile (unless
    /// SMTO_BLOCK).
    fn send_wait(&self, a: [u64; 12]) -> Result<u64> {
        let (id, deadline, block, out) = (a[0], a[1], a[2] != 0, a[3]);
        let ctx = self.window_ctx();
        self.receipt(ctx.tid, a[4], a[5]);
        // As in `next`: the last wait's queue is disarmed in this round's
        // locked step (D600).
        let mut armed = false;
        loop {
            self.native_events();
            let now = self.now_ms();
            let mut src = None;
            let step = {
                let mut ui = lock(&self.windows);
                let Desktop { windows, queues, display, .. } = &mut *ui;
                if std::mem::take(&mut armed) {
                    queues.disarm(ctx.tid);
                }
                if let Some(r) = queues.take_reply(id) {
                    Some(MessageRecord { kind: rec::DONE, extra: r, ..MessageRecord::default() })
                } else {
                    let next = if block {
                        Next::Empty
                    } else {
                        queues.next(ctx.tid, Filter::default(), true, qs::SENDMESSAGE, now, &(), &|h| {
                            windows.get(h).is_ok()
                        })
                    };
                    match next {
                        // A hook call (D442): user32 serves it itself.
                        Next::Sent(sid, e) if e.hwnd == 0 => {
                            let f = if e.ansi { rec::FLAG_ANSI_SOURCE } else { 0 } | rec::FLAG_UNICODE;
                            Some(MessageRecord {
                                kind: rec::SENT,
                                message: e.message.into(),
                                wparam: e.wparam,
                                lparam: e.lparam,
                                flags: f,
                                extra: sid,
                                ..MessageRecord::default()
                            })
                        }
                        Next::Sent(sid, e) => match windows.get(e.hwnd) {
                            Ok(w) => {
                                let f = proc_flags(w.unicode)
                                    | crate::geometry::same_dpi_flag(display, w, ctx.tid)
                                    | if e.ansi { rec::FLAG_ANSI_SOURCE } else { 0 };
                                Some(MessageRecord {
                                    kind: rec::SENT,
                                    hwnd: e.hwnd,
                                    message: e.message.into(),
                                    wparam: e.wparam,
                                    lparam: e.lparam,
                                    proc: w.proc,
                                    flags: f,
                                    extra: sid,
                                })
                            }
                            Err(_) => {
                                queues.received(ctx.tid, sid, 0, now);
                                continue;
                            }
                        },
                        Next::Callback(c) => Some(MessageRecord {
                            kind: rec::CALLBACK,
                            hwnd: c.hwnd,
                            message: c.message.into(),
                            lparam: c.result,
                            proc: c.proc,
                            extra: c.data,
                            ..MessageRecord::default()
                        }),
                        _ if now >= deadline => {
                            let remote = queues.is_outgoing(id).then(|| queues.remote(id)).flatten();
                            match queues.abandon(id) {
                                Some(r) => {
                                    Some(MessageRecord { kind: rec::DONE, extra: r, ..MessageRecord::default() })
                                }
                                None => {
                                    // Another process's window: its record
                                    // is withdrawn too (D540, D548).
                                    if let (Some((r, seq)), Some(region)) = (remote, &windows.region) {
                                        region.withdraw(r, seq, id);
                                    }
                                    self.write_record(
                                        out,
                                        &MessageRecord { kind: rec::DONE, ..MessageRecord::default() },
                                    )?;
                                    return Err(Error::Win(TIMEOUT));
                                }
                            }
                        }
                        _ => {
                            queues.arm(ctx.tid, Wake::Reply { id, block }, now, false);
                            src = queues.source(ctx.tid).cloned();
                            None
                        }
                    }
                }
            };
            if let Some(r) = step {
                self.write_record(out, &r)?;
                return Ok(1);
            }
            let left = (deadline != u64::MAX).then(|| deadline.saturating_sub(now));
            let Some(src) = src else {
                lock(&self.windows).queues.disarm(ctx.tid);
                return Err(Error::Win(1400));
            };
            let r = self.queue_wait(ctx.tid, &src, left);
            if r.is_err() {
                lock(&self.windows).queues.disarm(ctx.tid);
            }
            r?;
            armed = true;
        }
    }

    /// MsgWaitForMultipleObjectsEx: `[count, handles*, timeout, mask,
    /// flags]`; the value is the NT status of the wait (D331). The queue is
    /// looked at before the objects (run r1, msgwait-event-and-input: new
    /// input wins over a signalled event, and over a queued APC).
    fn msg_wait(&self, a: [u64; 12]) -> Result<u64> {
        let (count, at, ms, mask, flags) = (a[0] as u32, a[1], a[2] as u32, a[3] as u32, a[4] as u32);
        if flags & !7 != 0 || count > 63 {
            return Err(Error::Win(87));
        }
        let mut handles = Vec::with_capacity(count as usize);
        let list = GuestPtr::<u64>::new(at);
        for i in 0..count as usize {
            let h = self.mem.read_pod(list.add(i)).map_err(|_| 998u32)?;
            // The pseudo-handles are refused (run r1, msgwait-current-process).
            if h == u64::MAX || h == u64::MAX - 1 {
                return Err(Error::Win(6));
            }
            handles.push(Handle(h));
        }
        let (all, alertable, available) = (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0);
        let mask = mask & qs::VALID;
        let ctx = self.window_ctx();
        self.ensure_queue(ctx.tid);
        let Some(gateway) = self.in_process.clone() else { return Err(Error::Win(50)) };
        let start = self.now_ms();
        let deadline = (ms != u32::MAX).then(|| start + u64::from(ms));
        loop {
            self.native_events();
            let now = self.now_ms();
            let (ready, src, timer) = {
                let mut ui = lock(&self.windows);
                let Desktop { windows, queues, .. } = &mut *ui;
                let paint = !windows.needs_paint(ctx.tid).is_empty();
                let ready = queues.arm(ctx.tid, Wake::Input { mask, available }, now, paint);
                let src = queues.source(ctx.tid).cloned().expect("own queue");
                if all && ready {
                    src.notify();
                }
                let timer = if mask & qs::TIMER != 0 { queues.next_timer(ctx.tid, now) } else { None };
                (ready, src, timer)
            };
            if ready && !all {
                lock(&self.windows).queues.disarm(ctx.tid);
                return Ok(u64::from(nt_types::sync::STATUS_WAIT_0 + count));
            }
            let left = deadline.map(|d| d.saturating_sub(now));
            let round = match (left, timer) {
                (Some(l), Some(t)) => Some(l.min(t)),
                (l, t) => l.or(t),
            };
            let nt_timeout = round.map(|ms| -((ms as i64) * 10_000));
            let wait = gateway.with_nt_layer(|nt| {
                nt.serves(ctx.tid).then(|| nt.message_wait(&ctx, &handles, all, alertable, nt_timeout))
            });
            let mut wait = match wait {
                None => return Err(Error::Terminal(completion(Completion::Park))),
                Some(Err(s)) => {
                    lock(&self.windows).queues.disarm(ctx.tid);
                    return Ok(u64::from(s.to_raw()));
                }
                Some(Ok(w)) => w,
            };
            wait.add_ready(&src).map_err(|_| 87u32)?;
            let r = blocked(|| wait.run());
            lock(&self.windows).queues.disarm(ctx.tid);
            let s = match r {
                None => return Err(Error::Terminal(completion(Completion::Park))),
                Some(nt_abi::NtReply::Status(s)) => s,
                Some(_) => return Err(Error::Win(87)),
            };
            if s == NtStatus::TIMEOUT {
                if deadline.is_some_and(|d| self.now_ms() >= d) {
                    return Ok(u64::from(s.to_raw()));
                }
                continue;
            }
            if s == NtStatus::ALERTED {
                return Ok(match self.alerted() {
                    GateResult::Return(raw) => u64::from(raw),
                    other => return Err(Error::Terminal(other)),
                });
            }
            return Ok(u64::from(s.to_raw()));
        }
    }

    // ------------------------------------------------------------ the bridge

    fn window_call(&self, operation: u32, a: [u64; 12]) -> Result<u64> {
        // kernelbase's power operation does not make the thread a GUI
        // thread (D436).
        if let Some(r) = self.power_call(operation, a) {
            return r.map_err(Error::Win);
        }
        // Nor does sensapi's network operation (D737).
        if let Some(r) = self.network_call(operation, a) {
            return r.map_err(Error::Win);
        }
        // Nor do kernel32's atom functions (D862).
        if let Some(r) = self.atom_call(operation, a) {
            return r.map_err(Error::Win);
        }
        // Nor does usp10's (D752).
        if let Some(r) = self.uniscribe_call(operation, a) {
            return r.map_err(Error::Win);
        }
        // Nor does xinput1_4's gamepad operation (D454).
        if let Some(r) = self.gamepad_call(operation, a) {
            return r.map_err(Error::Win);
        }
        // Nor do dinput8's and dinput's (D463).
        if let Some(r) = self.dinput_call(operation, a) {
            return r.map_err(Error::Win);
        }
        // Nor do the audio DLLs' (D469).
        if let Some(r) = self.audio_call(operation, a) {
            return r.map_err(Error::Win);
        }
        // Nor does xaudio2_9's (D550); a guest exit inside one of its
        // callbacks ends the gate call.
        if let Some(r) = self.xaudio2_call(operation, a) {
            return r.map_err(Error::Terminal);
        }
        // Nor does gdi32's D3DKMT adapter operation (D849).
        if operation == op::ADAPTER {
            self.display_ready();
            return self.adapter(a).map_err(Error::Win);
        }
        // Nor does gdi32's SwapBuffers (D1089).
        if operation == op::PACE_SWAP {
            return Ok(if a[1] == op::swap::KIND { self.dc_kind(a[0]) } else { self.pace_swap(a[0], a[1]).into() });
        }
        let ctx = self.window_ctx();
        // IsGUIThread asks before the call makes it one (D1314).
        if operation == op::MESSAGE_INFO && a[0] == 4 && a[1] == 0 {
            return Ok(u64::from(lock(&self.windows).queues.has(ctx.tid)));
        }
        // A thread's first user32 call gives it its queue, as Windows makes a
        // thread a GUI thread at its first win32k call (run r2,
        // com-left-*-thread-message: a thread message to the caller itself).
        self.ensure_queue(ctx.tid);
        // Text input follows the focus window's context (D418), and the
        // pointer's confinement the clip and the focus (D432): both looked
        // at under one lock, then sent in that order (D600).
        let text = matches!(operation, op::GET | op::PEEK | op::FOCUS | op::CURSOR | op::IMM);
        let pointer = matches!(operation, op::GET | op::PEEK | op::FOCUS | op::CURSOR);
        if text || pointer {
            let (text, pointer) = {
                let mut ui = lock(&self.windows);
                let t = if text { crate::imm::text_input_plan(&mut ui) } else { None };
                // Skipped while nothing it reads changed: a message loop
                // peeks far more often than its state changes.
                (t, if pointer { crate::mouse::pointer_plan_if_changed(&mut ui) } else { None })
            };
            if let Some(plan) = text {
                self.send_text_input(plan);
            }
            if let Some(plan) = pointer {
                self.send_pointer_plan(plan);
            }
        }
        // A thread that retrieves messages has finished its redraw (D426).
        if matches!(operation, op::GET | op::PEEK) {
            self.present_dirty();
        }
        if let Some(r) = self.paint_call(operation, a) {
            return r.map_err(Error::Win);
        }
        if let Some(r) = self.geometry_call(operation, a) {
            return r.map_err(Error::Win);
        }
        if let Some(r) = self.focus_call(operation, a) {
            // Relative mode follows the activation, ShowCursor and SetCursor
            // (D432).
            if matches!(operation, op::FOCUS | op::CURSOR) {
                self.sync_pointer();
            }
            return r.map_err(Error::Win);
        }
        if let Some(r) = self.keyboard_call(operation, a) {
            return r.map_err(Error::Win);
        }
        if let Some(r) = self.mouse_call(operation, a) {
            return r.map_err(Error::Win);
        }
        if let Some(r) = self.hook_call(operation, a) {
            return r.map_err(Error::Win);
        }
        if let Some(r) = self.shape_call(operation, a) {
            return r.map_err(Error::Win);
        }
        match operation {
            op::REGISTER => {
                let mut class = model::Class::read(&*self.mem, a[0], ctx.pid)?;
                class.unicode = a[1] & 1 == 0;
                // user32's system classes (D371, D386): no instance.
                class.system = a[1] & 2 != 0;
                if class.system {
                    class.instance = 0;
                } else if class.instance == 0 {
                    class.instance = lock(&self.modules).loaded().first().map_or(0, |m| m.base);
                }
                let mut ui = lock(&self.windows);
                // A class with an icon and no small icon gets one made from
                // it (M9 Task 26, D369; run r3 icon-class-iconsm other).
                if class.small_icon == 0
                    && let Ok(img) = ui.cursors.get(class.icon)
                {
                    let small = img.scaled(16, 16);
                    class.small_icon = ui.cursors.create(small, false).unwrap_or(0);
                }
                Ok(u64::from(ui.windows.register(class)?))
            }
            op::UNREGISTER => {
                let mut ui = lock(&self.windows);
                let atom = ui.windows.find(&*self.mem, a[0], a[1], ctx.pid)?;
                ui.windows.unregister(atom, ctx.pid)?;
                Ok(1)
            }
            op::CREATE => self.create_window(a),
            op::CREATE_DONE => self.create_done(a[0], a[1] != 0),
            op::DESTROY => {
                let r = self.destroy_begin(a[0]);
                // The window's destruction ends relative mode (D432).
                self.sync_pointer();
                r
            }
            op::DESTROY_DONE => {
                lock(&self.windows).windows.owned(a[0], ctx)?;
                self.rollback_window(a[0]);
                self.sync_pointer();
                Ok(1)
            }
            op::SHOW => self.show_window(a[0], a[1]),
            op::POST => {
                let (hwnd, message) = (a[0], a[1] as u32);
                // user32's own copy of a list box's path may be posted (D1315).
                let copied = controls::pointers::is_directory(message) && a[4] == 1;
                if sync_only(message) && !copied {
                    return Err(Error::Win(SYNC_ONLY));
                }
                let now = self.now_ms();
                let mut m =
                    Message { hwnd, message, wparam: a[2], lparam: a[3], time: now as u32, ..Message::default() };
                // The cursor's point when it was posted (D429, r1 `posted-pt`).
                (m.x, m.y) = {
                    let ui = lock(&self.windows);
                    crate::mouse::view_point(&ui, ctx.tid, ui.mouse.x, ui.mouse.y)
                };
                if hwnd == 0 {
                    self.ensure_queue(ctx.tid);
                    lock(&self.windows).queues.post(ctx.tid, m, now)?;
                    return Ok(1);
                }
                let mut ui = lock(&self.windows);
                if hwnd == HWND_BROADCAST {
                    for (h, owner) in ui.windows.all_windows() {
                        let _ = ui.queues.post(owner.tid, Message { hwnd: h, ..m.clone() }, now);
                    }
                    // And every other process's top-level window (D539).
                    if let Some(region) = ui.windows.region.clone() {
                        for f in ui.windows.foreign_top_level() {
                            if let Some((i, g)) = model::hwnd_parts(f.hwnd) {
                                let _ = region.post_to_window(i as u32, g, message, a[2], a[3]);
                            }
                        }
                    }
                    return Ok(1);
                }
                // Another process's window: a record for its inbox (D539).
                if ui.windows.is_foreign(hwnd)
                    && let (Some(region), Some((i, g))) = (ui.windows.region.clone(), model::hwnd_parts(hwnd))
                {
                    region.post_to_window(i as u32, g, message, a[2], a[3])?;
                    return Ok(1);
                }
                let owner = ui.windows.get(hwnd)?.owner;
                ui.queues.post(owner.tid, m, now)?;
                Ok(1)
            }
            op::POST_THREAD => {
                let (tid, message) = (a[0] as u32, a[1] as u32);
                if sync_only(message) {
                    return Err(Error::Win(SYNC_ONLY));
                }
                let now = self.now_ms();
                let mut m = Message { message, wparam: a[2], lparam: a[3], time: now as u32, ..Message::default() };
                (m.x, m.y) = {
                    let ui = lock(&self.windows);
                    crate::mouse::view_point(&ui, ctx.tid, ui.mouse.x, ui.mouse.y)
                };
                // A thread with no queue (run r1, send-post-thread-noqueue)
                // and an unknown one: ERROR_INVALID_THREAD_ID.
                lock(&self.windows).queues.post(tid, m, now).map_err(|e| if e == 1400 { INVALID_THREAD } else { e })?;
                Ok(1)
            }
            op::QUIT => {
                self.ensure_queue(ctx.tid);
                let now = self.now_ms();
                lock(&self.windows).queues.quit(ctx.tid, a[0] as u32, now);
                Ok(0)
            }
            op::PEEK => self.next(a, false),
            op::GET => self.next(a, true),
            op::DISPATCH => {
                let (hwnd, message, wp, lp) = (a[0], a[1] as u32, a[2], a[3]);
                let ui = lock(&self.windows);
                // A WM_TIMER's procedure is called only for a timer that
                // has it (run r1, timer-forged-*); a thread timer's too.
                if message == WM_TIMER && lp != 0 {
                    let tid = if hwnd == 0 { ctx.tid } else { ui.windows.get(hwnd).map_or(0, |w| w.owner.tid) };
                    let ok = ui.queues.timer_proc(tid, hwnd, wp, lp);
                    drop(ui);
                    let kind = if ok { rec::TIMER } else { rec::EMPTY };
                    self.write_record(
                        a[4],
                        &MessageRecord {
                            kind,
                            hwnd,
                            message: message.into(),
                            wparam: wp,
                            lparam: lp,
                            proc: lp,
                            ..MessageRecord::default()
                        },
                    )?;
                    return Ok(0);
                }
                if hwnd == 0 {
                    drop(ui);
                    self.write_record(a[4], &MessageRecord { kind: rec::EMPTY, ..MessageRecord::default() })?;
                    return Ok(0);
                }
                let w = ui.windows.get(hwnd)?;
                if w.owner != ctx {
                    return Err(Error::Win(model::ACCESS));
                }
                let flags = proc_flags(w.unicode) | crate::geometry::same_dpi_flag(&ui.display, w, ctx.tid);
                let proc = w.proc;
                drop(ui);
                self.write_record(
                    a[4],
                    &MessageRecord {
                        kind: rec::LOCAL,
                        hwnd,
                        message: message.into(),
                        wparam: wp,
                        lparam: lp,
                        proc,
                        flags,
                        ..MessageRecord::default()
                    },
                )?;
                Ok(1)
            }
            op::PROC => {
                let ui = lock(&self.windows);
                let w = ui.windows.get(a[0])?;
                let (proc, unicode) = (w.proc, w.unicode);
                drop(ui);
                self.write_record(
                    a[1],
                    &MessageRecord {
                        kind: rec::LOCAL,
                        hwnd: a[0],
                        proc,
                        flags: proc_flags(unicode),
                        ..MessageRecord::default()
                    },
                )?;
                Ok(1)
            }
            op::DEFAULT => {
                let message = a[1] as u32;
                match message {
                    WM_NCCREATE => Ok(1),
                    // DefWindowProc's WM_PAINT is BeginPaint and EndPaint in
                    // user32 (Task 23 run r1, paint-validated).
                    WM_PAINT => Ok(0),
                    WM_ERASEBKGND => Ok(self.default_erase(a[0], a[2])),
                    _ => Ok(0),
                }
            }
            op::SEND => self.send(a),
            op::SEND_WAIT => self.send_wait(a),
            op::RECEIVED => {
                let now = self.now_ms();
                lock(&self.windows).queues.received(ctx.tid, a[0], a[1], now);
                // A low-level hook call answered: its input goes on (D442).
                self.release_held();
                Ok(0)
            }
            op::REPLY => {
                let now = self.now_ms();
                Ok(u64::from(lock(&self.windows).queues.reply(ctx.tid, a[0], now)))
            }
            op::IN_SEND => Ok(u64::from(lock(&self.windows).queues.in_send(ctx.tid))),
            op::MSGWAIT => self.msg_wait(a),
            op::QUEUE_STATUS => {
                let flags = a[0] as u32;
                if flags & !qs::VALID != 0 {
                    return Err(Error::Win(INVALID_FLAGS));
                }
                self.ensure_queue(ctx.tid);
                self.native_events();
                let now = self.now_ms();
                let mut ui = lock(&self.windows);
                let paint = !ui.windows.needs_paint(ctx.tid).is_empty();
                Ok(u64::from(ui.queues.status(ctx.tid, flags, now, paint)))
            }
            op::INPUT_STATE => {
                // New key or mouse-button input (D406: run r1
                // `si-inputstate` answers 0 once GetQueueStatus took it).
                self.ensure_queue(ctx.tid);
                self.native_events();
                let now = self.now_ms();
                let input = qs::KEY | qs::MOUSEBUTTON;
                Ok(u64::from(lock(&self.windows).queues.new_bits(ctx.tid, now) & input != 0))
            }
            op::SET_TIMER => {
                let (hwnd, id, elapse, proc) = (a[0], a[1], a[2] as u32, a[3]);
                let tid = if hwnd == 0 { ctx.tid } else { lock(&self.windows).windows.get(hwnd)?.owner.tid };
                self.ensure_queue(tid);
                let now = self.now_ms();
                let got = lock(&self.windows).queues.set_timer(tid, hwnd, id, elapse, proc, now).ok_or(1400u32)?;
                // A window timer returns its id, 1 for id 0 (run r1, timer-set-zero-id).
                Ok(if hwnd != 0 && got == 0 { 1 } else { got })
            }
            op::KILL_TIMER => {
                let (hwnd, id) = (a[0], a[1]);
                let mut ui = lock(&self.windows);
                let tid = if hwnd == 0 { ctx.tid } else { ui.windows.get(hwnd)?.owner.tid };
                Ok(u64::from(ui.queues.kill_timer(tid, hwnd, id)))
            }
            op::MESSAGE_INFO if a[0] == 3 => {
                // SetMessageExtraInfo (D1314).
                self.ensure_queue(ctx.tid);
                Ok(lock(&self.windows).queues.set_extra(ctx.tid, a[1]))
            }
            op::MESSAGE_INFO if a[0] == 5 => {
                let now = self.now_ms();
                Ok(u64::from(lock(&self.windows).queues.hung(a[1] as u32, now)))
            }
            op::MESSAGE_INFO if a[0] == 8 => {
                // RegisterPowerSettingNotification's first notification
                // (D1314).
                let now = self.now_ms();
                let mut ui = lock(&self.windows);
                ui.windows.get(a[1])?;
                crate::geometry::queue_private(&mut ui, a[1], op::private::POWER, a[2], 0, now);
                Ok(1)
            }
            op::MESSAGE_INFO => {
                let ui = lock(&self.windows);
                let Some(q) = ui.queues.queue(ctx.tid) else { return Ok(0) };
                Ok(match a[0] {
                    0 => u64::from(q.last.time),
                    1 => u64::from((q.last.x as u32 & 0xffff) | ((q.last.y as u32 & 0xffff) << 16)),
                    // GetMessageExtraInfo (M9 Task 28, D429).
                    2 => q.last.extra,
                    // IsGUIThread(TRUE), GetCurrentInputMessageSource and
                    // GetSendMessageReceiver (D1314).
                    4 => 1,
                    6 => {
                        let (device, origin) = ui.queues.input_source(ctx.tid);
                        u64::from(device) | u64::from(origin) << 32
                    }
                    7 => ui.queues.send_receiver(a[1] as u32),
                    _ => 0,
                })
            }
            op::IS_UNICODE => {
                let ui = lock(&self.windows);
                // Another process's too (D1316).
                Ok(u64::from(match ui.windows.get(a[0]) {
                    Ok(w) => w.unicode,
                    Err(_) => ui.windows.foreign(a[0]).is_some_and(|f| f.unicode),
                }))
            }
            op::CALL_PROC => match lock(&self.windows).windows.resolve_proc(a[0]) {
                Some((proc, unicode)) => {
                    self.write_record(
                        a[1],
                        &MessageRecord {
                            kind: rec::LOCAL,
                            proc,
                            flags: proc_flags(unicode),
                            ..MessageRecord::default()
                        },
                    )?;
                    Ok(1)
                }
                None => {
                    self.write_record(
                        a[1],
                        &MessageRecord { kind: rec::EMPTY, proc: a[0], ..MessageRecord::default() },
                    )?;
                    Ok(0)
                }
            },
            op::TIMER_PROC => {
                let ui = lock(&self.windows);
                let tid = if a[0] == 0 { ctx.tid } else { ui.windows.get(a[0]).map_or(0, |w| w.owner.tid) };
                Ok(u64::from(ui.queues.timer_proc(tid, a[0], a[1], a[2])))
            }
            op::QUEUE => {
                self.ensure_queue(ctx.tid);
                Ok(1)
            }
            op::LONG | op::CLASS_LONG => {
                let index = a[1] as i32;
                // The desktop window's style (run r2, desktop-style).
                if a[0] == crate::geometry::DESKTOP_HWND && operation == op::LONG && a[2] == 0 {
                    return Ok(if index == -16 { 0x9600_0000 } else { 0 });
                }
                // Extra bytes also by 2 (SetWindowWord's) and 6 (the
                // dialog manager's private bytes after DWLP_USER, D397).
                let width = match a[4] {
                    4 => 4,
                    2 | 6 if index >= 0 => a[4] as usize,
                    _ => 8,
                };
                let want_unicode = a[5] == 0;
                let mut ui = lock(&self.windows);
                if a[2] != 0 {
                    if operation == op::CLASS_LONG {
                        // SetClassLong(Ptr)W/A (M9 Task 04 follow-up, D344).
                        if a[0] == crate::geometry::DESKTOP_HWND {
                            return Err(Error::Win(model::ACCESS));
                        }
                        if index == -24 {
                            // As GWLP_WNDPROC: a procedure handle resolves;
                            // a procedure takes the setter's character set.
                            if width == 4 {
                                return Err(Error::Win(model::INVALID_INDEX));
                            }
                            let (proc, unicode) = ui.windows.resolve_proc(a[3]).unwrap_or((a[3], want_unicode));
                            let (old, old_unicode) = ui.windows.set_class_proc(a[0], ctx.pid, proc, unicode)?;
                            return Ok(ui.windows.proc_value(old, old_unicode, want_unicode, true));
                        }
                        let image = ui.cursors.get(a[3]).is_ok();
                        let old = ui.windows.set_class_long(a[0], ctx.pid, index, a[3], width, image)?;
                        // GCLP_HICON and GCLP_HICONSM: the toplevels' icons (D375).
                        if index == -14 || index == -34 {
                            drop(ui);
                            self.sync_class_icons(a[0]);
                        }
                        return Ok(old);
                    }
                    if index == -4 {
                        let (proc, unicode) = ui.windows.resolve_proc(a[3]).unwrap_or((a[3], want_unicode));
                        let w = ui.windows.owned(a[0], ctx)?;
                        let (old, old_unicode) = (w.proc, w.unicode);
                        w.proc = proc;
                        w.unicode = unicode;
                        if unicode != old_unicode {
                            ui.windows.publish(a[0]);
                        }
                        return Ok(ui.windows.proc_value(old, old_unicode, want_unicode, false));
                    }
                    // WS_EX_LAYERED set or cleared (D443).
                    let was_hidden = ui.windows.get(a[0]).is_ok_and(|w| w.layered_hidden());
                    let old = ui.windows.set_long(a[0], ctx, index, a[3], width)?;
                    if index == -20 {
                        drop(ui);
                        self.layered_style_changed(a[0], old as u32, was_hidden);
                    }
                    Ok(old)
                } else if operation == op::LONG {
                    if index == -4 {
                        let w = ui.windows.get(a[0])?;
                        let (proc, unicode) = (w.proc, w.unicode);
                        return Ok(ui.windows.proc_value(proc, unicode, want_unicode, false));
                    }
                    Ok(ui.windows.long(a[0], index, width)?)
                } else {
                    if index == -24 {
                        let class = ui.windows.get(a[0])?.class;
                        let c = ui.windows.class(class)?;
                        let (proc, unicode) = (c.proc, c.unicode);
                        return Ok(ui.windows.proc_value(proc, unicode, want_unicode, true));
                    }
                    Ok(ui.windows.class_long(a[0], index, width)?)
                }
            }
            op::QUERY => self.query_window(a[0], a[1]),
            op::ENABLE => {
                let was = lock(&self.windows).windows.enable(a[0], a[1] != 0)?;
                Ok(u64::from(was))
            }
            op::TEXT => self.window_text(a),
            op::SET_PARENT => self.set_parent(a),
            op::TRANSLATE => {
                // TranslateMessage (D407, run r2 `tm-*`): TRUE for every
                // key message, FALSE for any other; the characters come
                // from the calling thread's layout, key state and dead-key
                // state, posted to the message's window.
                let m = Message::read(&*self.mem, a[0])?;
                if !nt_layer::messages::is_key(m.message) {
                    return Ok(0);
                }
                let now = self.now_ms();
                let mut ui = lock(&self.windows);
                let to = ui.windows.get(m.hwnd).map_err(|_| Error::Win(1400))?.owner.tid;
                let keys = ui.input.state(ctx.tid).keys;
                let hkl = ui.keys.layout_of(ctx.tid);
                let keymap = ui.keys.keymap_of(ctx.tid);
                let before = ui.keys.dead_state(ctx.tid, hkl);
                let mut dead = before;
                let lp = m.lparam as u32;
                let sc = u16::from((lp >> 16) as u8) | if lp & (1 << 24) != 0 { keyboard::scan::E0 } else { 0 };
                let text = ui.keys.text_of(to, sc).map(<[u16]>::to_vec);
                // A unit of KEYEVENTF_UNICODE is its character under every
                // layout (D1208; r1 `si-unicode`).
                let packet = match m.message {
                    WM_KEYDOWN | WM_SYSKEYDOWN if m.wparam as u8 == keyboard::layout::VK_PACKET && sc == 0 => {
                        ui.keys.packet(ctx.tid)
                    }
                    _ => None,
                };
                let posts: Vec<(u32, u16, u32)> = match (keymap.unknown(), text) {
                    _ if let Some(unit) = packet => {
                        vec![(if m.message == WM_KEYDOWN { WM_CHAR } else { WM_SYSCHAR }, unit, lp)]
                    }
                    // An unknown layout (D419): SDL's text for the key, else
                    // US's control characters, and US's WM_SYSCHAR.
                    (true, Some(t)) if m.message == WM_KEYDOWN => t.iter().map(|u| (WM_CHAR, *u, lp)).collect(),
                    (unknown, _) => {
                        let p = keyboard::translate::translate(
                            keymap.layout,
                            m.message,
                            m.wparam,
                            m.lparam,
                            &keys.0,
                            &mut dead,
                        );
                        p.as_slice()
                            .iter()
                            .copied()
                            .filter(|&(message, c, _)| {
                                !unknown || message == WM_SYSCHAR || (message == WM_CHAR && (c < 0x20 || c == 0x7F))
                            })
                            .collect()
                    }
                };
                ui.keys.set_dead_state(ctx.tid, hkl, before, dead);
                for &(message, c, lp) in &posts {
                    let p = Message {
                        hwnd: m.hwnd,
                        message,
                        wparam: u64::from(c),
                        lparam: u64::from(lp),
                        time: now as u32,
                        ..Message::default()
                    };
                    ui.queues.post(to, p, now)?;
                }
                Ok(1)
            }
            _ => Err(Error::Win(50)),
        }
    }
    // ------------------------------------------------------------ state and text (D344)

    /// [`op::QUERY`]: IsWindow, IsWindowVisible, IsWindowEnabled,
    /// GetWindowThreadProcessId and GetParent (run r1 of
    /// `m9_wnd_state_probe`). The desktop window is a window, visible and
    /// enabled, with no parent; it belongs to no thread of this process
    /// (Windows': another process's), so its ids are 0 here (D344).
    fn query_window(&self, hwnd: u64, which: u64) -> Result<u64> {
        use nt_types::window::query as q;
        if hwnd == crate::geometry::DESKTOP_HWND {
            return Ok(match which {
                q::IS_WINDOW | q::VISIBLE | q::ENABLED => 1,
                _ => 0,
            });
        }
        let ui = lock(&self.windows);
        // Another process's window: what the prefix's window table holds
        // (D538).
        if let Some(f) = ui.windows.foreign(hwnd) {
            return Ok(match which {
                q::IS_WINDOW | q::ENABLED => 1,
                q::VISIBLE => u64::from(f.visible),
                q::THREAD => u64::from(f.tid),
                q::PROCESS => u64::from(f.pid),
                q::PARENT => f.parent,
                q::CONTROL_ID => 0,
                _ => return Err(Error::Win(87)),
            });
        }
        let w = match ui.windows.get(hwnd) {
            Ok(w) => w,
            // IsWindow leaves the last error alone (run r1 iswindow-*).
            Err(_) if which == q::IS_WINDOW => return Ok(0),
            Err(e) => return Err(Error::Win(e)),
        };
        Ok(match which {
            q::IS_WINDOW => 1,
            // WS_VISIBLE on the window and its ancestors (D366).
            q::VISIBLE => u64::from(ui.windows.visible_tree(hwnd)?),
            q::ENABLED => u64::from(w.style & model::WS_DISABLED == 0),
            q::THREAD => u64::from(w.owner.tid),
            q::PROCESS => u64::from(w.owner.pid),
            // A top-level window that keeps WS_CHILD names the desktop (run
            // r3 own-parent-after-desktop).
            q::PARENT if w.parent == 0 && w.style & model::WS_CHILD != 0 => crate::geometry::DESKTOP_HWND,
            q::PARENT => ui.windows.parent_of(hwnd)?,
            // A child's id is its hMenu; a top-level window has none (run r3
            // own-dlgctrlid-top: 0, no error).
            q::CONTROL_ID => {
                if w.style & model::WS_CHILD != 0 {
                    w.menu
                } else {
                    0
                }
            }
            _ => return Err(Error::Win(87)),
        })
    }

    /// [`op::TEXT`]: DefWindowProc's text (D344). A new text also names the
    /// SDL window, on the platform service's owner thread (D220).
    fn window_text(&self, a: [u64; 12]) -> Result<u64> {
        use nt_types::window::text as t;
        let hwnd = a[0];
        match a[1] {
            // Another process's window is read from the window table and
            // never changed from here (D538).
            t::SET if lock(&self.windows).windows.foreign(hwnd).is_some() => Err(Error::Win(model::ACCESS)),
            t::GET | t::LENGTH if lock(&self.windows).windows.foreign(hwnd).is_some() => {
                let title = lock(&self.windows).windows.foreign(hwnd).map(|f| f.title).unwrap_or_default();
                if a[1] == t::LENGTH {
                    return Ok(title.len() as u64);
                }
                if a[3] == 0 {
                    return Ok(0);
                }
                let n = title.len().min(usize::try_from(a[3] - 1).unwrap_or(usize::MAX));
                let mut b: Vec<u8> = title[..n].iter().flat_map(|u| u.to_le_bytes()).collect();
                b.extend_from_slice(&[0, 0]);
                self.mem.write(a[2], &b).map_err(|_| Error::Win(model::BAD_POINTER))?;
                Ok(n as u64)
            }
            t::SET => {
                let text = model::wide_units(&*self.mem, a[2])?;
                let mut title = String::from_utf16_lossy(&text);
                let mut n = title.len().min(platform::service::MAX_PAYLOAD);
                while !title.is_char_boundary(n) {
                    n -= 1;
                }
                title.truncate(n);
                let top = {
                    let mut ui = lock(&self.windows);
                    let w = ui.windows.get_mut(hwnd)?;
                    w.text = text;
                    let top = w.parent == 0 && !w.message_only;
                    ui.windows.publish(hwnd);
                    top
                };
                // The title is the window's name, not a result: a failure
                // to pass it on is logged, the text is kept. A child has no
                // SDL window (D366), nor has a message-only window (D543).
                if top && let Err(e) = self.native_window(Video::Title { id: hwnd, title }) {
                    self.log(&format!("SDL window title of {hwnd:#x}: {e:?}"));
                }
                Ok(1)
            }
            t::GET => {
                let v = lock(&self.windows).windows.get(hwnd)?.text_for(a[3]);
                if v.is_empty() {
                    return Ok(0);
                }
                let b: Vec<u8> = v.iter().flat_map(|u| u.to_le_bytes()).collect();
                self.mem.write(a[2], &b).map_err(|_| Error::Win(model::BAD_POINTER))?;
                Ok(v.len() as u64 - 1)
            }
            t::LENGTH => Ok(lock(&self.windows).windows.get(hwnd)?.text.len() as u64),
            _ => Err(Error::Win(87)),
        }
    }

    /// [`op::SET_PARENT`] (`[hwnd, parent, out*]`; D344, D366; run r1
    /// setparent-*, r3 own-setparent-*): the previous parent (the desktop
    /// window for a top-level window). A window set to the desktop becomes
    /// a top-level window with an SDL window and keeps WS_CHILD in its
    /// style; a top-level window set to a real parent becomes a child and
    /// loses its SDL window. A parent that is the window or a descendant
    /// of it is ERROR_INVALID_PARAMETER. `out` gets the window's position
    /// in its new parent's client (x, y as i32), for user32's SetWindowPos.
    fn set_parent(&self, a: [u64; 12]) -> Result<u64> {
        use crate::geometry::DESKTOP_HWND;
        let (hwnd, parent, out) = (a[0], a[1], a[2]);
        // The desktop window itself: NULL and no error (run r1).
        if hwnd == DESKTOP_HWND {
            return Ok(0);
        }
        let to_desktop = parent == 0 || parent == DESKTOP_HWND;
        let (was_child, old) = {
            let ui = lock(&self.windows);
            let w = ui.windows.get(hwnd)?;
            if !to_desktop {
                ui.windows.get(parent)?;
                if ui.windows.subtree(hwnd).contains(&parent) {
                    return Err(Error::Win(87));
                }
            }
            (w.parent != 0, if w.parent != 0 { w.parent } else { DESKTOP_HWND })
        };
        match (was_child, to_desktop) {
            (false, true) => return Ok(DESKTOP_HWND),
            (true, true) => {
                let (rect, title, visible, transparent) = {
                    let mut ui = lock(&self.windows);
                    let r = ui.windows.screen_rect(hwnd)?;
                    ui.windows.unlink_child(hwnd)?;
                    // A top-level window clips its siblings (run r3
                    // own-setparent-to-desktop-style 0x44000000).
                    let w = ui.windows.get_mut(hwnd)?;
                    w.style |= nt_layer::windows::WS_CLIPSIBLINGS;
                    // A new SDL window: a layered one gets an alpha channel (D443).
                    w.native = nt_layer::windows::NativeShape {
                        transparent: w.ex_style & nt_layer::windows::WS_EX_LAYERED != 0,
                        ..Default::default()
                    };
                    (r, String::from_utf16_lossy(&w.text), w.visible, w.native.transparent)
                };
                let (lw, lh, cw, ch, high_density) = self.begin_geometry(hwnd, rect);
                self.attach_frame(hwnd, cw.min(16384), ch.min(16384));
                self.native_window(Video::Create {
                    id: hwnd,
                    title,
                    width: lw,
                    height: lh,
                    high_density,
                    transparent,
                })?;
                self.sync_native_shape(hwnd);
                if visible {
                    self.native_window(Video::Show { id: hwnd, visible: true, activate: false })?;
                }
            }
            (false, false) => {
                lock(&self.windows).windows.link_child(parent, hwnd)?;
                let _ = self.native_window(Video::Destroy { id: hwnd });
                self.detach_frame(hwnd);
            }
            (true, false) => {
                let mut ui = lock(&self.windows);
                ui.windows.link_child(parent, hwnd)?;
                ui.windows.get_mut(hwnd)?.geo.reparented = true;
            }
        }
        if out != 0 {
            // D719: the window's top-left, a POINT in user32's local.
            let r = lock(&self.windows).windows.get(hwnd)?.geo.rect;
            let at = nt_types::abi::Point { x: r.left, y: r.top };
            self.mem.write_pod(GuestPtr::new(out), &at).map_err(|_| Error::Win(998))?;
        }
        Ok(old)
    }

    pub(crate) fn window_request(&self, r: nt_abi::window::Request) -> GateResult {
        // Guarded output validation precedes every operation and callback.
        let mut old = [0u8; <WindowResult as Plain>::SIZE];
        if let Err(e) = self.mem.read(r.output.addr(), &mut old) {
            return status(e.into());
        }
        if let Err(e) = self.mem.write(r.output.addr(), &old) {
            return status(e.into());
        }
        let (value, error) = match self.window_call(r.operation, r.args) {
            Ok(v) => (v, 0),
            Err(Error::Win(e)) => (if r.operation == op::GET { u64::MAX } else { 0 }, e),
            Err(Error::Terminal(g)) => return g,
        };
        // A foreground DirectInput device follows the foreground (D463).
        self.dinput_after_window_call();
        match self.mem.write_pod(r.output, &WindowResult { value, error, reserved: 0 }) {
            Ok(()) => status(NtStatus::SUCCESS),
            Err(e) => status(e.into()),
        }
    }
}

#[cfg(test)]
mod geometry_tests {
    use super::*;
    use nt_layer::windows::Class;

    /// A compositor resizing a visible window 100 times: each new size is
    /// geometry work for the window's thread (a private notify send user32
    /// runs as SetWindowPos, D341), the window rectangle growing by the
    /// size the client grew; a size equal to the client's is no work.
    #[test]
    fn compositor_sizes_become_geometry_work() {
        let engine = Engine::new();
        let mut ui = Desktop::default();
        ui.display.known = true;
        ui.display.topology.update(&crate::geometry::stand_in());
        let ctx = CallCtx { pid: 1, tid: 2 };
        ui.queues.create(ctx.tid, engine.ready_source());
        let class = Class {
            pid: 1,
            instance: 1,
            name: "r".into(),
            proc: 1,
            style: 0,
            class_extra: Vec::new(),
            window_extra: 0,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        };
        let atom = ui.windows.register(class).unwrap();
        let hwnd = ui.windows.reserve(atom, ctx, 0x80000000, 0, 0, 40, 30).unwrap();
        {
            let w = ui.windows.get_mut(hwnd).unwrap();
            w.phase = Phase::Live;
            w.visible = true;
            w.geo.context = Some(display::dpi::Context::of(display::dpi::Awareness::Unaware, 96));
        }
        let frames: FrameMap = Default::default();
        let same = post_events(&mut ui, &frames, vec![WindowEvent::Size(hwnd, 40, 30, 40, 30)], 0);
        assert!(same.is_empty());
        for i in 0..100 {
            let (w, h) = if i % 2 == 0 { (60 + i, 45) } else { (30, 20 + i) };
            let errors = post_events(&mut ui, &frames, vec![WindowEvent::Size(hwnd, w, h, w * 2, h * 2)], i as u64);
            assert!(errors.is_empty());
        }
        let mut sizes = 0;
        loop {
            match ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 1000, &ui.windows, &|_| true) {
                Next::Sent(id, e) if e.message == private::SIZE => {
                    let (w, h) = if sizes % 2 == 0 { (60 + sizes, 45) } else { (30, 20 + sizes) };
                    assert_eq!(e.lparam, (w as u64) | ((h as u64) << 32), "the window grows with the client");
                    ui.queues.received(ctx.tid, id, 0, 1000);
                    sizes += 1;
                }
                Next::Empty => break,
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(sizes, 100);
    }

    /// A per-monitor window the compositor shows on another output (the user
    /// dragged it): its record moves onto that monitor first, then its
    /// WM_DPICHANGED work, which still has the old DPI to scale from
    /// (desktop drag run, M9 Task 25).
    #[test]
    fn a_window_on_another_output_moves_then_changes_dpi() {
        use display::Rect as R;
        use display::topology::Output;

        let out = |key: u32, x: i32, w: i32, h: i32, scale: u32, primary: bool| Output {
            key,
            name: format!("O{key}"),
            logical: R::sized(x, 0, w, h),
            usable: R::sized(x, 0, w, h),
            pixels: (w * scale as i32 / 1000, h * scale as i32 / 1000),
            scale_milli: scale,
            refresh_mhz: 60_000,
            primary,
            compositor_primary: false,
            connector: None,
            edid: None,
        };
        let engine = Engine::new();
        let mut ui = Desktop::default();
        ui.display.known = true;
        ui.display.topology.update(&[out(1, 0, 1920, 1080, 2000, true), out(2, 1920, 2400, 1350, 800, false)]);
        let ctx = CallCtx { pid: 1, tid: 2 };
        ui.queues.create(ctx.tid, engine.ready_source());
        let class = Class {
            pid: 1,
            instance: 1,
            name: "d".into(),
            proc: 1,
            style: 0,
            class_extra: Vec::new(),
            window_extra: 0,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        };
        let atom = ui.windows.register(class).unwrap();
        let hwnd = ui.windows.reserve(atom, ctx, 0x00CF0000, 0, 0, 420, 320).unwrap();
        let primary = ui.display.topology.by_key(1).unwrap().handle;
        {
            let w = ui.windows.get_mut(hwnd).unwrap();
            w.phase = Phase::Live;
            w.visible = true;
            w.geo.context = Some(display::dpi::Context::of(display::dpi::Awareness::PerMonitorV2, 96));
            w.geo.rect = R::sized(140, 140, 420, 320);
            w.geo.monitor = primary;
            w.geo.monitor_dpi = 192;
            // Shown and placed: the next output reported is a move (D824).
            w.geo.placed = true;
        }
        let frames: FrameMap = Default::default();
        assert!(post_events(&mut ui, &frames, vec![WindowEvent::Display(hwnd, 2, 800)], 0).is_empty());
        assert_eq!(ui.windows.get(hwnd).unwrap().geo.monitor_dpi, 192, "the old DPI stays for WM_DPICHANGED");
        let mut seen = Vec::new();
        loop {
            match ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 1000, &ui.windows, &|_| true) {
                Next::Sent(id, e) => {
                    seen.push((e.message, e.wparam));
                    ui.queues.received(ctx.tid, id, 0, 1000);
                }
                Next::Empty => break,
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(seen.len(), 2, "{seen:x?}");
        assert_eq!(seen[0].0, private::GEOMETRY, "the record moves first");
        let (x, y) = (seen[0].1 as u32 as i32, (seen[0].1 >> 32) as u32 as i32);
        let (mr, _) = ui
            .display
            .topology
            .rect_of(ui.display.topology.by_key(2).unwrap().handle, display::topology::View::Physical)
            .unwrap();
        assert!(mr.contains(x, y), "onto the new monitor: {x},{y} in {mr:?}");
        assert_eq!(seen[1], (private::DPI_CHANGED, 77));
        // The window has done its WM_DPICHANGED; then its monitor's scale
        // changes (hotplug run: COSMIC rescales an output): one more, once,
        // whether SDL reports the window's display or the list first.
        ui.windows.get_mut(hwnd).unwrap().geo.monitor_dpi = 77;
        ui.windows.get_mut(hwnd).unwrap().geo.dpi_queued = 0;
        let info = |id: u32, x: i32, w: i32, h: i32, scale: u32, primary: bool| platform::video::DisplayInfo {
            id,
            name: format!("O{id}"),
            x,
            y: 0,
            w,
            h,
            usable: [x, 0, w, h],
            pixels: (w * scale as i32 / 1000, h * scale as i32 / 1000),
            scale_milli: scale,
            refresh_mhz: 60_000,
            primary,
            compositor_primary: false,
        };
        let list = vec![info(1, 0, 1920, 1080, 2000, true), info(2, 1920, 1920, 1080, 1000, false)];
        let events = vec![WindowEvent::Displays(list), WindowEvent::Display(hwnd, 2, 1000)];
        assert!(post_events(&mut ui, &frames, events, 2).is_empty());
        let mut dpi = Vec::new();
        loop {
            match ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 1000, &ui.windows, &|_| true) {
                Next::Sent(id, e) => {
                    if e.message == private::DPI_CHANGED {
                        dpi.push(e.wparam);
                    }
                    ui.queues.received(ctx.tid, id, 0, 1000);
                }
                Next::Empty => break,
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(dpi, vec![96]);
    }

    /// Expedition 33 multi-monitor regression: a hidden window's `Display`
    /// event and events while settling after a show must not consume `placed`,
    /// so the compositor's initial output placement on a secondary fractional-
    /// scale monitor stays on the primary without queuing a move or DPI change;
    /// and a fullscreen `Size` configure updates `asked` for pointer mapping.
    #[test]
    fn display_events_before_show_and_while_settling_do_not_consume_placed() {
        use display::Rect as R;
        use display::topology::Output;

        let primary_out = Output {
            key: 3,
            name: "DP-1".into(),
            logical: R::sized(1728, 816, 2560, 1440),
            usable: R::sized(1728, 816, 2560, 1440),
            pixels: (2560, 1440),
            scale_milli: 1000,
            refresh_mhz: 60_000,
            primary: false,
            compositor_primary: true,
            connector: None,
            edid: None,
        };
        let vertical_out = Output {
            key: 4,
            name: "DP-2".into(),
            logical: R::sized(0, 0, 1728, 3072),
            usable: R::sized(0, 0, 1728, 3072),
            pixels: (2160, 3840),
            scale_milli: 1250,
            refresh_mhz: 60_000,
            primary: false,
            compositor_primary: false,
            connector: None,
            edid: None,
        };
        let engine = Engine::new();
        let mut ui = Desktop::default();
        ui.display.known = true;
        ui.display.topology.update(&[vertical_out, primary_out]);
        let ctx = CallCtx { pid: 1, tid: 2 };
        ui.queues.create(ctx.tid, engine.ready_source());
        let class = Class {
            pid: 1,
            instance: 1,
            name: "e33".into(),
            proc: 1,
            style: 0,
            class_extra: Vec::new(),
            window_extra: 0,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        };
        let atom = ui.windows.register(class).unwrap();
        let hwnd = ui.windows.reserve(atom, ctx, 0x8400_0000, 0x40000, 0, 2576, 1479).unwrap();
        let primary = ui.display.topology.by_key(3).unwrap().handle;
        {
            let w = ui.windows.get_mut(hwnd).unwrap();
            w.phase = Phase::Live;
            w.visible = false;
            w.geo.context = Some(display::dpi::Context::of(display::dpi::Awareness::PerMonitorV2, 96));
            w.geo.rect = R::sized(-8, -31, 2576, 1479);
            w.geo.client = R::sized(0, 0, 2576, 1479);
            w.geo.monitor = primary;
            w.geo.monitor_dpi = 96;
            w.geo.asked = (2576, 1479);
        }
        let frames: FrameMap = Default::default();
        // Before show: Display event must not mark `placed`.
        assert!(post_events(&mut ui, &frames, vec![WindowEvent::Display(hwnd, 3, 1250)], 1).is_empty());
        assert!(!ui.windows.get(hwnd).unwrap().geo.placed);
        // After show, while settling: Display event still must not mark `placed`.
        {
            let w = ui.windows.get_mut(hwnd).unwrap();
            w.visible = true;
            w.geo.settling = 8;
        }
        assert!(post_events(&mut ui, &frames, vec![WindowEvent::Display(hwnd, 3, 1000)], 2).is_empty());
        assert!(!ui.windows.get(hwnd).unwrap().geo.placed);
        // Settling finishes, then KWin reports Display 4 as initial placement:
        // stays on primary (Display 3), no move or DPI change queued.
        ui.windows.get_mut(hwnd).unwrap().geo.settling = 0;
        assert!(post_events(&mut ui, &frames, vec![WindowEvent::Display(hwnd, 4, 1000)], 3).is_empty());
        let w = ui.windows.get(hwnd).unwrap();
        assert!(w.geo.placed);
        assert_eq!(w.geo.monitor, primary);
        assert_eq!(w.geo.monitor_dpi, 96);
        assert!(matches!(
            ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 1000, &ui.windows, &|_| true),
            Next::Empty
        ));
        // Fullscreen Size event updates `asked` for pointer mapping without queuing SIZE.
        {
            let w = ui.windows.get_mut(hwnd).unwrap();
            w.geo.fullscreen = true;
            w.geo.asked = (2048, 1152);
        }
        assert!(post_events(&mut ui, &frames, vec![WindowEvent::Size(hwnd, 2560, 1440, 2560, 1440)], 4).is_empty());
        assert_eq!(ui.windows.get(hwnd).unwrap().geo.asked, (2560, 1440));
        assert!(matches!(
            ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 1000, &ui.windows, &|_| true),
            Next::Empty
        ));
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;
    use nt_layer::windows::Class;

    /// A hot key fires from the focused window's key events (D803):
    /// Ctrl+F10 posts WM_HOTKEY (id, then F10 and MOD_CONTROL) to the
    /// window's thread, and F10's key-down is not delivered.
    #[test]
    fn a_hot_key_fires_while_the_window_has_the_focus() {
        let engine = Engine::new();
        let mut ui = Desktop::default();
        let ctx = CallCtx { pid: 1, tid: 2 };
        ui.queues.create(ctx.tid, engine.ready_source());
        let class = Class {
            pid: 1,
            instance: 1,
            name: "k".into(),
            proc: 1,
            style: 0,
            class_extra: Vec::new(),
            window_extra: 0,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        };
        let atom = ui.windows.register(class).unwrap();
        let hwnd = ui.windows.reserve(atom, ctx, 0x10CF_0000, 0, 0, 40, 30).unwrap();
        {
            let w = ui.windows.get_mut(hwnd).unwrap();
            w.phase = Phase::Live;
            w.visible = true;
        }
        let Desktop { windows, input, .. } = &mut ui;
        let (_, p) = input.set_foreground(windows, hwnd, true).unwrap();
        while input.next(p).is_some() {}
        let (_, p) = input.set_focus(windows, ctx.tid, hwnd).unwrap();
        while input.next(p).is_some() {}
        ui.hotkeys.register(2, hwnd, 7, nt_layer::hotkeys::MOD_CONTROL, 0x79, |_| true).unwrap();
        let frames: FrameMap = Default::default();
        // evdev 29 is the left Ctrl, 68 F10.
        let key = |raw: u16, down: bool| WindowEvent::Key {
            id: hwnd,
            raw,
            scancode: 0,
            key: 0,
            mods: 0,
            down,
            repeat: false,
            reset: false,
        };
        let errors =
            post_events(&mut ui, &frames, vec![key(29, true), key(68, true), key(68, false), key(29, false)], 9);
        assert!(errors.is_empty(), "{errors:?}");
        let mut got = Vec::new();
        loop {
            match ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 9, &(), &|_| true) {
                Next::Input(m) => {
                    ui.input.key_removed(ctx.tid, &m);
                    got.push((m.hwnd, m.message, m.wparam, m.lparam & 0xFFFF_FFFF));
                }
                Next::Message(m) => got.push((m.hwnd, m.message, m.wparam, m.lparam)),
                _ => break,
            }
        }
        assert!(got.contains(&(hwnd, WM_HOTKEY, 7, 0x0079_0002)), "{got:?}");
        assert!(!got.iter().any(|g| matches!(g.1, 0x100 | 0x104) && g.2 == 0x79), "{got:?}");
        assert!(got.iter().any(|g| g.1 == 0x100 && g.2 == 0x11), "Ctrl's own key-down: {got:?}");
    }

    /// An input method's commit for a window without a context is its
    /// characters; one with a context gets the composition (D418, D419).
    #[test]
    fn a_commit_without_a_context_becomes_characters() {
        let engine = Engine::new();
        let mut ui = Desktop::default();
        let ctx = CallCtx { pid: 1, tid: 2 };
        ui.queues.create(ctx.tid, engine.ready_source());
        let class = Class {
            pid: 1,
            instance: 1,
            name: "k".into(),
            proc: 1,
            style: 0,
            class_extra: Vec::new(),
            window_extra: 0,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        };
        let atom = ui.windows.register(class).unwrap();
        let hwnd = ui.windows.reserve(atom, ctx, 0x10CF_0000, 0, 0, 40, 30).unwrap();
        {
            let w = ui.windows.get_mut(hwnd).unwrap();
            w.phase = Phase::Live;
            w.visible = true;
        }
        let Desktop { windows, input, .. } = &mut ui;
        let (_, p) = input.set_foreground(windows, hwnd, true).unwrap();
        while input.next(p).is_some() {}
        let (_, p) = input.set_focus(windows, ctx.tid, hwnd).unwrap();
        while input.next(p).is_some() {}
        ui.imm.associate(hwnd, 0, false);
        let frames: FrameMap = Default::default();
        let text = |s: &str| WindowEvent::Text { id: hwnd, text: s.into(), from_key: false };
        let errors = post_events(&mut ui, &frames, vec![text("\u{4F60}\u{1F600}")], 4);
        assert!(errors.is_empty(), "{errors:?}");
        let mut got = Vec::new();
        while let Next::Message(m) = ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 4, &(), &|_| true) {
            got.push((m.hwnd, m.message, m.wparam, m.lparam));
        }
        assert_eq!(got, [(hwnd, 0x102, 0x4F60, 1), (hwnd, 0x102, 0xD83D, 1), (hwnd, 0x102, 0xDE00, 1)]);
        assert!(ui.imm.waiting().is_empty());
    }

    /// SDL's key events through `post_events` (M9 Task 27, D406): the
    /// Italian keymap selects its table, AltGr brings the fake Ctrl, SDL's
    /// reset key-ups are dropped, focus loss clears the asynchronous state,
    /// and an unmapped key is logged once.
    #[test]
    fn sdl_key_events_become_key_input() {
        let engine = Engine::new();
        let mut ui = Desktop::default();
        let ctx = CallCtx { pid: 1, tid: 2 };
        ui.queues.create(ctx.tid, engine.ready_source());
        let class = Class {
            pid: 1,
            instance: 1,
            name: "k".into(),
            proc: 1,
            style: 0,
            class_extra: Vec::new(),
            window_extra: 0,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        };
        let atom = ui.windows.register(class).unwrap();
        let hwnd = ui.windows.reserve(atom, ctx, 0x10CF_0000, 0, 0, 40, 30).unwrap();
        {
            let w = ui.windows.get_mut(hwnd).unwrap();
            w.phase = Phase::Live;
            w.visible = true;
        }
        let Desktop { windows, input, .. } = &mut ui;
        let (_, p) = input.set_foreground(windows, hwnd, true).unwrap();
        while input.next(p).is_some() {}
        let (_, p) = input.set_focus(windows, ctx.tid, hwnd).unwrap();
        while input.next(p).is_some() {}
        let frames: FrameMap = Default::default();
        // Italian's keymap as SDL reports it: the letters, and è é [ on the
        // key after P (usage 47), < > on the ISO key.
        let mut map: Vec<(u16, [u32; 3])> = (4u16..=29)
            .map(|u| {
                let c = u32::from(b'a') + u32::from(u - 4);
                (u, [c, c - 0x20, c])
            })
            .collect();
        map.push((47, [0xE8, 0xE9, u32::from(b'[')]));
        map.push((100, [u32::from(b'<'), u32::from(b'>'), u32::from(b'<')]));
        let key = |raw: u16, down: bool| WindowEvent::Key {
            id: hwnd,
            raw,
            scancode: 0,
            key: 0,
            mods: 0,
            down,
            repeat: false,
            reset: false,
        };
        let errors = post_events(
            &mut ui,
            &frames,
            vec![WindowEvent::Keymap(map), key(100, true), key(26, true), key(26, false), key(100, false)],
            9,
        );
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(ui.keys.keymap.layout.name, "it");
        let mut got = Vec::new();
        while let Next::Input(m) = ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 9, &(), &|_| true) {
            ui.input.key_removed(ctx.tid, &m);
            got.push((m.message, m.wparam, m.lparam, m.time));
        }
        assert_eq!(
            got,
            [
                (0x100, 0x11, 0x001D_0001, 9),
                (0x100, 0x12, 0x2138_0001, 9),
                (0x100, 0xBA, 0x201A_0001, 9),
                (0x101, 0xBA, 0xE01A_0001, 9),
                (0x105, 0x11, 0xE01D_0001, 9),
                (0x101, 0x12, 0xC138_0001, 9),
            ]
        );
        // Toggled by the presses, all up now.
        assert_eq!(ui.input.state(ctx.tid).keys.0[0xBA], 0x01);
        // A key held at focus loss: SDL's reset key-up is not delivered,
        // the asynchronous state clears, the thread keeps its key down.
        let reset = WindowEvent::Key {
            id: 0,
            raw: 0,
            scancode: 4,
            key: u32::from(b'a'),
            mods: 0,
            down: false,
            repeat: false,
            reset: true,
        };
        post_events(&mut ui, &frames, vec![key(30, true), WindowEvent::Focus(hwnd, false), reset], 10);
        assert!(ui.input.async_keys.0.iter().all(|b| b & 0x80 == 0));
        // The focus loss's own private work waits; input alone (PM_QS_INPUT).
        let Next::Input(m) = ui.queues.next(ctx.tid, Filter::default(), true, qs::KEY, 10, &(), &|_| true) else {
            panic!("the key-down")
        };
        ui.input.key_removed(ctx.tid, &m);
        assert_eq!(ui.queues.next(ctx.tid, Filter::default(), true, qs::KEY, 10, &(), &|_| true), Next::Empty);
        assert_eq!(ui.input.state(ctx.tid).keys.0[0x41], 0x81);
        // An evdev code without a scan code: logged once.
        assert_eq!(post_events(&mut ui, &frames, vec![key(240, true)], 11).len(), 1);
        assert!(post_events(&mut ui, &frames, vec![key(240, true)], 11).is_empty());
    }

    /// WH_KEYBOARD_LL (D442): a key waits for the installing thread's hook
    /// call, events behind it keep their place, a nonzero answer drops the
    /// key, and its asynchronous state stays untouched until it passes.
    #[test]
    fn low_level_keyboard_hooks_hold_keys_until_they_answer() {
        use nt_layer::hooks::wh;
        let engine = Engine::new();
        let mut ui = Desktop::default();
        let ctx = CallCtx { pid: 1, tid: 2 };
        let hooker = 3;
        ui.queues.create(ctx.tid, engine.ready_source());
        ui.queues.create(hooker, engine.ready_source());
        let class = Class {
            pid: 1,
            instance: 1,
            name: "k".into(),
            proc: 1,
            style: 0,
            class_extra: Vec::new(),
            window_extra: 0,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        };
        let atom = ui.windows.register(class).unwrap();
        let hwnd = ui.windows.reserve(atom, ctx, 0x10CF_0000, 0, 0, 40, 30).unwrap();
        {
            let w = ui.windows.get_mut(hwnd).unwrap();
            w.phase = Phase::Live;
            w.visible = true;
        }
        let Desktop { windows, input, .. } = &mut ui;
        let (_, p) = input.set_foreground(windows, hwnd, true).unwrap();
        while input.next(p).is_some() {}
        let (_, p) = input.set_focus(windows, ctx.tid, hwnd).unwrap();
        while input.next(p).is_some() {}
        let frames: FrameMap = Default::default();
        let key = |raw: u16, down: bool| WindowEvent::Key {
            id: hwnd,
            raw,
            scancode: 0,
            key: 0,
            mods: 0,
            down,
            repeat: false,
            reset: false,
        };
        ui.hooks.install(wh::KEYBOARD_LL, 0x5000, 0, hooker, 0, false).unwrap();
        // A, then a close request behind it.
        let errors = post_events(&mut ui, &frames, vec![key(30, true), WindowEvent::Close(hwnd)], 20);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!ui.input.async_keys.down(0x41), "the hook runs before the asynchronous state");
        assert_eq!(ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 20, &(), &|_| true), Next::Empty);
        // The hook call waits on the installing thread: its KBDLLHOOKSTRUCT.
        let Next::Sent(id, e) = ui.queues.next(hooker, Filter::default(), true, u32::MAX, 20, &(), &|_| true) else {
            panic!("no hook call")
        };
        assert_eq!((e.hwnd, e.message), (0, private::HOOK_LL));
        let l = ui.hooks.low_level_event(e.wparam).unwrap();
        assert_eq!((l.id, l.message, l.len), (wh::KEYBOARD_LL, 0x100, 24));
        assert_eq!(&l.data[..16], &[0x41, 0, 0, 0, 0x1E, 0, 0, 0, 0, 0, 0, 0, 20, 0, 0, 0]);
        // It passes: the key and the WM_CLOSE behind it (a posted message
        // is retrieved before input, run r1 of Task 27's `si-order`).
        ui.queues.received(hooker, id, 0, 21);
        assert!(release_held(&mut ui, 21).is_empty());
        assert!(ui.input.async_keys.down(0x41));
        let Next::Message(m) = ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 21, &(), &|_| true) else {
            panic!("WM_CLOSE")
        };
        assert_eq!(m.message, WM_CLOSE);
        let Next::Input(m) = ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 21, &(), &|_| true) else {
            panic!("the key")
        };
        assert_eq!((m.message, m.wparam), (0x100, 0x41));
        // Blocked: the key-up never reaches the queue.
        post_events(&mut ui, &frames, vec![key(30, false)], 22);
        let Next::Sent(id, _) = ui.queues.next(hooker, Filter::default(), true, u32::MAX, 22, &(), &|_| true) else {
            panic!("no hook call")
        };
        ui.queues.received(hooker, id, 1, 22);
        assert!(release_held(&mut ui, 22).is_empty());
        assert_eq!(ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 22, &(), &|_| true), Next::Empty);
        assert!(ui.input.async_keys.down(0x41), "a blocked key changes nothing");
        // A hook that does not answer in time is removed; the input goes on.
        post_events(&mut ui, &frames, vec![key(48, true)], 30);
        let lines = release_held(&mut ui, 30 + nt_layer::hooks::LOW_LEVEL_TIMEOUT);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(!ui.hooks.any(wh::KEYBOARD_LL));
        let Next::Input(m) = ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 30, &(), &|_| true) else {
            panic!("the key")
        };
        assert_eq!(m.wparam, 0x42);
    }

    /// A close request the compositor makes: WM_CLOSE to a window of the
    /// program's or to a menu (D370), nothing to a tooltip or a combo box's
    /// list whose popup it dismissed. WM_CLOSE would destroy those.
    #[test]
    fn a_dismissed_popup_is_not_a_closed_window() {
        let engine = Engine::new();
        let mut ui = Desktop::default();
        let ctx = CallCtx { pid: 1, tid: 2 };
        ui.queues.create(ctx.tid, engine.ready_source());
        let class = Class {
            pid: 1,
            instance: 1,
            name: "p".into(),
            proc: 1,
            style: 0,
            class_extra: Vec::new(),
            window_extra: 0,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        };
        let atom = ui.windows.register(class).unwrap();
        let mut window = |owner: u64| {
            let h = ui.windows.reserve(atom, ctx, 0x8000_0000, 0, 0, 40, 30).unwrap();
            let w = ui.windows.get_mut(h).unwrap();
            w.phase = Phase::Live;
            (w.geo.popup_of, w.geo.popup_live) = (owner, owner != 0);
            h
        };
        let top = window(0);
        let tip = window(top);
        let frames: FrameMap = Default::default();
        let closed = vec![WindowEvent::Close(tip), WindowEvent::Close(top)];
        assert!(post_events(&mut ui, &frames, closed, 5).is_empty());
        let mut next = || ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 5, &(), &|_| true);
        let Next::Message(m) = next() else { panic!("WM_CLOSE") };
        assert_eq!((m.hwnd, m.message), (top, WM_CLOSE), "not the tip's");
        assert_eq!(next(), Next::Empty);
        assert!(ui.windows.get(tip).unwrap().geo.popup_live, "its native window is still there to be destroyed");
    }

    /// Raw keyboard input (D431): WM_INPUT before each key message (r2
    /// `t-raw-key-a`), the right Ctrl's E0 flag (r1 `t-raw-key-rctrl`),
    /// Pause's E1, and RIDEV_NOLEGACY leaving the key messages out while
    /// the key state follows (r2 `t-raw-key-nolegacy`).
    #[test]
    fn raw_keys_come_before_their_key_messages() {
        use nt_layer::rawinput::{Data, KEYBOARD_DEVICE, RIDEV_NOLEGACY, WM_INPUT};
        let engine = Engine::new();
        let mut ui = Desktop::default();
        let ctx = CallCtx { pid: 1, tid: 2 };
        ui.queues.create(ctx.tid, engine.ready_source());
        let class = Class {
            pid: 1,
            instance: 1,
            name: "r".into(),
            proc: 1,
            style: 0,
            class_extra: Vec::new(),
            window_extra: 0,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        };
        let atom = ui.windows.register(class).unwrap();
        let hwnd = ui.windows.reserve(atom, ctx, 0x10CF_0000, 0, 0, 40, 30).unwrap();
        {
            let w = ui.windows.get_mut(hwnd).unwrap();
            w.phase = Phase::Live;
            w.visible = true;
        }
        let Desktop { windows, input, .. } = &mut ui;
        let (_, p) = input.set_foreground(windows, hwnd, true).unwrap();
        while input.next(p).is_some() {}
        let (_, p) = input.set_focus(windows, ctx.tid, hwnd).unwrap();
        while input.next(p).is_some() {}
        let frames: FrameMap = Default::default();
        let key = |raw: u16, down: bool| WindowEvent::Key {
            id: hwnd,
            raw,
            scancode: 0,
            key: 0,
            mods: 0,
            down,
            repeat: false,
            reset: false,
        };
        let reg = |ui: &mut Desktop, flags: u32| {
            let Desktop { raw, windows, .. } = ui;
            raw.register(&[(1, 6, flags, 0)], &|h| windows.get(h).ok().map(|w| w.owner.tid)).unwrap();
        };
        let drain = |ui: &mut Desktop| {
            let mut out = Vec::new();
            while let Next::Input(m) = ui.queues.next(ctx.tid, Filter::default(), true, u32::MAX, 20, &(), &|_| true) {
                if m.message == WM_INPUT {
                    let r = ui.queues.raw.read(ctx.tid, m.lparam).unwrap();
                    assert_eq!((r.device, m.hwnd), (KEYBOARD_DEVICE, hwnd));
                    let Data::Keyboard { make, flags, vk, message } = r.data else { panic!("a key record") };
                    out.push((WM_INPUT, u64::from(make), u64::from(flags), u64::from(vk), message));
                } else {
                    out.push((m.message, m.wparam, 0, 0, 0));
                }
            }
            out
        };
        reg(&mut ui, 0);
        // A (evdev 30), the right Ctrl (97), Pause (119).
        let events = [(30, true), (30, false), (97, true), (97, false), (119, true), (119, false)];
        post_events(&mut ui, &frames, events.iter().map(|&(k, d)| key(k, d)).collect(), 20);
        assert_eq!(
            drain(&mut ui),
            [
                (WM_INPUT, 0x1E, 0, 0x41, 0x100),
                (0x100, 0x41, 0, 0, 0),
                (WM_INPUT, 0x1E, 1, 0x41, 0x101),
                (0x101, 0x41, 0, 0, 0),
                (WM_INPUT, 0x1D, 2, 0x11, 0x100),
                (0x100, 0x11, 0, 0, 0),
                (WM_INPUT, 0x1D, 3, 0x11, 0x101),
                (0x101, 0x11, 0, 0, 0),
                (WM_INPUT, 0x1D, 4, 0x13, 0x100),
                (0x100, 0x13, 0, 0, 0),
                (WM_INPUT, 0x1D, 5, 0x13, 0x101),
                (0x101, 0x13, 0, 0, 0),
            ]
        );
        // RIDEV_NOLEGACY: B (evdev 48) as raw input only; GetKeyState follows.
        reg(&mut ui, RIDEV_NOLEGACY);
        post_events(&mut ui, &frames, vec![key(48, true)], 20);
        assert_eq!(drain(&mut ui), [(WM_INPUT, 0x30, 0, 0x42, 0x100)]);
        assert_eq!(ui.input.state(ctx.tid).keys.0[0x42] & 0x80, 0x80);
        post_events(&mut ui, &frames, vec![key(48, false)], 20);
        assert_eq!(drain(&mut ui), [(WM_INPUT, 0x30, 1, 0x42, 0x101)]);
        assert_eq!(ui.input.state(ctx.tid).keys.0[0x42] & 0x80, 0);
    }

    /// D809: the compositor's focus loss that comes with the seat's last
    /// keyboard going keeps the process's foreground; a loss alone ends it.
    #[test]
    fn a_keyboard_going_keeps_the_focus() {
        let engine = Engine::new();
        let mut ui = Desktop::default();
        let ctx = CallCtx { pid: 1, tid: 2 };
        ui.queues.create(ctx.tid, engine.ready_source());
        let class = Class {
            pid: 1,
            instance: 1,
            name: "k".into(),
            proc: 1,
            style: 0,
            class_extra: Vec::new(),
            window_extra: 0,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        };
        let atom = ui.windows.register(class).unwrap();
        let hwnd = ui.windows.reserve(atom, ctx, 0x10CF_0000, 0, 0, 40, 30).unwrap();
        {
            let w = ui.windows.get_mut(hwnd).unwrap();
            w.phase = Phase::Live;
            w.visible = true;
        }
        let Desktop { windows, input, .. } = &mut ui;
        let (_, p) = input.set_foreground(windows, hwnd, true).unwrap();
        while input.next(p).is_some() {}
        let frames: FrameMap = Default::default();
        post_events(&mut ui, &frames, vec![WindowEvent::Keyboard(true), WindowEvent::Focus(hwnd, true)], 5);
        assert_eq!(ui.input.native_window, hwnd);
        post_events(&mut ui, &frames, vec![WindowEvent::Focus(hwnd, false), WindowEvent::Keyboard(false)], 6);
        assert_eq!((ui.input.native_window, ui.input.foreground_window()), (hwnd, hwnd));
        assert!(!ui.raw.keyboard);
        // The next keyboard's focus gain finds the window foreground.
        post_events(&mut ui, &frames, vec![WindowEvent::Keyboard(true), WindowEvent::Focus(hwnd, true)], 7);
        assert_eq!((ui.input.native_window, ui.input.foreground_window()), (hwnd, hwnd));
        post_events(&mut ui, &frames, vec![WindowEvent::Focus(hwnd, false)], 8);
        assert_eq!(ui.input.native_window, 0);
    }
}

/// `HWND_MESSAGE`, `(HWND)-3`, as a parent (D543): sign-extended or as its
/// low 32 bits.
pub(crate) fn is_hwnd_message(hwnd: u64) -> bool {
    hwnd == (-3i64) as u64 || hwnd == 0xFFFF_FFFD
}
