//! `ChooseFontA/W` (D753 §7): the classic font dialog, from user32's
//! controls in a template made here.
//!
//! The faces are those `EnumFontFamiliesExW` gives for `DEFAULT_CHARSET`,
//! filtered by the `CF_*` flags; the styles are Regular, Italic, Bold and
//! Bold Italic; the sizes are the classic TrueType list. `CF_EFFECTS`
//! adds Strikeout, Underline and the 16 colours; the sample draws the
//! current choice. `CF_ENABLEHOOK`'s hook gets each message first, and
//! `WM_CHOOSEFONT_GETLOGFONT` answers the current choice.

use core::cell::{Cell, RefCell};

use commdlg::font::{self as fm, STYLES};
use commdlg::{eq_fold, err, fold};
use guest_common::field;
use nt_types::abi::{ChooseFontW, DrawItemStruct, EnumLogFontExW, LogFontA, LogFontW};

use crate::file::{
    BM_GETCHECK, BM_SETCHECK, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CHX1, CMB1, CMB2, IDCANCEL, IDOK, List,
    PSH_HELP, STC1, STC2, STC3, STC4, WM_COMMAND, WM_INITDIALOG, WM_NCDESTROY, list,
};
use crate::imports::{self as k, ProcessHeap};
use crate::prop;
use crate::ptr::{self, GuestPtr};
use crate::text::{self, W};
use crate::tpl::{self, Tpl};
use nt_types::Ptr;
use nt_types::SPtr;

const CF_SCREENFONTS: u32 = 0x1;
const CF_PRINTERFONTS: u32 = 0x2;
const CF_SHOWHELP: u32 = 0x4;
const CF_ENABLEHOOK: u32 = 0x8;
const CF_ENABLETEMPLATE: u32 = 0x10;
const CF_ENABLETEMPLATEHANDLE: u32 = 0x20;
const CF_INITTOLOGFONTSTRUCT: u32 = 0x40;
const CF_USESTYLE: u32 = 0x80;
const CF_EFFECTS: u32 = 0x100;
const CF_APPLY: u32 = 0x200;
const CF_NOVECTORFONTS: u32 = 0x800;
const CF_LIMITSIZE: u32 = 0x2000;
const CF_FIXEDPITCHONLY: u32 = 0x4000;
const CF_FORCEFONTEXIST: u32 = 0x1_0000;
const CF_SCALABLEONLY: u32 = 0x2_0000;
const CF_TTONLY: u32 = 0x4_0000;
const CF_NOFACESEL: u32 = 0x8_0000;
const CF_NOSTYLESEL: u32 = 0x10_0000;
const CF_NOSIZESEL: u32 = 0x20_0000;
const CF_NOSCRIPTSEL: u32 = 0x80_0000;
const CF_NOVERTFONTS: u32 = 0x100_0000;

const BOLD_FONTTYPE: u16 = 0x100;
const ITALIC_FONTTYPE: u16 = 0x200;
const REGULAR_FONTTYPE: u16 = 0x400;
const SCREEN_FONTTYPE: u16 = 0x2000;
const SIMULATED_FONTTYPE: u16 = 0x8000;

const RASTER_FONTTYPE: u32 = 0x1;
const DEVICE_FONTTYPE: u32 = 0x2;
const TRUETYPE_FONTTYPE: u32 = 0x4;
const DEFAULT_CHARSET: u8 = 1;
const SYMBOL_CHARSET: u8 = 2;
const FIXED_PITCH: u8 = 1;
const LOGPIXELSY: i32 = 90;

/// `WM_USER + 1`.
const WM_CHOOSEFONT_GETLOGFONT: u32 = 0x401;
const WM_DRAWITEM: u32 = 0x2B;

// dlgs.h.
const CHX2: u16 = 0x411;
const CMB3: u16 = 0x472;
const CMB4: u16 = 0x473;
const CMB5: u16 = 0x474;
const STC5: u16 = 0x444;
const STC7: u16 = 0x446;
const GRP1: u16 = 0x430;
const GRP2: u16 = 0x431;
const PSH3: u16 = 0x402;

const CB_GETLBTEXT: u32 = 0x148;
const CB_GETLBTEXTLEN: u32 = 0x149;
const CB_RESETCONTENT: u32 = 0x14B;
const CB_GETITEMDATA: u32 = 0x150;
const CB_SETITEMDATA: u32 = 0x151;
const CB_FINDSTRINGEXACT: u32 = 0x158;
const CB_ERR: u64 = u64::MAX;
const CBN_SELCHANGE: u16 = 1;
const CBN_EDITCHANGE: u16 = 5;
const BN_CLICKED: u16 = 0;
const CBS_SIMPLE: u32 = 0x1;
const CBS_DROPDOWNLIST: u32 = 0x3;
const CBS_AUTOHSCROLL: u32 = 0x40;
const CBS_HASSTRINGS: u32 = 0x200;
const CBS_DISABLENOSCROLL: u32 = 0x800;
const BS_AUTOCHECKBOX: u32 = 0x3;
const BS_GROUPBOX: u32 = 0x7;
const SS_OWNERDRAW: u32 = 0xD;
const COLOR_BTNFACE: i32 = 15;
const COLOR_GRAYTEXT: i32 = 17;
const MB_ICONWARNING: u32 = 0x30;

/// The 16 colours of the colour combo, with their names (the classic
/// list, inferred).
const COLORS: [(&str, u32); 16] = [
    ("Black", 0x00_0000),
    ("Maroon", 0x00_0080),
    ("Green", 0x00_8000),
    ("Olive", 0x00_8080),
    ("Navy", 0x80_0000),
    ("Purple", 0x80_0080),
    ("Teal", 0x80_8000),
    ("Gray", 0x80_8080),
    ("Silver", 0xC0_C0C0),
    ("Red", 0x00_00FF),
    ("Lime", 0x00_FF00),
    ("Yellow", 0x00_FFFF),
    ("Blue", 0xFF_0000),
    ("Fuchsia", 0xFF_00FF),
    ("Aqua", 0xFF_FF00),
    ("White", 0xFF_FFFF),
];

/// A face the dialog lists.
struct Face {
    name: W,
    /// The `LOGFONT` `EnumFontFamiliesExW` gave first for it.
    lf: LogFontW,
    /// Its character sets, with their script names.
    scripts: List<(u8, W)>,
    /// `EnumFontFamiliesExW`'s font type for it (`TRUETYPE_FONTTYPE`...).
    ty: u32,
}

/// The dialog's state, in a `RefCell` kept in a window property of the
/// dialog ([`prop`]).
struct Cf {
    cf: u64,
    ansi: bool,
    hook: u64,
    flags: u32,
    faces: List<Face>,
    dpi: i32,
    /// The face's name as shown (typed or chosen).
    face: W,
    style: usize,
    /// The size in tenths of a point; 0 when none.
    size: i32,
    color: u32,
    strike: bool,
    underline: bool,
    charset: u8,
}

type St = RefCell<Cf>;

/// `BOOL ChooseFontW(LPCHOOSEFONTW)`.
#[unsafe(no_mangle)]
pub extern "system" fn ChooseFontW(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    run(p, false)
}

/// `BOOL ChooseFontA(LPCHOOSEFONTA)`: the same layout, with a `LOGFONTA`
/// and an ANSI `lpszStyle`.
#[unsafe(no_mangle)]
pub extern "system" fn ChooseFontA(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    run(p, true)
}

fn fail(e: u32) -> u32 {
    crate::set_error(e);
    0
}

fn run(p: u64, ansi: bool) -> u32 {
    if p == 0 {
        return fail(err::CDERR_INITIALIZATION);
    }
    let c = GuestPtr::<ChooseFontW>::new(p);
    if field!(c, ChooseFontW.struct_size).read() != core::mem::size_of::<ChooseFontW>() as u32 {
        return fail(err::CDERR_STRUCTSIZE);
    }
    let flags = field!(c, ChooseFontW.flags).read();
    if flags & (CF_ENABLETEMPLATE | CF_ENABLETEMPLATEHANDLE) != 0 {
        crate::not_built(0x400, b"ChooseFont: CF_ENABLETEMPLATE(HANDLE)");
        return fail(err::CDERR_INITIALIZATION);
    }
    // A NULL lpLogFont still shows the dialog (D756, observed: Cancel
    // gives FALSE and no error); nothing is read from it or written to it
    // (inferred).
    let lfp = field!(c, ChooseFontW.log_font).read();
    let (min, max) = (field!(c, ChooseFontW.size_min).read(), field!(c, ChooseFontW.size_max).read());
    if flags & CF_LIMITSIZE != 0 && max < min {
        return fail(err::CFERR_MAXLESSTHANMIN);
    }
    // No printer (§8): printer fonts alone are none.
    if flags & (CF_SCREENFONTS | CF_PRINTERFONTS) == CF_PRINTERFONTS {
        return fail(err::CFERR_NOFONTS);
    }
    let faces = enumerate(flags);
    if faces.is_empty() {
        return fail(err::CFERR_NOFONTS);
    }
    let dc = k::GetDC(0);
    let dpi = k::GetDeviceCaps(dc, LOGPIXELSY).max(1);
    k::ReleaseDC(0, dc);
    let mut st = Cf {
        cf: p,
        ansi,
        hook: if flags & CF_ENABLEHOOK != 0 { nt_types::wide(field!(c, ChooseFontW.hook).read()) } else { 0 },
        flags,
        faces,
        dpi,
        face: text::new(),
        style: 0,
        size: 0,
        color: if flags & CF_EFFECTS != 0 { field!(c, ChooseFontW.rgb_colors).read() & 0xFF_FFFF } else { 0 },
        strike: false,
        underline: false,
        charset: DEFAULT_CHARSET,
    };
    if flags & CF_INITTOLOGFONTSTRUCT != 0 && lfp != 0 {
        let lf = read_lf(nt_types::wide(lfp), ansi);
        st.face = text::of(face_of(&lf.face_name));
        st.style = fm::style_of(lf.weight, lf.italic != 0);
        // The nearest whole point (inferred).
        let t = fm::tenths_of(lf.height, dpi);
        st.size = if t == 0 { 0 } else { (t + 5) / 10 * 10 };
        st.strike = lf.strike_out != 0;
        st.underline = lf.underline != 0;
        st.charset = lf.char_set;
    }
    if flags & CF_USESTYLE != 0 {
        let sp = field!(c, ChooseFontW.style).read();
        if sp != 0 {
            let name = if ansi { text::read_a(nt_types::wide(sp)) } else { text::read(nt_types::wide(sp)) };
            if let Some(i) = STYLES.iter().position(|s| eq_fold(&text::lit(s.0), &name)) {
                st.style = i;
            }
        }
    }
    let tpl = build(flags);
    let owner = field!(c, ChooseFontW.owner).read();
    let b = alloc::boxed::Box::new_in(RefCell::new(st), ProcessHeap::new());
    let (raw, heap) = alloc::boxed::Box::into_raw_with_allocator(b);
    let proc_ = dialog_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    let r = k::DialogBoxIndirectParamW(0, tpl.addr(), nt_types::wide(owner), proc_ as usize as u64, raw as u64);
    let st = ptr::unleak(raw, heap).into_inner();
    match r {
        -1 => fail(err::CDERR_DIALOGFAILURE),
        1 => {
            write_result(&st);
            crate::set_error(0);
            1
        }
        _ => fail(0),
    }
}

fn face_of(name: &[u16; 32]) -> &[u16] {
    let n = name.iter().position(|&c| c == 0).unwrap_or(32);
    &name[..n]
}

fn read_lf(p: u64, ansi: bool) -> LogFontW {
    if !ansi {
        return GuestPtr::<LogFontW>::new(p).read();
    }
    let a = GuestPtr::<LogFontA>::new(p).read();
    let mut w = LogFontW {
        height: a.height,
        width: a.width,
        escapement: a.escapement,
        orientation: a.orientation,
        weight: a.weight,
        italic: a.italic,
        underline: a.underline,
        strike_out: a.strike_out,
        char_set: a.char_set,
        out_precision: a.out_precision,
        clip_precision: a.clip_precision,
        quality: a.quality,
        pitch_and_family: a.pitch_and_family,
        ..LogFontW::default()
    };
    let n = a.face_name.iter().position(|&c| c == 0).unwrap_or(32);
    let mut bytes = a.face_name;
    let wide = text::from_a(GuestPtr::of(&mut bytes).addr(), n);
    let m = wide.len().min(31);
    w.face_name[..m].copy_from_slice(&wide[..m]);
    w
}

fn write_lf(p: u64, ansi: bool, lf: &LogFontW) {
    if p == 0 {
        return;
    }
    if !ansi {
        GuestPtr::<LogFontW>::new(p).write(*lf);
        return;
    }
    let mut a = LogFontA {
        height: lf.height,
        width: lf.width,
        escapement: lf.escapement,
        orientation: lf.orientation,
        weight: lf.weight,
        italic: lf.italic,
        underline: lf.underline,
        strike_out: lf.strike_out,
        char_set: lf.char_set,
        out_precision: lf.out_precision,
        clip_precision: lf.clip_precision,
        quality: lf.quality,
        pitch_and_family: lf.pitch_and_family,
        ..LogFontA::default()
    };
    let bytes = text::to_a(face_of(&lf.face_name));
    let n = bytes.iter().position(|&c| c == 0).unwrap_or(bytes.len()).min(31);
    a.face_name[..n].copy_from_slice(&bytes[..n]);
    GuestPtr::<LogFontA>::new(p).write(a);
}

// ------------------------------------------------------------ the faces

struct Enum {
    flags: u32,
    faces: List<Face>,
}

extern "system" fn enum_proc(elf: Ptr, _ntm: Ptr, ty: u32, lp: SPtr) -> i32 {
    let elf = nt_types::wide(elf);
    let _ntm = nt_types::wide(_ntm);
    let lp = nt_types::wide_s(lp);
    let e = ptr::leaked::<RefCell<Enum>>(lp);
    let mut e = e.borrow_mut();
    let x = GuestPtr::<EnumLogFontExW>::new(elf).read();
    let lf = x.elf_log_font;
    let name = face_of(&lf.face_name);
    let flags = e.flags;
    if !fm::listed(name, flags & CF_NOVERTFONTS != 0) {
        return 1;
    }
    let tt = ty & TRUETYPE_FONTTYPE != 0;
    let raster = ty & RASTER_FONTTYPE != 0;
    let vector = !tt && !raster && ty & DEVICE_FONTTYPE == 0;
    if (flags & CF_TTONLY != 0 && !tt)
        || (flags & CF_SCALABLEONLY != 0 && raster)
        || (flags & CF_NOVECTORFONTS != 0 && vector)
        || (flags & CF_FIXEDPITCHONLY != 0 && lf.pitch_and_family & 3 != FIXED_PITCH)
    {
        return 1;
    }
    let n = x.elf_script.iter().position(|&c| c == 0).unwrap_or(32);
    let script = text::of(&x.elf_script[..n]);
    if let Some(f) = e.faces.iter_mut().find(|f| eq_fold(&f.name, name)) {
        if !f.scripts.iter().any(|s| s.0 == lf.char_set) {
            f.scripts.push((lf.char_set, script));
        }
        return 1;
    }
    let mut scripts = list();
    scripts.push((lf.char_set, script));
    e.faces.push(Face { name: text::of(name), lf, scripts, ty });
    1
}

fn enumerate(flags: u32) -> List<Face> {
    let e = RefCell::new(Enum { flags, faces: list() });
    let mut lf = LogFontW { char_set: DEFAULT_CHARSET, ..LogFontW::default() };
    let dc = k::GetDC(0);
    let proc_ = enum_proc as extern "system" fn(nt_types::Ptr, nt_types::Ptr, u32, nt_types::SPtr) -> i32;
    k::EnumFontFamiliesExW(dc, GuestPtr::of(&mut lf).addr(), proc_ as usize as u64, &e as *const _ as u64, 0);
    k::ReleaseDC(0, dc);
    let mut faces = e.into_inner().faces;
    faces.sort_unstable_by(|a, b| a.name.iter().map(|&c| fold(c)).cmp(b.name.iter().map(|&c| fold(c))));
    faces
}

// ------------------------------------------------------------ the template

fn build(flags: u32) -> Tpl {
    let s = |x: &str| text::lit(x);
    let mut t = Tpl::new(tpl::DIALOG, 276, 178, &s("Font"));
    let child = tpl::CHILD;
    let tab = child | tpl::WS_TABSTOP;
    let simple = tab | tpl::WS_VSCROLL | CBS_SIMPLE | CBS_AUTOHSCROLL | CBS_HASSTRINGS | CBS_DISABLENOSCROLL;
    t.item(tpl::STATIC, child, STC1, 7, 7, 98, 9, &s("&Font:"));
    t.item(tpl::COMBOBOX, simple | tpl::WS_GROUP, CMB1, 7, 16, 98, 76, &[]);
    t.item(tpl::STATIC, child, STC2, 110, 7, 74, 9, &s("Font st&yle:"));
    t.item(tpl::COMBOBOX, simple, CMB2, 110, 16, 74, 76, &[]);
    t.item(tpl::STATIC, child, STC3, 190, 7, 36, 9, &s("&Size:"));
    t.item(tpl::COMBOBOX, simple, CMB3, 190, 16, 36, 76, &[]);
    t.item(tpl::BUTTON, tab | tpl::WS_GROUP | 1, IDOK, 232, 16, 40, 14, &s("OK"));
    t.item(tpl::BUTTON, tab, IDCANCEL, 232, 32, 40, 14, &s("Cancel"));
    if flags & CF_APPLY != 0 {
        t.item(tpl::BUTTON, tab, PSH3, 232, 48, 40, 14, &s("&Apply"));
    }
    if flags & CF_SHOWHELP != 0 {
        t.item(tpl::BUTTON, tab, PSH_HELP, 232, 64, 40, 14, &s("&Help"));
    }
    if flags & CF_EFFECTS != 0 {
        t.item(tpl::BUTTON, child | BS_GROUPBOX | tpl::WS_GROUP, GRP1, 7, 97, 98, 72, &s("Effects"));
        t.item(tpl::BUTTON, tab | BS_AUTOCHECKBOX, CHX1, 13, 110, 49, 10, &s("Stri&keout"));
        t.item(tpl::BUTTON, tab | BS_AUTOCHECKBOX, CHX2, 13, 123, 51, 10, &s("&Underline"));
        t.item(tpl::STATIC, child, STC4, 13, 136, 30, 9, &s("&Color:"));
        t.item(tpl::COMBOBOX, tab | CBS_DROPDOWNLIST | CBS_HASSTRINGS | tpl::WS_VSCROLL, CMB4, 13, 146, 82, 100, &[]);
    }
    t.item(tpl::BUTTON, child | BS_GROUPBOX | tpl::WS_GROUP, GRP2, 110, 97, 116, 43, &s("Sample"));
    t.item(tpl::STATIC, child | SS_OWNERDRAW, STC5, 116, 106, 104, 30, &[]);
    if flags & CF_NOSCRIPTSEL == 0 {
        t.item(tpl::STATIC, child, STC7, 110, 147, 30, 9, &s("Sc&ript:"));
        t.item(tpl::COMBOBOX, tab | CBS_DROPDOWNLIST | CBS_HASSTRINGS | tpl::WS_VSCROLL, CMB5, 110, 157, 116, 60, &[]);
    }
    t
}

// ------------------------------------------------------------ the dialog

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
    let (hook, cf) = {
        let b = c.borrow();
        (b.hook, b.cf)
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
            return ptr::call4(hook, h, u64::from(msg), wp, cf);
        }
        return 1;
    }
    if hook != 0 {
        let r = ptr::call4(hook, h, u64::from(msg), wp, lp);
        if r != 0 {
            return r;
        }
    }
    match msg {
        WM_COMMAND => {
            command(c, h, wp as u16, (wp >> 16) as u16);
            1
        }
        WM_DRAWITEM => {
            draw(c, lp);
            1
        }
        WM_CHOOSEFONT_GETLOGFONT if lp != 0 => {
            let ansi = c.borrow().ansi;
            let lf = current(c, h);
            write_lf(lp, ansi, &lf);
            1
        }
        _ => 0,
    }
}

fn item(h: u64, id: u16) -> u64 {
    k::GetDlgItem(h, i32::from(id))
}

fn send(h: u64, id: u16, msg: u32, wp: u64, lp: u64) -> u64 {
    k::SendMessageW(item(h, id), msg, wp, lp)
}

fn add(h: u64, id: u16, s: &[u16]) -> u64 {
    let z = text::z(s);
    send(h, id, CB_ADDSTRING, 0, text::addr(&z))
}

fn find(h: u64, id: u16, s: &[u16]) -> Option<u64> {
    let z = text::z(s);
    let r = send(h, id, CB_FINDSTRINGEXACT, u64::MAX, text::addr(&z));
    (r != CB_ERR && item(h, id) != 0).then_some(r)
}

fn selected(h: u64, id: u16) -> Option<u64> {
    let r = send(h, id, CB_GETCURSEL, 0, 0);
    (r != CB_ERR && item(h, id) != 0).then_some(r)
}

/// The text of the item `i` of combo `id`.
fn item_text(h: u64, id: u16, i: u64) -> W {
    let n = send(h, id, CB_GETLBTEXTLEN, i, 0);
    if n == CB_ERR {
        return text::new();
    }
    let mut buf = text::new();
    buf.resize(n as usize + 1, 0);
    send(h, id, CB_GETLBTEXT, i, text::addr(&buf));
    buf.truncate(n as usize);
    buf
}

/// The size text of `tenths`: "10", or "10.5".
fn size_text(tenths: i32) -> W {
    let mut s = text::new();
    if tenths < 0 {
        s.push(u16::from(b'-'));
    }
    let t = tenths.unsigned_abs();
    let mut digits = [0u16; 12];
    let mut n = 0;
    let mut x = t / 10;
    loop {
        digits[n] = u16::from(b'0') + (x % 10) as u16;
        n += 1;
        x /= 10;
        if x == 0 {
            break;
        }
    }
    s.extend(digits[..n].iter().rev());
    if !t.is_multiple_of(10) {
        s.push(u16::from(b'.'));
        s.push(u16::from(b'0') + (t % 10) as u16);
    }
    s
}

/// A typed size in tenths of a point: digits and at most one decimal
/// place; `None` when it is not a positive number.
fn parse_size(s: &[u16]) -> Option<i32> {
    let s: &[u16] = {
        let a = s.iter().position(|&c| c != u16::from(b' ')).unwrap_or(s.len());
        let b = s.iter().rposition(|&c| c != u16::from(b' ')).map_or(a, |i| i + 1);
        &s[a..b.max(a)]
    };
    let mut whole: i32 = 0;
    let mut frac: Option<i32> = None;
    let mut any = false;
    for &c in s {
        match c {
            0x30..=0x39 => {
                any = true;
                let d = i32::from(c - 0x30);
                match frac {
                    None => whole = whole.checked_mul(10)?.checked_add(d)?,
                    Some(f) if f < 0 => frac = Some(d),
                    Some(_) => {}
                }
            }
            0x2E if frac.is_none() => frac = Some(-1),
            _ => return None,
        }
    }
    let t = whole.checked_mul(10)?.checked_add(frac.unwrap_or(0).max(0))?;
    (any && t > 0).then_some(t)
}

fn init(c: &St, h: u64) {
    let (flags, faces_n) = {
        let b = c.borrow();
        (b.flags, b.faces.len())
    };
    for i in 0..faces_n {
        let name = text::of(&c.borrow().faces[i].name);
        add(h, CMB1, &name);
    }
    for s in STYLES {
        add(h, CMB2, &text::lit(s.0));
    }
    let (min, max) = {
        let p = GuestPtr::<ChooseFontW>::new(c.borrow().cf);
        (field!(p, ChooseFontW.size_min).read(), field!(p, ChooseFontW.size_max).read())
    };
    for sz in fm::sizes(flags & CF_LIMITSIZE != 0, min, max) {
        add(h, CMB3, &size_text(i32::from(sz) * 10));
    }
    if flags & CF_EFFECTS != 0 {
        let color = c.borrow().color;
        let mut at = None;
        for (i, (name, v)) in COLORS.iter().enumerate() {
            add(h, CMB4, &text::lit(name));
            send(h, CMB4, CB_SETITEMDATA, i as u64, u64::from(*v));
            if *v == color {
                at = Some(i);
            }
        }
        let at = at.unwrap_or_else(|| {
            // A colour not in the list shows as "Custom" (inferred).
            let i = add(h, CMB4, &text::lit("Custom"));
            send(h, CMB4, CB_SETITEMDATA, i, u64::from(color));
            i as usize
        });
        send(h, CMB4, CB_SETCURSEL, at as u64, 0);
        let (strike, underline) = {
            let b = c.borrow();
            (b.strike, b.underline)
        };
        send(h, CHX1, BM_SETCHECK, u64::from(strike), 0);
        send(h, CHX2, BM_SETCHECK, u64::from(underline), 0);
    }
    let (face, style, size) = {
        let b = c.borrow();
        (text::of(&b.face), b.style, b.size)
    };
    if flags & CF_NOFACESEL == 0 && !face.is_empty() {
        if let Some(i) = find(h, CMB1, &face) {
            send(h, CMB1, CB_SETCURSEL, i, 0);
            let name = item_text(h, CMB1, i);
            c.borrow_mut().face = name;
        } else {
            text::set_window(item(h, CMB1), &face);
        }
    }
    if flags & CF_NOSTYLESEL == 0 {
        send(h, CMB2, CB_SETCURSEL, style as u64, 0);
    }
    if flags & CF_NOSIZESEL == 0 && size != 0 {
        let st = size_text(size);
        match find(h, CMB3, &st) {
            Some(i) => {
                send(h, CMB3, CB_SETCURSEL, i, 0);
            }
            None => text::set_window(item(h, CMB3), &st),
        }
    }
    scripts(c, h);
}

/// Refill the script combo for the current face, keeping the character
/// set when the face has it.
fn scripts(c: &St, h: u64) {
    if item(h, CMB5) == 0 {
        return;
    }
    send(h, CMB5, CB_RESETCONTENT, 0, 0);
    let list: List<(u8, W)> = {
        let b = c.borrow();
        let mut l = list();
        if let Some(f) = b.faces.iter().find(|f| eq_fold(&f.name, &b.face)) {
            for (cs, name) in &f.scripts {
                l.push((*cs, text::of(name)));
            }
        }
        l
    };
    let want = c.borrow().charset;
    let mut at = None;
    for (cs, name) in &list {
        let i = add(h, CMB5, name);
        send(h, CMB5, CB_SETITEMDATA, i, u64::from(*cs));
        if *cs == want {
            at = Some(i);
        }
    }
    if let Some((cs, _)) = list.first() {
        let i = at.unwrap_or(0);
        send(h, CMB5, CB_SETCURSEL, i, 0);
        if at.is_none() {
            c.borrow_mut().charset = *cs;
        }
    }
}

fn command(c: &St, h: u64, id: u16, code: u16) {
    match (id, code) {
        (IDOK, BN_CLICKED) => ok(c, h),
        (IDCANCEL, BN_CLICKED) => {
            k::EndDialog(h, 0);
        }
        (PSH_HELP, BN_CLICKED) => {
            let cf = c.borrow().cf;
            let owner = field!(GuestPtr::<ChooseFontW>::new(cf), ChooseFontW.owner).read();
            let z = text::z(&text::lit("commdlg_help"));
            let m = k::RegisterWindowMessageW(text::addr(&z));
            if owner != 0 && m != 0 {
                k::SendMessageW(nt_types::wide(owner), m, h, cf);
            }
        }
        // Apply reaches the hook only (D753 §7).
        (PSH3, BN_CLICKED) => {}
        (CMB1, CBN_SELCHANGE) => {
            if let Some(i) = selected(h, CMB1) {
                let name = item_text(h, CMB1, i);
                c.borrow_mut().face = name;
                scripts(c, h);
                sample(h);
            }
        }
        (CMB1, CBN_EDITCHANGE) => {
            let name = text::window(item(h, CMB1));
            c.borrow_mut().face = name;
            scripts(c, h);
            sample(h);
        }
        (CMB2, CBN_SELCHANGE) => {
            if let Some(i) = selected(h, CMB2) {
                c.borrow_mut().style = (i as usize).min(3);
                sample(h);
            }
        }
        (CMB2, CBN_EDITCHANGE) => {
            let t = text::window(item(h, CMB2));
            if let Some(i) = STYLES.iter().position(|s| eq_fold(&text::lit(s.0), &t)) {
                c.borrow_mut().style = i;
                sample(h);
            }
        }
        (CMB3, CBN_SELCHANGE) => {
            if let Some(t) = selected(h, CMB3).and_then(|i| parse_size(&item_text(h, CMB3, i))) {
                c.borrow_mut().size = t;
                sample(h);
            }
        }
        (CMB3, CBN_EDITCHANGE) => {
            if let Some(t) = parse_size(&text::window(item(h, CMB3))) {
                c.borrow_mut().size = t;
                sample(h);
            }
        }
        (CMB4, CBN_SELCHANGE) => {
            if let Some(i) = selected(h, CMB4) {
                c.borrow_mut().color = send(h, CMB4, CB_GETITEMDATA, i, 0) as u32 & 0xFF_FFFF;
                sample(h);
            }
        }
        (CMB5, CBN_SELCHANGE) => {
            if let Some(i) = selected(h, CMB5) {
                c.borrow_mut().charset = send(h, CMB5, CB_GETITEMDATA, i, 0) as u8;
                sample(h);
            }
        }
        (CHX1, BN_CLICKED) => {
            c.borrow_mut().strike = send(h, CHX1, BM_GETCHECK, 0, 0) == 1;
            sample(h);
        }
        (CHX2, BN_CLICKED) => {
            c.borrow_mut().underline = send(h, CHX2, BM_GETCHECK, 0, 0) == 1;
            sample(h);
        }
        _ => {}
    }
}

fn sample(h: u64) {
    k::InvalidateRect(item(h, STC5), 0, 1);
}

fn warn(h: u64, msg: &str) {
    text::message(h, &text::lit(msg), &text::lit("Font"), MB_ICONWARNING);
}

/// The current choice as a `LOGFONT`, at `dpi`.
fn logfont(b: &Cf, dpi: i32) -> LogFontW {
    let face = b.faces.iter().find(|f| eq_fold(&f.name, &b.face));
    let (weight, italic) = (STYLES[b.style].1, STYLES[b.style].2);
    let effects = b.flags & CF_EFFECTS != 0;
    let mut lf = LogFontW {
        height: if b.size == 0 { 0 } else { fm::height_of(b.size, dpi) },
        weight,
        italic: u8::from(italic),
        underline: u8::from(effects && b.underline),
        strike_out: u8::from(effects && b.strike),
        char_set: b.charset,
        // OUT_STROKE_PRECIS, CLIP_STROKE_PRECIS, DRAFT_QUALITY (inferred).
        out_precision: 3,
        clip_precision: 2,
        quality: 1,
        pitch_and_family: face.map_or(0, |f| f.lf.pitch_and_family),
        ..LogFontW::default()
    };
    let name = face.map_or(&b.face[..], |f| &f.name[..]);
    let n = name.len().min(31);
    lf.face_name[..n].copy_from_slice(&name[..n]);
    lf
}

/// The current choice, reading the size and face as typed.
fn current(c: &St, h: u64) -> LogFontW {
    if let Some(t) = parse_size(&text::window(item(h, CMB3))) {
        c.borrow_mut().size = t;
    }
    let b = c.borrow();
    logfont(&b, b.dpi)
}

fn ok(c: &St, h: u64) {
    // The face is the current one, which the list's selection and the
    // face box's CBN_EDITCHANGE set, not the box's text at OK; none is no
    // face, and TRUE (D759, observed in run 5: text set with WM_SETTEXT
    // and nothing selected gave an empty lfFaceName; that the selection
    // and CBN_EDITCHANGE set it is inferred). The size is the size box's
    // text at OK (observed in run 5).
    let face = text::of(&c.borrow().face);
    let size = text::window(item(h, CMB3));
    let (flags, listed) = {
        let b = c.borrow();
        (b.flags, b.faces.iter().find(|f| eq_fold(&f.name, &face)).map(|f| text::of(&f.name)))
    };
    let face = match listed {
        Some(name) => name,
        None if face.is_empty() => face,
        None if flags & CF_FORCEFONTEXIST != 0 => {
            warn(h, "There is no font with that name.\nChoose a font from the list of fonts.");
            k::SetFocus(item(h, CMB1));
            return;
        }
        None => face,
    };
    let (min, max) = {
        let p = GuestPtr::<ChooseFontW>::new(c.borrow().cf);
        (field!(p, ChooseFontW.size_min).read(), field!(p, ChooseFontW.size_max).read())
    };
    let Some(t) = parse_size(&size) else {
        warn(h, "Size must be a number.");
        k::SetFocus(item(h, CMB3));
        return;
    };
    // In tenths: nSizeMin and nSizeMax are the program's, any int.
    let (min, max) = (min.saturating_mul(10), max.saturating_mul(10));
    if flags & CF_LIMITSIZE != 0 && !(min..=max).contains(&t) {
        let mut m = text::lit("Size must be between ");
        m.extend_from_slice(&size_text(min));
        m.extend_from_slice(&text::lit(" and "));
        m.extend_from_slice(&size_text(max));
        m.extend_from_slice(&text::lit(" points."));
        text::message(h, &m, &text::lit("Font"), MB_ICONWARNING);
        k::SetFocus(item(h, CMB3));
        return;
    }
    {
        let mut b = c.borrow_mut();
        b.face = face;
        b.size = t;
    }
    // Written before the dialog closes, as the hook may look (inferred).
    write_result(&c.borrow());
    k::EndDialog(h, 1);
}

/// Fill the program's `CHOOSEFONT` and `LOGFONT` with the choice.
fn write_result(b: &Cf) {
    let p = GuestPtr::<ChooseFontW>::new(b.cf);
    let lf = logfont(b, b.dpi);
    write_lf(nt_types::wide(field!(p, ChooseFontW.log_font).read()), b.ansi, &lf);
    field!(p, ChooseFontW.point_size).write(b.size);
    if b.flags & CF_EFFECTS != 0 {
        field!(p, ChooseFontW.rgb_colors).write(b.color);
    }
    let (_, weight, italic) = STYLES[b.style];
    let mut ty = SCREEN_FONTTYPE;
    if weight >= 600 {
        ty |= BOLD_FONTTYPE;
        // A face with no bold style of its own is made bold by the font
        // mapper (D756: Windows set SIMULATED_FONTTYPE for Marlett's Bold,
        // observed; that it follows from the face is inferred).
        if styles_lack_bold(&b.face) {
            ty |= SIMULATED_FONTTYPE;
        }
    }
    if italic {
        ty |= ITALIC_FONTTYPE;
    }
    if weight < 600 && !italic {
        ty |= REGULAR_FONTTYPE;
    }
    // TRUETYPE_FONTTYPE (4) for a TrueType face with a script other than
    // Symbol (D757: Windows set it for Arial in run 3 and not for Marlett,
    // a symbol face, in run 2; the rule between them is inferred).
    if let Some(f) = b.faces.iter().find(|f| eq_fold(&f.name, &b.face))
        && f.ty & TRUETYPE_FONTTYPE != 0
        && f.scripts.iter().any(|s| s.0 != SYMBOL_CHARSET)
    {
        ty |= TRUETYPE_FONTTYPE as u16;
    }
    field!(p, ChooseFontW.font_type).write(ty);
    if b.flags & CF_USESTYLE != 0 {
        let sp = field!(p, ChooseFontW.style).read();
        if sp != 0 {
            let name = text::lit(STYLES[b.style].0);
            // LF_FACESIZE units (doc).
            if b.ansi {
                text::write_a(nt_types::wide(sp), 32, &name);
            } else {
                text::write(nt_types::wide(sp), 32, &name);
            }
        }
    }
}

/// Whether face `face` is installed with no bold style (its styles
/// enumerated, none of weight 600 or more).
fn styles_lack_bold(face: &[u16]) -> bool {
    let mut lf = LogFontW { char_set: DEFAULT_CHARSET, ..LogFontW::default() };
    let n = face.len().min(31);
    lf.face_name[..n].copy_from_slice(&face[..n]);
    // (any style seen, a bold one seen)
    let seen = (Cell::new(false), Cell::new(false));
    let dc = k::GetDC(0);
    let proc_ = bold_proc as extern "system" fn(nt_types::Ptr, nt_types::Ptr, u32, nt_types::SPtr) -> i32;
    k::EnumFontFamiliesExW(dc, GuestPtr::of(&mut lf).addr(), proc_ as usize as u64, &seen as *const _ as u64, 0);
    k::ReleaseDC(0, dc);
    seen.0.get() && !seen.1.get()
}

extern "system" fn bold_proc(elf: Ptr, _ntm: Ptr, _ty: u32, lp: SPtr) -> i32 {
    let elf = nt_types::wide(elf);
    let _ntm = nt_types::wide(_ntm);
    let lp = nt_types::wide_s(lp);
    let seen = ptr::leaked::<(Cell<bool>, Cell<bool>)>(lp);
    seen.0.set(true);
    let lf = field!(GuestPtr::<EnumLogFontExW>::new(elf), EnumLogFontExW.elf_log_font).read();
    if lf.weight >= 600 {
        seen.1.set(true);
        return 0;
    }
    1
}

/// `WM_DRAWITEM` for the sample.
fn draw(c: &St, lp: u64) {
    let d = GuestPtr::<DrawItemStruct>::new(lp).read();
    if d.ctl_id as u16 != STC5 {
        return;
    }
    let dc = d.hdc;
    let mut r = d.rc_item;
    let rp = GuestPtr::of(&mut r).addr();
    k::FillRect(nt_types::wide(dc), rp, k::GetSysColorBrush(COLOR_BTNFACE));
    let (mut lf, color, known) = {
        let b = c.borrow();
        let dpi = k::GetDeviceCaps(nt_types::wide(dc), LOGPIXELSY).max(1);
        (logfont(&b, dpi), b.color, b.faces.iter().any(|f| eq_fold(&f.name, &b.face)))
    };
    let font = k::CreateFontIndirectW(GuestPtr::of(&mut lf).addr());
    let old = k::SelectObject(nt_types::wide(dc), font);
    k::SetBkMode(nt_types::wide(dc), 1);
    k::SetTextColor(nt_types::wide(dc), if known { color } else { k::GetSysColor(COLOR_GRAYTEXT) });
    let z = text::z(&text::lit("AaBbYyZz"));
    // DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX.
    k::DrawTextW(nt_types::wide(dc), text::addr(&z), -1, rp, 0x1 | 0x4 | 0x20 | 0x800);
    k::SelectObject(nt_types::wide(dc), old);
    k::DeleteObject(font);
}
