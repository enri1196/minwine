//! The menus and accelerators of in-place editing (D1319, D1484): whose a
//! command of the shared menu bar is, the container's or the object's.

use com::hr;
use guest_common::com::{IOleInPlaceActiveObject, IOleInPlaceFrame};
use guest_common::message::{LParam, LResult, WParam};
use guest_common::object::{Answer, OK, code};
use nt_types::abi::{Accel, Msg, OleInPlaceFrameInfo, OleMenuGroupWidths};
use nt_types::wide;

use crate::base::{HEAP, Vector, make_room};
use crate::handle::{HAccel, HMenu, HOleMenu, Hwnd, Owned, WndProc};
use crate::imports::{self as k, RwLock};
use crate::medium::{GMEM_MOVEABLE, Locked, global_of};
use crate::ptr::{FnPtr, GuestPtr, start_of_mut};

const GWLP_WNDPROC: i32 = -4;
const WM_NCDESTROY: u32 = 0x82;
const WM_DRAWITEM: u32 = 0x2B;
const WM_MEASUREITEM: u32 = 0x2C;
const WM_COMMAND: u32 = 0x111;
const WM_INITMENU: u32 = 0x116;
const WM_INITMENUPOPUP: u32 = 0x117;
const WM_MENUSELECT: u32 = 0x11F;
const WM_MENUCHAR: u32 = 0x120;
const WM_ENTERIDLE: u32 = 0x121;
const MSGF_MENU: u32 = 2;
const MF_POPUP: u16 = 0x10;
const MF_SYSMENU: u16 = 0x2000;

// ------------------------------------------------------------ the descriptor

/// A shared menu: File, Edit, Container, Object, Window and Help, each some
/// of the bar's entries in a row; every second group is the object's.
#[derive(Clone, Copy)]
struct Bar {
    menu: HMenu,
    widths: [u32; 6],
}

/// The words of a descriptor: this, the menu in two, and the widths.
const MARK: u32 = 0x4D4C_4F4D;

impl Bar {
    fn read(h: HOleMenu) -> Option<Bar> {
        let block = Locked::of(h.into()).ok()?;
        let [mark, low, high, widths @ ..] = block.read::<[u32; 9]>()?;
        let menu = HMenu::from_wide(u64::from(low) | u64::from(high) << 32);
        (mark == MARK).then_some(Bar { menu, widths })
    }

    /// The words of the descriptor that [`read`](Self::read) reads.
    fn words(&self) -> [u32; 9] {
        let (menu, [a, b, c, d, e, f]) = (self.menu.wide(), self.widths);
        [MARK, menu as u32, (menu >> 32) as u32, a, b, c, d, e, f]
    }

    /// How many entries each group has: a negative number is none.
    fn groups(&self) -> impl Iterator<Item = u64> {
        self.widths.into_iter().map(|w| u64::from(w.cast_signed().max(0).unsigned_abs()))
    }

    /// Whether entry `i` of the menu bar is the object's.
    fn is_objects(&self, i: u32) -> bool {
        let mut end = 0;
        for (group, n) in self.groups().enumerate() {
            end += n;
            if u64::from(i) < end {
                return group % 2 == 1;
            }
        }
        false
    }

    /// Whose popup menu `popup` is, when it is one of the bar's.
    fn owner_of(&self, popup: HMenu) -> Option<bool> {
        let n = self.groups().sum::<u64>().min(1024) as u32;
        (0..n).find(|i| k::GetSubMenu(self.menu, i.cast_signed()) == popup).map(|i| self.is_objects(i))
    }
}

/// `HOLEMENU OleCreateMenuDescriptor(HMENU hmenuCombined,
/// LPOLEMENUGROUPWIDTHS lpMenuWidths)`: a global block, without a menu too
/// (D1403); NULL for no widths.
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateMenuDescriptor(menu: HMenu, widths: GuestPtr<OleMenuGroupWidths>) -> HOleMenu {
    if widths.is_null() {
        return HOleMenu::NULL;
    }
    let bar = Bar { menu, widths: widths.cast().read() };
    global_of(GMEM_MOVEABLE, bar.words()).map_or(HOleMenu::NULL, |h| h.into_handle().into())
}

/// `HRESULT OleDestroyMenuDescriptor(HOLEMENU holemenu)`
#[unsafe(no_mangle)]
pub extern "system" fn OleDestroyMenuDescriptor(h: HOleMenu) -> u32 {
    if Bar::read(h).is_some() {
        drop(Owned::new(crate::handle::HGlobal::from(h)));
    }
    hr::S_OK
}

// ------------------------------------------------------------ dispatching

/// A frame window whose menu messages are shared out.
#[derive(Clone, Copy)]
struct Frame {
    window: Hwnd,
    /// The object's window, or NULL when it gets none any more.
    object: Hwnd,
    old: FnPtr<WndProc>,
    /// The window has our procedure, or one that another put before it.
    hooked: bool,
    bar: Bar,
    /// The popup menu that is open, or was last, is the object's.
    at_object: bool,
}

/// The frames, those too that have their own procedure back: a message may be
/// on its way to ours still. No window is called, and no menu asked, while
/// they are locked.
static FRAMES: RwLock<Option<Vector<Frame>>> = RwLock::new(None);

/// What `f` does with the frame `window`, if it is one.
fn with_frame<R>(window: Hwnd, f: impl FnOnce(&mut Frame) -> R) -> Option<R> {
    let mut frames = FRAMES.write();
    frames.as_mut()?.iter_mut().find(|f| f.window == window).map(f)
}

/// The frame `window`, which is none from now on.
fn take_frame(window: Hwnd) -> Option<Frame> {
    let mut frames = FRAMES.write();
    let frames = frames.as_mut()?;
    let i = frames.iter().position(|f| f.window == window)?;
    Some(frames.swap_remove(i))
}

fn ours() -> FnPtr<WndProc> {
    FnPtr::of(frame_proc as WndProc)
}

/// `HRESULT OleSetMenuDescriptor(HOLEMENU holemenu, HWND hwndFrame, HWND
/// hwndActiveObject, LPOLEINPLACEFRAME lpFrame, LPOLEINPLACEACTIVEOBJECT
/// lpActiveObj)`: the frame window gets a window procedure that passes the
/// messages of the object's menus to the object's window; NULL takes it
/// away. The filter for F1 that both interfaces ask for is not there. A
/// frame that is no window is `OLE_E_INVALIDHWND` (D1403); that an object's
/// is too is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn OleSetMenuDescriptor(
    h: HOleMenu,
    window: Hwnd,
    object: Hwnd,
    _frame: GuestPtr<IOleInPlaceFrame>,
    _active: GuestPtr<IOleInPlaceActiveObject>,
) -> u32 {
    if !crate::is_window(window) {
        return hr::OLE_E_INVALIDHWND;
    }
    if h.is_null() {
        unhook(window);
        return hr::S_OK;
    }
    let Some(bar) = Bar::read(h) else { return hr::E_INVALIDARG };
    if !crate::is_window(object) {
        return hr::OLE_E_INVALIDHWND;
    }
    code(hook(window, object, bar))
}

/// Give the window our procedure, unless it has it, and note the frame, in one
/// step: another thread may do the same, or [`unhook`].
fn hook(window: Hwnd, object: Hwnd, bar: Bar) -> Answer {
    let mut frames = FRAMES.write();
    let frames = frames.get_or_insert_with(|| Vector::new_in(HEAP));
    // A window that has its own procedure back ends unheard.
    frames.retain(|f| crate::is_window(f.window));
    let old = k::GetWindowLongPtrW(window, GWLP_WNDPROC);
    let mut new = Frame { window, object, old, hooked: true, bar, at_object: false };
    match frames.iter_mut().find(|f| f.window == window) {
        Some(frame) => {
            let hooked = frame.hooked;
            // The program may have put ours back itself.
            if hooked || old == ours() {
                new.old = frame.old;
            }
            *frame = new;
            if hooked {
                return OK;
            }
        }
        None if old == ours() => return Err(hr::E_UNEXPECTED),
        None => {
            make_room(frames)?;
            frames.push(new);
        }
    }
    k::SetWindowLongPtrW(window, GWLP_WNDPROC, ours());
    OK
}

/// Give the window its procedure back, unless someone else has replaced
/// ours since; then ours only passes messages on.
fn unhook(window: Hwnd) {
    with_frame(window, |f| {
        f.object = Hwnd::NULL;
        if f.hooked && k::GetWindowLongPtrW(window, GWLP_WNDPROC) == ours() {
            k::SetWindowLongPtrW(window, GWLP_WNDPROC, f.old);
            f.hooked = false;
        }
    });
}

enum To {
    Frame,
    Object,
    Both,
}

impl Frame {
    /// Whose message this is.
    fn route(&mut self, m: u32, wp: WParam, lp: LParam) -> To {
        match m {
            _ if self.object.is_null() => return To::Frame,
            WM_INITMENU => {
                self.at_object = false;
                return To::Both;
            }
            WM_INITMENUPOPUP => {
                if lp.high() != 0 {
                    // The window menu.
                    self.at_object = false;
                } else if let Some(o) = self.bar.owner_of(HMenu::from_wide(wp.wide())) {
                    self.at_object = o;
                }
            }
            WM_MENUSELECT => {
                let flags = wp.high();
                if flags == 0xFFFF && lp.is_zero() {
                    // The menu closed.
                    return To::Both;
                }
                if flags & MF_SYSMENU != 0 {
                    self.at_object = false;
                } else if HMenu::from_wide(lp.wide()) == self.bar.menu && flags & MF_POPUP != 0 {
                    self.at_object = self.bar.is_objects(wp.low().into());
                }
            }
            WM_MENUCHAR => {}
            // A menu's, not a control's or an accelerator's.
            WM_DRAWITEM | WM_MEASUREITEM if wp.is_zero() => {}
            WM_COMMAND if lp.is_zero() && wp.high() == 0 => {}
            WM_ENTERIDLE if wp == WParam::number(MSGF_MENU.into()) => {}
            _ => return To::Frame,
        }
        if self.at_object { To::Object } else { To::Frame }
    }
}

extern "system" fn frame_proc(window: Hwnd, m: u32, wp: WParam, lp: LParam) -> LResult {
    let found = if m == WM_NCDESTROY { take_frame(window) } else { with_frame(window, |f| *f) };
    let Some(mut frame) = found else { return k::DefWindowProcW(window, m, wp, lp) };
    let was = frame.at_object;
    let to = frame.route(m, wp, lp);
    if frame.at_object != was {
        with_frame(window, |f| f.at_object = frame.at_object);
    }
    match to {
        To::Object => return k::SendMessageW(frame.object, m, wp, lp),
        To::Both => {
            k::SendMessageW(frame.object, m, wp, lp);
        }
        To::Frame => {}
    }
    k::CallWindowProcW(frame.old, window, m, wp, lp)
}

// ------------------------------------------------------------ accelerators

const WM_KEYDOWN: u32 = 0x100;
const WM_CHAR: u32 = 0x102;
const WM_SYSKEYDOWN: u32 = 0x104;
const WM_SYSCHAR: u32 = 0x106;
const FVIRTKEY: u8 = 1;
const FSHIFT: u8 = 4;
const FCONTROL: u8 = 8;
const FALT: u8 = 0x10;
const MAX_ENTRIES: u32 = 0x7FFF;

/// The command of the first entry of `table` for the message: a key by its
/// virtual key and the modifiers held, a character by itself, as user32's
/// TranslateAccelerator takes them (D409), but WM_SYSCHAR too, which that
/// does not (D1403).
fn command(table: HAccel, n: u32, msg: &Msg) -> Option<u16> {
    let virt = match msg.message {
        WM_KEYDOWN | WM_SYSKEYDOWN => true,
        WM_CHAR | WM_SYSCHAR => false,
        _ => return None,
    };
    if table.is_null() || n == 0 {
        return None;
    }
    let n = n.min(MAX_ENTRIES);
    let mut v = Vector::<Accel>::new_in(HEAP);
    v.try_reserve_exact(n as usize).ok()?;
    v.resize(n as usize, Accel::default());
    let got = k::CopyAcceleratorTableW(table, start_of_mut(&mut v), n.cast_signed());
    v.truncate(got.max(0) as usize);
    let held = [(0x10, FSHIFT), (0x11, FCONTROL), (0x12, FALT)];
    let held = held.into_iter().filter(|(vk, _)| k::GetKeyState(*vk) < 0).fold(0, |m, (_, bit)| m | bit);
    let key = wide(msg.w_param);
    let fits = |e: &&Accel| {
        (e.virt & FVIRTKEY != 0) == virt && u64::from(e.key) == key && e.virt & (FSHIFT | FCONTROL | FALT) == held
    };
    v.iter().find(fits).map(|e| e.cmd)
}

/// `BOOL IsAccelerator(HACCEL hAccel, int cAccelEntries, LPMSG lpMsg, WORD
/// *lpwCmd)`
#[unsafe(no_mangle)]
pub extern "system" fn IsAccelerator(table: HAccel, n: i32, msg: GuestPtr<Msg>, cmd: GuestPtr<u16>) -> u32 {
    if msg.is_null() {
        return 0;
    }
    let Some(found) = command(table, n.max(0).unsigned_abs(), &msg.read()) else { return 0 };
    if !cmd.is_null() {
        cmd.write(found);
    }
    1
}

/// `HRESULT OleTranslateAccelerator(LPOLEINPLACEFRAME lpFrame,
/// LPOLEINPLACEFRAMEINFO lpFrameInfo, LPMSG lpmsg)`: the container's answer
/// for one of its accelerators; `S_FALSE`, go on with the message, for
/// another key (D1403).
#[unsafe(no_mangle)]
pub extern "system" fn OleTranslateAccelerator(
    frame: GuestPtr<IOleInPlaceFrame>,
    info: GuestPtr<OleInPlaceFrameInfo>,
    msg: GuestPtr<Msg>,
) -> u32 {
    if frame.is_null() || info.is_null() || msg.is_null() {
        return hr::E_INVALIDARG;
    }
    let info = info.read();
    match command(HAccel::new(info.accelerators), info.entries, &msg.read()) {
        Some(cmd) => frame.translate_accelerator(msg, cmd),
        None => hr::S_FALSE,
    }
}
