//! Small settings and measures (D1314). What is the user's on Windows (the
//! colours, the caret's rate, the swapped mouse buttons) is this process's
//! here: no other program sees a change, and neither does the desktop.

use crate::old::ptr::{self, GuestPtr};
use crate::old::query::{ERROR_INVALID_WINDOW_HANDLE, fail, note};
use crate::old::rect::Rc;
use crate::old::state::foreign;
use crate::old::{call, call_e, focus, geometry, imports as k};
use controls::{popup, proximity};
use core::sync::atomic::{AtomicU32, Ordering};
use nt_types::abi::{MonitorInfo, Point, Size};
use nt_types::window::{self as op, SYS_COLORS, mouse as sel, note as kept};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;

// ------------------------------------------------------------ colours

/// GetSysColor's colours, COLOR_* 0 to 30.
static COLORS: [AtomicU32; 31] = {
    let mut all = [const { AtomicU32::new(0) }; 31];
    let mut i = 0;
    while i < all.len() {
        all[i] = AtomicU32::new(SYS_COLORS[i]);
        i += 1;
    }
    all
};

/// Colour `i`, if there is one.
pub(crate) fn color(i: i32) -> Option<u32> {
    COLORS.get(usize::try_from(i).ok()?).map(|c| c.load(Ordering::Relaxed))
}

/// `BOOL SetSysColors(int count, const INT *elements, const COLORREF *)`:
/// each named element has its colour, WM_SYSCOLORCHANGE goes to the top-level
/// windows, and they are painted again (Learn). An element that is none is
/// passed over (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetSysColors(count: i32, elements: Ptr, colors: Ptr) -> u32 {
    const WM_SYSCOLORCHANGE: u32 = 0x15;
    const SMTO_ABORTIFHUNG: u32 = 2;
    const PATIENCE: u32 = 5000;
    /// RDW_INVALIDATE, RDW_ERASE, RDW_ALLCHILDREN and RDW_FRAME.
    const RDW_EVERYTHING: u32 = 0x1 | 0x4 | 0x80 | 0x400;
    let Ok(count) = usize::try_from(count) else { return fail(ERROR_INVALID_PARAMETER) };
    if wide(elements) == 0 || wide(colors) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let (elements, colors) = (GuestPtr::<i32>::new(wide(elements)), GuestPtr::<u32>::new(wide(colors)));
    for i in 0..count {
        let (element, color) = (elements.add(i).read(), colors.add(i).read());
        if let Some(c) = usize::try_from(element).ok().and_then(|e| COLORS.get(e)) {
            c.store(color, Ordering::Relaxed);
            call_e(op::GDI_STOCK, &[element as u64, 2, u64::from(color)]);
        }
    }
    let Some((_block, list)) = focus::top_level() else { return 0 };
    for w in list.iter().filter(|w| !foreign(*w)) {
        crate::old::SendMessageTimeoutW(narrow(w), WM_SYSCOLORCHANGE, 0, 0, SMTO_ABORTIFHUNG, PATIENCE, 0);
        crate::old::RedrawWindow(narrow(w), 0, 0, RDW_EVERYTHING);
    }
    1
}

// ------------------------------------------------------------ the caret and the mouse

/// The caret's rate: 530 ms (run r3 caret-blink-time) until it is set.
static BLINK: AtomicU32 = AtomicU32::new(530);

pub(crate) fn caret_time() -> u32 {
    BLINK.load(Ordering::Relaxed)
}

/// `BOOL SetCaretBlinkTime(UINT ms)`: a caret that is made later blinks at the
/// new rate. INFINITE stops the blinking (Learn, GetCaretBlinkTime); 0 is
/// ERROR_INVALID_PARAMETER (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetCaretBlinkTime(ms: u32) -> u32 {
    if ms == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    BLINK.store(ms, Ordering::Relaxed);
    1
}

/// `BOOL SwapMouseButton(BOOL)`: whether they were swapped before.
#[unsafe(no_mangle)]
pub extern "system" fn SwapMouseButton(swap: u32) -> u32 {
    call(op::MOUSE, &[sel::SWAP, 1, u64::from(swap != 0)]) as u32
}

/// `BOOL DragDetect(HWND, POINT)`: does the mouse leave the drag rectangle
/// around the screen point before the left button goes up or ESC goes down?
/// The rectangle reaches SM_CXDRAG and SM_CYDRAG to each side (Learn,
/// GetSystemMetrics). With the button not down there is no drag (inferred: a
/// wait for its release would not end).
#[unsafe(no_mangle)]
pub extern "system" fn DragDetect(hwnd: SPtr, at: u64) -> u32 {
    const VK_LBUTTON: i32 = 1;
    const VK_ESCAPE: u64 = 0x1B;
    const WM_KEYDOWN: u32 = 0x100;
    const WM_MOUSEMOVE: u32 = 0x200;
    const WM_LBUTTONUP: u32 = 0x202;
    const SM_CXDRAG: i32 = 68;
    const SM_CYDRAG: i32 = 69;
    let h = wide_s(hwnd);
    if crate::old::state::IsWindow(hwnd) == 0 {
        return fail(ERROR_INVALID_WINDOW_HANDLE);
    }
    if foreign(h) || crate::old::keyboard::GetKeyState(VK_LBUTTON) >= 0 {
        return 0;
    }
    let (x, y) = (at as u32 as i32, (at >> 32) as u32 as i32);
    let (cx, cy) = (geometry::GetSystemMetrics(SM_CXDRAG) as u32, geometry::GetSystemMetrics(SM_CYDRAG) as u32);
    let left = |p: Point| p.x.abs_diff(x) > cx || p.y.abs_diff(y) > cy;
    crate::old::caption::capture_loop(h, |m| match m.message {
        WM_MOUSEMOVE => left(m.pt).then_some(true),
        WM_LBUTTONUP => Some(left(m.pt)),
        WM_KEYDOWN if wide(m.w_param) == VK_ESCAPE => Some(false),
        _ => None,
    })
    .into()
}

// ------------------------------------------------------------ layout and rotation

const LAYOUT_RTL: u32 = 1;
static LAYOUT: AtomicU32 = AtomicU32::new(0);

/// `BOOL SetProcessDefaultLayout(DWORD)`: 0 or LAYOUT_RTL; another value is
/// ERROR_INVALID_PARAMETER (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDefaultLayout(layout: u32) -> u32 {
    if layout & !LAYOUT_RTL != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    LAYOUT.store(layout, Ordering::Relaxed);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn GetProcessDefaultLayout(out: Ptr) -> u32 {
    put(out, LAYOUT.load(Ordering::Relaxed))
}

/// The extended style of a new window: one without a parent or owner takes the
/// process's layout (Learn), as WS_EX_LAYOUTRTL.
pub(crate) fn with_layout(ex_style: u32, parent: u64) -> u32 {
    const WS_EX_LAYOUTRTL: u32 = 0x0040_0000;
    let rtl = parent == 0 && LAYOUT.load(Ordering::Relaxed) & LAYOUT_RTL != 0;
    if rtl { ex_style | WS_EX_LAYOUTRTL } else { ex_style }
}

/// `value` for the caller, who has to have asked for it.
fn put(out: Ptr, value: u32) -> u32 {
    if wide(out) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    GuestPtr::<u32>::new(wide(out)).write(value);
    1
}

/// `BOOL GetAutoRotationState(PAR_STATE)`: nothing tells minwine of a sensor,
/// so the display does not rotate by itself: AR_NOT_SUPPORTED and AR_NOSENSOR,
/// with AR_MULTIMON when there is more than one monitor (the flags' names).
#[unsafe(no_mangle)]
pub extern "system" fn GetAutoRotationState(out: Ptr) -> u32 {
    const SM_CMONITORS: i32 = 80;
    const AR_MULTIMON: u32 = 0x8;
    const AR_NOSENSOR: u32 = 0x10;
    const AR_NOT_SUPPORTED: u32 = 0x20;
    let several = geometry::GetSystemMetrics(SM_CMONITORS) > 1;
    put(out, AR_NOT_SUPPORTED | AR_NOSENSOR | if several { AR_MULTIMON } else { 0 })
}

/// The process's ORIENTATION_PREFERENCE.
static ORIENTATION: AtomicU32 = AtomicU32::new(0);

/// `BOOL SetDisplayAutoRotationPreferences(ORIENTATION_PREFERENCE)`: kept for
/// the process, for a display that rotates; a bit that names no orientation is
/// ERROR_INVALID_PARAMETER (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetDisplayAutoRotationPreferences(orientation: u32) -> u32 {
    const ALL_FOUR: u32 = 0xF;
    if orientation & !ALL_FOUR != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    ORIENTATION.store(orientation, Ordering::Relaxed);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDisplayAutoRotationPreferences(out: Ptr) -> u32 {
    put(out, ORIENTATION.load(Ordering::Relaxed))
}

// ------------------------------------------------------------ touch

/// Where FEEDBACK_TYPE `feedback` (1 to 11) is in a window's note.
fn feedback_bit(feedback: u32) -> Option<u32> {
    (1..=11).contains(&feedback).then(|| 2 * (feedback - 1))
}

/// `BOOL SetWindowFeedbackSetting(HWND, FEEDBACK_TYPE, DWORD flags, UINT32
/// size, const VOID *)`: whether the window shows this feedback, or with size
/// 0 that it does not say (Learn). The arguments Learn rules out are
/// ERROR_INVALID_PARAMETER (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowFeedbackSetting(hwnd: SPtr, feedback: u32, flags: u32, size: u32, value: Ptr) -> u32 {
    let value = wide(value);
    let Some(bit) = feedback_bit(feedback).filter(|_| flags == 0) else { return fail(ERROR_INVALID_PARAMETER) };
    let new = match (size, value) {
        (0, 0) => 0,
        (4, 1..) => 1 | u32::from(GuestPtr::<u32>::new(value).read() != 0) << 1,
        _ => return fail(ERROR_INVALID_PARAMETER),
    };
    if let Err(e) = crate::old::station::own_window(wide_s(hwnd)) {
        return fail(e);
    }
    let (_, e) = note(wide_s(hwnd), kept::FEEDBACK, 3 << bit, new << bit);
    if e != 0 { fail(e) } else { 1 }
}

/// `BOOL GetWindowFeedbackSetting(HWND, FEEDBACK_TYPE, DWORD flags, UINT32
/// *size, VOID *)`: TRUE when the window, or with GWFS_INCLUDE_ANCESTORS one of
/// its parents, is configured (Learn). Without `value` only the size and that
/// are answered (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowFeedbackSetting(hwnd: SPtr, feedback: u32, flags: u32, size: Ptr, value: Ptr) -> u32 {
    const GWFS_INCLUDE_ANCESTORS: u32 = 1;
    const GA_PARENT: u32 = 1;
    let Some(bit) = feedback_bit(feedback).filter(|_| flags & !GWFS_INCLUDE_ANCESTORS == 0 && wide(size) != 0) else {
        return fail(ERROR_INVALID_PARAMETER);
    };
    let size = GuestPtr::<u32>::new(wide(size));
    if wide(value) != 0 && size.read() != 4 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if crate::old::state::IsWindow(hwnd) == 0 {
        return fail(ERROR_INVALID_WINDOW_HANDLE);
    }
    let desktop = geometry::GetDesktopWindow();
    let mut h = wide_s(hwnd);
    while h != 0 && h != desktop {
        let (kept, e) = note(h, kept::FEEDBACK, 0, 0);
        if e != 0 {
            return fail(e);
        }
        if kept >> bit & 1 != 0 {
            size.write(4);
            if wide(value) != 0 {
                GuestPtr::<u32>::new(wide(value)).write(kept >> bit >> 1 & 1);
            }
            return 1;
        }
        if flags & GWFS_INCLUDE_ANCESTORS == 0 {
            break;
        }
        h = focus::GetAncestor(narrow(h), GA_PARENT);
    }
    0
}

/// `TOUCH_HIT_TESTING_INPUT` as numbers: the pointer, its point, the contact
/// area's bounds, what of them no other window covers, the orientation.
type TouchInput = [i32; 12];
/// `TOUCH_HIT_TESTING_PROXIMITY_EVALUATION` as numbers: the score, the point.
type Evaluation = [i32; 3];

/// A question about a touch.
struct Touch {
    at: (i32, i32),
    area: [i32; 4],
    out: GuestPtr<Evaluation>,
}

impl Touch {
    fn new(input: Ptr, out: Ptr) -> Option<Touch> {
        if wide(input) == 0 || wide(out) == 0 {
            return None;
        }
        let [_, x, y, l, t, r, b, sl, st, sr, sb, _] = GuestPtr::<TouchInput>::new(wide(input)).read();
        let area = if sl < sr && st < sb { [sl, st, sr, sb] } else { [l, t, r, b] };
        Some(Touch { at: (x, y), area, out: GuestPtr::new(wide(out)) })
    }

    fn answer(&self, (score, (x, y)): (u16, (i32, i32))) -> u32 {
        self.out.write([i32::from(score), x, y]);
        1
    }
}

/// `BOOL EvaluateProximityToRect(const RECT *, const TOUCH_HIT_TESTING_INPUT *,
/// TOUCH_HIT_TESTING_PROXIMITY_EVALUATION *)`.
#[unsafe(no_mangle)]
pub extern "system" fn EvaluateProximityToRect(control: Ptr, input: Ptr, out: Ptr) -> u32 {
    let Some(touch) = Touch::new(input, out).filter(|_| wide(control) != 0) else {
        return fail(ERROR_INVALID_PARAMETER);
    };
    let c = Rc::read(wide(control));
    touch.answer(proximity::rect([c.l, c.t, c.r, c.b], touch.at, touch.area))
}

/// `BOOL EvaluateProximityToPolygon(UINT32 n, const POINT *, const
/// TOUCH_HIT_TESTING_INPUT *, TOUCH_HIT_TESTING_PROXIMITY_EVALUATION *)`: `n`
/// is at least 3 (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EvaluateProximityToPolygon(n: u32, corners: Ptr, input: Ptr, out: Ptr) -> u32 {
    let Some(touch) = Touch::new(input, out).filter(|_| wide(corners) != 0 && n >= 3) else {
        return fail(ERROR_INVALID_PARAMETER);
    };
    let corners = GuestPtr::<Point>::new(wide(corners));
    let corner = |i: u32| {
        let p = corners.add(i as usize).read();
        (p.x, p.y)
    };
    touch.answer(proximity::polygon(n, corner, touch.at, touch.area))
}

// ------------------------------------------------------------ windows and resources

/// `BOOL CalculatePopupWindowPosition(const POINT *anchor, const SIZE *, UINT
/// flags, RECT *exclude, RECT *out)`: in the work area of the anchor's monitor
/// when the anchor is in it or TPM_WORKAREA asks for it, else on the whole
/// monitor (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CalculatePopupWindowPosition(anchor: Ptr, size: Ptr, flags: u32, exclude: Ptr, out: Ptr) -> u32 {
    const TPM_WORKAREA: u32 = 0x1_0000;
    const NEAREST: u32 = 2;
    if wide(anchor) == 0 || wide(size) == 0 || wide(out) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let at = GuestPtr::<Point>::new(wide(anchor)).read();
    let size = GuestPtr::<Size>::new(wide(size)).read();
    let monitor = geometry::MonitorFromPoint(u64::from(at.x as u32) | u64::from(at.y as u32) << 32, NEAREST);
    let mut mi = MonitorInfo { cb_size: size_of::<MonitorInfo>() as u32, ..MonitorInfo::default() };
    if geometry::GetMonitorInfoW(narrow(monitor), narrow(ptr::addr_of(&mut mi))) == 0 {
        return 0;
    }
    let edges = |c: Rc| [c.l, c.t, c.r, c.b];
    let [l, t, r, b] = edges(mi.work.into());
    let inside = (l..r).contains(&at.x) && (t..b).contains(&at.y);
    let room = if inside || flags & TPM_WORKAREA != 0 { [l, t, r, b] } else { edges(mi.monitor.into()) };
    let exclude = (wide(exclude) != 0).then(|| edges(Rc::read(wide(exclude))));
    let [l, t, r, b] = popup::place((at.x, at.y), (size.cx, size.cy), flags, exclude, room);
    Rc { l, t, r, b }.write(wide(out));
    1
}

/// `DWORD GetGuiResources(HANDLE process, DWORD flags)`: this process's GDI or
/// USER objects, now or at most so far. Another process does not tell, nor
/// does the session (GR_GLOBAL): ERROR_NOT_SUPPORTED.
#[unsafe(no_mangle)]
pub extern "system" fn GetGuiResources(process: SPtr, flags: u32) -> u32 {
    const GR_GLOBAL: u64 = -2i64 as u64;
    if !matches!(flags, 0 | 1 | 2 | 4) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let h = wide_s(process);
    if h == GR_GLOBAL {
        return fail(ERROR_NOT_SUPPORTED);
    }
    match k::GetProcessId(h) {
        0 => fail(ERROR_INVALID_HANDLE),
        pid if pid == k::GetCurrentProcessId() => call(op::GDI_STOCK, &[u64::from(flags), 3]) as u32,
        _ => fail(ERROR_NOT_SUPPORTED),
    }
}

/// `BOOL EndDeferWindowPosEx(HDWP, BOOL async)` (phnt, which has the second
/// argument ignored).
#[unsafe(no_mangle)]
pub extern "system" fn EndDeferWindowPosEx(positions: Ptr, _async: u32) -> u32 {
    geometry::EndDeferWindowPos(positions)
}

/// `BOOL AllowForegroundActivation(void)` (phnt): the calling process may
/// activate the foreground window.
#[unsafe(no_mangle)]
pub extern "system" fn AllowForegroundActivation() -> u32 {
    focus::AllowSetForegroundWindow(k::GetCurrentProcessId())
}

/// `BOOL SetMessageQueue(int most)` (winuser.h): a queue grows as it needs to,
/// so there is no size to set and it holds as many as asked for (inferred; a
/// call of 16-bit Windows).
#[unsafe(no_mangle)]
pub extern "system" fn SetMessageQueue(_most: i32) -> u32 {
    1
}

/// `BOOL ImpersonateDdeClientWindow(HWND client, HWND server)` (Learn): the
/// thread of the server's window takes the client's security context, which is
/// this user's: every program here runs as the same one. RevertToSelf ends it.
#[unsafe(no_mangle)]
pub extern "system" fn ImpersonateDdeClientWindow(client: SPtr, server: SPtr) -> u32 {
    const SECURITY_IMPERSONATION: u32 = 2;
    if crate::old::state::IsWindow(client) == 0 {
        return fail(ERROR_INVALID_WINDOW_HANDLE);
    }
    if let Err(e) = crate::old::station::own_window(wide_s(server)) {
        return fail(e);
    }
    let status = k::RtlImpersonateSelf(SECURITY_IMPERSONATION);
    if status == 0 { 1 } else { fail(k::RtlNtStatusToDosError(status)) }
}

// ------------------------------------------------------------ the desktop's

/// `BOOL LockWorkStation(void)`: the session is the host's, which minwine does
/// not lock: ERROR_NOT_SUPPORTED.
#[unsafe(no_mangle)]
pub extern "system" fn LockWorkStation() -> u32 {
    fail(ERROR_NOT_SUPPORTED)
}

/// `BOOL SoundSentry(void)`: the visual signal is an aid of the desktop's that
/// minwine cannot ask for, so it is not displayed, which is FALSE (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SoundSentry() -> u32 {
    fail(ERROR_NOT_SUPPORTED)
}

/// `BOOL DrawAnimatedRects(HWND, int, const RECT *from, const RECT *to)`: a
/// caption that flies over the screen is the compositor's to draw:
/// ERROR_NOT_SUPPORTED after the arguments are checked.
#[unsafe(no_mangle)]
pub extern "system" fn DrawAnimatedRects(hwnd: SPtr, kind: i32, from: Ptr, to: Ptr) -> u32 {
    const IDANI_CAPTION: i32 = 3;
    if wide_s(hwnd) != 0 && crate::old::state::IsWindow(hwnd) == 0 {
        return fail(ERROR_INVALID_WINDOW_HANDLE);
    }
    if kind != IDANI_CAPTION || wide(from) == 0 || wide(to) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    fail(ERROR_NOT_SUPPORTED)
}
