//! EM_SETCHARFORMAT, EM_SETPARAFORMAT and their EM_GET*: a control has one
//! font and one colour, and paragraphs stand at the left.

use guest_common::field;
use nt_types::abi::{CharFormat, LogFontW, ParaFormat};

use crate::control::{COLOR_WINDOWTEXT, Control, State};
use crate::handle::{HFont, WindowDc};
use crate::imports as im;
use crate::message::{LParam, LResult, WM_GETFONT, WM_SETFONT, WParam};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::text::{self, Form, W};
use crate::{Missing, not_built};

const LOGPIXELSY: i32 = 90;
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

/// CHARFORMATA, CHARFORMATW, CHARFORMAT2A and CHARFORMAT2W by their size: what
/// the face name is made of.
fn form_of(size: u32) -> Option<Form> {
    match size {
        60 | 84 => Some(Form::Ansi),
        92 | 116 => Some(Form::Wide),
        _ => None,
    }
}

/// The face name's field, which follows the structure's fixed part.
fn face_field<T>(format: GuestPtr<CharFormat>) -> GuestPtr<[T; 32]> {
    format.add(1).cast()
}

/// The face name of the program's `format`: 32 characters at most.
fn read_face(format: GuestPtr<CharFormat>, form: Form) -> W {
    match form {
        Form::Ansi => {
            let name = face_field::<u8>(format).read();
            let len = name.iter().position(|&b| b == 0).unwrap_or(name.len());
            text::from_code_page(text::CP_ACP, &name[..len])
        }
        Form::Wide => {
            let mut w = text::units();
            w.extend(face_field::<u16>(format).read().iter().copied().take_while(|&u| u != 0));
            w
        }
    }
}

/// Fill the `size` bytes at `p` with zeroes.
fn clear<T>(p: GuestPtr<T>, size: u32) {
    GuestSlice::<u8>::new(p.cast(), size as usize).fill(0);
}

const PFM_ALIGNMENT: u32 = 8;
const PFA_LEFT: u16 = 1;
/// PFM_STARTINDENT | PFM_RIGHTINDENT | PFM_OFFSET | PFM_ALIGNMENT |
/// PFM_TABSTOPS | PFM_NUMBERING.
const PFM_TOLD: u32 = 0x3F;

/// PARAFORMAT and PARAFORMAT2.
fn known(size: u32) -> bool {
    matches!(size, 156 | 188)
}

impl Control {
    /// The control's font.
    fn font(self) -> LogFontW {
        HFont::from_wide(self.ask(WM_GETFONT).wide()).logfont()
    }

    /// Its face name.
    pub(crate) fn face(self) -> W {
        let mut w = text::units();
        w.extend(self.font().face_name.iter().copied().take_while(|&u| u != 0));
        w
    }

    fn dpi(self) -> i32 {
        im::GetDeviceCaps(WindowDc::of(self.window).hdc, LOGPIXELSY).max(1)
    }

    /// EM_SETCHARFORMAT: the format of all of the text, which is the only one
    /// there is. A format for a part of it changes nothing.
    pub(crate) fn set_char_format(self, scope: u32, format: GuestPtr<CharFormat>) -> LResult {
        let cf = format.read();
        let Some(form) = form_of(cf.size) else { return LResult::ZERO };
        if scope & SCF_SELECTION != 0 && scope & SCF_ALL == 0 {
            let len = self.text().0.len();
            if len > 0 && self.selection() != (0..len) {
                not_built(Missing::PartFormat);
                return LResult::TRUE;
            }
        }
        let (mask, on) = (cf.mask, |bit: u32| cf.effects & bit != 0);
        if mask & CFM_COLOR != 0 {
            self.set_color(if on(CFE_AUTOCOLOR) { im::GetSysColor(COLOR_WINDOWTEXT) } else { cf.color });
        }
        let font_bits = CFM_BOLD | CFM_ITALIC | CFM_UNDERLINE | CFM_STRIKEOUT | CFM_CHARSET | CFM_FACE | CFM_SIZE;
        if mask & font_bits == 0 {
            return LResult::TRUE;
        }
        let mut lf = self.font();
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
            lf.height = -(cf.height.unsigned_abs().min(1 << 20) as i32 * self.dpi() / TWIPS).max(1);
        }
        if mask & CFM_FACE != 0 {
            let name = read_face(format, form);
            let n = name.len().min(lf.face_name.len() - 1);
            lf.face_name = [0; 32];
            lf.face_name[..n].copy_from_slice(&name[..n]);
            lf.pitch_and_family = cf.pitch_and_family;
        }
        let new = HFont::like(lf);
        if new.is_null() {
            return LResult::ZERO;
        }
        let own = field!(self.state, State.font);
        let old = own.read();
        own.write(new);
        self.edit(WM_SETFONT, WParam::number(new.wide()), LParam::number(1));
        old.delete();
        LResult::TRUE
    }

    /// EM_GETCHARFORMAT: the mask of what the structure tells.
    pub(crate) fn char_format(self, format: GuestPtr<CharFormat>) -> LResult {
        let size = field!(format, CharFormat.size).read();
        let Some(form) = form_of(size) else { return LResult::ZERO };
        let lf = self.font();
        let color = field!(self.state, State.text).read();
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
        clear(format, size);
        format.write(CharFormat {
            size,
            mask,
            effects: effects.iter().filter(|e| e.0).fold(0, |v, e| v | e.1),
            height: lf.height.saturating_abs().saturating_mul(TWIPS) / self.dpi(),
            offset: 0,
            color,
            char_set: lf.char_set,
            pitch_and_family: lf.pitch_and_family,
        });
        // The field is zeroed: a name shorter than it ends in a NUL.
        let mut name = self.face();
        name.truncate(31);
        match form {
            Form::Wide => GuestSlice::new(face_field::<u16>(format).cast(), name.len()).copy_from(&name),
            Form::Ansi => {
                let bytes = text::to_code_page(text::CP_ACP, &name);
                let len = bytes.len().min(31);
                GuestSlice::new(face_field::<u8>(format).cast(), len).copy_from(&bytes[..len]);
            }
        }
        LResult::from(mask)
    }
}

/// EM_SETPARAFORMAT: taken and not shown.
pub(crate) fn set_para_format(format: GuestPtr<ParaFormat>) -> LResult {
    let p = format.read();
    if !known(p.size) {
        return LResult::ZERO;
    }
    if p.mask != 0 && !(p.mask == PFM_ALIGNMENT && p.alignment == PFA_LEFT) {
        not_built(Missing::ParagraphFormat);
    }
    LResult::TRUE
}

/// EM_GETPARAFORMAT: a paragraph at the left, with nothing else.
pub(crate) fn para_format(format: GuestPtr<ParaFormat>) -> LResult {
    let size = field!(format, ParaFormat.size).read();
    if !known(size) {
        return LResult::ZERO;
    }
    clear(format, size);
    format.write(ParaFormat { size, mask: PFM_TOLD, alignment: PFA_LEFT, ..ParaFormat::default() });
    LResult::from(PFM_TOLD)
}
