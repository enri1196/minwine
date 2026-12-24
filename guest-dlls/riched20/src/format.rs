//! EM_SETCHARFORMAT, EM_SETPARAFORMAT and their EM_GET*: a control has one
//! font and one colour, and paragraphs stand at the left.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::abi::{LogFontW, ParaFormat};

use crate::imports as im;
use crate::text::{self, W};
use crate::{Block, CharFormat, Rich, contents, edit, not_built, selection, set_color};

const WM_SETFONT: u32 = 0x30;
const WM_GETFONT: u32 = 0x31;
const LOGPIXELSY: i32 = 90;
const SYSTEM_FONT: i32 = 13;
const FW_NORMAL: i32 = 400;
const FW_BOLD: i32 = 700;
/// Twips an inch.
const TWIPS: i32 = 1440;

const SCF_SELECTION: u32 = 1;
const SCF_ALL: u32 = 4;

const CFM_BOLD: u32 = 1;
const CFM_ITALIC: u32 = 2;
const CFM_UNDERLINE: u32 = 4;
const CFM_STRIKEOUT: u32 = 8;
const CFM_CHARSET: u32 = 0x0800_0000;
const CFM_OFFSET: u32 = 0x1000_0000;
const CFM_FACE: u32 = 0x2000_0000;
const CFM_COLOR: u32 = 0x4000_0000;
const CFM_SIZE: u32 = 0x8000_0000;
const CFE_AUTOCOLOR: u32 = 0x4000_0000;
const COLOR_WINDOWTEXT: i32 = 8;

/// CHARFORMATA, CHARFORMATW, CHARFORMAT2A and CHARFORMAT2W: the size, and
/// is the face name ANSI?
fn kind(size: u32) -> Option<bool> {
    match size {
        60 | 84 => Some(true),
        92 | 116 => Some(false),
        _ => None,
    }
}

/// The control's font.
fn font(h: u64) -> LogFontW {
    let mut lf = LogFontW::default();
    let f = match edit(h, WM_GETFONT, 0, 0) {
        0 => im::GetStockObject(SYSTEM_FONT),
        f => f,
    };
    im::GetObjectW(f, size_of::<LogFontW>() as i32, ptr::addr_of(&mut lf));
    lf
}

/// Its face name.
pub(crate) fn face(h: u64) -> W {
    let mut w = text::units();
    w.extend(font(h).face_name.iter().copied().take_while(|&u| u != 0));
    w
}

fn dpi(h: u64) -> i32 {
    let hdc = im::GetDC(h);
    let dpi = im::GetDeviceCaps(hdc, LOGPIXELSY);
    im::ReleaseDC(h, hdc);
    dpi.max(1)
}

/// EM_SETCHARFORMAT: the format of all of the text, which is the only one
/// there is. A format for a part of it changes nothing.
pub(crate) fn set_char(h: u64, b: Block, scope: u32, lp: u64) -> u64 {
    let p = GuestPtr::<CharFormat>::new(lp);
    let cf = p.read();
    let Some(ansi) = kind(cf.size) else { return 0 };
    if scope & SCF_SELECTION != 0 && scope & SCF_ALL == 0 {
        let len = contents(h).len();
        if len > 0 && selection(h) != (0, len) {
            not_built(1, b"formatting a part of the text (EM_SETCHARFORMAT)");
            return 1;
        }
    }
    let (mask, on) = (cf.mask, |bit: u32| cf.effects & bit != 0);
    if mask & CFM_COLOR != 0 {
        set_color(h, b, if on(CFE_AUTOCOLOR) { im::GetSysColor(COLOR_WINDOWTEXT) } else { cf.color });
    }
    let font_bits = CFM_BOLD | CFM_ITALIC | CFM_UNDERLINE | CFM_STRIKEOUT | CFM_CHARSET | CFM_FACE | CFM_SIZE;
    if mask & font_bits == 0 {
        return 1;
    }
    let mut lf = font(h);
    if mask & CFM_BOLD != 0 {
        lf.weight = if on(CFM_BOLD) { FW_BOLD } else { FW_NORMAL };
    }
    if mask & CFM_ITALIC != 0 {
        lf.italic = u8::from(on(CFM_ITALIC));
    }
    if mask & CFM_UNDERLINE != 0 {
        lf.underline = u8::from(on(CFM_UNDERLINE));
    }
    if mask & CFM_STRIKEOUT != 0 {
        lf.strike_out = u8::from(on(CFM_STRIKEOUT));
    }
    if mask & CFM_CHARSET != 0 {
        lf.char_set = cf.char_set;
    }
    if mask & CFM_SIZE != 0 {
        lf.width = 0;
        lf.height = -(cf.height.unsigned_abs().min(1 << 20) as i32 * dpi(h) / TWIPS).max(1);
    }
    if mask & CFM_FACE != 0 {
        let at = p.add(1).addr();
        let mut name = text::units();
        if ansi {
            text::from_code_page(text::CP_ACP, &text::narrow(at), &mut name);
        } else {
            name = text::wide(at);
        }
        let n = name.len().min(lf.face_name.len() - 1);
        lf.face_name = [0; 32];
        lf.face_name[..n].copy_from_slice(&name[..n]);
        lf.pitch_and_family = cf.pitch_and_family;
    }
    let new = im::CreateFontIndirectW(ptr::addr_of(&mut lf));
    if new == 0 {
        return 0;
    }
    let own = field!(b, Rich.font);
    let old = own.read();
    own.write(new);
    edit(h, WM_SETFONT, new, 1);
    if old != 0 {
        im::DeleteObject(old);
    }
    1
}

/// EM_GETCHARFORMAT: the mask of what the structure tells.
pub(crate) fn get_char(h: u64, b: Block, lp: u64) -> u64 {
    let p = GuestPtr::<CharFormat>::new(lp);
    let size = field!(p, CharFormat.size).read();
    let Some(ansi) = kind(size) else { return 0 };
    let lf = font(h);
    let color = field!(b, Rich.text).read();
    let mask = CFM_BOLD
        | CFM_ITALIC
        | CFM_UNDERLINE
        | CFM_STRIKEOUT
        | CFM_CHARSET
        | CFM_OFFSET
        | CFM_FACE
        | CFM_COLOR
        | CFM_SIZE;
    let effects = [
        (lf.weight >= FW_BOLD, CFM_BOLD),
        (lf.italic != 0, CFM_ITALIC),
        (lf.underline != 0, CFM_UNDERLINE),
        (lf.strike_out != 0, CFM_STRIKEOUT),
        (color == im::GetSysColor(COLOR_WINDOWTEXT), CFE_AUTOCOLOR),
    ];
    ptr::fill(lp, u64::from(size), 0);
    p.write(CharFormat {
        size,
        mask,
        effects: effects.iter().filter(|e| e.0).fold(0, |v, e| v | e.1),
        height: lf.height.saturating_abs().saturating_mul(TWIPS) / dpi(h),
        offset: 0,
        color,
        char_set: lf.char_set,
        pitch_and_family: lf.pitch_and_family,
    });
    let at = p.add(1).addr();
    let name = face(h);
    if ansi {
        let mut bytes = text::to_code_page(text::CP_ACP, &name);
        bytes.truncate(31);
        ptr::write_bytes(GuestPtr::new(at), &bytes);
    } else {
        GuestSlice::<u16>::new(GuestPtr::new(at), name.len()).copy_from(&name);
    }
    u64::from(mask)
}

const PFM_ALIGNMENT: u32 = 8;
const PFA_LEFT: u16 = 1;

/// PARAFORMAT and PARAFORMAT2.
fn known(size: u32) -> bool {
    matches!(size, 156 | 188)
}

/// EM_SETPARAFORMAT: taken and not shown.
pub(crate) fn set_para(lp: u64) -> u64 {
    let p = GuestPtr::<ParaFormat>::new(lp).read();
    if !known(p.size) {
        return 0;
    }
    if p.mask != 0 && !(p.mask == PFM_ALIGNMENT && p.alignment == PFA_LEFT) {
        not_built(2, b"paragraph formats (EM_SETPARAFORMAT)");
    }
    1
}

/// EM_GETPARAFORMAT: a paragraph at the left, with nothing else.
pub(crate) fn get_para(lp: u64) -> u64 {
    let p = GuestPtr::<ParaFormat>::new(lp);
    let size = field!(p, ParaFormat.size).read();
    if !known(size) {
        return 0;
    }
    ptr::fill(lp, u64::from(size), 0);
    // PFM_STARTINDENT | PFM_RIGHTINDENT | PFM_OFFSET | PFM_ALIGNMENT |
    // PFM_TABSTOPS | PFM_NUMBERING.
    let mask = 0x3F;
    p.write(ParaFormat { size, mask, alignment: PFA_LEFT, ..ParaFormat::default() });
    u64::from(mask)
}
