//! The menus and accelerators of in-place editing (D1319): whose a command
//! of the shared menu bar is, the container's or the object's.

use com::hr;
use guest_common::invoke;
use guest_common::object::code;
use nt_types::abi::{Accel, IOleInPlaceFrameVtbl, Msg, OleInPlaceFrameInfo};
use nt_types::{Ptr, SPtr, wide, wide_s};

use crate::imports::{self as k, GlobalBlock};
use crate::medium::{GMEM_MOVEABLE, new_global, with_global};
use crate::old::base::{self, HEAP, Vector, push};
use crate::ptr::{self, GuestPtr, Monitor};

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
const MSGF_MENU: u64 = 2;
const MF_POPUP: u64 = 0x10;
const MF_SYSMENU: u64 = 0x2000;

// ------------------------------------------------------------ the descriptor

/// A shared menu: File, Edit, Container, Object, Window and Help, each some
/// of the bar's entries in a row; every second group is the object's.
#[derive(Clone, Copy)]
struct Shared {
    menu: u64,
    widths: [i32; 6],
}

/// The words of a descriptor: this, the menu in two, and the widths.
const MARK: u32 = 0x4D4C_4F4D;
const WORDS: usize = 9;

impl Shared {
    fn read(h: u64) -> Option<Shared> {
        with_global(h, |p, n| {
            if n < WORDS as u64 * 4 {
                return None;
            }
            let w = base::array::<u32>(p, WORDS);
            let menu = u64::from(w.get(1)) | u64::from(w.get(2)) << 32;
            let widths = core::array::from_fn(|i| w.get(3 + i) as i32);
            (w.get(0) == MARK).then_some(Shared { menu, widths })
        })
        .ok()
        .flatten()
    }

    /// Whether entry `i` of the menu bar is the object's.
    fn is_objects(&self, i: u32) -> bool {
        let mut end = 0u64;
        for (group, w) in self.widths.iter().enumerate() {
            end += u64::from(w.max(&0).unsigned_abs());
            if u64::from(i) < end {
                return group % 2 == 1;
            }
        }
        false
    }

    /// Whose popup menu `popup` is, when it is one of the bar's.
    fn owner_of(&self, popup: u64) -> Option<bool> {
        let n = self.widths.iter().map(|w| u64::from(w.max(&0).unsigned_abs())).sum::<u64>().min(1024) as u32;
        (0..n).find(|i| k::GetSubMenu(self.menu, *i as i32) == popup).map(|i| self.is_objects(i))
    }
}

/// `HOLEMENU OleCreateMenuDescriptor(HMENU hmenuCombined,
/// LPOLEMENUGROUPWIDTHS lpMenuWidths)`: a global block, without a menu too
/// (D1403); NULL for no widths.
#[unsafe(no_mangle)]
pub extern "system" fn OleCreateMenuDescriptor(menu: SPtr, widths: Ptr) -> u64 {
    let (menu, widths) = (wide_s(menu), wide(widths));
    if widths == 0 {
        return 0;
    }
    let from = base::array::<u32>(widths, 6);
    let mut words = [MARK, menu as u32, (menu >> 32) as u32, 0, 0, 0, 0, 0, 0];
    for (w, from) in words[3..].iter_mut().zip(from.iter()) {
        *w = from;
    }
    let n = size_of_val(&words) as u64;
    new_global(GMEM_MOVEABLE, n, |p| ptr::copy(p, words.as_ptr() as u64, n)).unwrap_or(0)
}

/// `HRESULT OleDestroyMenuDescriptor(HOLEMENU holemenu)`
#[unsafe(no_mangle)]
pub extern "system" fn OleDestroyMenuDescriptor(h: SPtr) -> u32 {
    let h = wide_s(h);
    if Shared::read(h).is_some() {
        drop(GlobalBlock::from_raw(h));
    }
    hr::S_OK
}

// ------------------------------------------------------------ dispatching

/// A frame window whose menu messages are shared out.
struct Frame {
    window: u64,
    object: u64,
    old: u64,
    shared: Shared,
    /// The popup menu that is open, or was last, is the object's.
    at_object: bool,
}

static FRAMES: Monitor<Option<Vector<Frame>>> = Monitor::new(None);

/// Run `f` on the frames; `None` from inside another such call.
fn frames<R>(f: impl FnOnce(&mut Vector<Frame>) -> R) -> Option<R> {
    FRAMES.with(|v| f(v.get_or_insert_with(|| Vector::new_in(HEAP))))
}

/// `HRESULT OleSetMenuDescriptor(HOLEMENU holemenu, HWND hwndFrame, HWND
/// hwndActiveObject, LPOLEINPLACEFRAME lpFrame, LPOLEINPLACEACTIVEOBJECT
/// lpActiveObj)`: the frame window gets a window procedure that passes the
/// messages of the object's menus to the object's window; NULL takes it
/// away. The filter for F1 that both interfaces ask for is not there. A
/// frame that is no window is `OLE_E_INVALIDHWND` (D1403); that an object's
/// is too is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn OleSetMenuDescriptor(h: SPtr, frame: SPtr, object: SPtr, _f: Ptr, _o: Ptr) -> u32 {
    let (h, window, object) = (wide_s(h), wide_s(frame), wide_s(object));
    if !crate::is_window(window) {
        return hr::OLE_E_INVALIDHWND;
    }
    if h == 0 {
        unhook(window);
        return hr::S_OK;
    }
    let Some(shared) = Shared::read(h) else { return hr::E_INVALIDARG };
    if !crate::is_window(object) {
        return hr::OLE_E_INVALIDHWND;
    }
    let is_there = frames(|v| match v.iter_mut().find(|f| f.window == window) {
        Some(f) => {
            (f.object, f.shared, f.at_object) = (object, shared, false);
            true
        }
        None => false,
    });
    if is_there != Some(false) {
        return hr::S_OK;
    }
    let old = k::GetWindowLongPtrW(window, GWLP_WNDPROC);
    let made = frames(|v| push(v, Frame { window, object, old, shared, at_object: false }));
    if let Some(Err(e)) = made {
        return e;
    }
    k::SetWindowLongPtrW(window, GWLP_WNDPROC, frame_proc as *const () as u64);
    hr::S_OK
}

/// Give the window its procedure back, unless someone else has replaced
/// ours since; then ours only passes messages on.
fn unhook(window: u64) -> Option<u64> {
    let ours = frame_proc as *const () as u64;
    if k::GetWindowLongPtrW(window, GWLP_WNDPROC) != ours {
        frames(|v| v.iter_mut().filter(|f| f.window == window).for_each(|f| f.object = 0));
        return None;
    }
    let old = frames(|v| v.iter().position(|f| f.window == window).map(|i| v.swap_remove(i).old)).flatten()?;
    k::SetWindowLongPtrW(window, GWLP_WNDPROC, old);
    Some(old)
}

enum To {
    Frame,
    Object,
    Both,
}

impl Frame {
    /// Whose message this is.
    fn route(&mut self, m: u32, wp: u64, lp: u64) -> To {
        match m {
            _ if self.object == 0 => return To::Frame,
            WM_INITMENU => {
                self.at_object = false;
                return To::Both;
            }
            WM_INITMENUPOPUP => {
                if lp >> 16 & 0xFFFF != 0 {
                    // The window menu.
                    self.at_object = false;
                } else if let Some(o) = self.shared.owner_of(wp) {
                    self.at_object = o;
                }
            }
            WM_MENUSELECT => {
                let flags = wp >> 16 & 0xFFFF;
                if flags == 0xFFFF && lp == 0 {
                    // The menu closed.
                    return To::Both;
                }
                if flags & MF_SYSMENU != 0 {
                    self.at_object = false;
                } else if lp == self.shared.menu && flags & MF_POPUP != 0 {
                    self.at_object = self.shared.is_objects(wp as u32 & 0xFFFF);
                }
            }
            WM_MENUCHAR => {}
            // A menu's, not a control's or an accelerator's.
            WM_DRAWITEM | WM_MEASUREITEM if wp == 0 => {}
            WM_COMMAND if lp == 0 && wp >> 16 & 0xFFFF == 0 => {}
            WM_ENTERIDLE if wp == MSGF_MENU => {}
            _ => return To::Frame,
        }
        if self.at_object { To::Object } else { To::Frame }
    }
}

extern "system" fn frame_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let (h, wp, lp) = (wide_s(h), wide(wp), wide_s(lp));
    let found =
        frames(|v| v.iter_mut().find(|f| f.window == h).map(|f| (f.old, f.object, f.route(m, wp, lp)))).flatten();
    let Some((old, object, to)) = found else { return k::DefWindowProcW(h, m, wp, lp) };
    if m == WM_NCDESTROY {
        frames(|v| v.retain(|f| f.window != h));
    }
    match to {
        To::Object => return k::SendMessageW(object, m, wp, lp),
        To::Both => {
            k::SendMessageW(object, m, wp, lp);
        }
        To::Frame => {}
    }
    k::CallWindowProcW(old, h, m, wp, lp)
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
fn command(table: u64, n: u32, msg: &Msg) -> Option<u16> {
    let virt = match msg.message {
        WM_KEYDOWN | WM_SYSKEYDOWN => true,
        WM_CHAR | WM_SYSCHAR => false,
        _ => return None,
    };
    if table == 0 || n == 0 {
        return None;
    }
    let n = n.min(MAX_ENTRIES);
    let mut v = Vector::<Accel>::new_in(HEAP);
    v.try_reserve_exact(n as usize).ok()?;
    v.resize(n as usize, Accel::default());
    let got = k::CopyAcceleratorTableW(table, v.as_mut_ptr() as u64, n as i32);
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
pub extern "system" fn IsAccelerator(table: SPtr, n: i32, msg: Ptr, cmd: Ptr) -> u32 {
    let (table, msg, cmd) = (wide_s(table), wide(msg), wide(cmd));
    if msg == 0 {
        return 0;
    }
    let msg = GuestPtr::<Msg>::new(msg).read();
    match command(table, n.max(0).unsigned_abs(), &msg) {
        Some(c) => {
            if cmd != 0 {
                ptr::write_u16(cmd, c);
            }
            1
        }
        None => 0,
    }
}

/// `HRESULT OleTranslateAccelerator(LPOLEINPLACEFRAME lpFrame,
/// LPOLEINPLACEFRAMEINFO lpFrameInfo, LPMSG lpmsg)`: the container's answer
/// for one of its accelerators; `S_FALSE`, go on with the message, for
/// another key (D1403).
#[unsafe(no_mangle)]
pub extern "system" fn OleTranslateAccelerator(frame: Ptr, info: Ptr, msg: Ptr) -> u32 {
    let (frame, info, msg) = (wide(frame), wide(info), wide(msg));
    if frame == 0 || info == 0 || msg == 0 {
        return hr::E_INVALIDARG;
    }
    let info = GuestPtr::<OleInPlaceFrameInfo>::new(info).read();
    let m = GuestPtr::<Msg>::new(msg).read();
    match command(wide(info.accelerators), info.entries, &m) {
        Some(cmd) => code(invoke!(frame, IOleInPlaceFrameVtbl.translate_accelerator(msg, cmd))),
        None => hr::S_FALSE,
    }
}
