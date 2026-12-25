//! `msctls_updown32` (D1223): the position in its range, the buddy window
//! beside it and the number in it, UDN_DELTAPOS and WM_VSCROLL or WM_HSCROLL
//! for each step, and CreateUpDownControl.
//!
//! The rules are `controls::updown`'s; this file holds the window procedure,
//! the block and the buddy.

use crate::ctl::{self, *};
use crate::imports as im;
use crate::subclass;
use controls::theme::Rect;
use controls::updown::{self as ud, UpDown};
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{NmUpDown, UdAccel};
use nt_types::{Ptr, SPtr};

/// "msctls_updown32".
const CLASS: [u16; 16] = [109, 115, 99, 116, 108, 115, 95, 117, 112, 100, 111, 119, 110, 51, 50, 0];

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

const SB_THUMBPOSITION: u32 = 4;
const SB_ENDSCROLL: u32 = 8;

const TIMER: u64 = 1;
/// The repeat's interval after the first, a double click's time (inferred).
const REPEAT_MS: u32 = 100;

/// `how` of the block: the arrow held by the mouse, by a key, or by none.
const BY_MOUSE: u64 = 1;
const BY_KEY: u64 = 2;

nt_types::abi_struct! {
    #[layout(size = 120, no_padding)]
    /// The control's block (`ctl.rs`), reached as the trackbar's is. The range
    /// and the position are `i32`s in their slots' low halves.
    #[repr(C)]
    struct Control {
        common: ControlCommon = 0,
        low: u64 = 32,
        high: u64 = 40,
        pos: u64 = 48,
        /// UDM_SETBUDDY's window.
        buddy: u64 = 56,
        /// 10 or 16.
        base: u64 = 64,
        /// UDM_SETACCEL's entries ([`UdAccel`]).
        accel: ItemSlots = 72,
        /// `BY_*`, 0 with no arrow held.
        how: u64 = 96,
        /// 1: the up arrow is held, and with 2 the cursor is off it.
        arrow: u64 = 104,
        /// The tick count since when.
        since: u64 = 112,
    }
}

type Block = GuestPtr<Control>;

macro_rules! get {
    ($b:expr, $f:ident) => {{
        let b: Block = $b;
        if b.is_null() { 0 } else { field!(b, Control.$f).read() }
    }};
}

macro_rules! set {
    ($b:expr, $f:ident, $v:expr) => {{
        let b: Block = $b;
        let v: u64 = $v;
        if !b.is_null() {
            field!(b, Control.$f).write(v);
        }
    }};
}

const UP: u64 = 1;
const OFF: u64 = 2;

fn block(h: u64) -> Block {
    Block::new(ctl::block(h))
}

fn accel(b: Block) -> Items<UdAccel> {
    Items::new(field!(b, Control.accel))
}

fn load(b: Block) -> UpDown {
    UpDown { low: get!(b, low) as u32 as i32, high: get!(b, high) as u32 as i32, pos: get!(b, pos) as u32 as i32 }
}

fn store(b: Block, u: UpDown) {
    set!(b, low, u64::from(u.low as u32));
    set!(b, high, u64::from(u.high as u32));
    set!(b, pos, u64::from(u.pos as u32));
}

/// `LRESULT` of an `int`.
fn result(v: i32) -> u64 {
    i64::from(v) as u64
}

fn horizontal(h: u64) -> bool {
    ctl::style(h) & ud::UDS_HORZ != 0
}

// ------------------------------------------------------------ the buddy

/// The buddy, while it is a window.
fn buddy(b: Block) -> u64 {
    match get!(b, buddy) {
        w if w != 0 && im::IsWindow(w) != 0 => w,
        _ => 0,
    }
}

/// Is the window's class `name`?
fn is_class(h: u64, name: &str) -> bool {
    let mut class = [0u16; 16];
    let n = im::GetClassNameW(h, ptr::addr_of(&mut class), class.len() as i32) as usize;
    class[..n.min(class.len())].iter().map(|&u| u | 0x20).eq(name.bytes().map(|b| u16::from(b | 0x20)))
}

/// The user's thousands separator and its length; none under UDS_NOTHOUSANDS.
fn separator(h: u64) -> ([u16; ud::SEPARATOR + 1], usize) {
    let mut s = [0u16; ud::SEPARATOR + 1];
    if ctl::style(h) & ud::UDS_NOTHOUSANDS != 0 {
        return (s, 0);
    }
    // LOCALE_USER_DEFAULT, LOCALE_STHOUSAND.
    let n = im::GetLocaleInfoW(0x400, 0xF, ptr::addr_of(&mut s), s.len() as i32);
    (s, (n - 1).clamp(0, ud::SEPARATOR as i32) as usize)
}

/// What the control reads of its buddy's text: longer ones hold no number.
const CAPTION: usize = 64;

fn caption(w: u64) -> ([u16; CAPTION], usize) {
    let mut text = [0u16; CAPTION];
    let n = im::SendMessageW(w, WM_GETTEXT, CAPTION as u64, ptr::addr_of(&mut text)) as usize;
    (text, n.min(CAPTION - 1))
}

/// Under UDS_SETBUDDYINT the position again from the buddy (Learn,
/// UDM_GETPOS): its number, or a list box's selection. False without a buddy
/// or when what it says is no position of the range; the position stays then.
fn refresh(h: u64) -> bool {
    let b = block(h);
    let w = buddy(b);
    if w == 0 || ctl::style(h) & ud::UDS_SETBUDDYINT == 0 {
        return false;
    }
    let said = if is_class(w, "listbox") {
        Some(im::SendMessageW(w, LB_GETCURSEL, 0, 0) as u32 as i32).filter(|&i| i >= 0)
    } else {
        let (text, n) = caption(w);
        let (sep, seps) = separator(h);
        ud::parse(&text[..n], get!(b, base) as u32, &sep[..seps])
    };
    let b = block(h);
    match said {
        Some(v) if !b.is_null() && load(b).contains(v) => {
            set!(b, pos, u64::from(v as u32));
            true
        }
        _ => false,
    }
}

/// Under UDS_SETBUDDYINT the position to the buddy: its text, left alone when
/// it says that already (inferred), or a list box's selection (Learn).
fn show(h: u64) {
    let b = block(h);
    let w = buddy(b);
    if w == 0 || ctl::style(h) & ud::UDS_SETBUDDYINT == 0 {
        return;
    }
    let pos = load(b).pos;
    if is_class(w, "listbox") {
        im::SendMessageW(w, LB_SETCURSEL, u64::from(pos as u32), 0);
        return;
    }
    let (sep, seps) = separator(h);
    let mut digits = [0u16; ud::TEXT];
    let n = ud::format(pos, get!(b, base) as u32, &sep[..seps], &mut digits);
    let (old, len) = caption(w);
    if old[..len] == digits[..n] {
        return;
    }
    let mut text = [0u16; ud::TEXT + 1];
    text[..n].copy_from_slice(&digits[..n]);
    im::SendMessageW(w, WM_SETTEXT, 0, ptr::addr_of(&mut text));
}

/// The window's rectangle in its parent.
fn placed(h: u64) -> Rect {
    let mut r = [0i32; 4];
    im::GetWindowRect(h, ptr::addr_of(&mut r));
    im::MapWindowPoints(0, im::GetParent(h), ptr::addr_of(&mut r), 2);
    Rect { l: r[0], t: r[1], r: r[2], b: r[3] }
}

fn place(h: u64, r: Rect) {
    // SWP_NOZORDER | SWP_NOACTIVATE.
    im::SetWindowPos(h, 0, r.l, r.t, r.width(), r.height(), 0x4 | 0x10);
}

/// UDM_SETBUDDY: the buddy before. Under UDS_ALIGNLEFT or UDS_ALIGNRIGHT the
/// control goes to the buddy's edge and the buddy gets narrower (Learn). It
/// does so each time it is named, and one that is replaced stays narrow (run
/// 51756426351, `room given back -32`, D1232).
fn set_buddy(h: u64, w: u64) -> u64 {
    let b = block(h);
    let old = get!(b, buddy);
    let before = buddy(b);
    if before != 0 {
        subclass::RemoveWindowSubclass(nt_types::narrow(before), nt_types::narrow(key_fn()), nt_types::narrow(h));
    }
    set!(b, buddy, w);
    let w = buddy(b);
    if w == 0 {
        return old;
    }
    let style = ctl::style(h);
    if style & ud::UDS_ARROWKEYS != 0 {
        subclass::SetWindowSubclass(
            nt_types::narrow(w),
            nt_types::narrow(key_fn()),
            nt_types::narrow(h),
            nt_types::narrow(h),
        );
    }
    if style & (ud::UDS_ALIGNLEFT | ud::UDS_ALIGNRIGHT) != 0 {
        let (r, own) = (placed(w), placed(h));
        // SM_CXVSCROLL for a control without a width (inferred).
        let width = if own.width() > 0 { own.width() } else { im::GetSystemMetrics(2) };
        let (narrowed, beside) = ud::place(r, width, style & ud::UDS_ALIGNLEFT != 0);
        place(w, narrowed);
        place(h, beside);
    }
    // A caption that is no number becomes the position (run 51756426351, `text
    // before a position 48`); that a number stays is inferred, and so is the
    // selection of a list box (D1232).
    if style & ud::UDS_SETBUDDYINT != 0 && !is_class(w, "listbox") && !numbered(h, w) {
        show(h);
    }
    old
}

/// Does the caption of the buddy `w` say a number?
fn numbered(h: u64, w: u64) -> bool {
    let (text, n) = caption(w);
    let (sep, seps) = separator(h);
    ud::parse(&text[..n], get!(block(h), base) as u32, &sep[..seps]).is_some()
}

/// UDS_ARROWKEYS: the buddy's UP and DOWN keys are the control's.
extern "system" fn key_proc(w: SPtr, m: u32, wp: Ptr, lp: SPtr, _id: Ptr, h: Ptr) -> u64 {
    let owner = nt_types::wide(h);
    if key(owner, m, nt_types::wide(wp), nt_types::wide_s(lp)) {
        return 0;
    }
    subclass::DefSubclassProc(w, m, wp, lp)
}

fn key_fn() -> u64 {
    let f = key_proc as extern "system" fn(SPtr, u32, Ptr, SPtr, Ptr, Ptr) -> u64;
    f as usize as u64
}

/// WM_KEYDOWN and WM_KEYUP of the UP and DOWN keys under UDS_ARROWKEYS. True
/// when the key was the control's.
fn key(h: u64, m: u32, wp: u64, lp: u64) -> bool {
    let up = match wp as u16 {
        0x26 => true,
        0x28 => false,
        _ => return false,
    };
    if !matches!(m, WM_KEYDOWN | WM_KEYUP)
        || block(h).is_null()
        || ctl::style(h) & (ud::UDS_ARROWKEYS | WS_DISABLED) != ud::UDS_ARROWKEYS
    {
        return false;
    }
    if m == WM_KEYUP {
        end(h, BY_KEY);
        return true;
    }
    // Bit 30: the key was down already.
    if lp >> 30 & 1 == 0 || get!(block(h), how) == 0 {
        begin(h, BY_KEY, up);
    }
    step(h, up);
    true
}

// ------------------------------------------------------------ steps

/// WM_VSCROLL, or WM_HSCROLL under UDS_HORZ, to the parent, with the position
/// in the high word (Learn, "Up-down Control Notification Messages").
fn scroll(h: u64, code: u32) {
    let b = block(h);
    let parent = common(b.addr(), cc::parent);
    if parent != 0 {
        let m = if horizontal(h) { WM_HSCROLL } else { WM_VSCROLL };
        im::SendMessageW(parent, m, u64::from(code) | u64::from(load(b).pos as u16) << 16, h);
    }
}

/// One step of an arrow: UDN_DELTAPOS, which refuses it with a nonzero answer
/// and may change how far it goes (Learn), then the position, the buddy and
/// the scroll message.
fn step(h: u64, up: bool) {
    refresh(h);
    let b = block(h);
    if b.is_null() {
        return;
    }
    let seconds = im::GetTickCount().wrapping_sub(get!(b, since) as u32) / 1000;
    let a = accel(b);
    let entries = (0..a.len()).filter_map(|i| a.get(i)).map(|e| (e.sec, e.inc));
    let u = load(b);
    let delta = u.delta(up, ud::increment(entries, seconds));
    let mut nm = NmUpDown { pos: u.pos, delta, ..NmUpDown::default() };
    let p = GuestPtr::of(&mut nm);
    if ctl::notify(h, p.addr(), UDN_DELTAPOS) != 0 {
        return;
    }
    // The control may have changed, or gone, meanwhile.
    let b = block(h);
    if b.is_null() {
        return;
    }
    let to = load(b).moved(field!(p, NmUpDown.delta).read(), ctl::style(h) & ud::UDS_WRAP != 0);
    set!(b, pos, u64::from(to as u32));
    show(h);
    if !block(h).is_null() {
        scroll(h, SB_THUMBPOSITION);
    }
}

fn begin(h: u64, how: u64, up: bool) {
    let b = block(h);
    set!(b, how, how);
    set!(b, arrow, if up { UP } else { 0 });
    set!(b, since, u64::from(im::GetTickCount()));
    ctl::redraw(h);
}

/// The arrow held by `how` is up: after the mouse SB_ENDSCROLL and
/// NM_RELEASEDCAPTURE (Learn), after a key neither (run 51756426351, `ends of a
/// key 0`, D1232).
fn end(h: u64, how: u64) {
    let b = block(h);
    if get!(b, how) != how {
        return;
    }
    set!(b, how, 0);
    if how == BY_MOUSE {
        im::KillTimer(h, TIMER);
        let w = buddy(b);
        if w != 0 && is_class(w, "edit") {
            im::SendMessageW(w, EM_SETSEL, 0, u64::MAX);
        }
    }
    ctl::redraw(h);
    if how == BY_MOUSE {
        scroll(h, SB_ENDSCROLL);
        ctl::notify_code(h, NM_RELEASEDCAPTURE);
    }
}

fn press(h: u64, lp: u64) {
    let (x, y) = ctl::point(lp);
    let Some(up) = ud::hit(ctl::client(h), horizontal(h), x, y) else { return };
    let w = buddy(block(h));
    // An edit control or a list box gets the focus (inferred).
    if w != 0 && (is_class(w, "edit") || is_class(w, "listbox")) {
        im::SetFocus(w);
    }
    if block(h).is_null() || im::IsWindowEnabled(h) == 0 {
        return;
    }
    im::SetCapture(h);
    begin(h, BY_MOUSE, up);
    im::SetTimer(h, TIMER, im::GetDoubleClickTime(), 0);
    step(h, up);
}

/// The cursor on or off the arrow held.
fn moved(h: u64, lp: u64) {
    let b = block(h);
    if get!(b, how) != BY_MOUSE {
        return;
    }
    let (x, y) = ctl::point(lp);
    let old = get!(b, arrow);
    let on = ud::hit(ctl::client(h), horizontal(h), x, y) == Some(old & UP != 0);
    let new = old & UP | if on { 0 } else { OFF };
    if new != old {
        set!(b, arrow, new);
        ctl::redraw(h);
    }
}

fn paint(h: u64, hdc: u64) {
    let b = block(h);
    let across = horizontal(h);
    let held = (get!(b, how) != 0 && get!(b, arrow) & OFF == 0).then(|| get!(b, arrow) & UP != 0);
    for (up, r) in [true, false].into_iter().zip(ud::arrows(ctl::client(h), across)) {
        // DFCS_SCROLLUP 0, DFCS_SCROLLDOWN 1, DFCS_SCROLLLEFT 2 and
        // DFCS_SCROLLRIGHT 3: right is up.
        let arrow = match (across, up) {
            (false, true) => 0,
            (false, false) => 1,
            (true, false) => 2,
            (true, true) => 3,
        };
        let state = if ctl::style(h) & WS_DISABLED != 0 {
            0x100 // DFCS_INACTIVE
        } else if held == Some(up) {
            0x200 // DFCS_PUSHED
        } else {
            0
        };
        let mut a = ctl::arr(r);
        // DFC_SCROLL.
        im::DrawFrameControl(hdc, ptr::addr_of(&mut a), 3, arrow | state);
    }
}

// ------------------------------------------------------------ messages

/// A new range. The position stays, wherever it is (inferred): Learn has
/// UDM_SETRANGE change only the range.
fn set_range(b: Block, low: i32, high: i32) {
    store(b, UpDown { low, high, ..load(b) });
}

/// UDM_SETACCEL: `n` entries at `p` in place of the ones there.
fn set_accel(b: Block, n: u64, p: u64) -> bool {
    if b.is_null() || n == 0 || p == 0 {
        return false;
    }
    let a = accel(b);
    a.clear();
    let given = GuestPtr::<UdAccel>::new(p);
    (0..n as usize).all(|i| a.insert(i).inspect(|at| at.write(given.add(i).read())).is_some())
}

fn create(h: u64) {
    let b = block(h);
    store(b, UpDown::default());
    set!(b, base, 10);
    for (i, (sec, inc)) in ud::DEFAULT_ACCEL.into_iter().enumerate() {
        if let Some(at) = accel(b).insert(i) {
            at.write(UdAccel { sec, inc });
        }
    }
    if ctl::style(h) & ud::UDS_AUTOBUDDY != 0 {
        // GW_HWNDPREV.
        set_buddy(h, im::GetWindow(h, 3));
    }
}

pub(crate) fn register() -> bool {
    let p = proc as extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64;
    ctl::register_class(&CLASS, 0, p as usize as u64, 32512, 0)
}

extern "system" fn proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let b = block(h);
    if b.is_null() {
        return if m == WM_NCCREATE && !ctl::create_block(h, lp, (size_of::<Control>() / 8) as u64) {
            0
        } else {
            im::DefWindowProcW(h, m, wp, lp)
        };
    }
    let (short_low, short_high) = (i32::from(lp as u16 as i16), i32::from((lp >> 16) as u16 as i16));
    match m {
        WM_CREATE => {
            create(h);
            0
        }
        WM_DESTROY => {
            let w = buddy(b);
            if w != 0 {
                subclass::RemoveWindowSubclass(nt_types::narrow(w), nt_types::narrow(key_fn()), nt_types::narrow(h));
            }
            set!(b, buddy, 0);
            0
        }
        WM_NCDESTROY => {
            accel(b).clear();
            ctl::default(h, m, wp, lp)
        }
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, hdc)),
        WM_ERASEBKGND => 1,
        WM_ENABLE => {
            if wp & 0xFFFF_FFFF == 0 && get!(b, how) == BY_MOUSE {
                im::ReleaseCapture();
            }
            ctl::redraw(h);
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            press(h, lp);
            0
        }
        WM_MOUSEMOVE => {
            moved(h, lp);
            0
        }
        WM_TIMER if wp == TIMER => {
            if get!(b, how) == BY_MOUSE {
                im::SetTimer(h, TIMER, REPEAT_MS, 0);
                if get!(b, arrow) & OFF == 0 {
                    step(h, get!(b, arrow) & UP != 0);
                }
            } else {
                im::KillTimer(h, TIMER);
            }
            0
        }
        WM_LBUTTONUP => {
            if get!(b, how) == BY_MOUSE {
                // WM_CAPTURECHANGED ends the scroll.
                im::ReleaseCapture();
            }
            0
        }
        WM_CAPTURECHANGED => {
            end(h, BY_MOUSE);
            0
        }
        WM_KEYDOWN | WM_KEYUP if key(h, m, wp, lp) => 0,
        UDM_SETRANGE => {
            // UDM_SETRANGE's low word is the maximum (Learn).
            set_range(b, short_high, short_low);
            0
        }
        UDM_SETRANGE32 => {
            set_range(b, wp as u32 as i32, lp as u32 as i32);
            0
        }
        UDM_GETRANGE => ctl::pack(load(b).high, load(b).low),
        UDM_GETRANGE32 => {
            for (p, v) in [(wp, load(b).low), (lp, load(b).high)] {
                if p != 0 {
                    ptr::write_u32(p, v as u32);
                }
            }
            0
        }
        UDM_SETPOS | UDM_SETPOS32 => {
            let mut u = load(b);
            let old = u.set(if m == UDM_SETPOS { short_low } else { lp as u32 as i32 });
            store(b, u);
            show(h);
            if m == UDM_SETPOS { u64::from(old as u16) } else { result(old) }
        }
        UDM_GETPOS | UDM_GETPOS32 => {
            let good = refresh(h);
            let pos = load(block(h)).pos;
            if m == UDM_GETPOS {
                return u64::from(pos as u16) | if good { 0 } else { 0x1_0000 };
            }
            if lp != 0 {
                ptr::write_u32(lp, u32::from(!good));
            }
            result(pos)
        }
        UDM_SETBUDDY => set_buddy(h, nt_types::wide_s(nt_types::narrow(wp))),
        UDM_GETBUDDY => get!(b, buddy),
        UDM_SETACCEL => u64::from(set_accel(b, wp & 0xFFFF_FFFF, lp)),
        UDM_GETACCEL => {
            let a = accel(b);
            if lp != 0 {
                for i in 0..a.len().min(wp as u32 as usize) {
                    GuestPtr::<UdAccel>::new(lp).add(i).write(a.at(i).read());
                }
            }
            a.len() as u64
        }
        UDM_SETBASE => {
            // Any other base is refused with 0 (Learn).
            if !matches!(wp as u32, 10 | 16) {
                return 0;
            }
            let old = get!(b, base);
            set!(b, base, wp & 0xFFFF_FFFF);
            show(h);
            old
        }
        UDM_GETBASE => get!(b, base),
        _ => ctl::default(h, m, wp, lp),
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
    parent: SPtr,
    id: i32,
    inst: Ptr,
    buddy: SPtr,
    upper: i32,
    lower: i32,
    pos: i32,
) -> u64 {
    let h = im::CreateWindowExW(
        0,
        CLASS.as_ptr() as u64,
        0,
        style,
        x,
        y,
        cx,
        cy,
        nt_types::wide_s(parent),
        i64::from(id) as u64,
        nt_types::wide(inst),
        0,
    );
    if h != 0 {
        im::SendMessageW(h, UDM_SETBUDDY, nt_types::wide_s(buddy), 0);
        im::SendMessageW(h, UDM_SETRANGE, 0, ctl::pack(upper, lower));
        im::SendMessageW(h, UDM_SETPOS, 0, ctl::pack(pos, 0));
    }
    h
}
