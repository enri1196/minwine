//! comdlg32's dialogs and their controls as types with methods (D1344), over
//! user32's messages. A control that a dialog does not have is still a
//! [`Control`], of no window: what is sent to it goes nowhere.

use guest_common::message::{LParam, WParam};

use crate::handle::Hwnd;
use crate::imports as k;
use crate::ptr::{GuestPtr, start_of_mut};
use crate::text::{self, W};

const BM_GETCHECK: u32 = 0xF0;
const BM_SETCHECK: u32 = 0xF1;
const CB_ADDSTRING: u32 = 0x143;
const CB_DELETESTRING: u32 = 0x144;
const CB_GETCURSEL: u32 = 0x147;
const CB_GETLBTEXT: u32 = 0x148;
const CB_GETLBTEXTLEN: u32 = 0x149;
const CB_INSERTSTRING: u32 = 0x14A;
const CB_RESETCONTENT: u32 = 0x14B;
const CB_SETCURSEL: u32 = 0x14E;
const CB_GETITEMDATA: u32 = 0x150;
const CB_SETITEMDATA: u32 = 0x151;
const CB_FINDSTRINGEXACT: u32 = 0x158;
const LB_ADDSTRING: u32 = 0x180;
const LB_RESETCONTENT: u32 = 0x184;
const LB_GETCURSEL: u32 = 0x188;
const LB_GETTEXT: u32 = 0x189;
const LB_GETTEXTLEN: u32 = 0x18A;
const LB_GETSELCOUNT: u32 = 0x190;
const LB_GETSELITEMS: u32 = 0x191;

const SW_HIDE: i32 = 0;
const SW_SHOW: i32 = 5;

/// The number of the message that is registered as `name`; 0 for none.
pub fn registered(name: &str) -> u32 {
    k::RegisterWindowMessageW(text::z(&text::lit(name)).ptr())
}

/// A dialog's window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Dialog(Hwnd);

impl Dialog {
    pub const fn new(h: Hwnd) -> Dialog {
        Dialog(h)
    }

    pub const fn hwnd(self) -> Hwnd {
        self.0
    }

    /// Its control `id`.
    pub fn item(self, id: u16) -> Control {
        Control(k::GetDlgItem(self.0, i32::from(id)))
    }

    /// Its list box `id`.
    pub fn list(self, id: u16) -> ListBox {
        ListBox(self.item(id))
    }

    /// Its combo box `id`.
    pub fn combo(self, id: u16) -> ComboBox {
        ComboBox(self.item(id))
    }

    pub fn title(self) -> W {
        Control(self.0).text()
    }

    pub fn set_title(self, s: &[u16]) {
        Control(self.0).set_text(s);
    }

    /// A message box over it; its answer.
    pub fn message(self, text: &[u16], caption: &[u16], flags: u32) -> i32 {
        k::MessageBoxW(self.0, text::z(text).ptr(), text::z(caption).ptr(), flags)
    }

    /// The Help button was pressed: send `owner`, the program's window, the
    /// registered message of `HELPMSGSTRING`, with `lp`.
    pub fn ask_help(self, owner: Hwnd, lp: LParam) {
        let help = registered("commdlg_help");
        if !owner.is_null() && help != 0 {
            k::SendMessageW(owner, help, WParam::window(self.0), lp);
        }
    }

    /// End the dialog, accepted or cancelled.
    pub fn end(self, accepted: bool) {
        k::EndDialog(self.0, u64::from(accepted));
    }
}

/// A control of a dialog, or no window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Control(Hwnd);

impl Control {
    pub const fn hwnd(self) -> Hwnd {
        self.0
    }

    /// Does the dialog have it?
    pub const fn exists(self) -> bool {
        !self.0.is_null()
    }

    /// The answer has the program's width: a 32-bit -1 is -1 here (D1345).
    pub fn send(self, msg: u32, wp: WParam, lp: LParam) -> i64 {
        nt_types::wide_s(k::SendMessageW(self.0, msg, wp, lp)) as i64
    }

    pub fn text(self) -> W {
        let n = k::GetWindowTextLengthW(self.0).max(0) as usize;
        let mut w = text::room(n + 1);
        let got = k::GetWindowTextW(self.0, start_of_mut(&mut w), (n + 1) as i32).max(0) as usize;
        w.truncate(got.min(n));
        w
    }

    pub fn set_text(self, s: &[u16]) {
        k::SetWindowTextW(self.0, text::z(s).ptr());
    }

    pub fn show(self, yes: bool) {
        k::ShowWindow(self.0, if yes { SW_SHOW } else { SW_HIDE });
    }

    pub fn enable(self, yes: bool) {
        k::EnableWindow(self.0, u32::from(yes));
    }

    pub fn focus(self) {
        k::SetFocus(self.0);
    }

    /// Have it drawn again.
    pub fn redraw(self) {
        k::InvalidateRect(self.0, GuestPtr::null(), 1);
    }

    /// A check box or a radio button: is it on?
    pub fn is_checked(self) -> bool {
        self.send(BM_GETCHECK, WParam::ZERO, LParam::ZERO) == 1
    }

    pub fn check(self, on: bool) {
        self.send(BM_SETCHECK, WParam::number(u64::from(on)), LParam::ZERO);
    }
}

/// A control with a list of strings, numbered from 0.
pub trait Strings: Copy {
    const ADD: u32;
    const CLEAR: u32;
    const SELECTED: u32;
    const TEXT: u32;
    const TEXT_LEN: u32;

    fn control(self) -> Control;

    /// Add `s`, where the control's order has it; its number.
    fn add(self, s: &[u16]) -> Option<usize> {
        index(self.control().send(Self::ADD, WParam::ZERO, LParam::at(text::z(s).ptr())))
    }

    fn clear(self) {
        self.control().send(Self::CLEAR, WParam::ZERO, LParam::ZERO);
    }

    /// The selected string's number (a list box with a single selection).
    fn selected(self) -> Option<usize> {
        let at = index(self.control().send(Self::SELECTED, WParam::ZERO, LParam::ZERO));
        at.filter(|_| self.control().exists())
    }

    /// String `i`.
    fn get(self, i: usize) -> Option<W> {
        let i = WParam::number(i as u64);
        let n = index(self.control().send(Self::TEXT_LEN, i, LParam::ZERO))?;
        let mut w = text::room(n + 1);
        let got = self.control().send(Self::TEXT, i, LParam::at(start_of_mut(&mut w)));
        w.truncate(got.max(0) as usize);
        Some(w)
    }
}

/// A message's answer that is a number from 0, or negative for an error.
fn index(answer: i64) -> Option<usize> {
    usize::try_from(answer).ok()
}

/// A list box.
#[derive(Clone, Copy)]
pub struct ListBox(Control);

impl Strings for ListBox {
    const ADD: u32 = LB_ADDSTRING;
    const CLEAR: u32 = LB_RESETCONTENT;
    const SELECTED: u32 = LB_GETCURSEL;
    const TEXT: u32 = LB_GETTEXT;
    const TEXT_LEN: u32 = LB_GETTEXTLEN;

    fn control(self) -> Control {
        self.0
    }
}

impl ListBox {
    /// Run `f` on the text of each selected string.
    pub fn each_selected(self, f: impl FnMut(W)) {
        match self.0.send(LB_GETSELCOUNT, WParam::ZERO, LParam::ZERO) {
            // A single selection.
            -1 => self.selected().into_iter().filter_map(|i| self.get(i)).for_each(f),
            n => {
                let n = n.max(0) as usize;
                if n == 0 {
                    return;
                }
                let mut at = crate::file::list();
                at.resize(n, 0i32);
                let got = self.0.send(LB_GETSELITEMS, WParam::number(n as u64), LParam::at(start_of_mut(&mut at)));
                let at = at.into_iter().take(got.max(0) as usize);
                at.filter_map(|i| self.get(i as usize)).for_each(f);
            }
        }
    }
}

/// A combo box.
#[derive(Clone, Copy)]
pub struct ComboBox(Control);

impl Strings for ComboBox {
    const ADD: u32 = CB_ADDSTRING;
    const CLEAR: u32 = CB_RESETCONTENT;
    const SELECTED: u32 = CB_GETCURSEL;
    const TEXT: u32 = CB_GETLBTEXT;
    const TEXT_LEN: u32 = CB_GETLBTEXTLEN;

    fn control(self) -> Control {
        self.0
    }
}

impl ComboBox {
    /// Select string `i`, or none.
    pub fn select(self, i: Option<usize>) {
        self.0.send(CB_SETCURSEL, WParam::number(i.map_or(u64::MAX, |i| i as u64)), LParam::ZERO);
    }

    /// The string `s`'s number, its case aside.
    pub fn find(self, s: &[u16]) -> Option<usize> {
        let from_the_start = WParam::number(u64::MAX);
        let at = index(self.0.send(CB_FINDSTRINGEXACT, from_the_start, LParam::at(text::z(s).ptr())));
        at.filter(|_| self.0.exists())
    }

    pub fn insert(self, i: usize, s: &[u16]) {
        self.0.send(CB_INSERTSTRING, WParam::number(i as u64), LParam::at(text::z(s).ptr()));
    }

    pub fn delete(self, i: usize) {
        self.0.send(CB_DELETESTRING, WParam::number(i as u64), LParam::ZERO);
    }

    /// The number kept with string `i`.
    pub fn data(self, i: usize) -> u32 {
        self.0.send(CB_GETITEMDATA, WParam::number(i as u64), LParam::ZERO) as u32
    }

    pub fn set_data(self, i: usize, v: u32) {
        self.0.send(CB_SETITEMDATA, WParam::number(i as u64), LParam::number(u64::from(v)));
    }
}
