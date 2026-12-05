//! System metrics, the non-client frame and SystemParametersInfo's
//! metrics (D343).
//!
//! The metrics that follow the DPI are what native run r3 of
//! `m9_dpi_probe` measured with GetSystemMetricsForDpi at 20 DPIs from 72
//! to 480 ([`TABLE`]); a DPI in between takes the formula the measured
//! values fit (`MulDiv(base, dpi, 96) + add`), and the few metrics no
//! formula fits (cursor size, minimum track width, caption button width,
//! menu check size) take the nearest measured DPI's rule. Metrics that
//! describe the display are computed from the caller's view of it
//! ([`Screen`]); the rest are run r3's values at 96 dpi.

use std::mem::offset_of;

use nt_types::abi::{LogFontA, LogFontW, NonClientMetricsA, NonClientMetricsW, Plain};

use crate::Rect;
use crate::dpi::{self, BASE, mul_div};

/// The DPIs native run r3 measured (`smdpi-*` lines).
pub(crate) const DPIS: [u32; 20] =
    [72, 96, 97, 108, 115, 120, 128, 132, 144, 156, 168, 180, 192, 216, 240, 264, 288, 336, 384, 480];
/// The metrics that follow the DPI, by index.
pub(crate) const SCALED: [usize; 32] = [
    2, 3, 4, 9, 10, 11, 12, 13, 14, 15, 20, 21, 28, 29, 30, 31, 32, 33, 34, 35, 38, 39, 49, 50, 51, 52, 53, 54, 55, 71,
    72, 92,
];
/// `TABLE[k][j]`: metric `SCALED[k]` at `DPIS[j]`.
pub(crate) const TABLE: [[i32; 20]; 32] = [
    [13, 17, 17, 19, 20, 21, 23, 23, 26, 28, 30, 32, 34, 38, 43, 47, 51, 60, 68, 85], // 2
    [13, 17, 17, 19, 20, 21, 23, 23, 26, 28, 30, 32, 34, 38, 43, 47, 51, 60, 68, 85], // 3
    [18, 23, 23, 26, 27, 29, 30, 31, 34, 37, 40, 42, 45, 51, 56, 62, 67, 78, 89, 111], // 4
    [13, 17, 17, 19, 20, 21, 23, 23, 26, 28, 30, 32, 34, 38, 43, 47, 51, 60, 68, 85], // 9
    [13, 17, 17, 19, 20, 21, 23, 23, 26, 28, 30, 32, 34, 38, 43, 47, 51, 60, 68, 85], // 10
    [24, 32, 32, 36, 38, 40, 43, 44, 48, 52, 56, 60, 64, 72, 80, 88, 96, 112, 128, 160], // 11
    [24, 32, 32, 36, 38, 40, 43, 44, 48, 52, 56, 60, 64, 72, 80, 88, 96, 112, 128, 160], // 12
    [32, 32, 32, 32, 32, 32, 32, 32, 48, 48, 48, 48, 64, 64, 64, 64, 96, 96, 128, 128], // 13
    [32, 32, 32, 32, 32, 32, 32, 32, 48, 48, 48, 48, 64, 64, 64, 64, 96, 96, 128, 128], // 14
    [18, 20, 20, 22, 24, 25, 26, 27, 30, 32, 34, 37, 39, 44, 49, 53, 58, 68, 77, 96], // 15
    [13, 17, 17, 19, 20, 21, 23, 23, 26, 28, 30, 32, 34, 38, 43, 47, 51, 60, 68, 85], // 20
    [13, 17, 17, 19, 20, 21, 23, 23, 26, 28, 30, 32, 34, 38, 43, 47, 51, 60, 68, 85], // 21
    [114, 136, 136, 150, 154, 166, 166, 172, 198, 200, 232, 222, 258, 292, 324, 354, 384, 446, 510, 632], // 28
    [32, 39, 39, 44, 45, 47, 48, 51, 56, 61, 64, 68, 71, 79, 88, 96, 103, 120, 135, 167], // 29
    [28, 36, 36, 41, 43, 46, 48, 49, 54, 59, 64, 68, 72, 82, 91, 100, 109, 127, 145, 181], // 30
    [17, 22, 22, 25, 26, 28, 29, 30, 33, 36, 39, 41, 44, 50, 55, 61, 66, 77, 88, 110], // 31
    [4, 4, 4, 4, 4, 4, 4, 4, 5, 5, 5, 5, 5, 5, 6, 6, 6, 7, 7, 8],                     // 32
    [4, 4, 4, 4, 4, 4, 4, 4, 5, 5, 5, 5, 5, 5, 6, 6, 6, 7, 7, 8],                     // 33
    [114, 136, 136, 150, 154, 166, 166, 172, 198, 200, 232, 222, 258, 292, 324, 354, 384, 446, 510, 632], // 34
    [32, 39, 39, 44, 45, 47, 48, 51, 56, 61, 64, 68, 71, 79, 88, 96, 103, 120, 135, 167], // 35
    [56, 75, 76, 84, 90, 94, 100, 103, 113, 122, 131, 141, 150, 169, 188, 206, 225, 263, 300, 375], // 38
    [56, 75, 76, 84, 90, 94, 100, 103, 113, 122, 131, 141, 150, 169, 188, 206, 225, 263, 300, 375], // 39
    [12, 16, 16, 18, 19, 20, 21, 22, 24, 26, 28, 30, 32, 36, 40, 44, 48, 56, 64, 80], // 49
    [12, 16, 16, 18, 19, 20, 21, 22, 24, 26, 28, 30, 32, 36, 40, 44, 48, 56, 64, 80], // 50
    [18, 23, 23, 26, 27, 29, 30, 31, 34, 37, 40, 42, 45, 51, 56, 62, 67, 78, 89, 111], // 51
    [17, 22, 22, 25, 26, 28, 29, 30, 33, 36, 39, 41, 44, 50, 55, 61, 66, 77, 88, 110], // 52
    [17, 22, 22, 25, 26, 28, 29, 30, 33, 36, 39, 41, 44, 50, 55, 61, 66, 77, 88, 110], // 53
    [14, 19, 19, 21, 23, 24, 25, 26, 29, 31, 33, 36, 38, 43, 48, 52, 57, 67, 76, 95], // 54
    [17, 19, 19, 21, 23, 24, 25, 26, 29, 31, 33, 36, 38, 43, 48, 52, 57, 67, 76, 95], // 55
    [15, 15, 15, 15, 15, 19, 15, 15, 25, 15, 29, 15, 31, 37, 41, 15, 47, 57, 65, 81], // 71
    [15, 15, 15, 15, 15, 19, 15, 15, 25, 15, 29, 15, 31, 37, 41, 15, 47, 57, 65, 81], // 72
    [3, 4, 4, 5, 5, 5, 5, 6, 6, 7, 7, 8, 8, 9, 10, 11, 12, 14, 16, 20],               // 92
];
/// Every metric at 96 dpi on run r3's 1024x768 display (`sm-*`).
pub(crate) const BASE96: [i32; 100] = [
    1024, 768, 17, 17, 23, 1, 1, 3, 3, 17, 17, 32, 32, 32, 32, 20, 1024, 697, 0, 1, 17, 17, 0, 0, 0, 0, 0, 0, 136, 39,
    36, 22, 4, 4, 136, 39, 4, 4, 75, 75, 0, 0, 0, 5, 0, 2, 2, 160, 28, 16, 16, 23, 22, 22, 19, 19, 8, 160, 28, 1044,
    788, 1040, 736, 3, 0, 0, 0, 0, 4, 4, 0, 15, 15, 0, 0, 1, 0, 0, 1024, 768, 1, 1, 1, 1, 1, 4, 0, 0, 0, 0, 0, 0, 4,
    7324, 0, 0, 0, 0, 0, 0,
];

/// The caller's view of the display, for the metrics that describe it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    /// The primary monitor and its work area.
    pub primary: Rect,
    pub work: Rect,
    /// The virtual screen.
    pub virt: Rect,
    pub monitors: u32,
    /// The system DPI (for the metrics Windows computes at it).
    pub system_dpi: u32,
}

/// `ERROR_INVALID_PARAMETER`.
const INVALID: u32 = 87;

/// The DPI-scaled metric `index` at `dpi`, `None` if it does not scale.
pub fn scaled(index: usize, dpi: u32) -> Option<i32> {
    let k = SCALED.iter().position(|&i| i == index)?;
    if let Some(j) = DPIS.iter().position(|&d| d == dpi) {
        return Some(TABLE[k][j]);
    }
    let base = TABLE[k][1];
    Some(match index {
        // Cursors come in steps (32, 48, 64, 96, 128).
        13 | 14 => {
            let steps = [(384, 128), (288, 96), (192, 64), (144, 48)];
            steps.iter().find(|(d, _)| dpi >= *d).map_or(32, |s| s.1)
        }
        // The menu check mark is scaled only at the usual scale factors.
        71 | 72 => base,
        // Measured, not formula: the nearest measured DPIs, linearly.
        28 | 30 | 34 => interpolate(k, dpi),
        // The minimum track height: caption plus both frames.
        29 | 35 => scaled(4, dpi)? + 2 * (scaled(32, dpi)? + scaled(92, dpi)?),
        // The frame: one border pixel at the DPI plus 3.
        32 | 33 => mul_div(1, dpi as i32, BASE as i32) + 3,
        // Caption and menu heights: their font-derived height plus a border.
        4 | 51 => mul_div(22, dpi as i32, BASE as i32) + 1,
        15 => mul_div(19, dpi as i32, BASE as i32) + 1,
        _ => mul_div(base, dpi as i32, BASE as i32),
    })
}

fn interpolate(k: usize, dpi: u32) -> i32 {
    let j = DPIS.iter().position(|&d| d > dpi).unwrap_or(DPIS.len() - 1).max(1);
    let (d0, d1) = (DPIS[j - 1] as i64, DPIS[j] as i64);
    let (v0, v1) = (TABLE[k][j - 1] as i64, TABLE[k][j] as i64);
    (v0 + (v1 - v0) * (dpi as i64 - d0) / (d1 - d0).max(1)) as i32
}

/// The metrics that describe the display, in the caller's view.
fn display_metric(index: i32, s: &Screen) -> Option<i32> {
    let sys = s.system_dpi.max(1);
    let frame = |d: u32| scaled(32, d).unwrap_or(4) + scaled(92, d).unwrap_or(4);
    Some(match index {
        0 => s.primary.width(),
        1 => s.primary.height(),
        16 => s.work.width(),
        17 => s.work.height() - scaled(4, sys).unwrap_or(23),
        // The maximum track size: the virtual screen and both frames and edges.
        59 => s.virt.width() + 2 * (frame(sys) + 2),
        60 => s.virt.height() + 2 * (frame(sys) + 2),
        // A maximized window: the work area and both frames.
        61 => s.work.width() + 2 * frame(sys),
        62 => s.work.height() + 2 * frame(sys),
        76 => s.virt.left,
        77 => s.virt.top,
        78 => s.virt.width(),
        79 => s.virt.height(),
        80 => s.monitors as i32,
        _ => return None,
    })
}

/// `GetSystemMetricsForDpi(index, dpi)` (`dpi` 0 is ERROR_INVALID_PARAMETER,
/// run r1) and, with the caller's DPI, `GetSystemMetrics`: the value and
/// the error Windows sets (0 for none).
pub fn metric(index: i32, dpi: u32, s: &Screen) -> (i32, u32) {
    if dpi == 0 {
        return (0, INVALID);
    }
    if let Some(v) = display_metric(index, s) {
        return (v, 0);
    }
    match index {
        // SM_MEDIACENTER: 0 with ERROR_FILE_NOT_FOUND (run r1).
        87 => (0, 2),
        // Not documented; Windows' value varies between runs (r2, r3).
        93 => (0, 0),
        0..=96 => {
            let i = index as usize;
            (scaled(i, dpi).unwrap_or(BASE96[i]), 0)
        }
        // SM_REMOTESESSION, SM_SHUTTINGDOWN, SM_REMOTECONTROL,
        // SM_CARETBLINKINGENABLED (1), SM_CONVERTIBLESLATEMODE, SM_SYSTEMDOCKED.
        0x1000 | 0x2000 | 0x2001 | 0x2003 | 0x2004 => (0, 0),
        0x2002 => (1, 0),
        _ => (0, INVALID),
    }
}

// WS_* and WS_EX_* bits the frame depends on.
pub const WS_BORDER: u32 = 0x0080_0000;
pub const WS_DLGFRAME: u32 = 0x0040_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_EX_DLGMODALFRAME: u32 = 0x1;
pub const WS_EX_TOOLWINDOW: u32 = 0x80;
pub const WS_EX_WINDOWEDGE: u32 = 0x100;
pub const WS_EX_CLIENTEDGE: u32 = 0x200;
pub const WS_EX_STATICEDGE: u32 = 0x2_0000;

/// The non-client frame's thickness on each side: left, top, right,
/// bottom (D341, every `adjust-*` line of run r3). A caption or a sizing
/// border makes the frame `SM_CXSIZEFRAME + SM_CXPADDEDBORDER`, one less
/// without WS_BORDER or with WS_EX_STATICEDGE; otherwise WS_DLGFRAME or WS_EX_DLGMODALFRAME make it
/// 3 and WS_BORDER 1; the caption adds its height on top (the small
/// caption's for tool windows), a menu `SM_CYMENU`, WS_EX_CLIENTEDGE 2 on
/// every side and WS_EX_STATICEDGE 1 where no other frame is.
pub fn frame(style: u32, ex: u32, menu: bool, dpi: u32) -> [i32; 4] {
    let dpi = if dpi == 0 { BASE } else { dpi };
    let caption = style & WS_CAPTION == WS_CAPTION;
    // WS_EX_STATICEDGE counts without WS_EX_DLGMODALFRAME only (run r3:
    // ex-all against badstyle).
    let stat = ex & (WS_EX_STATICEDGE | WS_EX_DLGMODALFRAME) == WS_EX_STATICEDGE;
    let mut f = if caption || style & WS_THICKFRAME != 0 {
        // WS_EX_STATICEDGE takes the border's pixel (run r3, ex-all).
        let border = style & WS_BORDER != 0 && !stat;
        scaled(32, dpi).unwrap_or(4) + scaled(92, dpi).unwrap_or(4) - i32::from(!border)
    } else if style & WS_DLGFRAME != 0 || ex & WS_EX_DLGMODALFRAME != 0 {
        3
    } else if style & WS_BORDER != 0 {
        1
    } else {
        0
    };
    if ex & WS_EX_CLIENTEDGE != 0 {
        f += 2;
    }
    if stat && !(caption || style & WS_THICKFRAME != 0) {
        f += 1;
    }
    let mut top = f;
    if caption {
        top += scaled(if ex & WS_EX_TOOLWINDOW != 0 { 51 } else { 4 }, dpi).unwrap_or(23);
    }
    if menu {
        top += scaled(15, dpi).unwrap_or(20);
    }
    [f, top, f, f]
}

/// `AdjustWindowRectExForDpi`: `r` grown by the frame (`dpi` 0 is
/// ERROR_INVALID_PARAMETER with `r` untouched, run r3; callers check it).
pub fn adjust(r: Rect, style: u32, menu: bool, ex: u32, dpi: u32) -> Rect {
    let f = frame(style, ex, menu, dpi);
    Rect::new(r.left - f[0], r.top - f[1], r.right + f[2], r.bottom + f[3])
}

/// A LOGFONTW of the system font: height, the rest as Windows fills it
/// (weight 400, charset 1, quality 5, "Segoe UI").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Font {
    pub height: i32,
}

impl Font {
    pub const FACE: &'static str = "Segoe UI";

    /// The LOGFONTW.
    pub fn log_font_w(&self) -> LogFontW {
        let mut lf = LogFontW {
            height: self.height,
            weight: 400,
            char_set: 1, // DEFAULT_CHARSET
            quality: 5,  // CLEARTYPE_QUALITY
            ..LogFontW::default()
        };
        for (d, u) in lf.face_name.iter_mut().zip(Self::FACE.encode_utf16()) {
            *d = u;
        }
        lf
    }

    /// The LOGFONTA: the same fields, the face as bytes.
    pub fn log_font_a(&self) -> LogFontA {
        let w = self.log_font_w();
        let mut face_name = [0u8; 32];
        face_name[..Self::FACE.len()].copy_from_slice(Self::FACE.as_bytes());
        LogFontA {
            height: w.height,
            width: w.width,
            escapement: w.escapement,
            orientation: w.orientation,
            weight: w.weight,
            italic: w.italic,
            underline: w.underline,
            strike_out: w.strike_out,
            char_set: w.char_set,
            out_precision: w.out_precision,
            clip_precision: w.clip_precision,
            quality: w.quality,
            pitch_and_family: w.pitch_and_family,
            face_name,
        }
    }

    /// LOGFONTW's 92 bytes.
    pub fn logfont_w(&self) -> [u8; 92] {
        let mut b = [0u8; 92];
        self.log_font_w().write_to(&mut b);
        b
    }

    /// LOGFONTA's 60 bytes.
    pub fn logfont_a(&self) -> [u8; 60] {
        let mut b = [0u8; 60];
        self.log_font_a().write_to(&mut b);
        b
    }
}

/// NONCLIENTMETRICSW's values at a DPI (run r3's `ncm-dpi-*` lines). At a
/// usual DPI (a multiple of 24 from 96 on) everything scales; at any other
/// only the border, the caption button width and the fonts other than the
/// caption's do, the rest keeping their 96-dpi values (run r3: 72, 97,
/// 108, 115, 128, 132, 156 and 180).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NonClient {
    pub border: i32,
    pub scroll: (i32, i32),
    pub caption: (i32, i32),
    pub small_caption: (i32, i32),
    pub menu: (i32, i32),
    pub padded: i32,
    pub caption_font: Font,
    pub font: Font,
}

pub fn nonclient(dpi: u32) -> NonClient {
    let dpi = if dpi == 0 { BASE } else { dpi };
    let at = if usual(dpi) { dpi } else { BASE };
    let s = |v: i32| mul_div(v, at as i32, BASE as i32);
    let font = Font { height: -mul_div(12, dpi as i32, BASE as i32) };
    NonClient {
        border: mul_div(1, dpi as i32, BASE as i32),
        scroll: (s(17), s(17)),
        caption: (scaled(30, dpi).unwrap_or(36), s(22)),
        small_caption: (s(22), s(22)),
        menu: (s(19), s(19)),
        padded: s(4),
        caption_font: Font { height: -s(12) },
        font,
    }
}

impl NonClient {
    /// NONCLIENTMETRICSW: 504 bytes, or 500 without iPaddedBorderWidth.
    pub fn bytes_w(&self, cb: u32) -> Vec<u8> {
        let m = NonClientMetricsW {
            cb_size: cb,
            border_width: self.border,
            scroll_width: self.scroll.0,
            scroll_height: self.scroll.1,
            caption_width: self.caption.0,
            caption_height: self.caption.1,
            caption_font: self.caption_font.log_font_w(),
            sm_caption_width: self.small_caption.0,
            sm_caption_height: self.small_caption.1,
            sm_caption_font: self.font.log_font_w(),
            menu_width: self.menu.0,
            menu_height: self.menu.1,
            menu_font: self.font.log_font_w(),
            status_font: self.font.log_font_w(),
            message_font: self.font.log_font_w(),
            padded_border_width: self.padded,
        };
        let mut b = vec![0u8; NonClientMetricsW::SIZE];
        m.write_to(&mut b);
        b.truncate(if cb >= 504 { 504 } else { offset_of!(NonClientMetricsW, padded_border_width) });
        b
    }

    /// NONCLIENTMETRICSA: 344 bytes, or 340 without iPaddedBorderWidth.
    pub fn bytes_a(&self, cb: u32) -> Vec<u8> {
        let m = NonClientMetricsA {
            cb_size: cb,
            border_width: self.border,
            scroll_width: self.scroll.0,
            scroll_height: self.scroll.1,
            caption_width: self.caption.0,
            caption_height: self.caption.1,
            caption_font: self.caption_font.log_font_a(),
            sm_caption_width: self.small_caption.0,
            sm_caption_height: self.small_caption.1,
            sm_caption_font: self.font.log_font_a(),
            menu_width: self.menu.0,
            menu_height: self.menu.1,
            menu_font: self.font.log_font_a(),
            status_font: self.font.log_font_a(),
            message_font: self.font.log_font_a(),
            padded_border_width: self.padded,
        };
        let mut b = vec![0u8; NonClientMetricsA::SIZE];
        m.write_to(&mut b);
        b.truncate(if cb >= 344 { 344 } else { offset_of!(NonClientMetricsA, padded_border_width) });
        b
    }
}

/// A usual DPI: a multiple of 24 from 96 on (the scale factors Windows
/// offers in steps of 25%).
pub fn usual(dpi: u32) -> bool {
    dpi >= BASE && dpi.is_multiple_of(24)
}

/// The icon title font at a DPI (`SPI_GETICONTITLELOGFONT`).
pub fn icon_title_font(dpi: u32) -> Font {
    let dpi = if dpi == 0 { BASE } else { dpi };
    Font { height: -mul_div(12, dpi as i32, BASE as i32) }
}

/// ICONMETRICSW's spacing at a DPI: scaled at multiples of 24 from 96 on,
/// 75 otherwise (run r3, iconmetrics-dpi-*).
pub fn icon_spacing(dpi: u32) -> i32 {
    if usual(dpi) { mul_div(75, dpi as i32, BASE as i32) } else { 75 }
}

/// The default size of a CW_USEDEFAULT window (D341): three quarters of
/// the work area, at a cascade position (run r2, cs-*-default-*).
pub fn default_size(work: &Rect) -> (i32, i32) {
    (dpi::scale(work.width(), 4, 3), dpi::scale(work.height(), 4, 3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_reproduce_every_measured_dpi() {
        for (k, &i) in SCALED.iter().enumerate() {
            if matches!(i, 13 | 14 | 28 | 30 | 34 | 71 | 72) {
                continue;
            }
            for (j, &d) in DPIS.iter().enumerate().filter(|(_, d)| **d >= BASE) {
                // The formula path, skipping the table.
                let base = TABLE[k][1];
                let f = match i {
                    29 | 35 => scaled(4, d).unwrap() + 2 * (scaled(32, d).unwrap() + scaled(92, d).unwrap()),
                    32 | 33 => mul_div(1, d as i32, 96) + 3,
                    4 | 51 => mul_div(22, d as i32, 96) + 1,
                    15 => mul_div(19, d as i32, 96) + 1,
                    _ => mul_div(base, d as i32, 96),
                };
                assert_eq!(f, TABLE[k][j], "metric {i} at {d}");
            }
        }
    }

    #[test]
    fn display_metrics_of_run_r2() {
        let s = Screen {
            primary: Rect::new(0, 0, 1024, 768),
            work: Rect::new(0, 0, 1024, 720),
            virt: Rect::new(0, 0, 1024, 768),
            monitors: 1,
            system_dpi: 96,
        };
        for (i, v) in
            [(0, 1024), (1, 768), (16, 1024), (17, 697), (59, 1044), (60, 788), (61, 1040), (62, 736), (78, 1024)]
        {
            assert_eq!(metric(i, 96, &s), (v, 0), "{i}");
            assert_eq!(metric(i, 144, &s), (v, 0), "{i} at 144");
        }
        assert_eq!(metric(97, 96, &s), (0, 87));
        assert_eq!(metric(5, 0, &s), (0, 87));
        assert_eq!(metric(0x2002, 96, &s), (1, 0));
        assert_eq!(metric(87, 96, &s), (0, 2));
    }

    #[test]
    fn frames_of_run_r2() {
        let r = Rect::new(0, 0, 100, 100);
        assert_eq!(adjust(r, 0x00CF_0000, false, 0, 96), Rect::new(-8, -31, 108, 108));
        assert_eq!(adjust(r, 0x00CF_0000, true, 0, 96), Rect::new(-8, -51, 108, 108));
        assert_eq!(adjust(r, 0x00CF_0000, false, 0, 144), Rect::new(-11, -45, 111, 111));
        assert_eq!(adjust(r, 0x00CF_0000, false, 0, 72), Rect::new(-7, -25, 107, 107));
        assert_eq!(adjust(r, WS_POPUP | WS_THICKFRAME, false, 0, 96), Rect::new(-7, -7, 107, 107));
        assert_eq!(adjust(r, WS_POPUP, true, 0, 96), Rect::new(0, -20, 100, 100));
        assert_eq!(adjust(r, 0x00CF_0000, false, WS_EX_CLIENTEDGE, 96), Rect::new(-10, -33, 110, 110));
        assert_eq!(nonclient(144).bytes_w(504).len(), 504);
        assert_eq!(nonclient(144).bytes_a(344).len(), 344);
    }

    /// NONCLIENTMETRICSW/A, LOGFONTW/A and RECT at `winuser.h`'s and
    /// `wingdi.h`'s literal offsets, with and without iPaddedBorderWidth:
    /// SPI_GETNONCLIENTMETRICS answers these bytes and no case checks them
    /// (D688 rule 13).
    #[test]
    fn nonclient_metrics_keep_their_sdk_bytes() {
        let n = nonclient(144);
        let rd = |b: &[u8], at: usize| i32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        // LOGFONTW: height 0, weight 16, charset 23, quality 26, face 28.
        let lf = n.font.logfont_w();
        assert_eq!((rd(&lf, 0), rd(&lf, 4), rd(&lf, 16), lf[20], lf[23], lf[26]), (-18, 0, 400, 0, 1, 5));
        assert_eq!(&lf[28..32], &[b'S', 0, b'e', 0]);
        assert_eq!(&lf[44..48], &[0, 0, 0, 0], "the face's NUL at 44");
        // LOGFONTA: the same 28 bytes, the face as bytes.
        let la = n.font.logfont_a();
        assert_eq!(&la[..28], &lf[..28]);
        assert_eq!(&la[28..37], b"Segoe UI\0");
        let w = n.bytes_w(504);
        assert_eq!(w.len(), 504);
        assert_eq!(rd(&w, 0), 504);
        assert_eq!([rd(&w, 4), rd(&w, 8), rd(&w, 12), rd(&w, 16), rd(&w, 20)], [2, 26, 26, 54, 33]);
        assert_eq!(&w[24..116], &n.caption_font.logfont_w());
        assert_eq!([rd(&w, 116), rd(&w, 120)], [33, 33]);
        for at in [124, 316, 408] {
            assert_eq!(&w[at..at + 92], &lf, "a font at {at}");
        }
        assert_eq!([rd(&w, 216), rd(&w, 220)], [29, 29]);
        assert_eq!(&w[224..316], &lf);
        assert_eq!(rd(&w, 500), 6, "iPaddedBorderWidth");
        let w500 = n.bytes_w(500);
        assert_eq!((w500.len(), rd(&w500, 0)), (500, 500));
        assert_eq!(&w500[4..], &w[4..500]);
        let a = n.bytes_a(344);
        assert_eq!(a.len(), 344);
        assert_eq!(rd(&a, 0), 344);
        assert_eq!([rd(&a, 4), rd(&a, 8), rd(&a, 12), rd(&a, 16), rd(&a, 20)], [2, 26, 26, 54, 33]);
        assert_eq!(&a[24..84], &n.caption_font.logfont_a());
        assert_eq!([rd(&a, 84), rd(&a, 88)], [33, 33]);
        for at in [92, 160, 220, 280] {
            assert_eq!(&a[at..at + 60], &la, "a font at {at}");
        }
        assert_eq!([rd(&a, 152), rd(&a, 156)], [29, 29]);
        assert_eq!(rd(&a, 340), 6);
        let a340 = n.bytes_a(340);
        assert_eq!((a340.len(), rd(&a340, 0)), (340, 340));
        assert_eq!(&a340[4..], &a[4..340]);
        // RECT: left, top, right, bottom.
        let r = Rect::new(-1, 2, 300, -4);
        assert_eq!(r.to_bytes(), [0xFF, 0xFF, 0xFF, 0xFF, 2, 0, 0, 0, 0x2C, 1, 0, 0, 0xFC, 0xFF, 0xFF, 0xFF]);
        assert_eq!(Rect::from_bytes(&r.to_bytes()), r);
    }
}
