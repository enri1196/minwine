//! M9 Task 26 (D367): activation, keyboard focus and capture, the logical
//! Windows state the runtime keeps per process.
//!
//! Each thread has an input state (its active, focus and capture windows);
//! AttachThreadInput merges threads into one shared state. One state of the
//! process is the foreground state. A change is a [`Plan`]: the messages
//! Windows sends for it, in native run r3's order (`m9_focus_probe`, run
//! 44389690549), which user32 sends one at a time, each to its window's
//! thread. The state changes when the plan is made, so the windows'
//! procedures see the new state; a plan of the same state made while
//! another one is being sent ends the older one (its remaining messages
//! would describe a state that no longer holds).

use std::collections::{HashMap, HashSet, VecDeque};

use crate::windows::{Phase, ShowState, WS_CHILD, WS_DISABLED, Windows};

pub const WM_ACTIVATE: u32 = 0x06;
pub const WM_SETFOCUS: u32 = 0x07;
pub const WM_KILLFOCUS: u32 = 0x08;
pub const WM_ACTIVATEAPP: u32 = 0x1C;
pub const WM_NCACTIVATE: u32 = 0x86;
pub const WM_CAPTURECHANGED: u32 = 0x215;
pub const WM_IME_SETCONTEXT: u32 = 0x281;
pub const WM_IME_NOTIFY: u32 = 0x282;
/// WM_IME_SETCONTEXT's lParam: ISC_SHOWUIALL.
pub const ISC_SHOWUIALL: u64 = 0xC000_000F;
pub const IMN_CLOSESTATUSWINDOW: u64 = 1;
pub const IMN_OPENSTATUSWINDOW: u64 = 2;
pub const WA_INACTIVE: u64 = 0;
pub const WA_ACTIVE: u64 = 1;
/// WM_ACTIVATE's WA_CLICKACTIVE (M9 Task 28, r3 `B.act:2,A`).
pub const WA_CLICKACTIVE: u64 = 2;
/// The minimized flag of WM_ACTIVATE's and WM_NCACTIVATE's wParam as run
/// r3 shows it (act-minimize-active-trace: 0x200000).
pub const MINIMIZED: u64 = 0x20_0000;

pub const INVALID_WINDOW: u32 = 1400;
pub const ACCESS_DENIED: u32 = 5;
pub const INVALID_PARAMETER: u32 = 87;

/// One step of a plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Send `msg` to `hwnd` (on its thread).
    Send { hwnd: u64, msg: u32, wp: u64, lp: u64 },
    /// WM_WINDOWPOSCHANGING(SWP_NOSIZE | SWP_NOMOVE) to `hwnd`, its move to
    /// the top ([`Input::raise`]) and WM_WINDOWPOSCHANGED(0x1803) when the
    /// order changed. `nested`: a SetWindowPos of the window is in progress
    /// and moves it itself (run r3 act-show-a-trace, act-swp-top-a-trace).
    ZTop { hwnd: u64, nested: bool },
}

fn send(hwnd: u64, msg: u32, wp: u64, lp: u64) -> Step {
    Step::Send { hwnd, msg, wp, lp }
}

/// A key-state array (M9 Task 27, D406): 0x80 down, 0x01 toggled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyState(pub [u8; 256]);

impl Default for KeyState {
    fn default() -> Self {
        KeyState([0; 256])
    }
}

impl KeyState {
    /// A new input state's array: Windows starts it with the toggle bits of
    /// VK_OEM_ATTN, VK_OEM_AUTO, VK_ATTN and VK_ZOOM set (r2 `ks-initial`:
    /// 0xF0, 0xF3, 0xF6, 0xFB).
    pub fn initial() -> KeyState {
        let mut k = KeyState::default();
        for vk in [0xF0, 0xF3, 0xF6, 0xFB] {
            k.0[vk] = 1;
        }
        k
    }

    /// Is virtual key `vk` down?
    pub fn down(&self, vk: u8) -> bool {
        self.0[usize::from(vk)] & 0x80 != 0
    }

    /// Set the toggle bits of Caps Lock, Num Lock and Scroll Lock from
    /// SDL's lock bits `locks` (D419).
    pub fn set_locks(&mut self, locks: u16) {
        for (vk, bit) in LOCK_KEYS {
            let b = &mut self.0[usize::from(vk)];
            *b = (*b & !1) | u8::from(locks & bit != 0);
        }
    }
}

/// The modifier keys whose down bits follow the focus entry (D427): Shift,
/// Ctrl, Alt, the Windows keys and the left and right keys.
pub const MODIFIER_KEYS: [u8; 11] = [0x10, 0x11, 0x12, 0x5B, 0x5C, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5];

/// The lock keys and SDL's modifier bit of each (D419): VK_CAPITAL with
/// SDL_KMOD_CAPS, VK_NUMLOCK with SDL_KMOD_NUM, VK_SCROLL with
/// SDL_KMOD_SCROLL.
pub const LOCK_KEYS: [(u8, u16); 3] = [(0x14, 0x2000), (0x90, 0x1000), (0x91, 0x8000)];

/// An input state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub active: u64,
    pub focus: u64,
    pub capture: u64,
    /// The state's caret (D369: one per input state).
    pub caret: Option<Caret>,
    /// The window one of its threads moves or sizes (D1314).
    pub move_size: u64,
    /// The state's key state, as the removed key messages left it (D406).
    pub keys: KeyState,
    generation: u64,
}

/// A caret: its window, bitmap (0 solid, 1 grey, or a bitmap), size,
/// position in the window's client and hide count (created hidden).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caret {
    pub hwnd: u64,
    pub bitmap: u64,
    pub width: i32,
    pub height: i32,
    pub x: i32,
    pub y: i32,
    pub hidden: u32,
    /// Inverted on screen now.
    pub drawn: bool,
}

#[derive(Debug)]
struct Plan {
    state: u32,
    generation: u64,
    steps: VecDeque<Step>,
}

/// What SetForegroundWindow did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Foreground {
    /// The window's state is the foreground state now.
    Done,
    /// The process does not hold the native focus: refused (D367's
    /// foreground lock); the window should ask for attention.
    Refused,
}

/// The process's input states.
#[derive(Debug)]
pub struct Input {
    group: HashMap<u32, u32>,
    states: HashMap<u32, State>,
    next_state: u32,
    foreground: Option<u32>,
    /// AttachThreadInput links (from, to).
    links: Vec<(u32, u32)>,
    plans: HashMap<u64, Plan>,
    next_plan: u64,
    /// The process holds the native keyboard focus: assumed at startup,
    /// as Windows lets a program its launcher started take the foreground
    /// (D367).
    pub native: bool,
    /// The toplevel the process last saw or asked the native focus for.
    pub native_window: u64,
    /// One of the process's surfaces has the compositor's keyboard focus
    /// (its last focus event was a gain; M9 Task 26, D403).
    pub keyboard: bool,
    /// GetLastInputInfo's time (D798): the message time of the last key or
    /// pointer event the process's surfaces received; before the first,
    /// the time of the first query.
    pub last_input: Option<u64>,
    /// The thread that blocked the mouse and the keyboard (BlockInput, D1317).
    pub blocked: Option<u32>,
    /// The restriction rows already logged (D376: once per process and kind).
    noted: Vec<String>,
    /// Windows shown without activation, until when (ms) a native focus on
    /// them is the compositor's policy rather than the user's choice.
    quiet: Vec<(u64, u64)>,
    /// The toplevels asked to be focused natively (a raise or an activating
    /// show), oldest first, each with until when (ms) its answer may come.
    /// The compositor answers them in order, late and not always: while a
    /// later one waits, a focus is an answer to an older request, not the
    /// user's choice (M9 Task 26).
    asked: Vec<(u64, u64)>,
    /// The window to take the foreground next, the foreground window gone
    /// with no other window of its state to activate (M9 Task 26).
    handoff: u64,
    /// The process has activated a window once (D367's startup rule).
    started: bool,
    /// The keys the process saw go down and not up while it held the
    /// keyboard (GetAsyncKeyState, D406).
    pub async_keys: KeyState,
    /// The keys that went down since GetAsyncKeyState last asked for them
    /// (D1263).
    pub pressed: HashSet<u8>,
    /// The compositor's locks as last reported, in SDL's bits (D419).
    pub locks: u16,
    /// The activation being made is a click's (M9 Task 28, D430):
    /// WM_ACTIVATE says WA_CLICKACTIVE.
    pub click: bool,
}

impl Default for Input {
    fn default() -> Self {
        Input {
            group: HashMap::new(),
            states: HashMap::new(),
            next_state: 1,
            foreground: None,
            links: Vec::new(),
            plans: HashMap::new(),
            next_plan: 1,
            native: true,
            native_window: 0,
            keyboard: false,
            last_input: None,
            blocked: None,
            noted: Vec::new(),
            quiet: Vec::new(),
            asked: Vec::new(),
            handoff: 0,
            started: false,
            async_keys: KeyState::default(),
            pressed: HashSet::new(),
            locks: 0,
            click: false,
        }
    }
}

fn tid_of(w: &Windows, hwnd: u64) -> u32 {
    w.get(hwnd).map_or(0, |x| x.owner.tid)
}

/// Minimized, or being minimized by the SetWindowPos in progress; a window
/// being restored is not (run r3 act-restore-trace: WM_ACTIVATE(1, 0)).
fn minimized(w: &Windows, hwnd: u64) -> bool {
    w.get(hwnd).is_ok_and(|x| x.geo.pending.and_then(|p| p.state).unwrap_or(x.geo.state) == ShowState::Minimized)
}

impl Input {
    /// The state id of thread `tid`, made at its first need.
    fn sid(&mut self, tid: u32) -> u32 {
        if let Some(s) = self.group.get(&tid) {
            return *s;
        }
        let s = self.next_state;
        self.next_state += 1;
        self.group.insert(tid, s);
        let keys = self.new_keys();
        self.states.insert(s, State { keys, ..State::default() });
        s
    }

    /// A new input state's array: D414's, with the compositor's locks
    /// (D419, r4 `tg-new-thread`, `tg-child`).
    fn new_keys(&self) -> KeyState {
        let mut k = KeyState::initial();
        k.set_locks(self.locks);
        k
    }

    fn st(&mut self, sid: u32) -> &mut State {
        self.states.entry(sid).or_default()
    }

    /// The thread moves or sizes `hwnd`, 0 none any more (D1314).
    pub fn set_move_size(&mut self, tid: u32, hwnd: u64) {
        let sid = self.sid(tid);
        self.st(sid).move_size = hwnd;
    }

    /// Does the thread share its input state with another one (D1314)?
    pub fn attached(&self, tid: u32) -> bool {
        self.group.get(&tid).is_some_and(|s| self.group.values().filter(|x| *x == s).count() > 1)
    }

    /// The foreground input state, empty when no thread of the process has it,
    /// and one of its threads.
    pub fn foreground_state(&self) -> (State, u32) {
        let Some(sid) = self.foreground else { return (State::default(), 0) };
        let state = self.states.get(&sid).cloned().unwrap_or_default();
        let tid = self.group.iter().filter(|(_, s)| **s == sid).map(|(t, _)| *t).min().unwrap_or(0);
        (state, tid)
    }

    /// Thread `tid`'s state (GetActiveWindow, GetFocus, GetCapture).
    pub fn state(&self, tid: u32) -> State {
        self.group
            .get(&tid)
            .and_then(|s| self.states.get(s))
            .cloned()
            .unwrap_or_else(|| State { keys: self.new_keys(), ..State::default() })
    }

    /// Are threads `a` and `b` in one input state?
    pub fn same_state(&self, a: u32, b: u32) -> bool {
        a == b || matches!((self.group.get(&a), self.group.get(&b)), (Some(x), Some(y)) if x == y)
    }

    /// GetForegroundWindow: the foreground state's active window, 0 when no
    /// state of the process is foreground.
    pub fn foreground_window(&self) -> u64 {
        self.foreground.and_then(|s| self.states.get(&s)).map_or(0, |s| s.active)
    }

    /// The foreground state's focus window, 0 for none (D406's routing).
    pub fn foreground_focus(&self) -> u64 {
        self.foreground.and_then(|s| self.states.get(&s)).map_or(0, |s| s.focus)
    }

    /// Is thread `tid`'s state the foreground state?
    pub fn is_foreground(&self, tid: u32) -> bool {
        self.foreground.is_some() && self.group.get(&tid) == self.foreground.as_ref()
    }

    fn plan(&mut self, sid: u32, steps: Vec<Step>) -> u64 {
        if steps.is_empty() {
            return 0;
        }
        // Plans nobody runs (a thread that died between steps) do not pile up.
        if self.plans.len() >= 64
            && let Some(old) = self.plans.keys().min().copied()
        {
            self.plans.remove(&old);
        }
        let generation = self.st(sid).generation;
        let id = self.next_plan;
        self.next_plan += 1;
        self.plans.insert(id, Plan { state: sid, generation, steps: steps.into() });
        id
    }

    /// The next step of plan `id`; `None` when it is done, or ended by a
    /// newer change of its state.
    pub fn next(&mut self, id: u64) -> Option<Step> {
        let p = self.plans.get_mut(&id)?;
        let current = self.states.get(&p.state).map_or(0, |s| s.generation);
        let step = if current == p.generation { p.steps.pop_front() } else { None };
        if step.is_none() || p.steps.is_empty() {
            self.plans.remove(&id);
        }
        step
    }

    /// The focus change from `old` to `new` (D367's order; run r3
    /// act-setfocus-*): WM_KILLFOCUS, the IME context pair, the IME status
    /// window pair when the top-level window changes, WM_SETFOCUS. Between
    /// threads the old window's three messages come first (run r3
    /// thr-attached-setfocus-other-trace).
    fn focus_steps(w: &Windows, old: u64, new: u64, out: &mut Vec<Step>) {
        let old = if old != 0 && w.get(old).is_ok() { old } else { 0 };
        let root = |h: u64| if h == 0 { 0 } else { w.root(h).unwrap_or(h) };
        let notify_old = old != 0 && (new == 0 || root(old) != root(new));
        let notify_new = new != 0 && (old == 0 || root(old) != root(new));
        if old != 0 {
            out.push(send(old, WM_KILLFOCUS, new, 0));
            out.push(send(old, WM_IME_SETCONTEXT, 0, ISC_SHOWUIALL));
        }
        let threads_differ = old != 0 && new != 0 && tid_of(w, old) != tid_of(w, new);
        if threads_differ && notify_old {
            out.push(send(old, WM_IME_NOTIFY, IMN_CLOSESTATUSWINDOW, 0));
        }
        if new != 0 {
            out.push(send(new, WM_IME_SETCONTEXT, 1, ISC_SHOWUIALL));
        }
        if !threads_differ && notify_old {
            out.push(send(old, WM_IME_NOTIFY, IMN_CLOSESTATUSWINDOW, 0));
        }
        if notify_new {
            out.push(send(new, WM_IME_NOTIFY, IMN_OPENSTATUSWINDOW, 0));
        }
        if new != 0 {
            out.push(send(new, WM_SETFOCUS, old, 0));
        }
    }

    /// WM_ACTIVATEAPP(`active`, `other`) to every top-level window of
    /// thread `tid` (run r3 own-destroy-owner-trace), in z-order.
    fn activate_app(w: &Windows, tid: u32, active: bool, other: u32, out: &mut Vec<Step>) {
        for h in w.thread_top_level(tid) {
            out.push(send(h, WM_ACTIVATEAPP, u64::from(active), u64::from(other)));
        }
    }

    /// The activation of `new` (0: none) in state `sid` (D367's order).
    fn activate_in(&mut self, w: &mut Windows, sid: u32, new: u64, nested: bool, out: &mut Vec<Step>) {
        let st = self.st(sid).clone();
        let old = if st.active != 0 && w.get(st.active).is_ok() { st.active } else { 0 };
        if old == new && new != 0 {
            return;
        }
        let fg = self.foreground == Some(sid);
        let (ot, nt) = (tid_of(w, old), tid_of(w, new));
        let flag = |h: u64| if h != 0 && minimized(w, h) { MINIMIZED } else { 0 };
        if old != 0 {
            out.push(send(old, WM_NCACTIVATE, flag(old), new));
            out.push(send(old, WM_ACTIVATE, WA_INACTIVE | flag(old), new));
        }
        if new != 0 {
            out.push(Step::ZTop { hwnd: new, nested });
        }
        // Between attached threads (one state, two threads) the deactivated
        // thread is told its own id and the activated one 0 (run r3
        // thr-attached-setfocus-other-trace: actapp:0,self and actapp:1,0).
        if ot != nt {
            if ot != 0 {
                // To no window: another client's thread, 0 here (D367).
                Self::activate_app(w, ot, false, if nt != 0 { ot } else { 0 }, out);
            }
            if nt != 0 {
                Self::activate_app(w, nt, true, 0, out);
            }
        }
        let mut focus = 0;
        // A dialog (system class #32770) takes no focus itself: DefDlgProc
        // handles WM_ACTIVATE and restores its control's (M9 Task 26, D397;
        // run r3 dlg-modeless-create-trace: the focus goes from the owner
        // to the dialog's control).
        let dialog = new != 0 && Self::is_dialog(w, new);
        if new != 0 {
            out.push(send(new, WM_NCACTIVATE, u64::from(fg), old));
            let wa = if self.click { WA_CLICKACTIVE } else { WA_ACTIVE };
            out.push(send(new, WM_ACTIVATE, wa | flag(new), old));
            if flag(new) == 0 && !dialog {
                focus = new;
            }
            // The owner remembers its popup (GetLastActivePopup).
            let owner = w.get(new).map_or(0, |x| x.owner_window);
            let at = if owner != 0 { owner } else { new };
            if let Ok(o) = w.get_mut(at) {
                o.last_popup = new;
            }
        }
        if dialog {
            let s = self.st(sid);
            s.active = new;
            s.generation += 1;
            return;
        }
        Self::focus_steps(w, st.focus, focus, out);
        let s = self.st(sid);
        s.active = new;
        s.focus = focus;
        s.generation += 1;
    }

    /// A window of the dialog class `#32770` (user32's system class).
    fn is_dialog(w: &Windows, hwnd: u64) -> bool {
        w.get(hwnd).ok().and_then(|x| w.class(x.class).ok()).is_some_and(|c| c.system && c.name == "#32770")
    }

    /// The foreground leaves state `sid`: its active window is deactivated
    /// and loses the focus (run r3 thr-setforeground-a-trace;
    /// act-destroy-last-trace). `other` is the thread now active (0 for
    /// another client, D367).
    fn deactivate_state(&mut self, w: &Windows, sid: u32, other: u32, out: &mut Vec<Step>) {
        let st = self.st(sid).clone();
        if st.active != 0 && w.get(st.active).is_ok() {
            out.push(send(st.active, WM_NCACTIVATE, 0, 0));
            out.push(send(st.active, WM_ACTIVATE, WA_INACTIVE, 0));
            Self::activate_app(w, tid_of(w, st.active), false, other, out);
        }
        Self::focus_steps(w, st.focus, 0, out);
        let s = self.st(sid);
        s.active = 0;
        s.focus = 0;
        s.generation += 1;
    }

    /// SetActiveWindow from thread `tid` (run r3 act-setactive-*,
    /// thr-setactive-other): the previous active window and a plan.
    pub fn set_active(&mut self, w: &mut Windows, tid: u32, hwnd: u64) -> Result<(u64, u64), u32> {
        if hwnd == 0 {
            return Ok((0, 0));
        }
        let win = w.get(hwnd).map_err(|_| INVALID_WINDOW)?;
        if !self.same_state(tid, win.owner.tid) {
            return Ok((0, 0));
        }
        let sid = self.sid(tid);
        let prev = self.st(sid).active;
        if win.style & WS_CHILD != 0 || win.parent != 0 || prev == hwnd {
            return Ok((prev, 0));
        }
        let mut out = Vec::new();
        self.activate_in(w, sid, hwnd, false, &mut out);
        Ok((prev, self.plan(sid, out)))
    }

    /// SetFocus from thread `tid` (D367; run r3 act-setfocus-*,
    /// thr-setfocus-other): the previous focus and a plan.
    pub fn set_focus(&mut self, w: &mut Windows, tid: u32, hwnd: u64) -> Result<(u64, u64), u32> {
        let sid = self.sid(tid);
        let mut out = Vec::new();
        if hwnd == 0 {
            let prev = self.st(sid).focus;
            Self::focus_steps(w, prev, 0, &mut out);
            let s = self.st(sid);
            s.focus = 0;
            s.generation += 1;
            return Ok((prev, self.plan(sid, out)));
        }
        let win = w.get(hwnd).map_err(|_| INVALID_WINDOW)?;
        if !self.same_state(tid, win.owner.tid) {
            return Err(ACCESS_DENIED);
        }
        if win.style & WS_DISABLED != 0 {
            return Err(INVALID_PARAMETER);
        }
        let root = w.root(hwnd).map_err(|_| INVALID_WINDOW)?;
        let activated = self.st(sid).active != root;
        if activated {
            self.activate_in(w, sid, root, false, &mut out);
        }
        let prev = self.st(sid).focus;
        if activated || prev != hwnd {
            Self::focus_steps(w, prev, hwnd, &mut out);
            let s = self.st(sid);
            s.focus = hwnd;
            s.generation += 1;
        }
        Ok((prev, self.plan(sid, out)))
    }

    /// SetForegroundWindow (D367; run r3 act-setforeground-a,
    /// thr-setforeground-*). `forced`: the user chose the window natively
    /// (the lock does not apply).
    pub fn set_foreground(&mut self, w: &mut Windows, hwnd: u64, forced: bool) -> Result<(Foreground, u64), u32> {
        if hwnd == 0 {
            return Err(INVALID_WINDOW);
        }
        let target = w.root(hwnd).map_err(|_| INVALID_WINDOW)?;
        if !self.native && !forced {
            return Ok((Foreground::Refused, 0));
        }
        let tid = tid_of(w, target);
        let tsid = self.sid(tid);
        let mut out = Vec::new();
        if self.foreground == Some(tsid) {
            self.activate_in(w, tsid, target, false, &mut out);
            return Ok((Foreground::Done, self.plan(tsid, out)));
        }
        let old = self.foreground.replace(tsid);
        if self.st(tsid).active == target {
            out.push(send(target, WM_NCACTIVATE, 1, if old.is_some() { target } else { 0 }));
            if let Some(f) = old {
                self.deactivate_state(w, f, tid, &mut out);
            }
            out.push(Step::ZTop { hwnd: target, nested: false });
            self.st(tsid).generation += 1;
        } else {
            if let Some(f) = old {
                self.deactivate_state(w, f, tid, &mut out);
            }
            self.activate_in(w, tsid, target, false, &mut out);
        }
        Ok((Foreground::Done, self.plan(tsid, out)))
    }

    /// The activation a SetWindowPos of `hwnd` without SWP_NOACTIVATE makes
    /// (run r3 act-show-a-trace, act-swp-top-a-trace, act-restore-trace):
    /// a visible top-level window that is not being minimized. `nested`:
    /// the SetWindowPos changes the z-order itself.
    pub fn pos_activate(&mut self, w: &mut Windows, hwnd: u64, nested: bool) -> u64 {
        let Ok(win) = w.get(hwnd) else { return 0 };
        if win.parent != 0 || win.style & WS_CHILD != 0 || win.phase != Phase::Live {
            return 0;
        }
        let sid = self.sid(win.owner.tid);
        // The process's first activation makes its state the foreground
        // state (D367's startup); once the process has lost the foreground,
        // a show does not take it back (Windows' foreground lock, run r3
        // state-thr-start: fg=x after the last window went).
        if self.foreground.is_none() && self.native && !self.started {
            self.foreground = Some(sid);
        }
        self.started = true;
        let mut out = Vec::new();
        self.activate_in(w, sid, hwnd, nested, &mut out);
        self.plan(sid, out)
    }

    /// The next window to activate when `gone` stops being active: its
    /// owner, else the first visible, enabled, unminimized top-level window
    /// of the state in z-order (D367; run r3 act-hide-active-trace,
    /// dlg-modal-trace).
    fn next_window(&self, w: &Windows, sid: u32, gone: u64) -> u64 {
        let ok = |h: u64| {
            h != gone
                && w.get(h).is_ok_and(|x| {
                    x.phase == Phase::Live
                        && x.visible
                        && x.style & WS_DISABLED == 0
                        && x.geo.state != ShowState::Minimized
                        && x.owner_window != gone
                        && self.group.get(&x.owner.tid) == Some(&sid)
                })
        };
        let owner = w.get(gone).map_or(0, |x| x.owner_window);
        if owner != 0 && ok(owner) {
            return owner;
        }
        w.zorder().iter().copied().find(|h| ok(*h)).unwrap_or(0)
    }

    /// The first visible, enabled, unminimized top-level window of another
    /// input state in z-order: the foreground's next window when state
    /// `sid` has none left.
    fn next_elsewhere(&self, w: &Windows, sid: u32, gone: u64) -> u64 {
        let ok = |h: u64| {
            h != gone
                && w.get(h).is_ok_and(|x| {
                    x.phase == Phase::Live
                        && x.visible
                        && x.style & WS_DISABLED == 0
                        && x.geo.state != ShowState::Minimized
                        && self.group.get(&x.owner.tid).is_some_and(|s| *s != sid)
                })
        };
        w.zorder().iter().copied().find(|h| ok(*h)).unwrap_or(0)
    }

    /// The window [`Input::leave`] or [`Input::forget`] handed the
    /// foreground on to, once: its thread is to make it the foreground
    /// window.
    pub fn take_handoff(&mut self) -> u64 {
        std::mem::take(&mut self.handoff)
    }

    /// `hwnd` was hidden, minimized or is being destroyed: activation moves
    /// on when it was active, and a focus inside a child moves to its
    /// parent (D366, D367; run r3 act-hide-*, act-destroy-*).
    pub fn leave(&mut self, w: &mut Windows, hwnd: u64) -> u64 {
        let Ok(win) = w.get(hwnd) else { return 0 };
        let tid = win.owner.tid;
        let (parent, child) = (win.parent, win.style & WS_CHILD != 0);
        let sid = self.sid(tid);
        let st = self.st(sid).clone();
        let mut out = Vec::new();
        if st.active == hwnd {
            let next = self.next_window(w, sid, hwnd);
            self.activate_in(w, sid, next, false, &mut out);
            // The foreground state's last window gone: another state's
            // window next in z-order takes the foreground (M9 Task 26, as
            // run r3 state-thr-after-other-gone shows for a thread's end);
            // with none, Windows gives it to another process (run r3
            // state-after-destroy-last: fg=x), and the compositor's focus
            // leaves with the surface.
            if next == 0 && self.foreground == Some(sid) {
                self.foreground = None;
                self.handoff = self.next_elsewhere(w, sid, hwnd);
                if self.handoff == 0 {
                    self.native = false;
                    self.native_window = 0;
                }
            }
        } else if child && st.focus != 0 && (st.focus == hwnd || w.is_child(hwnd, st.focus)) {
            Self::focus_steps(w, st.focus, parent, &mut out);
            let s = self.st(sid);
            s.focus = parent;
            s.generation += 1;
        }
        self.plan(sid, out)
    }

    /// The focus leaves `hwnd` and its descendants (minimizing, run r3
    /// act-minimize-active-trace; EnableWindow(FALSE), act-disable-focus-trace).
    pub fn drop_focus(&mut self, w: &mut Windows, hwnd: u64) -> u64 {
        let Ok(win) = w.get(hwnd) else { return 0 };
        let sid = self.sid(win.owner.tid);
        let focus = self.st(sid).focus;
        if focus == 0 || (focus != hwnd && !w.is_child(hwnd, focus)) {
            return 0;
        }
        let mut out = Vec::new();
        Self::focus_steps(w, focus, 0, &mut out);
        let s = self.st(sid);
        s.focus = 0;
        s.generation += 1;
        self.plan(sid, out)
    }

    /// An active window restored from minimized gets the focus back, then
    /// WM_ACTIVATE(WA_ACTIVE, 0) (run r3 act-restore-trace,
    /// own-restore-owner-trace).
    pub fn restored(&mut self, w: &mut Windows, hwnd: u64) -> u64 {
        let Ok(win) = w.get(hwnd) else { return 0 };
        let sid = self.sid(win.owner.tid);
        if self.st(sid).active != hwnd {
            return 0;
        }
        let mut out = Vec::new();
        if self.st(sid).focus == 0 {
            Self::focus_steps(w, 0, hwnd, &mut out);
            self.st(sid).focus = hwnd;
        }
        out.push(send(hwnd, WM_ACTIVATE, WA_ACTIVE, 0));
        self.st(sid).generation += 1;
        self.plan(sid, out)
    }

    /// The process lost the native focus to another client: the foreground
    /// state is deactivated with WM_ACTIVATEAPP's thread 0 (D367).
    pub fn native_lost(&mut self, w: &mut Windows) -> u64 {
        self.native = false;
        let Some(f) = self.foreground.take() else { return 0 };
        let mut out = Vec::new();
        self.deactivate_state(w, f, 0, &mut out);
        self.plan(f, out)
    }

    /// SetCapture from thread `tid` (D367; run r3 cap-*): the previous
    /// capture window and a plan (WM_CAPTURECHANGED to it).
    pub fn set_capture(&mut self, w: &Windows, tid: u32, hwnd: u64) -> Result<(u64, u64), u32> {
        if hwnd != 0 {
            let win = w.get(hwnd).map_err(|_| INVALID_WINDOW)?;
            if !self.same_state(tid, win.owner.tid) {
                return Ok((0, 0));
            }
        }
        let sid = self.sid(tid);
        let prev = self.st(sid).capture;
        let mut out = Vec::new();
        if prev != 0 && w.get(prev).is_ok() {
            out.push(send(prev, WM_CAPTURECHANGED, 0, hwnd));
        }
        self.st(sid).capture = hwnd;
        Ok((prev, self.plan(sid, out)))
    }

    /// A window is gone: no state names it any more (a destroyed capture
    /// window loses the capture without a message, run r3 cap-destroy-*;
    /// the caret goes with its window, caret-destroy-after-owner-destroyed).
    /// The foreground window going so, without [`Input::leave`] (its
    /// thread ended, run r3 state-thr-after-other-gone: A, of another
    /// thread, is then active and foreground), hands the foreground on as
    /// a destroyed foreground window does.
    pub fn forget(&mut self, w: &Windows, hwnd: u64) {
        if hwnd != 0 && self.foreground_window() == hwnd {
            let sid = self.foreground.unwrap_or(0);
            let next = self.next_window(w, sid, hwnd);
            self.handoff = if next != 0 { next } else { self.next_elsewhere(w, sid, hwnd) };
        }
        for s in self.states.values_mut() {
            for slot in [&mut s.active, &mut s.focus, &mut s.capture] {
                if *slot == hwnd {
                    *slot = 0;
                }
            }
            if s.caret.is_some_and(|c| c.hwnd == hwnd) {
                s.caret = None;
            }
        }
    }

    // ------------------------------------------------------------ the caret (D369)

    /// CreateCaret: a hidden caret for a window of the calling state,
    /// replacing the state's caret; another state's window gives FALSE
    /// with no error (run r3 caret-other-create 0 12345). The old caret,
    /// if any, for user32 to erase.
    pub fn create_caret(
        &mut self,
        w: &Windows,
        tid: u32,
        hwnd: u64,
        bitmap: u64,
        width: i32,
        height: i32,
    ) -> Result<Option<Option<Caret>>, u32> {
        let win = w.get(hwnd).map_err(|_| INVALID_WINDOW)?;
        if !self.same_state(tid, win.owner.tid) {
            return Ok(None);
        }
        let sid = self.sid(tid);
        let old = self.st(sid).caret.replace(Caret { hwnd, bitmap, width, height, hidden: 1, ..Caret::default() });
        Ok(Some(old))
    }

    fn caret_mut(&mut self, tid: u32) -> Result<&mut Caret, u32> {
        let sid = self.sid(tid);
        self.st(sid).caret.as_mut().ok_or(ACCESS_DENIED)
    }

    /// DestroyCaret: the caret that went (ERROR_ACCESS_DENIED with none).
    pub fn destroy_caret(&mut self, tid: u32) -> Result<Caret, u32> {
        let sid = self.sid(tid);
        self.st(sid).caret.take().ok_or(ACCESS_DENIED)
    }

    /// ShowCaret (`show`) and HideCaret: TRUE for the caret's window or
    /// NULL, FALSE for another window; ERROR_ACCESS_DENIED with no caret
    /// (run r3 caret-show-*, caret-hide-*). The caret after the change.
    pub fn show_caret(&mut self, tid: u32, hwnd: u64, show: bool) -> Result<Option<Caret>, u32> {
        let c = self.caret_mut(tid)?;
        if hwnd != 0 && hwnd != c.hwnd {
            return Ok(None);
        }
        if show {
            c.hidden = c.hidden.saturating_sub(1);
        } else {
            c.hidden = c.hidden.saturating_add(1);
        }
        Ok(Some(*c))
    }

    /// SetCaretPos: the caret before the move.
    pub fn set_caret_pos(&mut self, tid: u32, x: i32, y: i32) -> Result<Caret, u32> {
        let c = self.caret_mut(tid)?;
        let old = *c;
        c.x = x;
        c.y = y;
        Ok(old)
    }

    /// The caret's drawing (D369): `mode` 0 erases it, 1 blinks it (while
    /// it is shown), 2 draws it (shown and not drawn), 3 erases it if it is
    /// in `hwnd`. The caret when an inversion is due.
    pub fn caret_invert(&mut self, tid: u32, mode: u64, hwnd: u64) -> Option<Caret> {
        let sid = self.sid(tid);
        let c = self.st(sid).caret.as_mut()?;
        let flip = match mode {
            0 => c.drawn,
            1 => c.hidden == 0 || c.drawn,
            2 => c.hidden == 0 && !c.drawn,
            _ => c.drawn && c.hwnd == hwnd,
        };
        if flip {
            c.drawn = !c.drawn;
        }
        flip.then_some(*c)
    }

    /// Thread `tid`'s caret: [`Input::state`]'s, without copying the
    /// state (a message loop's every retrieval asks, D418).
    pub fn caret(&self, tid: u32) -> Option<Caret> {
        self.group.get(&tid).and_then(|s| self.states.get(s)).and_then(|s| s.caret)
    }

    /// GetCaretPos: (0, 0) with no caret (run r3 caret-getpos-none).
    pub fn caret_pos(&self, tid: u32) -> (i32, i32) {
        self.state(tid).caret.map_or((0, 0), |c| (c.x, c.y))
    }

    /// AttachThreadInput (D367; run r3 thr-attach-*, thr-detach-*).
    /// `exists` tells a thread of the process with a message queue.
    pub fn attach(&mut self, from: u32, to: u32, on: bool, exists: impl Fn(u32) -> bool) -> Result<(), u32> {
        if from == to || from == 0 || to == 0 || !exists(from) || !exists(to) {
            return Err(INVALID_PARAMETER);
        }
        if on {
            if !self.links.iter().any(|l| *l == (from, to) || *l == (to, from)) {
                self.links.push((from, to));
            }
            let (a, b) = (self.sid(from), self.sid(to));
            if a == b {
                return Ok(());
            }
            // The merged state is the foreground one's, else one with an
            // active window, else the target's (run r3 state-other-thread-4).
            // The merged state's keys are the attaching thread's (D414, r2
            // `ks-other-attached`).
            let keys = self.st(a).keys;
            let sa = self.st(a).clone();
            let keep_a = self.foreground == Some(a) || (self.foreground != Some(b) && sa.active != 0);
            let (keep, lose) = if keep_a { (a, b) } else { (b, a) };
            for s in self.group.values_mut() {
                if *s == lose {
                    *s = keep;
                }
            }
            self.states.remove(&lose);
            if self.foreground == Some(lose) {
                self.foreground = Some(keep);
            }
            self.st(keep).generation += 1;
            self.st(keep).keys = keys;
            return Ok(());
        }
        let Some(i) = self.links.iter().position(|l| *l == (from, to) || *l == (to, from)) else {
            return Err(INVALID_PARAMETER);
        };
        self.links.remove(i);
        // The threads still linked to `from` leave with it, in a new empty
        // state (run r3 state-thr-after-detach).
        let mut part = vec![from];
        let mut k = 0;
        while k < part.len() {
            let t = part[k];
            for (x, y) in self.links.clone() {
                for (p, q) in [(x, y), (y, x)] {
                    if p == t && !part.contains(&q) {
                        part.push(q);
                    }
                }
            }
            k += 1;
        }
        if part.contains(&to) {
            return Ok(());
        }
        // Both states keep the key state as it was (D406, run r2
        // `ks-other-after-detach-ctrl`, `ks-own-ctrl-after-detach`).
        let keys = self.group.get(&from).and_then(|s| self.states.get(s)).map(|s| s.keys).unwrap_or_default();
        let s = self.next_state;
        self.next_state += 1;
        self.states.insert(s, State { keys, ..State::default() });
        for t in part {
            self.group.insert(t, s);
        }
        Ok(())
    }

    /// Thread `tid` removed key message `m` from its queue (D406): its
    /// input state's key state follows.
    pub fn key_removed(&mut self, tid: u32, m: &crate::messages::Message) {
        use crate::messages::{WM_KEYDOWN, WM_SYSKEYDOWN, is_key};
        // A mouse button's message: its virtual key goes down, toggling,
        // or up (M9 Task 28, D429; r1 `click-keystate-*`).
        if let Some((b, down)) = crate::mouse::button_of(m.message, m.wparam) {
            let sid = self.sid(tid);
            let k = &mut self.st(sid).keys.0[usize::from(crate::mouse::BUTTONS[b].0)];
            if down {
                if *k & 0x80 == 0 {
                    *k ^= 1;
                }
                *k |= 0x80;
            } else {
                *k &= !0x80;
            }
            return;
        }
        if !is_key(m.message) {
            return;
        }
        let sid = self.sid(tid);
        let down = matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN);
        let vk = m.wparam as u8;
        match m.injected {
            // An injected key's side is the one it named (D1208).
            Some(k) => keyboard::keystate::apply_side(&mut self.st(sid).keys.0, k.vk, down),
            None => keyboard::keystate::apply(&mut self.st(sid).keys.0, vk, m.lparam as u32, down),
        }
        // A lock key's toggle reaches every thread (D419, r4 `tg-b-stale`,
        // `tg-a-end`).
        if LOCK_KEYS.iter().any(|(k, _)| *k == vk) {
            let bit = self.st(sid).keys.0[usize::from(vk)] & 1;
            for st in self.states.values_mut() {
                let b = &mut st.keys.0[usize::from(vk)];
                *b = (*b & !1) | bit;
            }
        }
    }

    /// The keyboard came back to the process (D427): every input state's
    /// modifier keys go up, their key-ups having gone to another program.
    pub fn release_modifiers(&mut self) {
        for st in self.states.values_mut() {
            for vk in MODIFIER_KEYS {
                st.keys.0[usize::from(vk)] &= !0x80;
            }
        }
    }

    /// A modifier SDL reports held at the focus entry (D427): down in every
    /// input state, with its left or right key (`lparam` as a key message's).
    pub fn modifier_held(&mut self, vk: u8, lparam: u32) {
        for st in self.states.values_mut() {
            keyboard::keystate::apply(&mut st.keys.0, vk, lparam, true);
        }
    }

    /// The compositor's locks were reported (D419): a key event's own, kept
    /// for new input states; a focus gain's (`sync`), also set in every
    /// input state.
    pub fn report_locks(&mut self, locks: u16, sync: bool) {
        self.locks = locks;
        if sync {
            for st in self.states.values_mut() {
                st.keys.set_locks(locks);
            }
        }
    }

    /// SetKeyboardState: thread `tid`'s input state's key state (D406).
    pub fn set_keys(&mut self, tid: u32, keys: KeyState) {
        let sid = self.sid(tid);
        self.st(sid).keys = keys;
    }

    /// Window `hwnd` was shown without activation at `now` (ms): for a
    /// second, a compositor's focus on it is not the user's choice.
    pub fn shown_quietly(&mut self, hwnd: u64, now: u64) {
        self.quiet.retain(|(h, until)| *h != hwnd && *until > now);
        self.quiet.push((hwnd, now + 1000));
    }

    /// Is a native focus on `hwnd` at `now` the compositor's own, after a
    /// show without activation? It is taken once.
    pub fn quiet_focus(&mut self, hwnd: u64, now: u64) -> bool {
        let hit = self.quiet.iter().any(|(h, until)| *h == hwnd && now <= *until);
        self.quiet.retain(|(h, until)| *h != hwnd && *until > now);
        hit
    }

    /// The native focus was asked for `hwnd` at `now` (ms).
    pub fn asked_focus(&mut self, hwnd: u64, now: u64) {
        self.asked.retain(|(_, until)| now <= *until);
        // A bound on requests the compositor never answers.
        if self.asked.len() >= 16 {
            self.asked.remove(0);
        }
        self.asked.push((hwnd, now + 1000));
    }

    /// Is a native focus on `hwnd` at `now` stale: a request made after the
    /// one it answers waits for its own answer? A focus answers the oldest
    /// waiting request for `hwnd` and ends the wait of those before it,
    /// which went unanswered. A focus no request names is stale while any
    /// request waits.
    pub fn stale_focus(&mut self, hwnd: u64, now: u64) -> bool {
        self.asked.retain(|(_, until)| now <= *until);
        if let Some(i) = self.asked.iter().position(|(h, _)| *h == hwnd) {
            self.asked.drain(..=i);
        }
        self.asked.iter().any(|(h, _)| *h != hwnd)
    }

    /// Is restriction row `row` met for the first time in this process?
    pub fn note_restriction(&mut self, row: &str) -> bool {
        if self.noted.iter().any(|r| r == row) {
            return false;
        }
        self.noted.push(row.into());
        true
    }

    /// BlockInput for thread `tid` (Learn): only the thread that blocked input
    /// can unblock it. ERROR_ACCESS_DENIED when it is blocked already or is
    /// another thread's to unblock (inferred); unblocking what is not blocked
    /// succeeds (inferred).
    pub fn block(&mut self, tid: u32, block: bool) -> Result<(), u32> {
        const ERROR_ACCESS_DENIED: u32 = 5;
        if self.blocked.is_some_and(|t| block || t != tid) {
            return Err(ERROR_ACCESS_DENIED);
        }
        self.blocked = block.then_some(tid);
        Ok(())
    }

    /// A thread ended: its links and its own state go.
    pub fn end_thread(&mut self, tid: u32) {
        // Learn: the system unblocks input when the thread exits.
        self.blocked = self.blocked.filter(|t| *t != tid);
        self.links.retain(|(a, b)| *a != tid && *b != tid);
        if let Some(s) = self.group.remove(&tid)
            && !self.group.values().any(|x| *x == s)
        {
            self.states.remove(&s);
            if self.foreground == Some(s) {
                self.foreground = None;
            }
        }
    }
}

#[cfg(test)]
#[path = "focus_tests.rs"]
mod tests;
