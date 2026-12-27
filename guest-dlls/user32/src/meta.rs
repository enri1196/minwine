//! user32's drawing on a metafile's DC (P11, D1312). gdi32 records what is
//! drawn there, and this DLL draws through the bridge, past it: on such a DC
//! each call that draws or changes the DC goes to gdi32's functions, which
//! record it. gdi32 made the DC, so it is loaded, and it is not imported.

use crate::draw::extent;
use crate::imports as k;
use crate::ptr::{self, GuestFn, GuestPtr};
use nt_types::abi::{Bitmap, BitmapInfoHeader, MetafilePict, Rect};
use nt_types::window::{self as op, cursor as c, gdi_dc as d, gdi_text as t};
use nt_types::{Ptr, SPtr, narrow, wide_s};

const PATCOPY: u32 = 0x00F0_0021;
const SRCAND: u32 = 0x0088_00C6;
const SRCINVERT: u32 = 0x0066_0046;
const WMF_DC: u64 = 0x66;

/// The kind of a GDI handle.
fn kind(h: u64) -> u64 {
    (h >> 16) & 0x7F
}

pub fn is_meta(h: u64) -> bool {
    const EMF_DC: u64 = 0x21;
    matches!(kind(h), EMF_DC | WMF_DC)
}

/// gdi32's function `name` (with its NUL).
fn gdi32<F: ptr::Signature>(name: &[u8]) -> Option<GuestFn<F>> {
    let mut dll = [0u16; 10];
    for (d, c) in dll.iter_mut().zip("gdi32.dll".encode_utf16()) {
        *d = c;
    }
    let m = k::GetModuleHandleW(ptr::addr_of(&mut dll));
    let f = if m == 0 { 0 } else { k::GetProcAddress(m, name.as_ptr() as u64) };
    (f != 0).then(|| GuestFn::new(f))
}

type Color = extern "system" fn(SPtr, u32) -> u32;
type Select = extern "system" fn(SPtr, SPtr) -> SPtr;
type Fill = extern "system" fn(SPtr, i32, i32, i32, i32, u32) -> u32;
type TextOut = extern "system" fn(SPtr, i32, i32, u32, Ptr, Ptr, u32, Ptr) -> u32;
type Stretch = extern "system" fn(SPtr, i32, i32, i32, i32, SPtr, i32, i32, i32, i32, u32) -> u32;

fn v(a: u64) -> i32 {
    a as i32
}

/// The bridge call when it is one of these on a metafile's DC: the value, and
/// no error of its own (gdi32 has set it). `None` for the others.
pub fn call(operation: u32, a: &[u64]) -> Option<(u64, u32)> {
    let at = match operation {
        op::GDI_FILL_RECT | op::GDI_PATBLT | op::GDI_BLT | op::GDI_SELECT => 0,
        op::GDI_TEXT | op::GDI_DC | op::CURSOR => 1,
        _ => return None,
    };
    let hdc = *a.get(at)?;
    if !is_meta(hdc) {
        return None;
    }
    let h = narrow(hdc);
    let r: u64 = match (operation, a[0]) {
        (op::GDI_FILL_RECT, _) => {
            // COLOR_* + 1 stands for the colour's brush.
            let brush = if a[2] <= 31 { crate::draw::GetSysColorBrush(v(a[2]) - 1) } else { a[2] };
            let r = GuestPtr::<Rect>::new(a[1]).read();
            let select = gdi32::<Select>(b"SelectObject\0")?;
            let was = select.call((h, narrow(brush)));
            if wide_s(was) == 0 {
                return Some((0, 0));
            }
            let size = (r.right.wrapping_sub(r.left), r.bottom.wrapping_sub(r.top));
            let ok = gdi32::<Fill>(b"PatBlt\0")?.call((h, r.left, r.top, size.0, size.1, PATCOPY));
            select.call((h, was));
            ok.into()
        }
        (op::GDI_PATBLT, _) => {
            gdi32::<Fill>(b"PatBlt\0")?.call((h, v(a[1]), v(a[2]), v(a[3]), v(a[4]), a[5] as u32)).into()
        }
        (op::GDI_BLT, _) => {
            let size = if a.get(11) == Some(&0) { [a[3], a[4]] } else { [a[8], a[9]] };
            blt(h, [a[1], a[2], a[3], a[4]].map(v), a[5], [v(a[6]), v(a[7]), v(size[0]), v(size[1])], a[10] as u32)?
                .into()
        }
        (op::GDI_SELECT, _) => wide_s(gdi32::<Select>(b"SelectObject\0")?.call((h, narrow(a[1])))),
        (op::GDI_TEXT, t::OUT) => {
            let kerned = if a[4] & t::KERNED != 0 && a[8] == 0 { kerned(hdc, a[6], a[7] as usize) } else { None };
            let dx = kerned.as_ref().map_or(a[8], |b| b.addr());
            let args = (h, v(a[2]), v(a[3]), a[4] as u32, narrow(a[5]), narrow(a[6]), a[7] as u32, narrow(dx));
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
            type Clip = extern "system" fn(SPtr, i32, i32, i32, i32) -> i32;
            gdi32::<Clip>(b"IntersectClipRect\0")?.call((h, v(a[2]), v(a[3]), v(a[4]), v(a[5]))) as u64
        }
        (op::GDI_DC, d::SAVE) => gdi32::<extern "system" fn(SPtr) -> i32>(b"SaveDC\0")?.call((h,)) as u64,
        (op::GDI_DC, d::RESTORE) => {
            gdi32::<extern "system" fn(SPtr, i32) -> u32>(b"RestoreDC\0")?.call((h, v(a[2]))).into()
        }
        (op::GDI_DC, d::POINT) if a[2] == 0 => {
            type Origin = extern "system" fn(SPtr, i32, i32, Ptr) -> u32;
            gdi32::<Origin>(b"SetViewportOrgEx\0")?.call((h, v(a[3]), v(a[4]), narrow(a[5]))).into()
        }
        (op::CURSOR, c::DRAW) => return Some(icon(a)),
        _ => return None,
    };
    Some((r, 0))
}

/// The advances of `n` kerned units at `text`: gdi32 records text without
/// advances as TextOut's, which is not kerned (D1404). Characters drawn as one
/// glyph share its advance by their own widths. ExtTextOut adds
/// SetTextCharacterExtra to each, so it is taken off here.
fn kerned(hdc: u64, text: u64, n: usize) -> Option<k::HeapBlock> {
    use nt_types::window::gdi_ext as x;
    let b = crate::proc::buf(4 * n as u64)?;
    if n == 0 {
        return None;
    }
    extent(hdc, text, n, b.addr());
    let (extra, _) = crate::call_e(op::GDI_DC, &[x::VALUE, hdc, x::VALUE_CHAR_EXTRA, 0, 0]);
    let dx = |j: usize| GuestPtr::<i32>::new(b.addr()).add(j);
    for j in (1..n).rev() {
        dx(j).write(dx(j).read().wrapping_sub(dx(j - 1).read()));
    }
    let own = |j: usize| {
        let half = (0xDC00..0xE000).contains(&GuestPtr::<u16>::new(text).add(j).read());
        if half { 0 } else { i64::from(extent(hdc, text + 2 * j as u64, 1, 0).max(0)) }
    };
    let mut start = 0;
    while start < n {
        let end = (start + 1..n).find(|&j| dx(j).read() != 0).unwrap_or(n);
        let whole = i64::from(dx(start).read());
        let sum: i64 = if end - start > 1 { (start..end).map(own).sum() } else { 0 };
        if sum > 0 {
            let (mut to, mut at) = (0, 0);
            for j in start..end {
                to += own(j);
                let next = (whole * to + sum / 2).div_euclid(sum);
                dx(j).write((next - at) as i32);
                at = next;
            }
        }
        start = end;
    }
    for j in 0..n {
        dx(j).write(dx(j).read().wrapping_sub(extra as i32));
    }
    Some(b)
}

fn blt(h: SPtr, to: [i32; 4], src: u64, from: [i32; 4], rop: u32) -> Option<u32> {
    let f = gdi32::<Stretch>(b"StretchBlt\0")?;
    Some(f.call((h, to[0], to[1], to[2], to[3], narrow(src), from[0], from[1], from[2], from[3], rop)))
}

/// A 32-bit bitmap in a DC of its own.
struct Canvas {
    hdc: u64,
    bitmap: u64,
    bits: u64,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Option<Canvas> {
        type Section = extern "system" fn(SPtr, Ptr, u32, Ptr, SPtr, u32) -> SPtr;
        let mut info = BitmapInfoHeader {
            size: size_of::<BitmapInfoHeader>() as u32,
            width: w,
            height: -h,
            planes: 1,
            bit_count: 32,
            ..Default::default()
        };
        let mut bits: Ptr = narrow(0);
        let info = narrow(ptr::addr_of(&mut info));
        let section = gdi32::<Section>(b"CreateDIBSection\0")?;
        let bitmap = wide_s(section.call((narrow(0), info, 0, narrow(ptr::addr_of(&mut bits)), narrow(0), 0)));
        let hdc = crate::call_e(op::GDI_CREATE_DC, &[0]).0;
        let c = Canvas { hdc, bitmap, bits: nt_types::wide(bits) };
        let ok = bitmap != 0 && hdc != 0;
        (ok && gdi32::<Select>(b"SelectObject\0")?.call((narrow(hdc), narrow(bitmap))) != narrow(0)).then_some(c)
    }

    fn pixels(&self, n: usize) -> impl Iterator<Item = GuestPtr<u32>> {
        let p = GuestPtr::<u32>::new(self.bits);
        (0..n).map(move |i| p.add(i))
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        type Delete = extern "system" fn(SPtr) -> u32;
        for (name, h) in [(&b"DeleteDC\0"[..], self.hdc), (b"DeleteObject\0", self.bitmap)] {
            if let Some(f) = gdi32::<Delete>(name).filter(|_| h != 0) {
                f.call((narrow(h),));
            }
        }
    }
}

/// The size of an icon's image.
fn icon_size(icon: u64) -> Option<(i32, i32)> {
    /// ICONINFO: a BOOL, the hot spot, and the two bitmaps.
    const BITMAPS: u64 = if cfg!(target_pointer_width = "64") { 16 } else { 12 };
    let mut info = [0u64; 4];
    let at = ptr::addr_of(&mut info);
    if crate::call_e(op::CURSOR, &[c::INFO, icon, at]).0 == 0 {
        return None;
    }
    let of = |n: u64| ptr::read_ptr(at + BITMAPS + n * size_of::<Ptr>() as u64);
    let (mask, color) = (of(0), of(1));
    let mut b = Bitmap::default();
    let which = if color != 0 { color } else { mask };
    let n = crate::call_e(op::GDI_OBJECT, &[which, size_of::<Bitmap>() as u64, ptr::addr_of(&mut b), 0]).0;
    for h in [mask, color].into_iter().filter(|&h| h != 0) {
        crate::call_e(op::GDI_DELETE, &[h, 0]);
    }
    // A mask by itself is two images high.
    (n != 0).then_some((b.width, if color != 0 { b.height } else { b.height / 2 }))
}

/// `[DRAW, hdc, x, y, icon, cx, cy, flags]`: the icon as it draws on black
/// and on white says what it leaves of what is under it: all or nothing goes
/// into two copies, SRCAND and SRCINVERT, and what is between them into an
/// AlphaBlend, which a Windows metafile does not have.
fn icon(a: &[u64]) -> (u64, u32) {
    type Blend = extern "system" fn(SPtr, i32, i32, i32, i32, SPtr, i32, i32, i32, i32, u32) -> u32;
    /// AC_SRC_OVER, a constant alpha of 255 and AC_SRC_ALPHA.
    const OVER: u32 = 0x01FF_0000;
    const WHITE: u32 = 0xFF_FFFF;
    const NOT_ENOUGH_MEMORY: u32 = 8;
    let (h, icon) = (narrow(a[1]), a[4]);
    let Some((w, high)) = icon_size(icon) else { return (0, 1402) };
    let (Some(black), Some(white)) = (Canvas::new(w, high), Canvas::new(w, high)) else {
        return (0, NOT_ENOUGH_MEMORY);
    };
    let n = w as usize * high as usize;
    white.pixels(n).for_each(|p| p.write(WHITE));
    for canvas in [&black, &white] {
        let (v, e) = crate::call_e(op::CURSOR, &[c::DRAW, canvas.hdc, 0, 0, icon, 0, 0, a[7]]);
        if v == 0 {
            return (0, e);
        }
    }
    // How opaque each pixel is: by how much white comes through.
    let clear = |b: u32, w: u32| {
        let of = |v: u32| [0, 8, 16].map(|s| (v >> s & 0xFF) as i32);
        let (b, w) = (of(b), of(w));
        (0..3).map(|i| (w[i] - b[i]).abs()).max().unwrap_or(0) as u32
    };
    let both = || black.pixels(n).zip(white.pixels(n));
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
            .map(|f| f.call((h, to[0], to[1], to[2], to[3], narrow(black.hdc), 0, 0, w, high, OVER)))
    } else {
        blt(h, to, white.hdc, from, SRCAND)
            .and_then(|r| if r == 0 { None } else { blt(h, to, black.hdc, from, SRCINVERT) })
    };
    (ok.unwrap_or(0).into(), 0)
}

// ------------------------------------------------------------ on the clipboard

/// The clipboard's formats for metafiles; both are gdi32's handles, the first
/// one's in a global block (D1414).
pub const CF_METAFILEPICT: u32 = 3;
pub const CF_ENHMETAFILE: u32 = 14;

type GetBits = extern "system" fn(SPtr, u32, Ptr) -> u32;
type SetBits = extern "system" fn(u32, Ptr) -> SPtr;
type Delete = extern "system" fn(SPtr) -> u32;

/// The metafile in a `CF_METAFILEPICT` block.
fn pict_of(h: u64) -> Option<MetafilePict> {
    let p = k::GlobalLock(h);
    if p == 0 {
        return None;
    }
    let whole = k::GlobalSize(h) >= size_of::<MetafilePict>() as u64;
    let pict = whole.then(|| GuestPtr::<MetafilePict>::new(p).read());
    k::GlobalUnlock(h);
    pict
}

/// Free the metafile `h` that the clipboard had as `format`.
pub fn free(format: u32, h: u64) {
    let (name, mf): (&[u8], _) = if format == CF_ENHMETAFILE {
        (b"DeleteEnhMetaFile\0", narrow(h))
    } else {
        let mf = pict_of(h).map_or(0, |p| p.metafile);
        drop(k::GlobalBlock::from_raw(h));
        (b"DeleteMetaFile\0", mf)
    };
    if mf != 0
        && let Some(f) = gdi32::<Delete>(name)
    {
        f.call((mf,));
    }
}

/// What `get` puts into a buffer, which says how much it is without one.
fn filled(get: impl Fn(u32, Ptr) -> u32) -> Option<(k::HeapBlock, u32)> {
    let n = get(0, 0);
    let b = crate::proc::buf(n.into()).filter(|_| n != 0)?;
    (get(n, narrow(b.addr())) == n).then_some((b, n))
}

/// The metafile `source` in the other of the two formats, `to`.
pub fn converted(to: u32, source: u64) -> Option<u64> {
    if to == CF_ENHMETAFILE {
        type FromWindows = extern "system" fn(u32, Ptr, SPtr, Ptr) -> SPtr;
        let mut pict = pict_of(source)?;
        let get = gdi32::<GetBits>(b"GetMetaFileBitsEx\0")?;
        let (b, n) = filled(|n, at| get.call((pict.metafile, n, at)))?;
        let set = gdi32::<FromWindows>(b"SetWinMetaFileBits\0")?;
        let h = set.call((n, narrow(b.addr()), 0, narrow(ptr::addr_of(&mut pict))));
        return Some(wide_s(h)).filter(|&h| h != 0);
    }
    type ToWindows = extern "system" fn(SPtr, u32, Ptr, i32, SPtr) -> u32;
    const MM_ANISOTROPIC: i32 = 8;
    // An ENHMETAHEADER up to its frame, in 0.01 mm.
    let mut head = [0i32; 10];
    let size = size_of_val(&head) as u32;
    let get = gdi32::<GetBits>(b"GetEnhMetaFileHeader\0")?;
    if get.call((narrow(source), size, narrow(ptr::addr_of(&mut head)))) != size {
        return None;
    }
    let get = gdi32::<ToWindows>(b"GetWinMetaFileBits\0")?;
    let dc = crate::GetDC(0);
    let bits = filled(|n, at| get.call((narrow(source), n, at, MM_ANISOTROPIC, narrow(dc))));
    crate::ReleaseDC(0, narrow(dc));
    let (b, n) = bits?;
    let mf = gdi32::<SetBits>(b"SetMetaFileBitsEx\0")?.call((n, narrow(b.addr())));
    if wide_s(mf) == 0 {
        return None;
    }
    let [left, top, right, bottom] = [head[6], head[7], head[8], head[9]];
    let (width, height) = (right.wrapping_sub(left), bottom.wrapping_sub(top));
    let pict = MetafilePict { mapping: MM_ANISOTROPIC, width, height, metafile: mf, ..Default::default() };
    let block = k::GlobalBlock::with_flags(2, size_of::<MetafilePict>() as u64);
    let p = block.as_ref().map_or(0, |b| k::GlobalLock(b.addr()));
    let Some(block) = block.filter(|_| p != 0) else {
        gdi32::<Delete>(b"DeleteMetaFile\0")?.call((mf,));
        return None;
    };
    GuestPtr::<MetafilePict>::new(p).write(pict);
    k::GlobalUnlock(block.addr());
    Some(block.into_raw())
}
