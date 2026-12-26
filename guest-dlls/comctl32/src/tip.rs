//! A control's tooltip window (TCS_TOOLTIPS, TBSTYLE_TOOLTIPS, RBS_TOOLTIPS):
//! its own, or one the program gave it.

use core::mem::size_of;

use controls::theme::Rect;
use nt_types::abi::{self, Msg, TtToolInfoW};

use crate::block::Word;
use crate::ctl::{WM_MOUSEFIRST, WM_MOUSELAST};
use crate::draw::to_abi;
use crate::handle::{HMenu, HModule, Hwnd};
use crate::imports as im;
use crate::ptr::{GuestPtr, start_of};
use crate::text::TEXT_CALLBACK;
use crate::window::{LParam, Message, WParam, Window};

pub(crate) const TTM_ADDTOOLW: u32 = 0x432;
pub(crate) const TTM_DELTOOLW: u32 = 0x433;
pub(crate) const TTM_NEWTOOLRECTW: u32 = 0x434;
pub(crate) const TTM_RELAYEVENT: u32 = 0x407;
pub(crate) const TTM_GETTOOLCOUNT: u32 = 0x40D;
pub(crate) const TTM_ENUMTOOLSW: u32 = 0x43A;

/// A tooltip window, or none: what is said to none goes nowhere.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tip(Hwnd);

impl Word for Tip {
    fn from_word(w: u64) -> Tip {
        Tip(Hwnd::from_word(w))
    }
    fn word(self) -> u64 {
        self.0.word()
    }
}

impl Window for Tip {
    fn hwnd(self) -> Hwnd {
        self.0
    }
}

impl Tip {
    pub(crate) const NONE: Tip = Tip(Hwnd::NULL);

    pub(crate) const fn new(window: Hwnd) -> Tip {
        Tip(window)
    }

    pub(crate) const fn is_none(self) -> bool {
        self.0.is_null()
    }

    /// Make one for the control `owner`, which owns it: never activated.
    pub(crate) fn make(owner: Hwnd) -> Tip {
        let inst = HModule::from_wide(im::GetWindowLongPtrW(owner, -6));
        let (class, no_name) = (start_of(crate::tooltip::CLASS), GuestPtr::null());
        Tip(im::CreateWindowExW(0, class, no_name, 0x2, 0, 0, 0, 0, owner, HMenu::NULL, inst, GuestPtr::null()))
    }

    fn tell(self, m: u32, mut tool: TtToolInfoW) {
        if !self.is_none() {
            self.0.send(m, WParam::ZERO, LParam::at(GuestPtr::of(&mut tool)));
        }
    }

    /// Add the tool `id` of `window`, at `r`, with its text asked of `window`
    /// (LPSTR_TEXTCALLBACK).
    pub(crate) fn add_tool(self, window: Hwnd, id: u64, r: Rect) {
        self.tell(TTM_ADDTOOLW, tool(window, id, r));
    }

    /// The tool is at `r` now.
    pub(crate) fn move_tool(self, window: Hwnd, id: u64, r: Rect) {
        self.tell(TTM_NEWTOOLRECTW, tool(window, id, r));
    }

    pub(crate) fn remove_tool(self, window: Hwnd, id: u64) {
        self.tell(
            TTM_DELTOOLW,
            TtToolInfoW { rect: abi::Rect::default(), text: 0, ..tool(window, id, Rect::default()) },
        );
    }

    /// Hand it the mouse message `m` of `window` (TTM_RELAYEVENT's MSG).
    pub(crate) fn relay(self, window: Hwnd, m: Message) {
        if self.is_none() || !(WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m.id) {
            return;
        }
        let mut msg =
            Msg { hwnd: window.raw(), message: m.id, w_param: m.wp.raw(), l_param: m.lp.raw(), ..Msg::default() };
        self.0.send(TTM_RELAYEVENT, WParam::ZERO, LParam::at(GuestPtr::of(&mut msg)));
    }
}

fn tool(window: Hwnd, id: u64, r: Rect) -> TtToolInfoW {
    TtToolInfoW {
        cb_size: size_of::<TtToolInfoW>() as u32,
        hwnd: window.raw(),
        id: nt_types::narrow(id),
        rect: to_abi(r),
        text: TEXT_CALLBACK.arg(),
        ..TtToolInfoW::default()
    }
}
