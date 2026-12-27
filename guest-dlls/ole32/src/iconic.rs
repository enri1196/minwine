//! Pictures of an icon and its label (P14, D1414): what a container shows for
//! an object as an icon.
//!
//! The metafile has the layout Microsoft published with OLE's user interface
//! library: the icon, then the lines of the label under its middle, in units
//! of the screen's pixels.

use com::hr;
use guest_common::object::read_guid;
use nt_types::abi::{Bitmap, IconInfo, MetafilePict};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};
use ole_core::picture;

use crate::classes;
use crate::imports as k;
use crate::medium::{GMEM_MOVEABLE, Screen, free_gdi, made, need, new_global};
use crate::old::base::{HEAP, Vector, copied, last_error, push, text, to_bytes, with_nul};
use crate::ptr::{self, GuestPtr, addr_of};
use crate::{parse, reg};

/// A label's longest text: no more of it is shown (inferred).
const MAX_LABEL: usize = 260;
/// The pixels between the icon and the label (inferred).
const GAP: u32 = 2;

/// A gdi32 object, deleted on drop.
struct Object(u64);

impl Drop for Object {
    fn drop(&mut self) {
        free_gdi(b"DeleteObject\0", self.0);
    }
}

/// The size of an icon's image; of what is no icon that of the system's.
fn size_of_icon(h: u64) -> Result<[u32; 2], u32> {
    let mut info = IconInfo::default();
    if k::GetIconInfo(h, addr_of(&mut info)) == 0 {
        const SM_CXICON: i32 = 11;
        const SM_CYICON: i32 = 12;
        return Ok([SM_CXICON, SM_CYICON].map(|m| k::GetSystemMetrics(m).unsigned_abs()));
    }
    let bitmaps = [info.mask, info.color].map(|h| (wide_s(h) != 0).then(|| Object(wide_s(h))));
    let [mask, colour] = &bitmaps;
    let which = colour.as_ref().or(mask.as_ref()).ok_or(hr::E_INVALIDARG)?;
    let mut b = Bitmap::default();
    if ptr::call3(need(b"GetObjectW\0")?, which.0, size_of::<Bitmap>() as u64, addr_of(&mut b)) as u32 == 0 {
        return Err(hr::E_INVALIDARG);
    }
    // A mask by itself is two images high.
    let [width, height] = [b.width, b.height].map(i32::unsigned_abs);
    Ok([width, if colour.is_some() { height } else { height / 2 }])
}

/// The label's lines and their font, measured on the screen.
struct Label<'a> {
    lines: Vector<&'a [u16]>,
    font: Object,
    /// The widest line, and the height of each: the font's without a line.
    width: u32,
    height: u32,
}

impl<'a> Label<'a> {
    fn of(text: &'a [u16], screen: &Screen) -> Result<Label<'a>, u32> {
        const SPI_GETICONTITLELOGFONT: u32 = 0x1F;
        const SM_CXICONSPACING: i32 = 38;
        // A LOGFONTW.
        let mut log = [0u32; 23];
        let n = size_of_val(&log) as u32;
        k::SystemParametersInfoW(SPI_GETICONTITLELOGFONT, n, addr_of(&mut log), 0);
        let font = Object(made(ptr::call1(need(b"CreateFontIndirectW\0")?, addr_of(&mut log)))?);
        let (select, size) = (need(b"SelectObject\0")?, need(b"GetTextExtentPoint32W\0")?);
        let old = ptr::call2(select, screen.0, font.0);
        let measured = |s: &[u16]| {
            let mut wh = [0u32; 2];
            ptr::call4(size, screen.0, s.as_ptr() as u64, s.len() as u64, addr_of(&mut wh));
            wh
        };
        let most = k::GetSystemMetrics(SM_CXICONSPACING).max(1).unsigned_abs();
        let mut l = Label { lines: Vector::new_in(HEAP), font, width: 0, height: measured(&[0x20])[1] };
        let broken = picture::lines(text, most, |s| measured(s)[0]).try_for_each(|line| {
            let [w, h] = measured(line);
            (l.width, l.height) = (l.width.max(w), l.height.max(h));
            push(&mut l.lines, line)
        });
        ptr::call2(select, screen.0, old);
        broken.map(|()| l)
    }

    fn draw(&self, dc: u64, middle: u32, top: u32) -> Result<(), u32> {
        const TA_CENTER: u64 = 6;
        const TRANSPARENT: u64 = 1;
        let out = need(b"TextOutW\0")?;
        ptr::call2(need(b"SelectObject\0")?, dc, self.font.0);
        ptr::call2(need(b"SetTextAlign\0")?, dc, TA_CENTER);
        ptr::call2(need(b"SetBkMode\0")?, dc, TRANSPARENT);
        for (i, line) in self.lines.iter().enumerate() {
            let y = u64::from(top) + i as u64 * u64::from(self.height);
            if ptr::call5(out, dc, middle.into(), y, line.as_ptr() as u64, line.len() as u64) as u32 == 0 {
                return Err(hr::E_FAIL);
            }
        }
        Ok(())
    }
}

/// The DC of a Windows metafile being made; not finished, it goes on drop.
struct Recorder(u64);

impl Recorder {
    fn new() -> Result<Recorder, u32> {
        made(ptr::call1(need(b"CreateMetaFileW\0")?, 0)).map(Recorder)
    }

    /// The metafile, or 0.
    fn close(&mut self) -> u64 {
        let dc = core::mem::take(&mut self.0);
        if dc == 0 { 0 } else { need(b"CloseMetaFile\0").map_or(0, |f| ptr::call1(f, dc)) }
    }

    /// A comment record: the text with its NUL.
    fn comment(&self, text: &[u8]) -> Result<(), u32> {
        const MFCOMMENT: u64 = 15;
        let mut text = copied(text)?;
        push(&mut text, 0)?;
        let n = text.len() as u64;
        ptr::call5(need(b"Escape\0")?, self.0, MFCOMMENT, n, text.as_ptr() as u64, 0);
        Ok(())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let mf = self.close();
        if mf != 0 {
            free_gdi(b"DeleteMetaFile\0", mf);
        }
    }
}

/// Where an icon is from: the file, and the icon's index in it.
type Source<'a> = (&'a [u16], u32);

/// The global block with the `METAFILEPICT` of the icon `h` and its label.
fn picture_of(h: u64, label: &[u16], source: Option<Source<'_>>) -> Result<u64, u32> {
    const LOGPIXELSX: u64 = 88;
    const CP_ACP: u32 = 0;
    let [icon_width, icon_height] = size_of_icon(h)?;
    let screen = Screen::get()?;
    let label = &label[..label.len().min(MAX_LABEL)];
    let label = Label::of(label, &screen)?;
    // An icon without a label is as high as one with a line of it (native run
    // r2).
    let below = GAP + label.height * label.lines.len().max(1) as u32;
    let width = label.width.max(icon_width);
    let size = [width, icon_height + below];
    let mut r = Recorder::new()?;
    ptr::call4(need(b"SetWindowOrgEx\0")?, r.0, 0, 0, 0);
    ptr::call4(need(b"SetWindowExtEx\0")?, r.0, size[0].into(), size[1].into(), 0);
    const DI_NORMAL: u32 = 3;
    let x = ((width - icon_width) / 2).cast_signed();
    // What is no icon draws nothing, and has a picture all the same (native
    // run r2).
    k::DrawIconEx(r.0, x, 0, h, 0, 0, 0, 0, DI_NORMAL);
    r.comment(b"IconOnly")?;
    label.draw(r.0, width / 2, icon_height + GAP)?;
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
    let dpi = [0, 1].map(|i| need(b"GetDeviceCaps\0").map(|f| ptr::call2(f, screen.0, LOGPIXELSX + 2 * i) as u32));
    let himetric = |i: usize| Ok::<_, u32>((size[i] * 2540 / dpi[i]?.max(1)).cast_signed());
    let (width, height) = (himetric(0)?, himetric(1)?);
    let mf = made(r.close())?;
    const MM_ANISOTROPIC: i32 = 8;
    let pict = MetafilePict { mapping: MM_ANISOTROPIC, width, height, metafile: narrow(mf), ..Default::default() };
    new_global(GMEM_MOVEABLE, size_of::<MetafilePict>() as u64, |p| GuestPtr::new(p).write(pict))
        .inspect_err(|_| free_gdi(b"DeleteMetaFile\0", mf))
}

/// NULL for an error, which is the thread's last one then.
fn answer(r: Result<u64, u32>) -> u64 {
    r.unwrap_or_else(|e| {
        const NOT_ENOUGH_MEMORY: u32 = 8;
        const INVALID_PARAMETER: u32 = 87;
        if e == hr::E_OUTOFMEMORY && last_error() == 0 {
            k::SetLastError(NOT_ENOUGH_MEMORY);
        } else if e == hr::E_INVALIDARG {
            k::SetLastError(INVALID_PARAMETER);
        }
        0
    })
}

/// `HGLOBAL OleMetafilePictFromIconAndLabel(HICON hIcon, LPOLESTR lpszLabel,
/// LPOLESTR lpszSourceFile, UINT iIconIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn OleMetafilePictFromIconAndLabel(icon: SPtr, label: Ptr, file: Ptr, index: u32) -> u64 {
    let run = || {
        if wide_s(icon) == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let optional = |p: Ptr| if wide(p) == 0 { Ok(None) } else { text(wide(p)).map(Some) };
        let (label, file) = (optional(label)?, optional(file)?);
        picture_of(wide_s(icon), label.as_deref().unwrap_or(&[]), file.as_deref().map(|f| (f, index)))
    };
    answer(run())
}

/// An icon and where it is from. The system's own is from nowhere, and is not
/// to be destroyed.
struct Found {
    h: u64,
    from: Option<(Vector<u16>, i32)>,
}

impl Drop for Found {
    fn drop(&mut self) {
        if self.from.is_some() {
            k::DestroyIcon(self.h);
        }
    }
}

/// The icon the registry has for the class at `path`, or the system's one for
/// a program (inferred).
fn icon_at(path: Option<&[u16]>) -> Result<Found, u32> {
    const IDI_APPLICATION: u64 = 32512;
    const SM_CXICON: i32 = 11;
    const SM_CYICON: i32 = 12;
    let place = path.and_then(reg::Key::classes).and_then(|k| k.text(&[]));
    if let Some(place) = place {
        let place = expanded(&place)?;
        let (file, index) = picture::icon_place(&place);
        let (name, mut h) = (with_nul(file)?, 0 as Ptr);
        let [cx, cy] = [SM_CXICON, SM_CYICON].map(k::GetSystemMetrics);
        k::PrivateExtractIconsW(name.as_ptr() as u64, index, cx, cy, addr_of(&mut h), 0, 1, 0);
        if wide(h) != 0 {
            return Ok(Found { h: wide(h), from: Some((copied(file)?, index)) });
        }
    }
    match k::LoadIconW(0, IDI_APPLICATION) {
        0 => Err(hr::E_FAIL),
        h => Ok(Found { h, from: None }),
    }
}

/// `s` with its `%variables%` as the environment has them.
fn expanded(s: &[u16]) -> Result<Vector<u16>, u32> {
    let s = with_nul(s)?;
    let mut out = [0u16; 1024];
    let n = k::ExpandEnvironmentStringsW(s.as_ptr() as u64, addr_of(&mut out), out.len() as u32) as usize;
    if (1..=out.len()).contains(&n) { copied(&out[..n - 1]) } else { copied(&s[..s.len() - 1]) }
}

fn picture_at(path: Option<&[u16]>, label: &[u16]) -> Result<u64, u32> {
    let icon = icon_at(path)?;
    let from = icon.from.as_ref().map(|(file, index)| (&file[..], index.cast_unsigned()));
    picture_of(icon.h, label, from)
}

/// `HGLOBAL OleGetIconOfClass(REFCLSID rclsid, LPOLESTR lpszLabel, BOOL
/// fUseTypeAsLabel)`: a class without an icon, or that is not registered, has
/// the system's one for a program (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OleGetIconOfClass(clsid: Ptr, label: Ptr, use_type: u32) -> u64 {
    let run = || {
        if wide(clsid) == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let clsid = read_guid(wide(clsid));
        let label = match wide(label) {
            _ if use_type != 0 => type_of(&clsid)?,
            0 => Vector::new_in(HEAP),
            p => text(p)?,
        };
        picture_at(Some(&reg::class_path(&clsid, "DefaultIcon")?), &label)
    };
    answer(run())
}

/// The class's user type; "Document" for one that has none.
fn type_of(clsid: &[u8; 16]) -> Result<Vector<u16>, u32> {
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
pub extern "system" fn OleGetIconOfFile(path: Ptr, use_file: u32) -> u64 {
    let run = || {
        if wide(path) == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let path = text(wide(path))?;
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
