//! `ReBarWindow32` (D440): bands holding child windows, their rows and
//! sizes, headers, background bitmaps, chevrons, the rebar's height and
//! its notifications, and the classic look.
//!
//! A band's child window becomes the rebar's child, and the rebar hands
//! its children's WM_NOTIFY and WM_COMMAND on to its own parent (as
//! Windows' rebar does: a toolbar in a band reports to the rebar's
//! parent).

use crate::ctl::{self, *};
use crate::imagelist as il;
use crate::imports as im;
use controls::rebar::{self as rl, Metrics};
use controls::theme::Rect;
use core::mem::offset_of;
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{self, NmCustomDraw, NmRebar, NmRebarChevron, RbHitTestInfo, RebarBandInfoW, RebarInfo};
use nt_types::{Ptr, SPtr};

/// "ReBarWindow32".
pub(crate) const CLASS: [u16; 14] = [82, 101, 66, 97, 114, 87, 105, 110, 100, 111, 119, 51, 50, 0];

const RB_INSERTBANDA: u32 = 0x401;
const RB_DELETEBAND: u32 = 0x402;
const RB_GETBARINFO: u32 = 0x403;
const RB_SETBARINFO: u32 = 0x404;
const RB_SETBANDINFOA: u32 = 0x406;
const RB_SETPARENT: u32 = 0x407;
const RB_HITTEST: u32 = 0x408;
const RB_GETRECT: u32 = 0x409;
const RB_INSERTBANDW: u32 = 0x40A;
const RB_SETBANDINFOW: u32 = 0x40B;
const RB_GETBANDCOUNT: u32 = 0x40C;
const RB_GETROWCOUNT: u32 = 0x40D;
const RB_GETROWHEIGHT: u32 = 0x40E;
const RB_IDTOINDEX: u32 = 0x410;
const RB_GETTOOLTIPS: u32 = 0x411;
const RB_SETTOOLTIPS: u32 = 0x412;
const RB_SETBKCOLOR: u32 = 0x413;
const RB_GETBKCOLOR: u32 = 0x414;
const RB_SETTEXTCOLOR: u32 = 0x415;
const RB_GETTEXTCOLOR: u32 = 0x416;
const RB_SIZETORECT: u32 = 0x417;
const RB_BEGINDRAG: u32 = 0x418;
const RB_ENDDRAG: u32 = 0x419;
const RB_DRAGMOVE: u32 = 0x41A;
const RB_GETBARHEIGHT: u32 = 0x41B;
const RB_GETBANDINFOW: u32 = 0x41C;
const RB_GETBANDINFOA: u32 = 0x41D;
const RB_MINIMIZEBAND: u32 = 0x41E;
const RB_MAXIMIZEBAND: u32 = 0x41F;
const RB_GETBANDBORDERS: u32 = 0x422;
const RB_SHOWBAND: u32 = 0x423;
const RB_SETPALETTE: u32 = 0x425;
const RB_GETPALETTE: u32 = 0x426;
const RB_MOVEBAND: u32 = 0x427;
const RB_GETBANDMARGINS: u32 = 0x428;
const RB_SETEXTENDEDSTYLE: u32 = 0x429;
const RB_GETEXTENDEDSTYLE: u32 = 0x42A;
const RB_PUSHCHEVRON: u32 = 0x42B;
const RB_SETBANDWIDTH: u32 = 0x42C;

const RBN_HEIGHTCHANGE: i32 = -831;
const RBN_DELETINGBAND: i32 = -837;
const RBN_DELETEDBAND: i32 = -838;
const RBN_CHEVRONPUSHED: i32 = -841;

const RBBIM_STYLE: u32 = 0x1;
const RBBIM_COLORS: u32 = 0x2;
const RBBIM_TEXT: u32 = 0x4;
const RBBIM_IMAGE: u32 = 0x8;
const RBBIM_CHILD: u32 = 0x10;
const RBBIM_CHILDSIZE: u32 = 0x20;
const RBBIM_SIZE: u32 = 0x40;
const RBBIM_BACKGROUND: u32 = 0x80;
const RBBIM_ID: u32 = 0x100;
const RBBIM_IDEALSIZE: u32 = 0x200;
const RBBIM_LPARAM: u32 = 0x400;
const RBBIM_HEADERSIZE: u32 = 0x800;
const RBBIM_CHEVRONLOCATION: u32 = 0x1000;
const RBBIM_CHEVRONSTATE: u32 = 0x2000;

/// NMREBAR's `dwMask` bits (`commctrl.h`).
const RBNM_ID: u32 = 0x1;
const RBNM_STYLE: u32 = 0x2;
const RBNM_LPARAM: u32 = 0x4;

const RBHT_NOWHERE: u32 = 1;
const RBHT_CAPTION: u32 = 2;
const RBHT_CLIENT: u32 = 3;
const RBHT_GRABBER: u32 = 4;
const RBHT_CHEVRON: u32 = 8;

const STATE_SYSTEM_PRESSED: u32 = 0x8;
const STATE_SYSTEM_HOTTRACKED: u32 = 0x80;
const CLR_NONE: u64 = 0xFFFF_FFFF;
const CLR_DEFAULT: u64 = 0xFF00_0000;

nt_types::abi_struct! {
    // Before, in slots after `S_FIRST` 4: `BANDS` + 0 (3 slots), `S_HIML` +
    // 3, `S_BK` + 4, `S_FG` + 5, `S_HEIGHT` + 6, `S_ROWS` + 7, `S_TIP` + 8,
    // `S_EXSTYLE` + 9, `S_PALETTE` + 10, `S_HOT` + 11, `S_SIZING` + 12 and
    // `SLOTS` + 13.
    #[layout(size = 136, no_padding)]
    /// The rebar's block (`ctl.rs`): [`ControlCommon`], then the rebar's own
    /// fields in 8-byte slots as before. A program can reach it through the
    /// window's extra bytes, so its size stays (D688 rule 3). It is reached
    /// through `GuestPtr` projections and each field is read again where it is
    /// used (D688 rule 1): RBN_* and NM_CUSTOMDRAW go to the parent, and the
    /// bands' children get messages when they are moved, shown or hidden; the
    /// program may send messages back or destroy the rebar while they run.
    #[repr(C)]
    struct Rebar {
        common: ControlCommon = 0,
        /// The bands ([`Band`]).
        bands: ItemSlots = 32,
        himl: u64 = 56,
        /// Colours with bit 32 set when set.
        bk: u64 = 64,
        fg: u64 = 72,
        height: u64 = 80,
        rows: u64 = 88,
        tip: u64 = 96,
        ex_style: u64 = 104,
        palette: u64 = 112,
        /// The band whose chevron is hot, index + 1.
        hot: u64 = 120,
        sizing: u64 = 128,
    }
}

type Block = GuestPtr<Rebar>;

/// Field `$f` of block `$b`; 0 without a block (as the slot reads were).
macro_rules! get {
    ($b:expr, $f:ident) => {{
        let b: Block = $b;
        if b.is_null() { 0 } else { field!(b, Rebar.$f).read() }
    }};
}

/// Set field `$f` of block `$b`; nothing without a block (as the slot
/// writes were).
macro_rules! set {
    ($b:expr, $f:ident, $v:expr) => {{
        let b: Block = $b;
        let v: u64 = $v;
        if !b.is_null() {
            field!(b, Rebar.$f).write(v);
        }
    }};
}

/// Field `f` (a projection of block `b`, chosen at run time); 0 without a
/// block, as [`get!`].
fn get_at(b: Block, f: GuestPtr<u64>) -> u64 {
    if b.is_null() { 0 } else { f.read() }
}

/// Set field `f` of block `b`; nothing without a block, as [`set!`].
fn set_at(b: Block, f: GuestPtr<u64>, v: u64) {
    if !b.is_null() {
        f.write(v);
    }
}

nt_types::abi_struct! {
    // Before: `D_STYLE` 0, `D_FORE` 4, `D_BACK` 8, `D_FLAGS` 12, `D_TEXT` 16,
    // `D_IMAGE` 24, `D_CHILD` 32, `D_MINCX` 40, `D_MINCY` 44, `D_CX` 48,
    // `D_CY` 52, `D_MAXCY` 56, `D_INTEGRAL` 60, `D_IDEAL` 64, `D_HEADER` 68,
    // `D_BITMAP` 72, `D_ID` 80, `D_CHEVSTATE` 84, `D_LPARAM` 88, `D_RECT` 96,
    // `D_CHILDRECT` 112, `D_CHEVRON` 128, `D_HASCHEV` 144 and `BAND` 152.
    #[layout(size = 152, no_padding)]
    /// A band (152 bytes): an item of the bands' items block, which is
    /// comctl32's own.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Band {
        /// fStyle (`RBBS_*`).
        style: u32 = 0,
        /// clrFore.
        fore: u32 = 4,
        /// clrBack.
        back: u32 = 8,
        /// Our flags: bit 0 the colours were set, bit 1 cxHeader was set.
        flags: u32 = 12,
        /// The band's text (a copy, [`ctl::dup`]).
        text: u64 = 16,
        /// iImage.
        image: i32 = 24,
        /// Never written: zero.
        _pad0: u32 = 28,
        /// hwndChild.
        child: u64 = 32,
        min_cx: u32 = 40,
        min_cy: u32 = 44,
        cx: u32 = 48,
        /// cyChild.
        cy: u32 = 52,
        max_cy: u32 = 56,
        integral: u32 = 60,
        /// cxIdeal.
        ideal: u32 = 64,
        /// cxHeader as set (flags bit 1).
        header: u32 = 68,
        /// hbmBack.
        bitmap: u64 = 72,
        /// wID.
        id: u32 = 80,
        /// uChevronState.
        chev_state: u32 = 84,
        lparam: u64 = 88,
        /// The band's place, its child's and its chevron's (when `has_chev`).
        rect: abi::Rect = 96,
        child_rect: abi::Rect = 112,
        chevron: abi::Rect = 128,
        has_chev: u32 = 144,
        /// Never written: zero.
        _pad1: u32 = 148,
    }
}

type At = GuestPtr<Band>;

/// REBARBANDINFO in the program's memory.
type Info = GuestPtr<RebarBandInfoW>;

fn block(h: u64) -> Block {
    Block::new(ctl::block(h))
}

/// The bands (of a block there is: an index the caller checked).
fn bands(b: Block) -> Items<Band> {
    Items::new(field!(b, Rebar.bands))
}

/// How many bands there are; 0 without a block.
fn count(b: Block) -> usize {
    if b.is_null() { 0 } else { bands(b).len() }
}

fn style(at: At) -> u32 {
    field!(at, Band.style).read()
}

fn rect(p: GuestPtr<abi::Rect>) -> Rect {
    ctl::read_rect(p.addr())
}

fn set_rect(p: GuestPtr<abi::Rect>, r: Rect) {
    ctl::write_rect(p.addr(), r);
}

/// The band's header text and image width.
fn header_width(h: u64, b: Block, at: At) -> i32 {
    if field!(at, Band.flags).read() & 2 != 0 {
        return field!(at, Band.header).read() as i32;
    }
    let s = field!(at, Band.text).read();
    let mut w = 0;
    if ctl::len(s) > 0 {
        w += ctl::extent(h, ctl::font(b.addr()), s, ctl::len(s)).0;
    }
    let img = field!(at, Band.image).read();
    let himl = get!(b, himl);
    if img >= 0 && himl != 0 {
        let (mut cx, mut cy) = (0i32, 0i32);
        il::ImageList_GetIconSize(
            nt_types::narrow(himl),
            nt_types::narrow(ptr::addr_of(&mut cx)),
            nt_types::narrow(ptr::addr_of(&mut cy)),
        );
        w += cx + if w > 0 { 2 } else { 0 };
    }
    w
}

fn band_of(h: u64, b: Block, i: usize) -> rl::Band {
    let at = bands(b).at(i);
    rl::Band {
        style: style(at),
        cx: field!(at, Band.cx).read() as i32,
        min_cx: field!(at, Band.min_cx).read() as i32,
        min_cy: field!(at, Band.min_cy).read() as i32,
        max_cy: field!(at, Band.max_cy).read() as i32,
        cy: field!(at, Band.cy).read() as i32,
        ideal: field!(at, Band.ideal).read() as i32,
        header: header_width(h, b, at),
        has_child: field!(at, Band.child).read() != 0,
    }
}

fn metrics(h: u64, b: Block) -> Metrics {
    let a = bands(b);
    let shown = (0..count(b)).filter(|&i| style(a.at(i)) & rl::RBBS_HIDDEN == 0).count();
    Metrics { width: ctl::client(h).width(), style: ctl::style(h), shown }
}

/// Lay the bands out, move their children, and fit the rebar's height
/// (RBN_HEIGHTCHANGE when it changed).
fn relayout(h: u64, b: Block) {
    let m = metrics(h, b);
    let a = bands(b);
    for i in 0..count(b) {
        field!(a.at(i), Band.has_chev).write(0);
    }
    let (height, rows) = rl::layout(&m, count(b), &|i| band_of(h, b, i), &mut |i, p| {
        let at = a.at(i);
        set_rect(field!(at, Band.rect), p.band);
        set_rect(field!(at, Band.child_rect), p.child);
        if let Some(c) = p.chevron {
            set_rect(field!(at, Band.chevron), c);
            field!(at, Band.has_chev).write(1);
        }
    });
    set!(b, rows, u64::from(rows));
    // The count as the loop starts, each band's place read again after the
    // child before was moved (it got messages), as before.
    for i in 0..count(b) {
        let at = a.at(i);
        let child = field!(at, Band.child).read();
        if child == 0 {
            continue;
        }
        if style(at) & rl::RBBS_HIDDEN != 0 {
            im::ShowWindow(child, 0);
            continue;
        }
        let r = rect(field!(at, Band.child_rect));
        // SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW.
        im::SetWindowPos(child, 0, r.l, r.t, r.width().max(0), r.height().max(0), 0x4 | 0x10 | 0x40);
    }
    let old = get!(b, height) as i32;
    set!(b, height, height as u64);
    if old != height && get!(b, sizing) == 0 {
        set!(b, sizing, 1);
        fit(h, b, height);
        set!(b, sizing, 0);
        ctl::notify_code(h, RBN_HEIGHTCHANGE);
    }
    ctl::redraw(h);
}

/// The rebar takes its bands' height: at its place with
/// CCS_NOPARENTALIGN, else at the parent's top (or bottom) across it;
/// CCS_NORESIZE keeps its size.
fn fit(h: u64, b: Block, height: i32) {
    let style = ctl::style(h);
    if style & 0x4 != 0 {
        return;
    }
    let mut r = [0i32, 0, 0, height];
    im::AdjustWindowRectEx(ptr::addr_of(&mut r), style, 0, im::GetWindowLongW(h, GWL_EXSTYLE));
    let wh = r[3] - r[1];
    let parent = im::GetParent(h);
    if style & 0x8 != 0 || parent == 0 {
        let mut w = [0i32; 4];
        im::GetWindowRect(h, ptr::addr_of(&mut w));
        im::SetWindowPos(h, 0, 0, 0, w[2] - w[0], wh, 0x2 | 0x4 | 0x10);
    } else {
        let pc = ctl::client(parent);
        let y = if style & 3 == 3 { pc.b - wh } else { 0 };
        im::SetWindowPos(h, 0, 0, y, pc.width(), wh, 0x4 | 0x10);
    }
    let _ = b;
}

/// The bytes of a `REBARBANDINFOW` up to the end of a 4-byte field (or the
/// chevron's rectangle): the `cbSize` a program must give to have it read.
macro_rules! ends {
    (rc_chevron_location) => {
        offset_of!(RebarBandInfoW, chevron_state) as u32
    };
    (lparam) => {
        offset_of!(RebarBandInfoW, cx_header) as u32
    };
    ($field:ident) => {
        offset_of!(RebarBandInfoW, $field) as u32 + 4
    };
}

/// REBARBANDINFO's fields under its mask into band `i` (fields past
/// cbSize are not read).
fn set_band(h: u64, b: Block, i: usize, p: u64, ansi: bool) {
    let p = Info::new(p);
    let size = field!(p, RebarBandInfoW.cb_size).read();
    let mask = field!(p, RebarBandInfoW.mask).read();
    let has = |end: u32| size >= end;
    let mut at = bands(b).at(i);
    if mask & RBBIM_STYLE != 0 {
        field!(at, Band.style).write(field!(p, RebarBandInfoW.style).read());
    }
    if mask & RBBIM_COLORS != 0 {
        field!(at, Band.fore).write(field!(p, RebarBandInfoW.clr_fore).read());
        field!(at, Band.back).write(field!(p, RebarBandInfoW.clr_back).read());
        let flags = field!(at, Band.flags);
        flags.write(flags.read() | 1);
    }
    if mask & RBBIM_TEXT != 0 {
        let text = field!(at, Band.text);
        ctl::free_text(text.read());
        text.write(ctl::dup(nt_types::wide(field!(p, RebarBandInfoW.text).read()), ansi));
    }
    if mask & RBBIM_IMAGE != 0 {
        field!(at, Band.image).write(field!(p, RebarBandInfoW.image).read());
    }
    if mask & RBBIM_CHILD != 0 {
        let old = field!(at, Band.child).read();
        let child = field!(p, RebarBandInfoW.hwnd_child).read();
        if old != 0 && old != nt_types::wide(child) {
            im::ShowWindow(old, 0);
        }
        // The band found again by its index after each call that sends the
        // child messages: the program may have moved or removed bands
        // meanwhile (before, the address from before them was written).
        if i >= count(b) {
            return;
        }
        field!(bands(b).at(i), Band.child).write(nt_types::wide(child));
        if child != 0 && im::GetParent(nt_types::wide(child)) != h {
            im::SetParent(nt_types::wide(child), h);
        }
        if i >= count(b) {
            return;
        }
        at = bands(b).at(i);
    }
    if mask & RBBIM_CHILDSIZE != 0 {
        field!(at, Band.min_cx).write(field!(p, RebarBandInfoW.cx_min_child).read());
        field!(at, Band.min_cy).write(field!(p, RebarBandInfoW.cy_min_child).read());
        if has(ends!(cy_integral)) {
            field!(at, Band.cy).write(field!(p, RebarBandInfoW.cy_child).read());
            field!(at, Band.max_cy).write(field!(p, RebarBandInfoW.cy_max_child).read());
            field!(at, Band.integral).write(field!(p, RebarBandInfoW.cy_integral).read());
        }
    }
    if mask & RBBIM_SIZE != 0 {
        field!(at, Band.cx).write(field!(p, RebarBandInfoW.cx).read());
    }
    if mask & RBBIM_BACKGROUND != 0 {
        field!(at, Band.bitmap).write(nt_types::wide(field!(p, RebarBandInfoW.hbm_back).read()));
    }
    if mask & RBBIM_ID != 0 {
        field!(at, Band.id).write(field!(p, RebarBandInfoW.id).read());
    }
    if mask & RBBIM_IDEALSIZE != 0 && has(ends!(cx_ideal)) {
        field!(at, Band.ideal).write(field!(p, RebarBandInfoW.cx_ideal).read());
    }
    if mask & RBBIM_LPARAM != 0 && has(ends!(lparam)) {
        field!(at, Band.lparam).write(nt_types::wide(field!(p, RebarBandInfoW.lparam).read()));
    }
    if mask & RBBIM_HEADERSIZE != 0 && has(ends!(cx_header)) {
        field!(at, Band.header).write(field!(p, RebarBandInfoW.cx_header).read());
        let flags = field!(at, Band.flags);
        flags.write(flags.read() | 2);
    }
}

/// Band `i`'s fields under REBARBANDINFO's mask, each a field store
/// (fields past cbSize are not written).
fn get_band(h: u64, b: Block, i: usize, p: u64, ansi: bool) {
    let p = Info::new(p);
    let at = bands(b).at(i);
    let size = field!(p, RebarBandInfoW.cb_size).read();
    let mask = field!(p, RebarBandInfoW.mask).read();
    let has = |end: u32| size >= end;
    if mask & RBBIM_STYLE != 0 {
        field!(p, RebarBandInfoW.style).write(style(at));
    }
    if mask & RBBIM_COLORS != 0 {
        let set_c = field!(at, Band.flags).read() & 1 != 0;
        let fore = if set_c { field!(at, Band.fore).read() } else { im::GetSysColor(COLOR_BTNTEXT) };
        field!(p, RebarBandInfoW.clr_fore).write(fore);
        let back = if set_c { field!(at, Band.back).read() } else { im::GetSysColor(COLOR_BTNFACE) };
        field!(p, RebarBandInfoW.clr_back).write(back);
    }
    if mask & RBBIM_TEXT != 0 {
        let (dst, max) = (field!(p, RebarBandInfoW.text).read(), field!(p, RebarBandInfoW.cch).read() as i32);
        ctl::put(nt_types::wide(dst), max, field!(at, Band.text).read(), ansi);
    }
    if mask & RBBIM_IMAGE != 0 {
        field!(p, RebarBandInfoW.image).write(field!(at, Band.image).read());
    }
    if mask & RBBIM_CHILD != 0 {
        field!(p, RebarBandInfoW.hwnd_child).write(nt_types::narrow(field!(at, Band.child).read()));
    }
    if mask & RBBIM_CHILDSIZE != 0 {
        field!(p, RebarBandInfoW.cx_min_child).write(field!(at, Band.min_cx).read());
        field!(p, RebarBandInfoW.cy_min_child).write(field!(at, Band.min_cy).read());
        if has(ends!(cy_integral)) {
            field!(p, RebarBandInfoW.cy_child).write(field!(at, Band.cy).read());
            field!(p, RebarBandInfoW.cy_max_child).write(field!(at, Band.max_cy).read());
            field!(p, RebarBandInfoW.cy_integral).write(field!(at, Band.integral).read());
        }
    }
    if mask & RBBIM_SIZE != 0 {
        let r = rect(field!(at, Band.rect));
        let cx = if r.is_empty() { field!(at, Band.cx).read() } else { r.width() as u32 };
        field!(p, RebarBandInfoW.cx).write(cx);
    }
    if mask & RBBIM_BACKGROUND != 0 {
        field!(p, RebarBandInfoW.hbm_back).write(nt_types::narrow(field!(at, Band.bitmap).read()));
    }
    if mask & RBBIM_ID != 0 {
        field!(p, RebarBandInfoW.id).write(field!(at, Band.id).read());
    }
    if mask & RBBIM_IDEALSIZE != 0 && has(ends!(cx_ideal)) {
        field!(p, RebarBandInfoW.cx_ideal).write(field!(at, Band.ideal).read());
    }
    if mask & RBBIM_LPARAM != 0 && has(ends!(lparam)) {
        field!(p, RebarBandInfoW.lparam).write(nt_types::narrow(field!(at, Band.lparam).read()));
    }
    if mask & RBBIM_HEADERSIZE != 0 && has(ends!(cx_header)) {
        let m = metrics(h, b);
        field!(p, RebarBandInfoW.cx_header).write(rl::header(&m, &band_of(h, b, i)) as u32);
    }
    if mask & RBBIM_CHEVRONLOCATION != 0 && has(ends!(rc_chevron_location)) {
        let r = if field!(at, Band.has_chev).read() != 0 { rect(field!(at, Band.chevron)) } else { Rect::default() };
        set_rect(field!(p, RebarBandInfoW.rc_chevron_location), r);
    }
    if mask & RBBIM_CHEVRONSTATE != 0 && has(ends!(chevron_state)) {
        field!(p, RebarBandInfoW.chevron_state).write(field!(at, Band.chev_state).read());
    }
}

fn valid_info(p: u64) -> bool {
    // REBARBANDINFO_V3_SIZE (through wID) at least.
    p != 0 && field!(Info::new(p), RebarBandInfoW.cb_size).read() >= ends!(id)
}

fn insert(h: u64, b: Block, i: i64, p: u64, ansi: bool) -> u64 {
    if !valid_info(p) {
        return 0;
    }
    let a = bands(b);
    let at_index = if i < 0 { a.len() } else { (i as usize).min(a.len()) };
    let Some(at) = a.insert(at_index) else { return 0 };
    field!(at, Band.image).write(-1);
    set_band(h, b, at_index, p, ansi);
    relayout(h, b);
    1
}

/// RB_DELETEBAND: RBN_DELETINGBAND, the band out (its child hidden, not
/// destroyed), RBN_DELETEDBAND. NMREBAR's fields as comctl32 6.16 fills
/// them (D711, run ctl-defects r1): RBN_DELETINGBAND with RBNM_ID |
/// RBNM_STYLE | RBNM_LPARAM, the index, the style, the id and the lParam;
/// RBN_DELETEDBAND with RBNM_ID, uBand 0 (the run deleted index 1) and
/// the id, the style and the lParam zero.
fn delete(h: u64, b: Block, i: usize) -> u64 {
    if i >= count(b) {
        return 0;
    }
    let at = bands(b).at(i);
    let mut nm = NmRebar {
        mask: RBNM_ID | RBNM_STYLE | RBNM_LPARAM,
        band: i as u32,
        style: style(at),
        id: field!(at, Band.id).read(),
        lparam: nt_types::narrow(field!(at, Band.lparam).read()),
        ..NmRebar::default()
    };
    ctl::notify(h, GuestPtr::of(&mut nm).addr(), RBN_DELETINGBAND);
    // The band found again by its index after each send: the parent, and
    // then the child as it is hidden, may have moved or removed bands
    // (before, the address from before them was read).
    if i < count(b) {
        let child = field!(bands(b).at(i), Band.child).read();
        if child != 0 {
            im::ShowWindow(child, 0);
        }
    }
    if i < count(b) {
        ctl::free_text(field!(bands(b).at(i), Band.text).read());
    }
    // The id of the band that goes out (minwine's choice when the parent
    // changed the bands: the run's parent did not).
    let id = if i < count(b) { field!(bands(b).at(i), Band.id).read() } else { 0 };
    bands(b).remove(i);
    // uBand 0, as the run shows for index 1 (D711 records it, not why).
    let mut nm = NmRebar { mask: RBNM_ID, band: 0, id, ..NmRebar::default() };
    ctl::notify(h, GuestPtr::of(&mut nm).addr(), RBN_DELETEDBAND);
    set!(b, hot, 0);
    relayout(h, b);
    1
}

fn index_of(b: Block, id: u64) -> Option<usize> {
    let a = bands(b);
    (0..count(b)).find(|&i| field!(a.at(i), Band.id).read() == id as u32)
}

fn hit(h: u64, b: Block, x: i32, y: i32) -> (Option<usize>, u32) {
    let a = bands(b);
    let m = metrics(h, b);
    for i in 0..count(b) {
        let at = a.at(i);
        if style(at) & rl::RBBS_HIDDEN != 0 {
            continue;
        }
        let r = rect(field!(at, Band.rect));
        if !controls::tabs::contains(r, x, y) {
            continue;
        }
        if field!(at, Band.has_chev).read() != 0 && controls::tabs::contains(rect(field!(at, Band.chevron)), x, y) {
            return (Some(i), RBHT_CHEVRON);
        }
        let band = band_of(h, b, i);
        let g = if rl::gripper(&m, &band) { rl::GRIPPER } else { 0 };
        let flags = if x < r.l + g {
            RBHT_GRABBER
        } else if x < r.l + rl::header(&m, &band) {
            RBHT_CAPTION
        } else {
            RBHT_CLIENT
        };
        return (Some(i), flags);
    }
    (None, RBHT_NOWHERE)
}

fn chevron(h: u64, b: Block, i: usize, app: u64) {
    if i >= count(b) || field!(bands(b).at(i), Band.has_chev).read() == 0 {
        return;
    }
    let at = bands(b).at(i);
    let state = field!(at, Band.chev_state);
    state.write(state.read() | STATE_SYSTEM_PRESSED);
    ctl::redraw(h);
    let mut nm = NmRebarChevron {
        band: i as u32,
        id: field!(at, Band.id).read(),
        lparam: nt_types::narrow(field!(at, Band.lparam).read()),
        rc: field!(at, Band.chevron).read(),
        lparam_nm: nt_types::narrow(app),
        ..NmRebarChevron::default()
    };
    ctl::notify(h, GuestPtr::of(&mut nm).addr(), RBN_CHEVRONPUSHED);
    if i < count(b) {
        let state = field!(bands(b).at(i), Band.chev_state);
        state.write(state.read() & !STATE_SYSTEM_PRESSED);
        ctl::redraw(h);
    }
}

// ------------------------------------------------------------ drawing

fn colour(v: u64) -> Option<u32> {
    (v >> 32 != 0 && v as u32 != CLR_NONE as u32 && v as u32 != CLR_DEFAULT as u32).then_some(v as u32)
}

fn draw_band(h: u64, b: Block, hdc: u64, m: &Metrics, i: usize) {
    let at = bands(b).at(i);
    let style = style(at);
    if style & rl::RBBS_HIDDEN != 0 {
        return;
    }
    let r = rect(field!(at, Band.rect));
    let bitmap = field!(at, Band.bitmap).read();
    let flags = field!(at, Band.flags).read();
    if bitmap != 0 {
        let brush = im::CreatePatternBrush(bitmap);
        let mut a = ctl::arr(r);
        im::FillRect(hdc, ptr::addr_of(&mut a), brush);
        im::DeleteObject(brush);
    } else if flags & 1 != 0 {
        ctl::fill_rgb(hdc, r, field!(at, Band.back).read());
    }
    let band = band_of(h, b, i);
    let mut x = r.l;
    if rl::gripper(m, &band) {
        let g = Rect { l: r.l + 2, t: r.t + 2, r: r.l + 5, b: r.b - 2 };
        ctl::edge(hdc, g, 0x4, BF_RECT);
        x += rl::GRIPPER;
    }
    let s = field!(at, Band.text).read();
    if band.header > 0 && style & rl::RBBS_HIDETITLE == 0 {
        x += rl::HEADER_MARGIN;
        let img = field!(at, Band.image).read();
        let himl = get!(b, himl);
        if img >= 0 && himl != 0 {
            let (mut cx, mut cy) = (0i32, 0i32);
            il::ImageList_GetIconSize(
                nt_types::narrow(himl),
                nt_types::narrow(ptr::addr_of(&mut cx)),
                nt_types::narrow(ptr::addr_of(&mut cy)),
            );
            il::ImageList_Draw(nt_types::narrow(himl), img, nt_types::narrow(hdc), x, r.t + (r.height() - cy) / 2, 1);
            x += cx + 2;
        }
        if ctl::len(s) > 0 {
            let fg = if field!(at, Band.flags).read() & 1 != 0 {
                field!(at, Band.fore).read()
            } else {
                colour(get!(b, fg)).unwrap_or(im::GetSysColor(COLOR_BTNTEXT))
            };
            let tr = Rect { l: x, t: r.t, r: r.l + rl::header(m, &band), b: r.b };
            ctl::text(hdc, tr, s, ctl::len(s), DT_SINGLELINE | DT_VCENTER, fg);
        }
    }
    if style & rl::RBBS_CHILDEDGE != 0 {
        let c = rect(field!(at, Band.child_rect));
        ctl::edge(hdc, Rect { l: c.l - 1, t: c.t - 1, r: c.r + 1, b: c.b + 1 }, BDR_SUNKENOUTER, BF_TOP | BF_BOTTOM);
    }
    if field!(at, Band.has_chev).read() != 0 {
        let c = rect(field!(at, Band.chevron));
        let st = field!(at, Band.chev_state).read();
        if st & STATE_SYSTEM_PRESSED != 0 {
            ctl::edge(hdc, c, BDR_SUNKENOUTER, BF_RECT);
        } else if st & STATE_SYSTEM_HOTTRACKED != 0 {
            ctl::edge(hdc, c, 0x4, BF_RECT);
        }
        // The chevron: two small right-pointing arrows.
        let (cx, cy) = (c.l + c.width() / 2 - 3, c.t + 6);
        for k in 0..2 {
            let x0 = cx + 4 * k;
            for d in 0..3 {
                ctl::fill(hdc, Rect { l: x0 + d, t: cy + d, r: x0 + d + 1, b: cy + d + 1 }, COLOR_BTNTEXT);
                ctl::fill(hdc, Rect { l: x0 + d, t: cy + 4 - d, r: x0 + d + 1, b: cy + 5 - d }, COLOR_BTNTEXT);
            }
        }
    }
}

fn paint(h: u64, b: Block, hdc: u64) {
    let c = ctl::client(h);
    let mut nm = NmCustomDraw::default();
    let p = GuestPtr::of(&mut nm).addr();
    let first = ctl::custom_draw(h, p, CDDS_PREPAINT, hdc, c, 0, 0, 0);
    if first & CDRF_SKIPDEFAULT != 0 {
        return;
    }
    let old = im::SelectObject(hdc, ctl::font(b.addr()));
    let m = metrics(h, b);
    let borders = m.style & rl::RBS_BANDBORDERS != 0;
    for i in 0..count(b) {
        let at = bands(b).at(i);
        let r = rect(field!(at, Band.rect));
        let (style0, lparam0) = (style(at), field!(at, Band.lparam).read());
        let mut answer = 0;
        if first & CDRF_NOTIFYITEMDRAW != 0 {
            answer = ctl::custom_draw(h, p, CDDS_ITEM | CDDS_PREPAINT, hdc, r, i as u64, 0, lparam0);
        }
        // The band found again by its index: the item stage went to the
        // parent, which may have moved or removed bands (before, the
        // address from before it was read).
        let now = bands(b).get(i);
        if answer & CDRF_SKIPDEFAULT == 0 && now.is_some() {
            draw_band(h, b, hdc, &m, i);
        }
        let (style, lparam) = now.map_or((style0, lparam0), |d| (d.style, d.lparam));
        if borders && style & rl::RBBS_HIDDEN == 0 {
            // The etched lines after a band and under its row.
            if r.r < c.r {
                ctl::edge(hdc, Rect { l: r.r, t: r.t, r: r.r + rl::BORDER, b: r.b }, EDGE_ETCHED, BF_LEFT);
            }
            if r.b < c.b {
                ctl::edge(hdc, Rect { l: r.l, t: r.b, r: r.r + rl::BORDER, b: r.b + rl::BORDER }, EDGE_ETCHED, BF_TOP);
            }
        }
        if answer & CDRF_NOTIFYPOSTPAINT != 0 {
            ctl::custom_draw(h, p, CDDS_ITEM | CDDS_POSTPAINT, hdc, r, i as u64, 0, lparam);
        }
    }
    if first & CDRF_NOTIFYPOSTPAINT != 0 {
        ctl::custom_draw(h, p, CDDS_POSTPAINT, hdc, c, 0, 0, 0);
    }
    im::SelectObject(hdc, old);
}

pub(crate) fn register() -> bool {
    let p = proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    ctl::register_class(&CLASS, 0x8, p as usize as u64, 32512, 0)
}

fn limited(what: &[u8]) {
    static NOTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !NOTED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        crate::log(&[b"comctl32: rebar ", what, b" (band dragging) is not implemented (D440)"]);
    }
}

extern "system" fn proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let b = block(h);
    match m {
        WM_NCCREATE => {
            if !ctl::create_block(h, lp, (size_of::<Rebar>() / 8) as u64) {
                return 0;
            }
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_CREATE => {
            relayout(h, b);
            0
        }
        WM_DESTROY => {
            if !b.is_null() {
                let a = bands(b);
                for i in 0..a.len() {
                    ctl::free_text(field!(a.at(i), Band.text).read());
                }
                a.clear();
            }
            0
        }
        WM_NCDESTROY => {
            let r = im::DefWindowProcW(h, m, wp, lp);
            ctl::destroy_block(h);
            r
        }
        WM_SIZE => {
            if get!(b, sizing) == 0 {
                relayout(h, b);
            }
            0
        }
        WM_STYLECHANGED => {
            relayout(h, b);
            0
        }
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, b, hdc)),
        WM_ERASEBKGND => {
            match colour(get!(b, bk)) {
                Some(c) => ctl::fill_rgb(wp, ctl::client(h), c),
                None => ctl::fill(wp, ctl::client(h), COLOR_BTNFACE),
            }
            1
        }
        WM_SETFONT => {
            set_common(b.addr(), cc::font, wp);
            relayout(h, b);
            0
        }
        WM_GETFONT => common(b.addr(), cc::font),
        // The children's notifications and commands go to the parent.
        WM_NOTIFY | WM_COMMAND => ctl::forward(h, m, wp, lp),
        WM_NOTIFYFORMAT => ctl::notify_format(h, b.addr(), lp),
        WM_LBUTTONDOWN => {
            let (x, y) = ctl::point(lp);
            if let (Some(i), RBHT_CHEVRON) = hit(h, b, x, y) {
                chevron(h, b, i, 0);
            }
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = ctl::point(lp);
            let hot = match hit(h, b, x, y) {
                (Some(i), RBHT_CHEVRON) => i as u64 + 1,
                _ => 0,
            };
            let old = get!(b, hot);
            if hot != old {
                for (k, on) in [(old, false), (hot, true)] {
                    if k != 0 && (k as usize) <= count(b) {
                        let state = field!(bands(b).at(k as usize - 1), Band.chev_state);
                        let s = state.read();
                        state.write(if on { s | STATE_SYSTEM_HOTTRACKED } else { s & !STATE_SYSTEM_HOTTRACKED });
                    }
                }
                set!(b, hot, hot);
                ctl::redraw(h);
                ctl::track_leave(h);
            }
            0
        }
        WM_MOUSELEAVE => {
            let hot = get!(b, hot) as usize;
            if hot != 0 && hot <= count(b) {
                let state = field!(bands(b).at(hot - 1), Band.chev_state);
                state.write(state.read() & !STATE_SYSTEM_HOTTRACKED);
                ctl::redraw(h);
            }
            set!(b, hot, 0);
            0
        }
        RB_INSERTBANDA | RB_INSERTBANDW => insert(h, b, wp as i32 as i64, lp, m == RB_INSERTBANDA),
        RB_DELETEBAND => delete(h, b, wp as usize),
        RB_GETBARINFO => {
            let ri = GuestPtr::<RebarInfo>::new(lp);
            if !ri.is_null() && field!(ri, RebarInfo.cb_size).read() >= size_of::<RebarInfo>() as u32 {
                field!(ri, RebarInfo.himl).write(nt_types::narrow(get!(b, himl)));
                1
            } else {
                0
            }
        }
        RB_SETBARINFO => {
            let ri = GuestPtr::<RebarInfo>::new(lp);
            if ri.is_null() || field!(ri, RebarInfo.cb_size).read() < size_of::<RebarInfo>() as u32 {
                return 0;
            }
            if field!(ri, RebarInfo.mask).read() & 1 != 0 {
                set!(b, himl, nt_types::wide(field!(ri, RebarInfo.himl).read()));
            }
            relayout(h, b);
            1
        }
        RB_SETBANDINFOA | RB_SETBANDINFOW => {
            if !valid_info(lp) || wp as usize >= count(b) {
                return 0;
            }
            set_band(h, b, wp as usize, lp, m == RB_SETBANDINFOA);
            relayout(h, b);
            1
        }
        RB_GETBANDINFOA | RB_GETBANDINFOW => {
            if !valid_info(lp) || wp as usize >= count(b) {
                return 0;
            }
            get_band(h, b, wp as usize, lp, m == RB_GETBANDINFOA);
            1
        }
        RB_SETPARENT => {
            let old = common(b.addr(), cc::parent);
            set_common(b.addr(), cc::parent, wp);
            old
        }
        RB_HITTEST => {
            let ht = GuestPtr::<RbHitTestInfo>::new(lp);
            if ht.is_null() {
                return u64::MAX;
            }
            let pt = field!(ht, RbHitTestInfo.pt).read();
            let (i, flags) = hit(h, b, pt.x, pt.y);
            field!(ht, RbHitTestInfo.flags).write(flags);
            let i = i.map_or(-1, |i| i as i32);
            field!(ht, RbHitTestInfo.band).write(i);
            i as i64 as u64
        }
        RB_GETRECT => {
            if wp as usize >= count(b) || lp == 0 {
                return 0;
            }
            ctl::write_rect(lp, rect(field!(bands(b).at(wp as usize), Band.rect)));
            1
        }
        RB_GETBANDCOUNT => count(b) as u64,
        RB_GETROWCOUNT => get!(b, rows),
        RB_GETROWHEIGHT => {
            if wp as usize >= count(b) {
                return 0;
            }
            rect(field!(bands(b).at(wp as usize), Band.rect)).height() as u64
        }
        RB_IDTOINDEX => index_of(b, wp).map_or(u64::MAX, |i| i as u64),
        RB_GETTOOLTIPS => get!(b, tip),
        RB_SETTOOLTIPS => {
            set!(b, tip, wp);
            0
        }
        RB_SETBKCOLOR | RB_SETTEXTCOLOR => {
            let f = if m == RB_SETBKCOLOR { field!(b, Rebar.bk) } else { field!(b, Rebar.fg) };
            let old = get_at(b, f);
            set_at(b, f, (lp & 0xFFFF_FFFF) | 1 << 32);
            ctl::redraw(h);
            if old >> 32 != 0 { old & 0xFFFF_FFFF } else { CLR_NONE }
        }
        RB_GETBKCOLOR => colour(get!(b, bk)).map_or(CLR_NONE, u64::from),
        RB_GETTEXTCOLOR => colour(get!(b, fg)).map_or(CLR_NONE, u64::from),
        RB_SIZETORECT => {
            if lp != 0 {
                let r = ctl::read_rect(lp);
                im::SetWindowPos(h, 0, 0, 0, r.width(), r.height(), 0x2 | 0x4 | 0x10);
            }
            relayout(h, b);
            1
        }
        RB_GETBARHEIGHT => get!(b, height),
        RB_MINIMIZEBAND | RB_MAXIMIZEBAND => {
            let i = wp as usize;
            if i >= count(b) {
                return 0;
            }
            let at = bands(b).at(i);
            let band = band_of(h, b, i);
            let mt = metrics(h, b);
            let cx = if m == RB_MINIMIZEBAND {
                rl::min_width(&mt, &band)
            } else if lp != 0 && band.ideal > 0 {
                rl::header(&mt, &band) + band.ideal
            } else {
                mt.width
            };
            field!(at, Band.cx).write(cx as u32);
            relayout(h, b);
            0
        }
        RB_GETBANDBORDERS => {
            let i = wp as usize;
            if i >= count(b) || lp == 0 {
                return 0;
            }
            let band = band_of(h, b, i);
            let edge = if band.style & rl::RBBS_CHILDEDGE != 0 { rl::CHILD_EDGE } else { 0 };
            ctl::write_rect(lp, Rect { l: rl::header(&metrics(h, b), &band), t: edge, r: 0, b: edge });
            0
        }
        RB_SHOWBAND => {
            let i = wp as usize;
            if i >= count(b) {
                return 0;
            }
            let f = field!(bands(b).at(i), Band.style);
            let s = f.read();
            f.write(if lp != 0 { s & !rl::RBBS_HIDDEN } else { s | rl::RBBS_HIDDEN });
            relayout(h, b);
            1
        }
        RB_SETPALETTE => {
            let old = get!(b, palette);
            set!(b, palette, lp);
            old
        }
        RB_GETPALETTE => get!(b, palette),
        RB_MOVEBAND => {
            let n = count(b);
            if wp as usize >= n || lp as usize >= n {
                return 0;
            }
            bands(b).shift(wp as usize, lp as usize);
            relayout(h, b);
            1
        }
        RB_GETBANDMARGINS => {
            if lp != 0 {
                ptr::fill(lp, 16, 0);
            }
            0
        }
        RB_SETEXTENDEDSTYLE => {
            let old = get!(b, ex_style);
            let mask = if wp == 0 { 0xFFFF_FFFF } else { wp };
            set!(b, ex_style, (old & !mask) | (lp & mask));
            old
        }
        RB_GETEXTENDEDSTYLE => get!(b, ex_style),
        RB_PUSHCHEVRON => {
            chevron(h, b, wp as usize, lp);
            0
        }
        RB_SETBANDWIDTH => {
            let i = wp as usize;
            if i >= count(b) {
                return 0;
            }
            field!(bands(b).at(i), Band.cx).write(lp as u32);
            relayout(h, b);
            1
        }
        RB_BEGINDRAG | RB_ENDDRAG | RB_DRAGMOVE => {
            limited(b"RB_BEGINDRAG, RB_DRAGMOVE and RB_ENDDRAG");
            0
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
