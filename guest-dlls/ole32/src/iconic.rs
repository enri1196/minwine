//! Pictures of an icon and its label (P14, D1414): what a container shows for
//! an object as an icon.
//!
//! The metafile has the layout Microsoft published with OLE's user interface
//! library: the icon, then the lines of the label under its middle, in units
//! of the screen's pixels.

use com::hr;
use guest_common::com::Guid;
use nt_types::abi::{IconInfo, LogFontW, Size};
use ole_core::picture;

use crate::base::{HEAP, Vector, Wide, copied, push, text, to_bytes, touch_text};
use crate::handle::{HBitmap, HBrush, HDc, HFont, HGdiObj, HIcon, HMetafile, HModule, HPicture, Owned};
use crate::imports as k;
use crate::medium::{GMEM_MOVEABLE, Screen, bitmap_info, picture_of};
use crate::ptr::{GuestPtr, start_of, start_of_mut};
use crate::{classes, gdi, metafile, parse, reg};

/// A label's longest text: no more of it is shown (inferred).
const MAX_LABEL: usize = 260;
/// The pixels between the icon and the label (inferred).
const GAP: u32 = 2;

/// The size of the system's icons.
fn system_size() -> [i32; 2] {
    const SM_CXICON: i32 = 11;
    const SM_CYICON: i32 = 12;
    [SM_CXICON, SM_CYICON].map(k::GetSystemMetrics)
}

/// The size of an icon's image; of what is no icon that of the system's.
fn size_of_icon(h: HIcon) -> Result<[u32; 2], u32> {
    let mut info = IconInfo::default();
    if k::GetIconInfo(h, GuestPtr::of(&mut info)) == 0 {
        return Ok(system_size().map(i32::unsigned_abs));
    }
    let [mask, colour] = [info.mask, info.color].map(|h| Owned::new(HGdiObj::from(HBitmap::new(h))));
    let shown = colour.as_ref().or(mask.as_ref()).ok_or(hr::E_INVALIDARG)?;
    let b = bitmap_info(shown.get().into()).map_err(|e| if e == hr::DV_E_STGMEDIUM { hr::E_INVALIDARG } else { e })?;
    // A mask by itself is two images high.
    let [width, height] = [b.width, b.height].map(i32::unsigned_abs);
    Ok([width, if colour.is_some() { height } else { height / 2 }])
}

/// The font that a DC has for now; it gets back the one it had on drop.
struct Selected {
    dc: HDc,
    old: HGdiObj,
}

impl Selected {
    fn font(dc: HDc, font: &Owned<HFont>) -> Result<Selected, u32> {
        Ok(Selected { dc, old: gdi::SelectObject(dc, font.get().into())? })
    }
}

impl Drop for Selected {
    fn drop(&mut self) {
        let _ = gdi::SelectObject(self.dc, self.old);
    }
}

/// The label's lines and their font, measured on the screen.
struct Label<'a> {
    lines: Vector<&'a [u16]>,
    font: Owned<HFont>,
    /// The widest line, and the height of each: the font's without a line.
    width: u32,
    height: u32,
}

impl<'a> Label<'a> {
    fn of(text: &'a [u16], screen: &Screen) -> Result<Label<'a>, u32> {
        const SPI_GETICONTITLELOGFONT: u32 = 0x1F;
        const SM_CXICONSPACING: i32 = 38;
        let mut log = LogFontW::default();
        k::SystemParametersInfoW(
            SPI_GETICONTITLELOGFONT,
            size_of::<LogFontW>() as u32,
            GuestPtr::of(&mut log).cast(),
            0,
        );
        let font = Owned::made(gdi::CreateFontIndirectW(GuestPtr::of(&mut log))?)?;
        let _selected = Selected::font(screen.dc(), &font)?;
        let measured = |s: &[u16]| {
            let mut size = Size::default();
            // What cannot be measured has no size.
            let _ = gdi::GetTextExtentPoint32W(screen.dc(), start_of(s), s.len() as i32, GuestPtr::of(&mut size));
            [size.cx, size.cy].map(i32::cast_unsigned)
        };
        let most = k::GetSystemMetrics(SM_CXICONSPACING).max(1).unsigned_abs();
        let [mut width, mut height] = [0, measured(&[0x20])[1]];
        let mut lines = Vector::new_in(HEAP);
        picture::lines(text, most, |s| measured(s)[0]).try_for_each(|line| {
            let [w, h] = measured(line);
            (width, height) = (width.max(w), height.max(h));
            push(&mut lines, line)
        })?;
        Ok(Label { lines, font, width, height })
    }

    fn draw(&self, r: &Recorder, middle: u32, top: u32) -> Result<(), u32> {
        const TA_CENTER: u32 = 6;
        const TRANSPARENT: i32 = 1;
        gdi::SelectObject(r.dc, self.font.get().into())?;
        gdi::SetTextAlign(r.dc, TA_CENTER)?;
        gdi::SetBkMode(r.dc, TRANSPARENT)?;
        let mut y = top;
        for line in &self.lines {
            if gdi::TextOutW(r.dc, middle.cast_signed(), y.cast_signed(), start_of(line), line.len() as i32)? == 0 {
                return Err(hr::E_FAIL);
            }
            y += self.height;
        }
        Ok(())
    }
}

/// The DC of a Windows metafile being made; not finished, it goes on drop.
struct Recorder {
    dc: HDc,
}

impl Recorder {
    fn new() -> Result<Recorder, u32> {
        let dc = gdi::CreateMetaFileW(GuestPtr::null())?;
        if dc.is_null() { Err(hr::E_OUTOFMEMORY) } else { Ok(Recorder { dc }) }
    }

    fn close(self) -> Result<Owned<HMetafile>, u32> {
        let dc = self.dc;
        core::mem::forget(self);
        Owned::made(gdi::CloseMetaFile(dc)?)
    }

    /// A comment record: the text with its NUL.
    fn comment(&self, text: &[u8]) -> Result<(), u32> {
        const MFCOMMENT: i32 = 15;
        let mut text = copied(text)?;
        push(&mut text, 0)?;
        gdi::Escape(self.dc, MFCOMMENT, text.len() as i32, start_of(&text), GuestPtr::null())?;
        Ok(())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        drop(gdi::CloseMetaFile(self.dc).map(Owned::new));
    }
}

/// Where an icon is from: the file, and the icon's index in it.
type Source<'a> = (&'a [u16], u32);

/// The picture of the icon `h` and its label.
fn icon_picture(h: HIcon, label: &[u16], source: Option<Source<'_>>) -> Result<Owned<HPicture>, u32> {
    const LOGPIXELSX: i32 = 88;
    const LOGPIXELSY: i32 = 90;
    const CP_ACP: u32 = 0;
    const DI_NORMAL: u32 = 3;
    let [icon_width, icon_height] = size_of_icon(h)?;
    let screen = Screen::get()?;
    let label = Label::of(&label[..label.len().min(MAX_LABEL)], &screen)?;
    // An icon without a label is as high as one with a line of it (native run
    // r2).
    let below = GAP + label.height * label.lines.len().max(1) as u32;
    let (width, height) = (label.width.max(icon_width), icon_height + below);
    let r = Recorder::new()?;
    gdi::SetWindowOrgEx(r.dc, 0, 0, GuestPtr::null())?;
    gdi::SetWindowExtEx(r.dc, width.cast_signed(), height.cast_signed(), GuestPtr::null())?;
    let x = ((width - icon_width) / 2).cast_signed();
    // What is no icon draws nothing, and has a picture all the same (native
    // run r2).
    k::DrawIconEx(r.dc, x, 0, h, 0, 0, 0, HBrush::NULL, DI_NORMAL);
    r.comment(b"IconOnly")?;
    label.draw(&r, width / 2, icon_height + GAP)?;
    // Learn: only with a file and an index that is not 0.
    if let Some((file, index)) = source.filter(|s| s.1 != 0) {
        r.comment(&to_bytes(CP_ACP, file)?)?;
        let mut digits = [0u8; 10];
        let (mut n, mut at) = (index, digits.len());
        while n != 0 {
            at -= 1;
            digits[at] = b'0' + (n % 10) as u8;
            n /= 10;
        }
        r.comment(&digits[at..])?;
    }
    let himetric = |pixels: u32, inch: i32| {
        gdi::GetDeviceCaps(screen.dc(), inch).map(|dpi| pixels * 2540 / dpi.cast_unsigned().max(1))
    };
    let size = [himetric(width, LOGPIXELSX)?, himetric(height, LOGPIXELSY)?];
    picture_of(GMEM_MOVEABLE, metafile::stretching(size), Some(r.close()?))
}

/// NULL for an error, which is the thread's last one then.
fn answer(r: Result<Owned<HPicture>, u32>) -> HPicture {
    let e = match r {
        Ok(h) => return h.into_handle(),
        Err(e) => e,
    };
    const NOT_ENOUGH_MEMORY: u32 = 8;
    const INVALID_PARAMETER: u32 = 87;
    if e == hr::E_OUTOFMEMORY && k::GetLastError() == 0 {
        k::SetLastError(NOT_ENOUGH_MEMORY);
    } else if e == hr::E_INVALIDARG {
        k::SetLastError(INVALID_PARAMETER);
    }
    HPicture::NULL
}

/// The text at `p`, of which NULL is none.
fn optional(p: GuestPtr<u16>) -> Result<Option<Vector<u16>>, u32> {
    if p.is_null() { Ok(None) } else { text(p).map(Some) }
}

/// `HGLOBAL OleMetafilePictFromIconAndLabel(HICON hIcon, LPOLESTR lpszLabel,
/// LPOLESTR lpszSourceFile, UINT iIconIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn OleMetafilePictFromIconAndLabel(
    icon: HIcon,
    label: GuestPtr<u16>,
    file: GuestPtr<u16>,
    index: u32,
) -> HPicture {
    let run = || {
        if icon.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        touch_text(file);
        let (label, file) = (optional(label)?, optional(file)?);
        icon_picture(icon, label.as_deref().unwrap_or(&[]), file.as_deref().map(|f| (f, index)))
    };
    answer(run())
}

/// An icon to draw.
enum Found {
    /// The system's one for a program, which nobody destroys.
    System(HIcon),
    /// One of a file's: it, its file and its index there.
    File(Owned<HIcon>, Vector<u16>, i32),
}

/// The icon the registry has for the class at `path`, or the system's one for
/// a program (inferred).
fn icon_at(path: Option<&[u16]>) -> Result<Found, u32> {
    /// `IDI_APPLICATION`: a number in a name's place.
    const IDI_APPLICATION: GuestPtr<u16> = GuestPtr::new(32512);
    let place = path.and_then(reg::Key::classes).and_then(|k| k.text(&[]));
    if let Some(place) = place {
        let place = expanded(&place)?;
        let (file, index) = picture::icon_place(&place);
        let (name, mut h) = (Wide::of(file)?, HIcon::NULL);
        let [cx, cy] = system_size();
        k::PrivateExtractIconsW(name.ptr(), index, cx, cy, GuestPtr::of(&mut h), GuestPtr::null(), 1, 0);
        if let Some(h) = Owned::new(h) {
            return Ok(Found::File(h, copied(file)?, index));
        }
    }
    let h = k::LoadIconW(HModule::NULL, IDI_APPLICATION);
    if h.is_null() { Err(hr::E_FAIL) } else { Ok(Found::System(h)) }
}

/// `s` with its `%variables%` as the environment has them.
fn expanded(s: &[u16]) -> Result<Vector<u16>, u32> {
    let s = Wide::of(s)?;
    let mut out = [0u16; 1024];
    let n = k::ExpandEnvironmentStringsW(s.ptr(), start_of_mut(&mut out), out.len() as u32) as usize;
    if (1..=out.len()).contains(&n) { copied(&out[..n - 1]) } else { copied(s.units()) }
}

fn picture_at(path: Option<&[u16]>, label: &[u16]) -> Result<Owned<HPicture>, u32> {
    match icon_at(path)? {
        Found::System(h) => icon_picture(h, label, None),
        Found::File(h, file, index) => icon_picture(h.get(), label, Some((&file, index.cast_unsigned()))),
    }
}

/// `HGLOBAL OleGetIconOfClass(REFCLSID rclsid, LPOLESTR lpszLabel, BOOL
/// fUseTypeAsLabel)`: a class without an icon, or that is not registered, has
/// the system's one for a program (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OleGetIconOfClass(clsid: GuestPtr<Guid>, label: GuestPtr<u16>, use_type: u32) -> HPicture {
    let run = || {
        if clsid.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let clsid = clsid.read();
        let label = if use_type != 0 { type_of(&clsid)? } else { optional(label)?.unwrap_or(Vector::new_in(HEAP)) };
        picture_at(Some(&reg::class_path(&clsid, "DefaultIcon")?), &label)
    };
    answer(run())
}

/// The class's user type; "Document" for one that has none.
fn type_of(clsid: &Guid) -> Result<Vector<u16>, u32> {
    const FULL: u32 = 1;
    match classes::user_type(clsid, FULL) {
        Err(e) if e != hr::E_OUTOFMEMORY => reg::ascii("Document"),
        r => r,
    }
}

/// `HGLOBAL OleGetIconOfFile(LPOLESTR lpszPath, BOOL fUseFileAsLabel)`: with
/// the file's name, or its class's user type, as the label. A file without a
/// class has the icon its extension has.
#[unsafe(no_mangle)]
pub extern "system" fn OleGetIconOfFile(path: GuestPtr<u16>, use_file: u32) -> HPicture {
    let run = || {
        if path.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let path = text(path)?;
        let name = path.rsplit(|c| matches!(c, 0x5C | 0x2F | 0x3A)).next().unwrap_or(&[]);
        let clsid = parse::class_of_file(&path);
        let label = match &clsid {
            _ if use_file != 0 => copied(name)?,
            Ok(c) => type_of(c)?,
            Err(_) => reg::ascii("Document")?,
        };
        let at = match clsid {
            Ok(c) => Some(reg::class_path(&c, "DefaultIcon")?),
            Err(_) => icon_of_extension(name)?,
        };
        picture_at(at.as_deref(), &label)
    };
    answer(run())
}

fn icon_of_extension(name: &[u16]) -> Result<Option<Vector<u16>>, u32> {
    let Some(dot) = name.iter().rposition(|&c| c == 0x2E) else { return Ok(None) };
    let Some(progid) = reg::Key::classes(&name[dot..]).and_then(|k| k.text(&[])) else { return Ok(None) };
    reg::path(&[&progid, &reg::ascii("DefaultIcon")?]).map(Some)
}
