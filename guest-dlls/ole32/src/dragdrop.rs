//! `DoDragDrop` (M9 Task 26, D373, D378, D399): the drag loop on the
//! calling thread.
//!
//! The source decides on each turn of the loop (QueryContinueDrag): the
//! first input starts the turns, then they come every 50 ms and at each
//! button or key message (D449); the target under the pointer is the
//! window there, or its nearest ancestor, with an `OleDropTargetInterface`
//! property (RegisterDragDrop's); it is told DragEnter, DragOver and
//! DragLeave, and the source GiveFeedback with its answer. Nothing leaves
//! the process: SDL offers no drag source (D373).

use core::sync::atomic::{AtomicBool, Ordering};

use com::hr;
use guest_common::com::{Com, IDataObject, IDropSource, IDropTarget};
use guest_common::log::Once;
use guest_common::message::{LParam, LResult, WParam};
use guest_common::object::check;
use nt_types::abi::{FormatEtc, Msg, Point, WndClassExW};
use nt_types::{narrow, wide};

use crate::handle::{HMenu, HModule, Hwnd, WndProc};
use crate::imports as k;
use crate::ptr::{FnPtr, GuestPtr, start_of};
use crate::{medium, ole_count, registered};

const WM_KEYFIRST: u32 = 0x100;
const WM_KEYLAST: u32 = 0x109;
const WM_KEYDOWN: u32 = 0x100;
const WM_KEYUP: u32 = 0x101;
const WM_SYSKEYDOWN: u32 = 0x104;
const WM_SYSKEYUP: u32 = 0x105;
const WM_MOUSEFIRST: u32 = 0x200;
const WM_MOUSELAST: u32 = 0x20E;
const VK_SHIFT: u32 = 0x10;
const VK_CONTROL: u32 = 0x11;
const VK_MENU: u32 = 0x12;
const VK_ESCAPE: u32 = 0x1B;
const MK_BUTTONS: u32 = 0x1 | 0x2 | 0x10 | 0x20 | 0x40;
const MK_SHIFT: u32 = 0x4;
const MK_CONTROL: u32 = 0x8;
const MK_ALT: u32 = 0x20;
const DROPEFFECT_NONE: u32 = 0;
const DATADIR_GET: u32 = 1;
const GA_PARENT: u32 = 1;
const WS_POPUP: u32 = 0x8000_0000;

/// The name of the drag tracker's window class, with its NUL.
static CLASS_NAME: [u16; 22] = crate::ascii16(b"minwine OLE drag loop\0");

extern "system" fn tracker_proc(w: Hwnd, m: u32, wp: WParam, lp: LParam) -> LResult {
    k::DefWindowProcW(w, m, wp, lp)
}

/// A hidden window of the thread, which has the capture during the drag
/// (D373); without one the drag goes on all the same.
struct Tracker(Hwnd);

impl Tracker {
    fn new() -> Tracker {
        /// The class is registered, once.
        static CLASS: AtomicBool = AtomicBool::new(false);
        let name = start_of(&CLASS_NAME);
        if !CLASS.load(Ordering::Acquire) {
            let mut class = WndClassExW {
                cb_size: size_of::<WndClassExW>() as u32,
                wnd_proc: narrow(FnPtr::of(tracker_proc as WndProc).addr()),
                class_name: name.arg(),
                ..WndClassExW::default()
            };
            if k::RegisterClassExW(GuestPtr::of(&mut class)) != 0 {
                CLASS.store(true, Ordering::Release);
            }
        }
        let none = GuestPtr::null();
        let (no_menu, no_module) = (HMenu::NULL, HModule::NULL);
        let w =
            k::CreateWindowExW(0, name, none, WS_POPUP, 0, 0, 0, 0, Hwnd::NULL, no_menu, no_module, GuestPtr::null());
        if !w.is_null() {
            k::SetCapture(w);
        }
        Tracker(w)
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        if !self.0.is_null() {
            k::ReleaseCapture();
            k::DestroyWindow(self.0);
        }
    }
}

/// The drop target of window `w`, which is under the pointer: the window itself
/// or its nearest ancestor with a registered target, and the target. A target of another
/// thread is not called: its apartment would need IDropTarget and IDataObject
/// marshaling, which D320's subset lacks (D399). One of this thread can only be
/// revoked by this thread. So the pointer is good until the program's code runs
/// next, and what calls that code first takes a reference.
fn target_of(mut w: Hwnd) -> Option<(Hwnd, GuestPtr<IDropTarget>)> {
    static OTHER_THREAD: Once = Once::new();
    let desktop = k::GetDesktopWindow();
    while !w.is_null() && w != desktop {
        let target = registered(w);
        if !target.is_null() {
            if k::GetWindowThreadProcessId(w, GuestPtr::null()) != k::GetCurrentThreadId() {
                OTHER_THREAD.log(1, &[b"ole32: DoDragDrop: a drop target of another thread is not called yet (D399)"]);
                return None;
            }
            return Some((w, target));
        }
        w = k::GetAncestor(w, GA_PARENT);
    }
    None
}

/// CF_HDROP, the format of DoDragDrop's one QueryGetData at the start:
/// controls run r4 (run 47625263939, `dd-qgd.1 cf=0x000f name=none`,
/// `dd-qgd-count 1`), D725.
const CF_HDROP: u16 = 15;

/// The start: the data object's formats are asked for, as r3 shows
/// (`dd-dodragdrop-trace-*`: do.enumformatetc, do.querygetdata): its
/// enumerator, then one QueryGetData for CF_HDROP with no target device,
/// DVASPECT_CONTENT, every page (-1) and TYMED_HGLOBAL, as controls run r4
/// shows it (D725). Controls run r5 (run 47626929981) shows that order:
/// `dd-calls` ends `E1,Q`. Not observed, so left as it was (minwine's
/// choice): what Windows asks next when the QueryGetData succeeds or the
/// enumerator works: r4's and r5's data object answers DV_E_FORMATETC and
/// E_NOTIMPL. Windows' 36 QueryInterface calls on the data object before
/// them (r5 `dd-calls`) are not made.
fn ask_formats(data: GuestPtr<IDataObject>) {
    let mut list = GuestPtr::null();
    if check(data.enum_format_etc(DATADIR_GET, GuestPtr::of(&mut list))).is_ok() {
        drop(Com::from_raw(list));
    }
    let mut files =
        FormatEtc { cf_format: CF_HDROP, aspect: 1, lindex: -1, tymed: medium::HGLOBAL, ..FormatEtc::default() };
    // Nothing depends on the answer.
    let _ = data.query_get_data(GuestPtr::of(&mut files));
}

/// The keys an input leaves (MK_* as QueryContinueDrag takes them).
fn keys_after(keys: u32, m: u32, wp: WParam) -> u32 {
    if (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m) {
        return (keys & MK_ALT) | (wp.uint() & (MK_BUTTONS | MK_SHIFT | MK_CONTROL) & !MK_ALT);
    }
    let bit = match wp.uint() {
        VK_SHIFT => MK_SHIFT,
        VK_CONTROL => MK_CONTROL,
        VK_MENU => MK_ALT,
        _ => 0,
    };
    match m {
        WM_KEYDOWN | WM_SYSKEYDOWN => keys | bit,
        WM_KEYUP | WM_SYSKEYUP => keys & !bit,
        _ => keys,
    }
}

/// The keys held when the drag starts, from the thread's key state (run r5
/// `t-dd-*`: the first QueryContinueDrag has MK_LBUTTON, D449).
fn keys_now() -> u32 {
    let down = |vk: i32| k::GetKeyState(vk) < 0;
    let mut keys = 0;
    for (vk, bit) in [(1, 0x1), (2, 0x2), (4, 0x10), (0x10, MK_SHIFT), (0x11, MK_CONTROL), (0x12, MK_ALT)] {
        if down(vk) {
            keys |= bit;
        }
    }
    // MK_XBUTTON1 is MK_ALT's bit in OLE's key state: only X2 is told.
    if down(6) {
        keys |= 0x40;
    }
    keys
}

/// The target being dragged over, and the effect it last agreed to.
struct Over {
    window: Hwnd,
    target: Com<IDropTarget>,
    effect: u32,
}

impl Over {
    /// The window still has this target.
    fn stands(&self) -> bool {
        registered(self.window) == self.target.ptr()
    }
}

/// How a drag ended.
struct End {
    answer: u32,
    effect: u32,
}

impl End {
    fn without_effect(answer: u32) -> End {
        End { answer, effect: DROPEFFECT_NONE }
    }
}

/// The drag loop's beat once input has started it: QueryContinueDrag,
/// DragOver and GiveFeedback while the pointer rests (run r5
/// `dd-counts-still-over-b`: 20 QueryContinueDrag calls in about a second
/// with four moves, D449).
const TICK_MS: u32 = 50;
const PM_REMOVE: u32 = 1;
const QS_ALLINPUT: u32 = 0x4FF;
const INFINITE: u32 = u32::MAX;
const WM_QUIT: u32 = 0x12;
const WM_MOUSEMOVE: u32 = 0x200;

/// A drag. The data object is held for as long as it lasts, the source is not,
/// as on Windows (native run 52162518846).
struct Drag {
    data: Com<IDataObject>,
    source: GuestPtr<IDropSource>,
    /// The effects that the source allows.
    allowed: u32,
    /// The buttons and keys held, and where the pointer is on the screen.
    keys: u32,
    at: Point,
    /// The window under the pointer at the last turn, once there was one turn.
    under: Option<Hwnd>,
    over: Option<Over>,
    /// The source has heard that the pointer is over no target.
    told_none: bool,
}

impl Drag {
    fn leave(&mut self) {
        if let Some(over) = self.over.take() {
            // The target is left whatever it answers.
            let _ = over.target.ptr().drag_leave();
        }
    }

    /// Tell the target under the pointer: DragEnter for a new one, DragOver
    /// each turn after that. A window's target is looked for when the pointer
    /// comes to the window: one that it gets later is not entered. A target that
    /// was revoked meanwhile hears nothing when the pointer goes on, but its
    /// DragLeave when the drag ends, also by a drop (native run 52182834466).
    /// That it hears no DragOver either is inferred.
    fn tell_target(&mut self) {
        let under = k::WindowFromPoint(self.at);
        if self.under.replace(under) != Some(under) {
            let found = target_of(under);
            let same = |over: &Over| found == Some((over.window, over.target.ptr()));
            if !self.over.as_ref().is_some_and(same) {
                return self.go_on(under);
            }
        }
        let Some(over) = &mut self.over else { return };
        let mut effect = DROPEFFECT_NONE;
        if over.stands() {
            effect = self.allowed;
            let _ = over.target.ptr().drag_over(self.keys, self.at, GuestPtr::of(&mut effect));
        }
        over.effect = effect & self.allowed;
    }

    /// The pointer has come to window `under`, which has another target than the
    /// last one, or none.
    fn go_on(&mut self, under: Hwnd) {
        if let Some(over) = &self.over {
            self.told_none = false;
            if over.stands() {
                self.leave();
            }
            self.over = None;
        }
        // Only now: the DragLeave may have revoked the next target, or registered
        // another one.
        let Some((window, target)) = target_of(under).and_then(|(w, t)| Some((w, Com::of(t)?))) else { return };
        let mut effect = self.allowed;
        let answer = target.ptr().drag_enter(self.data.ptr(), self.keys, self.at, GuestPtr::of(&mut effect));
        let effect = if check(answer).is_ok() { effect & self.allowed } else { DROPEFFECT_NONE };
        self.over = Some(Over { window, target, effect });
    }

    /// One turn of the drag (run r5 `t-dd-*`, D449): the source asked with
    /// Escape and the keys; on S_OK the target under the pointer is entered
    /// (DragEnter) or told again (DragOver, every turn), and the source gets
    /// GiveFeedback after each target call, or once when the pointer comes off
    /// every target (`dd-counts-drop-on-source gf=1`). `Some` ends the drag.
    fn turn(&mut self, escape: bool) -> Option<End> {
        match self.source.query_continue_drag(escape.into(), self.keys) {
            hr::S_OK => {
                self.tell_target();
                if self.over.is_some() || !self.told_none {
                    self.told_none = self.over.is_none();
                    let effect = self.over.as_ref().map_or(DROPEFFECT_NONE, |o| o.effect);
                    let _ = self.source.give_feedback(effect);
                }
                None
            }
            hr::DRAGDROP_S_DROP => Some(self.dropped()),
            answer => {
                self.leave();
                Some(End::without_effect(answer))
            }
        }
    }

    /// Drop gets the allowed effects (r5 `dt.drop:0x0,60,59,0x3`) and
    /// answers the effect; with no target that took an effect the drag
    /// still ends DRAGDROP_S_DROP, with DROPEFFECT_NONE (r5
    /// `dd-drop-on-source hr=0x40100 effect=0x0`), and so it does over a target
    /// that was revoked, which hears its DragLeave (native run 52182834466).
    fn dropped(&mut self) -> End {
        let Some(over) = self.over.take_if(|o| o.effect != DROPEFFECT_NONE && o.stands()) else {
            self.leave();
            return End::without_effect(hr::DRAGDROP_S_DROP);
        };
        let mut effect = self.allowed;
        let _ = over.target.ptr().drop(self.data.ptr(), self.keys, self.at, GuestPtr::of(&mut effect));
        End { answer: hr::DRAGDROP_S_DROP, effect: effect & self.allowed }
    }

    /// The loop, until the source or a `WM_QUIT` ends it.
    fn run(&mut self) -> End {
        let mut started = false;
        let mut due = 0u32;
        loop {
            let mut now_turn = false;
            let mut escape = false;
            let mut msg = Msg::default();
            while k::PeekMessageW(GuestPtr::of(&mut msg), Hwnd::NULL, 0, 0, PM_REMOVE) != 0 {
                let (m, wp) = (msg.message, WParam::number(wide(msg.w_param)));
                if m == WM_QUIT {
                    // WM_QUIT ends the drag; the quit goes on to the caller's
                    // loop.
                    self.leave();
                    k::PostQuitMessage(wp.int());
                    return End::without_effect(hr::DRAGDROP_S_CANCEL);
                }
                let mouse = (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m);
                if mouse || (WM_KEYFIRST..=WM_KEYLAST).contains(&m) {
                    self.keys = keys_after(self.keys, m, wp);
                    if mouse {
                        self.at = msg.pt;
                    }
                    escape |= (m == WM_KEYDOWN || m == WM_SYSKEYDOWN) && wp.uint() == VK_ESCAPE;
                    now_turn |= !started || m != WM_MOUSEMOVE;
                    started = true;
                    continue;
                }
                k::TranslateMessage(GuestPtr::of(&mut msg));
                k::DispatchMessageW(GuestPtr::of(&mut msg));
            }
            let now = k::GetTickCount();
            if started && (now_turn || now.wrapping_sub(due).cast_signed() >= 0) {
                due = now.wrapping_add(TICK_MS);
                if let Some(end) = self.turn(escape) {
                    return end;
                }
            }
            let wait = if started {
                due.wrapping_sub(k::GetTickCount()).cast_signed().clamp(0, TICK_MS as i32).unsigned_abs()
            } else {
                INFINITE
            };
            k::MsgWaitForMultipleObjects(0, GuestPtr::null(), 0, wait, QS_ALLINPUT);
        }
    }
}

/// `HRESULT DoDragDrop(LPDATAOBJECT, LPDROPSOURCE, DWORD dwOKEffects,
/// LPDWORD pdwEffect)` (D373, D399, D449):
/// - a NULL data object or source is E_INVALIDARG, and a thread without
///   OleInitialize CO_E_NOTINITIALIZED; the effect is left as it was;
/// - nothing is asked until the first mouse or key message (Task 26 run r1:
///   none for 60 s without input); from then on one turn (see [`Drag::turn`])
///   every 50 ms, and at once for each button or key message; moves only
///   carry the point and the keys;
/// - the keys start from the thread's key state and follow the messages;
/// - DRAGDROP_S_DROP drops on a target that accepted an effect, and ends
///   the drag DRAGDROP_S_DROP either way; the effect returned is the drop's,
///   else DROPEFFECT_NONE.
#[unsafe(no_mangle)]
pub extern "system" fn DoDragDrop(
    data: GuestPtr<IDataObject>,
    source: GuestPtr<IDropSource>,
    allowed: u32,
    effect: GuestPtr<u32>,
) -> u32 {
    if source.is_null() || data.is_null() {
        return hr::E_INVALIDARG;
    }
    if ole_count() == 0 {
        return hr::CO_E_NOTINITIALIZED;
    }
    let Some(data) = Com::of(data) else { return hr::E_INVALIDARG };
    ask_formats(data.ptr());
    let tracker = Tracker::new();
    let mut at = Point::default();
    k::GetCursorPos(GuestPtr::of(&mut at));
    let mut drag = Drag { data, source, allowed, keys: keys_now(), at, under: None, over: None, told_none: false };
    let end = drag.run();
    drop(tracker);
    if !effect.is_null() {
        effect.write(end.effect);
    }
    end.answer
}
