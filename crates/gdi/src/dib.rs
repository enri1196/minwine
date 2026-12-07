//! `BITMAPINFO`: reading it from guest memory and Windows' rules for DIB
//! sections and DIB transfers (runs r1 and r2, dib-* and setdibits-*).

use crate::format::{DEFAULT_PALETTE, Layout, MASKS_555, Pixel, dib_stride};
use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::abi::{BitmapInfoHeader, Plain};

pub const BI_RGB: u32 = 0;
pub const BI_RLE8: u32 = 1;
pub const BI_BITFIELDS: u32 = 3;
pub const BI_JPEG: u32 = 4;
pub const BI_PNG: u32 = 5;
pub const DIB_RGB_COLORS: u32 = 0;
pub const DIB_PAL_COLORS: u32 = 1;

/// The largest DIB this subset makes: 2 GiB less one (run r1: 4096 x 4096
/// x 32 bpp works; 65536 x 65536 fails without an error code).
pub const MAX_BYTES: u64 = 0x7FFF_FFFF;

/// A `BITMAPINFOHEADER` and what follows it, as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub size: u32,
    pub width: i32,
    pub height: i32,
    pub planes: u16,
    pub bpp: u16,
    pub compression: u32,
    pub size_image: u32,
    pub xppm: i32,
    pub yppm: i32,
    pub clr_used: u32,
    pub clr_important: u32,
    /// The BI_BITFIELDS masks: in the header from 52 bytes on, else the
    /// three DWORDs after it (run r1, v5-bf32 and bf16-565).
    pub masks: [u32; 3],
    /// Up to 256 DWORDs after the header (or after the masks): RGBQUADs,
    /// or pairs of WORD palette indices for DIB_PAL_COLORS.
    pub table: Vec<u32>,
}

/// Why a header was refused, and the error code Windows sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// No error code (run r1: most bad headers leave GetLastError 0).
    Silent,
    /// ERROR_INVALID_PARAMETER.
    Param,
    /// ERROR_INVALID_PARAMETER, and CreateDIBSection leaves `*ppvBits`
    /// alone (run r1, dib-jpeg).
    ParamUntouched,
    /// The header or table is not readable.
    Fault,
}

impl Info {
    /// Read a BITMAPINFO at `addr`; `None` if the header size is below 40
    /// (a BITMAPCOREHEADER is not in the subset: run r1, dib-hdr-12, fails
    /// without an error code).
    pub fn read(mem: &dyn GuestMemory, addr: u64) -> Result<Info, Refused> {
        if addr == 0 {
            return Err(Refused::Silent);
        }
        let size = mem.read_u32(addr).map_err(|_| Refused::Fault)?;
        if size < BitmapInfoHeader::SIZE as u32 {
            return Err(Refused::Silent);
        }
        // The whole header, up to a BITMAPV5HEADER's 124 bytes, is read at
        // once: an unreadable tail is a fault too.
        let n = size.min(124) as usize;
        let h = mem.read_vec(addr, n).map_err(|_| Refused::Fault)?;
        let head = BitmapInfoHeader::read_from(&h).expect("40 bytes or more were read");
        let mut info = Info {
            size,
            width: head.width,
            height: head.height,
            planes: head.planes,
            bpp: head.bit_count,
            compression: head.compression,
            size_image: head.size_image,
            xppm: head.x_pels_per_meter,
            yppm: head.y_pels_per_meter,
            clr_used: head.clr_used,
            clr_important: head.clr_important,
            ..Info::default()
        };
        let mut after = addr.checked_add(u64::from(size)).ok_or(Refused::Fault)?;
        if info.compression == BI_BITFIELDS {
            // A V4 or V5 header's masks (`bV4RedMask` on) follow the
            // BITMAPINFOHEADER's fields.
            let in_header = h.get(BitmapInfoHeader::SIZE..).and_then(<[u32; 3]>::read_from);
            if let Some(masks) = in_header {
                info.masks = masks;
            } else {
                let masks = GuestPtr::<[u32; 3]>::new(after);
                info.masks = mem.read_pod(masks).map_err(|_| Refused::Fault)?;
                after += <[u32; 3]>::SIZE as u64;
            }
        }
        if info.bpp <= 8 && info.bpp > 0 {
            let n = info.colors() as usize;
            let t = mem.read_vec(after, n * 4).map_err(|_| Refused::Fault)?;
            info.table = t.as_chunks::<4>().0.iter().map(|&c| u32::from_le_bytes(c)).collect();
        }
        Ok(info)
    }

    /// The colour table's entries: biClrUsed, or all of them when it is 0
    /// or too large (run r1, dib-used-300).
    pub fn colors(&self) -> u32 {
        let full = 1u32 << self.bpp.min(8);
        if self.clr_used == 0 || self.clr_used > full { full } else { self.clr_used }
    }

    /// The pixel format, with DIB_PAL_COLORS indices resolved through
    /// `palette` (a DC's: the default palette in this subset).
    pub fn pixel(&self, usage: u32, palette: &[u32]) -> Pixel {
        match (self.bpp, self.compression) {
            (1 | 4 | 8, _) => {
                let full = 1usize << self.bpp;
                let mut table = vec![0u32; full];
                for (i, slot) in table.iter_mut().enumerate().take(self.colors() as usize) {
                    *slot = if usage == DIB_PAL_COLORS {
                        // Two WORD indices per DWORD.
                        let w = self.table.get(i / 2).copied().unwrap_or(0);
                        let idx = if i % 2 == 0 { w & 0xFFFF } else { w >> 16 } as usize;
                        palette.get(idx).copied().unwrap_or(0)
                    } else {
                        self.table.get(i).copied().unwrap_or(0) & 0xFFFFFF
                    };
                }
                Pixel::Indexed { bpp: self.bpp as u8, table }
            }
            (16, BI_BITFIELDS) => Pixel::masks(16, self.masks),
            (16, _) => Pixel::masks(16, MASKS_555),
            (24, _) => Pixel::Rgb24,
            (32, BI_BITFIELDS) => Pixel::masks(32, self.masks),
            _ => Pixel::Rgb32,
        }
    }

    /// The layout of its bits, if the sizes are sane.
    pub fn layout(&self) -> Option<Layout> {
        if self.width <= 0 || self.height == 0 || self.height == i32::MIN {
            return None;
        }
        let height = self.height.unsigned_abs();
        let stride = dib_stride(self.width as u32, u32::from(self.bpp))?;
        let l = Layout { width: self.width as u32, height, stride, top_down: self.height < 0 };
        (l.size() <= MAX_BYTES).then_some(l)
    }

    /// Checks shared by every use: depth, planes, compression and masks.
    fn check_format(&self) -> Result<(), Refused> {
        if matches!(self.compression, BI_JPEG | BI_PNG) {
            return Err(Refused::ParamUntouched);
        }
        if self.planes != 1 {
            return Err(if self.planes == 0 { Refused::Silent } else { Refused::Param });
        }
        if !matches!(self.bpp, 1 | 4 | 8 | 16 | 24 | 32) {
            return Err(Refused::Silent);
        }
        match self.compression {
            BI_RGB => Ok(()),
            BI_BITFIELDS if matches!(self.bpp, 16 | 32) => {
                if self.masks == [0; 3] {
                    Err(Refused::Param)
                } else {
                    Ok(())
                }
            }
            BI_JPEG | BI_PNG => Err(Refused::ParamUntouched),
            _ => Err(Refused::Silent),
        }
    }
}

/// A DIB section's format, layout and what GetObject reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub layout: Layout,
    pub pixel: Pixel,
    /// The BITMAPINFOHEADER GetObject returns: 40 bytes, positive height
    /// (run r1, dib-object-rgb-1td hh=3), 16 bpp BI_RGB as BI_BITFIELDS
    /// 5-5-5 (dib-object-rgb-16), the full table size in biClrUsed.
    pub header: BitmapInfoHeader,
    pub masks: [u32; 3],
    /// V4 and V5 headers succeed but leave ERROR_INVALID_PARAMETER as the
    /// last error (run r1, dib-v4-565, dib-v5-32).
    pub sets_param_error: bool,
    /// The file mapping and offset the bits are in (`hSection`, `dwOffset`;
    /// D744 §9), which GetObject's DIBSECTION reports; 0 and 0 for bits
    /// gdi32 allocated.
    pub file: (u64, u32),
}

/// CreateDIBSection's rules. `palette` is the DC's for DIB_PAL_COLORS;
/// `None` when there is no DC (ERROR_INVALID_PARAMETER, dib-pal-colors-nodc).
pub fn section(info: &Info, usage: u32, palette: Option<&[u32]>) -> Result<Section, Refused> {
    if usage > DIB_PAL_COLORS {
        return Err(Refused::Param);
    }
    info.check_format()?;
    if usage == DIB_PAL_COLORS && palette.is_none() {
        return Err(Refused::Param);
    }
    let layout = info.layout().ok_or(Refused::Silent)?;
    let pixel = info.pixel(usage, palette.unwrap_or(&DEFAULT_PALETTE));
    let (compression, masks) = match (&pixel, info.bpp) {
        (Pixel::Masks { r, g, b, .. }, _) => (BI_BITFIELDS, [*r, *g, *b]),
        (Pixel::Rgb32, 32) if info.compression == BI_BITFIELDS => (BI_BITFIELDS, info.masks),
        _ => (BI_RGB, [0; 3]),
    };
    let used = if info.bpp <= 8 { 1u32 << info.bpp } else { 0 };
    let header = BitmapInfoHeader {
        size: BitmapInfoHeader::SIZE as u32,
        width: layout.width as i32,
        height: layout.height as i32,
        planes: 1,
        bit_count: info.bpp,
        compression,
        size_image: layout.size() as u32,
        x_pels_per_meter: info.xppm,
        y_pels_per_meter: info.yppm,
        clr_used: used,
        clr_important: used,
    };
    Ok(Section { layout, pixel, header, masks, sets_param_error: info.size >= 108, file: (0, 0) })
}

/// The rules of SetDIBitsToDevice and StretchDIBits for their source
/// (run r1: a 39-byte header, NULL bits or NULL info make 0 without an
/// error code; usage 7 too).
pub fn transfer(info: &Info, usage: u32, palette: &[u32]) -> Option<(Layout, Pixel)> {
    if usage > DIB_PAL_COLORS || info.check_format().is_err() {
        return None;
    }
    Some((info.layout()?, info.pixel(usage, palette)))
}
