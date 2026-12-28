//! A window message and the procedures that take one (D1499).

pub(crate) use guest_common::message::{LParam, LResult, WParam};

use crate::handle::Hwnd;
use crate::ptr::FnPtr;

/// The messages the core of user32 sends or knows, by their names of
/// `winuser.h`.
pub(crate) mod wm {
    pub(crate) const CREATE: u32 = 0x01;
    pub(crate) const DESTROY: u32 = 0x02;
    pub(crate) const MOVE: u32 = 0x03;
    pub(crate) const SIZE: u32 = 0x05;
    pub(crate) const ENABLE: u32 = 0x0A;
    pub(crate) const SETTEXT: u32 = 0x0C;
    pub(crate) const GETTEXT: u32 = 0x0D;
    pub(crate) const GETTEXTLENGTH: u32 = 0x0E;
    pub(crate) const PAINT: u32 = 0x0F;
    pub(crate) const CLOSE: u32 = 0x10;
    pub(crate) const QUIT: u32 = 0x12;
    pub(crate) const QUERYOPEN: u32 = 0x13;
    pub(crate) const ERASEBKGND: u32 = 0x14;
    pub(crate) const SHOWWINDOW: u32 = 0x18;
    pub(crate) const CANCELMODE: u32 = 0x1F;
    pub(crate) const SETCURSOR: u32 = 0x20;
    pub(crate) const MOUSEACTIVATE: u32 = 0x21;
    pub(crate) const GETMINMAXINFO: u32 = 0x24;
    pub(crate) const WINDOWPOSCHANGED: u32 = 0x47;
    pub(crate) const INPUTLANGCHANGEREQUEST: u32 = 0x50;
    pub(crate) const INPUTLANGCHANGE: u32 = 0x51;
    pub(crate) const CONTEXTMENU: u32 = 0x7B;
    pub(crate) const STYLECHANGING: u32 = 0x7C;
    pub(crate) const STYLECHANGED: u32 = 0x7D;
    pub(crate) const GETICON: u32 = 0x7F;
    pub(crate) const SETICON: u32 = 0x80;
    pub(crate) const NCCREATE: u32 = 0x81;
    pub(crate) const NCDESTROY: u32 = 0x82;
    pub(crate) const NCCALCSIZE: u32 = 0x83;
    pub(crate) const NCHITTEST: u32 = 0x84;
    pub(crate) const NCPAINT: u32 = 0x85;
    pub(crate) const NCACTIVATE: u32 = 0x86;
    pub(crate) const NCLBUTTONDOWN: u32 = 0xA1;
    pub(crate) const NCLBUTTONDBLCLK: u32 = 0xA3;
    pub(crate) const KEYDOWN: u32 = 0x100;
    pub(crate) const KEYUP: u32 = 0x101;
    pub(crate) const CHAR: u32 = 0x102;
    pub(crate) const DEADCHAR: u32 = 0x103;
    pub(crate) const SYSKEYDOWN: u32 = 0x104;
    pub(crate) const SYSKEYUP: u32 = 0x105;
    pub(crate) const SYSCHAR: u32 = 0x106;
    pub(crate) const SYSDEADCHAR: u32 = 0x107;
    pub(crate) const SYSCOMMAND: u32 = 0x112;
    pub(crate) const CHANGEUISTATE: u32 = 0x127;
    pub(crate) const UPDATEUISTATE: u32 = 0x128;
    pub(crate) const QUERYUISTATE: u32 = 0x129;
    pub(crate) const IME_STARTCOMPOSITION: u32 = 0x10D;
    pub(crate) const IME_COMPOSITION: u32 = 0x10F;
    pub(crate) const CTLCOLORMSGBOX: u32 = 0x132;
    pub(crate) const CTLCOLORSTATIC: u32 = 0x138;
    pub(crate) const MOUSEMOVE: u32 = 0x200;
    pub(crate) const RBUTTONUP: u32 = 0x205;
    pub(crate) const MOUSEWHEEL: u32 = 0x20A;
    pub(crate) const XBUTTONUP: u32 = 0x20C;
    pub(crate) const MOUSEHWHEEL: u32 = 0x20E;
    pub(crate) const PARENTNOTIFY: u32 = 0x210;
    pub(crate) const IME_SETCONTEXT: u32 = 0x281;
    pub(crate) const IME_NOTIFY: u32 = 0x282;
    pub(crate) const IME_CHAR: u32 = 0x286;
    pub(crate) const IME_KEYDOWN: u32 = 0x290;
    pub(crate) const IME_KEYUP: u32 = 0x291;
    pub(crate) const PRINT: u32 = 0x317;
    pub(crate) const PRINTCLIENT: u32 = 0x318;
    pub(crate) const APPCOMMAND: u32 = 0x319;
}

/// The highest number a program's message may have; the numbers above are none
/// (native run D35).
pub(crate) const LAST_MESSAGE: u32 = 0x1_FFFF;

/// The character set of a function, a text or a window procedure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Charset {
    /// The process's ANSI code page.
    Ansi,
    /// UTF-16.
    Unicode,
}

impl Charset {
    pub(crate) const fn of(ansi: bool) -> Charset {
        if ansi { Charset::Ansi } else { Charset::Unicode }
    }

    pub(crate) const fn is_ansi(self) -> bool {
        matches!(self, Charset::Ansi)
    }

    pub(crate) const fn other(self) -> Charset {
        Charset::of(!self.is_ansi())
    }
}

/// A message to a window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Message {
    pub hwnd: Hwnd,
    pub id: u32,
    pub wp: WParam,
    pub lp: LParam,
}

impl Message {
    pub(crate) const fn new(hwnd: Hwnd, id: u32, wp: WParam, lp: LParam) -> Message {
        Message { hwnd, id, wp, lp }
    }

    /// One without parameters.
    pub(crate) const fn plain(hwnd: Hwnd, id: u32) -> Message {
        Message::new(hwnd, id, WParam::ZERO, LParam::ZERO)
    }

    pub(crate) const fn with_wp(self, wp: WParam) -> Message {
        Message { wp, ..self }
    }

    pub(crate) const fn with_lp(self, lp: LParam) -> Message {
        Message { lp, ..self }
    }
}

/// `WNDPROC`.
pub(crate) type WndProcFn = extern "system" fn(Hwnd, u32, WParam, LParam) -> LResult;
/// A window procedure's address, or a procedure handle in its place.
pub(crate) type WndProc = FnPtr<WndProcFn>;
/// `TIMERPROC`, with what it leaves in the register of an answer.
pub(crate) type TimerFn = extern "system" fn(Hwnd, u32, WParam, u32) -> LResult;
/// `SENDASYNCPROC`.
pub(crate) type AsyncFn = extern "system" fn(Hwnd, u32, WParam, LResult);
/// `HOOKPROC`.
pub(crate) type HookFn = extern "system" fn(i32, WParam, LParam) -> LResult;
