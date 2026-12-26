//! `msctls_updown32` (D1223): the position in its range, the buddy window
//! beside it and the number in it, UDN_DELTAPOS and WM_VSCROLL or WM_HSCROLL
//! for each step, and CreateUpDownControl.
//!
//! The rules are `controls::updown`'s; this file holds the window procedure,
//! the block and the buddy.

use controls::updown::{self as ud, UpDown};
use guest_common::field;
use guest_common::ptr::{GuestPtr, GuestSlice, start_of, start_of_mut};
use nt_types::Ptr;
use nt_types::abi::{NmUpDown, UdAccel};

use crate::ctl::*;
use crate::imports as im;
use crate::subclass::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, SubclassProc};

/// "msctls_updown32".
const CLASS: &[u16] = &[109, 115, 99, 116, 108, 115, 95, 117, 112, 100, 111, 119, 110, 51, 50, 0];

const WM_ENABLE: u32 = 0x0A;
const WM_KEYUP: u32 = 0x101;

const UDM_SETRANGE: u32 = 0x465;
const UDM_GETRANGE: u32 = 0x466;
const UDM_SETPOS: u32 = 0x467;
const UDM_GETPOS: u32 = 0x468;
const UDM_SETBUDDY: u32 = 0x469;
const UDM_GETBUDDY: u32 = 0x46A;
const UDM_SETACCEL: u32 = 0x46B;
const UDM_GETACCEL: u32 = 0x46C;
const UDM_SETBASE: u32 = 0x46D;
const UDM_GETBASE: u32 = 0x46E;
const UDM_SETRANGE32: u32 = 0x46F;
const UDM_GETRANGE32: u32 = 0x470;
const UDM_SETPOS32: u32 = 0x471;
const UDM_GETPOS32: u32 = 0x472;

const UDN_DELTAPOS: i32 = -722;

const EM_SETSEL: u32 = 0xB1;
const LB_SETCURSEL: u32 = 0x186;
const LB_GETCURSEL: u32 = 0x188;

const SB_THUMBPOSITION: u16 = 4;
const SB_ENDSCROLL: u16 = 8;

const TIMER: u32 = 1;
/// The repeat's interval after the first, a double click's time (inferred).
const REPEAT_MS: u32 = 100;

nt_types::abi_struct! {
    #[layout(size = 120, no_padding)]
    /// The control's block, reached as the trackbar's is.
    #[repr(C)]
    pub(crate) struct Arrows {
        common: ControlCommon = 0,
        low: Slot<i32> = 32,
        high: Slot<i32> = 40,
        pos: Slot<i32> = 48,
        /// UDM_SETBUDDY's window.
        buddy: Slot<Hwnd> = 56,
        /// 10 or 16.
        base: Slot<u32> = 64,
        /// UDM_SETACCEL's entries ([`UdAccel`]).
        accel: ItemSlots = 72,
        by: Slot<HeldBy> = 96,
        arrow: Slot<Arrow> = 104,
        /// The tick count since when it is held.
        since: Slot<u32> = 112,
    }
}

/// What holds an arrow down.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeldBy {
    Nothing,
    Mouse,
    Key,
}

impl Word for HeldBy {
    fn from_word(w: u64) -> HeldBy {
        match w {
            1 => HeldBy::Mouse,
            2 => HeldBy::Key,
            _ => HeldBy::Nothing,
        }
    }
    fn word(self) -> u64 {
        self as u64
    }
}

/// The arrow held.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Arrow {
    up: bool,
    /// The cursor is off it.
    off: bool,
}

impl Word for Arrow {
    fn from_word(w: u64) -> Arrow {
        Arrow { up: w & 1 != 0, off: w & 2 != 0 }
    }
    fn word(self) -> u64 {
        u64::from(self.up) | u64::from(self.off) << 1
    }
}

/// What the control reads of its buddy's text: longer ones hold no number.
const CAPTION: usize = 64;

/// Is the window's class `name`?
fn is_class(w: Hwnd, name: &str) -> bool {
    let mut class = [0u16; 16];
    let n = im::GetClassNameW(w, start_of_mut(&mut class), class.len() as i32) as usize;
    class[..n.min(class.len())].iter().map(|&u| u | 0x20).eq(name.bytes().map(|b| u16::from(b | 0x20)))
}

fn caption(w: Hwnd) -> ([u16; CAPTION], usize) {
    let mut text = [0u16; CAPTION];
    let n = w.send(WM_GETTEXT, WParam::number(CAPTION as u64), LParam::at(start_of_mut(&mut text)));
    (text, (n.wide() as usize).min(CAPTION - 1))
}

impl Ctl<Arrows> {
    fn accel(self) -> Items<UdAccel> {
        Items::new(field!(self.block, Arrows.accel))
    }

    fn load(self) -> UpDown {
        UpDown { low: get!(self, Arrows.low), high: get!(self, Arrows.high), pos: get!(self, Arrows.pos) }
    }

    fn store(self, u: UpDown) {
        set!(self, Arrows.low, u.low);
        set!(self, Arrows.high, u.high);
        set!(self, Arrows.pos, u.pos);
    }

    fn horizontal(self) -> bool {
        self.has(ud::UDS_HORZ)
    }

    // -------------------------------------------------------- the buddy

    /// The buddy, while it is a window.
    fn buddy(self) -> Option<Hwnd> {
        Some(get!(self, Arrows.buddy)).filter(|w| !w.is_null() && w.exists())
    }

    /// The buddy under UDS_SETBUDDYINT, which shows the position.
    fn number_buddy(self) -> Option<Hwnd> {
        self.buddy().filter(|_| self.has(ud::UDS_SETBUDDYINT))
    }

    /// The user's thousands separator and its length; none under
    /// UDS_NOTHOUSANDS.
    fn separator(self) -> ([u16; ud::SEPARATOR + 1], usize) {
        let mut s = [0u16; ud::SEPARATOR + 1];
        if self.has(ud::UDS_NOTHOUSANDS) {
            return (s, 0);
        }
        // LOCALE_USER_DEFAULT, LOCALE_STHOUSAND.
        let n = im::GetLocaleInfoW(0x400, 0xF, start_of_mut(&mut s), s.len() as i32);
        (s, (n - 1).clamp(0, ud::SEPARATOR as i32) as usize)
    }

    /// The number that the caption of the buddy `w` says, if it says one.
    fn number(self, w: Hwnd) -> Alive<Option<i32>> {
        let (text, n) = caption(w);
        self.alive()?;
        let (sep, seps) = self.separator();
        Ok(ud::parse(&text[..n], get!(self, Arrows.base), &sep[..seps]))
    }

    /// Under UDS_SETBUDDYINT the position again from the buddy (Learn,
    /// UDM_GETPOS): its number, or a list box's selection. False without a
    /// buddy or when what it says is no position of the range; the position
    /// stays then.
    fn refresh(self) -> Alive<bool> {
        let Some(w) = self.number_buddy() else { return Ok(false) };
        let said = if is_class(w, "listbox") {
            let selected = w.ask(LB_GETCURSEL).int();
            self.alive()?;
            Some(selected).filter(|&i| i >= 0)
        } else {
            self.number(w)?
        };
        let good = said.filter(|&v| self.load().contains(v));
        if let Some(v) = good {
            set!(self, Arrows.pos, v);
        }
        Ok(good.is_some())
    }

    /// Under UDS_SETBUDDYINT the position to the buddy: its text, left alone
    /// when it says that already (inferred), or a list box's selection (Learn).
    fn show(self) -> Alive {
        let Some(w) = self.number_buddy() else { return Ok(()) };
        let pos = self.load().pos;
        if is_class(w, "listbox") {
            w.send(LB_SETCURSEL, WParam::number(u64::from(pos as u32)), LParam::ZERO);
            return self.alive();
        }
        let (sep, seps) = self.separator();
        let mut text = [0u16; ud::TEXT + 1];
        let mut digits = [0u16; ud::TEXT];
        let n = ud::format(pos, get!(self, Arrows.base), &sep[..seps], &mut digits);
        let (old, len) = caption(w);
        if old[..len] != digits[..n] {
            text[..n].copy_from_slice(&digits[..n]);
            w.send(WM_SETTEXT, WParam::ZERO, LParam::at(start_of(&text)));
        }
        self.alive()
    }

    /// UDM_SETBUDDY: the buddy before. Under UDS_ALIGNLEFT or UDS_ALIGNRIGHT
    /// the control goes to the buddy's edge and the buddy gets narrower
    /// (Learn). It does so each time it is named, and one that is replaced
    /// stays narrow (run 51756426351, `room given back -32`, D1232).
    fn set_buddy(self, w: Hwnd) -> Alive<Hwnd> {
        self.release_buddy();
        let old = field!(self.block, Arrows.buddy).swap(w);
        let Some(w) = self.buddy() else { return Ok(old) };
        let style = self.style();
        if style & ud::UDS_ARROWKEYS != 0 {
            SetWindowSubclass(w, SubclassProc::ours(key_proc), self.window.raw(), self.window.raw());
        }
        if style & (ud::UDS_ALIGNLEFT | ud::UDS_ALIGNRIGHT) != 0 {
            let (r, own) = (w.bounds_in(w.parent_window()), self.bounds_in(self.parent_window()));
            // SM_CXVSCROLL for a control without a width (inferred).
            let width = if own.width() > 0 { own.width() } else { im::GetSystemMetrics(2) };
            let (narrowed, beside) = ud::place(r, width, style & ud::UDS_ALIGNLEFT != 0);
            // SWP_NOZORDER | SWP_NOACTIVATE.
            w.place(Hwnd::NULL, narrowed, 0x4 | 0x10);
            self.place(Hwnd::NULL, beside, 0x4 | 0x10);
            self.alive()?;
        }
        // A caption that is no number becomes the position (run 51756426351,
        // `text before a position 48`); that a number stays is inferred, and so
        // is the selection of a list box (D1232).
        if style & ud::UDS_SETBUDDYINT != 0 && !is_class(w, "listbox") && self.number(w)?.is_none() {
            self.show()?;
        }
        Ok(old)
    }

    /// The buddy's keys are its own again.
    fn release_buddy(self) {
        if let Some(w) = self.buddy() {
            RemoveWindowSubclass(w, SubclassProc::ours(key_proc), self.window.raw());
        }
    }

    /// WM_KEYDOWN and WM_KEYUP of the UP and DOWN keys under UDS_ARROWKEYS.
    /// True when the key was the control's.
    fn key(self, m: Message) -> Alive<bool> {
        let up = match m.wp.low() {
            0x26 => true,
            0x28 => false,
            _ => return Ok(false),
        };
        if !matches!(m.id, WM_KEYDOWN | WM_KEYUP)
            || self.style() & (ud::UDS_ARROWKEYS | WS_DISABLED) != ud::UDS_ARROWKEYS
        {
            return Ok(false);
        }
        if m.id == WM_KEYUP {
            self.end(HeldBy::Key)?;
            return Ok(true);
        }
        // Bit 30: the key was down already.
        if m.lp.uint() >> 30 & 1 == 0 || get!(self, Arrows.by) == HeldBy::Nothing {
            self.begin(HeldBy::Key, up);
        }
        self.step(up)?;
        Ok(true)
    }

    // -------------------------------------------------------- steps

    /// WM_VSCROLL, or WM_HSCROLL under UDS_HORZ, to the parent, with the
    /// position in the high word (Learn, "Up-down Control Notification
    /// Messages").
    fn scroll(self, code: u16) -> Alive {
        let id = if self.horizontal() { WM_HSCROLL } else { WM_VSCROLL };
        self.forward(Message::new(id, WParam::pair(code, self.load().pos as u16), LParam::window(self.window)))?;
        self.alive()
    }

    /// One step of an arrow: UDN_DELTAPOS, which refuses it with a nonzero
    /// answer and may change how far it goes (Learn), then the position, the
    /// buddy and the scroll message.
    fn step(self, up: bool) -> Alive {
        self.refresh()?;
        let seconds = im::GetTickCount().wrapping_sub(get!(self, Arrows.since)) / 1000;
        let a = self.accel();
        let entries = (0..a.len()).filter_map(|i| a.get(i)).map(|e| (e.sec, e.inc));
        let u = self.load();
        let delta = u.delta(up, ud::increment(entries, seconds));
        let mut nm = NmUpDown { pos: u.pos, delta, ..NmUpDown::default() };
        if !self.notify(&mut nm, UDN_DELTAPOS)?.is_zero() {
            return Ok(());
        }
        // The program may have changed the control meanwhile.
        set!(self, Arrows.pos, self.load().moved(nm.delta, self.has(ud::UDS_WRAP)));
        self.show()?;
        self.scroll(SB_THUMBPOSITION)
    }

    fn begin(self, by: HeldBy, up: bool) {
        set!(self, Arrows.by, by);
        set!(self, Arrows.arrow, Arrow { up, off: false });
        set!(self, Arrows.since, im::GetTickCount());
        self.redraw();
    }

    /// The arrow held by `by` is up: after the mouse SB_ENDSCROLL and
    /// NM_RELEASEDCAPTURE (Learn), after a key neither (run 51756426351, `ends
    /// of a key 0`, D1232).
    fn end(self, by: HeldBy) -> Alive {
        if get!(self, Arrows.by) != by {
            return Ok(());
        }
        set!(self, Arrows.by, HeldBy::Nothing);
        if by != HeldBy::Mouse {
            self.redraw();
            return Ok(());
        }
        self.kill_timer(TIMER);
        if let Some(w) = self.buddy().filter(|&w| is_class(w, "edit")) {
            w.send(EM_SETSEL, WParam::ZERO, LParam::number(u64::MAX));
            self.alive()?;
        }
        self.redraw();
        self.scroll(SB_ENDSCROLL)?;
        self.notify_code(NM_RELEASEDCAPTURE)?;
        Ok(())
    }

    /// The arrow at a point, up or down.
    fn hit(self, (x, y): (i32, i32)) -> Option<bool> {
        ud::hit(self.client(), self.horizontal(), x, y)
    }

    fn press(self, pt: (i32, i32)) -> Alive {
        let Some(up) = self.hit(pt) else { return Ok(()) };
        // An edit control or a list box gets the focus (inferred).
        if let Some(w) = self.buddy().filter(|&w| is_class(w, "edit") || is_class(w, "listbox")) {
            w.focus();
            self.alive()?;
        }
        if !self.is_enabled() {
            return Ok(());
        }
        self.capture();
        self.alive()?;
        self.begin(HeldBy::Mouse, up);
        self.set_timer(TIMER, im::GetDoubleClickTime());
        self.step(up)
    }

    /// The cursor on or off the arrow held.
    fn moved(self, pt: (i32, i32)) {
        if get!(self, Arrows.by) != HeldBy::Mouse {
            return;
        }
        let old = get!(self, Arrows.arrow);
        let new = Arrow { off: self.hit(pt) != Some(old.up), ..old };
        if new != old {
            set!(self, Arrows.arrow, new);
            self.redraw();
        }
    }

    fn paint(self, dc: HDc) {
        let across = self.horizontal();
        let arrow = get!(self, Arrows.arrow);
        let held = (get!(self, Arrows.by) != HeldBy::Nothing && !arrow.off).then_some(arrow.up);
        for (up, r) in [true, false].into_iter().zip(ud::arrows(self.client(), across)) {
            // DFCS_SCROLLUP 0, DFCS_SCROLLDOWN 1, DFCS_SCROLLLEFT 2 and
            // DFCS_SCROLLRIGHT 3: right is up.
            let arrow = match (across, up) {
                (false, true) => 0,
                (false, false) => 1,
                (true, false) => 2,
                (true, true) => 3,
            };
            let state = if self.has(WS_DISABLED) {
                0x100 // DFCS_INACTIVE
            } else if held == Some(up) {
                0x200 // DFCS_PUSHED
            } else {
                0
            };
            // DFC_SCROLL.
            dc.frame_control(r, 3, arrow | state);
        }
    }

    // -------------------------------------------------------- messages

    /// A new range. The position stays, wherever it is (inferred): Learn has
    /// UDM_SETRANGE change only the range.
    fn set_range(self, low: i32, high: i32) {
        self.store(UpDown { low, high, ..self.load() });
    }

    /// UDM_SETACCEL: the entries given in place of the ones there.
    fn set_accel(self, given: GuestSlice<UdAccel>) -> bool {
        if given.is_null() || given.is_empty() {
            return false;
        }
        let a = self.accel();
        a.clear();
        (0..given.len()).all(|i| a.insert(i).inspect(|at| at.write(given.get(i))).is_some())
    }

    fn set_pos(self, pos: i32) -> Alive<i32> {
        let mut u = self.load();
        let old = u.set(pos);
        self.store(u);
        self.show()?;
        Ok(old)
    }

    /// WM_CREATE.
    fn made(self) -> Alive {
        self.store(UpDown::default());
        set!(self, Arrows.base, 10);
        for (i, (sec, inc)) in ud::DEFAULT_ACCEL.into_iter().enumerate() {
            if let Some(at) = self.accel().insert(i) {
                at.write(UdAccel { sec, inc });
            }
        }
        if self.has(ud::UDS_AUTOBUDDY) {
            // GW_HWNDPREV.
            self.set_buddy(im::GetWindow(self.window, 3))?;
        }
        Ok(())
    }
}

/// UDS_ARROWKEYS: the buddy's UP and DOWN keys are the control's, whose window
/// the subclass's data is.
extern "system" fn key_proc(w: Hwnd, id: u32, wp: WParam, lp: LParam, _: Ptr, owner: Ptr) -> LResult {
    // A control that ended with the key took it.
    let taken = Ctl::<Arrows>::of(Hwnd::new(owner)).is_some_and(|c| c.key(Message::new(id, wp, lp)).unwrap_or(true));
    if taken { LResult::ZERO } else { DefSubclassProc(w, id, wp, lp) }
}

impl Control for Arrows {
    const CLASS: &'static [u16] = CLASS;
    const STYLE: u32 = 0;

    fn message(c: Ctl<Arrows>, m: Message) -> Alive<LResult> {
        let Message { wp, lp, .. } = m;
        let (short_low, short_high) = (i32::from(lp.low() as i16), i32::from(lp.high() as i16));
        Ok(match m.id {
            WM_CREATE => {
                c.made()?;
                LResult::ZERO
            }
            WM_DESTROY => {
                c.release_buddy();
                set!(c, Arrows.buddy, Hwnd::NULL);
                LResult::ZERO
            }
            WM_NCDESTROY => {
                c.accel().clear();
                c.default(m)
            }
            WM_PAINT | WM_PRINTCLIENT => {
                return c.painted(wp, |dc| {
                    c.paint(dc);
                    Ok(())
                });
            }
            WM_ERASEBKGND => LResult::TRUE,
            WM_ENABLE => {
                if !wp.is_true() && get!(c, Arrows.by) == HeldBy::Mouse {
                    im::ReleaseCapture();
                    c.alive()?;
                }
                c.redraw();
                LResult::ZERO
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                c.press(lp.point())?;
                LResult::ZERO
            }
            WM_MOUSEMOVE => {
                c.moved(lp.point());
                LResult::ZERO
            }
            WM_TIMER if wp == WParam::number(TIMER.into()) => {
                if get!(c, Arrows.by) == HeldBy::Mouse {
                    c.set_timer(TIMER, REPEAT_MS);
                    let arrow = get!(c, Arrows.arrow);
                    if !arrow.off {
                        c.step(arrow.up)?;
                    }
                } else {
                    c.kill_timer(TIMER);
                }
                LResult::ZERO
            }
            WM_LBUTTONUP => {
                if get!(c, Arrows.by) == HeldBy::Mouse {
                    // WM_CAPTURECHANGED ends the scroll.
                    im::ReleaseCapture();
                }
                LResult::ZERO
            }
            WM_CAPTURECHANGED => {
                c.end(HeldBy::Mouse)?;
                LResult::ZERO
            }
            WM_KEYDOWN | WM_KEYUP if c.key(m)? => LResult::ZERO,
            UDM_SETRANGE => {
                // UDM_SETRANGE's low word is the maximum (Learn).
                c.set_range(short_high, short_low);
                LResult::ZERO
            }
            UDM_SETRANGE32 => {
                c.set_range(wp.int(), lp.int());
                LResult::ZERO
            }
            UDM_GETRANGE => LResult::pair(c.load().high, c.load().low),
            UDM_GETRANGE32 => {
                for (p, v) in [(wp.ptr::<i32>(), c.load().low), (lp.ptr(), c.load().high)] {
                    if !p.is_null() {
                        p.write(v);
                    }
                }
                LResult::ZERO
            }
            UDM_SETPOS => LResult::from(u32::from(c.set_pos(short_low)? as u16)),
            UDM_SETPOS32 => LResult::signed(c.set_pos(lp.int())?),
            UDM_GETPOS => {
                let good = c.refresh()?;
                LResult::from(u32::from(c.load().pos as u16) | if good { 0 } else { 0x1_0000 })
            }
            UDM_GETPOS32 => {
                let good = c.refresh()?;
                if !lp.is_zero() {
                    lp.ptr().write(u32::from(!good));
                }
                LResult::signed(c.load().pos)
            }
            UDM_SETBUDDY => LResult::window(c.set_buddy(wp.to_window())?),
            UDM_GETBUDDY => LResult::window(get!(c, Arrows.buddy)),
            UDM_SETACCEL => c.set_accel(GuestSlice::new(lp.ptr(), wp.uint() as usize)).into(),
            UDM_GETACCEL => {
                let a = c.accel();
                if !lp.is_zero() {
                    let to = GuestSlice::new(lp.ptr(), a.len().min(wp.uint() as usize));
                    (0..to.len()).for_each(|i| to.set(i, a.at(i).read()));
                }
                LResult::from(a.len() as u32)
            }
            UDM_SETBASE => {
                // Any other base is refused with 0 (Learn).
                if !matches!(wp.uint(), 10 | 16) {
                    return Ok(LResult::ZERO);
                }
                let old = field!(c.block, Arrows.base).swap(wp.uint());
                c.show()?;
                LResult::from(old)
            }
            UDM_GETBASE => LResult::from(get!(c, Arrows.base)),
            _ => c.default(m),
        })
    }
}

/// `HWND CreateUpDownControl(DWORD dwStyle, int x, int y, int cx, int cy,
/// HWND hParent, int nID, HINSTANCE hInst, HWND hBuddy, int nUpper, int
/// nLower, int nPos)`: the control with its buddy, range and position (Learn:
/// obsolete, for 16-bit values).
#[unsafe(no_mangle)]
pub extern "system" fn CreateUpDownControl(
    style: u32,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    parent: Hwnd,
    id: i32,
    inst: HModule,
    buddy: Hwnd,
    upper: i32,
    lower: i32,
    pos: i32,
) -> Hwnd {
    let class = start_of(CLASS);
    let id = HMenu::child(id);
    let h = im::CreateWindowExW(0, class, GuestPtr::null(), style, x, y, cx, cy, parent, id, inst, GuestPtr::null());
    if !h.is_null() {
        h.send(UDM_SETBUDDY, WParam::window(buddy), LParam::ZERO);
        h.send(UDM_SETRANGE, WParam::ZERO, LParam::pair(upper, lower));
        h.send(UDM_SETPOS, WParam::ZERO, LParam::pair(pos, 0));
    }
    h
}
