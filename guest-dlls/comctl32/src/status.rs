//! `msctls_statusbar32` (D440): parts, their text, icons, tips and
//! owner-drawn parts, simple mode, the size grip, sizing itself to its
//! parent and the classic look.

use crate::ctl::{self, *};
use crate::imports as im;
use controls::status as sb;
use controls::theme::Rect;
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::abi::{self, CreateStructW, DrawItemStruct};
use nt_types::{Ptr, SPtr};

/// "msctls_statusbar32".
pub(crate) const CLASS: [u16; 19] =
    [109, 115, 99, 116, 108, 115, 95, 115, 116, 97, 116, 117, 115, 98, 97, 114, 51, 50, 0];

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

const SBN_SIMPLEMODECHANGE: i32 = -880;
const CLR_DEFAULT: u64 = 0xFF00_0000;

nt_types::abi_struct! {
    // Before, in slots after `S_FIRST` 4: `PARTS` + 0 (3 slots), `S_SIMPLE`
    // + 3, `S_SIMPLE_PART` + 4 (`PART` / 8 slots), `S_MINH` + 10, `S_BK` + 11,
    // `S_PLACING` + 12 and `SLOTS` + 13.
    #[layout(size = 136, no_padding)]
    /// The status bar's block (`ctl.rs`): [`ControlCommon`], then the bar's
    /// own fields in 8-byte slots as before, the simple part taking six of
    /// them. A program can reach it through the window's extra bytes, so its
    /// size stays (D688 rule 3). It is reached through `GuestPtr` projections
    /// and each field is read again where it is used (D688 rule 1):
    /// WM_DRAWITEM and the notifications go to the parent, which may send
    /// messages back or destroy the bar.
    #[repr(C)]
    struct Status {
        common: ControlCommon = 0,
        /// The parts ([`Part`]).
        parts: ItemSlots = 32,
        /// SB_SIMPLE(TRUE).
        simple: u64 = 56,
        /// The simple mode's part, in the block's own memory.
        simple_part: Part = 64,
        /// SB_SETMINHEIGHT.
        min_h: u64 = 112,
        /// CCM_SETBKCOLOR (0: the default).
        bk: u64 = 120,
        /// WM_SIZE is placing the bar.
        placing: u64 = 128,
    }
}

type Block = GuestPtr<Status>;

/// Field `$f` of block `$b`; 0 without a block (as `ctl::get`).
macro_rules! get {
    ($b:expr, $f:ident) => {{
        let b: Block = $b;
        if b.is_null() { 0 } else { field!(b, Status.$f).read() }
    }};
}

/// Set field `$f` of block `$b`; nothing without a block (as `ctl::set`).
macro_rules! set {
    ($b:expr, $f:ident, $v:expr) => {{
        let b: Block = $b;
        let v: u64 = $v;
        if !b.is_null() {
            field!(b, Status.$f).write(v);
        }
    }};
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
        /// SB_SETPARTS' right edge.
        edge: u32 = 0,
        /// The SBT_* type.
        kind: u32 = 4,
        /// A heap copy of the text ([`ctl::dup`], 0 for none), or under
        /// SBT_OWNERDRAW the program's data, which SB_GETTEXT returns as
        /// stored and WM_DRAWITEM hands back. A `u64`, not an enum: the item is
        /// `Pod`, and `kind` says which it holds.
        text: u64 = 8,
        icon: u64 = 16,
        /// A heap copy of the tip (0 for none).
        tip: u64 = 24,
        /// Never written: zero.
        _rest: [u64; 2] = 32,
    }
}

type P = GuestPtr<Part>;

fn block(h: u64) -> Block {
    Block::new(ctl::block(h))
}

/// The parts (of a block there is: an index the caller checked).
fn parts(b: Block) -> Items<Part> {
    Items::new(field!(b, Status.parts))
}

/// How many parts there are; 0 without a block.
fn count(b: Block) -> usize {
    if b.is_null() { 0 } else { parts(b).len() }
}

fn simple(b: Block) -> bool {
    get!(b, simple) != 0
}

fn simple_part(b: Block) -> P {
    field!(b, Status.simple_part)
}

/// The part SB_SETTEXT's index names: SB_SIMPLEID is the simple part.
fn part_at(b: Block, i: u32) -> Option<P> {
    if i == sb::SB_SIMPLEID {
        return Some(simple_part(b));
    }
    ((i as usize) < count(b)).then(|| parts(b).at(i as usize))
}

/// The part messages read: the simple part in simple mode.
fn shown_part(b: Block, i: usize) -> Option<P> {
    if simple(b) {
        return (i == 0 || i == sb::SB_SIMPLEID as usize).then_some(simple_part(b));
    }
    (i < count(b)).then(|| parts(b).at(i))
}

fn owner_drawn(p: P) -> bool {
    field!(p, Part.kind).read() & sb::SBT_OWNERDRAW != 0
}

fn free_part(p: P) {
    if !owner_drawn(p) {
        ctl::free_text(field!(p, Part.text).read());
    }
    ctl::free_text(field!(p, Part.tip).read());
}

fn rect_of(h: u64, b: Block, i: usize) -> Rect {
    let c = ctl::client(h);
    if simple(b) {
        return sb::part(c.width(), c.height(), 0, &|_| -1, 0);
    }
    let a = parts(b);
    sb::part(c.width(), c.height(), count(b), &|k| field!(a.at(k), Part.edge).read() as i32, i)
}

fn height(h: u64, b: Block) -> i32 {
    sb::height(ctl::font_height(h, ctl::font(b.addr())), get!(b, min_h) as i32)
}

/// WM_SIZE: the bar goes to the bottom of its parent's client (the top
/// with CCS_TOP), as wide as it, as high as its font and minimum ask;
/// CCS_NOPARENTALIGN keeps its place and width, CCS_NORESIZE its size.
fn place(h: u64, b: Block) {
    let style = ctl::style(h);
    if style & 0x4 != 0 {
        return;
    }
    let parent = im::GetParent(h);
    let ch = height(h, b);
    let mut r = [0i32, 0, 0, ch];
    im::AdjustWindowRectEx(ptr::addr_of(&mut r), style, 0, im::GetWindowLongW(h, GWL_EXSTYLE));
    let wh = r[3] - r[1];
    if style & 0x8 != 0 || parent == 0 {
        let mut w = [0i32; 4];
        im::GetWindowRect(h, ptr::addr_of(&mut w));
        im::SetWindowPos(h, 0, 0, 0, w[2] - w[0], wh, 0x2 | 0x4 | 0x10);
        return;
    }
    let pc = ctl::client(parent);
    let y = if style & 3 == 1 { 0 } else { pc.b - wh };
    im::SetWindowPos(h, 0, 0, y, pc.width(), wh, 0x4 | 0x10);
}

fn set_text(h: u64, b: Block, wp: u64, lp: u64, ansi: bool) -> u64 {
    let i = (wp & 0xFF) as u32;
    let kind = (wp & 0xFF00) as u32;
    let Some(p) = part_at(b, i) else { return 0 };
    free_part(p);
    field!(p, Part.kind).write(kind);
    if kind & sb::SBT_OWNERDRAW != 0 {
        field!(p, Part.text).write(lp);
    } else {
        field!(p, Part.text).write(ctl::dup(lp, ansi));
    }
    field!(p, Part.tip).write(0);
    if i == sb::SB_SIMPLEID || !simple(b) {
        let r = if i == sb::SB_SIMPLEID { ctl::client(h) } else { rect_of(h, b, i as usize) };
        ctl::redraw_rect(h, r);
    }
    1
}

/// SB_GETTEXT's answer: the length and type, or an owner-drawn part's data
/// (Learn).
fn get_text(b: Block, wp: u64, lp: u64, ansi: bool) -> u64 {
    let Some(p) = shown_part(b, wp as usize) else { return 0 };
    if owner_drawn(p) {
        return field!(p, Part.text).read();
    }
    let s = field!(p, Part.text).read();
    let n = if lp != 0 { ctl::put(lp, 0x1_0000, s, ansi) } else { ctl::len(s) };
    let n = if ansi && lp == 0 {
        im::WideCharToMultiByte(0, 0, s, ctl::len(s) as i32, 0, 0, 0, 0).max(0) as usize
    } else {
        n
    };
    (n.min(0xFFFF) as u64) | (u64::from(field!(p, Part.kind).read() & 0xFF00) << 16)
}

fn text_length(b: Block, wp: u64, ansi: bool) -> u64 {
    let Some(p) = shown_part(b, wp as usize) else { return 0 };
    if owner_drawn(p) {
        return u64::from(field!(p, Part.kind).read() & 0xFF00) << 16;
    }
    let s = field!(p, Part.text).read();
    let n = if ansi {
        im::WideCharToMultiByte(0, 0, s, ctl::len(s) as i32, 0, 0, 0, 0).max(0) as usize
    } else {
        ctl::len(s)
    };
    (n.min(0xFFFF) as u64) | (u64::from(field!(p, Part.kind).read() & 0xFF00) << 16)
}

fn set_parts(h: u64, b: Block, n: usize, edges: u64) -> u64 {
    if n == 0 || n > sb::MAX_PARTS || edges == 0 {
        return 0;
    }
    let a = parts(b);
    while a.len() > n {
        free_part(a.at(a.len() - 1));
        a.remove(a.len() - 1);
    }
    while a.len() < n {
        if a.insert(a.len()).is_none() {
            return 0;
        }
    }
    // The program's int array of `n` right edges.
    let edges = GuestSlice::new(GuestPtr::<u32>::new(edges), n);
    for k in 0..n {
        field!(a.at(k), Part.edge).write(edges.get(k));
    }
    ctl::redraw(h);
    1
}

// ------------------------------------------------------------ drawing

fn draw_part(h: u64, b: Block, hdc: u64, p: P, r: Rect, i: u32) {
    let kind = field!(p, Part.kind).read();
    if kind & sb::SBT_NOBORDERS == 0 {
        ctl::edge(hdc, r, if kind & sb::SBT_POPOUT != 0 { 0x4 } else { BDR_SUNKENOUTER }, BF_RECT);
    }
    let inner = Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 };
    if kind & sb::SBT_OWNERDRAW != 0 {
        // DRAWITEMSTRUCT: the part's index, the bar, its rectangle inside
        // the border, the 32 bits of data (Learn, "Owner-Drawn Status
        // Bars"); CtlType and itemState 0 and every hole zero, as the
        // zeroed buffer before had them.
        let id = im::GetDlgCtrlID(h) as u32;
        let mut dis = DrawItemStruct {
            ctl_id: id,
            item_id: i,
            // ODA_DRAWENTIRE.
            item_action: 1,
            hwnd_item: nt_types::narrow(h),
            hdc: nt_types::narrow(hdc),
            rc_item: abi::Rect { left: inner.l, top: inner.t, right: inner.r, bottom: inner.b },
            item_data: nt_types::narrow(field!(p, Part.text).read()),
            ..DrawItemStruct::default()
        };
        let parent = common(b.addr(), cc::parent);
        if parent != 0 {
            im::SendMessageW(parent, WM_DRAWITEM, u64::from(id), GuestPtr::of(&mut dis).addr());
        }
        return;
    }
    let mut x = inner.l + sb::TEXT_MARGIN - 1;
    let icon = field!(p, Part.icon).read();
    if icon != 0 {
        let s = im::GetSystemMetrics(49).max(16);
        im::DrawIconEx(hdc, x, inner.t + (inner.height() - s) / 2, icon, s, s, 0, 0, 3);
        x += s + 2;
    }
    let s = field!(p, Part.text).read();
    let n = ctl::len(s);
    if n == 0 {
        return;
    }
    let text = Rect { l: x, t: inner.t, r: inner.r - sb::TEXT_MARGIN + 1, b: inner.b };
    // The part's own heap copy (not owner-drawn here), only read: its
    // units copied out one by one as the runs are found.
    let units = GuestSlice::new(GuestPtr::<u16>::new(s), n);
    let runs = sb::runs(units.iter(), kind & sb::SBT_NOTABPARSING == 0);
    let color = im::GetSysColor(COLOR_BTNTEXT);
    for (k, (a, z)) in runs.into_iter().enumerate() {
        let align = [0, DT_CENTER, DT_RIGHT][k];
        ctl::text(
            hdc,
            text,
            units.ptr().add(a).addr(),
            z - a,
            align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            color,
        );
    }
}

/// The size grip's diagonal lines at the bottom right.
fn draw_grip(hdc: u64, c: Rect) {
    let g = sb::grip(c.height()).min(16);
    let (r, bt) = (c.r - 1, c.b - 1);
    let mut k = 3;
    while k < g {
        ctl::line(hdc, r - k, bt, r + 1, bt - k - 1, COLOR_BTNHIGHLIGHT);
        ctl::line(hdc, r - k + 1, bt, r + 1, bt - k, COLOR_BTNSHADOW);
        ctl::line(hdc, r - k + 2, bt, r + 1, bt - k + 1, COLOR_BTNSHADOW);
        k += 4;
    }
}

fn background(b: Block) -> Option<u32> {
    let v = get!(b, bk);
    (v != 0 && v != CLR_DEFAULT).then_some(v as u32)
}

fn paint(h: u64, b: Block, hdc: u64) {
    let c = ctl::client(h);
    let old = im::SelectObject(hdc, ctl::font(b.addr()));
    if simple(b) {
        draw_part(h, b, hdc, simple_part(b), rect_of(h, b, 0), sb::SB_SIMPLEID);
    } else {
        // The count as the loop starts, each part's place read again
        // after the one before was drawn (WM_DRAWITEM went to the parent).
        let a = parts(b);
        for i in 0..count(b) {
            draw_part(h, b, hdc, a.at(i), rect_of(h, b, i), i as u32);
        }
    }
    if ctl::style(h) & sb::SBARS_SIZEGRIP != 0 {
        draw_grip(hdc, c);
    }
    im::SelectObject(hdc, old);
}

fn click(h: u64, b: Block, code: i32, lp: u64) {
    let (x, y) = ctl::point(lp);
    let c = ctl::client(h);
    let i = if simple(b) {
        Some(sb::SB_SIMPLEID as usize)
    } else {
        let a = parts(b);
        sb::part_at(c.width(), c.height(), count(b), &|k| field!(a.at(k), Part.edge).read() as i32, x)
    };
    let i = i.map_or(u64::MAX, |i| i as u64);
    ctl::notify_mouse(h, code, i, 0, (x, y), 0);
}

pub(crate) fn register() -> bool {
    let p = proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    ctl::register_class(&CLASS, 0x8, p as usize as u64, 32512, 0)
}

extern "system" fn proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let b = block(h);
    match m {
        WM_NCCREATE => {
            if !ctl::create_block(h, lp, (size_of::<Status>() / 8) as u64) {
                return 0;
            }
            let b = block(h);
            // One part across the bar, its text the window name.
            if let Some(p) = parts(b).insert(0) {
                field!(p, Part.edge).write(u32::MAX);
                let name = field!(GuestPtr::<CreateStructW>::new(lp), CreateStructW.name).read();
                field!(p, Part.text).write(ctl::dup(nt_types::wide(name), false));
            }
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_CREATE => {
            place(h, b);
            0
        }
        WM_DESTROY => {
            let a = parts(b);
            for i in 0..count(b) {
                free_part(a.at(i));
            }
            if !b.is_null() {
                a.clear();
            }
            free_part(simple_part(b));
            0
        }
        WM_NCDESTROY => {
            let r = im::DefWindowProcW(h, m, wp, lp);
            ctl::destroy_block(h);
            r
        }
        WM_SIZE => {
            // The parent's WM_SIZE handed on (or the bar's own): fit it
            // again; the WM_SIZE that fitting sends is not.
            if get!(b, placing) == 0 {
                set!(b, placing, 1);
                place(h, b);
                set!(b, placing, 0);
            }
            ctl::redraw(h);
            0
        }
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, b, hdc)),
        WM_ERASEBKGND => {
            match background(b) {
                Some(c) => ctl::fill_rgb(wp, ctl::client(h), c),
                None => ctl::fill(wp, ctl::client(h), COLOR_BTNFACE),
            }
            1
        }
        WM_SETFONT => {
            set_common(b.addr(), cc::font, wp);
            if lp & 0xFFFF != 0 {
                ctl::redraw(h);
            }
            0
        }
        WM_GETFONT => common(b.addr(), cc::font),
        WM_SETTEXT => set_text(h, b, 0, lp, false),
        WM_GETTEXT => match shown_part(b, 0) {
            Some(p) if !owner_drawn(p) => ctl::put(lp, wp as i32, field!(p, Part.text).read(), false) as u64,
            _ => 0,
        },
        WM_GETTEXTLENGTH => match shown_part(b, 0) {
            Some(p) if !owner_drawn(p) => ctl::len(field!(p, Part.text).read()) as u64,
            _ => 0,
        },
        WM_NCHITTEST => {
            let r = im::DefWindowProcW(h, m, wp, lp);
            if ctl::style(h) & sb::SBARS_SIZEGRIP != 0 && r == 1 {
                let mut pt = [ctl::point(lp).0, ctl::point(lp).1];
                im::ScreenToClient(h, ptr::addr_of(&mut pt));
                let c = ctl::client(h);
                let root = im::GetAncestor(h, 2);
                // HTBOTTOMRIGHT on the grip of a parent that is not
                // maximized.
                if sb::on_grip(c.width(), c.height(), pt[0], pt[1])
                    && root != 0
                    && im::GetWindowLongW(root, GWL_STYLE) & 0x0100_0000 == 0
                {
                    return 17;
                }
            }
            r
        }
        0xA1 if wp == 17 => {
            // A press on the grip sizes the toplevel (SC_SIZE from the
            // bottom right).
            let root = im::GetAncestor(h, 2);
            if root != 0 {
                im::SendMessageW(root, 0x112, 0xF008, lp);
            }
            0
        }
        WM_LBUTTONUP => {
            click(h, b, NM_CLICK, lp);
            0
        }
        WM_LBUTTONDBLCLK => {
            click(h, b, NM_DBLCLK, lp);
            0
        }
        WM_RBUTTONUP => {
            click(h, b, NM_RCLICK, lp);
            0
        }
        WM_RBUTTONDBLCLK => {
            click(h, b, NM_RDBLCLK, lp);
            0
        }
        WM_NOTIFYFORMAT => ctl::notify_format(h, b.addr(), lp),
        SB_SETTEXTA | SB_SETTEXTW => set_text(h, b, wp, lp, m == SB_SETTEXTA),
        SB_GETTEXTA | SB_GETTEXTW => get_text(b, wp, lp, m == SB_GETTEXTA),
        SB_GETTEXTLENGTHA | SB_GETTEXTLENGTHW => text_length(b, wp, m == SB_GETTEXTLENGTHA),
        SB_SETPARTS => set_parts(h, b, wp as usize, lp),
        SB_GETPARTS => {
            let a = parts(b);
            if lp != 0 {
                // The program's int array of `wp` right edges.
                let n = count(b).min(wp as usize);
                let out = GuestSlice::new(GuestPtr::<u32>::new(lp), n);
                for k in 0..n {
                    out.set(k, field!(a.at(k), Part.edge).read());
                }
            }
            if simple(b) { 1 } else { count(b) as u64 }
        }
        SB_GETBORDERS => {
            if lp == 0 {
                return 0;
            }
            // The program's int[3].
            let out = GuestSlice::new(GuestPtr::<u32>::new(lp), sb::BORDERS.len());
            for (k, v) in sb::BORDERS.iter().enumerate() {
                out.set(k, *v as u32);
            }
            1
        }
        SB_SETMINHEIGHT => {
            set!(b, min_h, wp & 0xFFFF_FFFF);
            0
        }
        SB_SIMPLE => {
            let on = wp & 0xFF != 0;
            if on != simple(b) {
                set!(b, simple, u64::from(on));
                ctl::redraw(h);
                ctl::notify_code(h, SBN_SIMPLEMODECHANGE);
            }
            0
        }
        SB_ISSIMPLE => u64::from(simple(b)),
        SB_GETRECT => {
            let i = wp as usize;
            let n = if simple(b) { 1 } else { count(b) };
            if i >= n || lp == 0 {
                return 0;
            }
            ctl::write_rect(lp, rect_of(h, b, i));
            1
        }
        SB_SETICON => {
            let p = if wp as i32 == -1 { Some(simple_part(b)) } else { part_at(b, wp as u32) };
            match p {
                Some(p) => {
                    field!(p, Part.icon).write(lp);
                    ctl::redraw(h);
                    1
                }
                None => 0,
            }
        }
        SB_GETICON => {
            let p = if wp as i32 == -1 { Some(simple_part(b)) } else { part_at(b, wp as u32) };
            p.map_or(0, |p| field!(p, Part.icon).read())
        }
        SB_SETTIPTEXTA | SB_SETTIPTEXTW => {
            if let Some(p) = part_at(b, wp as u32) {
                ctl::free_text(field!(p, Part.tip).read());
                field!(p, Part.tip).write(ctl::dup(lp, m == SB_SETTIPTEXTA));
            }
            0
        }
        SB_GETTIPTEXTA | SB_GETTIPTEXTW => {
            let (i, n) = (wp as u16 as u32, (wp >> 16) as u16 as i32);
            if let Some(p) = part_at(b, i) {
                ctl::put(lp, n, field!(p, Part.tip).read(), m == SB_GETTIPTEXTA);
            }
            0
        }
        CCM_SETBKCOLOR => {
            let old = match get!(b, bk) {
                0 => CLR_DEFAULT,
                v => v,
            };
            set!(b, bk, lp & 0xFFFF_FFFF);
            ctl::redraw(h);
            old
        }
        CCM_SETUNICODEFORMAT | CCM_GETUNICODEFORMAT => 1,
        CCM_GETVERSION => {
            if crate::v6() {
                6
            } else {
                5
            }
        }
        CCM_SETWINDOWTHEME => 0,
        _ => im::DefWindowProcW(h, m, wp, lp),
    }
}
