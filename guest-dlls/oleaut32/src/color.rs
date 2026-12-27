//! `OLE_COLOR` and cursors for controls (D1320).

use com::hr;
use guest_common::ptr::GuestPtr;

use crate::handle::{HCursor, HIcon, HImage, HModule, HPalette};
use crate::late::{gdi32, user32};

const PALETTE_INDEX: u32 = 0x01;
const PALETTE_RGB: u32 = 0x02;
const SYSTEM: u32 = 0x80;
/// `COLOR_MENUHILIGHT`. `COLOR_MENUBAR`, the last of `GetSysColor`'s, is
/// refused (native run r2).
const LAST_SYSTEM_COLOR: u32 = 29;

/// `HRESULT OleTranslateColor(OLE_COLOR clr, HPALETTE hpal, COLORREF
/// *lpcolorref)`: by the table on its page. Whether a value is one of the
/// table's is all the caller learns when `lpcolorref` is NULL. A system
/// colour has only its index beside the high byte, as the table shows it.
pub extern "system" fn OleTranslateColor(color: u32, palette: HPalette, out: GuestPtr<u32>) -> u32 {
    let palette_colour = |rgb| if palette.is_null() { rgb } else { rgb | PALETTE_RGB << 24 };
    let low = color & 0x00FF_FFFF;
    let answer = match color >> 24 {
        0 => palette_colour(low),
        PALETTE_INDEX if low <= 0xFFFF => {
            // Four bytes: a PALETTEENTRY.
            let mut entry = 0u32;
            if !palette.is_null() && gdi32::GetPaletteEntries(palette, low, 1, GuestPtr::of(&mut entry)) != Some(1) {
                return hr::E_INVALIDARG;
            }
            color
        }
        PALETTE_RGB => color,
        SYSTEM if low <= LAST_SYSTEM_COLOR => match user32::GetSysColor(low as i32) {
            Some(rgb) => rgb,
            None => return hr::E_UNEXPECTED,
        },
        _ => return hr::E_INVALIDARG,
    };
    if !out.is_null() {
        out.write(answer);
    }
    hr::S_OK
}

/// `HCURSOR OleIconToCursor(HINSTANCE hinstExe, HICON hIcon)`: a copy, which
/// the caller destroys.
pub extern "system" fn OleIconToCursor(_instance: HModule, icon: HIcon) -> HCursor {
    const IMAGE_CURSOR: u32 = 2;
    if icon.is_null() {
        return HCursor::NULL;
    }
    let copy = user32::CopyImage(HImage::new(icon.raw()), IMAGE_CURSOR, 0, 0, 0);
    copy.map_or(HCursor::NULL, |c| HCursor::new(c.raw()))
}
