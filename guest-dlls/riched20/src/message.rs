//! The messages of a RichEdit, and the way to the Edit control's procedure.

use core::sync::atomic::{AtomicU64, Ordering};

pub(crate) use guest_common::message::{LParam, LResult, WParam};
use nt_types::Ptr;
use nt_types::abi::WndClassExW;

use crate::handle::{HModule, Hwnd};
use crate::imports as im;
use crate::ptr::{GuestPtr, start_of};

pub(crate) const WM_NCCREATE: u32 = 0x81;
pub(crate) const WM_NCDESTROY: u32 = 0x82;
pub(crate) const WM_SETTEXT: u32 = 0x0C;
pub(crate) const WM_GETTEXT: u32 = 0x0D;
pub(crate) const WM_GETTEXTLENGTH: u32 = 0x0E;
pub(crate) const WM_SETFONT: u32 = 0x30;
pub(crate) const WM_GETFONT: u32 = 0x31;
pub(crate) const WM_NOTIFY: u32 = 0x4E;
pub(crate) const WM_KEYFIRST: u32 = 0x100;
pub(crate) const WM_KEYLAST: u32 = 0x109;
pub(crate) const WM_MOUSEFIRST: u32 = 0x200;
pub(crate) const WM_MOUSELAST: u32 = 0x20E;
/// The first of WM_COPY, WM_PASTE, WM_CLEAR and WM_UNDO.
pub(crate) const WM_CUT: u32 = 0x300;
pub(crate) const WM_PASTE: u32 = 0x302;
pub(crate) const WM_UNDO: u32 = 0x304;

pub(crate) const EM_GETSEL: u32 = 0xB0;
pub(crate) const EM_SETSEL: u32 = 0xB1;
pub(crate) const EM_LINESCROLL: u32 = 0xB6;
pub(crate) const EM_SCROLLCARET: u32 = 0xB7;
pub(crate) const EM_SETMODIFY: u32 = 0xB9;
pub(crate) const EM_GETLINECOUNT: u32 = 0xBA;
pub(crate) const EM_LINEINDEX: u32 = 0xBB;
pub(crate) const EM_SETHANDLE: u32 = 0xBC;
pub(crate) const EM_GETHANDLE: u32 = 0xBD;
pub(crate) const EM_LINELENGTH: u32 = 0xC1;
pub(crate) const EM_REPLACESEL: u32 = 0xC2;
pub(crate) const EM_GETLINE: u32 = 0xC4;
pub(crate) const EM_LIMITTEXT: u32 = 0xC5;
pub(crate) const EM_UNDO: u32 = 0xC7;
pub(crate) const EM_FMTLINES: u32 = 0xC8;
pub(crate) const EM_LINEFROMCHAR: u32 = 0xC9;
pub(crate) const EM_EMPTYUNDOBUFFER: u32 = 0xCD;
pub(crate) const EM_GETFIRSTVISIBLELINE: u32 = 0xCE;
pub(crate) const EM_SETREADONLY: u32 = 0xCF;
pub(crate) const EM_GETLIMITTEXT: u32 = 0xD5;
pub(crate) const EM_POSFROMCHAR: u32 = 0xD6;
pub(crate) const EM_CHARFROMPOS: u32 = 0xD7;

pub(crate) const EM_CANPASTE: u32 = 0x432;
pub(crate) const EM_EXGETSEL: u32 = 0x434;
pub(crate) const EM_EXLIMITTEXT: u32 = 0x435;
pub(crate) const EM_EXLINEFROMCHAR: u32 = 0x436;
pub(crate) const EM_EXSETSEL: u32 = 0x437;
pub(crate) const EM_FINDTEXT: u32 = 0x438;
pub(crate) const EM_FORMATRANGE: u32 = 0x439;
pub(crate) const EM_GETCHARFORMAT: u32 = 0x43A;
pub(crate) const EM_GETEVENTMASK: u32 = 0x43B;
pub(crate) const EM_GETPARAFORMAT: u32 = 0x43D;
pub(crate) const EM_GETSELTEXT: u32 = 0x43E;
pub(crate) const EM_HIDESELECTION: u32 = 0x43F;
pub(crate) const EM_PASTESPECIAL: u32 = 0x440;
pub(crate) const EM_REQUESTRESIZE: u32 = 0x441;
pub(crate) const EM_SELECTIONTYPE: u32 = 0x442;
pub(crate) const EM_SETBKGNDCOLOR: u32 = 0x443;
pub(crate) const EM_SETCHARFORMAT: u32 = 0x444;
pub(crate) const EM_SETEVENTMASK: u32 = 0x445;
pub(crate) const EM_SETOLECALLBACK: u32 = 0x446;
pub(crate) const EM_SETPARAFORMAT: u32 = 0x447;
pub(crate) const EM_SETTARGETDEVICE: u32 = 0x448;
pub(crate) const EM_STREAMIN: u32 = 0x449;
pub(crate) const EM_STREAMOUT: u32 = 0x44A;
pub(crate) const EM_GETTEXTRANGE: u32 = 0x44B;
pub(crate) const EM_SETOPTIONS: u32 = 0x44D;
pub(crate) const EM_GETOPTIONS: u32 = 0x44E;
pub(crate) const EM_FINDTEXTEX: u32 = 0x44F;
pub(crate) const EM_SETUNDOLIMIT: u32 = 0x452;
pub(crate) const EM_REDO: u32 = 0x454;
pub(crate) const EM_CANREDO: u32 = 0x455;
pub(crate) const EM_GETUNDONAME: u32 = 0x456;
pub(crate) const EM_GETREDONAME: u32 = 0x457;
pub(crate) const EM_STOPGROUPTYPING: u32 = 0x458;
pub(crate) const EM_SETTEXTMODE: u32 = 0x459;
pub(crate) const EM_GETTEXTMODE: u32 = 0x45A;
pub(crate) const EM_AUTOURLDETECT: u32 = 0x45B;
pub(crate) const EM_GETAUTOURLDETECT: u32 = 0x45C;
pub(crate) const EM_GETTEXTEX: u32 = 0x45E;
pub(crate) const EM_GETTEXTLENGTHEX: u32 = 0x45F;
pub(crate) const EM_SHOWSCROLLBAR: u32 = 0x460;
pub(crate) const EM_SETTEXTEX: u32 = 0x461;
pub(crate) const EM_SETLANGOPTIONS: u32 = 0x478;
pub(crate) const EM_GETLANGOPTIONS: u32 = 0x479;
pub(crate) const EM_FINDTEXTW: u32 = 0x47B;
pub(crate) const EM_FINDTEXTEXW: u32 = 0x47C;
pub(crate) const EM_SETTYPOGRAPHYOPTIONS: u32 = 0x4CA;
pub(crate) const EM_GETTYPOGRAPHYOPTIONS: u32 = 0x4CB;
pub(crate) const EM_SETEDITSTYLE: u32 = 0x4CC;
pub(crate) const EM_GETEDITSTYLE: u32 = 0x4CD;
pub(crate) const EM_GETSCROLLPOS: u32 = 0x4DD;
pub(crate) const EM_SETSCROLLPOS: u32 = 0x4DE;
/// The last of RichEdit's own numbers; the messages a program makes up
/// follow them or are its own.
pub(crate) const EM_LAST: u32 = 0x4FF;
pub(crate) const EM_USER: u32 = 0x400;

/// A message to a window.
#[derive(Clone, Copy)]
pub(crate) struct Message {
    pub id: u32,
    pub wp: WParam,
    pub lp: LParam,
}

impl Message {
    /// Give it, sent to `window`, to the Edit control's procedure.
    pub(crate) fn to_edit(self, window: Hwnd) -> LResult {
        im::CallWindowProcW(WndProc::edit(), window, self.id, self.wp, self.lp)
    }

    /// What user32 does with it.
    pub(crate) fn to_default(self, window: Hwnd) -> LResult {
        im::DefWindowProcW(window, self.id, self.wp, self.lp)
    }
}

type WndProcFn = extern "system" fn(Hwnd, u32, WParam, LParam) -> LResult;

/// A window procedure's address, or what `CallWindowProcW` takes for one.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub(crate) struct WndProc(Ptr);

impl WndProc {
    /// One of riched20's own.
    pub(crate) fn ours(f: WndProcFn) -> WndProc {
        WndProc(nt_types::narrow(f as usize as u64))
    }

    pub(crate) const fn raw(self) -> Ptr {
        self.0
    }

    /// The Edit class's procedure.
    fn edit() -> WndProc {
        /// "Edit".
        const EDIT: [u16; 5] = [69, 100, 105, 116, 0];
        static PROC: AtomicU64 = AtomicU64::new(0);
        let known = PROC.load(Ordering::Relaxed);
        if known != 0 {
            return WndProc(nt_types::narrow(known));
        }
        let mut class = WndClassExW { cb_size: size_of::<WndClassExW>() as u32, ..WndClassExW::default() };
        im::GetClassInfoExW(HModule::NULL, start_of(&EDIT), GuestPtr::of(&mut class));
        PROC.store(nt_types::wide(class.wnd_proc), Ordering::Relaxed);
        WndProc(class.wnd_proc)
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for WndProc {}
