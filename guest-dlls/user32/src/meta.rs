//! user32's drawing on a metafile's DC (P11, D1312). gdi32 records what is
//! drawn there, and this DLL draws through the bridge, past it: on such a DC
//! each call that draws or changes the DC goes to gdi32's functions, which
//! record it. gdi32 made the DC, so it is loaded, and it is not imported.

use nt_types::abi::{Bitmap, BitmapInfoHeader, IconInfo, MetafilePict, Rect};
use nt_types::window::{self as op, cursor as c, gdi_dc as d, gdi_text as t};
use nt_types::{Ptr, wide_s};

use crate::bridge::{Slot, Win32, ask, ask_slots, error};
use crate::draw::extent;
use crate::handle::{HBitmap, HDc, HEnhMetafile, HGdiObj, HGlobal, HMetafile, Handle, Hwnd};
use crate::imports as k;
use crate::paint::{GetDC, ReleaseDC};
use crate::ptr::{GuestFn, GuestPtr, GuestSlice, Signature, start_of};

const PATCOPY: u32 = 0x00F0_0021;
const SRCAND: u32 = 0x0088_00C6;
const SRCINVERT: u32 = 0x0066_0046;
const WMF_DC: u64 = 0x66;

/// The kind of a GDI handle.
fn kind(h: u64) -> u64 {
    (h >> 16) & 0x7F
}

pub(crate) fn is_meta(hdc: u64) -> bool {
    const EMF_DC: u64 = 0x21;
    matches!(kind(hdc), EMF_DC | WMF_DC)
}

/// gdi32's function `name` (with its NUL).
fn gdi32<F: Signature>(name: &'static [u8]) -> Option<GuestFn<F>> {
    let dll = b"gdi32.dll\0".map(u16::from);
    let module = k::GetModuleHandleW(start_of(&dll));
    if module.is_null() {
        return None;
    }
    let f = k::GetProcAddress(module, start_of(name));
    (!f.is_null()).then(|| GuestFn::new(f.addr()))
}

type Color = extern "system" fn(HDc, u32) -> u32;
type Select = extern "system" fn(HDc, HGdiObj) -> HGdiObj;
type Fill = extern "system" fn(HDc, i32, i32, i32, i32, u32) -> u32;
type TextOut = extern "system" fn(HDc, i32, i32, u32, GuestPtr<Rect>, GuestPtr<u16>, u32, GuestPtr<i32>) -> u32;
type Stretch = extern "system" fn(HDc, i32, i32, i32, i32, HDc, i32, i32, i32, i32, u32) -> u32;

fn select(hdc: HDc, object: HGdiObj) -> Option<HGdiObj> {
    Some(gdi32::<Select>(b"SelectObject\0")?.call((hdc, object)))
}

fn v(a: u64) -> i32 {
    a as i32
}

/// The bridge call when it is one of these on a metafile's DC: the value, and
/// no error of its own (gdi32 has set it). `None` for the others. It takes the slots of
/// the call as they are: it stands before the host.
pub(crate) fn call(operation: u32, a: &[u64]) -> Option<(u64, u32)> {
    let at = match operation {
        op::GDI_FILL_RECT | op::GDI_PATBLT | op::GDI_BLT | op::GDI_SELECT => 0,
        op::GDI_TEXT | op::GDI_DC | op::CURSOR => 1,
        _ => return None,
    };
    let slot = *a.get(at)?;
    if !is_meta(slot) {
        return None;
    }
    let h = HDc::from_wide(slot);
    let r: u64 = match (operation, a[0]) {
        (op::GDI_FILL_RECT, _) => {
            // COLOR_* + 1 stands for the colour's brush.
            let brush = if a[2] <= 31 { crate::draw::GetSysColorBrush(v(a[2]) - 1) } else { a[2] };
            let r = GuestPtr::<Rect>::new(a[1]).read();
            let was = select(h, HGdiObj::from_wide(brush))?;
            if was.is_null() {
                return Some((0, 0));
            }
            let size = (r.right.wrapping_sub(r.left), r.bottom.wrapping_sub(r.top));
            let ok = gdi32::<Fill>(b"PatBlt\0")?.call((h, r.left, r.top, size.0, size.1, PATCOPY));
            select(h, was);
            ok.into()
        }
        (op::GDI_PATBLT, _) => {
            gdi32::<Fill>(b"PatBlt\0")?.call((h, v(a[1]), v(a[2]), v(a[3]), v(a[4]), a[5] as u32)).into()
        }
        (op::GDI_BLT, _) => {
            let size = if a.get(11) == Some(&0) { [a[3], a[4]] } else { [a[8], a[9]] };
            let from = [v(a[6]), v(a[7]), v(size[0]), v(size[1])];
            blt(h, [a[1], a[2], a[3], a[4]].map(v), HDc::from_wide(a[5]), from, a[10] as u32)?.into()
        }
        (op::GDI_SELECT, _) => wide_s(select(h, HGdiObj::from_wide(a[1]))?.raw()),
        (op::GDI_TEXT, t::OUT) => {
            let text = GuestSlice::<u16>::new(GuestPtr::new(a[6]), a[7] as usize);
            let kerned = if a[4] & t::KERNED != 0 && a[8] == 0 { kerned(h, text) } else { None };
            let dx = kerned.as_ref().map_or(GuestPtr::new(a[8]), |b| b.start::<i32>());
            let args = (h, v(a[2]), v(a[3]), a[4] as u32, GuestPtr::new(a[5]), text.ptr(), a[7] as u32, dx);
            gdi32::<TextOut>(b"ExtTextOutW\0")?.call(args).into()
        }
        (op::GDI_TEXT, t::STATE) if a[3] != 0 => {
            let name: &[u8] = match a[2] {
                0 => b"SetTextColor\0",
                1 => b"SetBkColor\0",
                2 => b"SetBkMode\0",
                3 => b"SetTextAlign\0",
                _ => return None,
            };
            gdi32::<Color>(name)?.call((h, a[4] as u32)).into()
        }
        (op::GDI_DC, d::STATE) if a[2] == 5 && a[3] != 0 => {
            gdi32::<Color>(b"SetDCBrushColor\0")?.call((h, a[4] as u32)).into()
        }
        (op::GDI_DC, d::CLIP_RECT) if a[6] == 1 => {
            type Clip = extern "system" fn(HDc, i32, i32, i32, i32) -> i32;
            gdi32::<Clip>(b"IntersectClipRect\0")?.call((h, v(a[2]), v(a[3]), v(a[4]), v(a[5]))).slot()
        }
        (op::GDI_DC, d::SAVE) => gdi32::<extern "system" fn(HDc) -> i32>(b"SaveDC\0")?.call((h,)).slot(),
        (op::GDI_DC, d::RESTORE) => {
            gdi32::<extern "system" fn(HDc, i32) -> u32>(b"RestoreDC\0")?.call((h, v(a[2]))).into()
        }
        (op::GDI_DC, d::POINT) if a[2] == 0 => {
            type Origin = extern "system" fn(HDc, i32, i32, GuestPtr<nt_types::abi::Point>) -> u32;
            gdi32::<Origin>(b"SetViewportOrgEx\0")?.call((h, v(a[3]), v(a[4]), GuestPtr::new(a[5]))).into()
        }
        (op::CURSOR, c::DRAW) => return Some(icon(h, a)),
        _ => return None,
    };
    Some((r, 0))
}

/// The advances of kerned `text`: gdi32 records text without
/// advances as TextOut's, which is not kerned (D1404). Characters drawn as one
/// glyph share its advance by their own widths. ExtTextOut adds
/// SetTextCharacterExtra to each, so it is taken off here.
fn kerned(hdc: HDc, text: GuestSlice<u16>) -> Option<k::HeapBlock> {
    use nt_types::window::gdi_ext as x;
    let n = text.len();
    if n == 0 {
        return None;
    }
    let block = k::HeapBlock::new_zeroed((size_of::<i32>() * n) as u64)?;
    let dx = GuestSlice::<i32>::new(block.start(), n);
    extent(hdc.slot(), text.ptr().addr(), n, dx.ptr().addr());
    let extra: i32 = ask(op::GDI_DC, (x::VALUE, hdc, x::VALUE_CHAR_EXTRA, 0u32, 0u32)).quiet();
    for j in (1..n).rev() {
        dx.set(j, dx.get(j).wrapping_sub(dx.get(j - 1)));
    }
    let own = |j: usize| {
        let half = (0xDC00..0xE000).contains(&text.get(j));
        if half { 0 } else { i64::from(extent(hdc.slot(), text.ptr().add(j).addr(), 1, 0).max(0)) }
    };
    let mut start = 0;
    while start < n {
        let end = (start + 1..n).find(|&j| dx.get(j) != 0).unwrap_or(n);
        let whole = i64::from(dx.get(start));
        let sum: i64 = if end - start > 1 { (start..end).map(own).sum() } else { 0 };
        if sum > 0 {
            let (mut to, mut at) = (0, 0);
            for j in start..end {
                to += own(j);
                let next = (whole * to + sum / 2).div_euclid(sum);
                dx.set(j, (next - at) as i32);
                at = next;
            }
        }
        start = end;
    }
    for j in 0..n {
        dx.set(j, dx.get(j).wrapping_sub(extra));
    }
    Some(block)
}

fn blt(h: HDc, to: [i32; 4], src: HDc, from: [i32; 4], rop: u32) -> Option<u32> {
    let f = gdi32::<Stretch>(b"StretchBlt\0")?;
    Some(f.call((h, to[0], to[1], to[2], to[3], src, from[0], from[1], from[2], from[3], rop)))
}

/// A 32-bit bitmap in a DC of its own.
struct Canvas {
    hdc: HDc,
    bitmap: HBitmap,
    pixels: GuestSlice<u32>,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Option<Canvas> {
        type Section =
            extern "system" fn(HDc, GuestPtr<BitmapInfoHeader>, u32, GuestPtr<GuestPtr<u32>>, Handle, u32) -> HBitmap;
        let mut info = BitmapInfoHeader {
            size: size_of::<BitmapInfoHeader>() as u32,
            width: w,
            height: -h,
            planes: 1,
            bit_count: 32,
            ..Default::default()
        };
        let mut bits = GuestPtr::<u32>::null();
        let section = gdi32::<Section>(b"CreateDIBSection\0")?;
        let into = GuestPtr::of(&mut bits);
        let bitmap = section.call((HDc::NULL, GuestPtr::of(&mut info), 0, into, Handle::NULL, 0));
        let hdc: HDc = ask(op::GDI_CREATE_DC, (HDc::NULL,)).quiet();
        let canvas = Canvas { hdc, bitmap, pixels: GuestSlice::new(into.read(), w as usize * h as usize) };
        if bitmap.is_null() || hdc.is_null() || select(hdc, HGdiObj::new(bitmap.raw()))?.is_null() {
            return None;
        }
        Some(canvas)
    }

    fn pixels(&self) -> impl Iterator<Item = GuestPtr<u32>> {
        let all = self.pixels;
        (0..all.len()).map(move |i| all.ptr().add(i))
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        type Delete = extern "system" fn(HGdiObj) -> u32;
        for (name, h) in [(&b"DeleteDC\0"[..], self.hdc.raw()), (b"DeleteObject\0", self.bitmap.raw())] {
            let h = HGdiObj::new(h);
            if let Some(f) = gdi32::<Delete>(name).filter(|_| !h.is_null()) {
                f.call((h,));
            }
        }
    }
}

/// The size of an icon's image.
fn icon_size(icon: u64) -> Option<(i32, i32)> {
    let mut info = IconInfo::default();
    if !ask(op::CURSOR, (c::INFO, icon, GuestPtr::of(&mut info))).quiet::<bool>() {
        return None;
    }
    let (mask, color) = (HGdiObj::from_wide(wide_s(info.mask)), HGdiObj::from_wide(wide_s(info.color)));
    let mut b = Bitmap::default();
    let which = if color.is_null() { mask } else { color };
    let n: u32 = ask(op::GDI_OBJECT, (which, size_of::<Bitmap>() as u32, GuestPtr::of(&mut b), 0u32)).quiet();
    for h in [mask, color].into_iter().filter(|h| !h.is_null()) {
        let _ = ask(op::GDI_DELETE, (h, 0u32));
    }
    // A mask by itself is two images high.
    (n != 0).then_some((b.width, if color.is_null() { b.height / 2 } else { b.height }))
}

/// `[DRAW, hdc, x, y, icon, cx, cy, flags]`: the icon as it draws on black
/// and on white says what it leaves of what is under it: all or nothing goes
/// into two copies, SRCAND and SRCINVERT, and what is between them into an
/// AlphaBlend, which a Windows metafile does not have.
fn icon(h: HDc, a: &[u64]) -> (u64, u32) {
    type Blend = extern "system" fn(HDc, i32, i32, i32, i32, HDc, i32, i32, i32, i32, u32) -> u32;
    /// AC_SRC_OVER, a constant alpha of 255 and AC_SRC_ALPHA.
    const OVER: u32 = 0x01FF_0000;
    const WHITE: u32 = 0xFF_FFFF;
    let icon = a[4];
    let Some((w, high)) = icon_size(icon) else { return (0, error::INVALID_CURSOR_HANDLE.0) };
    let (Some(black), Some(white)) = (Canvas::new(w, high), Canvas::new(w, high)) else {
        return (0, Win32::NOT_ENOUGH_MEMORY.0);
    };
    white.pixels.fill(WHITE);
    for canvas in [&black, &white] {
        let reply = ask_slots(op::CURSOR, &[c::DRAW, canvas.hdc.slot(), 0, 0, icon, 0, 0, a[7]]);
        let e = reply.error();
        if !reply.quiet::<bool>() {
            return (0, e.0);
        }
    }
    // How opaque each pixel is: by how much white comes through.
    let clear = |b: u32, w: u32| {
        let of = |v: u32| [0, 8, 16].map(|s| (v >> s & 0xFF) as i32);
        let (b, w) = (of(b), of(w));
        (0..3).map(|i| (w[i] - b[i]).abs()).max().unwrap_or(0) as u32
    };
    let both = || black.pixels().zip(white.pixels());
    let between = both().any(|(b, w)| !matches!(clear(b.read(), w.read()), 0 | 255));
    let blend = between && kind(a[1]) != WMF_DC;
    for (b, w) in both() {
        let (vb, vw) = (b.read() & WHITE, w.read() & WHITE);
        let through = clear(vb, vw);
        if blend {
            b.write(vb | (255 - through) << 24);
        } else if through == 0 || through == 255 {
            w.write(vb ^ vw);
        } else if through < 128 {
            // Rather opaque than not: as on white.
            b.write(vw);
            w.write(0);
        } else {
            b.write(0);
            w.write(WHITE);
        }
    }
    let size = |v: u64, own: i32| if v as i32 > 0 { v as i32 } else { own };
    let to = [v(a[2]), v(a[3]), size(a[5], w), size(a[6], high)];
    let from = [0, 0, w, high];
    let ok = if blend {
        gdi32::<Blend>(b"GdiAlphaBlend\0")
            .map(|f| f.call((h, to[0], to[1], to[2], to[3], black.hdc, 0, 0, w, high, OVER)))
    } else {
        blt(h, to, white.hdc, from, SRCAND)
            .and_then(|r| if r == 0 { None } else { blt(h, to, black.hdc, from, SRCINVERT) })
    };
    (ok.unwrap_or(0).into(), 0)
}

// ------------------------------------------------------------ on the clipboard

/// The clipboard's formats for metafiles; both are gdi32's handles, the first
/// one's in a global block (D1414).
pub(crate) const CF_METAFILEPICT: u32 = 3;
pub(crate) const CF_ENHMETAFILE: u32 = 14;

/// Metafiles as the clipboard has them.
#[derive(Clone, Copy)]
pub(crate) enum Metafile {
    /// CF_METAFILEPICT: a global block with a METAFILEPICT.
    Pict(HGlobal),
    /// CF_ENHMETAFILE.
    Enhanced(HEnhMetafile),
}

impl Metafile {
    /// What the clipboard has as `format`, one of the two.
    pub(crate) fn of(format: u32, h: Handle) -> Metafile {
        if format == CF_ENHMETAFILE {
            Metafile::Enhanced(HEnhMetafile::from_wide(h.wide()))
        } else {
            Metafile::Pict(HGlobal::from_wide(h.wide()))
        }
    }

    /// Free it, and its block.
    pub(crate) fn free(self) {
        match self {
            Metafile::Enhanced(h) => delete_enhanced(h),
            Metafile::Pict(block) => {
                let pict = pict_of(block);
                drop(k::GlobalBlock::from_raw(block.wide()));
                if let Some(pict) = pict {
                    delete(HMetafile::new(pict.metafile as Ptr));
                }
            }
        }
    }

    /// It in the other of the two formats; the clipboard's to keep.
    pub(crate) fn converted(self) -> Option<Handle> {
        match self {
            Metafile::Pict(block) => enhanced(pict_of(block)?).map(|h| Handle::from_wide(wide_s(h.raw()))),
            Metafile::Enhanced(h) => pict(h).map(|h| Handle::from_wide(h.wide())),
        }
    }
}

fn delete(h: HMetafile) {
    if let Some(f) = gdi32::<extern "system" fn(HMetafile) -> u32>(b"DeleteMetaFile\0").filter(|_| !h.is_null()) {
        f.call((h,));
    }
}

fn delete_enhanced(h: HEnhMetafile) {
    let f = gdi32::<extern "system" fn(HEnhMetafile) -> u32>(b"DeleteEnhMetaFile\0");
    if let Some(f) = f.filter(|_| !h.is_null()) {
        f.call((h,));
    }
}

/// The metafile in a `CF_METAFILEPICT` block.
fn pict_of(h: HGlobal) -> Option<MetafilePict> {
    let p = k::GlobalLock(h);
    if p.is_null() {
        return None;
    }
    let whole = k::GlobalSize(h) >= size_of::<MetafilePict>() as u64;
    let pict = whole.then(|| p.cast::<MetafilePict>().read());
    k::GlobalUnlock(h);
    pict
}

/// What `get` puts into a buffer, which says how much it is without one.
fn filled(get: impl Fn(u32, GuestPtr<u8>) -> u32) -> Option<(k::HeapBlock, u32)> {
    let n = get(0, GuestPtr::null());
    if n == 0 {
        return None;
    }
    let b = k::HeapBlock::new_zeroed(n.into())?;
    (get(n, b.start()) == n).then_some((b, n))
}

fn enhanced(mut pict: MetafilePict) -> Option<HEnhMetafile> {
    type GetBits = extern "system" fn(HMetafile, u32, GuestPtr<u8>) -> u32;
    type FromWindows = extern "system" fn(u32, GuestPtr<u8>, HDc, GuestPtr<MetafilePict>) -> HEnhMetafile;
    let metafile = HMetafile::new(pict.metafile as Ptr);
    let get = gdi32::<GetBits>(b"GetMetaFileBitsEx\0")?;
    let (b, n) = filled(|n, at| get.call((metafile, n, at)))?;
    let set = gdi32::<FromWindows>(b"SetWinMetaFileBits\0")?;
    let h = set.call((n, b.start(), HDc::NULL, GuestPtr::of(&mut pict)));
    (!h.is_null()).then_some(h)
}

/// The start of an `ENHMETAHEADER`: its type and size, its bounds, and its frame in
/// 0.01 mm.
#[derive(Clone, Copy)]
struct Header([i32; 10]);

fn pict(h: HEnhMetafile) -> Option<HGlobal> {
    type GetHeader = extern "system" fn(HEnhMetafile, u32, GuestPtr<[i32; 10]>) -> u32;
    type ToWindows = extern "system" fn(HEnhMetafile, u32, GuestPtr<u8>, i32, HDc) -> u32;
    type SetBits = extern "system" fn(u32, GuestPtr<u8>) -> HMetafile;
    const MM_ANISOTROPIC: i32 = 8;
    /// GMEM_MOVEABLE.
    const MOVEABLE: u32 = 2;
    let mut head = Header([0; 10]);
    let size = size_of::<Header>() as u32;
    if gdi32::<GetHeader>(b"GetEnhMetaFileHeader\0")?.call((h, size, GuestPtr::of(&mut head.0))) != size {
        return None;
    }
    let get = gdi32::<ToWindows>(b"GetWinMetaFileBits\0")?;
    let dc = GetDC(Hwnd::NULL);
    let bits = filled(|n, at| get.call((h, n, at, MM_ANISOTROPIC, dc)));
    ReleaseDC(Hwnd::NULL, dc);
    let (b, n) = bits?;
    let metafile = gdi32::<SetBits>(b"SetMetaFileBitsEx\0")?.call((n, b.start()));
    if metafile.is_null() {
        return None;
    }
    let [_, _, _, _, _, _, left, top, right, bottom] = head.0;
    let pict = MetafilePict {
        mapping: MM_ANISOTROPIC,
        width: right.wrapping_sub(left),
        height: bottom.wrapping_sub(top),
        metafile: metafile.raw() as _,
        ..Default::default()
    };
    let block = k::GlobalBlock::with_flags(MOVEABLE, size_of::<MetafilePict>() as u64);
    let locked = block.and_then(|b| {
        let at = k::GlobalLock(HGlobal::from_wide(b.addr()));
        (!at.is_null()).then_some((b, at))
    });
    let Some((block, at)) = locked else {
        delete(metafile);
        return None;
    };
    at.cast::<MetafilePict>().write(pict);
    let h = HGlobal::from_wide(block.into_raw());
    k::GlobalUnlock(h);
    Some(h)
}
