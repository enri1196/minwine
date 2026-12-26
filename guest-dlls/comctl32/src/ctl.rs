//! What the common-control window classes share (D440): the per-window
//! block, item arrays, notifications to the parent, text copies (ANSI
//! and Unicode) and classic drawing.
//!
//! Each class has 8 window extra bytes holding the address of its block, a
//! zeroed heap block of 8-byte slots made at WM_NCCREATE and freed at
//! WM_NCDESTROY. It begins with [`ControlCommon`]: the window notifications
//! go to (CREATESTRUCT's parent, as Windows' controls keep it), the font,
//! the parent's notification format and the window itself.
//!
//! A block is reached through `GuestPtr` projections and copied in and
//! out, never borrowed (D688 rule 1): a control's code sends messages to
//! the parent between its uses, and the program may send messages back or
//! destroy the control (WM_NCDESTROY frees the block) while it waits.

use core::marker::PhantomData;
use core::mem::size_of;

use crate::imports::{self as im, HeapBlock};
use controls::theme::Rect;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, Pod};
use nt_types::abi::{self, CreateStructW, Msg, NmCustomDraw, NmHdr, NmMouse, Point, TextMetricW, TtToolInfoW};

pub(crate) const WM_CREATE: u32 = 0x01;
pub(crate) const WM_DESTROY: u32 = 0x02;
pub(crate) const WM_SIZE: u32 = 0x05;
pub(crate) const WM_SETFOCUS: u32 = 0x07;
pub(crate) const WM_KILLFOCUS: u32 = 0x08;
pub(crate) const WM_SETTEXT: u32 = 0x0C;
pub(crate) const WM_GETTEXT: u32 = 0x0D;
pub(crate) const WM_GETTEXTLENGTH: u32 = 0x0E;
pub(crate) const WM_PAINT: u32 = 0x0F;
pub(crate) const WM_ERASEBKGND: u32 = 0x14;
pub(crate) const WM_MOUSEACTIVATE: u32 = 0x21;
pub(crate) const WM_DRAWITEM: u32 = 0x2B;
pub(crate) const WM_SETFONT: u32 = 0x30;
pub(crate) const WM_GETFONT: u32 = 0x31;
pub(crate) const WM_NOTIFY: u32 = 0x4E;
pub(crate) const WM_NOTIFYFORMAT: u32 = 0x55;
pub(crate) const WM_STYLECHANGED: u32 = 0x7D;
pub(crate) const WM_NCCREATE: u32 = 0x81;
pub(crate) const WM_NCDESTROY: u32 = 0x82;
pub(crate) const WM_NCHITTEST: u32 = 0x84;
pub(crate) const WM_GETDLGCODE: u32 = 0x87;
pub(crate) const WM_KEYDOWN: u32 = 0x100;
pub(crate) const WM_COMMAND: u32 = 0x111;
pub(crate) const WM_TIMER: u32 = 0x113;
pub(crate) const WM_HSCROLL: u32 = 0x114;
pub(crate) const WM_VSCROLL: u32 = 0x115;
pub(crate) const WM_MOUSEFIRST: u32 = 0x200;
pub(crate) const WM_MOUSEMOVE: u32 = 0x200;
pub(crate) const WM_LBUTTONDOWN: u32 = 0x201;
pub(crate) const WM_LBUTTONUP: u32 = 0x202;
pub(crate) const WM_LBUTTONDBLCLK: u32 = 0x203;
pub(crate) const WM_RBUTTONDOWN: u32 = 0x204;
pub(crate) const WM_RBUTTONUP: u32 = 0x205;
pub(crate) const WM_RBUTTONDBLCLK: u32 = 0x206;
pub(crate) const WM_MBUTTONDOWN: u32 = 0x207;
pub(crate) const WM_MOUSEWHEEL: u32 = 0x20A;
pub(crate) const WM_MOUSELAST: u32 = 0x20E;
pub(crate) const WM_CAPTURECHANGED: u32 = 0x215;
pub(crate) const WM_MOUSELEAVE: u32 = 0x2A3;
pub(crate) const WM_PRINTCLIENT: u32 = 0x318;

pub(crate) const CCM_SETBKCOLOR: u32 = 0x2001;
pub(crate) const CCM_SETUNICODEFORMAT: u32 = 0x2005;
pub(crate) const CCM_GETUNICODEFORMAT: u32 = 0x2006;
pub(crate) const CCM_GETVERSION: u32 = 0x2008;
pub(crate) const CCM_SETWINDOWTHEME: u32 = 0x200B;

pub(crate) const NM_CLICK: i32 = -2;
pub(crate) const NM_DBLCLK: i32 = -3;
pub(crate) const NM_RETURN: i32 = -4;
pub(crate) const NM_RCLICK: i32 = -5;
pub(crate) const NM_RDBLCLK: i32 = -6;
pub(crate) const NM_SETFOCUS: i32 = -7;
pub(crate) const NM_KILLFOCUS: i32 = -8;
pub(crate) const NM_CUSTOMDRAW: i32 = -12;
pub(crate) const NM_RELEASEDCAPTURE: i32 = -16;
pub(crate) const NM_TOOLTIPSCREATED: i32 = -19;
pub(crate) const NM_LDOWN: i32 = -20;

pub(crate) const CDDS_PREPAINT: u32 = 0x1;
pub(crate) const CDDS_POSTPAINT: u32 = 0x2;
pub(crate) const CDDS_PREERASE: u32 = 0x3;
pub(crate) const CDDS_POSTERASE: u32 = 0x4;
pub(crate) const CDDS_ITEM: u32 = 0x10000;
pub(crate) const CDRF_SKIPDEFAULT: u64 = 0x4;
pub(crate) const CDRF_NOTIFYPOSTPAINT: u64 = 0x10;
pub(crate) const CDRF_NOTIFYITEMDRAW: u64 = 0x20;
pub(crate) const CDRF_NOTIFYPOSTERASE: u64 = 0x40;
pub(crate) const CDIS_SELECTED: u32 = 0x1;
pub(crate) const CDIS_DISABLED: u32 = 0x4;
pub(crate) const CDIS_FOCUS: u32 = 0x10;
pub(crate) const CDIS_CHECKED: u32 = 0x8;
pub(crate) const CDIS_HOT: u32 = 0x40;
pub(crate) const CDIS_MARKED: u32 = 0x80;
pub(crate) const CDIS_INDETERMINATE: u32 = 0x100;

pub(crate) const GWL_STYLE: i32 = -16;
pub(crate) const GWL_EXSTYLE: i32 = -20;
pub(crate) const WS_DISABLED: u32 = 0x0800_0000;

pub(crate) const COLOR_WINDOW: i32 = 5;
pub(crate) const COLOR_WINDOWTEXT: i32 = 8;
pub(crate) const COLOR_HIGHLIGHT: i32 = 13;
pub(crate) const COLOR_HIGHLIGHTTEXT: i32 = 14;
pub(crate) const COLOR_BTNFACE: i32 = 15;
pub(crate) const COLOR_BTNSHADOW: i32 = 16;
pub(crate) const COLOR_GRAYTEXT: i32 = 17;
pub(crate) const COLOR_BTNTEXT: i32 = 18;
pub(crate) const COLOR_BTNHIGHLIGHT: i32 = 20;
pub(crate) const COLOR_INFOTEXT: i32 = 23;
pub(crate) const COLOR_INFOBK: i32 = 24;

pub(crate) const BDR_RAISEDOUTER: u32 = 0x1;
pub(crate) const BDR_SUNKENOUTER: u32 = 0x2;
pub(crate) const EDGE_RAISED: u32 = 0x5;
pub(crate) const EDGE_SUNKEN: u32 = 0xA;
pub(crate) const EDGE_ETCHED: u32 = 0x6;
pub(crate) const BF_LEFT: u32 = 0x1;
pub(crate) const BF_TOP: u32 = 0x2;
pub(crate) const BF_RIGHT: u32 = 0x4;
pub(crate) const BF_BOTTOM: u32 = 0x8;
pub(crate) const BF_RECT: u32 = 0xF;
pub(crate) const BF_SOFT: u32 = 0x1000;

pub(crate) const DT_CENTER: u32 = 0x1;
pub(crate) const DT_RIGHT: u32 = 0x2;
pub(crate) const DT_VCENTER: u32 = 0x4;
pub(crate) const DT_WORDBREAK: u32 = 0x10;
pub(crate) const DT_SINGLELINE: u32 = 0x20;
pub(crate) const DT_NOCLIP: u32 = 0x100;
pub(crate) const DT_CALCRECT: u32 = 0x400;
pub(crate) const DT_NOPREFIX: u32 = 0x800;
pub(crate) const DT_END_ELLIPSIS: u32 = 0x8000;

pub(crate) const TRANSPARENT: i32 = 1;

/// `LPSTR_TEXTCALLBACK`, -1 as an address of the program's width widens (D1347).
pub(crate) const TEXT_CALLBACK: u64 = nt_types::wide(nt_types::narrow(u64::MAX));

// ------------------------------------------------------------ the block

nt_types::abi_struct! {
    // Before: slots `S_PARENT` 0, `S_FONT` 1, `S_ANSI` 2, `S_SELF` 3 and
    // `S_FIRST` 4.
    #[layout(size = 32, no_padding)]
    /// The head every block has, its first four slots.
    #[repr(C)]
    pub(crate) struct ControlCommon {
        /// The window notifications go to.
        pub parent: u64 = 0,
        /// WM_SETFONT's font (0: DEFAULT_GUI_FONT).
        pub font: u64 = 8,
        /// 1 when the parent asked for ANSI notifications (NFR_ANSI).
        pub ansi: u64 = 16,
        /// The control's own window.
        pub hwnd: u64 = 24,
    }
}

/// [`ControlCommon`]'s fields, as [`common`] and [`set_common`] take them.
pub(crate) mod cc {
    use super::ControlCommon;
    use guest_common::field;
    use guest_common::ptr::GuestPtr;

    type Common = GuestPtr<ControlCommon>;

    pub(crate) fn parent(c: Common) -> GuestPtr<u64> {
        field!(c, ControlCommon.parent)
    }
    pub(crate) fn font(c: Common) -> GuestPtr<u64> {
        field!(c, ControlCommon.font)
    }
    pub(crate) fn ansi(c: Common) -> GuestPtr<u64> {
        field!(c, ControlCommon.ansi)
    }
    pub(crate) fn hwnd(c: Common) -> GuestPtr<u64> {
        field!(c, ControlCommon.hwnd)
    }
}

/// The window's block (0 before WM_NCCREATE and after WM_NCDESTROY).
pub(crate) fn block(h: u64) -> u64 {
    im::GetWindowLongPtrW(h, 0)
}

/// A field ([`cc`]) of block `b`'s [`ControlCommon`]; 0 without a block.
pub(crate) fn common(b: u64, field: fn(GuestPtr<ControlCommon>) -> GuestPtr<u64>) -> u64 {
    if b == 0 { 0 } else { field(GuestPtr::new(b)).read() }
}

/// Set a field ([`cc`]) of block `b`'s [`ControlCommon`]; nothing without
/// a block.
pub(crate) fn set_common(b: u64, field: fn(GuestPtr<ControlCommon>) -> GuestPtr<u64>, v: u64) {
    if b != 0 {
        field(GuestPtr::new(b)).write(v);
    }
}

/// WM_NCCREATE: a block of `slots` slots, the parent from CREATESTRUCT
/// (`cs`), and the notification format the parent asks for
/// (WM_NOTIFYFORMAT NF_QUERY). False when there is no memory.
pub(crate) fn create_block(h: u64, cs: u64, slots: u64) -> bool {
    let Some(b) = HeapBlock::new_zeroed(8 * slots) else { return false };
    // The window's until WM_NCDESTROY (`destroy_block`).
    let b = b.into_raw();
    im::SetWindowLongPtrW(h, 0, b);
    let parent = field!(GuestPtr::<CreateStructW>::new(cs), CreateStructW.hwnd_parent).read();
    set_common(b, cc::parent, nt_types::wide(parent));
    set_common(b, cc::hwnd, h);
    if parent != 0 {
        // NF_QUERY; NFR_ANSI is 1.
        let f = im::SendMessageW(nt_types::wide(parent), WM_NOTIFYFORMAT, h, 3);
        set_common(b, cc::ansi, u64::from(f == 1));
    }
    true
}

/// WM_NCDESTROY: the block goes.
pub(crate) fn destroy_block(h: u64) {
    let b = HeapBlock::from_raw(block(h));
    im::SetWindowLongPtrW(h, 0, 0);
    drop(b);
}

/// The font a control draws with: WM_SETFONT's, else DEFAULT_GUI_FONT.
pub(crate) fn font(b: u64) -> u64 {
    match common(b, cc::font) {
        0 => im::GetStockObject(17),
        f => f,
    }
}

/// WM_NOTIFYFORMAT for a control: NF_QUERY from a child of its own (a
/// tooltip) answers what the control's parent asked for; NF_REQUERY asks
/// the parent again.
pub(crate) fn notify_format(h: u64, b: u64, lp: u64) -> u64 {
    if lp == 4 {
        let parent = common(b, cc::parent);
        let f = if parent != 0 { im::SendMessageW(parent, WM_NOTIFYFORMAT, h, 3) } else { 2 };
        set_common(b, cc::ansi, u64::from(f == 1));
    }
    if common(b, cc::ansi) != 0 { 1 } else { 2 }
}

// ------------------------------------------------------------ item arrays

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// Where a store's items are, how many there are and how many the items
    /// block holds: three slots of a block.
    #[repr(C)]
    pub(crate) struct ItemSlots {
        pub items: u64 = 0,
        pub len: u64 = 8,
        pub cap: u64 = 16,
    }
}

/// A growable array of `T`s whose [`ItemSlots`] are in a block, with the
/// layout and growth the controls' item arrays had before step 7 (zeroed
/// items blocks of the stride times 8, 16, 32, ... items), so a control's
/// items moved onto it without changing a block or an items block. The
/// stride is `size_of::<T>()`, plus the bytes a store's items carry after
/// their `T` ([`with_tail`](Self::with_tail): the tab control's program
/// data, whose size TCM_SETITEMEXTRA sets at run time).
///
/// The items block is comctl32's own process-heap block, whose address no
/// program is given. Like the block it is reached through `GuestPtr` and
/// copied in and out, never borrowed, and read again after every call out
/// of the DLL (D688 rule 1). It is not a `Vec`: the vector would live in
/// the block, which a program can reach through the window's extra bytes,
/// and would be borrowed there.
pub(crate) struct Items<T> {
    slots: GuestPtr<ItemSlots>,
    /// The bytes each item carries after its `T` (0 for most stores).
    tail: u64,
    _t: PhantomData<fn() -> T>,
}

impl<T> Clone for Items<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Items<T> {}

impl<T: Pod> Items<T> {
    /// The store at `slots` (a typed block's field).
    pub(crate) fn new(slots: GuestPtr<ItemSlots>) -> Items<T> {
        Items::with_tail(slots, 0)
    }

    /// The store at `slots` whose items each carry `tail` bytes after
    /// their `T` ([`tail`](Self::tail)), copied raw.
    pub(crate) fn with_tail(slots: GuestPtr<ItemSlots>, tail: u64) -> Items<T> {
        Items { slots, tail, _t: PhantomData }
    }

    fn items(self) -> GuestPtr<u64> {
        field!(self.slots, ItemSlots.items)
    }

    fn count(self) -> GuestPtr<u64> {
        field!(self.slots, ItemSlots.len)
    }

    fn cap(self) -> GuestPtr<u64> {
        field!(self.slots, ItemSlots.cap)
    }

    const SIZE: u64 = size_of::<T>() as u64;

    /// One item's bytes: its `T` and its tail.
    fn stride(self) -> u64 {
        Self::SIZE + self.tail
    }

    pub(crate) fn len(self) -> usize {
        self.count().read() as usize
    }

    /// The items block's address (0 while it has none): the array a
    /// program is given by TBM_GETPTICS (D743), valid until the items change.
    pub(crate) fn base(self) -> u64 {
        self.items().read()
    }

    /// Item `i` (below [`len`](Self::len); the caller checks).
    pub(crate) fn at(self, i: usize) -> GuestPtr<T> {
        GuestPtr::<T>::new(self.items().read() + self.stride() * i as u64)
    }

    /// The bytes item `i` carries after its `T` (as [`at`](Self::at)).
    pub(crate) fn tail(self, i: usize) -> GuestPtr<u8> {
        self.at(i).add(1).cast()
    }

    /// Item `i` copied out; `None` past the end.
    pub(crate) fn get(self, i: usize) -> Option<T> {
        (i < self.len()).then(|| self.at(i).read())
    }

    /// A zeroed item inserted at `i` (clamped to the end); `None` without
    /// memory.
    pub(crate) fn insert(self, i: usize) -> Option<GuestPtr<T>> {
        let n = self.len();
        let i = i.min(n);
        let cap = self.cap().read() as usize;
        if n == cap {
            let new_cap = (cap * 2).max(8);
            let items = HeapBlock::new_zeroed(self.stride() * new_cap as u64)?;
            if let Some(old) = HeapBlock::from_raw(self.items().read()) {
                ptr::copy(items.addr(), old.addr(), self.stride() * n as u64);
            }
            // The block's slots own the items until `clear`.
            self.items().write(items.into_raw());
            self.cap().write(new_cap as u64);
        }
        let at = self.at(i);
        ptr::copy(self.at(i + 1).addr(), at.addr(), self.stride() * (n - i) as u64);
        ptr::fill(at.addr(), self.stride(), 0);
        self.count().write(n as u64 + 1);
        Some(at)
    }

    /// Item `i` out (the caller freed what it owned).
    pub(crate) fn remove(self, i: usize) {
        let n = self.len();
        if i >= n {
            return;
        }
        let at = self.at(i);
        ptr::copy(at.addr(), self.at(i + 1).addr(), self.stride() * (n - i - 1) as u64);
        self.count().write(n as u64 - 1);
    }

    /// Every item out and the memory freed.
    pub(crate) fn clear(self) {
        drop(HeapBlock::from_raw(self.items().read()));
        self.items().write(0);
        self.count().write(0);
        self.cap().write(0);
    }

    /// Move item `from` to `to`.
    pub(crate) fn shift(self, from: usize, to: usize) {
        let n = self.len();
        if from >= n || to >= n || from == to {
            return;
        }
        let item = self.at(from).read();
        // The tail, up to 256 bytes, as the item arrays moved an item's
        // bytes before step 7.
        let mut tail = [0u8; 256];
        let tail = &mut tail[..(self.tail as usize).min(256)];
        ptr::read_bytes_into(self.tail(from), tail);
        if from < to {
            ptr::copy(self.at(from).addr(), self.at(from + 1).addr(), self.stride() * (to - from) as u64);
        } else {
            ptr::copy(self.at(to + 1).addr(), self.at(to).addr(), self.stride() * (from - to) as u64);
        }
        self.at(to).write(item);
        ptr::write_bytes(self.tail(to), tail);
    }
}

// ------------------------------------------------------------ text

/// A heap copy of the NUL-terminated string at `p`: Unicode, or ANSI
/// converted (code page CP_ACP). 0 for a NULL or callback pointer, or
/// without memory. The copy is the item's that stores it, until
/// [`free_text`].
pub(crate) fn dup(p: u64, ansi: bool) -> u64 {
    if p == 0 || p == TEXT_CALLBACK {
        return 0;
    }
    let copy = if ansi {
        let n = im::MultiByteToWideChar(0, 0, p, -1, 0, 0);
        if n <= 0 {
            return 0;
        }
        HeapBlock::new_zeroed(2 * n as u64).inspect(|w| {
            im::MultiByteToWideChar(0, 0, p, -1, w.addr(), n);
        })
    } else {
        HeapBlock::from_units(ptr::wide_str(GuestPtr::new(p)).iter())
    };
    copy.map_or(0, HeapBlock::into_raw)
}

/// A [`dup`] copy freed (not a callback marker).
pub(crate) fn free_text(p: u64) {
    if p != TEXT_CALLBACK {
        drop(HeapBlock::from_raw(p));
    }
}

/// The length of a heap string (0 for none).
pub(crate) fn len(p: u64) -> usize {
    if p == 0 || p == TEXT_CALLBACK { 0 } else { ptr::wcslen(p) }
}

/// Copy heap string `src` into the caller's buffer `dst` of `max`
/// characters (Unicode, or ANSI converted), NUL-terminated and cut to
/// fit; the characters copied.
pub(crate) fn put(dst: u64, max: i32, src: u64, ansi: bool) -> usize {
    if dst == 0 || max <= 0 {
        return 0;
    }
    let n = len(src).min(max as usize - 1);
    if ansi {
        let w = if n > 0 { im::WideCharToMultiByte(0, 0, src, n as i32, dst, max - 1, 0, 0) } else { 0 };
        let w = w.max(0) as u64;
        GuestPtr::<u8>::new(dst).add(w as usize).write(0);
        return w as usize;
    }
    if n > 0 {
        ptr::copy(dst, src, 2 * n as u64);
    }
    GuestPtr::<u16>::new(dst).add(n).write(0);
    n
}

/// A string's width and height in `font`.
pub(crate) fn extent(h: u64, font: u64, s: u64, n: usize) -> (i32, i32) {
    let hdc = im::GetDC(h);
    let old = im::SelectObject(hdc, font);
    let mut size = [0i32; 2];
    if n > 0 {
        im::GetTextExtentPoint32W(hdc, s, n as i32, ptr::addr_of(&mut size));
    }
    let mut tm = TextMetricW::default();
    let tp = GuestPtr::of(&mut tm);
    im::GetTextMetricsW(hdc, tp.addr());
    im::SelectObject(hdc, old);
    im::ReleaseDC(h, hdc);
    (size[0], field!(tp, TextMetricW.height).read())
}

/// The font's height (TEXTMETRIC.tmHeight).
pub(crate) fn font_height(h: u64, font: u64) -> i32 {
    extent(h, font, 0, 0).1
}

// ------------------------------------------------------------ rectangles and points

pub(crate) fn from_abi(r: abi::Rect) -> Rect {
    Rect { l: r.left, t: r.top, r: r.right, b: r.bottom }
}

fn to_abi(r: Rect) -> abi::Rect {
    abi::Rect { left: r.l, top: r.t, right: r.r, bottom: r.b }
}

/// The RECT at `p`.
pub(crate) fn read_rect(p: u64) -> Rect {
    from_abi(GuestPtr::<abi::Rect>::new(p).read())
}

/// `r` stored as the RECT at `p` (its 16 bytes, as before).
pub(crate) fn write_rect(p: u64, r: Rect) {
    GuestPtr::<abi::Rect>::new(p).write(to_abi(r));
}

pub(crate) fn arr(r: Rect) -> [i32; 4] {
    [r.l, r.t, r.r, r.b]
}

pub(crate) fn client(h: u64) -> Rect {
    let mut r = [0i32; 4];
    im::GetClientRect(h, ptr::addr_of(&mut r));
    Rect { l: r[0], t: r[1], r: r[2], b: r[3] }
}

/// A mouse message's point.
pub(crate) fn point(lp: u64) -> (i32, i32) {
    (i32::from(lp as u16 as i16), i32::from((lp >> 16) as u16 as i16))
}

pub(crate) fn pack(x: i32, y: i32) -> u64 {
    u64::from(x as u16) | (u64::from(y as u16) << 16)
}

/// The cursor in `h`'s client coordinates.
pub(crate) fn cursor_in(h: u64) -> (i32, i32) {
    let mut pt = [0i32; 2];
    im::GetCursorPos(ptr::addr_of(&mut pt));
    im::ScreenToClient(h, ptr::addr_of(&mut pt));
    (pt[0], pt[1])
}

pub(crate) fn style(h: u64) -> u32 {
    im::GetWindowLongW(h, GWL_STYLE)
}

// ------------------------------------------------------------ notifications

/// NMHDR at `nm`: from `h`, its control id, `code`; sent as WM_NOTIFY to
/// the block's parent. The answer.
pub(crate) fn notify(h: u64, nm: u64, code: i32) -> u64 {
    let b = block(h);
    let parent = common(b, cc::parent);
    let id = im::GetDlgCtrlID(h) as u32 as u64;
    // Field stores: NMHDR's first 20 bytes, its tail padding as the
    // caller's structure has it (D688 rule 10).
    let p = GuestPtr::<NmHdr>::new(nm);
    field!(p, NmHdr.hwnd_from).write(nt_types::narrow(h));
    field!(p, NmHdr.id_from).write(nt_types::narrow(id));
    field!(p, NmHdr.code).write(code as u32);
    if parent == 0 {
        return 0;
    }
    im::SendMessageW(parent, WM_NOTIFY, id, nm)
}

/// A bare NMHDR notification.
pub(crate) fn notify_code(h: u64, code: i32) -> u64 {
    let mut nm = NmHdr::default();
    notify(h, GuestPtr::of(&mut nm).addr(), code)
}

/// NM_CLICK and the others with an NMMOUSE: the item, its data and the
/// point.
pub(crate) fn notify_mouse(h: u64, code: i32, item: u64, data: u64, pt: (i32, i32), hit: u64) -> u64 {
    let mut nm = NmMouse {
        item_spec: nt_types::narrow(item),
        item_data: nt_types::narrow(data),
        pt: Point { x: pt.0, y: pt.1 },
        hit_info: nt_types::narrow(hit),
        ..NmMouse::default()
    };
    notify(h, GuestPtr::of(&mut nm).addr(), code)
}

/// One NM_CUSTOMDRAW stage with an NMCUSTOMDRAW of `size` bytes at `nm`
/// (the caller's larger structure begins with it). Field stores: the holes
/// and the caller's tail keep what the stage before left there (D688 rule
/// 10).
#[allow(clippy::too_many_arguments)]
pub(crate) fn custom_draw(h: u64, nm: u64, stage: u32, hdc: u64, r: Rect, item: u64, state: u32, lparam: u64) -> u64 {
    let p = GuestPtr::<NmCustomDraw>::new(nm);
    field!(p, NmCustomDraw.draw_stage).write(stage);
    field!(p, NmCustomDraw.hdc).write(nt_types::narrow(hdc));
    field!(p, NmCustomDraw.rc).write(to_abi(r));
    field!(p, NmCustomDraw.item_spec).write(nt_types::narrow(item));
    field!(p, NmCustomDraw.item_state).write(state);
    field!(p, NmCustomDraw.item_lparam).write(nt_types::narrow(lparam));
    notify(h, nm, NM_CUSTOMDRAW)
}

/// Forward a notification or command from a window of the control's own
/// (its tooltip, a band's child) to the control's parent.
pub(crate) fn forward(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    let parent = common(block(h), cc::parent);
    if parent == 0 { 0 } else { im::SendMessageW(parent, m, wp, lp) }
}

// ------------------------------------------------------------ drawing

/// Paint through `f(hdc)`: in wParam's DC when there is one (WM_PRINTCLIENT,
/// and WM_PAINT with a DC as Windows' common controls take it), else
/// between BeginPaint and EndPaint.
pub(crate) fn paint(h: u64, wp: u64, f: impl FnOnce(u64)) -> u64 {
    if wp != 0 {
        f(wp);
        return 0;
    }
    let mut ps = [0u8; 72];
    let hdc = im::BeginPaint(h, ptr::addr_of(&mut ps));
    if hdc != 0 {
        f(hdc);
    }
    im::EndPaint(h, ptr::addr_of(&mut ps));
    0
}

pub(crate) fn fill(hdc: u64, r: Rect, color: i32) {
    let mut a = arr(r);
    im::FillRect(hdc, ptr::addr_of(&mut a), im::GetSysColorBrush(color));
}

pub(crate) fn fill_rgb(hdc: u64, r: Rect, rgb: u32) {
    let brush = im::CreateSolidBrush(rgb);
    let mut a = arr(r);
    im::FillRect(hdc, ptr::addr_of(&mut a), brush);
    im::DeleteObject(brush);
}

pub(crate) fn edge(hdc: u64, r: Rect, kind: u32, flags: u32) {
    let mut a = arr(r);
    im::DrawEdge(hdc, ptr::addr_of(&mut a), kind, flags);
}

pub(crate) fn frame(hdc: u64, r: Rect, color: i32) {
    let mut a = arr(r);
    im::FrameRect(hdc, ptr::addr_of(&mut a), im::GetSysColorBrush(color));
}

/// Text `s` (`n` characters) in `r` with DrawText `format`, transparent.
pub(crate) fn text(hdc: u64, r: Rect, s: u64, n: usize, format: u32, color: u32) {
    if s == 0 || n == 0 {
        return;
    }
    let mut a = arr(r);
    im::SetBkMode(hdc, TRANSPARENT);
    im::SetTextColor(hdc, color);
    im::DrawTextW(hdc, s, n as i32, ptr::addr_of(&mut a), format);
}

/// Disabled text: the highlight under, shifted, then the shadow.
pub(crate) fn text_disabled(hdc: u64, r: Rect, s: u64, n: usize, format: u32) {
    let moved = Rect { l: r.l + 1, t: r.t + 1, r: r.r + 1, b: r.b + 1 };
    text(hdc, moved, s, n, format, im::GetSysColor(COLOR_BTNHIGHLIGHT));
    text(hdc, r, s, n, format, im::GetSysColor(COLOR_BTNSHADOW));
}

/// A line from (x0, y0) to (x1, y1) in a system colour.
pub(crate) fn line(hdc: u64, x0: i32, y0: i32, x1: i32, y1: i32, color: i32) {
    let pen = im::CreatePen(0, 1, im::GetSysColor(color));
    let old = im::SelectObject(hdc, pen);
    im::MoveToEx(hdc, x0, y0, 0);
    im::LineTo(hdc, x1, y1);
    im::SelectObject(hdc, old);
    im::DeleteObject(pen);
}

/// A small down-pointing arrow centred on (cx, cy): rows of 7, 5, 3 and 1
/// pixels.
pub(crate) fn down_arrow(hdc: u64, cx: i32, cy: i32, color: i32) {
    for i in 0..4 {
        let w = 3 - i;
        let y = cy - 2 + i;
        fill(hdc, Rect { l: cx - w, t: y, r: cx + w + 1, b: y + 1 }, color);
    }
}

/// The parent's background under the control: WM_ERASEBKGND and
/// WM_PRINTCLIENT sent to the parent with the DC's origin at the
/// parent's client origin (as uxtheme's DrawThemeParentBackground).
pub(crate) fn parent_background(h: u64, hdc: u64) {
    let parent = im::GetParent(h);
    if parent == 0 {
        return;
    }
    let mut origin = [0i32; 2];
    im::MapWindowPoints(h, parent, ptr::addr_of(&mut origin), 1);
    let saved = im::SaveDC(hdc);
    im::OffsetWindowOrgEx(hdc, origin[0], origin[1], 0);
    im::SendMessageW(parent, WM_ERASEBKGND, hdc, 0);
    im::SendMessageW(parent, WM_PRINTCLIENT, hdc, 4);
    im::RestoreDC(hdc, saved);
}

/// Invalidate the whole control (erased).
pub(crate) fn redraw(h: u64) {
    im::InvalidateRect(h, 0, 1);
}

pub(crate) fn redraw_rect(h: u64, r: Rect) {
    let mut a = arr(r);
    im::InvalidateRect(h, ptr::addr_of(&mut a), 1);
}

/// Ask for WM_MOUSELEAVE (TME_LEAVE).
pub(crate) fn track_leave(h: u64) {
    let mut tme = abi::TrackMouseEvent {
        cb_size: size_of::<abi::TrackMouseEvent>() as u32,
        flags: 2,
        hwnd_track: nt_types::narrow(h),
        ..abi::TrackMouseEvent::default()
    };
    im::TrackMouseEvent(ptr::addr_of(&mut tme));
}

// ------------------------------------------------------------ tooltips of the controls

/// TTM_ADDTOOLW, TTM_DELTOOLW, TTM_NEWTOOLRECTW, TTM_RELAYEVENT.
pub(crate) const TTM_ADDTOOLW: u32 = 0x432;
pub(crate) const TTM_DELTOOLW: u32 = 0x433;
pub(crate) const TTM_NEWTOOLRECTW: u32 = 0x434;
pub(crate) const TTM_RELAYEVENT: u32 = 0x407;
pub(crate) const TTM_GETTOOLCOUNT: u32 = 0x40D;
pub(crate) const TTM_ENUMTOOLSW: u32 = 0x43A;

/// Make a control's own tooltip window (TCS_TOOLTIPS, TBSTYLE_TOOLTIPS,
/// RBS_TOOLTIPS): owned by the control, never activated.
pub(crate) fn make_tooltip(h: u64) -> u64 {
    let class: [u16; 17] = crate::tooltip::CLASS;
    let inst = im::GetWindowLongPtrW(h, -6);
    im::CreateWindowExW(0, class.as_ptr() as u64, 0, 0x2, 0, 0, 0, 0, h, 0, inst, 0)
}

/// A tool of window `h`, id `id`, at `r`, with its text asked of `h`
/// (LPSTR_TEXTCALLBACK): added, or its rectangle updated.
pub(crate) fn set_tool(tip: u64, h: u64, id: u64, r: Rect, add: bool) {
    if tip == 0 {
        return;
    }
    let mut ti = TtToolInfoW {
        cb_size: size_of::<TtToolInfoW>() as u32,
        hwnd: nt_types::narrow(h),
        id: nt_types::narrow(id),
        rect: to_abi(r),
        text: nt_types::narrow(TEXT_CALLBACK),
        ..TtToolInfoW::default()
    };
    im::SendMessageW(tip, if add { TTM_ADDTOOLW } else { TTM_NEWTOOLRECTW }, 0, GuestPtr::of(&mut ti).addr());
}

pub(crate) fn del_tool(tip: u64, h: u64, id: u64) {
    if tip == 0 {
        return;
    }
    let mut ti = TtToolInfoW {
        cb_size: size_of::<TtToolInfoW>() as u32,
        hwnd: nt_types::narrow(h),
        id: nt_types::narrow(id),
        ..TtToolInfoW::default()
    };
    im::SendMessageW(tip, TTM_DELTOOLW, 0, GuestPtr::of(&mut ti).addr());
}

/// Hand a mouse message to the control's tooltip (TTM_RELAYEVENT's MSG).
pub(crate) fn relay(tip: u64, h: u64, m: u32, wp: u64, lp: u64) {
    if tip == 0 || !(WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m) {
        return;
    }
    let mut msg = Msg {
        hwnd: nt_types::narrow(h),
        message: m,
        w_param: nt_types::narrow(wp),
        l_param: nt_types::narrow(lp),
        ..Msg::default()
    };
    im::SendMessageW(tip, TTM_RELAYEVENT, 0, GuestPtr::of(&mut msg).addr());
}

// ------------------------------------------------------------ items' text

/// An item's text, ready to draw or copy: the item's own string, or one
/// its parent gave for LPSTR_TEXTCALLBACK.
pub(crate) struct Text {
    /// The parent's answer, kept here.
    _own: Option<HeapBlock>,
    pub at: u64,
    pub n: usize,
}

impl Text {
    /// The item's own string `p` (0 for none).
    pub(crate) fn stored(p: u64) -> Text {
        Text { _own: None, at: p, n: len(p) }
    }

    /// The parent's answer at `p`, copied.
    fn given(p: u64, ansi: bool) -> Text {
        let own = HeapBlock::from_raw(dup(p, ansi));
        let at = own.as_ref().map_or(0, HeapBlock::addr);
        Text { n: len(at), at, _own: own }
    }
}

/// The characters a *_GETDISPINFO notification has room for.
pub(crate) const CALLBACK_TEXT: i32 = 260;

/// Ask the parent for a callback text: `ask(buffer, ansi)` sends the
/// notification with `buffer` (of [`CALLBACK_TEXT`] characters) as
/// `pszText` and answers the pointer the parent left there.
pub(crate) fn ask_text(h: u64, ask: impl FnOnce(u64, bool) -> u64) -> Text {
    let mut buffer = [0u16; CALLBACK_TEXT as usize];
    let ansi = common(block(h), cc::ansi) != 0;
    let p = ask(GuestPtr::of(&mut buffer).addr(), ansi);
    Text::given(p, ansi)
}

// ------------------------------------------------------------ images

/// An image list's image size, (0, 0) without a list.
pub(crate) fn image_size(list: u64) -> (i32, i32) {
    let mut s = [0i32; 2];
    if list != 0 {
        let at = GuestPtr::of(&mut s).addr();
        crate::imagelist::ImageList_GetIconSize(nt_types::narrow(list), nt_types::narrow(at), nt_types::narrow(at + 4));
    }
    (s[0], s[1])
}

/// Image `i` of `list` at (`x`, `y`), over what is there. ILD_TRANSPARENT.
pub(crate) fn draw_image(list: u64, i: i32, hdc: u64, x: i32, y: i32) {
    if list != 0 && i >= 0 {
        crate::imagelist::ImageList_Draw(nt_types::narrow(list), i, nt_types::narrow(hdc), x, y, 1);
    }
}

/// The state images of the check-box styles: `blank` empty images, then an
/// unchecked and a checked box of the font's size, as DrawFrameControl
/// draws them (Learn, TVS_CHECKBOXES).
pub(crate) fn check_images(blank: i32) -> u64 {
    const SIDE: i32 = 16;
    let list = crate::imagelist::ImageList_Create(SIDE, SIDE, 0x20, blank + 2, 0);
    let screen = im::GetDC(0);
    let dc = im::CreateCompatibleDC(screen);
    let bitmap = im::CreateCompatibleBitmap(screen, SIDE * (blank + 2), SIDE);
    im::ReleaseDC(0, screen);
    let old = im::SelectObject(dc, bitmap);
    fill(dc, Rect { l: 0, t: 0, r: SIDE * (blank + 2), b: SIDE }, COLOR_WINDOW);
    for checked in 0..2 {
        let l = SIDE * (blank + checked);
        let mut r = [l + 2, 2, l + 15, 15];
        // DFC_BUTTON, DFCS_BUTTONCHECK | DFCS_FLAT, DFCS_CHECKED.
        im::DrawFrameControl(dc, ptr::addr_of(&mut r), 4, 0x4000 | if checked == 1 { 0x400 } else { 0 });
    }
    im::SelectObject(dc, old);
    im::DeleteDC(dc);
    crate::imagelist::ImageList_Add(nt_types::narrow(list), nt_types::narrow(bitmap), nt_types::narrow(0));
    im::DeleteObject(bitmap);
    list
}

// ------------------------------------------------------------ scrolling

/// SB_HORZ and SB_VERT.
pub(crate) const HORZ: i32 = 0;
pub(crate) const VERT: i32 = 1;

/// One of the window's scroll bars: `all` positions of which `page` show,
/// from `pos`. It hides when all show.
pub(crate) fn set_scroll(h: u64, bar: i32, all: i32, page: i32, pos: i32) {
    let mut si = abi::ScrollInfo {
        cb_size: size_of::<abi::ScrollInfo>() as u32,
        // SIF_RANGE | SIF_PAGE | SIF_POS.
        mask: 7,
        min: 0,
        max: (all - 1).max(0),
        page: page.max(0) as u32,
        pos,
        ..abi::ScrollInfo::default()
    };
    im::SetScrollInfo(h, bar, GuestPtr::of(&mut si).addr(), 1);
}

/// Where WM_HSCROLL or WM_VSCROLL (`wp`) goes from `pos`, unclamped, by
/// `line` and `page`; `None` when it goes nowhere.
pub(crate) fn scrolled(h: u64, bar: i32, wp: u64, pos: i32, line: i32, page: i32) -> Option<i32> {
    Some(match wp as u16 {
        0 => pos - line,
        1 => pos + line,
        2 => pos - page,
        3 => pos + page,
        // SB_THUMBPOSITION, SB_THUMBTRACK: all 32 bits of the position.
        4 | 5 => {
            let mut si = abi::ScrollInfo {
                cb_size: size_of::<abi::ScrollInfo>() as u32,
                mask: 0x10,
                ..abi::ScrollInfo::default()
            };
            im::GetScrollInfo(h, bar, GuestPtr::of(&mut si).addr());
            si.track_pos
        }
        6 => 0,
        7 => i32::MAX / 2,
        _ => return None,
    })
}

/// Has the mouse moved from `from` far enough to drag (SM_CXDRAG,
/// SM_CYDRAG)?
pub(crate) fn dragged(from: (i32, i32), to: (i32, i32)) -> bool {
    (to.0 - from.0).abs() > im::GetSystemMetrics(68) || (to.1 - from.1).abs() > im::GetSystemMetrics(69)
}

/// Is the key held?
pub(crate) fn held(key: i32) -> bool {
    im::GetKeyState(key) < 0
}

/// Sort `n` numbers, from 0, with `after(a, b)` ("a belongs after b"): the
/// order in a block of `n` `u32`s.
pub(crate) fn sorted(n: usize, after: impl FnMut(u32, u32) -> bool) -> Option<(HeapBlock, GuestSlice<u32>)> {
    let b = HeapBlock::new(8 * n.max(1) as u64)?;
    let all = GuestSlice::new(GuestPtr::<u32>::new(b.addr()), 2 * n);
    (0..n).for_each(|i| all.set(i, i as u32));
    let place = |spare: bool, i: usize| if spare { n + i } else { i };
    let get = |spare, i| all.get(place(spare, i));
    controls::listview::merge_sort(n, get, |spare, i, v| all.set(place(spare, i), v), after);
    Some((b, GuestSlice::new(all.ptr(), n)))
}

// ------------------------------------------------------------ messages every control answers

/// The messages the newer controls (D1142) answer alike: the block's end,
/// the font, the notification format and CCM_*. The rest are
/// DefWindowProc's.
pub(crate) fn default(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    let b = block(h);
    match m {
        WM_NCDESTROY => {
            let r = im::DefWindowProcW(h, m, wp, lp);
            destroy_block(h);
            r
        }
        WM_SETFONT => {
            set_common(b, cc::font, wp);
            if lp & 0xFFFF != 0 {
                redraw(h);
            }
            0
        }
        WM_GETFONT => common(b, cc::font),
        WM_NOTIFYFORMAT => notify_format(h, b, lp),
        CCM_SETUNICODEFORMAT => {
            let old = u64::from(common(b, cc::ansi) == 0);
            set_common(b, cc::ansi, u64::from(wp & 0xFFFF_FFFF == 0));
            old
        }
        CCM_GETUNICODEFORMAT => u64::from(common(b, cc::ansi) == 0),
        CCM_GETVERSION => {
            if crate::v6() {
                6
            } else {
                5
            }
        }
        CCM_SETWINDOWTHEME => 0,
        WM_STYLECHANGED | WM_SIZE => {
            redraw(h);
            0
        }
        _ => im::DefWindowProcW(h, m, wp, lp),
    }
}

// ------------------------------------------------------------ classes

/// Register class `name` (CS_GLOBALCLASS, so any module of the process
/// finds it, Learn "About Window Classes") with 8 window extra bytes.
/// True when it registered or already was.
pub(crate) fn register_class(name: &[u16], style: u32, proc: u64, cursor: u64, brush: u64) -> bool {
    let mut wc = abi::WndClassExW {
        cb_size: size_of::<abi::WndClassExW>() as u32,
        style: style | 0x4000,
        wnd_proc: nt_types::narrow(proc),
        wnd_extra: 8,
        instance: nt_types::narrow(crate::instance()),
        cursor: nt_types::narrow(im::LoadCursorW(0, cursor)),
        background: nt_types::narrow(brush),
        class_name: nt_types::narrow(name.as_ptr() as u64),
        ..abi::WndClassExW::default()
    };
    im::RegisterClassExW(ptr::addr_of(&mut wc)) != 0 || ptr::last_error() == 1410
}
