//! What the common-control window classes share (D440, D1348): a class as a
//! type with [`Control`], a window of it as a [`Ctl`] of that type, and the
//! notifications to the parent.
//!
//! Each class has 8 window extra bytes holding the address of its block, a
//! zeroed heap block made at WM_NCCREATE and freed at WM_NCDESTROY. It begins
//! with [`ControlCommon`]: the window notifications go to (CREATESTRUCT's
//! parent, as Windows' controls keep it), the font, the parent's notification
//! format and the window itself.
//!
//! A block is reached through `GuestPtr` projections and copied in and
//! out, never borrowed (D688 rule 1): a control's code sends messages to
//! the parent between its uses, and the program may send messages back or
//! destroy the control (WM_NCDESTROY frees the block) while it waits. What
//! asks the program therefore answers a [`Result`], and [`Gone`] says that the
//! control ended meanwhile: nothing of it is to be used any more.

use core::mem::size_of;

use controls::theme::Rect;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, Pod, start_of};
use nt_types::abi::{self, CreateStructW, NmCustomDraw, NmHdr, NmMouse, Point};

pub(crate) use crate::block::{ItemSlots, Items, Place, Slot, Word};
pub(crate) use crate::draw::*;
pub(crate) use crate::handle::*;
pub(crate) use crate::text::{Buffer, CALLBACK_TEXT, ItemText, TEXT_CALLBACK, Text};
pub(crate) use crate::tip::Tip;
pub(crate) use crate::window::{
    Bar, LParam, LResult, Message, MouseButton, WParam, WS_DISABLED, Window, WndProc, dragged, held,
};
pub(crate) use crate::{get, set};

use crate::imports::{self as im, HeapBlock};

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
pub(crate) const WM_SETCURSOR: u32 = 0x20;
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
pub(crate) const WM_QUERYUISTATE: u32 = 0x129;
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

/// Keys, as [`held`] takes them.
pub(crate) const VK_SHIFT: i32 = 0x10;
pub(crate) const VK_CONTROL: i32 = 0x11;
pub(crate) const VK_MENU: i32 = 0x12;
/// Keys, as WM_KEYDOWN's wParam has them.
pub(crate) const VK_RETURN: u64 = 0x0D;
pub(crate) const VK_SPACE: u64 = 0x20;
pub(crate) const VK_PRIOR: u64 = 0x21;
pub(crate) const VK_NEXT: u64 = 0x22;
pub(crate) const VK_END: u64 = 0x23;
pub(crate) const VK_HOME: u64 = 0x24;
pub(crate) const VK_LEFT: u64 = 0x25;
pub(crate) const VK_UP: u64 = 0x26;
pub(crate) const VK_RIGHT: u64 = 0x27;
pub(crate) const VK_DOWN: u64 = 0x28;

/// WM_NCHITTEST's answer for the client area.
pub(crate) const HTCLIENT: u16 = 1;

/// A text notification's Unicode code, and its ANSI one.
pub(crate) type Code = (i32, i32);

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
pub(crate) const CDRF_SKIPDEFAULT: u32 = 0x4;
pub(crate) const CDRF_NOTIFYPOSTPAINT: u32 = 0x10;
pub(crate) const CDRF_NOTIFYITEMDRAW: u32 = 0x20;
pub(crate) const CDRF_NOTIFYPOSTERASE: u32 = 0x40;
pub(crate) const CDIS_SELECTED: u32 = 0x1;
pub(crate) const CDIS_DISABLED: u32 = 0x4;
pub(crate) const CDIS_FOCUS: u32 = 0x10;
pub(crate) const CDIS_CHECKED: u32 = 0x8;
pub(crate) const CDIS_HOT: u32 = 0x40;
pub(crate) const CDIS_MARKED: u32 = 0x80;
pub(crate) const CDIS_INDETERMINATE: u32 = 0x100;

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// The head every block has, its first four slots.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct ControlCommon {
        /// The window notifications go to.
        pub parent: Slot<Hwnd> = 0,
        /// WM_SETFONT's font (NULL: DEFAULT_GUI_FONT).
        pub font: Slot<HFont> = 8,
        /// The parent asked for ANSI notifications (NFR_ANSI).
        pub ansi: Slot<bool> = 16,
        /// The control's own window.
        pub hwnd: Slot<Hwnd> = 24,
    }
}

/// The control ended, its block with it, while the program was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Gone;

/// What a step of a control that asks the program answers.
pub(crate) type Alive<T = ()> = Result<T, Gone>;

/// A window class: the type is what a window of it keeps, its block, and
/// begins with a [`ControlCommon`].
pub(crate) trait Control: Sized {
    /// The class's name, NUL-terminated.
    const CLASS: &'static [u16];
    /// Its `CS_*` styles.
    const STYLE: u32;
    /// Its pointer.
    const CURSOR: u16 = IDC_ARROW;

    /// WM_NCCREATE, before the window has a block.
    fn prepare(_window: Hwnd) {}

    /// WM_NCCREATE, once it has one, zeroed but for its [`ControlCommon`].
    fn begin(_c: Ctl<Self>, _made: GuestPtr<CreateStructW>) {}

    /// Answer `m`; [`Ctl::default`] has the messages every control answers.
    fn message(c: Ctl<Self>, m: Message) -> Alive<LResult>;
}

/// A control: its window and its block.
pub(crate) struct Ctl<C> {
    pub window: Hwnd,
    pub block: GuestPtr<C>,
}

impl<C> Clone for Ctl<C> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<C> Copy for Ctl<C> {}

impl<C> Window for Ctl<C> {
    fn hwnd(self) -> Hwnd {
        self.window
    }
}

/// The address in the window's extra bytes: NULL before WM_NCCREATE and after
/// WM_NCDESTROY.
fn block_of<C>(window: Hwnd) -> GuestPtr<C> {
    GuestPtr::new(im::GetWindowLongPtrW(window, 0))
}

impl<C: Control> Ctl<C> {
    /// The control whose window is `window`, a window of the class `C`.
    pub(crate) fn of(window: Hwnd) -> Option<Ctl<C>> {
        let block = block_of(window);
        (!block.is_null()).then_some(Ctl { window, block })
    }

    /// WM_NCCREATE: a block, the parent from CREATESTRUCT, and the
    /// notification format the parent asks for. `None` without memory.
    fn create(window: Hwnd, made: GuestPtr<CreateStructW>) -> Option<Ctl<C>> {
        let b = HeapBlock::new_zeroed(size_of::<C>() as u64)?;
        // The window's until WM_NCDESTROY (`free_block`).
        let block = GuestPtr::<C>::new(b.into_raw());
        im::SetWindowLongPtrW(window, 0, block.addr());
        let c = Ctl { window, block };
        let parent = Hwnd::new(field!(made, CreateStructW.hwnd_parent).read());
        field!(c.common(), ControlCommon.parent).set(parent);
        field!(c.common(), ControlCommon.hwnd).set(window);
        if !parent.is_null() {
            c.ask_format();
        }
        Some(c)
    }

    /// WM_NCDESTROY: the block goes.
    fn free_block(self) {
        let b = HeapBlock::from_raw(block_of::<C>(self.window).addr());
        im::SetWindowLongPtrW(self.window, 0, 0);
        drop(b);
    }

    /// Every block begins with one.
    fn common(self) -> GuestPtr<ControlCommon> {
        self.block.cast()
    }

    /// Is it still there, after something that let the program run?
    pub(crate) fn alive(self) -> Alive {
        if block_of(self.window) == self.block { Ok(()) } else { Err(Gone) }
    }

    /// The window notifications go to.
    pub(crate) fn parent(self) -> Hwnd {
        get!(self.head(), ControlCommon.parent)
    }

    /// Notifications go to `window` from now on; where they went.
    pub(crate) fn notify_to(self, window: Hwnd) -> Hwnd {
        field!(self.common(), ControlCommon.parent).swap(window)
    }

    /// Does the parent want ANSI notifications?
    pub(crate) fn ansi(self) -> bool {
        get!(self.head(), ControlCommon.ansi)
    }

    /// The one of `code` that the parent wants.
    pub(crate) fn code(self, code: Code) -> i32 {
        if self.ansi() { code.1 } else { code.0 }
    }

    /// The font it draws with: WM_SETFONT's, else DEFAULT_GUI_FONT.
    pub(crate) fn font(self) -> HFont {
        self.own_font().unwrap_or_else(|| HFont::from_wide(im::GetStockObject(17).wide()))
    }

    /// WM_SETFONT's font, if it was given one.
    pub(crate) fn own_font(self) -> Option<HFont> {
        Some(get!(self.head(), ControlCommon.font)).filter(|f| !f.is_null())
    }

    /// WM_SETFONT's font from now on.
    pub(crate) fn set_font(self, font: HFont) {
        set!(self.head(), ControlCommon.font, font);
    }

    fn head(self) -> Ctl<ControlCommon> {
        Ctl { window: self.window, block: self.common() }
    }

    /// WM_NOTIFYFORMAT NF_QUERY to the parent. It is there still, so its
    /// answer is kept, unless the control ended.
    fn ask_format(self) {
        // NFR_ANSI is 1.
        let f = self.parent().send(WM_NOTIFYFORMAT, WParam::window(self.window), LParam::number(3));
        if self.alive().is_ok() {
            set!(self.head(), ControlCommon.ansi, f.uint() == 1);
        }
    }

    /// WM_NOTIFYFORMAT for a control: NF_QUERY from a child of its own (a
    /// tooltip) answers what the control's parent asked for; NF_REQUERY asks
    /// the parent again.
    fn notify_format(self, lp: LParam) -> LResult {
        if lp.wide() == 4 {
            if self.parent().is_null() {
                set!(self.head(), ControlCommon.ansi, false);
            } else {
                self.ask_format();
            }
            if self.alive().is_err() {
                return LResult::signed(2);
            }
        }
        LResult::signed(if self.ansi() { 1 } else { 2 })
    }

    // -------------------------------------------------------- notifications

    /// Send the parent `nm` as WM_NOTIFY, from this control, with `code`: its
    /// answer, 0 without a parent, or that the control ended meanwhile.
    pub(crate) fn notify<N: Notice>(self, nm: &mut N, code: i32) -> Alive<LResult> {
        self.notify_at(GuestPtr::of(nm).cast(), code)
    }

    /// As [`notify`](Self::notify), for a structure that begins with `nm`.
    pub(crate) fn notify_at(self, nm: GuestPtr<NmHdr>, code: i32) -> Alive<LResult> {
        self.alive()?;
        let parent = self.parent();
        let id = self.id();
        // Field stores: NMHDR's first 20 bytes, its tail padding as the
        // caller's structure has it (D688 rule 10).
        field!(nm, NmHdr.hwnd_from).write(self.window.raw());
        field!(nm, NmHdr.id_from).write(nt_types::narrow(u64::from(id)));
        field!(nm, NmHdr.code).write(code as u32);
        if parent.is_null() {
            return Ok(LResult::ZERO);
        }
        let answer = parent.send(WM_NOTIFY, WParam::number(u64::from(id)), LParam::at(nm));
        self.alive()?;
        Ok(answer)
    }

    /// A bare NMHDR notification.
    pub(crate) fn notify_code(self, code: i32) -> Alive<LResult> {
        self.notify(&mut NmHdr::default(), code)
    }

    /// NM_CLICK and the others with an NMMOUSE.
    pub(crate) fn notify_mouse(self, code: i32, about: Mouse) -> Alive<LResult> {
        let mut nm = NmMouse {
            item_spec: nt_types::narrow(about.item),
            item_data: about.data.raw(),
            pt: Point { x: about.pt.0, y: about.pt.1 },
            hit_info: about.hit as nt_types::SPtr,
            ..NmMouse::default()
        };
        self.notify(&mut nm, code)
    }

    /// One NM_CUSTOMDRAW stage with `nm`, a structure that begins with an
    /// NMCUSTOMDRAW: the CDRF_* flags it answers. Field stores: the holes and
    /// the caller's tail keep what the stage before left there (D688 rule 10).
    pub(crate) fn custom_draw<N: DrawNotice>(
        self,
        nm: &mut N,
        stage: u32,
        dc: HDc,
        r: Rect,
        item: Drawn,
    ) -> Alive<u32> {
        let p: GuestPtr<NmCustomDraw> = GuestPtr::of(nm).cast();
        field!(p, NmCustomDraw.draw_stage).write(stage);
        field!(p, NmCustomDraw.hdc).write(dc.raw());
        field!(p, NmCustomDraw.rc).write(to_abi(r));
        field!(p, NmCustomDraw.item_spec).write(nt_types::narrow(item.item));
        field!(p, NmCustomDraw.item_state).write(item.state);
        field!(p, NmCustomDraw.item_lparam).write(item.data.raw());
        Ok(self.notify_at(p.cast(), NM_CUSTOMDRAW)?.uint())
    }

    /// Forward a notification or command from a window of the control's own
    /// (its tooltip, a band's child) to the control's parent.
    pub(crate) fn forward(self, m: Message) -> Alive<LResult> {
        self.alive()?;
        let parent = self.parent();
        Ok(if parent.is_null() { LResult::ZERO } else { parent.send(m.id, m.wp, m.lp) })
    }

    /// WM_COMMAND with the notification `code`, as the controls that have no
    /// WM_NOTIFY send it.
    pub(crate) fn command(self, code: u16) -> Alive<LResult> {
        self.forward(Message::new(WM_COMMAND, WParam::pair(self.id() as u16, code), LParam::window(self.window)))
    }

    /// Ask the parent for a callback text: `ask` sends the notification with
    /// the buffer it is given (of [`CALLBACK_TEXT`] characters) as `pszText`
    /// and answers the pointer the parent left there.
    pub(crate) fn ask_text(self, ask: impl FnOnce(GuestPtr<u16>, bool) -> Alive<GuestPtr<u16>>) -> Alive<Text> {
        let mut buffer = [0u16; CALLBACK_TEXT as usize];
        let ansi = self.ansi();
        let p = ask(ptr::start_of_mut(&mut buffer), ansi)?;
        Ok(Text::given(p, ansi))
    }

    // -------------------------------------------------------- messages

    /// Paint through `f(dc)`: in wParam's DC when there is one (WM_PRINTCLIENT,
    /// and WM_PAINT with a DC as Windows' common controls take it), else
    /// between BeginPaint and EndPaint.
    pub(crate) fn painted(self, wp: WParam, f: impl FnOnce(HDc) -> Alive) -> Alive<LResult> {
        if !wp.is_zero() {
            f(HDc::from_wide(wp.wide()))?;
            return Ok(LResult::ZERO);
        }
        let mut ps = abi::PaintStruct::default();
        let dc = im::BeginPaint(self.window, GuestPtr::of(&mut ps));
        let done = if dc.is_null() { Ok(()) } else { f(dc) };
        im::EndPaint(self.window, GuestPtr::of(&mut ps));
        done.map(|()| LResult::ZERO)
    }

    /// The messages the newer controls (D1142) answer alike: the block's end,
    /// the font, the notification format and CCM_*. The rest are
    /// DefWindowProc's.
    pub(crate) fn default(self, m: Message) -> LResult {
        if self.alive().is_err() {
            return self.default_proc(m);
        }
        match m.id {
            WM_NCDESTROY => {
                let r = self.default_proc(m);
                self.free_block();
                r
            }
            WM_SETFONT => {
                self.set_font(HFont::from_wide(m.wp.wide()));
                if m.lp.low() != 0 {
                    self.redraw();
                }
                LResult::ZERO
            }
            WM_GETFONT => LResult::number(get!(self.head(), ControlCommon.font).wide()),
            WM_NOTIFYFORMAT => self.notify_format(m.lp),
            CCM_SETUNICODEFORMAT => {
                let was = self.ansi();
                set!(self.head(), ControlCommon.ansi, !m.wp.is_true());
                LResult::from(!was)
            }
            CCM_GETUNICODEFORMAT => LResult::from(!self.ansi()),
            CCM_GETVERSION => LResult::signed(if crate::v6() { 6 } else { 5 }),
            CCM_SETWINDOWTHEME => LResult::ZERO,
            WM_STYLECHANGED | WM_SIZE => {
                self.redraw();
                LResult::ZERO
            }
            _ => self.default_proc(m),
        }
    }
}

/// Where the mouse was for [`Ctl::notify_mouse`].
#[derive(Clone, Copy)]
pub(crate) struct Mouse {
    pub item: u64,
    pub data: LParam,
    pub pt: (i32, i32),
    pub hit: u32,
}

/// What a custom draw stage is about: an item, `CDIS_*` and the item's data.
#[derive(Clone, Copy)]
pub(crate) struct Drawn {
    pub item: u64,
    pub state: u32,
    pub data: LParam,
}

impl Drawn {
    /// The control as a whole.
    pub(crate) const ALL: Drawn = Drawn { item: 0, state: 0, data: LParam::ZERO };
}

/// A structure that begins with an NMHDR.
pub(crate) trait Notice: Pod {}

/// A structure that begins with an NMCUSTOMDRAW.
pub(crate) trait DrawNotice: Notice {}

macro_rules! notices {
    ($($t:ident),* $(,)?) => { $( impl Notice for abi::$t {} )* };
}
notices!(
    NmHdr,
    NmMouse,
    NmCustomDraw,
    NmHeaderW,
    NmTreeViewW,
    NmTvCustomDraw,
    NmTvDispInfoW,
    NmLvKeyDown,
    NmListView,
    NmLvCacheHint,
    NmLvCustomDraw,
    NmLvDispInfoW,
    NmLvFindItemW,
    NmItemActivate,
    NmRebar,
    NmRebarChevron,
    NmTcKeyDown,
    NmTbCustomDraw,
    NmTbDispInfoW,
    NmTbGetInfoTipW,
    NmTbHotItem,
    NmToolTipsCreated,
    NmToolbarW,
    NmTtDispInfoA,
    NmTtDispInfoW,
    NmTrbThumbPosChanging,
    NmUpDown,
    NmComboBoxExW,
    NmCbeDragBeginA,
    NmCbeDragBeginW,
    NmCbeEndEditA,
    NmCbeEndEditW,
);
impl DrawNotice for NmCustomDraw {}
impl DrawNotice for abi::NmTvCustomDraw {}
impl DrawNotice for abi::NmLvCustomDraw {}
impl DrawNotice for abi::NmTbCustomDraw {}

// ------------------------------------------------------------ classes

/// The window procedure of the class `C`.
extern "system" fn proc<C: Control>(window: Hwnd, id: u32, wp: WParam, lp: LParam) -> LResult {
    let m = Message { id, wp, lp };
    if id == WM_NCCREATE {
        C::prepare(window);
        let Some(c) = Ctl::<C>::create(window, lp.ptr()) else { return LResult::ZERO };
        C::begin(c, lp.ptr());
        return window.default_proc(m);
    }
    match Ctl::<C>::of(window) {
        // A control that ended has nothing more to say.
        Some(c) => C::message(c, m).unwrap_or(LResult::ZERO),
        None => window.default_proc(m),
    }
}

/// Register the class `C` (CS_GLOBALCLASS, so any module of the process
/// finds it, Learn "About Window Classes") with 8 window extra bytes.
/// True when it registered or already was.
pub(crate) fn register<C: Control>() -> bool {
    let mut wc = abi::WndClassExW {
        cb_size: size_of::<abi::WndClassExW>() as u32,
        style: C::STYLE | 0x4000,
        wnd_proc: WndProc::ours(proc::<C>).raw(),
        wnd_extra: 8,
        instance: nt_types::narrow(crate::instance().wide()),
        cursor: HCursor::system(C::CURSOR).raw(),
        class_name: start_of(C::CLASS).arg(),
        ..abi::WndClassExW::default()
    };
    im::RegisterClassExW(GuestPtr::of(&mut wc)) != 0 || ptr::last_error() == 1410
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
