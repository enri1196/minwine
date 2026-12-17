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

use core::cell::RefCell;

use commdlg::color::{self as cm, HLSMAX};
use commdlg::err;
use guest_common::field;
use nt_types::abi::{ChooseColorW, DrawItemStruct, Rect};

use crate::file::{IDCANCEL, IDOK, PSH_HELP, WM_COMMAND, WM_INITDIALOG, WM_NCDESTROY};
use crate::imports::{self as k, ProcessHeap};
use crate::prop;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text;
use crate::tpl::{self, Tpl};
use nt_types::Ptr;
use nt_types::SPtr;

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

const WM_DRAWITEM: u32 = 0x2B;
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

/// The dialog's state, in a `RefCell` kept in a window property of the
/// dialog ([`prop`]).
struct Cc {
    /// The program's `CHOOSECOLOR`.
    cc: u64,
    hook: u64,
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

type St = RefCell<Cc>;

/// `BOOL ChooseColorW(LPCHOOSECOLORW)`.
#[unsafe(no_mangle)]
pub extern "system" fn ChooseColorW(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    run(p)
}

/// `BOOL ChooseColorA(LPCHOOSECOLORA)`: the same layout; no string is
/// read.
#[unsafe(no_mangle)]
pub extern "system" fn ChooseColorA(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    run(p)
}

fn fail(e: u32) -> u32 {
    crate::set_error(e);
    0
}

fn register(s: &str) -> u32 {
    let z = text::z(&text::lit(s));
    k::RegisterWindowMessageW(text::addr(&z))
}

fn run(p: u64) -> u32 {
    if p == 0 {
        return fail(err::CDERR_INITIALIZATION);
    }
    let c = GuestPtr::<ChooseColorW>::new(p);
    if field!(c, ChooseColorW.struct_size).read() != core::mem::size_of::<ChooseColorW>() as u32 {
        return fail(err::CDERR_STRUCTSIZE);
    }
    let flags = field!(c, ChooseColorW.flags).read();
    if flags & (CC_ENABLETEMPLATE | CC_ENABLETEMPLATEHANDLE) != 0 {
        crate::not_built(0x200, b"ChooseColor: CC_ENABLETEMPLATE(HANDLE)");
        return fail(err::CDERR_INITIALIZATION);
    }
    let cust = field!(c, ChooseColorW.cust_colors).read();
    if cust == 0 {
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
    GuestSlice::<u32>::new(GuestPtr::new(nt_types::wide(cust)), 16).read_into(&mut custom);
    let color = if flags & CC_RGBINIT != 0 { field!(c, ChooseColorW.rgb_result).read() & 0xFF_FFFF } else { 0 };
    let hls = cm::rgb_to_hls(color);
    let st = Cc {
        cc: p,
        hook: if flags & CC_ENABLEHOOK != 0 { nt_types::wide(field!(c, ChooseColorW.hook).read()) } else { 0 },
        flags,
        color,
        custom,
        hls,
        next_custom: 0,
        chosen: cm::BASIC.iter().position(|&x| x == color),
        updating: false,
        full: flags & CC_FULLOPEN != 0 && flags & CC_PREVENTFULLOPEN == 0,
        msg_ok: register("commdlg_ColorOK"),
        msg_setrgb: register("commdlg_SetRGBColor"),
    };
    let tpl = build(flags);
    let owner = field!(c, ChooseColorW.owner).read();
    let b = alloc::boxed::Box::new_in(RefCell::new(st), ProcessHeap::new());
    let (raw, heap) = alloc::boxed::Box::into_raw_with_allocator(b);
    let proc_ = dialog_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    let r = k::DialogBoxIndirectParamW(0, tpl.addr(), nt_types::wide(owner), proc_ as usize as u64, raw as u64);
    let st = ptr::unleak(raw, heap).into_inner();
    match r {
        -1 => fail(err::CDERR_DIALOGFAILURE),
        1 => {
            field!(c, ChooseColorW.rgb_result).write(st.color);
            GuestSlice::<u32>::new(GuestPtr::new(nt_types::wide(cust)), 16).copy_from(&st.custom);
            crate::set_error(0);
            1
        }
        _ => fail(0),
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

extern "system" fn dialog_proc(h: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    if msg == WM_INITDIALOG {
        prop::set(h, lp);
    }
    let s = prop::get(h);
    if s == 0 {
        return 0;
    }
    let c = ptr::leaked::<St>(s);
    let (hook, cc) = {
        let b = c.borrow();
        (b.hook, b.cc)
    };
    if msg == WM_NCDESTROY {
        // The dialog's last message: the state is forgotten here, and
        // freed once DialogBoxIndirectParamW has returned.
        prop::remove(h);
        return if hook != 0 { ptr::call4(hook, h, u64::from(msg), wp, lp) } else { 0 };
    }
    if msg == WM_INITDIALOG {
        init(c, h);
        if hook != 0 {
            return ptr::call4(hook, h, u64::from(msg), wp, cc);
        }
        return 1;
    }
    if hook != 0 {
        let r = ptr::call4(hook, h, u64::from(msg), wp, lp);
        if r != 0 {
            return r;
        }
    }
    let setrgb = c.borrow().msg_setrgb;
    match msg {
        WM_COMMAND => {
            command(c, h, wp as u16, (wp >> 16) as u16);
            1
        }
        WM_DRAWITEM => {
            draw(c, h, lp);
            1
        }
        m if m == setrgb && m != 0 => {
            set_rgb(c, h, lp as u32 & 0xFF_FFFF);
            1
        }
        _ => 0,
    }
}

/// `SETRGBSTRING`: a colour a basic or custom box holds is chosen; one no
/// box holds is kept only in the open dialog (D757: Windows kept the first
/// colour in the closed dialog, observed in runs 2 and 3; the open
/// dialog's answer is inferred and observed).
fn set_rgb(c: &St, h: u64, color: u32) {
    let (box_at, full) = {
        let b = c.borrow();
        let at = cm::BASIC
            .iter()
            .position(|&x| x == color)
            .or_else(|| b.custom.iter().position(|&x| x == color).map(|i| 48 + i));
        (at, b.full)
    };
    if box_at.is_some() || full {
        set_color(c, h, color, box_at);
    }
}

fn item(h: u64, id: u16) -> u64 {
    k::GetDlgItem(h, i32::from(id))
}

fn init(c: &St, h: u64) {
    let (color, full, chosen) = {
        let b = c.borrow();
        (b.color, b.full, b.chosen)
    };
    set_color(c, h, color, chosen);
    if !full {
        resize(h, CLOSED_W);
    }
}

/// Set the dialog's width to `w` dialog units.
fn resize(h: u64, w: i16) {
    let mut r = Rect { left: 0, top: 0, right: i32::from(w), bottom: i32::from(HEIGHT) };
    let rp = GuestPtr::of(&mut r);
    k::MapDialogRect(h, rp.addr());
    let mut win = Rect::default();
    let mut client = Rect::default();
    k::GetWindowRect(h, GuestPtr::of(&mut win).addr());
    k::GetClientRect(h, GuestPtr::of(&mut client).addr());
    let (fw, fh) = ((win.right - win.left) - client.right, (win.bottom - win.top) - client.bottom);
    let r = rp.read();
    k::SetWindowPos(h, 0, 0, 0, r.right + fw, r.bottom + fh, SWP_NOMOVE_NOZORDER);
}

/// Make `color` current (its HLS from it, unless `hls` is given), and
/// show it in the edits, the sample and the boxes.
fn set_color_hls(c: &St, h: u64, color: u32, hls: (u16, u16, u16), chosen: Option<usize>) {
    {
        let mut b = c.borrow_mut();
        b.color = color;
        b.hls = hls;
        b.chosen = chosen;
        b.updating = true;
    }
    let (r, g, bl) = (color & 0xFF, (color >> 8) & 0xFF, (color >> 16) & 0xFF);
    for (id, v) in [
        (COLOR_HUE, u32::from(hls.0)),
        (COLOR_SAT, u32::from(hls.2)),
        (COLOR_LUM, u32::from(hls.1)),
        (COLOR_RED, r),
        (COLOR_GREEN, g),
        (COLOR_BLUE, bl),
    ] {
        set_number(h, id, v);
    }
    c.borrow_mut().updating = false;
    for id in [COLOR_CURRENT, COLOR_RAINBOW, COLOR_LUMSCROLL] {
        k::InvalidateRect(item(h, id), 0, 1);
    }
    for i in 0..64u16 {
        let id = if i < 48 { BASIC_BASE + i } else { CUSTOM_BASE + i - 48 };
        k::InvalidateRect(item(h, id), 0, 1);
    }
}

fn set_color(c: &St, h: u64, color: u32, chosen: Option<usize>) {
    let hls = cm::rgb_to_hls(color);
    set_color_hls(c, h, color, hls, chosen);
}

fn set_number(h: u64, id: u16, v: u32) {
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
    text::set_window(item(h, id), &digits[..n]);
}

fn command(c: &St, h: u64, id: u16, code: u16) {
    match (id, code) {
        (IDOK, BN_CLICKED) => ok(c, h),
        (IDCANCEL, BN_CLICKED) => {
            k::EndDialog(h, 0);
        }
        (PSH_HELP, BN_CLICKED) => {
            let (cc, owner) = {
                let b = c.borrow();
                (b.cc, field!(GuestPtr::<ChooseColorW>::new(b.cc), ChooseColorW.owner).read())
            };
            let m = register("commdlg_help");
            if owner != 0 && m != 0 {
                k::SendMessageW(nt_types::wide(owner), m, h, cc);
            }
        }
        (COLOR_MIX, BN_CLICKED) => {
            c.borrow_mut().full = true;
            resize(h, OPEN_W);
            k::EnableWindow(item(h, COLOR_MIX), 0);
        }
        (COLOR_ADD, BN_CLICKED) => {
            let mut b = c.borrow_mut();
            let at = b.next_custom;
            b.custom[at] = b.color;
            b.next_custom = (at + 1) % 16;
            drop(b);
            k::InvalidateRect(item(h, CUSTOM_BASE + at as u16), 0, 1);
        }
        (BASIC_BASE..=0x102F, BN_CLICKED) => {
            let i = usize::from(id - BASIC_BASE);
            set_color(c, h, cm::BASIC[i], Some(i));
        }
        (CUSTOM_BASE..=0x110F, BN_CLICKED) => {
            let i = usize::from(id - CUSTOM_BASE);
            let color = c.borrow().custom[i];
            c.borrow_mut().next_custom = i;
            set_color(c, h, color, Some(48 + i));
        }
        (COLOR_RAINBOW, STN_CLICKED) => {
            let (x, y, w, hh) = click_in(h, COLOR_RAINBOW);
            let (hue, sat) = cm::spectrum_at(x, y, w, hh);
            let mut lum = c.borrow().hls.1;
            // A black or white colour has no hue to show: the middle
            // luminance (inferred).
            if lum == 0 || i32::from(lum) == HLSMAX {
                lum = (HLSMAX / 2) as u16;
            }
            set_color_hls(c, h, cm::hls_to_rgb(hue, lum, sat), (hue, lum, sat), None);
        }
        (COLOR_LUMSCROLL, STN_CLICKED) => {
            let (_, y, _, hh) = click_in(h, COLOR_LUMSCROLL);
            let (hue, _, sat) = c.borrow().hls;
            let lum = cm::luminance_at(y, hh);
            set_color_hls(c, h, cm::hls_to_rgb(hue, lum, sat), (hue, lum, sat), None);
        }
        (COLOR_HUE..=COLOR_BLUE, EN_CHANGE) => edited(c, h, id),
        _ => {}
    }
}

/// Where the last click was in control `id`, and the control's size.
fn click_in(h: u64, id: u16) -> (i32, i32, i32, i32) {
    let w = item(h, id);
    let pos = k::GetMessagePos();
    let mut pt = [i32::from(pos as i16), i32::from((pos >> 16) as i16)];
    k::ScreenToClient(w, GuestPtr::of(&mut pt).addr());
    let mut r = Rect::default();
    k::GetClientRect(w, GuestPtr::of(&mut r).addr());
    (pt[0], pt[1], r.right.max(1), r.bottom.max(1))
}

/// An edit changed: the colour from the HLS or the RGB edits.
fn edited(c: &St, h: u64, id: u16) {
    if c.borrow().updating {
        return;
    }
    let read = |id: u16, max: u32| cm::parse_value(&text::window(item(h, id)), max);
    let (Some(v), cur) = (read(id, if id <= COLOR_LUM { HLSMAX as u32 } else { 255 }), c.borrow().hls) else { return };
    let color = c.borrow().color;
    if id <= COLOR_LUM {
        let (mut hue, mut lum, mut sat) = cur;
        match id {
            COLOR_HUE => hue = v.min(HLSMAX as u32 - 1) as u16,
            COLOR_SAT => sat = v as u16,
            _ => lum = v as u16,
        }
        let rgb = cm::hls_to_rgb(hue, lum, sat);
        let mut b = c.borrow_mut();
        b.color = rgb;
        b.hls = (hue, lum, sat);
        b.chosen = None;
        drop(b);
        refresh_rgb(c, h, rgb);
    } else {
        let mut parts = [color & 0xFF, (color >> 8) & 0xFF, (color >> 16) & 0xFF];
        parts[usize::from(id - COLOR_RED)] = v;
        let rgb = cm::rgb(parts[0] as u8, parts[1] as u8, parts[2] as u8);
        let hls = cm::rgb_to_hls(rgb);
        let mut b = c.borrow_mut();
        b.color = rgb;
        b.hls = hls;
        b.chosen = None;
        drop(b);
        refresh_hls(c, h, hls);
    }
}

/// After an HLS edit: the RGB edits and the pictures.
fn refresh_rgb(c: &St, h: u64, rgb: u32) {
    c.borrow_mut().updating = true;
    set_number(h, COLOR_RED, rgb & 0xFF);
    set_number(h, COLOR_GREEN, (rgb >> 8) & 0xFF);
    set_number(h, COLOR_BLUE, (rgb >> 16) & 0xFF);
    c.borrow_mut().updating = false;
    for id in [COLOR_CURRENT, COLOR_RAINBOW, COLOR_LUMSCROLL] {
        k::InvalidateRect(item(h, id), 0, 1);
    }
}

/// After an RGB edit: the HLS edits and the pictures.
fn refresh_hls(c: &St, h: u64, hls: (u16, u16, u16)) {
    c.borrow_mut().updating = true;
    set_number(h, COLOR_HUE, u32::from(hls.0));
    set_number(h, COLOR_SAT, u32::from(hls.2));
    set_number(h, COLOR_LUM, u32::from(hls.1));
    c.borrow_mut().updating = false;
    for id in [COLOR_CURRENT, COLOR_RAINBOW, COLOR_LUMSCROLL] {
        k::InvalidateRect(item(h, id), 0, 1);
    }
}

fn ok(c: &St, h: u64) {
    let (cc, hook, msg_ok, flags, color) = {
        let b = c.borrow();
        (b.cc, b.hook, b.msg_ok, b.flags, b.color)
    };
    let color = if flags & CC_SOLIDCOLOR != 0 { solid(h, color) } else { color };
    c.borrow_mut().color = color;
    field!(GuestPtr::<ChooseColorW>::new(cc), ChooseColorW.rgb_result).write(color);
    if hook != 0 && msg_ok != 0 && ptr::call4(hook, h, u64::from(msg_ok), 0, cc) != 0 {
        return;
    }
    k::EndDialog(h, 1);
}

/// The nearest solid colour of the screen: the colour itself, as the
/// screen is true colour (inferred; our gdi32 has no `GetNearestColor`).
fn solid(_h: u64, color: u32) -> u32 {
    color & 0xFF_FFFF
}

fn fill(dc: u64, r: &Rect, color: u32) {
    let brush = k::CreateSolidBrush(color);
    let mut rr = *r;
    k::FillRect(dc, GuestPtr::of(&mut rr).addr(), brush);
    k::DeleteObject(brush);
}

/// `WM_DRAWITEM` for a colour box, the spectrum, the bar or the sample.
fn draw(c: &St, h: u64, lp: u64) {
    let d = GuestPtr::<DrawItemStruct>::new(lp).read();
    let id = d.ctl_id as u16;
    let (dc, r) = (d.hdc, d.rc_item);
    let (color, hls, custom, chosen) = {
        let b = c.borrow();
        (b.color, b.hls, b.custom, b.chosen)
    };
    match id {
        BASIC_BASE..=0x102F | CUSTOM_BASE..=0x110F => {
            let (i, v) = if id < CUSTOM_BASE {
                (usize::from(id - BASIC_BASE), cm::BASIC[usize::from(id - BASIC_BASE)])
            } else {
                (48 + usize::from(id - CUSTOM_BASE), custom[usize::from(id - CUSTOM_BASE)])
            };
            fill(nt_types::wide(dc), &r, k::GetSysColor(COLOR_BTNFACE));
            let inner = Rect { left: r.left + 2, top: r.top + 2, right: r.right - 2, bottom: r.bottom - 2 };
            fill(nt_types::wide(dc), &inner, v);
            let mut e = inner;
            // EDGE_SUNKEN, BF_RECT.
            k::DrawEdge(nt_types::wide(dc), GuestPtr::of(&mut e).addr(), 0xA, 0xF);
            if chosen == Some(i) || d.item_state & (ODS_SELECTED | ODS_FOCUS) != 0 {
                let mut f = r;
                k::DrawFocusRect(nt_types::wide(dc), GuestPtr::of(&mut f).addr());
            }
        }
        COLOR_RAINBOW => {
            let (w, hh) = (r.right - r.left, r.bottom - r.top);
            const CELL: i32 = 4;
            let mut y = 0;
            while y < hh {
                let mut x = 0;
                while x < w {
                    let (hue, sat) = cm::spectrum_at(x + CELL / 2, y + CELL / 2, w, hh);
                    let cell =
                        Rect { left: r.left + x, top: r.top + y, right: r.left + x + CELL, bottom: r.top + y + CELL };
                    fill(nt_types::wide(dc), &cell, cm::spectrum_color(hue, sat));
                    x += CELL;
                }
                y += CELL;
            }
            let (px, py) = cm::spectrum_point(hls.0, hls.2, w, hh);
            let mark =
                Rect { left: r.left + px - 3, top: r.top + py - 3, right: r.left + px + 4, bottom: r.top + py + 4 };
            fill(nt_types::wide(dc), &mark, 0);
        }
        COLOR_LUMSCROLL => {
            let hh = r.bottom - r.top;
            let mut y = 0;
            while y < hh {
                let lum = cm::luminance_at(y, hh);
                let row = Rect { left: r.left, top: r.top + y, right: r.right, bottom: r.top + y + 2 };
                fill(nt_types::wide(dc), &row, cm::hls_to_rgb(hls.0, lum, hls.2));
                y += 2;
            }
            let at = cm::luminance_row(hls.1, hh);
            let mark = Rect { left: r.left, top: r.top + at - 1, right: r.right, bottom: r.top + at + 2 };
            fill(nt_types::wide(dc), &mark, 0);
        }
        COLOR_CURRENT => {
            let mid = (r.left + r.right) / 2;
            fill(nt_types::wide(dc), &Rect { right: mid, ..r }, color);
            fill(nt_types::wide(dc), &Rect { left: mid, ..r }, solid(h, color));
        }
        _ => {}
    }
}
