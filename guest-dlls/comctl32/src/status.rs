//! `msctls_statusbar32` (D440): parts, their text, icons, tips and
//! owner-drawn parts, simple mode, the size grip, sizing itself to its
//! parent and the classic look.

use controls::status as sb;
use controls::theme::Rect;
use guest_common::field;
use guest_common::ptr::{GuestPtr, GuestSlice};
use nt_types::abi::{CreateStructW, DrawItemStruct};

use crate::ctl::*;
use crate::imports as im;

/// "msctls_statusbar32".
pub(crate) const CLASS: &[u16] =
    &[109, 115, 99, 116, 108, 115, 95, 115, 116, 97, 116, 117, 115, 98, 97, 114, 51, 50, 0];

const SB_SETTEXTA: u32 = 0x401;
const SB_GETTEXTA: u32 = 0x402;
const SB_GETTEXTLENGTHA: u32 = 0x403;
const SB_SETPARTS: u32 = 0x404;
const SB_GETPARTS: u32 = 0x406;
const SB_GETBORDERS: u32 = 0x407;
const SB_SETMINHEIGHT: u32 = 0x408;
const SB_SIMPLE: u32 = 0x409;
const SB_GETRECT: u32 = 0x40A;
const SB_SETTEXTW: u32 = 0x40B;
const SB_GETTEXTLENGTHW: u32 = 0x40C;
const SB_GETTEXTW: u32 = 0x40D;
const SB_ISSIMPLE: u32 = 0x40E;
const SB_SETICON: u32 = 0x40F;
const SB_SETTIPTEXTA: u32 = 0x410;
const SB_SETTIPTEXTW: u32 = 0x411;
const SB_GETTIPTEXTA: u32 = 0x412;
const SB_GETTIPTEXTW: u32 = 0x413;
const SB_GETICON: u32 = 0x414;

const WM_NCLBUTTONDOWN: u32 = 0xA1;
const WM_SYSCOMMAND: u32 = 0x112;
const HTBOTTOMRIGHT: u32 = 17;

const CCS_TOP: u32 = 0x1;
const CCS_BOTTOM: u32 = 0x3;
const CCS_NORESIZE: u32 = 0x4;
const CCS_NOPARENTALIGN: u32 = 0x8;
const WS_MAXIMIZE: u32 = 0x0100_0000;

const SBN_SIMPLEMODECHANGE: i32 = -880;
const CLR_DEFAULT: u32 = 0xFF00_0000;

nt_types::abi_struct! {
    // Before, in slots after `S_FIRST` 4: `PARTS` + 0 (3 slots), `S_SIMPLE`
    // + 3, `S_SIMPLE_PART` + 4 (`PART` / 8 slots), `S_MINH` + 10, `S_BK` + 11,
    // `S_PLACING` + 12 and `SLOTS` + 13.
    #[layout(size = 136, no_padding)]
    /// The status bar's block: [`ControlCommon`], then the bar's own fields in
    /// 8-byte slots as before, the simple part taking six of them. A program
    /// can reach it through the window's extra bytes, so its size stays (D688
    /// rule 3).
    #[repr(C)]
    pub(crate) struct Status {
        common: ControlCommon = 0,
        parts: ItemSlots = 32,
        /// SB_SIMPLE(TRUE).
        simple: Slot<bool> = 56,
        /// The simple mode's part, in the block's own memory.
        simple_part: Part = 64,
        /// SB_SETMINHEIGHT.
        min_h: Slot<i32> = 112,
        /// CCM_SETBKCOLOR (0: the default).
        bk: Slot<u32> = 120,
        /// WM_SIZE is placing the bar.
        placing: Slot<bool> = 128,
    }
}

nt_types::abi_struct! {
    // Before: `P_EDGE` 0, `P_TYPE` 4, `P_TEXT` 8, `P_ICON` 16, `P_TIP` 24 and
    // `PART` 48.
    #[layout(size = 48, no_padding)]
    /// A part (48 bytes, six block slots; 32 are used): an item of the parts'
    /// items block, which is comctl32's own, or the block's simple part.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Part {
        /// SB_SETPARTS' right edge, -1 for the bar's own.
        edge: i32 = 0,
        /// The SBT_* type.
        kind: u32 = 4,
        /// What [`Part::content`] tells apart by `kind`.
        content: Slot<LParam> = 8,
        icon: Slot<HIcon> = 16,
        tip: Slot<ItemText> = 24,
        /// Never written: zero.
        _rest: [u64; 2] = 32,
    }
}

/// What a part shows.
enum Content {
    /// The part's own copy of a text.
    Text(ItemText),
    /// SBT_OWNERDRAW: the program's data, which SB_GETTEXT returns as stored
    /// and WM_DRAWITEM hands back.
    Owner(LParam),
}

impl Part {
    fn content(&self) -> Content {
        let c = self.content.get();
        if self.kind & sb::SBT_OWNERDRAW != 0 {
            Content::Owner(c)
        } else {
            Content::Text(ItemText::from_word(c.wide()))
        }
    }

    /// The text, unless the program draws the part.
    fn text(&self) -> Option<ItemText> {
        match self.content() {
            Content::Text(s) => Some(s),
            Content::Owner(_) => None,
        }
    }

    /// The part, or its texts, go.
    fn free(&self) {
        self.text().into_iter().for_each(ItemText::free);
        self.tip.get().free();
    }

    /// The answer about a text of `len` characters: with the part's type.
    fn answer(&self, len: usize) -> LResult {
        LResult::from(len.min(0xFFFF) as u32 | (self.kind & 0xFF00) << 16)
    }
}

impl Ctl<Status> {
    fn parts(self) -> Items<Part> {
        Items::new(field!(self.block, Status.parts))
    }

    fn simple(self) -> bool {
        get!(self, Status.simple)
    }

    fn simple_part(self) -> GuestPtr<Part> {
        field!(self.block, Status.simple_part)
    }

    /// The part SB_SETTEXT's index names: SB_SIMPLEID is the simple part.
    fn part_at(self, i: u32) -> Option<GuestPtr<Part>> {
        if i == sb::SB_SIMPLEID { Some(self.simple_part()) } else { self.parts().find(i as usize) }
    }

    /// The part SB_SETICON's index names: -1 is the simple part as well.
    fn icon_part(self, i: i32) -> Option<GuestPtr<Part>> {
        if i == -1 { Some(self.simple_part()) } else { self.part_at(i as u32) }
    }

    /// The part messages read: the simple part in simple mode.
    fn shown_part(self, i: usize) -> Option<Part> {
        if self.simple() {
            return (i == 0 || i == sb::SB_SIMPLEID as usize).then(|| self.simple_part().read());
        }
        self.parts().get(i)
    }

    /// Part `i`'s right edge, for `controls::status`.
    fn edge(self, i: usize) -> i32 {
        field!(self.parts().at(i), Part.edge).read()
    }

    fn rect_of(self, i: usize) -> Rect {
        let c = self.client();
        if self.simple() {
            return sb::part(c.width(), c.height(), 0, &|_| -1, 0);
        }
        sb::part(c.width(), c.height(), self.parts().len(), &|k| self.edge(k), i)
    }

    /// WM_SIZE: the bar goes to the bottom of its parent's client (the top
    /// with CCS_TOP), as wide as it, as high as its font and minimum ask;
    /// CCS_NOPARENTALIGN keeps its place and width, CCS_NORESIZE its size.
    fn fit(self) {
        const SWP_NOMOVE: u32 = 0x2;
        const SWP_NOZORDER: u32 = 0x4;
        const SWP_NOACTIVATE: u32 = 0x10;
        let style = self.style();
        if style & CCS_NORESIZE != 0 {
            return;
        }
        let parent = self.parent_window();
        let height = sb::height(self.font_height(self.font()), get!(self, Status.min_h));
        let height = self.window_size(Rect { l: 0, t: 0, r: 0, b: height }).height();
        if style & CCS_NOPARENTALIGN != 0 || parent.is_null() {
            let r = Rect { l: 0, t: 0, r: self.bounds().width(), b: height };
            return self.place(Hwnd::NULL, r, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        let room = parent.client();
        let t = if style & CCS_BOTTOM == CCS_TOP { 0 } else { room.b - height };
        let r = Rect { l: 0, t, r: room.width(), b: t + height };
        self.place(Hwnd::NULL, r, SWP_NOZORDER | SWP_NOACTIVATE);
    }

    /// SB_SETTEXT: `i` is the part's index and, above it, its type.
    fn set_text(self, i: u16, text: LParam, ansi: bool) -> bool {
        let kind = u32::from(i & 0xFF00);
        let i = u32::from(i & 0xFF);
        let Some(at) = self.part_at(i) else { return false };
        at.read().free();
        field!(at, Part.kind).write(kind);
        let content =
            if kind & sb::SBT_OWNERDRAW != 0 { text } else { LParam::at(ItemText::copy(text.ptr(), ansi).ptr()) };
        field!(at, Part.content).set(content);
        field!(at, Part.tip).set(ItemText::NONE);
        if i == sb::SB_SIMPLEID || !self.simple() {
            self.redraw_rect(if i == sb::SB_SIMPLEID { self.client() } else { self.rect_of(i as usize) });
        }
        true
    }

    /// SB_GETTEXT's answer: the length and type, or an owner-drawn part's data
    /// (Learn).
    fn get_text(self, i: usize, to: Buffer) -> LResult {
        let Some(p) = self.shown_part(i) else { return LResult::ZERO };
        match p.content() {
            Content::Owner(data) => LResult::number(data.wide()),
            Content::Text(s) if to.at.is_null() => p.answer(s.units(to.ansi)),
            Content::Text(s) => p.answer(s.put(to)),
        }
    }

    fn text_length(self, i: usize, ansi: bool) -> LResult {
        self.shown_part(i).map_or(LResult::ZERO, |p| p.answer(p.text().map_or(0, |s| s.units(ansi))))
    }

    /// SB_SETPARTS.
    fn set_parts(self, edges: GuestSlice<i32>) -> bool {
        let n = edges.len();
        if n == 0 || n > sb::MAX_PARTS || edges.is_null() {
            return false;
        }
        let a = self.parts();
        while a.len() > n {
            a.at(a.len() - 1).read().free();
            a.remove(a.len() - 1);
        }
        while a.len() < n {
            if a.insert(a.len()).is_none() {
                return false;
            }
        }
        (0..n).for_each(|k| field!(a.at(k), Part.edge).write(edges.get(k)));
        self.redraw();
        true
    }

    /// SB_SIMPLE.
    fn set_simple(self, on: bool) -> Alive {
        if on != self.simple() {
            set!(self, Status.simple, on);
            self.redraw();
            self.notify_code(SBN_SIMPLEMODECHANGE)?;
        }
        Ok(())
    }

    // -------------------------------------------------------- drawing

    fn draw_part(self, dc: HDc, p: Part, r: Rect, i: u32) -> Alive {
        if p.kind & sb::SBT_NOBORDERS == 0 {
            dc.edge(r, if p.kind & sb::SBT_POPOUT != 0 { 0x4 } else { BDR_SUNKENOUTER }, BF_RECT);
        }
        let inner = Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 };
        let text = match p.content() {
            Content::Text(s) => s,
            Content::Owner(data) => return self.draw_owner(dc, data, inner, i),
        };
        let mut x = inner.l + sb::TEXT_MARGIN - 1;
        let icon = p.icon.get();
        if !icon.is_null() {
            // SM_CXSMICON; DI_NORMAL.
            let s = im::GetSystemMetrics(49).max(16);
            im::DrawIconEx(dc, x, inner.t + (inner.height() - s) / 2, icon, s, s, 0, HBrush::NULL, 3);
            x += s + 2;
        }
        let units = text.chars();
        if units.is_empty() {
            return Ok(());
        }
        let r = Rect { l: x, t: inner.t, r: inner.r - sb::TEXT_MARGIN + 1, b: inner.b };
        let runs = sb::runs(units.iter(), p.kind & sb::SBT_NOTABPARSING == 0);
        let color = sys_color(COLOR_BTNTEXT);
        for ((a, z), align) in runs.into_iter().zip([0, DT_CENTER, DT_RIGHT]) {
            let run = GuestSlice::new(units.ptr().add(a), z - a);
            dc.text(r, run, align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS, color);
        }
        Ok(())
    }

    /// WM_DRAWITEM: the part's index, the bar, its rectangle inside the
    /// border, the 32 bits of data (Learn, "Owner-Drawn Status Bars").
    fn draw_owner(self, dc: HDc, data: LParam, r: Rect, i: u32) -> Alive {
        let id = self.id();
        let mut dis = DrawItemStruct {
            ctl_id: id,
            item_id: i,
            // ODA_DRAWENTIRE.
            item_action: 1,
            hwnd_item: self.window.raw(),
            hdc: dc.raw(),
            rc_item: to_abi(r),
            item_data: data.raw(),
            ..DrawItemStruct::default()
        };
        self.forward(Message::new(WM_DRAWITEM, WParam::number(id.into()), LParam::at(GuestPtr::of(&mut dis))))?;
        self.alive()
    }

    fn paint(self, dc: HDc) -> Alive {
        let c = self.client();
        let _font = dc.select(self.font());
        if self.simple() {
            self.draw_part(dc, self.simple_part().read(), self.rect_of(0), sb::SB_SIMPLEID)?;
        } else {
            // The count as the loop starts, each part read after the one
            // before was drawn (WM_DRAWITEM went to the parent).
            for i in 0..self.parts().len() {
                let Some(p) = self.parts().get(i) else { break };
                self.draw_part(dc, p, self.rect_of(i), i as u32)?;
            }
        }
        if self.has(sb::SBARS_SIZEGRIP) {
            draw_grip(dc, c);
        }
        Ok(())
    }

    // -------------------------------------------------------- the mouse

    fn click(self, code: i32, pt: (i32, i32)) -> Alive<LResult> {
        let c = self.client();
        let i = if self.simple() {
            Some(sb::SB_SIMPLEID as usize)
        } else {
            sb::part_at(c.width(), c.height(), self.parts().len(), &|k| self.edge(k), pt.0)
        };
        let item = i.map_or(u64::MAX, |i| i as u64);
        self.notify_mouse(code, Mouse { item, data: LParam::ZERO, pt, hit: 0 })?;
        Ok(LResult::ZERO)
    }

    /// Is a point of the screen on the grip, of a parent that is not
    /// maximized?
    fn on_grip(self, pt: (i32, i32)) -> bool {
        let (x, y) = self.to_client(pt);
        let c = self.client();
        let root = self.root();
        self.has(sb::SBARS_SIZEGRIP)
            && sb::on_grip(c.width(), c.height(), x, y)
            && !root.is_null()
            && !root.has(WS_MAXIMIZE)
    }
}

/// The size grip's diagonal lines at the bottom right.
fn draw_grip(dc: HDc, c: Rect) {
    let g = sb::grip(c.height()).min(16);
    let (r, bt) = (c.r - 1, c.b - 1);
    for k in (3..g).step_by(4) {
        dc.line(r - k, bt, r + 1, bt - k - 1, COLOR_BTNHIGHLIGHT);
        dc.line(r - k + 1, bt, r + 1, bt - k, COLOR_BTNSHADOW);
        dc.line(r - k + 2, bt, r + 1, bt - k + 1, COLOR_BTNSHADOW);
    }
}

impl Control for Status {
    const CLASS: &'static [u16] = CLASS;
    const STYLE: u32 = 0x8;

    fn begin(c: Ctl<Status>, made: GuestPtr<CreateStructW>) {
        // One part across the bar, its text the window name.
        if let Some(p) = c.parts().insert(0) {
            field!(p, Part.edge).write(-1);
            let name = GuestPtr::new(nt_types::wide(field!(made, CreateStructW.name).read()));
            field!(p, Part.content).set(LParam::at(ItemText::copy(name, false).ptr()));
        }
    }

    fn message(c: Ctl<Status>, m: Message) -> Alive<LResult> {
        let Message { wp, lp, .. } = m;
        Ok(match m.id {
            WM_CREATE => {
                c.fit();
                LResult::ZERO
            }
            WM_DESTROY => {
                c.parts().places().for_each(|p| p.read().free());
                c.parts().clear();
                let simple = c.simple_part();
                simple.read().free();
                // The program may still ask for them until WM_NCDESTROY.
                field!(simple, Part.content).set(LParam::ZERO);
                field!(simple, Part.tip).set(ItemText::NONE);
                LResult::ZERO
            }
            WM_SIZE => {
                // The parent's WM_SIZE handed on (or the bar's own): fit it
                // again; the WM_SIZE that fitting sends is not.
                if !get!(c, Status.placing) {
                    set!(c, Status.placing, true);
                    c.fit();
                    c.alive()?;
                    set!(c, Status.placing, false);
                }
                c.redraw();
                LResult::ZERO
            }
            WM_PAINT | WM_PRINTCLIENT => return c.painted(wp, |dc| c.paint(dc)),
            WM_ERASEBKGND => {
                let dc = HDc::from_wide(wp.wide());
                match get!(c, Status.bk) {
                    0 | CLR_DEFAULT => dc.fill(c.client(), COLOR_BTNFACE),
                    rgb => dc.fill_rgb(c.client(), rgb),
                }
                LResult::TRUE
            }
            WM_SETTEXT => c.set_text(0, lp, false).into(),
            WM_GETTEXT => {
                let to = Buffer { at: lp.ptr(), max: wp.int(), ansi: false };
                let s = c.shown_part(0).and_then(|p| p.text());
                LResult::from(s.map_or(0, |s| s.put(to)) as u32)
            }
            WM_GETTEXTLENGTH => {
                let s = c.shown_part(0).and_then(|p| p.text());
                LResult::from(s.map_or(0, |s| s.units(false)) as u32)
            }
            WM_NCHITTEST => {
                let r = c.default_proc(m);
                if r == LResult::from(u32::from(HTCLIENT)) && c.on_grip(lp.point()) {
                    return Ok(LResult::from(HTBOTTOMRIGHT));
                }
                r
            }
            WM_NCLBUTTONDOWN if wp == WParam::number(HTBOTTOMRIGHT.into()) => {
                // A press on the grip sizes the toplevel (SC_SIZE from the
                // bottom right).
                let root = c.root();
                if !root.is_null() {
                    root.send(WM_SYSCOMMAND, WParam::number(0xF008), lp);
                }
                LResult::ZERO
            }
            WM_LBUTTONUP => return c.click(NM_CLICK, lp.point()),
            WM_LBUTTONDBLCLK => return c.click(NM_DBLCLK, lp.point()),
            WM_RBUTTONUP => return c.click(NM_RCLICK, lp.point()),
            WM_RBUTTONDBLCLK => return c.click(NM_RDBLCLK, lp.point()),
            SB_SETTEXTA | SB_SETTEXTW => c.set_text(wp.low(), lp, m.id == SB_SETTEXTA).into(),
            SB_GETTEXTA | SB_GETTEXTW => {
                c.get_text(wp.wide() as usize, Buffer { at: lp.ptr(), max: 0x1_0000, ansi: m.id == SB_GETTEXTA })
            }
            SB_GETTEXTLENGTHA | SB_GETTEXTLENGTHW => c.text_length(wp.wide() as usize, m.id == SB_GETTEXTLENGTHA),
            SB_SETPARTS => c.set_parts(GuestSlice::new(lp.ptr(), wp.wide() as usize)).into(),
            SB_GETPARTS => {
                let n = c.parts().len();
                if !lp.is_zero() {
                    let out = GuestSlice::new(lp.ptr(), n.min(wp.wide() as usize));
                    (0..out.len()).for_each(|k| out.set(k, c.edge(k)));
                }
                LResult::from(if c.simple() { 1 } else { n as u32 })
            }
            SB_GETBORDERS => {
                if !lp.is_zero() {
                    lp.ptr::<[i32; 3]>().write(sb::BORDERS);
                }
                (!lp.is_zero()).into()
            }
            SB_SETMINHEIGHT => {
                set!(c, Status.min_h, wp.int());
                LResult::ZERO
            }
            SB_SIMPLE => {
                c.set_simple(wp.low() & 0xFF != 0)?;
                LResult::ZERO
            }
            SB_ISSIMPLE => c.simple().into(),
            SB_GETRECT => {
                let i = wp.wide() as usize;
                let n = if c.simple() { 1 } else { c.parts().len() };
                if i >= n || lp.is_zero() {
                    return Ok(LResult::ZERO);
                }
                lp.ptr().write(to_abi(c.rect_of(i)));
                LResult::TRUE
            }
            SB_SETICON => {
                let p = c.icon_part(wp.int());
                if let Some(p) = p {
                    field!(p, Part.icon).set(HIcon::from_wide(lp.wide()));
                    c.redraw();
                }
                p.is_some().into()
            }
            SB_GETICON => {
                let icon = c.icon_part(wp.int()).map_or(HIcon::NULL, |p| field!(p, Part.icon).get());
                LResult::number(icon.wide())
            }
            SB_SETTIPTEXTA | SB_SETTIPTEXTW => {
                if let Some(p) = c.part_at(wp.uint()) {
                    field!(p, Part.tip).get().free();
                    field!(p, Part.tip).set(ItemText::copy(lp.ptr(), m.id == SB_SETTIPTEXTA));
                }
                LResult::ZERO
            }
            SB_GETTIPTEXTA | SB_GETTIPTEXTW => {
                if let Some(p) = c.part_at(wp.low().into()) {
                    let to = Buffer { at: lp.ptr(), max: wp.high().into(), ansi: m.id == SB_GETTIPTEXTA };
                    field!(p, Part.tip).get().put(to);
                }
                LResult::ZERO
            }
            CCM_SETBKCOLOR => {
                let old = match field!(c.block, Status.bk).swap(lp.uint()) {
                    0 => CLR_DEFAULT,
                    rgb => rgb,
                };
                c.redraw();
                LResult::from(old)
            }
            CCM_SETUNICODEFORMAT | CCM_GETUNICODEFORMAT => LResult::TRUE,
            WM_STYLECHANGED => c.default_proc(m),
            _ => c.default(m),
        })
    }
}
