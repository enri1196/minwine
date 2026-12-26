//! The plans against native run r3 of `m9_focus_probe` (run 44389690549,
//! `docs/m9-evidence/task26-focus-probe-r3-windows`). Expected traces are
//! r3's lines in the probe's notation, without the shell's and the DWM's
//! messages (WM_GETICON, 0xC0C3, 0x90, WM_DWMNCRENDERINGCHANGED, D367) and
//! with the z-order step (`posing:0x3` and, when the order changes,
//! `posed:0x1803`) written `ztop`.

use super::*;
use crate::CallCtx;
use crate::windows::{Class, WS_VISIBLE};

struct World {
    w: Windows,
    input: Input,
    names: Vec<(u64, &'static str)>,
}

fn class() -> Class {
    Class {
        pid: 1,
        instance: 1,
        name: "M9Fo".into(),
        proc: 0x1000,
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
    }
}

impl World {
    fn new() -> World {
        let mut w = Windows::default();
        w.register(class()).unwrap();
        World { w, input: Input::default(), names: Vec::new() }
    }

    /// A live top-level window of thread `tid`, visible or not.
    fn window(&mut self, name: &'static str, tid: u32, visible: bool) -> u64 {
        let atom = 0xC000;
        let h = self.w.reserve(atom, CallCtx { pid: 1, tid }, 0x00CF_0000, 0, 0, 100, 100).unwrap();
        let x = self.w.get_mut(h).unwrap();
        x.phase = Phase::Live;
        x.visible = visible;
        if visible {
            x.style |= WS_VISIBLE;
        }
        self.names.push((h, name));
        h
    }

    fn name(&self, h: u64) -> String {
        if h == 0 {
            return "0".into();
        }
        self.names.iter().find(|(x, _)| *x == h).map_or_else(|| format!("{h:#x}"), |(_, n)| (*n).into())
    }

    /// Run plan `id`, rendering it in the probe's notation; z-order steps
    /// move the window when they are not nested.
    fn run(&mut self, id: u64) -> String {
        let mut out = Vec::new();
        while let Some(s) = self.input.next(id) {
            match s {
                Step::ZTop { hwnd, nested } => {
                    if !nested {
                        self.w.bring_to_top(hwnd);
                    }
                    out.push(format!("{}.ztop", self.name(hwnd)));
                }
                Step::Send { hwnd, msg, wp, lp } => {
                    let n = self.name(hwnd);
                    let item = match msg {
                        WM_NCACTIVATE if lp == 0 => format!("ncact:{wp}"),
                        WM_NCACTIVATE => format!("ncact:{wp},{}", self.name(lp)),
                        WM_ACTIVATE => format!("act:{},{},{}", wp & 0xFFFF, wp >> 16, self.name(lp)),
                        WM_ACTIVATEAPP => format!("actapp:{wp},{lp}"),
                        WM_KILLFOCUS => format!("killfocus:{}", self.name(wp)),
                        WM_SETFOCUS => format!("setfocus:{}", self.name(wp)),
                        WM_IME_SETCONTEXT => format!("imectx:{wp}"),
                        WM_IME_NOTIFY => format!("imenotify:{wp}"),
                        WM_CAPTURECHANGED => format!("capchg:{}", self.name(lp)),
                        m => format!("{m:#x}"),
                    };
                    out.push(format!("{n}.{item}"));
                }
            }
        }
        out.join(" ")
    }

    fn state(&self, tid: u32) -> String {
        let s = self.input.state(tid);
        format!(
            "active={} focus={} fg={} capture={}",
            self.name(s.active),
            self.name(s.focus),
            self.name(self.input.foreground_window()),
            self.name(s.capture)
        )
    }
}

const T: u32 = 10;
const O_T: u32 = 20;

/// act-show-a, act-show-b-noactivate, act-setfocus-b, act-setfocus-null,
/// act-setfocus-b-again, act-setforeground-a.
#[test]
fn showing_focusing_and_the_foreground_follow_run_r3() {
    let mut x = World::new();
    let a = x.window("A", T, true);
    let p = x.input.pos_activate(&mut x.w, a, true);
    assert_eq!(x.run(p), "A.ztop A.actapp:1,0 A.ncact:1 A.act:1,0,0 A.imectx:1 A.imenotify:2 A.setfocus:0");
    assert_eq!(x.state(T), "active=A focus=A fg=A capture=0");
    let b = x.window("B", T, true);
    // SetActiveWindow of the active window: nothing (act-setactive-a).
    assert_eq!(x.input.set_active(&mut x.w, T, a), Ok((a, 0)));
    // SetFocus(B): activation, then the focus again (act-setfocus-b B 0).
    let (prev, p) = x.input.set_focus(&mut x.w, T, b).unwrap();
    assert_eq!(prev, b);
    assert_eq!(
        x.run(p),
        "A.ncact:0,B A.act:0,0,B B.ztop B.ncact:1,A B.act:1,0,A A.killfocus:B A.imectx:0 B.imectx:1 \
         A.imenotify:1 B.imenotify:2 B.setfocus:A B.killfocus:B B.imectx:0 B.imectx:1 B.setfocus:B"
    );
    assert_eq!(x.state(T), "active=B focus=B fg=B capture=0");
    let (prev, p) = x.input.set_focus(&mut x.w, T, 0).unwrap();
    assert_eq!((prev, x.run(p).as_str()), (b, "B.killfocus:0 B.imectx:0 B.imenotify:1"));
    assert_eq!(x.state(T), "active=B focus=0 fg=B capture=0");
    let (prev, p) = x.input.set_focus(&mut x.w, T, b).unwrap();
    assert_eq!((prev, x.run(p).as_str()), (0, "B.imectx:1 B.imenotify:2 B.setfocus:0"));
    let (r, p) = x.input.set_foreground(&mut x.w, a, false).unwrap();
    assert_eq!(r, Foreground::Done);
    assert_eq!(
        x.run(p),
        "B.ncact:0,A B.act:0,0,A A.ztop A.ncact:1,B A.act:1,0,B B.killfocus:A B.imectx:0 A.imectx:1 \
         B.imenotify:1 A.imenotify:2 A.setfocus:B"
    );
    assert_eq!(x.state(T), "active=A focus=A fg=A capture=0");
    assert_eq!(x.w.zorder()[0], a);
}

/// act-minimize-active, act-restore, act-hide-active, act-destroy-last.
#[test]
fn minimizing_restoring_hiding_and_destroying_follow_run_r3() {
    let mut x = World::new();
    let b = x.window("B", T, true);
    let a = x.window("A", T, true);
    let p = x.input.pos_activate(&mut x.w, a, true);
    x.run(p);
    // Minimizing: the focus goes first, the activation after the move.
    let p = x.input.drop_focus(&mut x.w, a);
    assert_eq!(x.run(p), "A.killfocus:0 A.imectx:0 A.imenotify:1");
    x.w.get_mut(a).unwrap().geo.state = ShowState::Minimized;
    let p = x.input.leave(&mut x.w, a);
    assert_eq!(
        x.run(p),
        "A.ncact:2097152,B A.act:0,32,B B.ztop B.ncact:1,A B.act:1,0,A B.imectx:1 B.imenotify:2 B.setfocus:0"
    );
    assert_eq!(x.state(T), "active=B focus=B fg=B capture=0");
    // Restoring: activated inside its SetWindowPos, then WM_ACTIVATE again.
    x.w.get_mut(a).unwrap().geo.state = ShowState::Normal;
    let p = x.input.pos_activate(&mut x.w, a, true);
    assert_eq!(
        x.run(p),
        "B.ncact:0,A B.act:0,0,A A.ztop A.ncact:1,B A.act:1,0,B B.killfocus:A B.imectx:0 A.imectx:1 \
         B.imenotify:1 A.imenotify:2 A.setfocus:B"
    );
    let p = x.input.restored(&mut x.w, a);
    assert_eq!(x.run(p), "A.act:1,0,0");
    // Hiding the active window activates the next one.
    x.w.get_mut(a).unwrap().visible = false;
    let p = x.input.leave(&mut x.w, a);
    assert_eq!(
        x.run(p),
        "A.ncact:0,B A.act:0,0,B B.ztop B.ncact:1,A B.act:1,0,A A.killfocus:B A.imectx:0 B.imectx:1 \
         A.imenotify:1 B.imenotify:2 B.setfocus:A"
    );
    // The last window destroyed (A went before it in r3): nothing is active.
    x.w.release(a).unwrap();
    x.input.forget(&x.w, a);
    x.w.get_mut(b).unwrap().phase = Phase::Destroying;
    let p = x.input.leave(&mut x.w, b);
    assert_eq!(x.run(p), "B.ncact:0 B.act:0,0,0 B.actapp:0,0 B.killfocus:0 B.imectx:0 B.imenotify:1");
    assert_eq!(x.state(T), "active=0 focus=0 fg=0 capture=0");
    // The foreground went to another client with the last window.
    assert!(!x.input.native);
}

/// act-setfocus-*, act-setactive-* errors and refusals.
#[test]
fn errors_and_refusals_follow_run_r3() {
    let mut x = World::new();
    let a = x.window("A", T, true);
    let o = x.window("O", O_T, true);
    let p = x.input.pos_activate(&mut x.w, a, true);
    x.run(p);
    assert_eq!(x.input.set_focus(&mut x.w, T, 0x4d57_0000_0001_0099), Err(INVALID_WINDOW));
    assert_eq!(x.input.set_focus(&mut x.w, T, o), Err(ACCESS_DENIED));
    assert_eq!(x.input.set_active(&mut x.w, T, o), Ok((0, 0)));
    assert_eq!(x.input.set_active(&mut x.w, T, 0), Ok((0, 0)));
    assert_eq!(x.input.set_active(&mut x.w, T, 0x4d57_0000_0001_0099), Err(INVALID_WINDOW));
    assert_eq!(x.input.set_foreground(&mut x.w, 0, false), Err(INVALID_WINDOW));
    x.w.get_mut(a).unwrap().style |= WS_DISABLED;
    let p = x.input.drop_focus(&mut x.w, a);
    assert_eq!(x.run(p), "A.killfocus:0 A.imectx:0 A.imenotify:1");
    assert_eq!(x.input.set_focus(&mut x.w, T, a), Err(INVALID_PARAMETER));
    assert_eq!(x.state(T), "active=A focus=0 fg=A capture=0");
}

/// thr-other-show, thr-setforeground-other, thr-setforeground-a,
/// thr-attach, thr-attached-setfocus-other, thr-detach.
#[test]
fn threads_and_attached_input_follow_run_r3() {
    let mut x = World::new();
    let a = x.window("A", T, true);
    // The process is not foreground (another client has the focus).
    let p = x.input.native_lost(&mut x.w);
    assert_eq!(p, 0);
    let p = x.input.pos_activate(&mut x.w, a, true);
    x.run(p);
    let o = x.window("O", O_T, true);
    let p = x.input.pos_activate(&mut x.w, o, true);
    assert_eq!(x.run(p), "O.ztop O.actapp:1,0 O.ncact:0 O.act:1,0,0 O.imectx:1 O.imenotify:2 O.setfocus:0");
    assert_eq!(x.state(T), "active=A focus=A fg=0 capture=0");
    assert_eq!(x.state(O_T), "active=O focus=O fg=0 capture=0");
    // The user focuses the process natively on O (no lock then).
    x.input.native = true;
    let (_, p) = x.input.set_foreground(&mut x.w, o, false).unwrap();
    assert_eq!(x.run(p), "O.ncact:1 O.ztop");
    assert_eq!(x.state(T), "active=A focus=A fg=O capture=0");
    let (_, p) = x.input.set_foreground(&mut x.w, a, false).unwrap();
    assert_eq!(
        x.run(p),
        format!("A.ncact:1,A O.ncact:0 O.act:0,0,0 O.actapp:0,{T} O.killfocus:0 O.imectx:0 O.imenotify:1 A.ztop")
    );
    assert_eq!(x.state(O_T), "active=0 focus=0 fg=A capture=0");
    // Attaching: one state, the foreground one's.
    let exists = |t: u32| t == T || t == O_T;
    assert_eq!(x.input.attach(T, T, true, exists), Err(INVALID_PARAMETER));
    assert_eq!(x.input.attach(T, 0, true, exists), Err(INVALID_PARAMETER));
    assert_eq!(x.input.attach(T, 999, true, exists), Err(INVALID_PARAMETER));
    x.input.attach(T, O_T, true, exists).unwrap();
    assert_eq!(x.state(O_T), "active=A focus=A fg=A capture=0");
    let (prev, p) = x.input.set_focus(&mut x.w, T, o).unwrap();
    assert_eq!(prev, o);
    assert_eq!(
        x.run(p),
        format!(
            "A.ncact:0,O A.act:0,0,O O.ztop A.actapp:0,{T} O.actapp:1,0 O.ncact:1,A O.act:1,0,A \
             A.killfocus:O A.imectx:0 A.imenotify:1 O.imectx:1 O.imenotify:2 O.setfocus:A O.killfocus:O \
             O.imectx:0 O.imectx:1 O.setfocus:O"
        )
    );
    x.input.attach(T, O_T, false, exists).unwrap();
    assert_eq!(x.state(T), "active=0 focus=0 fg=O capture=0");
    assert_eq!(x.state(O_T), "active=O focus=O fg=O capture=0");
    assert_eq!(x.input.attach(T, O_T, false, exists), Err(INVALID_PARAMETER));
}

/// cap-*.
#[test]
fn capture_follows_run_r3() {
    let mut x = World::new();
    let a = x.window("A", T, true);
    let b = x.window("B", T, true);
    let o = x.window("O", O_T, true);
    assert_eq!(x.input.set_capture(&x.w, T, a), Ok((0, 0)));
    let (prev, p) = x.input.set_capture(&x.w, T, a).unwrap();
    assert_eq!((prev, x.run(p).as_str()), (a, "A.capchg:A"));
    let (prev, p) = x.input.set_capture(&x.w, T, b).unwrap();
    assert_eq!((prev, x.run(p).as_str()), (a, "A.capchg:B"));
    let (prev, p) = x.input.set_capture(&x.w, T, 0).unwrap();
    assert_eq!((prev, x.run(p).as_str()), (b, "B.capchg:0"));
    assert_eq!(x.input.set_capture(&x.w, T, 0), Ok((0, 0)));
    assert_eq!(x.input.set_capture(&x.w, T, 0x4d57_0000_0001_0099), Err(INVALID_WINDOW));
    // Another thread's window cannot take it; a destroyed one loses it quietly.
    assert_eq!(x.input.set_capture(&x.w, T, o), Ok((0, 0)));
    x.input.set_capture(&x.w, T, a).unwrap();
    x.input.forget(&x.w, a);
    assert_eq!(x.state(T), "active=0 focus=0 fg=0 capture=0");
}

/// A plan of a state ends when a newer one of that state was made while
/// it was being sent.
#[test]
fn a_newer_change_ends_an_older_plan() {
    let mut x = World::new();
    let a = x.window("A", T, true);
    let b = x.window("B", T, true);
    let p = x.input.pos_activate(&mut x.w, a, true);
    assert!(x.input.next(p).is_some());
    let (_, q) = x.input.set_focus(&mut x.w, T, b).unwrap();
    assert!(!x.run(q).is_empty());
    assert_eq!(x.input.next(p), None);
    assert_eq!(x.state(T), "active=B focus=B fg=B capture=0");
}

/// own-top-zorder, own-owner-to-top: owned windows stay above their owner.
#[test]
fn owned_windows_stay_above_their_owner() {
    let mut x = World::new();
    let a = x.window("A", T, true);
    let p = x.window("P", T, false);
    let p2 = x.window("P2", T, false);
    x.w.set_owner(p, a).unwrap();
    x.w.set_owner(p2, a).unwrap();
    // A new owned window goes just above its owner (run r3 own-top-zorder).
    assert_eq!(x.w.zorder(), &[p, p2, a]);
    let b = x.window("B", T, true);
    assert_eq!(x.w.zorder(), &[b, p, p2, a]);
    assert!(x.w.bring_to_top(a));
    assert_eq!(x.w.zorder(), &[p, p2, a, b]);
    assert!(!x.w.bring_to_top(a));
    assert_eq!(x.w.get_window(a, crate::windows::gw::HWNDPREV), Ok(p2));
    assert_eq!(x.w.get_window(a, crate::windows::gw::OWNER), Ok(0));
    assert_eq!(x.w.get_window(p, crate::windows::gw::OWNER), Ok(a));
    assert_eq!(x.w.get_window(a, 7), Err(crate::windows::INVALID_GW_COMMAND));
    assert_eq!(x.w.thread_top_level(T), vec![p, p2, a, b]);
    assert_eq!(x.w.root_owner(p2), Ok(p2));
    x.w.get_mut(p).unwrap().style |= crate::windows::WS_POPUP;
    assert_eq!(x.w.parent_of(p), Ok(a));
    assert_eq!(x.w.root_owner(p), Ok(a));
    assert_eq!(x.w.parent_of(p2), Ok(0));
}

/// caret-*: no caret, create, show and hide counts, other windows and
/// threads, replacement, the window's destruction.
#[test]
fn the_caret_follows_run_r3() {
    let mut x = World::new();
    let a = x.window("A", T, true);
    let b = x.window("B", T, true);
    let o = x.window("O", O_T, true);
    assert_eq!(x.input.show_caret(T, a, true), Err(ACCESS_DENIED));
    assert_eq!(x.input.set_caret_pos(T, 5, 5).map(|_| ()), Err(ACCESS_DENIED));
    assert_eq!(x.input.destroy_caret(T).map(|_| ()), Err(ACCESS_DENIED));
    assert_eq!(x.input.caret_pos(T), (0, 0));
    assert!(matches!(x.input.create_caret(&x.w, T, a, 0, 2, 16), Ok(Some(None))));
    assert_eq!(x.input.create_caret(&x.w, T, 0x4d57_0000_0001_0099, 0, 2, 16), Err(INVALID_WINDOW));
    assert_eq!(x.input.create_caret(&x.w, O_T, a, 0, 2, 16), Ok(None), "another state's window");
    x.input.set_caret_pos(T, 10, 20).unwrap();
    assert_eq!(x.input.caret_pos(T), (10, 20));
    assert!(x.input.show_caret(T, a, true).unwrap().is_some());
    assert!(x.input.show_caret(T, 0, false).unwrap().is_some());
    assert_eq!(x.input.show_caret(T, b, true), Ok(None), "another window: FALSE");
    assert!(matches!(x.input.create_caret(&x.w, T, b, 1, 3, 12), Ok(Some(Some(_)))));
    assert_eq!(x.input.show_caret(T, a, true), Ok(None));
    let _ = o;
    x.input.forget(&x.w, b);
    assert_eq!(x.input.destroy_caret(T).map(|_| ()), Err(ACCESS_DENIED));
}

/// D369: the caret is inverted only while shown, erased exactly when drawn.
#[test]
fn the_caret_is_drawn_and_erased_exactly() {
    let mut x = World::new();
    let a = x.window("A", T, true);
    let b = x.window("B", T, true);
    assert_eq!(x.input.caret_invert(T, 1, 0), None, "no caret");
    x.input.create_caret(&x.w, T, a, 0, 2, 16).unwrap();
    assert_eq!(x.input.caret_invert(T, 1, 0), None, "created hidden: no blink");
    x.input.show_caret(T, a, true).unwrap();
    assert!(x.input.caret_invert(T, 2, 0).is_some_and(|c| c.drawn), "drawn when shown");
    assert_eq!(x.input.caret_invert(T, 2, 0), None, "not twice");
    assert_eq!(x.input.caret_invert(T, 3, b), None, "another window's paint");
    assert!(x.input.caret_invert(T, 3, a).is_some_and(|c| !c.drawn), "erased before its window paints");
    assert!(x.input.caret_invert(T, 1, 0).is_some_and(|c| c.drawn), "blink on");
    assert!(x.input.caret_invert(T, 1, 0).is_some_and(|c| !c.drawn), "blink off");
    x.input.caret_invert(T, 1, 0);
    x.input.show_caret(T, a, false).unwrap();
    assert!(x.input.caret_invert(T, 0, 0).is_some_and(|c| !c.drawn), "erased when hidden");
    assert_eq!(x.input.caret_invert(T, 1, 0), None, "a hidden caret does not blink");
}

/// dlg-modeless-create-trace (D397): a dialog's activation has no focus
/// step; the owner keeps the focus until DefDlgProc's WM_ACTIVATE moves it
/// to the dialog's control (A.killfocus:Ed follows D.act).
#[test]
fn a_dialog_activation_takes_no_focus_step() {
    let mut x = World::new();
    let dialog = Class { name: "#32770".into(), system: true, ..class() };
    let atom = x.w.register(dialog).unwrap();
    let a = x.window("A", T, true);
    let p = x.input.pos_activate(&mut x.w, a, true);
    x.run(p);
    let d = x.w.reserve(atom, CallCtx { pid: 1, tid: T }, 0x00CF_0000, 0, 0, 100, 100).unwrap();
    let dw = x.w.get_mut(d).unwrap();
    dw.phase = Phase::Live;
    dw.visible = true;
    dw.style |= WS_VISIBLE;
    x.names.push((d, "D"));
    let p = x.input.pos_activate(&mut x.w, d, true);
    assert_eq!(x.run(p), "A.ncact:0,D A.act:0,0,D D.ztop D.ncact:1,A D.act:1,0,A");
    assert_eq!(x.state(T), "active=D focus=A fg=D capture=0");
}

/// The compositor answers requests in order, late and not always (M9
/// Task 26; the probe's act-create-child): after raises of B, A and B, the
/// focus on B then A answers the older two, and only the last B is the
/// logical state's.
#[test]
fn an_older_request_answered_late_is_stale() {
    let mut i = Input::default();
    let (a, b) = (0xA, 0xB);
    i.asked_focus(b, 10);
    i.asked_focus(a, 10);
    i.asked_focus(b, 11);
    assert!(i.stale_focus(b, 12), "B answers the first raise; A and B wait");
    assert!(i.stale_focus(a, 12), "A answers the second; B waits");
    assert!(!i.stale_focus(b, 12), "B answers the last");
    // Nothing waits: a focus is the user's choice.
    assert!(!i.stale_focus(a, 20));
    // A raise left unanswered: the next one's answer ends its wait.
    i.asked_focus(a, 30);
    i.asked_focus(b, 31);
    assert!(!i.stale_focus(b, 32));
    // A request unanswered for a second no longer makes a focus stale.
    i.asked_focus(b, 40);
    assert!(i.stale_focus(a, 41));
    assert!(!i.stale_focus(a, 1100));
}

/// The foreground state's last window gone: another thread's window next
/// in z-order takes the foreground (run r3 state-thr-after-other-gone:
/// active=A focus=A fg=A); none left, it goes to another process
/// (state-after-destroy-last: fg=x).
#[test]
fn the_foreground_moves_to_another_thread_when_its_state_has_no_window() {
    let mut x = World::new();
    let a = x.window("A", T, true);
    let p = x.input.pos_activate(&mut x.w, a, true);
    x.run(p);
    let o = x.window("O", O_T, true);
    let p = x.input.pos_activate(&mut x.w, o, true);
    x.run(p);
    let (_, p) = x.input.set_foreground(&mut x.w, o, false).unwrap();
    x.run(p);
    assert_eq!(x.state(O_T), "active=O focus=O fg=O capture=0");
    x.w.get_mut(o).unwrap().visible = false;
    let p = x.input.leave(&mut x.w, o);
    x.run(p);
    assert_eq!(x.input.take_handoff(), a);
    assert_eq!(x.input.take_handoff(), 0);
    assert!(x.input.native);
    // A's thread takes it as the user's choice would.
    let (_, p) = x.input.set_foreground(&mut x.w, a, true).unwrap();
    x.run(p);
    assert_eq!(x.state(T), "active=A focus=A fg=A capture=0");
    // The last window of the process: no handoff.
    x.w.get_mut(a).unwrap().visible = false;
    let p = x.input.leave(&mut x.w, a);
    x.run(p);
    assert_eq!(x.input.take_handoff(), 0);
    assert!(!x.input.native);
}

#[test]
fn the_caret_alone_is_the_states_caret() {
    let mut x = World::new();
    let a = x.window("A", T, true);
    assert_eq!(x.input.caret(T), None, "no caret");
    assert_eq!(x.input.caret(T + 999), None, "a thread with no state");
    x.input.create_caret(&x.w, T, a, 0, 2, 16).unwrap();
    x.input.set_caret_pos(T, 5, 7).unwrap();
    assert_eq!(x.input.caret(T), x.input.state(T).caret);
    assert!(x.input.caret(T).is_some_and(|c| c.hwnd == a && (c.x, c.y) == (5, 7)));
    x.input.destroy_caret(T).unwrap();
    assert_eq!(x.input.caret(T), None, "destroyed");
}

#[test]
fn only_the_thread_that_blocked_input_unblocks_it() {
    // BlockInput (Learn, D1317).
    let mut x = World::new();
    assert_eq!(x.input.block(T, false), Ok(()));
    assert_eq!(x.input.block(T, true), Ok(()));
    assert_eq!(x.input.block(T, true), Err(5));
    assert_eq!(x.input.block(T + 1, true), Err(5));
    assert_eq!(x.input.block(T + 1, false), Err(5));
    assert_eq!(x.input.blocked, Some(T));
    x.input.end_thread(T + 1);
    assert_eq!(x.input.blocked, Some(T));
    // A thread that ends takes its block with it.
    x.input.end_thread(T);
    assert_eq!(x.input.block(T + 1, true), Ok(()));
    assert_eq!(x.input.block(T + 1, false), Ok(()));
    assert_eq!(x.input.blocked, None);
}

/// D1314: what GetGUIThreadInfo and IsThreadMessageQueueAttached read.
#[test]
fn the_foreground_state_and_attached_threads_are_told() {
    let mut x = World::new();
    assert_eq!(x.input.foreground_state(), (State::default(), 0));
    let a = x.window("A", T, true);
    x.input.native = true;
    let (_, p) = x.input.set_foreground(&mut x.w, a, false).unwrap();
    x.run(p);
    let (s, tid) = x.input.foreground_state();
    assert_eq!((s.active, s.focus, tid), (a, a, T));
    assert!(!x.input.attached(T));
    x.window("O", O_T, true);
    x.input.attach(T, O_T, true, |t| t == T || t == O_T).unwrap();
    assert!(x.input.attached(T) && x.input.attached(O_T) && !x.input.attached(999));
    x.input.set_move_size(O_T, a);
    assert_eq!(x.input.state(T).move_size, a);
    x.input.set_move_size(O_T, 0);
    assert_eq!(x.input.state(T).move_size, 0);
}
