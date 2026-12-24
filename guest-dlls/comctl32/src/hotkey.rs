//! `msctls_hotkey32` (D1223): the key combination the user presses, its name
//! and HKM_*.
//!
//! The rules and the text are `controls::hotkey`'s.

use crate::ctl::{self, *};
use crate::imports as im;
use controls::hotkey::{self as hk, Press};
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::{Ptr, SPtr};

/// "msctls_hotkey32".
const CLASS: [u16; 16] = [109, 115, 99, 116, 108, 115, 95, 104, 111, 116, 107, 101, 121, 51, 50, 0];

const WM_ENABLE: u32 = 0x0A;
const WM_KEYUP: u32 = 0x101;
const WM_CHAR: u32 = 0x102;
const WM_SYSKEYDOWN: u32 = 0x104;
const WM_SYSKEYUP: u32 = 0x105;
const WM_SYSCHAR: u32 = 0x106;

const HKM_SETHOTKEY: u32 = 0x401;
const HKM_GETHOTKEY: u32 = 0x402;
const HKM_SETRULES: u32 = 0x403;

const EN_CHANGE: u64 = 0x300;
const WS_EX_CLIENTEDGE: u32 = 0x200;

/// Between the edge and the text.
const MARGIN: i32 = 2;

nt_types::abi_struct! {
    #[layout(size = 64, no_padding)]
    /// The control's block (`ctl.rs`), reached as the trackbar's is.
    #[repr(C)]
    struct Control {
        common: ControlCommon = 0,
        /// HKM_GETHOTKEY's value: the key, and the `HOTKEYF_*` above it.
        key: u64 = 32,
        /// HKM_SETRULES' `HKCOMB_*` and `HOTKEYF_*`.
        invalid: u64 = 40,
        default: u64 = 48,
        /// The modifiers whose WM_KEYDOWN came last (`HOTKEYF_*`).
        down: u64 = 56,
    }
}

type Block = GuestPtr<Control>;

macro_rules! get {
    ($b:expr, $f:ident) => {
        field!($b, Control.$f).read()
    };
}

macro_rules! set {
    ($b:expr, $f:ident, $v:expr) => {
        field!($b, Control.$f).write($v)
    };
}

fn block(h: u64) -> Block {
    Block::new(ctl::block(h))
}

/// The font: WM_SETFONT's, else the system font (Learn).
fn font(b: Block) -> u64 {
    match common(b.addr(), cc::font) {
        0 => im::GetStockObject(13),
        f => f,
    }
}

/// The text the control shows, and its length.
fn text(b: Block) -> ([u16; hk::TEXT], usize) {
    let (vk, flags) = (get!(b, key) as u8, (get!(b, key) >> 8) as u8);
    let mut name = [0u16; hk::NAME];
    let n = if vk != 0 {
        // MAPVK_VK_TO_VSC; the scan code as WM_KEYDOWN's lParam has it.
        let extended = u32::from(flags & hk::HOTKEYF_EXT != 0) << 24;
        let scan = im::MapVirtualKeyW(vk.into(), 0) & 0xFF;
        im::GetKeyNameTextW((scan << 16 | extended) as i32, ptr::addr_of(&mut name), name.len() as i32)
    } else {
        0
    };
    let mut out = [0u16; hk::TEXT];
    let len = hk::text(flags, &name[..n.max(0) as usize], &mut out);
    (out, len)
}

/// The caret after the text.
fn place_caret(h: u64) {
    let b = block(h);
    if im::GetFocus() == h {
        let (mut t, n) = text(b);
        let (width, height) = ctl::extent(h, font(b), ptr::addr_of(&mut t), n);
        im::SetCaretPos(MARGIN + width, (ctl::client(h).height() - height) / 2);
    }
}

fn show(h: u64) {
    ctl::redraw(h);
    place_caret(h);
}

/// The user's hot key: EN_CHANGE when it is another one (Learn).
fn change(h: u64, key: u16) {
    let b = block(h);
    if get!(b, key) != u64::from(key) {
        set!(b, key, key.into());
        show(h);
        let id = u64::from(im::GetDlgCtrlID(h) as u16);
        ctl::forward(h, WM_COMMAND, id | EN_CHANGE << 16, h);
    }
}

/// The modifiers held: those whose messages came, and those of the thread's
/// key state.
fn held(b: Block) -> u8 {
    [(0x10, hk::HOTKEYF_SHIFT), (0x11, hk::HOTKEYF_CONTROL), (0x12, hk::HOTKEYF_ALT)]
        .into_iter()
        .filter(|&(vk, _)| ctl::held(vk))
        .fold(get!(b, down) as u8, |a, (_, bit)| a | bit)
}

/// A key goes down; false when it is DefWindowProc's as well.
fn key_down(h: u64, wp: u64, lp: u64) -> bool {
    let b = block(h);
    let ruled = |mods| hk::ruled(mods, get!(b, invalid) as u32, get!(b, default) as u8);
    match hk::press(wp as u8) {
        Press::Modifier(bit) => {
            set!(b, down, get!(b, down) | u64::from(bit));
            change(h, u16::from(ruled(held(b))) << 8);
            true
        }
        Press::Passed => {
            // No hot key any more (inferred).
            change(h, 0);
            false
        }
        Press::Key => {
            let extended = if lp >> 24 & 1 != 0 { hk::HOTKEYF_EXT } else { 0 };
            change(h, u16::from(ruled(held(b)) | extended) << 8 | wp as u8 as u16);
            true
        }
    }
}

fn key_up(h: u64, wp: u64) -> bool {
    let b = block(h);
    match hk::press(wp as u8) {
        Press::Modifier(bit) => {
            set!(b, down, get!(b, down) & !u64::from(bit));
            let left = held(b) & !bit;
            change(h, hk::released(get!(b, key) as u16, left, get!(b, invalid) as u32, get!(b, default) as u8));
            true
        }
        Press::Passed => false,
        Press::Key => true,
    }
}

fn paint(h: u64, hdc: u64) {
    let b = block(h);
    let enabled = ctl::style(h) & WS_DISABLED == 0;
    let c = ctl::client(h);
    ctl::fill(hdc, c, if enabled { COLOR_WINDOW } else { COLOR_BTNFACE });
    let (mut t, n) = text(b);
    let old = im::SelectObject(hdc, font(b));
    let color = im::GetSysColor(if enabled { COLOR_WINDOWTEXT } else { COLOR_GRAYTEXT });
    let r = controls::theme::Rect { l: c.l + MARGIN, ..c };
    ctl::text(hdc, r, ptr::addr_of(&mut t), n, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX, color);
    im::SelectObject(hdc, old);
}

fn make_caret(h: u64) {
    im::CreateCaret(h, 0, 0, ctl::font_height(h, font(block(h))));
    place_caret(h);
    im::ShowCaret(h);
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
        if m == WM_NCCREATE {
            // A sunken edge (inferred).
            let ex = im::GetWindowLongPtrW(h, GWL_EXSTYLE);
            im::SetWindowLongPtrW(h, GWL_EXSTYLE, ex | u64::from(WS_EX_CLIENTEDGE));
            if !ctl::create_block(h, lp, (size_of::<Control>() / 8) as u64) {
                return 0;
            }
        }
        return im::DefWindowProcW(h, m, wp, lp);
    }
    match m {
        WM_CREATE | WM_CHAR | WM_SYSCHAR => 0,
        WM_ERASEBKGND => 1,
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, hdc)),
        WM_GETDLGCODE => 0x81, // DLGC_WANTCHARS | DLGC_WANTARROWS
        WM_LBUTTONDOWN => {
            im::SetFocus(h);
            0
        }
        WM_SETFOCUS => {
            make_caret(h);
            0
        }
        WM_KILLFOCUS => {
            // The releases go to another window: a modifier alone goes now.
            set!(b, down, 0);
            im::DestroyCaret();
            if get!(b, key) & 0xFF == 0 {
                change(h, 0);
            }
            0
        }
        WM_ENABLE => {
            ctl::redraw(h);
            0
        }
        WM_SETFONT => {
            let r = ctl::default(h, m, wp, lp);
            if im::GetFocus() == h {
                im::DestroyCaret();
                make_caret(h);
            }
            r
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if key_down(h, wp, lp) => 0,
        WM_KEYUP | WM_SYSKEYUP if key_up(h, wp) => 0,
        HKM_SETHOTKEY => {
            set!(b, key, wp & 0xFFFF);
            show(h);
            0
        }
        HKM_GETHOTKEY => get!(b, key),
        HKM_SETRULES => {
            set!(b, invalid, wp & 0xFFFF);
            set!(b, default, lp & 0xFF);
            0
        }
        _ => ctl::default(h, m, wp, lp),
    }
}
