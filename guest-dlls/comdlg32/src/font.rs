//! `ChooseFontA/W` (D753 §7): the classic font dialog, from user32's
//! controls in a template made here.
//!
//! The faces are those `EnumFontFamiliesExW` gives for `DEFAULT_CHARSET`,
//! filtered by the `CF_*` flags; the styles are Regular, Italic, Bold and
//! Bold Italic; the sizes are the classic TrueType list. `CF_EFFECTS`
//! adds Strikeout, Underline and the 16 colours; the sample draws the
//! current choice. `CF_ENABLEHOOK`'s hook gets each message first, and
//! `WM_CHOOSEFONT_GETLOGFONT` answers the current choice.

use core::cell::RefCell;

use commdlg::font::{self as fm, STYLES};
use commdlg::{eq_fold, err, fold};
use guest_common::field;
use guest_common::message::LParam;
use nt_types::Ptr;
use nt_types::abi::{ChooseFontW, DrawItemStruct, EnumLogFontExW, LogFontA, LogFontW};

use crate::file::{CHX1, CMB1, CMB2, IDCANCEL, IDOK, List, PSH_HELP, STC1, STC2, STC3, STC4, list};
use crate::handle::{Font, HDc, Hwnd, ScreenDc};
use crate::imports as k;
use crate::modal::{self, DlgProc, End, Message, Modal, Running, WM_COMMAND, WM_DRAWITEM};
use crate::ptr::{self, GuestPtr, GuestSlice, start_of};
use crate::text::{self, Text, W, until_nul};
use crate::tpl::{self, Tpl};
use crate::window::Strings;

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

/// The dialog's state.
struct Choice {
    /// The program's structure.
    cf: GuestPtr<ChooseFontW>,
    ansi: bool,
    hook: Option<DlgProc>,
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

type Choosing<'a> = Running<'a, Choice>;

/// `BOOL ChooseFontW(LPCHOOSEFONTW)`.
#[unsafe(no_mangle)]
pub extern "system" fn ChooseFontW(cf: GuestPtr<ChooseFontW>) -> u32 {
    run(cf, false)
}

/// `BOOL ChooseFontA(LPCHOOSEFONTA)`: the same layout, with a `LOGFONTA`
/// and an ANSI `lpszStyle`.
#[unsafe(no_mangle)]
pub extern "system" fn ChooseFontA(cf: GuestPtr<ChooseFontW>) -> u32 {
    run(cf, true)
}

fn fail(e: u32) -> u32 {
    crate::set_error(e);
    0
}

fn run(c: GuestPtr<ChooseFontW>, ansi: bool) -> u32 {
    if c.is_null() {
        return fail(err::CDERR_INITIALIZATION);
    }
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
    let lfp = LogFont::new(field!(c, ChooseFontW.log_font).read(), ansi);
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
    let dpi = dpi(ScreenDc::get().dc());
    let mut st = Choice {
        cf: c,
        ansi,
        hook: if flags & CF_ENABLEHOOK != 0 { DlgProc::given(field!(c, ChooseFontW.hook).read()) } else { None },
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
    if flags & CF_INITTOLOGFONTSTRUCT != 0 && !lfp.is_null() {
        let lf = lfp.read();
        st.face = text::of(until_nul(&lf.face_name));
        st.style = fm::style_of(lf.weight, lf.italic != 0);
        // The nearest whole point (inferred).
        let t = fm::tenths_of(lf.height, dpi);
        st.size = if t == 0 { 0 } else { (t + 5) / 10 * 10 };
        st.strike = lf.strike_out != 0;
        st.underline = lf.underline != 0;
        st.charset = lf.char_set;
    }
    if flags & CF_USESTYLE != 0 {
        let style = Text::new(field!(c, ChooseFontW.style).read(), ansi);
        if !style.is_null() {
            let name = style.read();
            if let Some(i) = STYLES.iter().position(|s| eq_fold(&text::lit(s.0), &name)) {
                st.style = i;
            }
        }
    }
    let tpl = build(flags);
    let owner = Hwnd::new(field!(c, ChooseFontW.owner).read());
    match modal::run(&tpl, owner, st) {
        (End::Failed, _) => fail(err::CDERR_DIALOGFAILURE),
        (End::Accepted, st) => {
            st.write_result();
            crate::set_error(0);
            1
        }
        (End::Cancelled, _) => fail(0),
    }
}

/// The pixels to an inch of `dc`'s height.
fn dpi(dc: HDc) -> i32 {
    k::GetDeviceCaps(dc, LOGPIXELSY).max(1)
}

/// The program's `LOGFONT`, of the A or the W function.
#[derive(Clone, Copy)]
enum LogFont {
    A(GuestPtr<LogFontA>),
    W(GuestPtr<LogFontW>),
}

impl LogFont {
    fn new(at: Ptr, ansi: bool) -> LogFont {
        LogFont::at(GuestPtr::<LogFontW>::new(nt_types::wide(at)), ansi)
    }

    fn at(p: GuestPtr<LogFontW>, ansi: bool) -> LogFont {
        if ansi { LogFont::A(p.cast()) } else { LogFont::W(p) }
    }

    fn is_null(self) -> bool {
        match self {
            LogFont::A(p) => p.is_null(),
            LogFont::W(p) => p.is_null(),
        }
    }

    fn read(self) -> LogFontW {
        let a = match self {
            LogFont::W(p) => return p.read(),
            LogFont::A(p) => p.read(),
        };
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
        let wide = text::from_a(GuestSlice::new(start_of(&a.face_name), n));
        let m = wide.len().min(31);
        w.face_name[..m].copy_from_slice(&wide[..m]);
        w
    }

    /// Write `lf`; nothing for NULL.
    fn write(self, lf: &LogFontW) {
        let p = match self {
            _ if self.is_null() => return,
            LogFont::W(p) => return p.write(*lf),
            LogFont::A(p) => p,
        };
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
        let bytes = text::to_a(until_nul(&lf.face_name));
        let n = bytes.iter().position(|&c| c == 0).unwrap_or(bytes.len()).min(31);
        a.face_name[..n].copy_from_slice(&bytes[..n]);
        p.write(a);
    }
}

// ------------------------------------------------------------ the faces

/// The code of a `FONTENUMPROCW`: the font, its metrics, its type and the
/// caller's own value. 0 ends the enumeration.
type FontProcFn = extern "system" fn(GuestPtr<EnumLogFontExW>, Ptr, u32, LParam) -> i32;

/// A `FONTENUMPROCW`'s address.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct FontProc(Ptr);

impl FontProc {
    fn ours(f: FontProcFn) -> FontProc {
        FontProc(nt_types::narrow(f as usize as u64))
    }
}

/// Run `f` on each font that `EnumFontFamiliesExW` gives for `lf`, with its
/// type, until it answers false.
fn each_font<F: FnMut(GuestPtr<EnumLogFontExW>, u32) -> bool>(mut lf: LogFontW, f: F) {
    extern "system" fn call<F: FnMut(GuestPtr<EnumLogFontExW>, u32) -> bool>(
        font: GuestPtr<EnumLogFontExW>,
        _metrics: Ptr,
        ty: u32,
        f: LParam,
    ) -> i32 {
        let mut f = ptr::leaked::<RefCell<F>>(f.ptr()).borrow_mut();
        i32::from(f(font, ty))
    }
    let f = RefCell::new(f);
    let screen = ScreenDc::get();
    let param = LParam::at(start_of(core::slice::from_ref(&f)));
    k::EnumFontFamiliesExW(screen.dc(), GuestPtr::of(&mut lf), FontProc::ours(call::<F>), param, 0);
}

fn enumerate(flags: u32) -> List<Face> {
    let mut faces: List<Face> = list();
    each_font(LogFontW { char_set: DEFAULT_CHARSET, ..LogFontW::default() }, |font, ty| {
        let x = font.read();
        let lf = x.elf_log_font;
        let name = until_nul(&lf.face_name);
        if !fm::listed(name, flags & CF_NOVERTFONTS != 0) {
            return true;
        }
        let tt = ty & TRUETYPE_FONTTYPE != 0;
        let raster = ty & RASTER_FONTTYPE != 0;
        let vector = !tt && !raster && ty & DEVICE_FONTTYPE == 0;
        if (flags & CF_TTONLY != 0 && !tt)
            || (flags & CF_SCALABLEONLY != 0 && raster)
            || (flags & CF_NOVECTORFONTS != 0 && vector)
            || (flags & CF_FIXEDPITCHONLY != 0 && lf.pitch_and_family & 3 != FIXED_PITCH)
        {
            return true;
        }
        let script = text::of(until_nul(&x.elf_script));
        if let Some(f) = faces.iter_mut().find(|f| eq_fold(&f.name, name)) {
            if !f.scripts.iter().any(|s| s.0 == lf.char_set) {
                f.scripts.push((lf.char_set, script));
            }
            return true;
        }
        let mut scripts = list();
        scripts.push((lf.char_set, script));
        faces.push(Face { name: text::of(name), lf, scripts, ty });
        true
    });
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

impl Modal for Choice {
    fn message(dialog: Choosing, m: Message) -> Ptr {
        let (hook, cf) = {
            let s = dialog.state.borrow();
            (s.hook, s.cf)
        };
        modal::hooked(dialog.window, m, hook, LParam::at(cf), || dialog.init(), || dialog.answer(m))
    }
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

impl Choosing<'_> {
    fn init(self) {
        let h = self.window;
        let (flags, faces_n, cf) = {
            let s = self.state.borrow();
            (s.flags, s.faces.len(), s.cf)
        };
        for i in 0..faces_n {
            let name = text::of(&self.state.borrow().faces[i].name);
            h.combo(CMB1).add(&name);
        }
        for s in STYLES {
            h.combo(CMB2).add(&text::lit(s.0));
        }
        let (min, max) = (field!(cf, ChooseFontW.size_min).read(), field!(cf, ChooseFontW.size_max).read());
        for sz in fm::sizes(flags & CF_LIMITSIZE != 0, min, max) {
            h.combo(CMB3).add(&size_text(i32::from(sz) * 10));
        }
        let (face, style, size, color, strike, underline) = {
            let s = self.state.borrow();
            (text::of(&s.face), s.style, s.size, s.color, s.strike, s.underline)
        };
        if flags & CF_EFFECTS != 0 {
            let colors = h.combo(CMB4);
            let mut at = None;
            for (i, (name, v)) in COLORS.iter().enumerate() {
                colors.add(&text::lit(name));
                colors.set_data(i, *v);
                if *v == color {
                    at = Some(i);
                }
            }
            if at.is_none() {
                // A colour not in the list shows as "Custom" (inferred).
                at = colors.add(&text::lit("Custom"));
                if let Some(i) = at {
                    colors.set_data(i, color);
                }
            }
            colors.select(at);
            h.item(CHX1).check(strike);
            h.item(CHX2).check(underline);
        }
        if flags & CF_NOFACESEL == 0 && !face.is_empty() {
            let faces = h.combo(CMB1);
            if let Some(i) = faces.find(&face) {
                faces.select(Some(i));
                let name = faces.get(i).unwrap_or_else(text::new);
                self.state.borrow_mut().face = name;
            } else {
                faces.control().set_text(&face);
            }
        }
        if flags & CF_NOSTYLESEL == 0 {
            h.combo(CMB2).select(Some(style));
        }
        if flags & CF_NOSIZESEL == 0 && size != 0 {
            let (sizes, shown) = (h.combo(CMB3), size_text(size));
            match sizes.find(&shown) {
                Some(i) => sizes.select(Some(i)),
                None => sizes.control().set_text(&shown),
            }
        }
        self.scripts();
    }

    /// Whether the message is one the dialog handles.
    fn answer(self, m: Message) -> bool {
        match m.id {
            WM_COMMAND => self.command(m.wp.low(), m.wp.high()),
            WM_DRAWITEM => self.draw(&m.lp.ptr::<DrawItemStruct>().read()),
            WM_CHOOSEFONT_GETLOGFONT if !m.lp.is_zero() => {
                let ansi = self.state.borrow().ansi;
                LogFont::at(m.lp.ptr(), ansi).write(&self.current());
            }
            _ => return false,
        }
        true
    }

    /// Refill the script combo for the current face, keeping the character
    /// set when the face has it.
    fn scripts(self) {
        let combo = self.window.combo(CMB5);
        if !combo.control().exists() {
            return;
        }
        combo.clear();
        let (scripts, want) = {
            let s = self.state.borrow();
            (s.listed().map_or_else(list, |f| f.scripts.clone()), s.charset)
        };
        let mut at = None;
        for (cs, name) in &scripts {
            let i = combo.add(name);
            if let Some(i) = i {
                combo.set_data(i, u32::from(*cs));
            }
            if *cs == want {
                at = i;
            }
        }
        if let Some((cs, _)) = scripts.first() {
            combo.select(Some(at.unwrap_or(0)));
            if at.is_none() {
                self.state.borrow_mut().charset = *cs;
            }
        }
    }

    /// The user changed the choice: `change` it, and show the sample again.
    fn choose(self, change: impl FnOnce(&mut Choice)) {
        change(&mut self.state.borrow_mut());
        self.window.item(STC5).redraw();
    }

    /// The face is now `name`.
    fn choose_face(self, name: W) {
        self.state.borrow_mut().face = name;
        self.scripts();
        self.window.item(STC5).redraw();
    }

    fn command(self, id: u16, code: u16) {
        let h = self.window;
        match (id, code) {
            (IDOK, BN_CLICKED) => self.ok(),
            (IDCANCEL, BN_CLICKED) => h.end(false),
            (PSH_HELP, BN_CLICKED) => {
                let cf = self.state.borrow().cf;
                h.ask_help(Hwnd::new(field!(cf, ChooseFontW.owner).read()), LParam::at(cf));
            }
            // Apply reaches the hook only (D753 §7).
            (PSH3, BN_CLICKED) => {}
            (CMB1, CBN_SELCHANGE) => {
                let faces = h.combo(CMB1);
                if let Some(i) = faces.selected() {
                    self.choose_face(faces.get(i).unwrap_or_else(text::new));
                }
            }
            (CMB1, CBN_EDITCHANGE) => self.choose_face(h.item(CMB1).text()),
            (CMB2, CBN_SELCHANGE) => {
                if let Some(i) = h.combo(CMB2).selected() {
                    self.choose(|s| s.style = i.min(3));
                }
            }
            (CMB2, CBN_EDITCHANGE) => {
                let t = h.item(CMB2).text();
                if let Some(i) = STYLES.iter().position(|s| eq_fold(&text::lit(s.0), &t)) {
                    self.choose(|s| s.style = i);
                }
            }
            (CMB3, CBN_SELCHANGE) => {
                let sizes = h.combo(CMB3);
                if let Some(t) = sizes.selected().and_then(|i| sizes.get(i)).and_then(|t| parse_size(&t)) {
                    self.choose(|s| s.size = t);
                }
            }
            (CMB3, CBN_EDITCHANGE) => {
                if let Some(t) = parse_size(&h.item(CMB3).text()) {
                    self.choose(|s| s.size = t);
                }
            }
            (CMB4, CBN_SELCHANGE) => {
                if let Some(i) = h.combo(CMB4).selected() {
                    let color = h.combo(CMB4).data(i) & 0xFF_FFFF;
                    self.choose(|s| s.color = color);
                }
            }
            (CMB5, CBN_SELCHANGE) => {
                if let Some(i) = h.combo(CMB5).selected() {
                    let charset = h.combo(CMB5).data(i) as u8;
                    self.choose(|s| s.charset = charset);
                }
            }
            (CHX1, BN_CLICKED) => {
                let on = h.item(CHX1).is_checked();
                self.choose(|s| s.strike = on);
            }
            (CHX2, BN_CLICKED) => {
                let on = h.item(CHX2).is_checked();
                self.choose(|s| s.underline = on);
            }
            _ => {}
        }
    }

    /// The current choice, reading the size as typed.
    fn current(self) -> LogFontW {
        if let Some(t) = parse_size(&self.window.item(CMB3).text()) {
            self.state.borrow_mut().size = t;
        }
        let s = self.state.borrow();
        s.logfont(s.dpi)
    }

    /// Say what is wrong with what control `id` holds, and go to it.
    fn refuse(self, what: &[u16], id: u16) {
        self.window.message(what, &text::lit("Font"), MB_ICONWARNING);
        self.window.item(id).focus();
    }

    fn ok(self) {
        // The face is the current one, which the list's selection and the
        // face box's CBN_EDITCHANGE set, not the box's text at OK; none is no
        // face, and TRUE (D759, observed in run 5: text set with WM_SETTEXT
        // and nothing selected gave an empty lfFaceName; that the selection
        // and CBN_EDITCHANGE set it is inferred). The size is the size box's
        // text at OK (observed in run 5).
        let size = self.window.item(CMB3).text();
        let (flags, cf, listed, unnamed) = {
            let s = self.state.borrow();
            (s.flags, s.cf, s.listed().map(|f| text::of(&f.name)), s.face.is_empty())
        };
        if listed.is_none() && !unnamed && flags & CF_FORCEFONTEXIST != 0 {
            let what = "There is no font with that name.\nChoose a font from the list of fonts.";
            return self.refuse(&text::lit(what), CMB1);
        }
        let (min, max) = (field!(cf, ChooseFontW.size_min).read(), field!(cf, ChooseFontW.size_max).read());
        let Some(t) = parse_size(&size) else {
            return self.refuse(&text::lit("Size must be a number."), CMB3);
        };
        // In tenths: nSizeMin and nSizeMax are the program's, any int.
        let (min, max) = (min.saturating_mul(10), max.saturating_mul(10));
        if flags & CF_LIMITSIZE != 0 && !(min..=max).contains(&t) {
            let mut m = text::cat(&text::lit("Size must be between "), "", &size_text(min));
            m = text::cat(&m, " and ", &size_text(max));
            return self.refuse(&text::cat(&m, " points.", &[]), CMB3);
        }
        {
            let mut s = self.state.borrow_mut();
            if let Some(name) = listed {
                s.face = name;
            }
            s.size = t;
        }
        // Written before the dialog closes, as the hook may look (inferred).
        self.state.borrow().write_result();
        self.window.end(true);
    }

    /// `WM_DRAWITEM` for the sample.
    fn draw(self, d: &DrawItemStruct) {
        if d.ctl_id as u16 != STC5 {
            return;
        }
        let dc = HDc::from_wide(nt_types::wide_s(d.hdc));
        let mut r = d.rc_item;
        k::FillRect(dc, GuestPtr::of(&mut r), k::GetSysColorBrush(COLOR_BTNFACE));
        let (lf, color, known) = {
            let s = self.state.borrow();
            (s.logfont(dpi(dc)), s.color, s.listed().is_some())
        };
        Font::of(lf).within(dc, || {
            k::SetBkMode(dc, 1);
            k::SetTextColor(dc, if known { color } else { k::GetSysColor(COLOR_GRAYTEXT) });
            let sample = text::z(&text::lit("AaBbYyZz"));
            // DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX.
            k::DrawTextW(dc, sample.ptr(), -1, GuestPtr::of(&mut r), 0x1 | 0x4 | 0x20 | 0x800);
        });
    }
}

impl Choice {
    /// The listed face of the current name, if there is one.
    fn listed(&self) -> Option<&Face> {
        self.faces.iter().find(|f| eq_fold(&f.name, &self.face))
    }

    /// The current choice as a `LOGFONT`, at `dpi`.
    fn logfont(&self, dpi: i32) -> LogFontW {
        let face = self.listed();
        let (_, weight, italic) = STYLES[self.style];
        let effects = self.flags & CF_EFFECTS != 0;
        let mut lf = LogFontW {
            height: if self.size == 0 { 0 } else { fm::height_of(self.size, dpi) },
            weight,
            italic: u8::from(italic),
            underline: u8::from(effects && self.underline),
            strike_out: u8::from(effects && self.strike),
            char_set: self.charset,
            // OUT_STROKE_PRECIS, CLIP_STROKE_PRECIS, DRAFT_QUALITY (inferred).
            out_precision: 3,
            clip_precision: 2,
            quality: 1,
            pitch_and_family: face.map_or(0, |f| f.lf.pitch_and_family),
            ..LogFontW::default()
        };
        name_face(&mut lf, face.map_or(&self.face, |f| &f.name));
        lf
    }

    /// Fill the program's `CHOOSEFONT` and `LOGFONT` with the choice.
    fn write_result(&self) {
        let cf = self.cf;
        let lf = self.logfont(self.dpi);
        LogFont::new(field!(cf, ChooseFontW.log_font).read(), self.ansi).write(&lf);
        field!(cf, ChooseFontW.point_size).write(self.size);
        if self.flags & CF_EFFECTS != 0 {
            field!(cf, ChooseFontW.rgb_colors).write(self.color);
        }
        let (style, weight, italic) = STYLES[self.style];
        let mut ty = SCREEN_FONTTYPE;
        if weight >= 600 {
            ty |= BOLD_FONTTYPE;
            // A face with no bold style of its own is made bold by the font
            // mapper (D756: Windows set SIMULATED_FONTTYPE for Marlett's Bold,
            // observed; that it follows from the face is inferred).
            if styles_lack_bold(&self.face) {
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
        if let Some(f) = self.listed()
            && f.ty & TRUETYPE_FONTTYPE != 0
            && f.scripts.iter().any(|s| s.0 != SYMBOL_CHARSET)
        {
            ty |= TRUETYPE_FONTTYPE as u16;
        }
        field!(cf, ChooseFontW.font_type).write(ty);
        if self.flags & CF_USESTYLE != 0 {
            // LF_FACESIZE units (doc).
            Text::new(field!(cf, ChooseFontW.style).read(), self.ansi).write(32, &text::lit(style));
        }
    }
}

/// Make `lf` name `face`, cut to what it holds.
fn name_face(lf: &mut LogFontW, face: &[u16]) {
    let n = face.len().min(31);
    lf.face_name[..n].copy_from_slice(&face[..n]);
}

/// Whether face `face` is installed with no bold style (its styles
/// enumerated, none of weight 600 or more).
fn styles_lack_bold(face: &[u16]) -> bool {
    let mut lf = LogFontW { char_set: DEFAULT_CHARSET, ..LogFontW::default() };
    name_face(&mut lf, face);
    let (mut any, mut bold) = (false, false);
    each_font(lf, |font, _| {
        any = true;
        bold = field!(font, EnumLogFontExW.elf_log_font).read().weight >= 600;
        !bold
    });
    any && !bold
}
