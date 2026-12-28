//! The Edit class (M9 Task 26, D371, D394): user32's window procedure over
//! `controls::edit`, registered as a system class with run r3's class data
//! (`ctl-classinfo-edit`), drawn in the classic look, talking to its parent
//! in r3's orders (`ctl-edit-*-trace`).
//!
//! The text lives in an `LMEM_MOVEABLE` HLOCAL, NUL-terminated, as
//! Windows keeps it (EM_GETHANDLE gives it out); the state is
//! [`State`]'s words in a heap block whose address is the window's extra
//! bytes. A handler loads the state, works, and saves it before anything
//! that sends a message: a parent's notification handler may send the
//! control messages of its own.

use crate::old::controls::{fill_brush, invalidate, rect_of, select, send, set_bk_mode, set_text_color, style_of};
use crate::old::imports::{self as k, GlobalBlock, HeapBlock, LocalBlock};
use crate::old::ptr::{GuestPtr, GuestSlice, HeapUnits};
use crate::old::rect::Rc;
use crate::old::{call_e, ptr};
use controls::edit::{self as e, Kind, Layout, Line, Measure, Outcome, State, Store, Tabs, Undo};
use controls::edittext::{EM_GETLINE, EM_REPLACESEL, EM_SETPASSWORDCHAR};
use controls::richedit;
use core::mem::size_of;
use guest_common::field;
use nt_types::abi::{CreateStructW, Msg, TextMetricW};
use nt_types::window::{self as op, gdi_dc as d, gdi_text as t};
use nt_types::{Ptr, SPtr};

const WM_NCCREATE: u32 = 0x81;
const WM_NCDESTROY: u32 = 0x82;
const WM_CREATE: u32 = 0x01;
const WM_SIZE: u32 = 0x05;
const WM_SETFOCUS: u32 = 0x07;
const WM_KILLFOCUS: u32 = 0x08;
const WM_ENABLE: u32 = 0x0A;
const WM_SETTEXT: u32 = 0x0C;
const WM_GETTEXT: u32 = 0x0D;
const WM_GETTEXTLENGTH: u32 = 0x0E;
const WM_PAINT: u32 = 0x0F;
const WM_ERASEBKGND: u32 = 0x14;
const WM_SETFONT: u32 = 0x30;
const WM_GETFONT: u32 = 0x31;
const WM_CONTEXTMENU: u32 = 0x7B;
const WM_GETDLGCODE: u32 = 0x87;
const WM_KEYDOWN: u32 = 0x100;
const WM_CHAR: u32 = 0x102;
const WM_SYSKEYDOWN: u32 = 0x104;
const WM_HSCROLL: u32 = 0x114;
const WM_VSCROLL: u32 = 0x115;
const WM_MOUSEMOVE: u32 = 0x200;
const WM_LBUTTONDOWN: u32 = 0x201;
const WM_LBUTTONUP: u32 = 0x202;
const WM_LBUTTONDBLCLK: u32 = 0x203;
const WM_MOUSEWHEEL: u32 = 0x20A;
const WM_CAPTURECHANGED: u32 = 0x215;
const MK_SHIFT: u64 = 0x4;
const WM_CUT: u32 = 0x300;
const WM_COPY: u32 = 0x301;
const WM_PASTE: u32 = 0x302;
const WM_CLEAR: u32 = 0x303;
const WM_UNDO: u32 = 0x304;
const WM_CTLCOLOREDIT: u32 = 0x133;
const WM_CTLCOLORSTATIC: u32 = 0x138;

const EM_GETSEL: u32 = 0xB0;
pub(crate) const EM_SETSEL: u32 = 0xB1;
const EM_GETRECT: u32 = 0xB2;
const EM_SETRECT: u32 = 0xB3;
const EM_SETRECTNP: u32 = 0xB4;
const EM_SCROLL: u32 = 0xB5;
const EM_LINESCROLL: u32 = 0xB6;
const EM_SCROLLCARET: u32 = 0xB7;
const EM_GETMODIFY: u32 = 0xB8;
const EM_SETMODIFY: u32 = 0xB9;
const EM_GETLINECOUNT: u32 = 0xBA;
const EM_LINEINDEX: u32 = 0xBB;
const EM_SETHANDLE: u32 = 0xBC;
const EM_GETHANDLE: u32 = 0xBD;
const EM_GETTHUMB: u32 = 0xBE;
const EM_LINELENGTH: u32 = 0xC1;
const EM_LIMITTEXT: u32 = 0xC5;
const EM_CANUNDO: u32 = 0xC6;
const EM_UNDO: u32 = 0xC7;
const EM_FMTLINES: u32 = 0xC8;
const EM_LINEFROMCHAR: u32 = 0xC9;
const EM_SETTABSTOPS: u32 = 0xCB;
const EM_EMPTYUNDOBUFFER: u32 = 0xCD;
const EM_GETFIRSTVISIBLELINE: u32 = 0xCE;
const EM_SETREADONLY: u32 = 0xCF;
const EM_SETWORDBREAKPROC: u32 = 0xD0;
const EM_GETWORDBREAKPROC: u32 = 0xD1;
const EM_GETPASSWORDCHAR: u32 = 0xD2;
const EM_SETMARGINS: u32 = 0xD3;
const EM_GETMARGINS: u32 = 0xD4;
const EM_GETLIMITTEXT: u32 = 0xD5;
const EM_POSFROMCHAR: u32 = 0xD6;
const EM_CHARFROMPOS: u32 = 0xD7;
const EM_SETIMESTATUS: u32 = 0xD8;
const EM_GETIMESTATUS: u32 = 0xD9;

const EN_SETFOCUS: u32 = 0x100;
const EN_KILLFOCUS: u32 = 0x200;
const EN_CHANGE: u32 = 0x300;
const EN_UPDATE: u32 = 0x400;
const EN_ERRSPACE: u32 = 0x500;
const EN_MAXTEXT: u32 = 0x501;
const EN_HSCROLL: u32 = 0x601;
const EN_VSCROLL: u32 = 0x602;

const ES_CENTER: u32 = 0x1;
const ES_RIGHT: u32 = 0x2;
const ES_MULTILINE: u32 = 0x4;
const ES_UPPERCASE: u32 = 0x8;
const ES_LOWERCASE: u32 = 0x10;
const ES_PASSWORD: u32 = 0x20;
const ES_AUTOVSCROLL: u32 = 0x40;
const ES_AUTOHSCROLL: u32 = 0x80;
const ES_NOHIDESEL: u32 = 0x100;
const ES_OEMCONVERT: u32 = 0x400;
const ES_READONLY: u32 = 0x800;
const ES_NUMBER: u32 = 0x2000;
const ES_WANTRETURN: u32 = 0x1000;
const WS_HSCROLL: u32 = 0x0010_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_DISABLED: u32 = 0x0800_0000;
const GWL_STYLE: i64 = -16;

/// WM_GETDLGCODE (run r3 ctl-dlgcode-edit 0x89, -multi 0x8d):
/// DLGC_WANTCHARS | DLGC_HASSETSEL | DLGC_WANTARROWS, and DLGC_WANTALLKEYS
/// for a multi-line control.
const DLGC_SINGLE: u64 = 0x89;
const DLGC_MULTI: u64 = 0x8D;

const COLOR_HIGHLIGHT: i32 = 13;
const COLOR_HIGHLIGHTTEXT: i32 = 14;
const COLOR_GRAYTEXT: i32 = 17;
const ETO_OPAQUE: u64 = 2;
const ETO_CLIPPED: u64 = 4;
const LMEM_MOVEABLE: u32 = 2;
const LMEM_ZEROINIT: u32 = 0x40;
const GMEM_MOVEABLE: u32 = 2;
const CF_UNICODETEXT: u32 = 13;
const CP_OEMCP: u32 = 1;
/// IDC_IBEAM (run r3 ctl-classinfo-edit cursor=ibeam).
const IBEAM: u64 = 32513;
/// The stock object that draws in the DC's own brush colour.
const DC_BRUSH: u64 = 18;
/// SetDCBrushColor's state.
const DC_BRUSH_COLOR: u64 = 5;
/// The tab stops kept (EM_SETTABSTOPS).
const MAX_TABS: usize = 64;

const EDIT: &[u16] = &[69, 100, 105, 116, 0];

/// Register Edit: style 0x88 (CS_DBLCLKS | CS_PARENTDC), 8 extra bytes, the
/// I-beam (run r3 ctl-classinfo-edit).
pub(crate) fn register(instance: u64) {
    let p = edit_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    crate::old::controls::class(EDIT, 0x88, p as usize as u64, instance, IBEAM, 8);
}

/// Tell the parent, with WM_COMMAND, what happened. A RichEdit's parent
/// hears of changes and scrolling only when its event mask asks (Windows
/// documentation of EM_SETEVENTMASK).
fn notify_parent(h: u64, code: u32) {
    if let Some(st) = load(h).filter(|s| s.has(e::RICH)) {
        let bit = match code {
            EN_CHANGE => richedit::ENM_CHANGE,
            EN_VSCROLL | EN_HSCROLL => richedit::ENM_SCROLL,
            _ => 0,
        };
        if st.rich.events & bit != bit {
            return;
        }
    }
    crate::old::controls::notify_parent(h, code);
}

// ------------------------------------------------------------ memory

/// Take back and free a block the window holds: its state block, the undo
/// buffer or the tab stops (0 is none).
fn heap_free(p: u64) {
    drop(HeapBlock::from_raw(p));
}

nt_types::abi_struct! {
    // Before: `controls::edit::WORDS` 40, `State::to_words`/`from_words`: the
    // anchor, caret, length and limit at words 0-3, the undo record 4-7,
    // modified 8, flags 9, first 10, x offset 11, password 12, the margins
    // 13-14, the rectangle 15-18, the font 19, line height 20, average width
    // 21, the text 22-23, the undo store 24-25 and its capacity 26, the tab
    // stops 27-28 and their count 29, the word-break procedure 30-31, the IME
    // status 32, the goal x 33, the word 34-35, the wheel 36, RichEdit's
    // colours and event mask 37-39.
    #[layout(size = 160, no_padding)]
    /// The edit control's state block, whose address is the window's extra
    /// slot 0 (a program can read it, or replace it with SetWindowLongPtr):
    /// 160 bytes, the 40 words of before, so its size stays (D688 rule 3).
    /// Packed to 4, as the words were: the tab stops' `u64` sits at 108.
    /// [`load`] copies it out into a `controls::edit::State` and [`save`]
    /// copies it back whole.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy)]
    pub(crate) struct Block {
        anchor: u32 = 0,
        caret: u32 = 4,
        len: u32 = 8,
        limit: u32 = 12,
        undo_pos: u32 = 16,
        undo_inserted: u32 = 20,
        undo_deleted: u32 = 24,
        undo_kind: u32 = 28,
        modified: u32 = 32,
        flags: u32 = 36,
        first: u32 = 40,
        x_offset: i32 = 44,
        password: u32 = 48,
        margin_left: i32 = 52,
        margin_right: i32 = 56,
        rect: [i32; 4] = 60,
        font: u32 = 76,
        line_height: i32 = 80,
        ave_width: i32 = 84,
        text: u64 = 88,
        undo_buf: u64 = 96,
        undo_cap: u32 = 104,
        tabs: u64 = 108,
        tab_count: u32 = 116,
        word_break: u64 = 120,
        ime_status: u32 = 128,
        goal_x: i32 = 132,
        word: [u32; 2] = 136,
        wheel: i32 = 144,
        /// `controls::edit::Rich`, zero without `RICH` (D1144).
        rich_back: u32 = 148,
        rich_text: u32 = 152,
        rich_events: u32 = 156,
    }
}

impl From<State> for Block {
    fn from(s: State) -> Block {
        Block {
            anchor: s.anchor,
            caret: s.caret,
            len: s.len,
            limit: s.limit,
            undo_pos: s.undo.pos,
            undo_inserted: s.undo.inserted,
            undo_deleted: s.undo.deleted,
            undo_kind: s.undo.kind,
            modified: s.modified,
            flags: s.flags,
            first: s.first,
            x_offset: s.x_offset,
            password: s.password,
            margin_left: s.margin_left,
            margin_right: s.margin_right,
            rect: s.rect,
            font: s.font,
            line_height: s.line_height,
            ave_width: s.ave_width,
            text: s.text,
            undo_buf: s.undo_buf,
            undo_cap: s.undo_cap,
            tabs: s.tabs,
            tab_count: s.tab_count,
            word_break: s.word_break,
            ime_status: s.ime_status,
            goal_x: s.goal_x,
            word: [s.word.0, s.word.1],
            wheel: s.wheel,
            rich_back: s.rich.back,
            rich_text: s.rich.text,
            rich_events: s.rich.events,
        }
    }
}

impl From<Block> for State {
    fn from(b: Block) -> State {
        State {
            anchor: b.anchor,
            caret: b.caret,
            len: b.len,
            limit: b.limit,
            undo: Undo { pos: b.undo_pos, inserted: b.undo_inserted, deleted: b.undo_deleted, kind: b.undo_kind },
            modified: b.modified,
            flags: b.flags,
            first: b.first,
            x_offset: b.x_offset,
            password: b.password,
            margin_left: b.margin_left,
            margin_right: b.margin_right,
            rect: b.rect,
            font: b.font,
            line_height: b.line_height,
            ave_width: b.ave_width,
            text: b.text,
            undo_buf: b.undo_buf,
            undo_cap: b.undo_cap,
            tabs: b.tabs,
            tab_count: b.tab_count,
            word_break: b.word_break,
            ime_status: b.ime_status,
            goal_x: b.goal_x,
            word: (b.word[0], b.word[1]),
            wheel: b.wheel,
            rich: e::Rich { back: b.rich_back, text: b.rich_text, events: b.rich_events },
        }
    }
}

fn block(h: u64) -> GuestPtr<Block> {
    GuestPtr::new(crate::old::GetWindowLongPtrW(h, 0))
}

fn load(h: u64) -> Option<State> {
    let b = block(h);
    if b.is_null() {
        return None;
    }
    Some(b.read().into())
}

fn save(h: u64, st: &State) {
    let b = block(h);
    if b.is_null() {
        return;
    }
    b.write((*st).into());
}

/// The text, locked for the length of a handler's work: the program's
/// LOCAL block (EM_GETHANDLE gives it out, EM_SETHANDLE takes one in),
/// NUL-terminated. Its units are a Rust slice only through
/// [`Store::units`] (`ptr::edit_text`, D688 rule 7's named view), which
/// lives while no message is sent; copies to and from program buffers go
/// through [`slice`](Self::slice).
pub(crate) struct Text {
    h: u64,
    p: GuestPtr<u16>,
    len: usize,
}

impl Text {
    fn open(st: &State) -> Option<Text> {
        let p = GuestPtr::new(k::LocalLock(st.text));
        (!p.is_null()).then_some(Text { h: st.text, p, len: st.len as usize })
    }

    /// The text's units, for copies through GuestPtr (no view).
    pub(crate) fn slice(&self) -> GuestSlice<u16> {
        GuestSlice::new(self.p, self.len)
    }

    /// [`Store::splice`] with the insertion read from guest memory unit by
    /// unit, no view of it: a program's string that is not this block.
    fn splice_from(&mut self, at: usize, remove: usize, insert: GuestSlice<u16>) {
        let tail = self.len - at - remove;
        let src = self.p.add(at + remove);
        let dst = self.p.add(at + insert.len());
        ptr::copy(dst.addr(), src.addr(), 2 * tail as u64);
        for i in 0..insert.len() {
            self.p.add(at + i).write(insert.get(i));
        }
        self.len = at + insert.len() + tail;
        self.p.add(self.len).write(0);
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        k::LocalUnlock(self.h);
    }
}

impl Store for Text {
    fn units(&self) -> &[u16] {
        ptr::edit_text(self)
    }

    fn reserve(&mut self, n: usize) -> bool {
        let need = 2 * (n as u64 + 1);
        if k::LocalSize(self.h) >= need {
            return true;
        }
        k::LocalUnlock(self.h);
        // The window's text handle (or the program's, EM_SETHANDLE).
        let grown = LocalBlock::borrowed(self.h, |b| b.reallocate(LMEM_MOVEABLE, need + need / 2));
        if let Some((h, _)) = grown {
            self.h = h;
        }
        self.p = GuestPtr::new(k::LocalLock(self.h));
        matches!(grown, Some((_, true))) && !self.p.is_null()
    }

    fn splice(&mut self, at: usize, remove: usize, insert: &[u16]) {
        let tail = self.len - at - remove;
        let src = self.p.add(at + remove);
        let dst = self.p.add(at + insert.len());
        ptr::copy(dst.addr(), src.addr(), 2 * tail as u64);
        // `insert` is never this block: the callers' strings are copies.
        GuestSlice::new(self.p.add(at), insert.len()).copy_from(insert);
        self.len = at + insert.len() + tail;
        self.p.add(self.len).write(0);
    }
}

/// The undo store: what the last change took out, in a heap block the
/// state keeps (`undo_buf`, room for `undo_cap` units) between messages.
struct UndoBuf {
    units: Option<HeapUnits>,
}

impl UndoBuf {
    fn of(st: &State) -> UndoBuf {
        UndoBuf { units: HeapUnits::from_raw(st.undo_buf, st.undo_cap as usize, st.undo.deleted as usize) }
    }

    /// Give the block back to the state, which keeps it until `destroy`.
    fn keep(self, st: &mut State) {
        let cap = self.units.as_ref().map_or(st.undo_cap as usize, HeapUnits::cap);
        st.undo_buf = self.units.map_or(0, HeapUnits::into_raw);
        st.undo_cap = cap as u32;
    }
}

impl Store for UndoBuf {
    fn units(&self) -> &[u16] {
        self.units.as_ref().map_or(&[], HeapUnits::as_slice)
    }

    fn reserve(&mut self, n: usize) -> bool {
        if let Some(u) = &self.units
            && n <= u.cap()
        {
            return true;
        }
        let cap = n.max(16) + n / 2;
        let Some(mut buf) = HeapUnits::zeroed(2 * cap as u64) else { return false };
        if let Some(old) = self.units.take() {
            buf.set_len(old.as_slice().len());
            buf.as_mut_slice().copy_from_slice(old.as_slice());
        }
        self.units = Some(buf);
        true
    }

    fn splice(&mut self, at: usize, remove: usize, insert: &[u16]) {
        let Some(u) = &mut self.units else { return };
        let len = u.as_slice().len();
        let tail = len - at - remove;
        let new_len = at + insert.len() + tail;
        u.set_len(len.max(new_len));
        let s = u.as_mut_slice();
        s.copy_within(at + remove..len, at + insert.len());
        s[at..at + insert.len()].copy_from_slice(insert);
        u.set_len(new_len);
    }
}

// ------------------------------------------------------------ measuring

/// The DC's font measures runs.
struct Gdi {
    hdc: u64,
}

impl Measure for Gdi {
    fn extents(&mut self, s: &[u16], dx: &mut [i32]) {
        let mut size = [0i32; 2];
        let (ok, _) = call_e(
            op::GDI_TEXT,
            &[
                t::EXTENT,
                self.hdc,
                s.as_ptr() as u64,
                s.len() as u64,
                u64::MAX,
                0,
                dx.as_mut_ptr() as u64,
                ptr::addr_of(&mut size),
            ],
        );
        if ok == 0 {
            dx.fill(0);
        }
    }
}

/// The control's DC with its font selected, released when dropped.
struct Dc {
    h: u64,
    hdc: u64,
    old: u64,
}

impl Dc {
    fn get(h: u64, font: u32) -> Option<Dc> {
        let hdc = crate::old::GetDC(nt_types::narrow(h));
        if hdc == 0 {
            return None;
        }
        let old = if font != 0 { select(hdc, u64::from(font)) } else { 0 };
        Some(Dc { h, hdc, old })
    }
}

impl Drop for Dc {
    fn drop(&mut self) {
        if self.old != 0 {
            select(self.hdc, self.old);
        }
        crate::old::ReleaseDC(nt_types::narrow(self.h), nt_types::narrow(self.hdc));
    }
}

/// The font's line height and average width in `hdc`.
fn font_metrics(hdc: u64) -> (i32, i32) {
    let mut tm = TextMetricW::default();
    let tp = GuestPtr::of(&mut tm);
    let (ok, _) = call_e(op::GDI_TEXT, &[t::METRICS, hdc, tp.addr(), 0]);
    if ok == 0 {
        return (16, 8);
    }
    let tm = tp.read();
    (tm.height.max(1), tm.ave_char_width.max(1))
}

// ------------------------------------------------------------ the control

/// One handler's view of the control.
struct Ctl {
    h: u64,
    st: State,
    style: u32,
}

impl Ctl {
    fn get(h: u64) -> Option<Ctl> {
        Some(Ctl { h, st: load(h)?, style: style_of(h) })
    }

    fn multi(&self) -> bool {
        self.style & ES_MULTILINE != 0
    }

    fn save(&self) {
        save(self.h, &self.st);
    }

    fn focused(&self) -> bool {
        self.st.has(e::FOCUSED)
    }

    /// Is the selection shown? (While focused, or always with ES_NOHIDESEL.)
    fn shows_sel(&self) -> bool {
        self.focused() || self.style & ES_NOHIDESEL != 0
    }

    fn password(&self) -> Option<u16> {
        (!self.multi() && self.st.password != 0).then_some(self.st.password as u16)
    }

    /// The formatting rectangle: EM_SETRECT's, or the client less the
    /// margins.
    fn format(&self) -> Rc {
        if self.st.has(e::CUSTOM_RECT) {
            let r = self.st.rect;
            return Rc { l: r[0], t: r[1], r: r[2], b: r[3] };
        }
        let c = rect_of(self.h);
        Rc { l: c.l + self.st.margin_left, t: c.t, r: (c.r - self.st.margin_right).max(c.l), b: c.b }
    }

    fn line_height(&self) -> i32 {
        self.st.line_height.max(1)
    }

    /// Wrapping width: multi-line without ES_AUTOHSCROLL or WS_HSCROLL.
    fn wrap(&self) -> Option<i32> {
        // A RichEdit with a horizontal scroll bar wraps all the same.
        let wraps = if self.st.has(e::RICH) {
            self.style & ES_AUTOHSCROLL == 0 && !self.st.has(e::NO_WRAP)
        } else {
            self.style & (ES_AUTOHSCROLL | WS_HSCROLL) == 0
        };
        (self.multi() && wraps).then(|| {
            let f = self.format();
            (f.r - f.l).max(1)
        })
    }

    /// Full lines in view.
    fn visible(&self) -> usize {
        let f = self.format();
        ((f.b - f.t) / self.line_height()).max(1) as usize
    }

    /// The tab stops in pixels (EM_SETTABSTOPS dialog units are a quarter
    /// of the font's average width; the default is every 32).
    fn tabs(&self, stops: &mut [i32; MAX_TABS]) -> (usize, i32) {
        let ave = self.st.ave_width.max(1);
        let n = (self.st.tab_count as usize).min(MAX_TABS);
        let kept = GuestSlice::new(GuestPtr::<i32>::new(self.st.tabs), n);
        for (s, v) in stops.iter_mut().zip(kept.iter()) {
            *s = v * ave / 4;
        }
        (n, 8 * ave)
    }

    fn ctlcolor_message(&self) -> u32 {
        // A read-only or disabled control asks with WM_CTLCOLORSTATIC (run
        // r3 ctl-edit-readonly-trace; Windows documentation).
        if self.style & (ES_READONLY | WS_DISABLED) != 0 { WM_CTLCOLORSTATIC } else { WM_CTLCOLOREDIT }
    }

    fn ctlcolor(&self, hdc: u64) -> u64 {
        // A RichEdit has its colours itself (EM_SETBKGNDCOLOR).
        if self.st.has(e::RICH) {
            set_text_color(hdc, self.st.rich.text);
            set_bk_color(hdc, self.st.rich.back);
            let _ = call_e(op::GDI_DC, &[d::STATE, hdc, DC_BRUSH_COLOR, 1, u64::from(self.st.rich.back)]);
            return call_e(op::GDI_STOCK, &[DC_BRUSH]).0;
        }
        let parent = crate::old::state::GetParent(nt_types::narrow(self.h));
        let m = self.ctlcolor_message();
        if parent != 0 { send(parent, m, hdc, self.h) } else { crate::old::draw::default_ctlcolor(m, hdc) }
    }
}

/// What a layout needs from the control, taken apart from it.
struct Params {
    stops: [i32; MAX_TABS],
    n: usize,
    every: i32,
    wrap: Option<i32>,
}

impl Params {
    fn of(c: &Ctl) -> Params {
        let mut stops = [0i32; MAX_TABS];
        let (n, every) = c.tabs(&mut stops);
        Params { stops, n, every, wrap: c.wrap() }
    }
}

/// Run `f` with the control's layout in `hdc`.
fn with_layout<R>(p: &Params, hdc: u64, f: impl FnOnce(&mut Layout<'_, Gdi>) -> R) -> R {
    let mut g = Gdi { hdc };
    let mut lay = Layout { m: &mut g, tabs: Tabs { stops: &p.stops[..p.n], every: p.every }, wrap: p.wrap };
    f(&mut lay)
}

/// The text as shown: a password control shows its character as often.
struct Shown {
    mask: Option<HeapUnits>,
}

impl Shown {
    fn of(c: &Ctl, len: usize) -> Shown {
        let mask = c.password().and_then(|ch| {
            let mut b = HeapUnits::zeroed(2 * len as u64 + 2)?;
            b.set_len(len);
            b.as_mut_slice().fill(ch);
            Some(b)
        });
        Shown { mask }
    }

    fn units<'a>(&'a self, text: &'a [u16]) -> &'a [u16] {
        match &self.mask {
            Some(b) => &b.as_slice()[..text.len()],
            None => text,
        }
    }
}

/// Where a line is drawn: its left edge, after alignment and scrolling.
fn line_x(c: &Ctl, lay: &mut Layout<'_, Gdi>, t: &[u16], line: Line) -> i32 {
    let f = c.format();
    let fw = f.r - f.l;
    let lw = lay.width(&t[line.start..line.end]);
    let align = match c.style & (ES_CENTER | ES_RIGHT) {
        _ if lw >= fw => 0,
        ES_CENTER => (fw - lw) / 2,
        ES_RIGHT | 3 => fw - lw,
        _ => 0,
    };
    let scroll = if c.multi() { c.st.x_offset } else { lay.x_of(&t[line.start..line.end], c.st.first as usize) };
    f.l + align - scroll
}

/// The line holding `pos` and its index (single-line: the text).
fn line_of(c: &Ctl, lay: &mut Layout<'_, Gdi>, t: &[u16], pos: usize) -> (usize, Line) {
    if c.multi() { lay.line_of(t, pos) } else { (0, Line { start: 0, end: t.len(), next: t.len() }) }
}

/// The client point of position `pos`.
fn point_of(c: &Ctl, lay: &mut Layout<'_, Gdi>, t: &[u16], pos: usize) -> (i32, i32) {
    let (n, line) = line_of(c, lay, t, pos);
    let x = line_x(c, lay, t, line) + lay.x_of(&t[line.start..line.end], pos - line.start);
    let first = if c.multi() { c.st.first as i32 } else { 0 };
    (x, c.format().t + (n as i32 - first) * c.line_height())
}

/// The position nearest client point (`x`, `y`) and its line.
fn hit(c: &Ctl, lay: &mut Layout<'_, Gdi>, t: &[u16], x: i32, y: i32) -> (usize, usize) {
    let (n, line) = if c.multi() {
        let count = lay.count(t);
        let row = (y - c.format().t).div_euclid(c.line_height());
        let n = (c.st.first as i64 + i64::from(row)).clamp(0, count as i64 - 1) as usize;
        (n, lay.nth(t, n).unwrap_or_default())
    } else {
        (0, Line { start: 0, end: t.len(), next: t.len() })
    };
    let x0 = line_x(c, lay, t, line);
    (line.start + lay.hit(&t[line.start..line.end], x - x0), n)
}

/// Scroll to keep the caret in view; true if the view moved.
fn keep_caret(c: &mut Ctl, lay: &mut Layout<'_, Gdi>, t: &[u16]) -> bool {
    let f = c.format();
    let width = f.r - f.l;
    let caret = (c.st.caret as usize).min(t.len());
    let before = (c.st.first, c.st.x_offset);
    if c.multi() {
        let (n, line) = lay.line_of(t, caret);
        if c.style & ES_AUTOVSCROLL != 0 || c.st.first as usize > n {
            c.st.first = e::scroll_lines(c.st.first as usize, n, c.visible()) as u32;
        }
        if c.wrap().is_none() {
            let cx = lay.x_of(&t[line.start..line.end], caret - line.start);
            c.st.x_offset = e::scroll_x(c.st.x_offset, cx, width);
        }
    } else if c.style & ES_AUTOHSCROLL != 0 || c.st.first != 0 {
        c.st.first = e::scroll_single(lay, t, c.st.first as usize, caret, width) as u32;
    }
    (c.st.first, c.st.x_offset) != before
}

/// The caret's client point (while focused), for [`place_caret`].
fn caret_point(c: &Ctl, lay: &mut Layout<'_, Gdi>, t: &[u16]) -> Option<(i32, i32)> {
    c.focused().then(|| point_of(c, lay, t, (c.st.caret as usize).min(t.len())))
}

/// Move the caret to `at`, [`caret_point`]'s. Called after the text's
/// view's last use (the text still locked): the composition window's
/// WM_IME_NOTIFY reaches the program (D688 rule 1).
fn place_caret(c: &Ctl, at: Option<(i32, i32)>) {
    let Some((x, y)) = at else { return };
    crate::old::cursor::SetCaretPos(x, y);
    // The input method's composition window follows the caret (D410, D418).
    crate::old::keyboard::ime_caret(c.h, x, y);
}

// ------------------------------------------------------------ drawing

fn fill(hdc: u64, r: Rc, brush: u64) {
    fill_brush(hdc, r, brush);
}

fn set_bk_color(hdc: u64, color: u32) -> u32 {
    call_e(op::GDI_TEXT, &[t::STATE, hdc, 1, 1, u64::from(color)]).0 as u32
}

fn bk_color(hdc: u64) -> u32 {
    call_e(op::GDI_TEXT, &[t::STATE, hdc, 1, 0, 0]).0 as u32
}

fn text_color(hdc: u64) -> u32 {
    call_e(op::GDI_TEXT, &[t::STATE, hdc, 0, 0, 0]).0 as u32
}

fn out(hdc: u64, x: i32, y: i32, clip: Rc, s: &[u16]) {
    let mut r = clip.abi();
    let _ = call_e(
        op::GDI_TEXT,
        &[
            t::OUT,
            hdc,
            x as i64 as u64,
            y as i64 as u64,
            ETO_OPAQUE | ETO_CLIPPED,
            ptr::addr_of(&mut r),
            s.as_ptr() as u64,
            s.len() as u64,
            0,
        ],
    );
}

fn intersect(a: Rc, b: Rc) -> Rc {
    Rc { l: a.l.max(b.l), t: a.t.max(b.t), r: a.r.min(b.r), b: a.b.min(b.b) }
}

/// Draw one line at `y`: runs between tabs and selection ends, each over
/// its own background, the rest of the row in `brush`.
#[allow(clippy::too_many_arguments)]
fn draw_line(c: &Ctl, lay: &mut Layout<'_, Gdi>, hdc: u64, t: &[u16], line: Line, y: i32, brush: u64, f: Rc) {
    let lh = c.line_height();
    let row = Rc { l: f.l, t: y, r: f.r, b: y + lh };
    let x0 = line_x(c, lay, t, line);
    let s = &t[line.start..line.end];
    let (ss, se) = c.st.sel();
    let show = c.shows_sel() && ss != se;
    // Left of the text: the brush.
    fill(hdc, intersect(row, Rc { r: x0, ..row }), brush);
    let normal_text = text_color(hdc);
    let normal_bk = bk_color(hdc);
    let from = if c.multi() { 0 } else { (c.st.first as usize).min(s.len()) };
    let mut i = from;
    while i < s.len() {
        // The run: up to a tab, a selection end or the line's end.
        let at = line.start + i;
        let selected = show && at >= ss && at < se;
        let mut j = i;
        if s[i] == e::TAB {
            j = i + 1;
        } else {
            while j < s.len() && s[j] != e::TAB && (show && (line.start + j >= ss && line.start + j < se)) == selected {
                j += 1;
            }
        }
        let xa = x0 + lay.x_of(s, i);
        let xb = x0 + lay.x_of(s, j);
        if xa < f.r && xb > f.l {
            if selected {
                set_text_color(hdc, crate::old::draw::GetSysColor(COLOR_HIGHLIGHTTEXT));
                set_bk_color(hdc, crate::old::draw::GetSysColor(COLOR_HIGHLIGHT));
            }
            let clip = intersect(row, Rc { l: xa, r: xb, ..row });
            let run: &[u16] = if s[i] == e::TAB { &[] } else { &s[i..j] };
            out(hdc, xa, y, clip, run);
            if selected {
                set_text_color(hdc, normal_text);
                set_bk_color(hdc, normal_bk);
            }
        }
        if xa >= f.r {
            break;
        }
        i = j;
    }
    // Right of the text: the brush.
    let end_x = x0 + lay.width(s);
    fill(hdc, intersect(row, Rc { l: end_x, ..row }), brush);
}

/// Draw the text in view in `brush` (one WM_CTLCOLOR* asked before).
fn draw_text(c: &Ctl, hdc: u64, brush: u64) {
    let Some(text) = Text::open(&c.st) else { return };
    let units = text.units();
    let shown = Shown::of(c, units.len());
    let t = shown.units(units);
    let f = c.format();
    let lh = c.line_height();
    let disabled = c.style & WS_DISABLED != 0;
    let old_mode = set_bk_mode(hdc, 2);
    if disabled {
        set_text_color(hdc, crate::old::draw::GetSysColor(COLOR_GRAYTEXT));
    }
    with_layout(&Params::of(c), hdc, |lay| {
        let mut y = f.t;
        if c.multi() {
            let first = c.st.first as usize;
            let (mut start, mut n) = (0, 0);
            while y < f.b {
                let line = lay.line(t, start);
                if n >= first {
                    draw_line(c, lay, hdc, t, line, y, brush, f);
                    y += lh;
                }
                if line.end >= t.len() {
                    break;
                }
                start = line.next;
                n += 1;
            }
        } else {
            draw_line(c, lay, hdc, t, Line { start: 0, end: t.len(), next: t.len() }, y, brush, f);
            y += lh;
        }
        // Below the last line.
        fill(hdc, Rc { t: y, ..f }, brush);
    });
    set_bk_mode(hdc, old_mode);
}

/// Draw the control now through its DC, asking the parent once (run r3
/// ctl-edit-replacesel-trace: one WM_CTLCOLOREDIT between EN_UPDATE and
/// EN_CHANGE).
fn redraw(c: &Ctl) {
    if crate::old::state::IsWindowVisible(nt_types::narrow(c.h)) == 0 {
        return;
    }
    let Some(dc) = Dc::get(c.h, c.st.font) else { return };
    // The caret hidden meanwhile, as Windows' edit hides it: a control
    // without it leaves ERROR_ACCESS_DENIED (run r3
    // dlg-isdialogmessage-char 1 5, D395).
    crate::old::cursor::HideCaret(nt_types::narrow(c.h));
    let brush = c.ctlcolor(dc.hdc);
    draw_text(c, dc.hdc, brush);
    drop(dc);
    crate::old::cursor::ShowCaret(nt_types::narrow(c.h));
}

/// WM_PAINT: the parent is asked twice, for the background and for the
/// text (run r3 ctl-create-edit-trace, ctl-edit-settext-trace).
fn paint(h: u64) {
    let mut ps = [0u8; 72];
    let hdc = crate::old::BeginPaint(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut ps)));
    if hdc == 0 {
        return;
    }
    if let Some(c) = Ctl::get(h) {
        let old = if c.st.font != 0 { select(hdc, u64::from(c.st.font)) } else { 0 };
        let brush = c.ctlcolor(hdc);
        fill(hdc, rect_of(h), brush);
        // The parent's handler may have changed the control.
        if let Some(c) = Ctl::get(h) {
            let brush = c.ctlcolor(hdc);
            draw_text(&c, hdc, brush);
        }
        if old != 0 {
            select(hdc, old);
        }
    }
    crate::old::EndPaint(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut ps)));
}

// ------------------------------------------------------------ changes

/// After the selection or caret moved: scroll to it, redraw what changed,
/// place the caret.
fn moved(h: u64, sel_before: (usize, usize)) {
    let Some(mut c) = Ctl::get(h) else { return };
    let Some(dc) = Dc::get(h, c.st.font) else { return };
    let Some(text) = Text::open(&c.st) else { return };
    let units = text.units();
    let shown = Shown::of(&c, units.len());
    let t = shown.units(units);
    let (scrolled, at) = with_layout(&Params::of(&c), dc.hdc, |lay| {
        let s = keep_caret(&mut c, lay, t);
        (s, caret_point(&c, lay, t))
    });
    place_caret(&c, at);
    drop(text);
    drop(dc);
    c.save();
    if scrolled || (c.shows_sel() && sel_before != c.st.sel()) {
        redraw(&c);
    }
    sync_bars(h);
}

/// A multi-line control's own scroll bars follow its view (D395): the
/// vertical one over its lines, a page of the lines it shows, at its
/// first; the horizontal one over its widest line. They stay shown and are
/// disabled when there is nothing to scroll (SIF_DISABLENOSCROLL, as r3's
/// multi-line traces show no frame change).
fn sync_bars(h: u64) {
    let Some(c) = Ctl::get(h) else { return };
    let rich = c.st.has(e::RICH);
    let (vertical, horizontal) = if rich {
        (c.st.has(e::VERTICAL), c.st.has(e::HORIZONTAL))
    } else {
        (c.style & WS_VSCROLL != 0, c.style & WS_HSCROLL != 0)
    };
    if !c.multi() || !(vertical || horizontal) {
        return;
    }
    let Some((count, widest)) = lines(&c, |lay, t| {
        let (mut start, mut n, mut w) = (0, 0usize, 0i32);
        loop {
            let l = lay.line(t, start);
            n += 1;
            if horizontal {
                w = w.max(lay.width(&t[l.start..l.end]));
            }
            if l.end >= t.len() {
                break;
            }
            start = l.next;
        }
        (n, w)
    }) else {
        return;
    };
    // A RichEdit's bars go away when there is nothing to scroll, unless
    // ES_DISABLENOSCROLL (ES_NUMBER's bit) keeps them.
    let keep = !rich || c.style & ES_NUMBER != 0;
    if vertical {
        crate::old::scroll::set_bar(
            h,
            crate::old::scroll::VERT,
            count as i32 - 1,
            c.visible() as u32,
            c.st.first as i32,
            keep,
        );
    }
    if horizontal {
        let f = c.format();
        crate::old::scroll::set_bar(
            h,
            crate::old::scroll::HORZ,
            widest,
            (f.r - f.l).max(0) as u32,
            c.st.x_offset,
            keep,
        );
    }
}

/// Would the text with the selection replaced by `ins` break the control's
/// room: wider than its view (single-line without ES_AUTOHSCROLL) or more
/// lines than it shows (multi-line without ES_AUTOVSCROLL)? (Windows
/// documentation of EN_MAXTEXT.)
fn exceeds_view(c: &Ctl, ins: &[u16]) -> bool {
    let single_fixed = !c.multi() && c.style & ES_AUTOHSCROLL == 0;
    let multi_fixed = c.multi() && c.style & ES_AUTOVSCROLL == 0;
    if (!single_fixed && !multi_fixed) || c.st.has(e::RICH) {
        return false;
    }
    let Some(dc) = Dc::get(c.h, c.st.font) else { return false };
    let Some(text) = Text::open(&c.st) else { return false };
    let t = text.units();
    let (s, en) = c.st.sel();
    let (s, en) = (s.min(t.len()), en.min(t.len()));
    let n = s + ins.len() + (t.len() - en);
    let Some(mut b) = HeapUnits::zeroed(2 * n as u64 + 2) else { return false };
    b.set_len(n);
    let joined = b.as_mut_slice();
    joined[..s].copy_from_slice(&t[..s]);
    joined[s..s + ins.len()].copy_from_slice(ins);
    joined[s + ins.len()..].copy_from_slice(&t[en..]);
    let shown = Shown::of(c, n);
    let view = shown.units(b.as_slice());
    let f = c.format();
    with_layout(&Params::of(c), dc.hdc, |lay| {
        if single_fixed { lay.width(view) > f.r - f.l } else { lay.count(view) > c.visible() }
    })
}

/// Replace the selection with `ins` and tell the parent in r3's order:
/// EN_UPDATE, the drawing, EN_CHANGE (run r3 ctl-edit-char-trace,
/// ctl-edit-replacesel-trace); EN_MAXTEXT alone when there is no room (run
/// r3 ctl-edit-char-over-limit-trace).
fn change(h: u64, ins: &[u16], kind: Kind) -> Outcome {
    let Some(mut c) = Ctl::get(h) else { return Outcome::Unchanged };
    if !ins.is_empty() && exceeds_view(&c, ins) {
        notify_parent(h, EN_MAXTEXT);
        return Outcome::Limit;
    }
    let outcome = {
        let Some(mut text) = Text::open(&c.st) else { return Outcome::NoMemory };
        let mut undo = UndoBuf::of(&c.st);
        let o = e::replace_sel(&mut c.st, &mut text, &mut undo, ins, kind);
        c.st.text = text.h;
        undo.keep(&mut c.st);
        c.st.goal_x = -1;
        o
    };
    c.save();
    match outcome {
        Outcome::Changed { truncated } => {
            changed(h, true);
            if truncated {
                notify_parent(h, EN_MAXTEXT);
            }
        }
        Outcome::Limit => notify_parent(h, EN_MAXTEXT),
        Outcome::NoMemory => notify_parent(h, EN_ERRSPACE),
        Outcome::Unchanged => {}
    }
    outcome
}

/// After the text changed: scroll to the caret, then EN_UPDATE, the
/// drawing now (`draw`) and EN_CHANGE, or EN_UPDATE, EN_CHANGE and an
/// invalidation (run r3 ctl-edit-undo-trace).
fn changed(h: u64, draw: bool) {
    if let Some(mut c) = Ctl::get(h)
        && let Some(dc) = Dc::get(h, c.st.font)
        && let Some(text) = Text::open(&c.st)
    {
        let units = text.units();
        let shown = Shown::of(&c, units.len());
        let t = shown.units(units);
        let at = with_layout(&Params::of(&c), dc.hdc, |lay| {
            keep_caret(&mut c, lay, t);
            caret_point(&c, lay, t)
        });
        place_caret(&c, at);
        drop(text);
        drop(dc);
        c.save();
    }
    sync_bars(h);
    notify_parent(h, EN_UPDATE);
    if draw {
        if let Some(c) = Ctl::get(h) {
            redraw(&c);
        }
        notify_parent(h, EN_CHANGE);
    } else {
        notify_parent(h, EN_CHANGE);
        invalidate(h, false);
    }
}

/// The deletion Backspace or Delete makes: the selection, or the character
/// before or after the caret.
fn delete(h: u64, forward: bool) {
    let Some(mut c) = Ctl::get(h) else { return };
    let (s, en) = c.st.sel();
    let kind = if s != en {
        Kind::Other
    } else {
        let Some(text) = Text::open(&c.st) else { return };
        let t = text.units();
        let caret = (c.st.caret as usize).min(t.len());
        if forward {
            c.st.anchor = caret as u32;
            c.st.caret = e::next(t, caret) as u32;
        } else {
            c.st.caret = caret as u32;
            c.st.anchor = e::prev(t, caret) as u32;
        }
        if c.st.anchor == c.st.caret {
            return;
        }
        if forward { Kind::Delete } else { Kind::Backspace }
    };
    c.save();
    change(h, &[], kind);
}

/// A typed character, as styles change it: ES_NUMBER refuses all but
/// digits with a beep (run r3 ctl-edit-number-char-letter 1 50: the beep's
/// value and error), ES_UPPERCASE and ES_LOWERCASE convert, ES_OEMCONVERT
/// goes through the OEM code page and back.
fn typed(h: u64, ch: u16) -> u64 {
    let mut style = style_of(h);
    if load(h).is_some_and(|s| s.has(e::RICH)) {
        // Other styles' bits in a RichEdit.
        style &= !(ES_NUMBER | ES_UPPERCASE | ES_LOWERCASE | ES_OEMCONVERT);
    }
    if style & ES_NUMBER != 0 && !e::is_number_char(ch) {
        return u64::from(crate::old::cursor::MessageBeep(0xFFFF_FFFF));
    }
    let mut c = [ch, 0u16];
    if style & ES_UPPERCASE != 0 {
        crate::old::text::CharUpperBuffW(nt_types::narrow(ptr::addr_of(&mut c)), 1);
    } else if style & ES_LOWERCASE != 0 {
        crate::old::text::CharLowerBuffW(nt_types::narrow(ptr::addr_of(&mut c)), 1);
    }
    if style & ES_OEMCONVERT != 0 {
        let mut b = [0u8; 4];
        if k::WideCharToMultiByte(CP_OEMCP, 0, ptr::addr_of(&mut c), 1, ptr::addr_of(&mut b), 4, 0, 0) == 1 {
            k::MultiByteToWideChar(CP_OEMCP, 0, ptr::addr_of(&mut b), 1, ptr::addr_of(&mut c), 1);
        }
    }
    change(h, &c[..1], Kind::Typing);
    0
}

fn on_char(h: u64, wp: u64) -> u64 {
    let ch = wp as u16;
    let Some(c) = Ctl::get(h) else { return 0 };
    let readonly = c.style & ES_READONLY != 0;
    match ch {
        // Ctrl+A, Ctrl+C, Ctrl+V, Ctrl+X, Ctrl+Z. Ctrl+A selects nothing in
        // a single-line control (Task 27 run r3 cc-edit-ctrl-a: 15,15).
        1 => {
            if c.multi() {
                send(h, EM_SETSEL, 0, u64::MAX);
            }
            0
        }
        3 => {
            send(h, WM_COPY, 0, 0);
            0
        }
        0x16 => {
            send(h, WM_PASTE, 0, 0);
            0
        }
        0x18 => {
            send(h, WM_CUT, 0, 0);
            0
        }
        0x1A => {
            send(h, WM_UNDO, 0, 0);
            0
        }
        _ if readonly => 0,
        8 => {
            delete(h, false);
            0
        }
        13 if c.multi() => {
            change(h, &[e::CR, e::LF], Kind::Typing);
            0
        }
        9 if c.multi() => {
            change(h, &[e::TAB], Kind::Typing);
            0
        }
        0..0x20 => 0,
        _ => typed(h, ch),
    }
}

/// The caret moved by a key: `to` the new position; with Shift the
/// anchor stays and the selection extends (M9 Task 27, D412).
fn move_to(h: u64, to: usize, vertical_x: Option<i32>) {
    let Some(mut c) = Ctl::get(h) else { return };
    let before = c.st.sel();
    c.st.caret = to as u32;
    if !shift_down() {
        c.st.anchor = to as u32;
    }
    c.st.goal_x = vertical_x.unwrap_or(-1);
    c.save();
    moved(h, before);
}

/// Up and Down (and the page keys): `lines` lines, keeping to the goal x.
fn move_lines(h: u64, lines: i64) {
    let Some(c) = Ctl::get(h) else { return };
    if !c.multi() {
        return;
    }
    let Some(dc) = Dc::get(h, c.st.font) else { return };
    let Some(text) = Text::open(&c.st) else { return };
    let t = text.units();
    let (to, gx) = with_layout(&Params::of(&c), dc.hdc, |lay| {
        let caret = (c.st.caret as usize).min(t.len());
        let (n, line) = lay.line_of(t, caret);
        let x = if c.st.goal_x >= 0 { c.st.goal_x } else { lay.x_of(&t[line.start..line.end], caret - line.start) };
        let count = lay.count(t) as i64;
        let target = (n as i64 + lines).clamp(0, count - 1) as usize;
        let l = lay.nth(t, target).unwrap_or_default();
        (l.start + lay.hit(&t[l.start..l.end], x), x)
    });
    drop(text);
    drop(dc);
    move_to(h, to, Some(gx));
}

fn shift_down() -> bool {
    crate::old::keyboard::GetKeyState(0x10) < 0
}

fn ctrl_down() -> bool {
    crate::old::keyboard::GetKeyState(0x11) < 0
}

fn on_keydown(h: u64, wp: u64, lp: u64) -> u64 {
    // Ctrl+Left and Ctrl+Right ask the program's procedure, if any, before
    // the text is opened here (D713).
    if (wp == 0x25 || wp == 0x27)
        && ctrl_down()
        && let Some(to) = word_move(h, wp == 0x27)
    {
        move_to(h, to, None);
        return 0;
    }
    let Some(c) = Ctl::get(h) else { return 0 };
    let Some(text) = Text::open(&c.st) else { return 0 };
    let t = text.units();
    let caret = (c.st.caret as usize).min(t.len());
    let len = t.len();
    let ctrl = ctrl_down();
    // M9 Task 27 (D412, D415): a move goes from the caret, also after a
    // selection (r3 cc-edit-shift-right-2-then-left 7,7); Ctrl moves by
    // word and Home and End to the text's ends; Shift keeps the anchor.
    let target = match wp {
        0x25 => Some(if ctrl { e::word_left(t, caret) } else { e::prev(t, caret) }),
        0x27 => Some(if ctrl { e::word_right(t, caret) } else { e::next(t, caret) }),
        0x24 | 0x23 => {
            let home = wp == 0x24;
            if ctrl {
                Some(if home { 0 } else { len })
            } else if c.multi() {
                let Some(dc) = Dc::get(h, c.st.font) else { return 0 };
                let l = with_layout(&Params::of(&c), dc.hdc, |lay| lay.line_of(t, caret).1);
                Some(if home { l.start } else { l.end })
            } else {
                Some(if home { 0 } else { len })
            }
        }
        _ => None,
    };
    drop(text);
    if let Some(to) = target {
        move_to(h, to, None);
        return 0;
    }
    match wp {
        0x26 => move_lines(h, -1),
        0x28 => move_lines(h, 1),
        // A page key moves with the view: nothing when every line shows
        // (r3 cc-medit-shift-pgdn 0,0).
        0x21 | 0x22 => {
            if lines(&c, |lay, t| lay.count(t)).unwrap_or(0) > c.visible() {
                let page = c.visible() as i64;
                move_lines(h, if wp == 0x21 { -page } else { page });
            }
        }
        // Shift+Delete cuts, Ctrl+Delete deletes to the line's end (r3
        // cc-edit-shift-delete-cut, cc-edit-ctrl-delete).
        0x2E if shift_down() => {
            send(h, WM_CUT, 0, 0);
        }
        0x2E => {
            if c.style & ES_READONLY == 0 {
                if ctrl {
                    delete_to_line_end(h);
                } else {
                    delete(h, true);
                }
            }
        }
        // Ctrl+Insert copies, Shift+Insert pastes (r3
        // cc-edit-ctrl-insert-copy-ctrl-v, cc-edit-shift-insert-paste).
        0x2D if ctrl => {
            send(h, WM_COPY, 0, 0);
        }
        0x2D if shift_down() => {
            send(h, WM_PASTE, 0, 0);
        }
        _ => {
            return crate::old::DefWindowProcW(
                nt_types::narrow(h),
                WM_KEYDOWN,
                nt_types::narrow(wp),
                nt_types::narrow(lp),
            );
        }
    }
    0
}

/// Ctrl+Delete: from the caret to the end of its line (a selection is
/// deleted as Delete deletes it).
fn delete_to_line_end(h: u64) {
    let Some(mut c) = Ctl::get(h) else { return };
    let (s, en) = c.st.sel();
    if s != en {
        delete(h, true);
        return;
    }
    let Some(text) = Text::open(&c.st) else { return };
    let t = text.units();
    let caret = (c.st.caret as usize).min(t.len());
    let end = if c.multi() {
        let Some(dc) = Dc::get(h, c.st.font) else { return };
        with_layout(&Params::of(&c), dc.hdc, |lay| lay.line_of(t, caret).1.end)
    } else {
        t.len()
    };
    drop(text);
    if end > caret {
        c.st.anchor = caret as u32;
        c.st.caret = end as u32;
        c.save();
        change(h, &[], Kind::Other);
    }
}

// ------------------------------------------------------------ the mouse

fn mouse_xy(lp: u64) -> (i32, i32) {
    (i32::from(lp as u16 as i16), i32::from((lp >> 16) as u16 as i16))
}

fn hit_at(h: u64, lp: u64) -> Option<usize> {
    let c = Ctl::get(h)?;
    let dc = Dc::get(h, c.st.font)?;
    let text = Text::open(&c.st)?;
    let units = text.units();
    let shown = Shown::of(&c, units.len());
    let t = shown.units(units);
    let (x, y) = mouse_xy(lp);
    Some(with_layout(&Params::of(&c), dc.hdc, |lay| hit(&c, lay, t, x, y).0))
}

/// The selection from `anchor` to `caret`, as the mouse makes it (no
/// EM_SETSEL: run r5 `t-ed-dbl-word` traces none).
fn select_pair(h: u64, anchor: usize, caret: usize) {
    let Some(mut c) = Ctl::get(h) else { return };
    let before = c.st.sel();
    c.st.anchor = anchor as u32;
    c.st.caret = caret as u32;
    c.st.goal_x = -1;
    c.save();
    moved(h, before);
}

/// The program's EM_SETWORDBREAKPROC procedure over the text, which stays
/// locked while it runs. The procedure gets the whole text (`lpch` its
/// first unit, `cch` its length) and a position in it, multi-line too
/// (run ctl-defects r1 `lpch:text+0`); no view of the text is alive
/// meanwhile (it may change the text, D688 rule 1).
struct WordBreak {
    proc: u64,
    text: Text,
}

const WB_LEFT: u64 = 0;
const WB_RIGHT: u64 = 1;
const WB_ISDELIMITER: u64 = 2;

impl WordBreak {
    /// The procedure of window `h`; `None` without one, or with an empty
    /// text, which calls none (D712, run ctl-defects r1 `empty.*.calls=0`).
    fn of(h: u64) -> Option<WordBreak> {
        let c = Ctl::get(h)?;
        if c.st.word_break == 0 || c.st.len == 0 {
            return None;
        }
        Some(WordBreak { proc: c.st.word_break, text: Text::open(&c.st)? })
    }

    fn len(&self) -> usize {
        self.text.slice().len()
    }

    /// The procedure's answer for `code` at `ich`, as the int it returns.
    fn call(&self, code: u64, ich: usize) -> u32 {
        let t = self.text.slice();
        crate::old::proc::call4(
            crate::old::proc::Guard::None,
            self.proc,
            t.ptr().addr(),
            ich as u64,
            t.len() as u64,
            code,
        ) as u32
    }

    /// WB_LEFT or WB_RIGHT at `ich`: a position, at most the text's end.
    fn at(&self, code: u64, ich: usize) -> usize {
        (self.call(code, ich) as usize).min(self.len())
    }

    /// The word at `ich`, as Windows asks for it (D713): WB_LEFT at `ich`,
    /// then WB_RIGHT one past the start that answered (run ctl-defects r1:
    /// WB_LEFT 8 then WB_RIGHT 7 in "alpha beta gamma", WB_LEFT 14 then
    /// WB_RIGHT 7 in "alpha beta\r\ngamma delta", the procedure answering 6
    /// both times). The start and the end.
    fn word(&self, ich: usize) -> (usize, usize) {
        let start = self.at(WB_LEFT, ich);
        // One past the start, kept within the text (minwine's choice: a
        // start at the end was not observed).
        let end = self.at(WB_RIGHT, (start + 1).min(self.len()));
        (start, end)
    }

    /// Ctrl+Left from `caret`: the word's start (run ctl-defects r1: 6,6,
    /// with WB_RIGHT asked too).
    fn left(&self, caret: usize) -> usize {
        self.word(caret).0
    }

    /// Ctrl+Right from `caret`: WB_ISDELIMITER at the caret, then, as it
    /// answered FALSE, the word's end (run ctl-defects r1: 11,11 and
    /// 18,18). A caret on a delimiter, or a word that ends at or before
    /// the caret, moves to WB_RIGHT at the caret: minwine's choice, which
    /// the run does not show.
    fn right(&self, caret: usize) -> usize {
        if self.call(WB_ISDELIMITER, caret) != 0 {
            return self.at(WB_RIGHT, caret);
        }
        let end = self.word(caret).1;
        if end > caret { end } else { self.at(WB_RIGHT, caret) }
    }
}

/// The word a double click at `p` selects: an EM_SETWORDBREAKPROC
/// procedure's (D713), else the default rule's.
fn word_of(h: u64, p: usize) -> Option<(usize, usize)> {
    if let Some(w) = WordBreak::of(h) {
        return Some(w.word(p));
    }
    let c = Ctl::get(h)?;
    let text = Text::open(&c.st)?;
    Some(e::word_at(text.units(), p))
}

/// Ctrl+Left (`right` false) or Ctrl+Right from the caret through an
/// EM_SETWORDBREAKPROC procedure (D713): the new caret; `None` without
/// one (the default rule then) or with an empty text.
fn word_move(h: u64, right: bool) -> Option<usize> {
    let caret = load(h)?.caret as usize;
    let w = WordBreak::of(h)?;
    let caret = caret.min(w.len());
    Some(if right { w.right(caret) } else { w.left(caret) })
}

/// A combo box's edit (its creator marks it, D449).
pub(crate) fn mark_in_combo(h: u64) {
    if let Some(mut c) = Ctl::get(h) {
        c.st.set(e::IN_COMBO, true);
        c.save();
    }
}

fn in_combo(h: u64) -> bool {
    load(h).is_some_and(|s| s.has(e::IN_COMBO))
}

/// SPI_GETWHEELSCROLLLINES (r1 `spi-wheelscrolllines 1 3 0`).
pub(crate) fn wheel_scroll_lines() -> u32 {
    let mut v = 3u32;
    crate::old::geometry::SystemParametersInfoW(0x68, 0, nt_types::narrow(ptr::addr_of(&mut v)), 0);
    v
}

fn select_to(h: u64, pos: usize, keep_anchor: bool) {
    let Some(mut c) = Ctl::get(h) else { return };
    let before = c.st.sel();
    if !keep_anchor {
        c.st.anchor = pos as u32;
    }
    c.st.caret = pos as u32;
    c.st.goal_x = -1;
    c.save();
    moved(h, before);
}

// ------------------------------------------------------------ the clipboard

fn copy(h: u64) {
    let Some(c) = Ctl::get(h) else { return };
    let (s, en) = c.st.sel();
    if s == en || c.password().is_some() {
        return;
    }
    let Some(text) = Text::open(&c.st) else { return };
    let t = text.units();
    let part = &t[s.min(t.len())..en.min(t.len())];
    let Some(g) = GlobalBlock::with_flags(GMEM_MOVEABLE, 2 * part.len() as u64 + 2) else { return };
    let p = GuestPtr::<u16>::new(k::GlobalLock(g.addr()));
    if p.is_null() {
        return;
    }
    GuestSlice::new(p, part.len()).copy_from(part);
    p.add(part.len()).write(0);
    k::GlobalUnlock(g.addr());
    drop(text);
    if crate::old::clipboard::OpenClipboard(nt_types::narrow(h)) == 0 {
        return;
    }
    crate::old::clipboard::EmptyClipboard();
    if crate::old::clipboard::SetClipboardData(CF_UNICODETEXT, nt_types::narrow(g.addr())) != 0 {
        // The clipboard's now.
        let _ = g.into_raw();
    } else {
        drop(g);
    }
    crate::old::clipboard::CloseClipboard();
}

/// WM_PASTE: the clipboard's Unicode text; a single-line control takes its
/// first line.
fn paste(h: u64) {
    let Some(c) = Ctl::get(h) else { return };
    if c.style & ES_READONLY != 0 || crate::old::clipboard::OpenClipboard(nt_types::narrow(h)) == 0 {
        return;
    }
    let g = crate::old::clipboard::GetClipboardData(CF_UNICODETEXT);
    let p = GuestPtr::<u16>::new(if g != 0 { k::GlobalLock(g) } else { 0 });
    // A copy in, the clipboard's block unlocked before the change.
    let copy = (!p.is_null()).then(|| {
        let mut data = ptr::wide_str(p);
        if !c.multi() {
            let n = data.iter().position(|u| matches!(u, e::CR | e::LF)).unwrap_or(data.len());
            data = GuestSlice::new(p, n);
        }
        let mut b = HeapUnits::zeroed(2 * data.len() as u64 + 2)?;
        b.set_len(data.len());
        data.read_into(b.as_mut_slice());
        Some(b)
    });
    if !p.is_null() {
        k::GlobalUnlock(g);
    }
    crate::old::clipboard::CloseClipboard();
    if let Some(Some(b)) = copy {
        change(h, b.as_slice(), Kind::Other);
    }
}

// ------------------------------------------------------------ messages

/// WM_NCCREATE: the state and the text (CREATESTRUCT's name); a password
/// control shows `*` (run r3 ctl-edit-password-char 42).
fn create(h: u64, cs: u64) -> bool {
    let Some(b) = HeapBlock::new_zeroed(size_of::<Block>() as u64) else { return false };
    let mut st = State::new();
    let style = style_of(h);
    let name = if cs != 0 { field!(GuestPtr::<CreateStructW>::new(cs), CreateStructW.name).read() } else { 0 };
    let n =
        if name != 0 && ptr::read_u16(nt_types::wide(name)) != 0xFFFF { ptr::wcslen(nt_types::wide(name)) } else { 0 };
    let Some(text) = LocalBlock::with_flags(LMEM_MOVEABLE | LMEM_ZEROINIT, 2 * n as u64 + 2) else { return false };
    let p = k::LocalLock(text.addr());
    if p == 0 {
        return false;
    }
    if n > 0 {
        ptr::copy(p, nt_types::wide(name), 2 * n as u64);
    }
    GuestPtr::<u16>::new(p).add(n).write(0);
    k::LocalUnlock(text.addr());
    // The window's until `destroy` (or EM_SETHANDLE), with its state.
    crate::old::SetWindowLongPtrW(h, 0, b.into_raw());
    st.text = text.into_raw();
    st.len = n as u32;
    st.goal_x = -1;
    if style & ES_MULTILINE == 0 && style & ES_PASSWORD != 0 {
        st.password = u32::from(b'*');
    }
    save(h, &st);
    metrics(h);
    true
}

/// The font's line height and width, and EC_USEFONTINFO's margins.
fn metrics(h: u64) {
    let Some(mut c) = Ctl::get(h) else { return };
    let Some(dc) = Dc::get(h, c.st.font) else { return };
    let (lh, ave) = font_metrics(dc.hdc);
    drop(dc);
    c.st.line_height = lh;
    c.st.ave_width = ave;
    c.save();
}

fn destroy(h: u64) {
    if let Some(st) = load(h) {
        drop(LocalBlock::from_raw(st.text));
        heap_free(st.undo_buf);
        heap_free(st.tabs);
        heap_free(block(h).addr());
        crate::old::SetWindowLongPtrW(h, 0, 0);
    }
}

/// WM_SETTEXT: a single-line control tells EN_UPDATE and EN_CHANGE then
/// repaints (run r3 ctl-edit-settext-trace); a multi-line one repaints with
/// its background and tells nothing (ctl-edit-multi-settext-trace; Windows
/// documentation of EN_CHANGE).
fn set_text(h: u64, s: u64) -> u64 {
    set_text_as(h, s, false)
}

/// A combo box's edit set by its combo box: no EN_UPDATE or EN_CHANGE
/// reaches the combo box (run r3 ctl-cb-drop-settext-trace), the text
/// repaints (D396).
pub(crate) fn set_text_quiet(h: u64, s: u64) -> u64 {
    set_text_as(h, s, true)
}

fn set_text_as(h: u64, s: u64, quiet: bool) -> u64 {
    let Some(mut c) = Ctl::get(h) else { return 0 };
    let n = if s != 0 { ptr::wcslen(s) } else { 0 };
    let new = GuestSlice::new(GuestPtr::<u16>::new(s), n);
    let ok = {
        let Some(mut text) = Text::open(&c.st) else { return 0 };
        let mut undo = UndoBuf::of(&c.st);
        let own = GuestSlice::new(text.p, text.len + 1);
        let ok = if n > 0 && overlaps(new.ptr(), n, own) {
            // The program's string is the control's own text (EM_GETHANDLE),
            // which the change rewrites and may move: a copy in first, in a
            // scratch block (no memory: as when the text cannot grow).
            match HeapUnits::zeroed(2 * n as u64 + 2) {
                Some(mut b) => {
                    b.set_len(n);
                    new.read_into(b.as_mut_slice());
                    e::set_text(&mut c.st, &mut text, &mut undo, b.as_slice())
                }
                None => false,
            }
        } else {
            // Unit by unit from the program's string, as before, with no
            // view of it and no copy.
            e::set_text_by(&mut c.st, &mut text, &mut undo, n, |t, len| t.splice_from(0, len, new))
        };
        c.st.text = text.h;
        undo.keep(&mut c.st);
        ok
    };
    c.save();
    if !ok {
        notify_parent(h, EN_ERRSPACE);
        return 0;
    }
    if c.multi() && !c.st.has(e::RICH) {
        moved(h, (0, 0));
        invalidate(h, true);
    } else if quiet {
        moved(h, (0, 0));
        invalidate(h, false);
    } else {
        changed(h, false);
    }
    1
}

/// WM_GETTEXT: at most `count - 1` characters and a NUL; with EM_FMTLINES
/// on, a wrapped line ends in a soft break (CR CR LF).
fn get_text(h: u64, count: u64, buf: u64) -> u64 {
    if count == 0 || buf == 0 {
        return 0;
    }
    let Some(c) = Ctl::get(h) else { return 0 };
    let Some(text) = Text::open(&c.st) else { return 0 };
    let out = GuestPtr::<u16>::new(buf);
    let max = (count - 1) as usize;
    let mut n = 0usize;
    let mut put = |u: u16| {
        if n < max {
            out.add(n).write(u);
            n += 1;
        }
    };
    if c.multi() && c.st.has(e::FMTLINES) && c.wrap().is_some() {
        // The layout walks the text's view while the program's buffer is
        // written: a buffer over the text itself (EM_GETHANDLE) is laid
        // out from a copy of it.
        let copy;
        let t = if overlaps(out, max, text.slice()) {
            let Some(mut b) = HeapUnits::zeroed(2 * text.slice().len() as u64 + 2) else {
                out.write(0);
                return 0;
            };
            b.set_len(text.slice().len());
            text.slice().read_into(b.as_mut_slice());
            copy = b;
            copy.as_slice()
        } else {
            text.units()
        };
        if let Some(dc) = Dc::get(h, c.st.font) {
            with_layout(&Params::of(&c), dc.hdc, |lay| {
                lay.lines(t, |_, l| {
                    for &u in &t[l.start..l.next] {
                        put(u);
                    }
                    if l.next == l.end && l.end < t.len() {
                        put(e::CR);
                        put(e::CR);
                        put(e::LF);
                    }
                    true
                });
            });
        }
    } else {
        // Unit by unit through GuestPtr, no view: a buffer over the text
        // reads what it has written, as before.
        for u in text.slice().iter().take(max) {
            put(u);
        }
    }
    out.add(n).write(0);
    n as u64
}

/// Does the program's buffer of `n` units at `buf` share memory with the
/// text `t`?
fn overlaps(buf: GuestPtr<u16>, n: usize, t: GuestSlice<u16>) -> bool {
    let (b0, t0) = (buf.addr(), t.ptr().addr());
    b0 < t0.wrapping_add(2 * t.len() as u64) && t0 < b0.wrapping_add(2 * n as u64)
}

fn text_length(h: u64) -> u64 {
    let Some(c) = Ctl::get(h) else { return 0 };
    if c.multi() && c.st.has(e::FMTLINES) && c.wrap().is_some() {
        let Some(text) = Text::open(&c.st) else { return 0 };
        let t = text.units();
        let Some(dc) = Dc::get(h, c.st.font) else { return t.len() as u64 };
        let mut soft = 0;
        with_layout(&Params::of(&c), dc.hdc, |lay| {
            lay.lines(t, |_, l| {
                if l.next == l.end && l.end < t.len() {
                    soft += 3;
                }
                true
            })
        });
        return (t.len() + soft) as u64;
    }
    u64::from(c.st.len)
}

fn set_focus(h: u64) {
    let Some(mut c) = Ctl::get(h) else { return };
    c.st.set(e::FOCUSED, true);
    c.save();
    crate::old::cursor::CreateCaret(nt_types::narrow(h), 0, 1, c.line_height());
    // The composition font (IMN_SETCOMPOSITIONFONT), one drawing, the
    // caret and its composition window (IMN_SETCOMPOSITIONWINDOW), then
    // EN_SETFOCUS (run r3 ctl-edit-setfocus-trace, D418).
    crate::old::keyboard::ime_font(h, u64::from(c.st.font));
    redraw_hidden_caret(&c);
    moved(h, c.st.sel());
    crate::old::cursor::ShowCaret(nt_types::narrow(h));
    notify_parent(h, EN_SETFOCUS);
}

/// Draw while the new caret is still hidden.
fn redraw_hidden_caret(c: &Ctl) {
    if crate::old::state::IsWindowVisible(nt_types::narrow(c.h)) == 0 {
        return;
    }
    let Some(dc) = Dc::get(c.h, c.st.font) else { return };
    let brush = c.ctlcolor(dc.hdc);
    draw_text(c, dc.hdc, brush);
}

fn kill_focus(h: u64) {
    let Some(mut c) = Ctl::get(h) else { return };
    c.st.set(e::FOCUSED, false);
    c.st.set(e::SELECTING, false);
    c.save();
    crate::old::cursor::DestroyCaret();
    // A selection shown only while focused goes (no drawing for an empty
    // one: run r3 ctl-edit-killfocus-trace).
    // A selection shown only while focused is painted away later (run r3
    // dlg-isdialogmessage-tab-trace-0: the edit's WM_PAINT after the
    // focus moved, D397).
    let (s, en) = c.st.sel();
    if s != en && c.style & ES_NOHIDESEL == 0 {
        invalidate(h, false);
    }
    notify_parent(h, EN_KILLFOCUS);
}

/// WM_SETFONT: the font's metrics, the caret's new height.
fn set_font(h: u64, font: u64, redraw_now: bool) {
    let Some(mut c) = Ctl::get(h) else { return };
    c.st.font = font as u32;
    c.save();
    metrics(h);
    let Some(mut c) = Ctl::get(h) else { return };
    // EC_USEFONTINFO: a narrow margin from the font (minwine's: a third of
    // its average width).
    let m = if font != 0 { (c.st.ave_width / 3).max(1) } else { 0 };
    c.st.margin_left = m;
    c.st.margin_right = m;
    c.save();
    if c.focused() {
        crate::old::cursor::CreateCaret(nt_types::narrow(h), 0, 1, c.line_height());
        moved(h, c.st.sel());
        crate::old::cursor::ShowCaret(nt_types::narrow(h));
    }
    if redraw_now {
        invalidate(h, true);
    }
}

/// EM_SETREADONLY and EM_SETPASSWORDCHAR change the style as the control's
/// own state, with no WM_STYLECHANGING (run r3 ctl-edit-readonly-trace).
fn set_style_bit(h: u64, bit: u32, on: bool) {
    let style = style_of(h);
    let v = if on { style | bit } else { style & !bit };
    let _ = call_e(op::LONG, &[h, GWL_STYLE as u64, 1, u64::from(v), 4, 0]);
}

/// The lines and line queries (EM_GETLINECOUNT and the rest). They keep
/// the caller's last error (run r3 ctl-edit-multi-linecount 3 12345):
/// unlocking the text would set it to NO_ERROR.
fn lines<R>(c: &Ctl, f: impl FnOnce(&mut Layout<'_, Gdi>, &[u16]) -> R) -> Option<R> {
    let error = ptr::last_error();
    let r = (|| {
        let dc = Dc::get(c.h, c.st.font)?;
        let text = Text::open(&c.st)?;
        let units = text.units();
        let shown = Shown::of(c, units.len());
        let t = shown.units(units);
        Some(with_layout(&Params::of(c), dc.hdc, |lay| f(lay, t)))
    })();
    ptr::set_last_error(error);
    r
}

/// Scroll a multi-line control by `dy` lines and `dx` pixels; the lines
/// actually scrolled.
fn scroll_by(h: u64, dy: i64, dx: i32) -> i64 {
    let Some(mut c) = Ctl::get(h) else { return 0 };
    if !c.multi() {
        return 0;
    }
    let count = lines(&c, |lay, t| lay.count(t)).unwrap_or(1) as i64;
    let first = c.st.first as i64;
    let to = (first + dy).clamp(0, (count - 1).max(0));
    c.st.first = to as u32;
    if c.wrap().is_none() {
        c.st.x_offset = (c.st.x_offset + dx).max(0);
    }
    let moved_any = to != first || dx != 0;
    c.save();
    if moved_any {
        if let Some(text) = Text::open(&c.st)
            && let Some(dc) = Dc::get(h, c.st.font)
        {
            let t = text.units();
            let at = with_layout(&Params::of(&c), dc.hdc, |lay| caret_point(&c, lay, t));
            place_caret(&c, at);
        }
        invalidate(h, true);
        sync_bars(h);
    }
    to - first
}

/// SB_LINEUP and the rest, from WM_VSCROLL and EM_SCROLL.
fn scroll_code(h: u64, code: u64, vertical: bool) -> i64 {
    let Some(c) = Ctl::get(h) else { return 0 };
    let page = c.visible() as i64;
    let step = i64::from(c.st.ave_width.max(1));
    let width = i64::from((c.format().r - c.format().l).max(1));
    let amount = match code & 0xFFFF {
        0 => -1,
        1 => 1,
        2 => -page,
        3 => page,
        4 | 5 => {
            let pos = ((code >> 16) & 0xFFFF) as i64;
            if vertical { pos - i64::from(c.st.first) } else { pos - i64::from(c.st.x_offset) }
        }
        6 => i64::MIN / 2,
        7 => i64::MAX / 2,
        _ => 0,
    };
    if vertical {
        scroll_by(h, amount, 0)
    } else {
        let px = match code & 0xFFFF {
            0 | 1 => amount * step,
            2 | 3 => amount.signum() * width,
            _ => amount,
        };
        scroll_by(h, 0, px.clamp(-1_000_000, 1_000_000) as i32);
        0
    }
}

/// WM_CONTEXTMENU: Windows' edit menu, its items enabled by the state; the
/// choice is sent as its message.
fn context_menu(h: u64, lp: u64) {
    let Some(c) = Ctl::get(h) else { return };
    if crate::old::focus::GetFocus() != h {
        crate::old::focus::SetFocus(nt_types::narrow(h));
    }
    let Some(c2) = Ctl::get(h) else { return };
    let (s, en) = c2.st.sel();
    let readonly = c.style & ES_READONLY != 0;
    let sel = s != en;
    let pw = c.password().is_some();
    let menu = crate::old::menu::CreatePopupMenu();
    if menu == 0 {
        return;
    }
    let item = |id: u32, label: &str, enabled: bool| {
        let mut w = [0u16; 16];
        for (i, u) in label.encode_utf16().take(15).enumerate() {
            w[i] = u;
        }
        crate::old::menu::AppendMenuW(
            nt_types::narrow(menu),
            if enabled { 0 } else { 1 },
            nt_types::narrow(u64::from(id)),
            nt_types::narrow(ptr::addr_of(&mut w)),
        );
    };
    item(WM_UNDO, "&Undo", !readonly && c2.st.undo.kind != e::UNDO_NONE);
    crate::old::menu::AppendMenuW(nt_types::narrow(menu), 0x800, 0, 0);
    item(WM_CUT, "Cu&t", !readonly && sel && !pw);
    item(WM_COPY, "&Copy", sel && !pw);
    item(WM_PASTE, "&Paste", !readonly && crate::old::clipboard::IsClipboardFormatAvailable(CF_UNICODETEXT) != 0);
    item(WM_CLEAR, "&Delete", !readonly && sel);
    crate::old::menu::AppendMenuW(nt_types::narrow(menu), 0x800, 0, 0);
    item(EM_SETSEL, "Select &All", c2.st.len > 0 && !(s == 0 && en == c2.st.len as usize));
    let (mut x, mut y) = mouse_xy(lp);
    if lp as u32 == u32::MAX {
        // From the keyboard: at the caret.
        let mut pt = [0i32; 2];
        crate::old::cursor::GetCaretPos(nt_types::narrow(ptr::addr_of(&mut pt)));
        crate::old::geometry::ClientToScreen(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut pt)));
        (x, y) = (pt[0], pt[1]);
    }
    // TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON.
    let id = crate::old::menu::TrackPopupMenu(nt_types::narrow(menu), 0x182, x, y, 0, nt_types::narrow(h), 0);
    crate::old::menu::DestroyMenu(nt_types::narrow(menu));
    match id {
        0 => {}
        EM_SETSEL => {
            send(h, EM_SETSEL, 0, u64::MAX);
        }
        m => {
            send(h, m, 0, 0);
        }
    }
}

/// EM_GETLINE's copy: line `n` (any line of a single-line control) into
/// the buffer whose first word is its size, with no NUL. It ends with last
/// error 0 (run r3 ctl-edit-multi-getline-2 5 0), as reading the text
/// under LocalLock leaves it (LocalUnlock's NO_ERROR, Windows
/// documentation).
fn get_line(h: u64, n: u64, buf: u64) -> u64 {
    let Some(c) = Ctl::get(h) else { return 0 };
    if buf == 0 {
        return 0;
    }
    let max = ptr::read_u16(buf) as usize;
    let Some(text) = Text::open(&c.st) else { return 0 };
    let t = text.units();
    let line = if c.multi() {
        lines(&c, |lay, _| lay.nth(t, n as usize)).flatten()
    } else {
        Some(Line { start: 0, end: t.len(), next: t.len() })
    };
    ptr::set_last_error(0);
    let Some(l) = line else { return 0 };
    let k = (l.end - l.start).min(max);
    // After the view's last use: the buffer may be the text itself
    // (EM_GETHANDLE), so a `memmove` of the units, as before.
    ptr::copy(buf, text.slice().ptr().add(l.start).addr(), 2 * k as u64);
    k as u64
}

/// EM_LINELENGTH: the length of the line holding `index`, or for -1 the
/// unselected characters on the selection's lines; last error 0 like
/// EM_GETLINE (run r3 ctl-edit-multi-linelength-5 3 0).
fn line_length(h: u64, index: u64) -> u64 {
    let Some(c) = Ctl::get(h) else { return 0 };
    let v = if !c.multi() {
        if index as i32 == -1 {
            let (s, en) = c.st.sel();
            u64::from(c.st.len) - (en - s) as u64
        } else {
            u64::from(c.st.len)
        }
    } else {
        lines(&c, |lay, t| {
            if index as i32 == -1 {
                let (s, en) = c.st.sel();
                let (_, a) = lay.line_of(t, s);
                let (_, b) = lay.line_of(t, en);
                ((s - a.start) + b.end.saturating_sub(en)) as u64
            } else if index as usize > t.len() {
                0
            } else {
                let (_, l) = lay.line_of(t, index as usize);
                (l.end - l.start) as u64
            }
        })
        .unwrap_or(0)
    };
    ptr::set_last_error(0);
    v
}

/// The Edit window procedure.
pub extern "system" fn edit_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    crate::old::query::told(h, m, crate::old::query::Control::Edit);
    match m {
        WM_NCCREATE => {
            if !create(h, lp) {
                return 0;
            }
            crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
        }
        // Created with text: EN_UPDATE and EN_CHANGE (run r3
        // dlg-modeless-create-trace: a dialog's edits with text, D397).
        WM_CREATE => {
            if let Some(c) = Ctl::get(h)
                && c.st.len > 0
                && !c.multi()
            {
                notify_parent(h, EN_UPDATE);
                notify_parent(h, EN_CHANGE);
            }
            0
        }
        WM_NCDESTROY => {
            destroy(h);
            crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
        }
        _ if load(h).is_none() => {
            crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
        }
        // A multi-line control leaves Escape, and Enter without
        // ES_WANTRETURN, to its dialog (D397).
        WM_GETDLGCODE => {
            let style = style_of(h);
            if style & ES_MULTILINE == 0 {
                return DLGC_SINGLE | if in_combo(h) { crate::old::combo::edit_dlgcode(h, lp) } else { 0 };
            }
            let msg = GuestPtr::<Msg>::new(lp);
            if lp != 0 && field!(msg, Msg.message).read() == WM_KEYDOWN {
                let vk = field!(msg, Msg.w_param).read();
                if vk == 0x1B || (vk == 0x0D && style & ES_WANTRETURN == 0) {
                    return DLGC_SINGLE;
                }
            }
            DLGC_MULTI
        }
        WM_PAINT => {
            paint(h);
            0
        }
        // The background is drawn with the text (run r3: no WM_CTLCOLOR*
        // during the erase).
        WM_ERASEBKGND => 1,
        WM_SETTEXT => set_text(h, lp),
        WM_GETTEXT => get_text(h, wp, lp),
        WM_GETTEXTLENGTH => text_length(h),
        WM_SETFONT => {
            set_font(h, wp, lp != 0);
            0
        }
        WM_GETFONT => load(h).map_or(0, |s| u64::from(s.font)),
        WM_SETFOCUS => {
            set_focus(h);
            0
        }
        WM_KILLFOCUS => {
            kill_focus(h);
            0
        }
        WM_ENABLE => {
            invalidate(h, true);
            0
        }
        WM_SIZE => {
            if let Some(c) = Ctl::get(h) {
                moved(h, c.st.sel());
                if crate::old::state::IsWindowVisible(nt_types::narrow(h)) != 0 {
                    invalidate(h, true);
                }
            }
            0
        }
        WM_CHAR => on_char(h, wp),
        // A combo box's keys (D1235).
        WM_KEYDOWN | WM_SYSKEYDOWN if in_combo(h) && crate::old::combo::edit_key(h, m, wp, lp) => 0,
        WM_KEYDOWN => on_keydown(h, wp, lp),
        WM_LBUTTONDOWN => {
            let had_focus = crate::old::focus::GetFocus() == h;
            if !had_focus {
                crate::old::focus::SetFocus(nt_types::narrow(h));
                // A combo box's edit focused by this press keeps the combo
                // box's select-all: no capture, no selection (run r5
                // `t-cb-dd-click-edit`: no `CE2.capchg`, D449).
                if in_combo(h) {
                    return 0;
                }
            }
            crate::old::focus::SetCapture(nt_types::narrow(h));
            if let Some(mut c) = Ctl::get(h) {
                c.st.set(e::SELECTING, true);
                c.st.set(e::WORD_DRAG, false);
                c.save();
            }
            // Shift extends from the anchor (run r5 `ed-shift-click 3,13`).
            if let Some(p) = hit_at(h, lp) {
                select_to(h, p, wp & MK_SHIFT != 0);
            }
            0
        }
        WM_MOUSEMOVE => {
            if let Some(st) = load(h)
                && st.has(e::SELECTING)
                && let Some(p) = hit_at(h, lp)
            {
                if st.has(e::WORD_DRAG) {
                    let word = (st.word.0 as usize, st.word.1 as usize);
                    let pair =
                        Ctl::get(h).and_then(|c| Text::open(&c.st).map(|text| e::word_drag(text.units(), word, p)));
                    if let Some((a, c)) = pair {
                        select_pair(h, a, c);
                    }
                } else {
                    select_to(h, p, true);
                }
            }
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if let Some(mut c) = Ctl::get(h)
                && c.st.has(e::SELECTING)
            {
                c.st.set(e::SELECTING, false);
                c.st.set(e::WORD_DRAG, false);
                c.save();
                if m == WM_LBUTTONUP && crate::old::focus::GetCapture() == h {
                    crate::old::focus::ReleaseCapture();
                }
            }
            0
        }
        // A double click selects the word and its spaces, takes the
        // capture and drags by words until the button comes up (run r5
        // `t-ed-dbl-word` 6,11 with `E1.capchg:0` at the release,
        // `t-ed-dbl-drag` 6,17; no EM_SETSEL, D449).
        WM_LBUTTONDBLCLK => {
            if let Some(p) = hit_at(h, lp)
                && let Some((s, en)) = word_of(h, p)
            {
                crate::old::focus::SetCapture(nt_types::narrow(h));
                if let Some(mut c) = Ctl::get(h) {
                    c.st.set(e::SELECTING, true);
                    c.st.set(e::WORD_DRAG, true);
                    c.st.word = (s as u32, en as u32);
                    c.save();
                }
                select_pair(h, s, en);
            }
            0
        }
        // The wheel scrolls SPI_GETWHEELSCROLLLINES a notch, a fraction of
        // a notch its share, telling EN_VSCROLL first, and stops when the
        // last line shows (run r5 `ed-multi-wheel-40x3`: three turns of -40,
        // two EN_VSCROLL, the first line 2 of six lines with four shown;
        // the wheel stays with the edit, D449).
        WM_MOUSEWHEEL if style_of(h) & ES_MULTILINE != 0 => {
            let delta = i32::from((wp >> 16) as u16 as i16);
            let Some(mut c) = Ctl::get(h) else { return 0 };
            let per = match wheel_scroll_lines() {
                u32::MAX => c.visible() as u32,
                v => v,
            };
            let mut rest = c.st.wheel;
            let n = i64::from(controls::scroll::wheel_lines(&mut rest, delta, per));
            c.st.wheel = rest;
            c.save();
            if n != 0 {
                let count = lines(&c, |lay, t| lay.count(t)).unwrap_or(1) as i64;
                let first = i64::from(c.st.first);
                let last_top = (count - c.visible() as i64).max(0);
                let to = if n > 0 { (first + n).min(last_top.max(first)) } else { (first + n).max(0) };
                if to != first {
                    notify_parent(h, EN_VSCROLL);
                    scroll_by(h, to - first, 0);
                }
            }
            0
        }
        WM_VSCROLL | WM_HSCROLL => {
            let vertical = m == WM_VSCROLL;
            notify_parent(h, if vertical { EN_VSCROLL } else { EN_HSCROLL });
            scroll_code(h, wp, vertical);
            0
        }
        WM_CONTEXTMENU => {
            context_menu(h, lp);
            0
        }
        WM_COPY => {
            copy(h);
            0
        }
        WM_CUT => {
            let Some(c) = Ctl::get(h) else { return 0 };
            let (s, en) = c.st.sel();
            if c.style & ES_READONLY == 0 && c.password().is_none() && s != en {
                copy(h);
                change(h, &[], Kind::Other);
            }
            0
        }
        WM_PASTE => {
            paste(h);
            0
        }
        WM_CLEAR => {
            let Some(c) = Ctl::get(h) else { return 0 };
            let (s, en) = c.st.sel();
            if c.style & ES_READONLY == 0 && s != en {
                change(h, &[], Kind::Other);
            }
            0
        }
        WM_UNDO | EM_UNDO => undo(h),
        EM_CANUNDO => load(h).map_or(0, |s| u64::from(s.undo.kind != e::UNDO_NONE)),
        EM_EMPTYUNDOBUFFER => {
            if let Some(mut c) = Ctl::get(h) {
                c.st.undo = e::Undo::default();
                c.save();
            }
            0
        }
        EM_GETSEL => {
            let (s, en) = load(h).map_or((0, 0), |st| st.sel());
            if wp != 0 {
                ptr::write_u32(wp, s as u32);
            }
            if lp != 0 {
                ptr::write_u32(lp, en as u32);
            }
            if s > 0xFFFF || en > 0xFFFF { u64::from(u32::MAX) } else { (s | (en << 16)) as u64 }
        }
        EM_SETSEL => {
            let Some(mut c) = Ctl::get(h) else { return 0 };
            let before = c.st.sel();
            if let Some(text) = Text::open(&c.st) {
                e::set_sel(&mut c.st, text.units(), wp as i32, lp as i32);
            }
            c.st.goal_x = -1;
            c.save();
            // No scrolling (EM_SCROLLCARET does that), no drawing while
            // the selection is hidden (run r3 ctl-edit-setsel-trace).
            if c.shows_sel() && before != c.st.sel() {
                redraw(&c);
            }
            if let Some(text) = Text::open(&c.st)
                && let Some(dc) = Dc::get(h, c.st.font)
            {
                let t = text.units();
                let at = with_layout(&Params::of(&c), dc.hdc, |lay| caret_point(&c, lay, t));
                place_caret(&c, at);
            }
            0
        }
        EM_REPLACESEL => {
            let n = if lp != 0 { ptr::wcslen(lp) } else { 0 };
            let Some(mut b) = HeapUnits::zeroed(2 * n as u64 + 2) else { return 0 };
            // A copy in: the caller's string may be the control's own text.
            b.set_len(n);
            GuestSlice::new(GuestPtr::<u16>::new(lp), n).read_into(b.as_mut_slice());
            change(h, b.as_slice(), if wp != 0 { Kind::Other } else { Kind::NoUndo });
            0
        }
        EM_GETMODIFY => load(h).map_or(0, |s| u64::from(s.modified != 0)),
        EM_SETMODIFY => {
            if let Some(mut c) = Ctl::get(h) {
                c.st.modified = u32::from(wp != 0);
                c.save();
            }
            0
        }
        EM_LIMITTEXT => {
            if let Some(mut c) = Ctl::get(h) {
                c.st.limit = match wp as u32 {
                    0 if c.multi() => e::MAX_MULTI,
                    0 => e::MAX_SINGLE,
                    n => n,
                };
                c.save();
            }
            0
        }
        EM_GETLIMITTEXT => load(h).map_or(0, |s| u64::from(s.limit)),
        EM_GETLINECOUNT => {
            let Some(c) = Ctl::get(h) else { return 0 };
            if !c.multi() {
                return 1;
            }
            lines(&c, |lay, t| lay.count(t) as u64).unwrap_or(1)
        }
        EM_LINEINDEX => {
            let Some(c) = Ctl::get(h) else { return 0 };
            let n = wp as i32;
            if !c.multi() {
                return if n <= 0 { 0 } else { u64::MAX };
            }
            lines(&c, |lay, t| {
                let n = if n == -1 { lay.line_of(t, c.st.caret as usize).0 } else { n as usize };
                lay.nth(t, n).map_or(u64::MAX, |l| l.start as u64)
            })
            .unwrap_or(u64::MAX)
        }
        EM_LINEFROMCHAR => {
            let Some(c) = Ctl::get(h) else { return 0 };
            if !c.multi() {
                return 0;
            }
            let pos = if wp as i32 == -1 { c.st.sel().0 } else { wp as usize };
            lines(&c, |lay, t| lay.line_of(t, pos.min(t.len())).0 as u64).unwrap_or(0)
        }
        EM_LINELENGTH => line_length(h, wp),
        EM_GETLINE => get_line(h, wp, lp),
        EM_GETFIRSTVISIBLELINE => load(h).map_or(0, |s| u64::from(s.first)),
        EM_GETTHUMB => load(h).map_or(0, |s| u64::from(s.first)),
        EM_LINESCROLL => {
            let Some(c) = Ctl::get(h) else { return 0 };
            if !c.multi() {
                return 0;
            }
            scroll_by(h, i64::from(lp as i32), (wp as i32).saturating_mul(c.st.ave_width.max(1)));
            1
        }
        EM_SCROLL => {
            if style_of(h) & ES_MULTILINE == 0 {
                return 0;
            }
            let n = scroll_code(h, wp & 0xFFFF, true);
            (n as u16 as u64) | (1 << 16)
        }
        EM_SCROLLCARET => {
            if let Some(c) = Ctl::get(h) {
                moved(h, c.st.sel());
            }
            1
        }
        EM_POSFROMCHAR => {
            let Some(c) = Ctl::get(h) else { return u64::from(u32::MAX) };
            if wp as usize >= c.st.len as usize {
                return u64::from(u32::MAX);
            }
            lines(&c, |lay, t| {
                let (x, y) = point_of(&c, lay, t, wp as usize);
                u64::from(x as u16) | (u64::from(y as u16) << 16)
            })
            .unwrap_or(u64::from(u32::MAX))
        }
        EM_CHARFROMPOS => {
            let Some(c) = Ctl::get(h) else { return 0 };
            let (x, y) = mouse_xy(lp);
            lines(&c, |lay, t| {
                let (p, n) = hit(&c, lay, t, x, y);
                (p as u64 & 0xFFFF) | ((n as u64 & 0xFFFF) << 16)
            })
            .unwrap_or(0)
        }
        EM_GETRECT => {
            if lp != 0
                && let Some(c) = Ctl::get(h)
            {
                c.format().write(lp);
            }
            0
        }
        EM_SETRECT | EM_SETRECTNP => {
            if let Some(mut c) = Ctl::get(h) {
                if lp == 0 {
                    c.st.set(e::CUSTOM_RECT, false);
                } else {
                    let r = Rc::read(lp);
                    c.st.rect = [r.l, r.t, r.r, r.b];
                    c.st.set(e::CUSTOM_RECT, true);
                }
                c.save();
                if m == EM_SETRECT {
                    invalidate(h, true);
                }
            }
            0
        }
        EM_SETMARGINS => {
            if let Some(mut c) = Ctl::get(h) {
                let font_info = (lp & 0xFFFF) as u16 == 0xFFFF;
                let narrow = if c.st.font != 0 { (c.st.ave_width / 3).max(1) } else { 0 };
                let left = if font_info { narrow } else { i32::from(lp as u16 as i16) };
                let right = if (lp >> 16) as u16 == 0xFFFF { narrow } else { i32::from((lp >> 16) as u16 as i16) };
                if wp & 1 != 0 {
                    c.st.margin_left = left;
                }
                if wp & 2 != 0 {
                    c.st.margin_right = right;
                }
                c.save();
                invalidate(h, true);
            }
            0
        }
        EM_GETMARGINS => {
            load(h).map_or(0, |s| u64::from(s.margin_left as u16) | (u64::from(s.margin_right as u16) << 16))
        }
        EM_SETPASSWORDCHAR => {
            let Some(mut c) = Ctl::get(h) else { return 0 };
            if c.multi() {
                return 0;
            }
            c.st.password = wp as u16 as u32;
            c.save();
            set_style_bit(h, ES_PASSWORD, wp as u16 != 0);
            invalidate(h, true);
            0
        }
        EM_GETPASSWORDCHAR => load(h).map_or(0, |s| u64::from(s.password)),
        EM_SETREADONLY => {
            set_style_bit(h, ES_READONLY, wp != 0);
            invalidate(h, true);
            1
        }
        EM_FMTLINES => {
            let Some(mut c) = Ctl::get(h) else { return 0 };
            if !c.multi() {
                return 0;
            }
            c.st.set(e::FMTLINES, wp != 0);
            c.save();
            u64::from(wp != 0)
        }
        EM_SETTABSTOPS => set_tabs(h, wp, lp),
        EM_SETWORDBREAKPROC => {
            if let Some(mut c) = Ctl::get(h) {
                c.st.word_break = lp;
                c.save();
            }
            0
        }
        EM_GETWORDBREAKPROC => load(h).map_or(0, |s| s.word_break),
        EM_SETIMESTATUS => {
            let Some(mut c) = Ctl::get(h) else { return 0 };
            let old = c.st.ime_status;
            if wp == 1 {
                c.st.ime_status = lp as u32;
                c.save();
            }
            u64::from(old)
        }
        EM_GETIMESTATUS => load(h).map_or(0, |s| u64::from(s.ime_status)),
        EM_GETHANDLE => {
            let Some(c) = Ctl::get(h) else { return 0 };
            if c.multi() { c.st.text } else { 0 }
        }
        EM_SETHANDLE => set_handle(h, wp),
        richedit::EM_RICH => set_rich(h, wp, lp),
        _ => crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp)),
    }
}

/// RichEdit's settings for the Edit control under it (D1144).
fn set_rich(h: u64, what: u64, value: u64) -> u64 {
    use richedit::set;
    let Some(mut c) = Ctl::get(h) else { return 0 };
    match what {
        set::START => {
            c.st.set(e::RICH, true);
            c.st.set(e::VERTICAL, c.style & WS_VSCROLL != 0);
            c.st.set(e::HORIZONTAL, c.style & WS_HSCROLL != 0);
        }
        set::LINE_HEIGHT => return c.line_height() as u64,
        _ if !c.st.has(e::RICH) => return 0,
        set::BACK => c.st.rich.back = value as u32,
        set::TEXT => c.st.rich.text = value as u32,
        set::EVENTS => c.st.rich.events = value as u32,
        set::NO_WRAP => c.st.set(e::NO_WRAP, value != 0),
        _ => return 0,
    }
    c.save();
    if what == set::NO_WRAP {
        moved(h, c.st.sel());
    }
    if what != set::EVENTS {
        invalidate(h, true);
    }
    1
}

/// EM_UNDO and WM_UNDO: EN_UPDATE, EN_CHANGE and an invalidation (run r3
/// ctl-edit-undo-trace); a single-line control answers TRUE whatever
/// happened (Windows documentation). The caret is hidden while the text
/// changes: a control without it leaves ERROR_ACCESS_DENIED (run r3
/// ctl-edit-undo 1 5; D395).
fn undo(h: u64) -> u64 {
    crate::old::cursor::HideCaret(nt_types::narrow(h));
    let r = undo_now(h);
    crate::old::cursor::ShowCaret(nt_types::narrow(h));
    r
}

fn undo_now(h: u64) -> u64 {
    let Some(mut c) = Ctl::get(h) else { return 0 };
    let done = {
        let Some(mut text) = Text::open(&c.st) else { return 0 };
        let mut undo = UndoBuf::of(&c.st);
        let done = e::undo(&mut c.st, &mut text, &mut undo);
        c.st.text = text.h;
        undo.keep(&mut c.st);
        done
    };
    c.save();
    if done {
        changed(h, false);
    }
    u64::from(done || !c.multi())
}

/// EM_SETTABSTOPS (multi-line): none for the default, one for an interval,
/// several for places, in dialog units; TRUE when all are kept.
fn set_tabs(h: u64, n: u64, stops: u64) -> u64 {
    let Some(mut c) = Ctl::get(h) else { return 0 };
    if !c.multi() {
        return 0;
    }
    let n = n as u32 as usize;
    if n > 0 && stops == 0 {
        return 0;
    }
    let keep = n.min(MAX_TABS);
    if c.st.tabs == 0 && keep > 0 {
        let Some(tabs) = HeapBlock::new_zeroed(4 * MAX_TABS as u64) else { return 0 };
        // The window's until `destroy`.
        c.st.tabs = tabs.into_raw();
    }
    // Each stop read from the program's array and kept in turn, as before.
    let (from, to) =
        (GuestSlice::new(GuestPtr::<u32>::new(stops), keep), GuestSlice::new(GuestPtr::<u32>::new(c.st.tabs), keep));
    for i in 0..keep {
        to.set(i, from.get(i));
    }
    c.st.tab_count = keep as u32;
    c.save();
    u64::from(keep == n)
}

/// EM_SETHANDLE (multi-line): the application's HLOCAL becomes the text,
/// and the answer is 1 (D714, run ctl-defects r1 `sethandle-result=1`).
/// The old handle is not freed: the window's own buffer or a program's
/// handle set before stays valid, its text kept, for the program to free
/// (`old-localfree=NULL,err=0`). The handle the window holds is freed with
/// it (`destroy`). A single-line control, a NULL handle or one that does
/// not lock answer 0 and change nothing (minwine's choice, not observed).
fn set_handle(h: u64, text: u64) -> u64 {
    let Some(mut c) = Ctl::get(h) else { return 0 };
    if !c.multi() || text == 0 {
        return 0;
    }
    let p = k::LocalLock(text);
    if p == 0 {
        return 0;
    }
    let n = ptr::wcslen(p);
    k::LocalUnlock(text);
    c.st.text = text;
    c.st.len = n as u32;
    c.st.anchor = 0;
    c.st.caret = 0;
    c.st.first = 0;
    c.st.x_offset = 0;
    c.st.modified = 0;
    c.st.undo = e::Undo::default();
    c.save();
    moved(h, (0, 0));
    invalidate(h, true);
    1
}
