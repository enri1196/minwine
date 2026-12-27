//! `ReBarWindow32` (D440): bands holding child windows, their rows and
//! sizes, headers, background bitmaps, chevrons, the rebar's height and
//! its notifications, and the classic look.
//!
//! A band's child window becomes the rebar's child, and the rebar hands
//! its children's WM_NOTIFY and WM_COMMAND on to its own parent (as
//! Windows' rebar does: a toolbar in a band reports to the rebar's
//! parent).

use controls::rebar::{self as rl, Metrics};
use controls::tabs::contains;
use controls::theme::Rect;
use core::mem::{offset_of, size_of};
use guest_common::field;
use guest_common::ptr::GuestPtr;
use nt_types::abi::{self, NmCustomDraw, NmRebar, NmRebarChevron, RbHitTestInfo, RebarBandInfoW, RebarInfo};

use crate::ctl::*;

/// "ReBarWindow32".
pub(crate) const CLASS: &[u16] = &[82, 101, 66, 97, 114, 87, 105, 110, 100, 111, 119, 51, 50, 0];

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
const CLR_NONE: u32 = 0xFFFF_FFFF;
const CLR_DEFAULT: u32 = 0xFF00_0000;

nt_types::abi_struct! {
    #[layout(size = 136, no_padding)]
    /// The rebar's block: [`ControlCommon`], then the rebar's own fields in
    /// 8-byte slots. A program can reach it through the window's extra bytes,
    /// so its size stays (D688 rule 3).
    #[repr(C)]
    pub(crate) struct Rebar {
        common: ControlCommon = 0,
        bands: ItemSlots = 32,
        images: Slot<HImageList> = 56,
        /// The colours that were set.
        bk: Slot<Option<u32>> = 64,
        fg: Slot<Option<u32>> = 72,
        height: Slot<i32> = 80,
        rows: Slot<u32> = 88,
        tip: Slot<Tip> = 96,
        ex_style: Slot<u32> = 104,
        palette: Slot<HPalette> = 112,
        /// The band whose chevron is hot.
        hot: Slot<Option<usize>> = 120,
        sizing: Slot<bool> = 128,
    }
}

nt_types::abi_struct! {
    #[layout(size = 152, no_padding)]
    /// A band: an item of the bands' items block, which is comctl32's own.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Band {
        /// fStyle (`RBBS_*`).
        style: u32 = 0,
        /// clrFore.
        fore: u32 = 4,
        /// clrBack.
        back: u32 = 8,
        /// [`COLORS_SET`], [`HEADER_SET`].
        flags: u32 = 12,
        text: Slot<ItemText> = 16,
        /// iImage.
        image: i32 = 24,
        /// Never written: zero.
        _pad0: u32 = 28,
        /// hwndChild.
        child: Slot<Hwnd> = 32,
        min_cx: u32 = 40,
        min_cy: u32 = 44,
        cx: u32 = 48,
        /// cyChild.
        cy: u32 = 52,
        max_cy: u32 = 56,
        integral: u32 = 60,
        /// cxIdeal.
        ideal: u32 = 64,
        /// cxHeader ([`HEADER_SET`]).
        header: u32 = 68,
        /// hbmBack.
        bitmap: Slot<HBitmap> = 72,
        /// wID.
        id: u32 = 80,
        /// uChevronState.
        chev_state: u32 = 84,
        lparam: Slot<LParam> = 88,
        /// The band's place, its child's and its chevron's (when `has_chev`).
        rect: abi::Rect = 96,
        child_rect: abi::Rect = 112,
        chevron: abi::Rect = 128,
        has_chev: u32 = 144,
        /// Never written: zero.
        _pad1: u32 = 148,
    }
}

/// [`Band::flags`]: the program gave the band its colours, or its header's
/// width.
const COLORS_SET: u32 = 1;
const HEADER_SET: u32 = 2;

impl Band {
    fn is(&self, style: u32) -> bool {
        self.style & style != 0
    }

    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    fn rect(&self) -> Rect {
        from_abi(self.rect)
    }

    fn chevron(&self) -> Option<Rect> {
        (self.has_chev != 0).then(|| from_abi(self.chevron))
    }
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

/// A program's REBARBANDINFO: what its mask and its cbSize let be used.
#[derive(Clone, Copy)]
struct Info {
    at: GuestPtr<RebarBandInfoW>,
    size: u32,
    mask: u32,
}

impl Info {
    /// The one at `at`, of REBARBANDINFO_V3_SIZE (through wID) at least.
    fn at(at: GuestPtr<RebarBandInfoW>) -> Option<Info> {
        if at.is_null() {
            return None;
        }
        let size = field!(at, RebarBandInfoW.cb_size).read();
        (size >= ends!(id)).then(|| Info { at, size, mask: field!(at, RebarBandInfoW.mask).read() })
    }

    /// Is the field of `RBBIM_*` bit `bit` asked for?
    fn asks(self, bit: u32) -> bool {
        self.mask & bit != 0
    }

    /// The same for one that ends at `end`, which a smaller cbSize lacks.
    fn asks_to(self, bit: u32, end: u32) -> bool {
        self.asks(bit) && self.size >= end
    }

    fn text(self) -> GuestPtr<u16> {
        GuestPtr::new(nt_types::wide(field!(self.at, RebarBandInfoW.text).read()))
    }
}

/// Copy fields from one structure into another, in the order given.
macro_rules! copy {
    ($from:expr, $from_t:ident => $to:expr, $to_t:ident: $($a:ident => $b:ident),*) => {
        $( field!($to, $to_t.$b).write(field!($from, $from_t.$a).read()); )*
    };
}

impl Ctl<Rebar> {
    fn bands(self) -> Items<Band> {
        Items::new(field!(self.block, Rebar.bands))
    }

    fn bk(self) -> Option<u32> {
        colour(get!(self, Rebar.bk))
    }

    fn fg(self) -> Option<u32> {
        colour(get!(self, Rebar.fg))
    }

    /// The image that a band's header shows, if there is one.
    fn image(self, band: &Band) -> Option<(HImageList, i32)> {
        let images = get!(self, Rebar.images);
        (band.image >= 0 && !images.is_null()).then_some((images, band.image))
    }

    /// The band's header text and image width.
    fn header_width(self, band: &Band) -> i32 {
        if band.has(HEADER_SET) {
            return band.header as i32;
        }
        let text = band.text.get().chars();
        let w = if text.is_empty() { 0 } else { self.extent(self.font(), text).0 };
        match self.image(band) {
            Some((images, _)) => w + images.image_size().0 + if w > 0 { 2 } else { 0 },
            None => w,
        }
    }

    /// A band as the layout sees it.
    fn measured(self, band: &Band) -> rl::Band {
        rl::Band {
            style: band.style,
            cx: band.cx as i32,
            min_cx: band.min_cx as i32,
            min_cy: band.min_cy as i32,
            max_cy: band.max_cy as i32,
            cy: band.cy as i32,
            ideal: band.ideal as i32,
            header: self.header_width(band),
            has_child: !band.child.get().is_null(),
        }
    }

    fn metrics(self) -> Metrics {
        let shown = self.bands().places().filter(|at| !at.read().is(rl::RBBS_HIDDEN)).count();
        Metrics { width: self.client().width(), style: self.style(), shown }
    }

    /// Lay the bands out, move their children, and fit the rebar's height
    /// (RBN_HEIGHTCHANGE when it changed).
    fn relayout(self) -> Alive {
        let bands = self.bands();
        let n = bands.len();
        bands.places().for_each(|at| field!(at, Band.has_chev).set(0));
        let (height, rows) =
            rl::layout(&self.metrics(), n, &|i| self.measured(&bands.at(i).read()), &mut |i, placed| {
                let at = bands.at(i);
                field!(at, Band.rect).set(to_abi(placed.band));
                field!(at, Band.child_rect).set(to_abi(placed.child));
                if let Some(c) = placed.chevron {
                    field!(at, Band.chevron).set(to_abi(c));
                    field!(at, Band.has_chev).set(1);
                }
            });
        set!(self, Rebar.rows, rows);
        // Each band read again after the child before was moved (it got
        // messages).
        for i in 0..n {
            let Some(band) = self.bands().get(i) else { break };
            self.move_child(&band)?;
        }
        if field!(self.block, Rebar.height).swap(height) != height && !get!(self, Rebar.sizing) {
            set!(self, Rebar.sizing, true);
            self.fit(height);
            self.alive()?;
            set!(self, Rebar.sizing, false);
            self.notify_code(RBN_HEIGHTCHANGE)?;
        }
        self.redraw();
        Ok(())
    }

    fn move_child(self, band: &Band) -> Alive {
        let child = band.child.get();
        if child.is_null() {
            return Ok(());
        }
        if band.is(rl::RBBS_HIDDEN) {
            child.show(0);
        } else {
            let r = from_abi(band.child_rect);
            let r = Rect { r: r.l + r.width().max(0), b: r.t + r.height().max(0), ..r };
            // SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW.
            child.place(Hwnd::NULL, r, 0x4 | 0x10 | 0x40);
        }
        self.alive()
    }

    /// The rebar takes its bands' height: at its place with
    /// CCS_NOPARENTALIGN, else at the parent's top (or bottom) across it;
    /// CCS_NORESIZE keeps its size.
    fn fit(self, height: i32) {
        const CCS_BOTTOM: u32 = 0x3;
        const CCS_NORESIZE: u32 = 0x4;
        const CCS_NOPARENTALIGN: u32 = 0x8;
        if self.has(CCS_NORESIZE) {
            return;
        }
        let height = self.window_size(Rect { l: 0, t: 0, r: 0, b: height }).height();
        let parent = self.parent_window();
        if self.has(CCS_NOPARENTALIGN) || parent.is_null() {
            // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE.
            self.place(Hwnd::NULL, Rect { l: 0, t: 0, r: self.bounds().width(), b: height }, 0x2 | 0x4 | 0x10);
        } else {
            let c = parent.client();
            let t = if self.style() & CCS_BOTTOM == CCS_BOTTOM { c.b - height } else { 0 };
            self.place(Hwnd::NULL, Rect { l: 0, t, r: c.width(), b: t + height }, 0x4 | 0x10);
        }
    }

    /// The fields `info` asks for into band `i`.
    fn set_band(self, i: usize, info: Info, ansi: bool) -> Alive {
        let p = info.at;
        let mut at = self.bands().at(i);
        let set_flag = |flag: u32| {
            let flags = field!(self.bands().at(i), Band.flags);
            flags.set(flags.get() | flag);
        };
        if info.asks(RBBIM_STYLE) {
            copy!(p, RebarBandInfoW => at, Band: style => style);
        }
        if info.asks(RBBIM_COLORS) {
            copy!(p, RebarBandInfoW => at, Band: clr_fore => fore, clr_back => back);
            set_flag(COLORS_SET);
        }
        if info.asks(RBBIM_TEXT) {
            field!(at, Band.text).swap(ItemText::copy(info.text(), ansi)).free();
        }
        if info.asks(RBBIM_IMAGE) {
            copy!(p, RebarBandInfoW => at, Band: image => image);
        }
        if info.asks(RBBIM_CHILD) {
            // The band found again by its index after each call that sends the
            // child messages: the program may have moved or removed bands
            // meanwhile.
            at = match self.set_child(i, Hwnd::new(field!(p, RebarBandInfoW.hwnd_child).read()))? {
                Some(at) => at,
                None => return Ok(()),
            };
        }
        if info.asks(RBBIM_CHILDSIZE) {
            copy!(p, RebarBandInfoW => at, Band: cx_min_child => min_cx, cy_min_child => min_cy);
        }
        if info.asks_to(RBBIM_CHILDSIZE, ends!(cy_integral)) {
            copy!(p, RebarBandInfoW => at, Band: cy_child => cy, cy_max_child => max_cy, cy_integral => integral);
        }
        if info.asks(RBBIM_SIZE) {
            copy!(p, RebarBandInfoW => at, Band: cx => cx);
        }
        if info.asks(RBBIM_BACKGROUND) {
            let bitmap = field!(p, RebarBandInfoW.hbm_back).read();
            field!(at, Band.bitmap).set(HBitmap::from_wide(nt_types::wide(bitmap)));
        }
        if info.asks(RBBIM_ID) {
            copy!(p, RebarBandInfoW => at, Band: id => id);
        }
        if info.asks_to(RBBIM_IDEALSIZE, ends!(cx_ideal)) {
            copy!(p, RebarBandInfoW => at, Band: cx_ideal => ideal);
        }
        if info.asks_to(RBBIM_LPARAM, ends!(lparam)) {
            field!(at, Band.lparam).set(LParam::new(field!(p, RebarBandInfoW.lparam).read()));
        }
        if info.asks_to(RBBIM_HEADERSIZE, ends!(cx_header)) {
            copy!(p, RebarBandInfoW => at, Band: cx_header => header);
            set_flag(HEADER_SET);
        }
        Ok(())
    }

    /// Band `i` holds the window `child`, which becomes the rebar's child: the
    /// band's place, if it is there still.
    fn set_child(self, i: usize, child: Hwnd) -> Alive<Option<GuestPtr<Band>>> {
        let old = field!(self.bands().at(i), Band.child).get();
        if !old.is_null() && old != child {
            old.show(0);
            self.alive()?;
        }
        let Some(at) = self.bands().find(i) else { return Ok(None) };
        field!(at, Band.child).set(child);
        if !child.is_null() && child.parent_window() != self.window {
            child.set_parent(self.window);
            self.alive()?;
        }
        Ok(self.bands().find(i))
    }

    /// The fields `info` asks for from band `i`, each a field store.
    fn get_band(self, i: usize, info: Info, ansi: bool) {
        let p = info.at;
        let at = self.bands().at(i);
        let band = at.read();
        if info.asks(RBBIM_STYLE) {
            copy!(at, Band => p, RebarBandInfoW: style => style);
        }
        if info.asks(RBBIM_COLORS) {
            let or = |own: u32, default: i32| if band.has(COLORS_SET) { own } else { sys_color(default) };
            field!(p, RebarBandInfoW.clr_fore).write(or(band.fore, COLOR_BTNTEXT));
            field!(p, RebarBandInfoW.clr_back).write(or(band.back, COLOR_BTNFACE));
        }
        if info.asks(RBBIM_TEXT) {
            let max = field!(p, RebarBandInfoW.cch).read() as i32;
            band.text.get().put(Buffer { at: info.text(), max, ansi });
        }
        if info.asks(RBBIM_IMAGE) {
            copy!(at, Band => p, RebarBandInfoW: image => image);
        }
        if info.asks(RBBIM_CHILD) {
            field!(p, RebarBandInfoW.hwnd_child).write(band.child.get().raw());
        }
        if info.asks(RBBIM_CHILDSIZE) {
            copy!(at, Band => p, RebarBandInfoW: min_cx => cx_min_child, min_cy => cy_min_child);
        }
        if info.asks_to(RBBIM_CHILDSIZE, ends!(cy_integral)) {
            copy!(at, Band => p, RebarBandInfoW: cy => cy_child, max_cy => cy_max_child, integral => cy_integral);
        }
        if info.asks(RBBIM_SIZE) {
            let r = band.rect();
            field!(p, RebarBandInfoW.cx).write(if r.is_empty() { band.cx } else { r.width() as u32 });
        }
        if info.asks(RBBIM_BACKGROUND) {
            field!(p, RebarBandInfoW.hbm_back).write(band.bitmap.get().raw());
        }
        if info.asks(RBBIM_ID) {
            copy!(at, Band => p, RebarBandInfoW: id => id);
        }
        if info.asks_to(RBBIM_IDEALSIZE, ends!(cx_ideal)) {
            copy!(at, Band => p, RebarBandInfoW: ideal => cx_ideal);
        }
        if info.asks_to(RBBIM_LPARAM, ends!(lparam)) {
            field!(p, RebarBandInfoW.lparam).write(band.lparam.get().raw());
        }
        if info.asks_to(RBBIM_HEADERSIZE, ends!(cx_header)) {
            let header = rl::header(&self.metrics(), &self.measured(&band));
            field!(p, RebarBandInfoW.cx_header).write(header as u32);
        }
        if info.asks_to(RBBIM_CHEVRONLOCATION, ends!(rc_chevron_location)) {
            field!(p, RebarBandInfoW.rc_chevron_location).write(to_abi(band.chevron().unwrap_or_default()));
        }
        if info.asks_to(RBBIM_CHEVRONSTATE, ends!(chevron_state)) {
            copy!(at, Band => p, RebarBandInfoW: chev_state => chevron_state);
        }
    }

    /// RB_INSERTBAND: at `i`, or at the end when it is negative.
    fn insert(self, i: i32, info: Info, ansi: bool) -> Alive<bool> {
        let bands = self.bands();
        let i = usize::try_from(i).map_or(bands.len(), |i| i.min(bands.len()));
        let Some(at) = bands.insert(i) else { return Ok(false) };
        field!(at, Band.image).set(-1);
        self.set_band(i, info, ansi)?;
        self.relayout()?;
        Ok(true)
    }

    /// RB_DELETEBAND: RBN_DELETINGBAND, the band out (its child hidden, not
    /// destroyed), RBN_DELETEDBAND. NMREBAR's fields as comctl32 6.16 fills
    /// them (D711, run ctl-defects r1): RBN_DELETINGBAND with RBNM_ID |
    /// RBNM_STYLE | RBNM_LPARAM, the index, the style, the id and the lParam;
    /// RBN_DELETEDBAND with RBNM_ID, uBand 0 (the run deleted index 1) and
    /// the id, the style and the lParam zero.
    fn delete(self, i: usize) -> Alive<bool> {
        let Some(band) = self.bands().get(i) else { return Ok(false) };
        let mut nm = NmRebar {
            mask: RBNM_ID | RBNM_STYLE | RBNM_LPARAM,
            band: i as u32,
            style: band.style,
            id: band.id,
            lparam: band.lparam.get().raw(),
            ..NmRebar::default()
        };
        self.notify(&mut nm, RBN_DELETINGBAND)?;
        // The band found again by its index after each send: the parent, and
        // then the child as it is hidden, may have moved or removed bands.
        if let Some(band) = self.bands().get(i)
            && !band.child.get().is_null()
        {
            band.child.get().show(0);
            self.alive()?;
        }
        // The id of the band that goes out (minwine's choice when the parent
        // changed the bands: the run's parent did not).
        let gone = self.bands().get(i);
        self.bands().remove(i);
        if let Some(band) = gone {
            band.text.get().free();
        }
        // uBand 0, as the run shows for index 1 (D711 records it, not why).
        let mut nm = NmRebar { mask: RBNM_ID, band: 0, id: gone.map_or(0, |b| b.id), ..NmRebar::default() };
        self.notify(&mut nm, RBN_DELETEDBAND)?;
        set!(self, Rebar.hot, None);
        self.relayout()?;
        Ok(true)
    }

    /// The band at a point, and `RBHT_*`.
    fn hit(self, (x, y): (i32, i32)) -> (Option<usize>, u32) {
        let m = self.metrics();
        for (i, at) in self.bands().places().enumerate() {
            let band = at.read();
            let r = band.rect();
            if band.is(rl::RBBS_HIDDEN) || !contains(r, x, y) {
                continue;
            }
            if band.chevron().is_some_and(|c| contains(c, x, y)) {
                return (Some(i), RBHT_CHEVRON);
            }
            let measured = self.measured(&band);
            let gripper = if rl::gripper(&m, &measured) { rl::GRIPPER } else { 0 };
            let part = if x < r.l + gripper {
                RBHT_GRABBER
            } else if x < r.l + rl::header(&m, &measured) {
                RBHT_CAPTION
            } else {
                RBHT_CLIENT
            };
            return (Some(i), part);
        }
        (None, RBHT_NOWHERE)
    }

    /// The band whose chevron is at a point.
    fn chevron_at(self, at: (i32, i32)) -> Option<usize> {
        match self.hit(at) {
            (Some(i), RBHT_CHEVRON) => Some(i),
            _ => None,
        }
    }

    /// Band `i`'s chevron is in `STATE_SYSTEM_*` `state`, or not any more;
    /// false without such a band.
    fn mark_chevron(self, i: Option<usize>, state: u32, on: bool) -> bool {
        let Some(at) = i.and_then(|i| self.bands().find(i)) else { return false };
        let place = field!(at, Band.chev_state);
        let others = place.get() & !state;
        place.set(if on { others | state } else { others });
        true
    }

    /// The chevron of band `i` is pushed: RBN_CHEVRONPUSHED with the program's
    /// `app`.
    fn push_chevron(self, i: usize, app: LParam) -> Alive {
        let Some(band) = self.bands().get(i).filter(|b| b.has_chev != 0) else { return Ok(()) };
        self.mark_chevron(Some(i), STATE_SYSTEM_PRESSED, true);
        self.redraw();
        let mut nm = NmRebarChevron {
            band: i as u32,
            id: band.id,
            lparam: band.lparam.get().raw(),
            rc: band.chevron,
            lparam_nm: app.raw(),
            ..NmRebarChevron::default()
        };
        self.notify(&mut nm, RBN_CHEVRONPUSHED)?;
        if self.mark_chevron(Some(i), STATE_SYSTEM_PRESSED, false) {
            self.redraw();
        }
        Ok(())
    }

    /// The hot chevron is band `hot`'s.
    fn set_hot(self, hot: Option<usize>) -> bool {
        let old = field!(self.block, Rebar.hot).swap(hot);
        if old == hot {
            return false;
        }
        self.mark_chevron(old, STATE_SYSTEM_HOTTRACKED, false);
        self.mark_chevron(hot, STATE_SYSTEM_HOTTRACKED, true);
        self.redraw();
        true
    }

    // -------------------------------------------------------- drawing

    fn draw_band(self, dc: HDc, m: &Metrics, band: &Band) {
        if band.is(rl::RBBS_HIDDEN) {
            return;
        }
        let r = band.rect();
        if !band.bitmap.get().is_null() {
            dc.fill_with(r, Own::pattern(band.bitmap.get()).get());
        } else if band.has(COLORS_SET) {
            dc.fill_rgb(r, band.back);
        }
        let measured = self.measured(band);
        let mut x = r.l;
        if rl::gripper(m, &measured) {
            dc.edge(Rect { l: r.l + 2, t: r.t + 2, r: r.l + 5, b: r.b - 2 }, BDR_RAISEDINNER, BF_RECT);
            x += rl::GRIPPER;
        }
        if measured.header > 0 && !band.is(rl::RBBS_HIDETITLE) {
            x += rl::HEADER_MARGIN;
            if let Some((images, i)) = self.image(band) {
                let (cx, cy) = images.image_size();
                images.draw(i, dc, x, r.t + (r.height() - cy) / 2);
                x += cx + 2;
            }
            let own = band.has(COLORS_SET).then_some(band.fore);
            let fg = own.or(self.fg()).unwrap_or_else(|| sys_color(COLOR_BTNTEXT));
            let title = Rect { l: x, t: r.t, r: r.l + rl::header(m, &measured), b: r.b };
            dc.text(title, band.text.get().chars(), DT_SINGLELINE | DT_VCENTER, fg);
        }
        if band.is(rl::RBBS_CHILDEDGE) {
            let c = from_abi(band.child_rect);
            let around = Rect { l: c.l - 1, t: c.t - 1, r: c.r + 1, b: c.b + 1 };
            dc.edge(around, BDR_SUNKENOUTER, BF_TOP | BF_BOTTOM);
        }
        if let Some(c) = band.chevron() {
            draw_chevron(dc, c, band.chev_state);
        }
    }

    fn paint(self, dc: HDc) -> Alive {
        let c = self.client();
        let mut nm = NmCustomDraw::default();
        let first = self.custom_draw(&mut nm, CDDS_PREPAINT, dc, c, Drawn::ALL)?;
        if first & CDRF_SKIPDEFAULT != 0 {
            return Ok(());
        }
        let _font = dc.select(self.font());
        let m = self.metrics();
        for i in 0..self.bands().len() {
            let Some(band) = self.bands().get(i) else { break };
            let r = band.rect();
            let about = |band: &Band| Drawn { item: i as u64, state: 0, data: band.lparam.get() };
            let answer = if first & CDRF_NOTIFYITEMDRAW != 0 {
                self.custom_draw(&mut nm, CDDS_ITEM | CDDS_PREPAINT, dc, r, about(&band))?
            } else {
                0
            };
            // The band found again by its index: the item stage went to the
            // parent, which may have moved or removed bands.
            let now = self.bands().get(i);
            if answer & CDRF_SKIPDEFAULT == 0
                && let Some(now) = &now
            {
                self.draw_band(dc, &m, now);
            }
            let band = now.unwrap_or(band);
            if m.style & rl::RBS_BANDBORDERS != 0 && !band.is(rl::RBBS_HIDDEN) {
                // The etched lines after a band and under its row.
                if r.r < c.r {
                    dc.edge(Rect { l: r.r, t: r.t, r: r.r + rl::BORDER, b: r.b }, EDGE_ETCHED, BF_LEFT);
                }
                if r.b < c.b {
                    dc.edge(Rect { l: r.l, t: r.b, r: r.r + rl::BORDER, b: r.b + rl::BORDER }, EDGE_ETCHED, BF_TOP);
                }
            }
            if answer & CDRF_NOTIFYPOSTPAINT != 0 {
                self.custom_draw(&mut nm, CDDS_ITEM | CDDS_POSTPAINT, dc, r, about(&band))?;
            }
        }
        if first & CDRF_NOTIFYPOSTPAINT != 0 {
            self.custom_draw(&mut nm, CDDS_POSTPAINT, dc, c, Drawn::ALL)?;
        }
        Ok(())
    }

    // -------------------------------------------------------- messages

    /// RB_MINIMIZEBAND, RB_MAXIMIZEBAND (`ideal`: to its ideal width, if it
    /// has one).
    fn resize_band(self, at: GuestPtr<Band>, minimize: bool, ideal: bool) -> Alive {
        let band = self.measured(&at.read());
        let m = self.metrics();
        let cx = if minimize {
            rl::min_width(&m, &band)
        } else if ideal && band.ideal > 0 {
            rl::header(&m, &band) + band.ideal
        } else {
            m.width
        };
        field!(at, Band.cx).set(cx as u32);
        self.relayout()
    }
}

/// A colour that a program set, unless it means the default one.
fn colour(set: Option<u32>) -> Option<u32> {
    set.filter(|&c| c != CLR_NONE && c != CLR_DEFAULT)
}

/// The chevron: its edge, and two small right-pointing arrows.
fn draw_chevron(dc: HDc, r: Rect, state: u32) {
    if state & STATE_SYSTEM_PRESSED != 0 {
        dc.edge(r, BDR_SUNKENOUTER, BF_RECT);
    } else if state & STATE_SYSTEM_HOTTRACKED != 0 {
        dc.edge(r, BDR_RAISEDINNER, BF_RECT);
    }
    let (x, y) = (r.l + r.width() / 2 - 3, r.t + 6);
    let dot = |x: i32, y: i32| dc.fill(Rect { l: x, t: y, r: x + 1, b: y + 1 }, COLOR_BTNTEXT);
    for x in [x, x + 4] {
        for d in 0..3 {
            dot(x + d, y + d);
            dot(x + d, y + 4 - d);
        }
    }
}

fn limited(what: &[u8]) {
    static NOTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !NOTED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        crate::log(&[b"comctl32: rebar ", what, b" (band dragging) is not implemented (D440)"]);
    }
}

/// A program's REBARINFO, if its size is right.
fn bar_info(lp: LParam) -> Option<GuestPtr<RebarInfo>> {
    let p: GuestPtr<RebarInfo> = lp.ptr();
    (!p.is_null() && field!(p, RebarInfo.cb_size).read() >= size_of::<RebarInfo>() as u32).then_some(p)
}

impl Control for Rebar {
    const CLASS: &'static [u16] = CLASS;
    const STYLE: u32 = 0x8;

    fn begin(c: Ctl<Rebar>, _made: GuestPtr<abi::CreateStructW>) {
        set!(c, Rebar.hot, None);
    }

    fn message(c: Ctl<Rebar>, m: Message) -> Alive<LResult> {
        let Message { wp, lp, .. } = m;
        // The band that wParam names, where it names one.
        let i = wp.wide() as usize;
        let band = c.bands().find(i);
        Ok(match m.id {
            WM_CREATE | WM_STYLECHANGED => {
                c.relayout()?;
                LResult::ZERO
            }
            WM_DESTROY => {
                c.bands().places().for_each(|at| field!(at, Band.text).get().free());
                c.bands().clear();
                LResult::ZERO
            }
            WM_SIZE => {
                if !get!(c, Rebar.sizing) {
                    c.relayout()?;
                }
                LResult::ZERO
            }
            WM_PAINT | WM_PRINTCLIENT => return c.painted(wp, |dc| c.paint(dc)),
            WM_ERASEBKGND => {
                let dc = HDc::from_wide(wp.wide());
                match c.bk() {
                    Some(bk) => dc.fill_rgb(c.client(), bk),
                    None => dc.fill(c.client(), COLOR_BTNFACE),
                }
                LResult::TRUE
            }
            WM_SETFONT => {
                c.set_font(HFont::from_wide(wp.wide()));
                c.relayout()?;
                LResult::ZERO
            }
            // The children's notifications and commands go to the parent.
            WM_NOTIFY | WM_COMMAND => return c.forward(m),
            WM_LBUTTONDOWN => {
                if let Some(i) = c.chevron_at(lp.point()) {
                    c.push_chevron(i, LParam::ZERO)?;
                }
                LResult::ZERO
            }
            WM_MOUSEMOVE => {
                if c.set_hot(c.chevron_at(lp.point())) {
                    c.track_leave();
                }
                LResult::ZERO
            }
            WM_MOUSELEAVE => {
                c.set_hot(None);
                LResult::ZERO
            }
            RB_INSERTBANDA | RB_INSERTBANDW => match Info::at(lp.ptr()) {
                Some(info) => c.insert(wp.int(), info, m.id == RB_INSERTBANDA)?.into(),
                None => LResult::ZERO,
            },
            // A rebar that ended meanwhile took the band with it.
            RB_DELETEBAND => c.delete(i).unwrap_or(true).into(),
            RB_GETBARINFO => match bar_info(lp) {
                Some(info) => {
                    field!(info, RebarInfo.himl).write(get!(c, Rebar.images).raw());
                    LResult::TRUE
                }
                None => LResult::ZERO,
            },
            RB_SETBARINFO => match bar_info(lp) {
                Some(info) => {
                    // RBIM_IMAGELIST.
                    if field!(info, RebarInfo.mask).read() & 1 != 0 {
                        let images = field!(info, RebarInfo.himl).read();
                        set!(c, Rebar.images, HImageList::from_wide(nt_types::wide(images)));
                    }
                    c.relayout()?;
                    LResult::TRUE
                }
                None => LResult::ZERO,
            },
            RB_SETBANDINFOA | RB_SETBANDINFOW => match Info::at(lp.ptr()) {
                Some(info) if band.is_some() => {
                    c.set_band(i, info, m.id == RB_SETBANDINFOA)?;
                    c.relayout()?;
                    LResult::TRUE
                }
                _ => LResult::ZERO,
            },
            RB_GETBANDINFOA | RB_GETBANDINFOW => match Info::at(lp.ptr()) {
                Some(info) if band.is_some() => {
                    c.get_band(i, info, m.id == RB_GETBANDINFOA);
                    LResult::TRUE
                }
                _ => LResult::ZERO,
            },
            RB_SETPARENT => LResult::window(c.notify_to(wp.to_window())),
            RB_HITTEST if lp.is_zero() => LResult::signed(-1),
            RB_HITTEST => {
                let hit: GuestPtr<RbHitTestInfo> = lp.ptr();
                let pt = field!(hit, RbHitTestInfo.pt).read();
                let (i, flags) = c.hit((pt.x, pt.y));
                let i = i.map_or(-1, |i| i as i32);
                field!(hit, RbHitTestInfo.flags).write(flags);
                field!(hit, RbHitTestInfo.band).write(i);
                LResult::signed(i)
            }
            RB_GETRECT => match band {
                Some(at) if !lp.is_zero() => {
                    lp.ptr().write(field!(at, Band.rect).read());
                    LResult::TRUE
                }
                _ => LResult::ZERO,
            },
            RB_GETBANDCOUNT => LResult::number(c.bands().len() as u64),
            RB_GETROWCOUNT => LResult::from(get!(c, Rebar.rows)),
            RB_GETROWHEIGHT => LResult::signed(band.map_or(0, |at| at.read().rect().height())),
            RB_IDTOINDEX => match c.bands().places().position(|at| field!(at, Band.id).read() == wp.uint()) {
                Some(i) => LResult::signed(i as i32),
                None => LResult::signed(-1),
            },
            RB_GETTOOLTIPS => LResult::window(get!(c, Rebar.tip).hwnd()),
            RB_SETTOOLTIPS => {
                set!(c, Rebar.tip, Tip::new(wp.to_window()));
                LResult::ZERO
            }
            RB_SETBKCOLOR | RB_SETTEXTCOLOR => {
                let place = if m.id == RB_SETBKCOLOR { field!(c.block, Rebar.bk) } else { field!(c.block, Rebar.fg) };
                let old = place.swap(Some(lp.uint()));
                c.redraw();
                LResult::from(old.unwrap_or(CLR_NONE))
            }
            RB_GETBKCOLOR => LResult::from(c.bk().unwrap_or(CLR_NONE)),
            RB_GETTEXTCOLOR => LResult::from(c.fg().unwrap_or(CLR_NONE)),
            RB_SIZETORECT => {
                if !lp.is_zero() {
                    // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE.
                    let r = from_abi(lp.ptr().read());
                    c.place(Hwnd::NULL, Rect { l: 0, t: 0, r: r.width(), b: r.height() }, 0x2 | 0x4 | 0x10);
                    c.alive()?;
                }
                c.relayout()?;
                LResult::TRUE
            }
            RB_GETBARHEIGHT => LResult::signed(get!(c, Rebar.height)),
            RB_MINIMIZEBAND | RB_MAXIMIZEBAND => {
                if let Some(at) = band {
                    c.resize_band(at, m.id == RB_MINIMIZEBAND, !lp.is_zero())?;
                }
                LResult::ZERO
            }
            RB_GETBANDBORDERS => {
                if let Some(at) = band
                    && !lp.is_zero()
                {
                    let band = c.measured(&at.read());
                    let edge = if band.style & rl::RBBS_CHILDEDGE != 0 { rl::CHILD_EDGE } else { 0 };
                    let header = rl::header(&c.metrics(), &band);
                    lp.ptr().write(to_abi(Rect { l: header, t: edge, r: 0, b: edge }));
                }
                LResult::ZERO
            }
            RB_SHOWBAND => {
                let Some(at) = band else { return Ok(LResult::ZERO) };
                let style = field!(at, Band.style);
                let others = style.get() & !rl::RBBS_HIDDEN;
                style.set(others | if lp.is_zero() { rl::RBBS_HIDDEN } else { 0 });
                c.relayout()?;
                LResult::TRUE
            }
            RB_SETPALETTE => {
                LResult::number(field!(c.block, Rebar.palette).swap(HPalette::from_wide(lp.wide())).wide())
            }
            RB_GETPALETTE => LResult::number(get!(c, Rebar.palette).wide()),
            RB_MOVEBAND => {
                let to = lp.wide() as usize;
                if band.is_none() || to >= c.bands().len() {
                    return Ok(LResult::ZERO);
                }
                c.bands().shift(i, to);
                c.relayout()?;
                LResult::TRUE
            }
            RB_GETBANDMARGINS => {
                if !lp.is_zero() {
                    lp.ptr().write(abi::Rect::default());
                }
                LResult::ZERO
            }
            RB_SETEXTENDEDSTYLE => {
                let old = get!(c, Rebar.ex_style);
                let mask = if wp.is_zero() { u32::MAX } else { wp.uint() };
                set!(c, Rebar.ex_style, (old & !mask) | (lp.uint() & mask));
                LResult::from(old)
            }
            RB_GETEXTENDEDSTYLE => LResult::from(get!(c, Rebar.ex_style)),
            RB_PUSHCHEVRON => {
                c.push_chevron(i, lp)?;
                LResult::ZERO
            }
            RB_SETBANDWIDTH => {
                let Some(at) = band else { return Ok(LResult::ZERO) };
                field!(at, Band.cx).set(lp.uint());
                c.relayout()?;
                LResult::TRUE
            }
            RB_BEGINDRAG | RB_ENDDRAG | RB_DRAGMOVE => {
                limited(b"RB_BEGINDRAG, RB_DRAGMOVE and RB_ENDDRAG");
                LResult::ZERO
            }
            CCM_SETUNICODEFORMAT | CCM_GETUNICODEFORMAT => LResult::TRUE,
            WM_NCDESTROY | WM_GETFONT | WM_NOTIFYFORMAT | CCM_GETVERSION | CCM_SETWINDOWTHEME => c.default(m),
            _ => c.default_proc(m),
        })
    }
}
