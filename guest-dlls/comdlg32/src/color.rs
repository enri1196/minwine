//! `ChooseColorA/W` (D753 §6): the classic colour dialog, from user32's
//! controls in a template made here.
//!
//! The left part holds the 48 basic colours and the 16 custom colours
//! (owner-drawn buttons), "Define Custom Colors >>", OK, Cancel and Help.
//! The right part, shown under `CC_FULLOPEN` or once the user opens it,
//! holds the hue and saturation spectrum (`COLOR_RAINBOW`), the
//! luminance bar (`COLOR_LUMSCROLL`), the sample (`COLOR_CURRENT`), the
//! hue, saturation, luminance, red, green and blue edits and "Add to
//! Custom Colors" (`colordlg.h`'s IDs). The spectrum and the bar take a
//! click (no dragging, inferred).
//!
//! `CC_ENABLEHOOK`'s hook gets each message first (`WM_INITDIALOG` after
//! the dialog's own work, with the `CHOOSECOLOR`); `COLOROKSTRING` and
//! `SETRGBSTRING` work.

use commdlg::color::{self as cm, HLSMAX};
use commdlg::err;
use guest_common::field;
use guest_common::message::{LParam, WParam};
use nt_types::Ptr;
use nt_types::abi::{ChooseColorW, DrawItemStruct, Point, Rect};

use crate::file::{IDCANCEL, IDOK, PSH_HELP};
use crate::handle::{Brush, HDc, Hwnd};
use crate::imports as k;
use crate::modal::{self, DlgProc, End, Message, Modal, Running, WM_COMMAND, WM_DRAWITEM};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::text;
use crate::tpl::{self, Tpl};
use crate::window::registered;

const CC_RGBINIT: u32 = 0x1;
const CC_FULLOPEN: u32 = 0x2;
const CC_PREVENTFULLOPEN: u32 = 0x4;
const CC_SHOWHELP: u32 = 0x8;
const CC_ENABLEHOOK: u32 = 0x10;
const CC_ENABLETEMPLATE: u32 = 0x20;
const CC_ENABLETEMPLATEHANDLE: u32 = 0x40;
const CC_SOLIDCOLOR: u32 = 0x80;

// colordlg.h.
const COLOR_LUMSCROLL: u16 = 702;
const COLOR_HUE: u16 = 703;
const COLOR_SAT: u16 = 704;
const COLOR_LUM: u16 = 705;
const COLOR_RED: u16 = 706;
const COLOR_GREEN: u16 = 707;
const COLOR_BLUE: u16 = 708;
const COLOR_CURRENT: u16 = 709;
const COLOR_RAINBOW: u16 = 710;
const COLOR_ADD: u16 = 712;
const COLOR_MIX: u16 = 719;
/// The colour boxes: ours (basic, then custom).
const BASIC_BASE: u16 = 0x1000;
const CUSTOM_BASE: u16 = 0x1100;

const EN_CHANGE: u16 = 0x300;
const STN_CLICKED: u16 = 0;
const BN_CLICKED: u16 = 0;
const SS_OWNERDRAW: u32 = 0xD;
const SS_NOTIFY: u32 = 0x100;
const BS_OWNERDRAW: u32 = 0xB;
const ES_NUMBER: u32 = 0x2000;
const ES_AUTOHSCROLL: u32 = 0x80;
const SS_NOPREFIX: u32 = 0x80;
const ODS_SELECTED: u32 = 0x1;
const ODS_FOCUS: u32 = 0x10;
const COLOR_BTNFACE: i32 = 15;
const SWP_NOMOVE_NOZORDER: u32 = 0x2 | 0x4;

/// The dialog's state.
struct Colors {
    /// The program's structure.
    cc: GuestPtr<ChooseColorW>,
    hook: Option<DlgProc>,
    flags: u32,
    color: u32,
    custom: [u32; 16],
    /// The current colour's HLS (kept apart from the colour, so a grey
    /// keeps its hue).
    hls: (u16, u16, u16),
    /// The custom box "Add to Custom Colors" fills next.
    next_custom: usize,
    /// The box last chosen: basic (0..48) or custom (48..64).
    chosen: Option<usize>,
    /// Edits being set by the dialog (their EN_CHANGE is ours).
    updating: bool,
    full: bool,
    msg_ok: u32,
    msg_setrgb: u32,
}

type Colouring<'a> = Running<'a, Colors>;

/// `BOOL ChooseColorW(LPCHOOSECOLORW)`.
#[unsafe(no_mangle)]
pub extern "system" fn ChooseColorW(cc: GuestPtr<ChooseColorW>) -> u32 {
    run(cc)
}

/// `BOOL ChooseColorA(LPCHOOSECOLORA)`: the same layout; no string is
/// read.
#[unsafe(no_mangle)]
pub extern "system" fn ChooseColorA(cc: GuestPtr<ChooseColorW>) -> u32 {
    run(cc)
}

fn fail(e: u32) -> u32 {
    crate::set_error(e);
    0
}

fn run(c: GuestPtr<ChooseColorW>) -> u32 {
    if c.is_null() {
        return fail(err::CDERR_INITIALIZATION);
    }
    if field!(c, ChooseColorW.struct_size).read() != core::mem::size_of::<ChooseColorW>() as u32 {
        return fail(err::CDERR_STRUCTSIZE);
    }
    let flags = field!(c, ChooseColorW.flags).read();
    if flags & (CC_ENABLETEMPLATE | CC_ENABLETEMPLATEHANDLE) != 0 {
        crate::not_built(0x200, b"ChooseColor: CC_ENABLETEMPLATE(HANDLE)");
        return fail(err::CDERR_INITIALIZATION);
    }
    let cust = GuestPtr::<u32>::new(nt_types::wide(field!(c, ChooseColorW.cust_colors).read()));
    if cust.is_null() {
        // Windows faults on NULL before the hook's WM_INITDIALOG (D756,
        // observed: the fault reached the caller's handler, not a
        // callback's). Its dialog window exists by then and is left
        // alive, breaking the next dialog of the process (D760, observed
        // in run 6); minwine faults before it makes a window, as a broken
        // process helps no program and the hook sees the same either way.
        crate::fault();
        return fail(err::CDERR_INITIALIZATION);
    }
    let mut custom = [0u32; 16];
    let cust = GuestSlice::new(cust, custom.len());
    cust.read_into(&mut custom);
    let color = if flags & CC_RGBINIT != 0 { field!(c, ChooseColorW.rgb_result).read() & 0xFF_FFFF } else { 0 };
    let hls = cm::rgb_to_hls(color);
    let hook = if flags & CC_ENABLEHOOK != 0 { DlgProc::given(field!(c, ChooseColorW.hook).read()) } else { None };
    let st = Colors {
        cc: c,
        hook,
        flags,
        color,
        custom,
        hls,
        next_custom: 0,
        chosen: cm::BASIC.iter().position(|&x| x == color),
        updating: false,
        full: flags & CC_FULLOPEN != 0 && flags & CC_PREVENTFULLOPEN == 0,
        msg_ok: registered("commdlg_ColorOK"),
        msg_setrgb: registered("commdlg_SetRGBColor"),
    };
    let tpl = build(flags);
    let owner = Hwnd::new(field!(c, ChooseColorW.owner).read());
    match modal::run(&tpl, owner, st) {
        (End::Failed, _) => fail(err::CDERR_DIALOGFAILURE),
        (End::Accepted, st) => {
            field!(c, ChooseColorW.rgb_result).write(st.color);
            cust.copy_from(&st.custom);
            crate::set_error(0);
            1
        }
        (End::Cancelled, _) => fail(0),
    }
}

/// Dialog units: the closed and the open width, and the height.
const CLOSED_W: i16 = 150;
const OPEN_W: i16 = 300;
const HEIGHT: i16 = 186;

fn build(flags: u32) -> Tpl {
    let s = |x: &str| text::lit(x);
    let open = flags & CC_FULLOPEN != 0 && flags & CC_PREVENTFULLOPEN == 0;
    let mut t = Tpl::new(tpl::DIALOG, if open { OPEN_W } else { CLOSED_W }, HEIGHT, &s("Color"));
    let child = tpl::CHILD;
    t.item(tpl::STATIC, child, 0xFFFF, 4, 4, 140, 9, &s("&Basic colors:"));
    for i in 0..48u16 {
        let (x, y) = (4 + (i % 8) as i16 * 18, 15 + (i / 8) as i16 * 14);
        let grp = if i == 0 { tpl::WS_GROUP | tpl::WS_TABSTOP } else { 0 };
        t.item(tpl::BUTTON, child | grp | BS_OWNERDRAW, BASIC_BASE + i, x, y, 14, 11, &[]);
    }
    t.item(tpl::STATIC, child, 0xFFFF, 4, 100, 140, 9, &s("&Custom colors:"));
    for i in 0..16u16 {
        let (x, y) = (4 + (i % 8) as i16 * 18, 111 + (i / 8) as i16 * 14);
        let grp = if i == 0 { tpl::WS_GROUP | tpl::WS_TABSTOP } else { 0 };
        t.item(tpl::BUTTON, child | grp | BS_OWNERDRAW, CUSTOM_BASE + i, x, y, 14, 11, &[]);
    }
    let mix = if flags & CC_PREVENTFULLOPEN != 0 || open { tpl::WS_DISABLED } else { 0 };
    t.item(
        tpl::BUTTON,
        child | tpl::WS_TABSTOP | tpl::WS_GROUP | mix,
        COLOR_MIX,
        4,
        146,
        140,
        14,
        &s("&Define Custom Colors >>"),
    );
    t.item(tpl::BUTTON, child | tpl::WS_TABSTOP | tpl::WS_GROUP | 1, IDOK, 4, 166, 44, 14, &s("OK"));
    t.item(tpl::BUTTON, child | tpl::WS_TABSTOP, IDCANCEL, 52, 166, 44, 14, &s("Cancel"));
    if flags & CC_SHOWHELP != 0 {
        t.item(tpl::BUTTON, child | tpl::WS_TABSTOP, PSH_HELP, 100, 166, 44, 14, &s("&Help"));
    }
    // The right part.
    t.item(tpl::STATIC, child | SS_OWNERDRAW | SS_NOTIFY | tpl::WS_BORDER, COLOR_RAINBOW, 152, 4, 118, 116, &[]);
    t.item(tpl::STATIC, child | SS_OWNERDRAW | SS_NOTIFY | tpl::WS_BORDER, COLOR_LUMSCROLL, 276, 4, 10, 116, &[]);
    t.item(tpl::STATIC, child | SS_OWNERDRAW | tpl::WS_BORDER, COLOR_CURRENT, 152, 124, 40, 26, &[]);
    t.item(tpl::STATIC, child | SS_NOPREFIX, 0xFFFF, 152, 152, 40, 9, &s("Color|Solid"));
    let edit = child | tpl::WS_BORDER | tpl::WS_TABSTOP | ES_NUMBER | ES_AUTOHSCROLL;
    let fields = [
        ("Hu&e:", COLOR_HUE, 196, 124),
        ("&Sat:", COLOR_SAT, 196, 138),
        ("&Lum:", COLOR_LUM, 196, 152),
        ("&Red:", COLOR_RED, 246, 124),
        ("&Green:", COLOR_GREEN, 246, 138),
        ("Bl&ue:", COLOR_BLUE, 246, 152),
    ];
    for (label, id, x, y) in fields {
        t.item(tpl::STATIC, child, 0xFFFF, x, y + 2, 24, 9, &s(label));
        t.item(tpl::EDIT, edit, id, x + 24, y, 22, 12, &[]);
    }
    t.item(
        tpl::BUTTON,
        child | tpl::WS_TABSTOP | tpl::WS_GROUP,
        COLOR_ADD,
        152,
        166,
        140,
        14,
        &s("&Add to Custom Colors"),
    );
    t
}

impl Modal for Colors {
    fn message(dialog: Colouring, m: Message) -> Ptr {
        let (hook, cc) = {
            let s = dialog.state.borrow();
            (s.hook, s.cc)
        };
        modal::hooked(dialog.window, m, hook, LParam::at(cc), || dialog.init(), || dialog.answer(m))
    }
}

/// The controls that show the current colour.
const PICTURES: [u16; 3] = [COLOR_CURRENT, COLOR_RAINBOW, COLOR_LUMSCROLL];

impl Colouring<'_> {
    fn init(self) {
        let (color, full, chosen) = {
            let s = self.state.borrow();
            (s.color, s.full, s.chosen)
        };
        self.set_color(color, chosen);
        if !full {
            self.resize(CLOSED_W);
        }
    }

    /// Whether the message is one the dialog handles.
    fn answer(self, m: Message) -> bool {
        let setrgb = self.state.borrow().msg_setrgb;
        match m.id {
            WM_COMMAND => self.command(m.wp.low(), m.wp.high()),
            WM_DRAWITEM => self.draw(&m.lp.ptr::<DrawItemStruct>().read()),
            id if id == setrgb && id != 0 => self.set_rgb(m.lp.wide() as u32 & 0xFF_FFFF),
            _ => return false,
        }
        true
    }

    /// `SETRGBSTRING`: a colour a basic or custom box holds is chosen; one no
    /// box holds is kept only in the open dialog (D757: Windows kept the first
    /// colour in the closed dialog, observed in runs 2 and 3; the open
    /// dialog's answer is inferred and observed).
    fn set_rgb(self, color: u32) {
        let (box_at, full) = {
            let s = self.state.borrow();
            let at = cm::BASIC
                .iter()
                .position(|&x| x == color)
                .or_else(|| s.custom.iter().position(|&x| x == color).map(|i| 48 + i));
            (at, s.full)
        };
        if box_at.is_some() || full {
            self.set_color(color, box_at);
        }
    }

    /// Set the dialog's width to `w` dialog units.
    fn resize(self, w: i16) {
        let h = self.window.hwnd();
        let mut r = Rect { left: 0, top: 0, right: i32::from(w), bottom: i32::from(HEIGHT) };
        k::MapDialogRect(h, GuestPtr::of(&mut r));
        let mut win = Rect::default();
        let mut client = Rect::default();
        k::GetWindowRect(h, GuestPtr::of(&mut win));
        k::GetClientRect(h, GuestPtr::of(&mut client));
        let (fw, fh) = ((win.right - win.left) - client.right, (win.bottom - win.top) - client.bottom);
        k::SetWindowPos(h, Hwnd::NULL, 0, 0, r.right + fw, r.bottom + fh, SWP_NOMOVE_NOZORDER);
    }

    /// Make `color` current, with the HLS `hls`, and show it in the edits, the
    /// sample and the boxes.
    fn set_color_hls(self, color: u32, hls: (u16, u16, u16), chosen: Option<usize>) {
        {
            let mut s = self.state.borrow_mut();
            s.color = color;
            s.hls = hls;
            s.chosen = chosen;
            s.updating = true;
        }
        self.show_hls(hls);
        self.show_rgb(color);
        self.state.borrow_mut().updating = false;
        self.redraw(PICTURES);
        self.redraw((0..64u16).map(|i| if i < 48 { BASIC_BASE + i } else { CUSTOM_BASE + i - 48 }));
    }

    fn set_color(self, color: u32, chosen: Option<usize>) {
        self.set_color_hls(color, cm::rgb_to_hls(color), chosen);
    }

    fn redraw(self, ids: impl IntoIterator<Item = u16>) {
        ids.into_iter().for_each(|id| self.window.item(id).redraw());
    }

    fn show_hls(self, (hue, lum, sat): (u16, u16, u16)) {
        self.set_number(COLOR_HUE, u32::from(hue));
        self.set_number(COLOR_SAT, u32::from(sat));
        self.set_number(COLOR_LUM, u32::from(lum));
    }

    fn show_rgb(self, rgb: u32) {
        self.set_number(COLOR_RED, rgb & 0xFF);
        self.set_number(COLOR_GREEN, (rgb >> 8) & 0xFF);
        self.set_number(COLOR_BLUE, (rgb >> 16) & 0xFF);
    }

    fn set_number(self, id: u16, v: u32) {
        let mut digits = [0u16; 12];
        let mut n = 0;
        let mut x = v;
        loop {
            digits[n] = u16::from(b'0') + (x % 10) as u16;
            n += 1;
            x /= 10;
            if x == 0 {
                break;
            }
        }
        digits[..n].reverse();
        self.window.item(id).set_text(&digits[..n]);
    }

    fn command(self, id: u16, code: u16) {
        match (id, code) {
            (IDOK, BN_CLICKED) => self.ok(),
            (IDCANCEL, BN_CLICKED) => self.window.end(false),
            (PSH_HELP, BN_CLICKED) => {
                let cc = self.state.borrow().cc;
                self.window.ask_help(Hwnd::new(field!(cc, ChooseColorW.owner).read()), LParam::at(cc));
            }
            (COLOR_MIX, BN_CLICKED) => {
                self.state.borrow_mut().full = true;
                self.resize(OPEN_W);
                self.window.item(COLOR_MIX).enable(false);
            }
            (COLOR_ADD, BN_CLICKED) => {
                let at = {
                    let mut s = self.state.borrow_mut();
                    let at = s.next_custom;
                    s.custom[at] = s.color;
                    s.next_custom = (at + 1) % 16;
                    at
                };
                self.redraw([CUSTOM_BASE + at as u16]);
            }
            (BASIC_BASE..=0x102F, BN_CLICKED) => {
                let i = usize::from(id - BASIC_BASE);
                self.set_color(cm::BASIC[i], Some(i));
            }
            (CUSTOM_BASE..=0x110F, BN_CLICKED) => {
                let i = usize::from(id - CUSTOM_BASE);
                let color = self.state.borrow().custom[i];
                self.state.borrow_mut().next_custom = i;
                self.set_color(color, Some(48 + i));
            }
            (COLOR_RAINBOW, STN_CLICKED) => {
                let (x, y, w, h) = self.click_in(COLOR_RAINBOW);
                let (hue, sat) = cm::spectrum_at(x, y, w, h);
                let mut lum = self.state.borrow().hls.1;
                // A black or white colour has no hue to show: the middle
                // luminance (inferred).
                if lum == 0 || i32::from(lum) == HLSMAX {
                    lum = (HLSMAX / 2) as u16;
                }
                self.set_color_hls(cm::hls_to_rgb(hue, lum, sat), (hue, lum, sat), None);
            }
            (COLOR_LUMSCROLL, STN_CLICKED) => {
                let (_, y, _, h) = self.click_in(COLOR_LUMSCROLL);
                let (hue, _, sat) = self.state.borrow().hls;
                let lum = cm::luminance_at(y, h);
                self.set_color_hls(cm::hls_to_rgb(hue, lum, sat), (hue, lum, sat), None);
            }
            (COLOR_HUE..=COLOR_BLUE, EN_CHANGE) => self.edited(id),
            _ => {}
        }
    }

    /// Where the last click was in control `id`, and the control's size.
    fn click_in(self, id: u16) -> (i32, i32, i32, i32) {
        let w = self.window.item(id).hwnd();
        let pos = k::GetMessagePos();
        let mut pt = Point { x: i32::from(pos as i16), y: i32::from((pos >> 16) as i16) };
        k::ScreenToClient(w, GuestPtr::of(&mut pt));
        let mut r = Rect::default();
        k::GetClientRect(w, GuestPtr::of(&mut r));
        (pt.x, pt.y, r.right.max(1), r.bottom.max(1))
    }

    /// An edit changed: the colour from the HLS or the RGB edits.
    fn edited(self, id: u16) {
        if self.state.borrow().updating {
            return;
        }
        let max = if id <= COLOR_LUM { HLSMAX as u32 } else { 255 };
        let Some(v) = cm::parse_value(&self.window.item(id).text(), max) else { return };
        let (color, hls) = {
            let s = self.state.borrow();
            (s.color, s.hls)
        };
        if id <= COLOR_LUM {
            let (mut hue, mut lum, mut sat) = hls;
            match id {
                COLOR_HUE => hue = v.min(HLSMAX as u32 - 1) as u16,
                COLOR_SAT => sat = v as u16,
                _ => lum = v as u16,
            }
            let rgb = cm::hls_to_rgb(hue, lum, sat);
            self.follow(rgb, (hue, lum, sat), || self.show_rgb(rgb));
        } else {
            let mut parts = [color & 0xFF, (color >> 8) & 0xFF, (color >> 16) & 0xFF];
            parts[usize::from(id - COLOR_RED)] = v;
            let rgb = cm::rgb(parts[0] as u8, parts[1] as u8, parts[2] as u8);
            let hls = cm::rgb_to_hls(rgb);
            self.follow(rgb, hls, || self.show_hls(hls));
        }
    }

    /// An edit made `color` current: `show` it in the other edits, and in the
    /// pictures.
    fn follow(self, color: u32, hls: (u16, u16, u16), show: impl FnOnce()) {
        {
            let mut s = self.state.borrow_mut();
            s.color = color;
            s.hls = hls;
            s.chosen = None;
            s.updating = true;
        }
        show();
        self.state.borrow_mut().updating = false;
        self.redraw(PICTURES);
    }

    fn ok(self) {
        let (cc, hook, msg_ok, color) = {
            let mut s = self.state.borrow_mut();
            if s.flags & CC_SOLIDCOLOR != 0 {
                s.color = solid(s.color);
            }
            (s.cc, s.hook, s.msg_ok, s.color)
        };
        field!(cc, ChooseColorW.rgb_result).write(color);
        if let Some(hook) = hook.filter(|_| msg_ok != 0) {
            let refused = hook.call(self.window, Message { id: msg_ok, wp: WParam::ZERO, lp: LParam::at(cc) }) != 0;
            if refused {
                return;
            }
        }
        self.window.end(true);
    }

    /// `WM_DRAWITEM` for a colour box, the spectrum, the bar or the sample.
    fn draw(self, d: &DrawItemStruct) {
        let id = d.ctl_id as u16;
        let (dc, r) = (HDc::from_wide(nt_types::wide_s(d.hdc)), d.rc_item);
        let fill = |r: Rect, color: u32| Brush::solid(color).fill(dc, &r);
        let (color, hls, custom, chosen) = {
            let s = self.state.borrow();
            (s.color, s.hls, s.custom, s.chosen)
        };
        match id {
            BASIC_BASE..=0x102F | CUSTOM_BASE..=0x110F => {
                let (i, v) = if id < CUSTOM_BASE {
                    (usize::from(id - BASIC_BASE), cm::BASIC[usize::from(id - BASIC_BASE)])
                } else {
                    (48 + usize::from(id - CUSTOM_BASE), custom[usize::from(id - CUSTOM_BASE)])
                };
                fill(r, k::GetSysColor(COLOR_BTNFACE));
                let mut inner = Rect { left: r.left + 2, top: r.top + 2, right: r.right - 2, bottom: r.bottom - 2 };
                fill(inner, v);
                // EDGE_SUNKEN, BF_RECT.
                k::DrawEdge(dc, GuestPtr::of(&mut inner), 0xA, 0xF);
                if chosen == Some(i) || d.item_state & (ODS_SELECTED | ODS_FOCUS) != 0 {
                    let mut f = r;
                    k::DrawFocusRect(dc, GuestPtr::of(&mut f));
                }
            }
            COLOR_RAINBOW => {
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                const CELL: i32 = 4;
                for y in (0..h).step_by(CELL as usize) {
                    for x in (0..w).step_by(CELL as usize) {
                        let (hue, sat) = cm::spectrum_at(x + CELL / 2, y + CELL / 2, w, h);
                        let (left, top) = (r.left + x, r.top + y);
                        fill(Rect { left, top, right: left + CELL, bottom: top + CELL }, cm::spectrum_color(hue, sat));
                    }
                }
                let (x, y) = cm::spectrum_point(hls.0, hls.2, w, h);
                let (x, y) = (r.left + x, r.top + y);
                fill(Rect { left: x - 3, top: y - 3, right: x + 4, bottom: y + 4 }, 0);
            }
            COLOR_LUMSCROLL => {
                let h = r.bottom - r.top;
                for y in (0..h).step_by(2) {
                    let lum = cm::luminance_at(y, h);
                    let row = Rect { top: r.top + y, bottom: r.top + y + 2, ..r };
                    fill(row, cm::hls_to_rgb(hls.0, lum, hls.2));
                }
                let at = r.top + cm::luminance_row(hls.1, h);
                fill(Rect { top: at - 1, bottom: at + 2, ..r }, 0);
            }
            COLOR_CURRENT => {
                let mid = (r.left + r.right) / 2;
                fill(Rect { right: mid, ..r }, color);
                fill(Rect { left: mid, ..r }, solid(color));
            }
            _ => {}
        }
    }
}

/// The nearest solid colour of the screen: the colour itself, as the
/// screen is true colour (inferred; our gdi32 has no `GetNearestColor`).
fn solid(color: u32) -> u32 {
    color & 0xFF_FFFF
}
