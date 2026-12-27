//! Activation, focus, capture and the window tree (M9 Task 26, D366,
//! D367) behind the private window bridge.
//!
//! The state and its rules are nt-layer's (`Desktop::input`,
//! `nt_layer::focus`); this adapter reads and writes the guest's
//! arguments, hands user32 the plans' steps and keeps the native side in
//! step: a logical foreground change while the process holds the native
//! focus asks the compositor to raise the window, a refused one asks for
//! attention (D367).

use crate::{Runtime, dispatch::lock, geometry::DESKTOP_HWND, vm::Host};
use guest_mem::{GuestMemoryExt, GuestPtr, field, to_bytes};
use nt_layer::focus::{Foreground, Step};
use nt_layer::windows::Desktop;
use nt_types::abi::{WindowPos, WndClassExW};
use nt_types::window::{self as op, FocusStep, PropEntry, ThreadInput, focus as sel, private, prop, relation as rel};
use platform::video::Command as Video;
use std::mem::offset_of;

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
const SWP_NOZORDER: u32 = 0x4;
const SWP_NOACTIVATE: u32 = 0x10;
const SWP_HIDEWINDOW: u32 = 0x80;
/// GetAncestor's flags.
const GA_PARENT: u64 = 1;
const GA_ROOT: u64 = 2;
const GA_ROOTOWNER: u64 = 3;
/// ChildWindowFromPointEx's flags.
const CWP_SKIPINVISIBLE: u64 = 1;
const CWP_SKIPDISABLED: u64 = 2;
const CWP_SKIPTRANSPARENT: u64 = 4;
/// minwine's own: the mouse hit test, which window regions and layered
/// transparency take part in (D443; outside the u32 flags programs pass).
const CWP_HITTEST: u64 = nt_types::window::CWP_HITTEST;
const WS_EX_TRANSPARENT: u32 = 0x20;
/// GUITHREADINFO's flags.
const GUI_CARETBLINKING: u64 = 1;
const GUI_INMOVESIZE: u64 = 2;
const GUI_INMENUMODE: u64 = 4;
const GUI_POPUPMENUMODE: u64 = 0x10;

impl<H: Host> Runtime<H> {
    /// The Task 26 operations; `None` for another operation.
    pub(crate) fn focus_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        match operation {
            op::FOCUS => Some(self.focus_op(a)),
            op::RELATION => Some(self.relation_op(a)),
            op::PROP => Some(self.prop_op(a)),
            op::CLASS => Some(self.class_op(a)),
            op::CURSOR => Some(self.cursor_op(a)),
            op::CLIPBOARD => Some(self.clipboard_op(a)),
            op::MENU => Some(self.menu_op(a)),
            op::SCROLL => Some(self.scroll_op(a)),
            op::UI_STATE => Some((|| {
                let mut ui = lock(&self.windows);
                let w = ui.windows.get_mut(a[0]).map_err(|_| 1400u32)?;
                let old = w.ui_state;
                if a[1] != 0 {
                    w.ui_state = a[2] as u32 & 7;
                }
                Ok(u64::from(old))
            })()),
            _ => None,
        }
    }

    fn write_u64(&self, at: u64, v: u64) -> std::result::Result<(), u32> {
        self.mem.write(at, &v.to_le_bytes()).map_err(|_| BAD_POINTER)
    }

    /// A plan's id for user32 (written before the state is used, so a bad
    /// pointer changes nothing).
    fn give_plan(&self, at: u64, plan: u64) -> std::result::Result<(), u32> {
        if at != 0 { self.write_u64(at, plan) } else { Ok(()) }
    }

    fn focus_op(&self, a: [u64; 12]) -> R {
        let tid = self.tid();
        // The plan pointer, checked before anything changes.
        let check = |at: u64| -> std::result::Result<(), u32> {
            if at != 0 {
                self.mem.read_u64(at).map_err(|_| BAD_POINTER)?;
            }
            Ok(())
        };
        match a[0] {
            sel::GET_ACTIVE | sel::GET_FOCUS | sel::GET_CAPTURE => {
                let s = lock(&self.windows).input.state(tid);
                Ok(match a[0] {
                    sel::GET_ACTIVE => s.active,
                    sel::GET_FOCUS => s.focus,
                    _ => s.capture,
                })
            }
            sel::GET_FOREGROUND => Ok(lock(&self.windows).input.foreground_window()),
            sel::SET_ACTIVE | sel::SET_FOCUS | sel::SET_CAPTURE => {
                let (hwnd, at) = (a[1], a[2]);
                check(at)?;
                // The desktop window: SetActiveWindow and SetCapture do
                // nothing, SetFocus is ERROR_ACCESS_DENIED (run r3
                // act-setactive-desktop, act-setfocus-desktop, cap-set-desktop).
                if hwnd == DESKTOP_HWND {
                    return if a[0] == sel::SET_FOCUS { Err(5) } else { Ok(0) };
                }
                let (prev, plan) = {
                    let mut ui = lock(&self.windows);
                    let Desktop { windows, input, .. } = &mut *ui;
                    match a[0] {
                        sel::SET_ACTIVE => input.set_active(windows, tid, hwnd)?,
                        sel::SET_FOCUS => input.set_focus(windows, tid, hwnd)?,
                        _ => input.set_capture(windows, tid, hwnd)?,
                    }
                };
                self.give_plan(at, plan)?;
                self.after_change();
                Ok(prev)
            }
            sel::SET_FOREGROUND => {
                // a[3]: 1 forced (the native focus), 2 a click's activation
                // (M9 Task 28, D430: WA_CLICKACTIVE).
                let (hwnd, at, forced, click) = (a[1], a[2], a[3] & 1 != 0, a[3] & 2 != 0);
                check(at)?;
                let (r, plan) = {
                    let mut ui = lock(&self.windows);
                    let Desktop { windows, input, .. } = &mut *ui;
                    input.click = click;
                    let r = input.set_foreground(windows, hwnd, forced || click);
                    input.click = false;
                    r?
                };
                self.give_plan(at, plan)?;
                if r == Foreground::Refused {
                    // D367's foreground lock: attention instead, as Windows
                    // flashes the taskbar button.
                    let root = lock(&self.windows).windows.root(hwnd).unwrap_or(hwnd);
                    self.restriction("foreground-denied", "policy", "the process does not hold the native focus");
                    if !self.video(Video::Attention { id: root }) {
                        self.log(&format!("SDL attention for {root:#x} failed"));
                    }
                    return Ok(0);
                }
                self.after_change();
                Ok(1)
            }
            sel::POS_ACTIVATE => {
                let (hwnd, flags) = (a[1], a[2] as u32);
                if flags & (SWP_NOACTIVATE | SWP_HIDEWINDOW) != 0 {
                    return Ok(0);
                }
                let plan = {
                    let mut ui = lock(&self.windows);
                    let Desktop { windows, input, .. } = &mut *ui;
                    let ok = windows.get(hwnd).is_ok_and(|w| {
                        let pending = w.geo.pending;
                        let visible = w.visible || pending.is_some_and(|p| p.flags & 0x40 != 0);
                        let minimizing = pending.and_then(|p| p.state) == Some(nt_layer::windows::ShowState::Minimized)
                            || (w.geo.state == nt_layer::windows::ShowState::Minimized
                                && pending.is_none_or(|p| p.state.is_none()));
                        visible && !minimizing && w.owner.tid == tid
                    });
                    if !ok {
                        return Ok(0);
                    }
                    input.pos_activate(windows, hwnd, flags & SWP_NOZORDER == 0)
                };
                self.after_change();
                Ok(plan)
            }
            sel::LEAVE | sel::DROP_FOCUS | sel::RESTORED => {
                let hwnd = a[1];
                let plan = {
                    let mut ui = lock(&self.windows);
                    let Desktop { windows, input, .. } = &mut *ui;
                    // LEAVE with a[2] set comes after every SetWindowPos:
                    // only a window now hidden or minimized hands on.
                    // A window being destroyed hands on after its owned
                    // windows went (DestroyWindow's own LEAVE, run r3
                    // own-destroy-owner-trace).
                    let destroying = windows.get(hwnd).is_ok_and(|w| w.phase == nt_layer::windows::Phase::Destroying);
                    let gone = windows
                        .get(hwnd)
                        .is_ok_and(|w| !w.visible || w.geo.state == nt_layer::windows::ShowState::Minimized);
                    let plan = match a[0] {
                        sel::LEAVE if a[2] != 0 && (!gone || destroying) => 0,
                        sel::LEAVE => input.leave(windows, hwnd),
                        sel::DROP_FOCUS => input.drop_focus(windows, hwnd),
                        _ => input.restored(windows, hwnd),
                    };
                    // The foreground handed on to another thread's window:
                    // that thread activates it at its next message
                    // retrieval, as the user's choice would (D367).
                    let next = input.take_handoff();
                    if next != 0 {
                        let now = self.now_ms();
                        crate::geometry::queue_private(&mut ui, next, private::FOREGROUND, 0, 0, now);
                    }
                    plan
                };
                self.after_change();
                Ok(plan)
            }
            sel::NEXT => {
                let (plan, record, wpos) = (a[1], a[2], a[3]);
                let step = lock(&self.windows).input.next(plan);
                let Some(step) = step else { return Ok(0) };
                let r = match step {
                    Step::Send { hwnd, msg, wp, lp } => FocusStep {
                        kind: sel::STEP_SEND,
                        hwnd,
                        message: u64::from(msg),
                        wparam: wp,
                        lparam: lp,
                        ..FocusStep::default()
                    },
                    Step::ZTop { hwnd, nested } => {
                        // WM_WINDOWPOSCHANGING(SWP_NOSIZE | SWP_NOMOVE),
                        // HWND_TOP, with a zero rectangle (Task 25 run r2,
                        // show-trace-overlapped: poschanging:0,0,0,0 swp:3).
                        let p = WindowPos { hwnd, flags: 3, ..WindowPos::default() };
                        self.mem.write_pod(GuestPtr::new(wpos), &p).map_err(|_| BAD_POINTER)?;
                        FocusStep { kind: sel::STEP_ZTOP, hwnd, nested: u64::from(nested), ..FocusStep::default() }
                    }
                };
                self.mem.write_pod(GuestPtr::<FocusStep>::new(record), &r).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::ZORDER => {
                let (hwnd, nested) = (a[1], a[2] != 0);
                if nested {
                    return Ok(0);
                }
                Ok(u64::from(lock(&self.windows).windows.bring_to_top(hwnd)))
            }
            sel::FLASH => {
                let (hwnd, flags) = (a[1], a[2] as u32);
                let (prev, root) = {
                    let mut ui = lock(&self.windows);
                    let root = ui.windows.root(hwnd).map_err(|_| INVALID_PARAMETER)?;
                    let w = ui.windows.get_mut(hwnd).map_err(|_| INVALID_PARAMETER)?;
                    let prev = if w.flashing { 0 } else { 0x8000 };
                    w.flashing = flags != 0;
                    (prev, root)
                };
                // FLASHW_CAPTION or FLASHW_TRAY: the compositor's attention
                // request, as for the foreground lock (D367).
                if flags & 3 != 0 && !self.video(Video::Attention { id: root }) {
                    self.log(&format!("SDL attention for {root:#x} failed"));
                }
                Ok(prev)
            }
            sel::LOCK_UPDATE => {
                let hwnd = a[1];
                let repaint = {
                    let mut ui = lock(&self.windows);
                    let held = ui.windows.locked;
                    let held = if held != 0 && ui.windows.get(held).is_ok() { held } else { 0 };
                    if hwnd == 0 {
                        if held == 0 {
                            return Err(INVALID_PARAMETER);
                        }
                        let drawn = ui.windows.lock_drawn;
                        ui.windows.locked = 0;
                        ui.windows.lock_drawn = false;
                        drawn.then_some(held)
                    } else {
                        ui.windows.get(hwnd)?;
                        if held != 0 {
                            return Err(INVALID_PARAMETER);
                        }
                        ui.windows.locked = hwnd;
                        ui.windows.lock_drawn = false;
                        None
                    }
                };
                // What was drawn while locked did not show: the window and
                // its children are repainted (Windows' documentation); with
                // nothing drawn nothing is sent (run r3 desk-unlock-trace -).
                if let Some(h) = repaint {
                    let flags = crate::paint::RDW_INVALIDATE | crate::paint::RDW_ERASE | crate::paint::RDW_ALLCHILDREN;
                    let _ = self.redraw_one(h, None, flags);
                }
                Ok(1)
            }
            sel::RELEASE_CAPTURE | sel::CANCEL_MODE => {
                let (hwnd, at) = if a[0] == sel::RELEASE_CAPTURE { (0, a[1]) } else { (a[1], a[2]) };
                check(at)?;
                let plan = {
                    let mut ui = lock(&self.windows);
                    let Desktop { windows, input, .. } = &mut *ui;
                    // WM_CANCELMODE releases only that window's capture.
                    if hwnd != 0 && input.state(tid).capture != hwnd {
                        0
                    } else {
                        input.set_capture(windows, tid, 0)?.1
                    }
                };
                self.give_plan(at, plan)?;
                Ok(1)
            }
            sel::ATTACH => {
                let (from, to, on) = (a[1] as u32, a[2] as u32, a[3] != 0);
                let mut ui = lock(&self.windows);
                let Desktop { input, queues, .. } = &mut *ui;
                input.attach(from, to, on, |t| queues.has(t))?;
                Ok(1)
            }
            sel::THREAD_INPUT => {
                let r = {
                    let ui = lock(&self.windows);
                    let (s, tid) = match a[1] as u32 {
                        0 => ui.input.foreground_state(),
                        t if ui.queues.has(t) => (ui.input.state(t), t),
                        _ => return Err(INVALID_PARAMETER),
                    };
                    let mut r = ThreadInput {
                        active: s.active,
                        focus: s.focus,
                        capture: s.capture,
                        move_size: s.move_size,
                        flags: if s.move_size != 0 { GUI_INMOVESIZE } else { 0 },
                        ..ThreadInput::default()
                    };
                    if let Some(c) = s.caret {
                        r.caret = c.hwnd;
                        let (right, bottom) = (c.x.saturating_add(c.width), c.y.saturating_add(c.height));
                        r.caret_rect = nt_types::abi::Rect { left: c.x, top: c.y, right, bottom };
                        r.flags |= if c.hidden == 0 { GUI_CARETBLINKING } else { 0 };
                    }
                    if let Some(t) = ui.menus.tracking(tid) {
                        r.menu_owner = t.owner;
                        // The owner's menu bar, else a popup.
                        let bar = ui.windows.get(t.owner).is_ok_and(|w| w.menu == t.menu);
                        r.flags |= GUI_INMENUMODE | if bar { 0 } else { GUI_POPUPMENUMODE };
                    }
                    r
                };
                self.mem.write_pod(GuestPtr::<ThreadInput>::new(a[2]), &r).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::ATTACHED => {
                let ui = lock(&self.windows);
                let t = a[1] as u32;
                Ok(u64::from(if t == 0 { ui.input.attached(tid) } else { ui.input.same_state(tid, t) }))
            }
            sel::MOVE_SIZE => {
                lock(&self.windows).input.set_move_size(tid, a[1]);
                Ok(1)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// After a logical change: while the process holds the native focus, a
    /// new foreground window's toplevel is asked to be raised (an
    /// xdg-activation request through SDL, D367); the compositor's answer
    /// comes back as a focus event, or never.
    fn after_change(&self) {
        let now = self.now_ms();
        let (fg, asked) = {
            let mut ui = lock(&self.windows);
            let fg = ui.input.foreground_window();
            let asked = ui.input.native && fg != 0 && fg != ui.input.native_window;
            if asked {
                ui.input.native_window = fg;
                ui.input.asked_focus(fg, now);
            }
            (fg, asked)
        };
        if asked && !self.video(Video::Raise { id: fg }) {
            self.log(&format!("SDL raise of {fg:#x} failed"));
        }
    }

    /// A restriction met at run time (D376), logged once per process and kind.
    pub(crate) fn restriction(&self, row: &str, category: &str, detail: &str) {
        let first = lock(&self.windows).input.note_restriction(row);
        if first {
            self.log(&format!("restriction {row} {category}: {detail}"));
        }
    }

    fn relation_op(&self, a: [u64; 12]) -> R {
        let (hwnd, which) = (a[0], a[1]);
        let tid = self.tid();
        match which {
            rel::GET_WINDOW => {
                let ui = lock(&self.windows);
                if hwnd == DESKTOP_HWND {
                    // The desktop window's child is the topmost top-level window.
                    return Ok(if a[2] == 5 { ui.windows.top_level().first().copied().unwrap_or(0) } else { 0 });
                }
                Ok(ui.windows.get_window(hwnd, a[2] as u32)?)
            }
            rel::ANCESTOR => {
                if a[2] == 0 || a[2] > GA_ROOTOWNER {
                    return Err(INVALID_PARAMETER);
                }
                if hwnd == DESKTOP_HWND {
                    return Ok(0);
                }
                let ui = lock(&self.windows);
                let w = ui.windows.get(hwnd)?;
                Ok(match a[2] {
                    GA_PARENT => {
                        if w.parent != 0 {
                            w.parent
                        } else if w.message_only {
                            // Windows gives its hidden message root; minwine
                            // has none (D544).
                            0
                        } else {
                            DESKTOP_HWND
                        }
                    }
                    GA_ROOT => ui.windows.root(hwnd)?,
                    _ => ui.windows.root_owner(hwnd)?,
                })
            }
            rel::IS_CHILD => {
                let ui = lock(&self.windows);
                if hwnd != DESKTOP_HWND {
                    ui.windows.get(hwnd)?;
                }
                if a[2] != DESKTOP_HWND {
                    ui.windows.get(a[2])?;
                }
                Ok(u64::from(ui.windows.is_child(hwnd, a[2])))
            }
            rel::LAST_POPUP => Ok(lock(&self.windows).windows.last_active_popup(hwnd)?),
            rel::TOP_LEVEL | rel::CHILDREN | rel::OWNED => {
                let (list, out, cap) = {
                    let ui = lock(&self.windows);
                    if which == rel::OWNED {
                        ui.windows.get(hwnd)?;
                        (ui.windows.owned_by(hwnd), a[2], a[3])
                    } else if which == rel::CHILDREN {
                        let l = if hwnd == DESKTOP_HWND {
                            ui.windows.top_level()
                        } else {
                            ui.windows.get(hwnd)?.children.clone()
                        };
                        (l, a[2], a[3])
                    } else {
                        let t = a[2] as u32;
                        // Other processes' top-level windows too (D538).
                        let foreign: Vec<u64> = ui
                            .windows
                            .foreign_top_level()
                            .into_iter()
                            .filter(|f| t == 0 || f.tid == t)
                            .map(|f| f.hwnd)
                            .collect();
                        if t != 0
                            && !ui.queues.has(t)
                            && ui.windows.thread_top_level(t).is_empty()
                            && foreign.is_empty()
                        {
                            return Err(INVALID_PARAMETER);
                        }
                        let mut l = if t == 0 { ui.windows.top_level() } else { ui.windows.thread_top_level(t) };
                        l.extend(foreign);
                        (l, a[3], a[4])
                    }
                };
                let n = list.len().min(cap as usize);
                // `u64` handles (D694): the guest reads a `GuestSlice<u64>`.
                let b: Vec<u8> = list[..n].iter().flat_map(guest_mem::to_bytes).collect();
                if n > 0 {
                    self.mem.write(out, &b).map_err(|_| BAD_POINTER)?;
                }
                Ok(list.len() as u64)
            }
            rel::OWNER_HIDDEN => {
                let mut ui = lock(&self.windows);
                let w = ui.windows.get_mut(hwnd)?;
                match a[2] {
                    0 => w.owner_hidden = false,
                    1 => w.owner_hidden = true,
                    _ => {}
                }
                Ok(u64::from(w.owner_hidden))
            }
            rel::FROM_DC => {
                let g = lock(&self.gdi);
                Ok(match g.dc(a[2]).map(|d| &d.kind) {
                    Some(gdi::objects::DcKind::Window(w)) => w.hwnd,
                    Some(gdi::objects::DcKind::Screen) => DESKTOP_HWND,
                    _ => 0,
                })
            }
            rel::DESTROYING => {
                let ui = lock(&self.windows);
                Ok(u64::from(ui.windows.get(hwnd)?.phase == nt_layer::windows::Phase::Destroying))
            }
            rel::NOTE => {
                let mut ui = lock(&self.windows);
                if ui.windows.is_foreign(hwnd) {
                    return Err(5);
                }
                let note = ui.windows.get_mut(hwnd)?.notes.get_mut(a[2] as usize).ok_or(INVALID_PARAMETER)?;
                let (old, mask) = (*note, a[3] as u32);
                *note = old & !mask | a[4] as u32 & mask;
                Ok(u64::from(old))
            }
            rel::FROM_POINT => self.window_from_point(tid, a[2] as i32, a[3] as i32),
            rel::CHILD_FROM_POINT => self.child_from_point(tid, hwnd, a[2] as i32, a[3] as i32, a[4]),
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// Class names, GetClassInfoEx, FindWindowEx and GetDlgItem (D366, run
    /// r3 own-classname-*, own-classinfo-*, own-find*-, own-dlgitem-*).
    fn class_op(&self, a: [u64; 12]) -> R {
        use nt_types::window::class as sel;
        let pid = self.ctx.pid;
        match a[0] {
            sel::NAME => {
                let (hwnd, buf, count) = (a[1], a[2], a[3]);
                // The desktop window's class is the system class #32769.
                let name: Vec<u16> = if hwnd == DESKTOP_HWND {
                    "#32769".encode_utf16().collect()
                } else {
                    let ui = lock(&self.windows);
                    match ui.windows.foreign(hwnd) {
                        // Another process's window: the table's name (D538).
                        Some(f) => f.class,
                        None => {
                            let w = ui.windows.get(hwnd)?;
                            ui.windows.class(w.class)?.name.encode_utf16().collect()
                        }
                    }
                };
                if count == 0 {
                    return Err(122);
                }
                let n = name.len().min(count as usize - 1);
                let mut b: Vec<u8> = name[..n].iter().flat_map(|u| u.to_le_bytes()).collect();
                b.extend_from_slice(&[0, 0]);
                self.mem.write(buf, &b).map_err(|_| BAD_POINTER)?;
                Ok(n as u64)
            }
            sel::INFO => {
                let (instance, name, out, flags) = (a[1], a[2], a[3], a[4]);
                let create = flags & sel::INFO_CREATE != 0;
                let mut ui = lock(&self.windows);
                let atom = if create {
                    ui.windows.find(&*self.mem, name, instance, pid)
                } else {
                    ui.windows.find_info(&*self.mem, name, instance, pid)
                }
                .map_err(|_| 1411u32)?;
                // The procedure as the caller's character set has it, a handle
                // for the other set's (D1103).
                let c = ui.windows.class(atom)?;
                let (proc, unicode) = (c.proc, c.unicode);
                let proc = ui.windows.proc_value(proc, unicode, flags & sel::INFO_ANSI == 0, true);
                let c = ui.windows.class(atom)?;
                let b = to_bytes(&WndClassExW {
                    style: c.style,
                    wnd_proc: proc,
                    cls_extra: c.class_extra.len() as i32,
                    wnd_extra: c.window_extra as i32,
                    // The instance asked for, also for a global class (D1103).
                    instance: if create { c.instance } else { instance },
                    icon: c.icon,
                    cursor: c.cursor,
                    background: c.brush,
                    menu_name: c.menu,
                    icon_sm: c.small_icon,
                    ..WndClassExW::default()
                });
                drop(ui);
                // cbSize and lpszClassName stay the caller's: two writes,
                // around them (D688 rule 10).
                let out = GuestPtr::<WndClassExW>::new(out);
                let (from, to) = (offset_of!(WndClassExW, style), offset_of!(WndClassExW, class_name));
                let at = field!(out, WndClassExW.style).addr();
                self.mem.write(at, &b[from..to]).map_err(|_| BAD_POINTER)?;
                let at = field!(out, WndClassExW.icon_sm).addr();
                self.mem.write(at, &b[offset_of!(WndClassExW, icon_sm)..]).map_err(|_| BAD_POINTER)?;
                Ok(u64::from(atom))
            }
            sel::FIND => {
                let (parent, after, class_arg, title) = (a[1], a[2], a[3], a[4]);
                let title = if title != 0 { Some(nt_layer::windows::wide_units(&*self.mem, title)?) } else { None };
                // A class given by name also matches another process's
                // windows, by that name (D538); an atom is this process's.
                let class_name =
                    if class_arg > 0xFFFF { Some(nt_layer::windows::wide_units(&*self.mem, class_arg)?) } else { None };
                let ui = lock(&self.windows);
                let class = if class_arg != 0 {
                    match ui.windows.find(&*self.mem, class_arg, 0, pid) {
                        Ok(c) => Some(Some(c)),
                        // A class unknown here matches none of this
                        // process's windows.
                        Err(_) => Some(None),
                    }
                } else {
                    None
                };
                // Parent 0 searches the top-level windows and then the
                // message-only ones; the desktop window only the top-level
                // ones, HWND_MESSAGE only the message-only ones (D544, runs
                // r1 and r2 of m9_second_instance).
                let message = crate::windows::is_hwnd_message(parent);
                let top = parent == 0 || parent == DESKTOP_HWND;
                let (list, foreign) = if message {
                    (ui.windows.message_only(), ui.windows.foreign_message_only())
                } else if top {
                    let mut list = ui.windows.top_level();
                    let mut foreign = ui.windows.foreign_top_level();
                    if parent == 0 {
                        list.extend(ui.windows.message_only());
                        foreign.extend(ui.windows.foreign_message_only());
                    }
                    (list, foreign)
                } else {
                    (ui.windows.get(parent)?.children.clone(), Vec::new())
                };
                if after != 0 && ui.windows.get(after).is_err() && !foreign.iter().any(|f| f.hwnd == after) {
                    return Err(1400);
                }
                let fold = |t: &[u16]| String::from_utf16_lossy(t).to_uppercase();
                // This process's windows, then the other processes' (D538).
                let mut past = after == 0;
                for &h in &list {
                    if !past {
                        past = h == after;
                        continue;
                    }
                    let Ok(w) = ui.windows.get(h) else { continue };
                    if class.is_some_and(|c| c != Some(w.class)) {
                        continue;
                    }
                    if let Some(t) = &title
                        && fold(t) != fold(&w.text)
                    {
                        continue;
                    }
                    return Ok(h);
                }
                if class_arg != 0 && class_name.is_none() {
                    return Ok(0);
                }
                for f in &foreign {
                    if !past {
                        past = f.hwnd == after;
                        continue;
                    }
                    if class_name.as_ref().is_some_and(|c| fold(c) != fold(&f.class)) {
                        continue;
                    }
                    if let Some(t) = &title
                        && fold(t) != fold(&f.title)
                    {
                        continue;
                    }
                    return Ok(f.hwnd);
                }
                Ok(0)
            }
            sel::DLG_ITEM => {
                let (hwnd, id) = (a[1], a[2]);
                let ui = lock(&self.windows);
                let w = ui.windows.get(hwnd)?;
                for &k in &w.children {
                    if ui.windows.get(k).is_ok_and(|c| c.menu == id) {
                        return Ok(k);
                    }
                }
                Err(1421)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// Window properties (D366): any thread of the process, the desktop
    /// window's included.
    fn prop_op(&self, a: [u64; 12]) -> R {
        use nt_layer::windows::PropName;
        let (hwnd, which, name) = (a[0], a[1], a[2]);
        let name_of = || -> std::result::Result<Option<PropName>, u32> {
            Ok(match name {
                0 => None,
                n if n <= 0xFFFF => Some(PropName::Atom(n as u16)),
                n => Some(PropName::Text(nt_layer::windows::wide_units(&*self.mem, n)?)),
            })
        };
        match which {
            prop::GET => {
                // A NULL name: 0, no error (run r3 prop-get-null-name).
                let Some(n) = name_of()? else { return Ok(0) };
                Ok(lock(&self.windows).windows.get_prop(hwnd, DESKTOP_HWND, &n)?)
            }
            prop::SET => {
                let Some(n) = name_of()? else { return Err(INVALID_PARAMETER) };
                lock(&self.windows).windows.set_prop(hwnd, DESKTOP_HWND, &n, a[3])?;
                Ok(1)
            }
            prop::REMOVE => {
                let Some(n) = name_of()? else { return Ok(0) };
                Ok(lock(&self.windows).windows.remove_prop(hwnd, DESKTOP_HWND, &n)?)
            }
            prop::LIST => {
                let list = lock(&self.windows).windows.props(hwnd, DESKTOP_HWND)?;
                let n = list.len().min(a[4] as usize);
                let b: Vec<u8> = list[..n]
                    .iter()
                    .flat_map(|&(atom, value)| guest_mem::to_bytes(&PropEntry { atom: u64::from(atom), value }))
                    .collect();
                if n > 0 {
                    self.mem.write(a[3], &b).map_err(|_| BAD_POINTER)?;
                }
                Ok(list.len() as u64)
            }
            prop::ATOM_NAME => {
                let ui = lock(&self.windows);
                let t = ui.windows.atom_name(name as u16).ok_or(INVALID_PARAMETER)?.to_vec();
                drop(ui);
                let cap = a[4] as usize;
                if cap == 0 {
                    return Ok(t.len() as u64);
                }
                let k = t.len().min(cap - 1);
                let mut b: Vec<u8> = t[..k].iter().flat_map(|u| u.to_le_bytes()).collect();
                b.extend_from_slice(&[0, 0]);
                self.mem.write(a[3], &b).map_err(|_| BAD_POINTER)?;
                Ok(k as u64)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// WindowFromPoint (D366): the deepest visible window of the process at
    /// a screen point of the caller's view; 0 off the process's windows.
    /// Window regions and layered windows' transparent parts let the point
    /// through, as Windows' hit test does (M9 Task 46, D443).
    fn window_from_point(&self, tid: u32, x: i32, y: i32) -> R {
        self.display_ready();
        let ui = lock(&self.windows);
        let keyed = |root: u64, px: i32, py: i32, key: u32| self.pixel_is(root, px, py, crate::shape::rgb_of(key));
        for h in ui.windows.top_level() {
            let Ok(w) = ui.windows.get(h) else { continue };
            if !w.visible {
                continue;
            }
            let r = self.rect_for_caller(&ui, tid, h)?;
            if x >= r.left
                && x < r.right
                && y >= r.top
                && y < r.bottom
                && ui.windows.takes_point(h, x - r.left, y - r.top, &keyed).unwrap_or(true)
            {
                return Ok(self.deepest(&ui, h, x - r.left, y - r.top, CWP_SKIPINVISIBLE | CWP_HITTEST));
            }
        }
        Ok(0)
    }

    /// The deepest child of `hwnd` at a point relative to `hwnd`'s window
    /// rectangle (children come with Task 26's child windows); under
    /// [`CWP_HITTEST`] a child's window region and layered transparency
    /// count (D443).
    fn deepest(&self, ui: &Desktop, hwnd: u64, x: i32, y: i32, skip: u64) -> u64 {
        let Ok(w) = ui.windows.get(hwnd) else { return hwnd };
        let c = w.geo.client;
        let (cx, cy) = (x - c.left, y - c.top);
        let keyed = |root: u64, px: i32, py: i32, key: u32| self.pixel_is(root, px, py, crate::shape::rgb_of(key));
        for &k in &w.children {
            let Ok(cw) = ui.windows.get(k) else { continue };
            if (skip & CWP_SKIPINVISIBLE != 0 && !cw.visible)
                || (skip & CWP_SKIPDISABLED != 0 && cw.style & nt_layer::windows::WS_DISABLED != 0)
                || (skip & CWP_SKIPTRANSPARENT != 0 && cw.ex_style & WS_EX_TRANSPARENT != 0)
            {
                continue;
            }
            let r = cw.geo.rect;
            if cx >= r.left
                && cx < r.right
                && cy >= r.top
                && cy < r.bottom
                && (skip & CWP_HITTEST == 0
                    || ui.windows.takes_point(k, cx - r.left, cy - r.top, &keyed).unwrap_or(true))
            {
                return self.deepest(ui, k, cx - r.left, cy - r.top, skip);
            }
        }
        hwnd
    }

    /// ChildWindowFromPointEx (D366, run r3 own-cwfp-*): direct children
    /// only; the parent when no child has the point, 0 outside the parent.
    fn child_from_point(&self, tid: u32, hwnd: u64, x: i32, y: i32, flags: u64) -> R {
        let _ = tid;
        let ui = lock(&self.windows);
        let w = ui.windows.get(hwnd)?;
        let c = w.geo.client;
        if x < 0 || y < 0 || x >= c.width() || y >= c.height() {
            return Ok(0);
        }
        let keyed = |root: u64, px: i32, py: i32, key: u32| self.pixel_is(root, px, py, crate::shape::rgb_of(key));
        for &k in &w.children {
            let Ok(cw) = ui.windows.get(k) else { continue };
            if (flags & CWP_SKIPINVISIBLE != 0 && !cw.visible)
                || (flags & CWP_SKIPDISABLED != 0 && cw.style & nt_layer::windows::WS_DISABLED != 0)
                || (flags & CWP_SKIPTRANSPARENT != 0 && cw.ex_style & WS_EX_TRANSPARENT != 0)
            {
                continue;
            }
            let r = cw.geo.rect;
            // user32's mouse hit test asks with CWP_HITTEST: a window
            // region and layered transparency let the point through (D443).
            if x >= r.left
                && x < r.right
                && y >= r.top
                && y < r.bottom
                && (flags & CWP_HITTEST == 0
                    || ui.windows.takes_point(k, x - r.left, y - r.top, &keyed).unwrap_or(true))
            {
                return Ok(k);
            }
        }
        Ok(hwnd)
    }
}
