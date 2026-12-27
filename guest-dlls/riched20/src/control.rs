//! A RichEdit: its window and its state, its text and its selection, and what
//! it tells its parent.

use core::ops::Range;

use controls::richedit::{EM_RICH, set};
use guest_common::field;
use nt_types::abi::{CharRange, CreateStructW, MsgFilter, NmHdr, Rect, ReqResize, SelChange};

use crate::handle::{HFont, Hwnd};
use crate::imports::{self as im, HeapBlock};
use crate::message::*;
use crate::ptr::{GuestPtr, start_of, start_of_mut};
use crate::text::{self, Form, Text};

/// Where a window keeps its [`State`]'s address, behind the Edit control's
/// extra bytes.
const SLOT: i32 = 8;
/// The extra bytes of a window.
pub(crate) const EXTRA: i32 = 16;

const EN_MSGFILTER: u32 = 0x700;
const EN_REQUESTRESIZE: u32 = 0x701;
const EN_SELCHANGE: u32 = 0x702;
const ENM_KEYEVENTS: u32 = 0x1_0000;
const ENM_MOUSEEVENTS: u32 = 0x2_0000;
const ENM_SELCHANGE: u32 = 0x8_0000;

const SEL_TEXT: u32 = 1;
const SEL_MULTICHAR: u32 = 4;

const GWL_STYLE: i32 = -16;
const ES_NOHIDESEL: u32 = 0x100;
pub(crate) const COLOR_WINDOW: i32 = 5;
pub(crate) const COLOR_WINDOWTEXT: i32 = 8;
/// The text limit of a new control (Windows documentation of EM_LIMITTEXT).
const DEFAULT_LIMIT: u64 = 32767;

nt_types::abi_struct! {
    #[layout(size = 56, x86 = 0x34, no_padding)]
    /// A RichEdit's state: reached through [`GuestPtr`] and read field by
    /// field where a field is used, since the program's callbacks and the
    /// parent may send the control messages meanwhile.
    #[repr(C)]
    pub(crate) struct State {
        /// The font EM_SETCHARFORMAT made, the control's to delete; NULL for
        /// none.
        pub font: HFont = 0 | 0x0,
        /// The event mask, `ENM_*`.
        pub events: u32 = 8 | 0x4,
        /// 1 for `RichEdit20A`: the messages with strings of its own have
        /// ANSI ones.
        pub ansi: u32 = 12 | 0x8,
        pub back: u32 = 16 | 0xC,
        pub text: u32 = 20 | 0x10,
        /// The selection EN_SELCHANGE told last, as the Edit control's.
        pub sel: [u32; 2] = 24 | 0x14,
        /// What EM_AUTOURLDETECT, EM_SETLANGOPTIONS,
        /// EM_SETTYPOGRAPHYOPTIONS, EM_SETEDITSTYLE and EM_SETTEXTMODE set,
        /// for their EM_GET* only.
        pub urls: u32 = 32 | 0x1C,
        pub language: u32 = 36 | 0x20,
        pub typography: u32 = 40 | 0x24,
        pub edit_style: u32 = 44 | 0x28,
        pub text_mode: u32 = 48 | 0x2C,
        pub undo_limit: u32 = 52 | 0x30,
    }
}

/// A RichEdit. Its state goes with its window, which the program can destroy
/// whenever it is told something: after that, take the control anew with
/// [`Control::of`].
#[derive(Clone, Copy)]
pub(crate) struct Control {
    pub window: Hwnd,
    pub state: GuestPtr<State>,
}

/// What a text replaces.
pub(crate) enum Put {
    /// All there is: the caret goes to the start, and the text counts as not
    /// modified.
    Whole,
    /// The selection, as a step that EM_UNDO takes back or not.
    Selection { undo: bool },
}

impl Control {
    /// The one `window` is; `None` before WM_NCCREATE and after it has ended.
    pub(crate) fn of(window: Hwnd) -> Option<Control> {
        let state = GuestPtr::new(im::GetWindowLongPtrW(window, SLOT));
        (!state.is_null()).then_some(Control { window, state })
    }

    /// WM_NCCREATE: the Edit control, then RichEdit's part of it.
    pub(crate) fn create(window: Hwnd, m: Message) -> LResult {
        let made = m.to_edit(window);
        if made.is_zero() {
            return made;
        }
        let Some(block) = HeapBlock::new_zeroed(size_of::<State>() as u64) else { return LResult::ZERO };
        // The window's from here on: `destroy` takes it back.
        let c = Control { window, state: GuestPtr::new(block.into_raw()) };
        im::SetWindowLongPtrW(window, SLOT, c.state.addr());
        let mut name = [0u16; 32];
        let n = im::GetClassNameW(window, start_of_mut(&mut name), name.len() as i32).max(0) as usize;
        let ansi = name.get(n.wrapping_sub(1)) == Some(&u16::from(b'A'));
        field!(c.state, State.ansi).write(u32::from(ansi));
        c.configure(set::START, 0);
        c.set_back(im::GetSysColor(COLOR_WINDOW));
        c.set_color(im::GetSysColor(COLOR_WINDOWTEXT));
        c.edit(EM_LIMITTEXT, WParam::number(DEFAULT_LIMIT), LParam::ZERO);
        // The window's text went to the Edit control as it is.
        let cs = m.lp.ptr::<CreateStructW>();
        if !cs.is_null() {
            let title = GuestPtr::<u16>::new(nt_types::wide(field!(cs, CreateStructW.name).read()));
            if !title.is_null() && title.read() != 0xFFFF {
                c.put(&text::of_string(text::wide(title)), Put::Whole);
            }
        }
        made
    }

    /// WM_NCDESTROY: RichEdit's part goes.
    pub(crate) fn destroy(self) {
        im::SetWindowLongPtrW(self.window, SLOT, 0);
        let font = field!(self.state, State.font).read();
        drop(HeapBlock::from_raw(self.state.addr()));
        font.delete();
    }

    // -------------------------------------------------------- the Edit control

    /// The Edit control's own handling of a message.
    pub(crate) fn edit(self, id: u32, wp: WParam, lp: LParam) -> LResult {
        Message { id, wp, lp }.to_edit(self.window)
    }

    /// As [`edit`](Self::edit), for a message without parameters.
    pub(crate) fn ask(self, id: u32) -> LResult {
        self.edit(id, WParam::ZERO, LParam::ZERO)
    }

    /// Set `what`, one of [`set`]'s.
    pub(crate) fn configure(self, what: u64, value: u32) -> LResult {
        self.edit(EM_RICH, WParam::number(what), LParam::number(u64::from(value)))
    }

    pub(crate) fn set_back(self, color: u32) {
        field!(self.state, State.back).write(color);
        self.configure(set::BACK, color);
    }

    pub(crate) fn set_color(self, color: u32) {
        field!(self.state, State.text).write(color);
        self.configure(set::TEXT, color);
    }

    pub(crate) fn style(self) -> u32 {
        im::GetWindowLongW(self.window, GWL_STYLE)
    }

    pub(crate) fn set_style(self, style: u32) {
        im::SetWindowLongW(self.window, GWL_STYLE, style);
    }

    pub(crate) fn line_height(self) -> i32 {
        self.configure(set::LINE_HEIGHT, 0).int().max(1)
    }

    /// What the control's own strings are made of.
    pub(crate) fn form(self) -> Form {
        if field!(self.state, State.ansi).read() != 0 { Form::Ansi } else { Form::Wide }
    }

    // -------------------------------------------------------- text and selection

    pub(crate) fn text(self) -> Text {
        let n = self.ask(WM_GETTEXTLENGTH).uint() as usize;
        let mut w = text::units();
        w.resize(n + 1, 0);
        let got = self.edit(WM_GETTEXT, WParam::number(n as u64 + 1), LParam::at(start_of_mut(&mut w)));
        w.truncate((got.uint() as usize).min(n));
        Text(w)
    }

    /// The selection, as the Edit control's positions.
    pub(crate) fn selection(self) -> Range<usize> {
        let (mut start, mut end) = (0u32, 0u32);
        let start_at = WParam::number(GuestPtr::of(&mut start).addr());
        self.edit(EM_GETSEL, start_at, LParam::at(GuestPtr::of(&mut end)));
        start as usize..end as usize
    }

    /// The selection as RichEdit's positions.
    pub(crate) fn rich_selection(self) -> CharRange {
        let (t, s) = (self.text(), self.selection());
        CharRange { min: t.to_rich(s.start), max: t.to_rich(s.end) }
    }

    /// EM_SETSEL and EM_EXSETSEL: a `max` of -1 is the text's end, a `min` of -1
    /// deselects. The caret comes into view while the selection shows.
    pub(crate) fn select(self, range: CharRange) {
        if range.min < 0 {
            self.edit(EM_SETSEL, WParam::number(u64::MAX), LParam::ZERO);
        } else {
            let t = self.text();
            let at = |v: i32| t.to_edit(v) as u64;
            self.edit(EM_SETSEL, WParam::number(at(range.min)), LParam::number(at(range.max)));
        }
        if im::GetFocus() == self.window || self.style() & ES_NOHIDESEL != 0 {
            self.ask(EM_SCROLLCARET);
        }
    }

    /// Put `s` in the place of what `put` says.
    pub(crate) fn put(self, s: &[u16], put: Put) {
        let z = text::for_edit(s);
        let p = LParam::at(start_of(&z));
        match put {
            Put::Selection { undo } => {
                self.edit(EM_REPLACESEL, WParam::number(u64::from(undo)), p);
            }
            Put::Whole => {
                self.edit(WM_SETTEXT, WParam::ZERO, p);
                self.ask(EM_SETMODIFY);
            }
        }
    }

    // -------------------------------------------------------- the parent

    /// The header of notification `code`.
    fn header(self, code: u32) -> NmHdr {
        let id = im::GetDlgCtrlID(self.window) as u32;
        NmHdr { hwnd_from: self.window.raw(), id_from: nt_types::narrow(u64::from(id)), code, ..NmHdr::default() }
    }

    /// Send the parent WM_NOTIFY with `n`, whose header is made. The control may
    /// be gone after it.
    fn notify<T>(self, n: &mut T) -> LResult {
        let id = im::GetDlgCtrlID(self.window) as u32;
        let parent = im::GetParent(self.window);
        if parent.is_null() {
            return LResult::ZERO;
        }
        im::SendMessageW(parent, WM_NOTIFY, WParam::number(u64::from(id)), LParam::at(GuestPtr::of(n)))
    }

    /// Does the parent want to see message `id` first?
    pub(crate) fn asks_for(self, id: u32) -> bool {
        let events = field!(self.state, State.events).read();
        match id {
            WM_KEYFIRST..=WM_KEYLAST => events & ENM_KEYEVENTS != 0,
            WM_MOUSEFIRST..=WM_MOUSELAST => events & ENM_MOUSEEVENTS != 0,
            _ => false,
        }
    }

    /// EN_MSGFILTER: the parent may take a key or mouse message (`None`) or
    /// change its parameters. The control may be gone after it.
    pub(crate) fn filter(self, m: Message) -> Option<Message> {
        let mut n =
            MsgFilter { hdr: self.header(EN_MSGFILTER), message: m.id, w_param: m.wp.raw(), l_param: m.lp.raw() };
        let taken = !self.notify(&mut n).is_zero();
        let (wp, lp) = (WParam::number(nt_types::wide(n.w_param)), LParam::new(n.l_param));
        (!taken).then_some(Message { id: m.id, wp, lp })
    }

    /// EN_SELCHANGE when the selection is no more the one told last.
    pub(crate) fn tell_selection(self) {
        if field!(self.state, State.events).read() & ENM_SELCHANGE == 0 {
            return;
        }
        let told = field!(self.state, State.sel);
        let now = self.selection_words();
        if told.read() == now {
            return;
        }
        told.write(now);
        let range = self.rich_selection();
        let mut n = SelChange { hdr: self.header(EN_SELCHANGE), range, kind: selection_type(range) as u16, _pad0: 0 };
        self.notify(&mut n);
    }

    /// EM_SETEVENTMASK: the old mask.
    pub(crate) fn set_events(self, events: u32) -> LResult {
        self.configure(set::EVENTS, events);
        field!(self.state, State.sel).write(self.selection_words());
        let mask = field!(self.state, State.events);
        let old = mask.read();
        mask.write(events);
        LResult::from(old)
    }

    /// The selection as [`State`] keeps it.
    fn selection_words(self) -> [u32; 2] {
        let s = self.selection();
        [s.start as u32, s.end as u32]
    }

    /// EM_REQUESTRESIZE: the parent hears what the text needs.
    pub(crate) fn request_resize(self) {
        let mut rect = Rect::default();
        im::GetClientRect(self.window, GuestPtr::of(&mut rect));
        let lines = self.ask(EM_GETLINECOUNT).int();
        rect.bottom = rect.top + lines.saturating_mul(self.line_height());
        self.notify(&mut ReqResize { hdr: self.header(EN_REQUESTRESIZE), rect });
    }
}

/// `SEL_*`.
pub(crate) fn selection_type(r: CharRange) -> u32 {
    match r.max - r.min {
        0 => 0,
        1 => SEL_TEXT,
        _ => SEL_TEXT | SEL_MULTICHAR,
    }
}
