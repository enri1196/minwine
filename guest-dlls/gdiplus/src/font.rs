//! Font families, collections and fonts (D744, D1623). The host's font engine
//! knows the families; a font draws with a LOGFONTW, as GDI's do, so its em is
//! whole pixels (D744).

use core::mem::size_of;

use guest_common::field;
use nt_types::abi::{LogFontA, LogFontW, TextMetricW};
use nt_types::window::GpFamily;

use crate::handle::HDc;
use crate::imports::{self as im, HeapBlock};
use crate::objects::{Collection, Family, Font, Unit};
use crate::ptr::{self, GuestPtr, start_of_mut};
use crate::status::Status;
use crate::{BITMAP_DPI, Gp, Graphics, bridge, getters, need_start};

/// `FontStyle` (Learn).
const BOLD: u32 = 1;
const ITALIC: u32 = 2;
const UNDERLINE: u32 = 4;
const STRIKEOUT: u32 = 8;

/// The families that stand for a kind (Learn, `FontFamily::GenericSansSerif`
/// and its siblings).
const SANS_SERIF: &str = "Microsoft Sans Serif";
const SERIF: &str = "Times New Roman";
const MONOSPACE: &str = "Courier New";

/// The family of a name in ASCII.
fn known(name: &str) -> Result<GpFamily, Status> {
    let mut units = [0u16; 32];
    for (to, b) in units.iter_mut().zip(name.bytes()) {
        *to = b.into();
    }
    bridge::family(start_of_mut(&mut units), name.len())?.ok_or(Status::FontFamilyNotFound)
}

/// A new family object of `family` at `out`.
fn give(family: GpFamily, out: GuestPtr<Gp<Family>>) -> Result<(), Status> {
    if out.is_null() {
        return Err(Status::InvalidParameter);
    }
    need_start()?;
    out.write(Gp::create(Family { family, kept: 0 })?);
    Ok(())
}

/// Upper and lower case of ASCII are the same.
fn same_name(a: &[u16; 32], b: &[u16; 32]) -> bool {
    let fold = |u: u16| u8::try_from(u).map_or(u, |b| b.to_ascii_lowercase().into());
    a.iter().zip(b).all(|(&a, &b)| fold(a) == fold(b))
}

/// Without `collection` an installed family (Learn, `FontFamily`).
#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateFontFamilyFromName(
    name: GuestPtr<u16>,
    collection: Gp<Collection>,
    family: GuestPtr<Gp<Family>>,
) -> Status {
    Status::of(|| {
        if name.is_null() || family.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        let text = ptr::wide_str(name);
        if text.len() > 31 {
            return Err(Status::FontFamilyNotFound);
        }
        if collection.is_null() {
            return give(bridge::family(name, text.len())?.ok_or(Status::FontFamilyNotFound)?, family);
        }
        let mut want = [0u16; 32];
        for (to, u) in want.iter_mut().zip(text.iter()) {
            *to = u;
        }
        for kept in collection.families()? {
            let there = kept.get()?.read().family;
            if same_name(&there.name, &want) {
                return give(there, family);
            }
        }
        Err(Status::FontFamilyNotFound)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCloneFontFamily(family: Gp<Family>, copy: GuestPtr<Gp<Family>>) -> Status {
    Status::of(|| give(family.get()?.read().family, copy))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteFontFamily(family: Gp<Family>) -> Status {
    Status::of(|| {
        if family.get()?.read().kept == 0 {
            family.destroy();
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetGenericFontFamilySansSerif(family: GuestPtr<Gp<Family>>) -> Status {
    Status::of(|| give(known(SANS_SERIF)?, family))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetGenericFontFamilySerif(family: GuestPtr<Gp<Family>>) -> Status {
    Status::of(|| give(known(SERIF)?, family))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetGenericFontFamilyMonospace(family: GuestPtr<Gp<Family>>) -> Status {
    Status::of(|| give(known(MONOSPACE)?, family))
}

/// The name, whatever `language`: a font's other names are not known.
#[unsafe(no_mangle)]
pub extern "system" fn GdipGetFamilyName(family: Gp<Family>, name: GuestPtr<[u16; 32]>, _language: u32) -> Status {
    Status::of(|| {
        let family = family.get()?.read().family;
        if name.is_null() {
            return Err(Status::InvalidParameter);
        }
        name.write(family.name);
        Ok(())
    })
}

/// The functions that give one of a family's metrics, in font units. Each is
/// that of the regular face, whatever the style.
macro_rules! metrics {
    ($($name:ident = $field:ident;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "system" fn $name(family: Gp<Family>, _style: u32, out: GuestPtr<u16>) -> Status {
            Status::of(|| {
                let family = family.get()?.read().family;
                if out.is_null() {
                    return Err(Status::InvalidParameter);
                }
                out.write(family.$field as u16);
                Ok(())
            })
        }
    )*};
}

metrics! {
    GdipGetEmHeight = em;
    GdipGetCellAscent = ascent;
    GdipGetCellDescent = descent;
    GdipGetLineSpacing = spacing;
}

/// Every family is there in every style: a face that is missing is made from
/// another, as GDI's are.
#[unsafe(no_mangle)]
pub extern "system" fn GdipIsStyleAvailable(family: Gp<Family>, _style: u32, available: GuestPtr<i32>) -> Status {
    Status::of(|| {
        family.get()?;
        if available.is_null() {
            return Err(Status::InvalidParameter);
        }
        available.write(1);
        Ok(())
    })
}

// ------------------------------------------------------------ private collections

impl Gp<Collection> {
    fn families(self) -> Result<impl Iterator<Item = Gp<Family>>, Status> {
        let Collection { families, count } = self.get()?.read();
        Ok((0..count as usize).map(move |i| families.add(i).read()))
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipNewPrivateFontCollection(collection: GuestPtr<Gp<Collection>>) -> Status {
    Status::of(|| {
        if collection.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        collection.write(Gp::create(Collection { families: GuestPtr::null(), count: 0 })?);
        Ok(())
    })
}

/// The collection and its families go away, and `collection` is NULL. The
/// fonts stay with the process for the fonts that were made from them.
#[unsafe(no_mangle)]
pub extern "system" fn GdipDeletePrivateFontCollection(collection: GuestPtr<Gp<Collection>>) -> Status {
    Status::of(|| {
        if collection.is_null() {
            return Err(Status::InvalidParameter);
        }
        let object = collection.read();
        for family in object.families()? {
            if family.get().is_ok() {
                family.destroy();
            }
        }
        drop(HeapBlock::from_ptr(object.get()?.read().families));
        object.destroy();
        collection.write(Gp::from_block(GuestPtr::null()));
        Ok(())
    })
}

/// The most families of one font file.
const MOST: u32 = 64;

impl Gp<Collection> {
    /// Add the families of a font file.
    fn add_file(self, file: GuestPtr<u8>, len: u64) -> Result<(), Status> {
        let at = self.get()?;
        let names = HeapBlock::new(64 * u64::from(MOST)).ok_or(Status::OutOfMemory)?;
        let new = bridge::add_font(file, len, names.ptr(), MOST)?.min(MOST);
        if new == 0 {
            // What is no font (inferred: Learn has FileNotFound for a file).
            return Err(Status::InvalidParameter);
        }
        let Collection { families, mut count } = at.read();
        let size = (u64::from(count) + u64::from(new)) * size_of::<Gp<Family>>() as u64;
        let list = HeapBlock::new(size).ok_or(Status::OutOfMemory)?.into_ptr::<Gp<Family>>();
        for i in 0..count as usize {
            list.add(i).write(families.add(i).read());
        }
        for i in 0..new as usize {
            let name = names.ptr::<[u16; 32]>().add(i).read();
            let there = (0..count as usize).any(|k| {
                let old = list.add(k).read();
                old.get().is_ok_and(|f| same_name(&f.read().family.name, &name))
            });
            let mut units = name;
            let len = units.iter().position(|&u| u == 0).unwrap_or(32);
            let family = bridge::family(start_of_mut(&mut units), len);
            if let (false, Ok(Some(family))) = (there, family)
                && let Ok(object) = Gp::create(Family { family, kept: 1 })
            {
                list.add(count as usize).write(object);
                count += 1;
            }
        }
        at.write(Collection { families: list, count });
        drop(HeapBlock::from_ptr(families));
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipPrivateAddMemoryFont(collection: Gp<Collection>, font: GuestPtr<u8>, length: i32) -> Status {
    Status::of(|| {
        collection.get()?;
        if font.is_null() || length <= 0 {
            return Err(Status::InvalidParameter);
        }
        collection.add_file(font, length as u64)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipPrivateAddFontFile(collection: Gp<Collection>, name: GuestPtr<u16>) -> Status {
    Status::of(|| {
        collection.get()?;
        if name.is_null() {
            return Err(Status::InvalidParameter);
        }
        let (file, len) = crate::image::whole_file(name)?;
        collection.add_file(file.ptr(), len)
    })
}

getters! {
    GdipGetFontCollectionFamilyCount(Collection) -> i32 = |c| c.count as i32;
}

/// At most `sought` families, which the collection keeps.
#[unsafe(no_mangle)]
pub extern "system" fn GdipGetFontCollectionFamilyList(
    collection: Gp<Collection>,
    sought: i32,
    families: GuestPtr<Gp<Family>>,
    found: GuestPtr<i32>,
) -> Status {
    Status::of(|| {
        let all = collection.families()?;
        if sought < 0 || families.is_null() || found.is_null() {
            return Err(Status::InvalidParameter);
        }
        let mut n = 0;
        for family in all.take(sought as usize) {
            families.add(n).write(family);
            n += 1;
        }
        found.write(n as i32);
        Ok(())
    })
}

// ------------------------------------------------------------ fonts

/// `v`, which is not negative, rounded.
fn round(v: f32) -> i32 {
    (v + 0.5) as i32
}

impl Font {
    /// The em in device pixels at `dpi`; of a World font in world units.
    pub(crate) fn em(&self, dpi: f32) -> f32 {
        self.size * self.unit.pixels(dpi).unwrap_or(1.0)
    }

    /// The LOGFONTW that draws it on a graphics of `dpi`.
    pub(crate) fn drawn(&self, dpi: f32) -> LogFontW {
        match self.unit {
            Unit::WORLD => self.logfont,
            _ => LogFontW { height: -round(self.em(dpi)).max(1), ..self.logfont },
        }
    }

    /// The space between two lines, of an em of `em`.
    fn height(&self, em: f32) -> f32 {
        em * self.family.spacing as f32 / self.family.em.max(1) as f32
    }

    /// The font of a LOGFONTW, whose size is in world units (Learn:
    /// `Font::Font(HDC, const LOGFONTW*)`; the unit is inferred). A face that is
    /// not there is GDI's to replace; its family is the generic sans serif one
    /// (inferred).
    fn of_logfont(logfont: LogFontW) -> Result<Font, Status> {
        let mut face = logfont.face_name;
        // A face for vertical text is its family's after an `@`.
        let skip = usize::from(face[0] == u16::from(b'@'));
        let len = face.iter().position(|&u| u == 0).unwrap_or(32) - skip;
        let family = match bridge::family(start_of_mut(&mut face).add(skip), len)? {
            Some(family) => family,
            None => known(SANS_SERIF)?,
        };
        let size = match logfont.height {
            h if h < 0 => h.unsigned_abs() as f32,
            h => {
                // A cell's height, 16 pixels when it is left to GDI.
                let cell = if h == 0 { 16 } else { h };
                cell as f32 * family.em as f32 / (family.ascent + family.descent).max(1) as f32
            }
        };
        let when = |has: bool, style: u32| if has { style } else { 0 };
        let style = when(logfont.weight > 400, BOLD)
            | when(logfont.italic != 0, ITALIC)
            | when(logfont.underline != 0, UNDERLINE)
            | when(logfont.strike_out != 0, STRIKEOUT);
        Ok(Font { logfont, family, style, size, unit: Unit::WORLD })
    }
}

/// A new font object at `out`.
fn give_font(out: GuestPtr<Gp<Font>>, make: impl FnOnce() -> Result<Font, Status>) -> Status {
    Status::of(|| {
        if out.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        out.write(Gp::create(make()?)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateFont(
    family: Gp<Family>,
    size: f32,
    style: i32,
    unit: Unit,
    font: GuestPtr<Gp<Font>>,
) -> Status {
    give_font(font, || {
        let family = family.get()?.read().family;
        let style = style as u32;
        if !(size > 0.0 && size.is_finite()) || !unit.measures_pens() {
            return Err(Status::InvalidParameter);
        }
        let logfont = LogFontW {
            height: -round(size).max(1),
            weight: if style & BOLD != 0 { 700 } else { 400 },
            italic: u8::from(style & ITALIC != 0),
            underline: u8::from(style & UNDERLINE != 0),
            strike_out: u8::from(style & STRIKEOUT != 0),
            // DEFAULT_CHARSET.
            char_set: 1,
            face_name: family.name,
            ..LogFontW::default()
        };
        Ok(Font { logfont, family, style, size, unit })
    })
}

/// An ANSI face name as UTF-16, at most 31 units and a NUL.
fn wide_face(mut face: [u8; 32]) -> [u16; 32] {
    let n = face.iter().position(|&c| c == 0).unwrap_or(31).min(31) as u32;
    let mut units = [0u16; 32];
    let mut written = 0u32;
    if n != 0 {
        im::RtlMultiByteToUnicodeN(
            start_of_mut(&mut units),
            62,
            GuestPtr::of(&mut written),
            start_of_mut(&mut face),
            n,
        );
    }
    units[((written / 2) as usize).min(31)..].fill(0);
    units
}

/// An ANSI LOGFONT as the wide one.
fn wide_logfont(a: LogFontA) -> LogFontW {
    LogFontW {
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
        face_name: wide_face(a.face_name),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateFontFromLogfontA(
    _hdc: HDc,
    logfont: GuestPtr<LogFontA>,
    font: GuestPtr<Gp<Font>>,
) -> Status {
    if logfont.is_null() {
        return Status::InvalidParameter;
    }
    give_font(font, || Font::of_logfont(wide_logfont(logfont.read())))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateFontFromLogfontW(
    _hdc: HDc,
    logfont: GuestPtr<LogFontW>,
    font: GuestPtr<Gp<Font>>,
) -> Status {
    if logfont.is_null() {
        return Status::InvalidParameter;
    }
    give_font(font, || Font::of_logfont(logfont.read()))
}

/// The font that is selected into a device context.
#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateFontFromDC(hdc: HDc, font: GuestPtr<Gp<Font>>) -> Status {
    give_font(font, || {
        let mut logfont = LogFontW::default();
        let mut m = TextMetricW::default();
        if hdc.is_null()
            || im::GetTextMetricsW(hdc, GuestPtr::of(&mut m)) == 0
            || im::GetTextFaceW(hdc, 32, start_of_mut(&mut logfont.face_name)) == 0
        {
            return Err(Status::InvalidParameter);
        }
        logfont.height = m.internal_leading - m.height;
        logfont.weight = m.weight;
        logfont.italic = m.italic;
        logfont.underline = m.underlined;
        logfont.strike_out = m.struck_out;
        logfont.char_set = m.char_set;
        Font::of_logfont(logfont)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCloneFont(font: Gp<Font>, copy: GuestPtr<Gp<Font>>) -> Status {
    give_font(copy, || Ok(font.get()?.read()))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteFont(font: Gp<Font>) -> Status {
    Status::of(|| font.get().map(|_| font.destroy()))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetFamily(font: Gp<Font>, family: GuestPtr<Gp<Family>>) -> Status {
    Status::of(|| give(font.get()?.read().family, family))
}

getters! {
    GdipGetFontStyle(Font) -> u32 = |f| f.style;
    GdipGetFontSize(Font) -> f32 = |f| f.size;
    GdipGetFontUnit(Font) -> Unit = |f| f.unit;
}

/// The space between two lines in `graphics`' page units; without one in
/// pixels of the display.
#[unsafe(no_mangle)]
pub extern "system" fn GdipGetFontHeight(font: Gp<Font>, graphics: Gp<Graphics>, height: GuestPtr<f32>) -> Status {
    Status::of(|| {
        let font = font.get()?.read();
        let (dpi, scale) = match graphics.is_null() {
            true => (BITMAP_DPI, 1.0),
            false => (field!(graphics.get()?, Graphics.dpi).read(), graphics.target()?.read().scale),
        };
        if height.is_null() {
            return Err(Status::InvalidParameter);
        }
        let all = font.height(font.em(dpi));
        height.write(if font.unit == Unit::WORLD { all } else { all / scale });
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetFontHeightGivenDPI(font: Gp<Font>, dpi: f32, height: GuestPtr<f32>) -> Status {
    Status::of(|| {
        let font = font.get()?.read();
        if height.is_null() {
            return Err(Status::InvalidParameter);
        }
        height.write(font.height(font.em(dpi)));
        Ok(())
    })
}

/// The LOGFONTW of the font's em on `graphics`, in device pixels.
fn logfont_on(font: Gp<Font>, graphics: Gp<Graphics>) -> Result<LogFontW, Status> {
    let font = font.get()?.read();
    let scale = graphics.target()?.read().scale;
    let em = match font.unit {
        Unit::WORLD => font.size * scale,
        _ => font.em(field!(graphics.get()?, Graphics.dpi).read()),
    };
    Ok(LogFontW { height: -round(em), width: 0, ..font.logfont })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetLogFontW(font: Gp<Font>, graphics: Gp<Graphics>, logfont: GuestPtr<LogFontW>) -> Status {
    Status::of(|| {
        let lf = logfont_on(font, graphics)?;
        if logfont.is_null() {
            return Err(Status::InvalidParameter);
        }
        logfont.write(lf);
        Ok(())
    })
}
