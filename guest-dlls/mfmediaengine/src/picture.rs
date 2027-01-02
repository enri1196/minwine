//! A picture into a Direct3D 11 texture of the program's, through its device:
//! the pixels are in memory, and `UpdateSubresource` uploads them.

use alloc::vec::Vec;

use guest_common::com::{
    Com, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, IMFMediaBuffer, IUnknown, Texture2dDesc,
};
use guest_common::object::{Answer, OK};
use guest_common::ptr::{self, GuestSlice};
use mfcore::engine::{self as rules, Area, Between};
use mfcore::hr;

use crate::GuestPtr;
use crate::base::{self, Note, note};
use crate::imports::ProcessHeap;
use crate::playback::Picture;

/// A media buffer's bytes, while this is there.
pub struct Locked<'a> {
    buffer: &'a Com<IMFMediaBuffer>,
    data: GuestPtr<u8>,
}

impl Locked<'_> {
    pub fn new(buffer: &Com<IMFMediaBuffer>) -> Result<Locked<'_>, u32> {
        let mut data = GuestPtr::null();
        guest_common::object::check(buffer.ptr().lock(GuestPtr::of(&mut data), GuestPtr::null(), GuestPtr::null()))?;
        Ok(Locked { buffer, data })
    }

    pub fn data(&self) -> GuestPtr<u8> {
        self.data
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        self.buffer.ptr().unlock();
    }
}

pub type Pixels = Vec<u32, ProcessHeap>;

/// How `TransferVideoFrame` was asked to do it.
pub struct Way {
    /// Left, top, width and height of the part to show, in its pixels.
    pub source: [f64; 4],
    pub target: Option<[i32; 4]>,
    /// Blue, green, red, alpha.
    pub border: [u8; 4],
}

/// Room for `n` elements, zero.
fn room<T: Clone + Default>(to: &mut Vec<T, ProcessHeap>, n: usize) -> Result<(), u32> {
    if to.len() < n {
        to.try_reserve(n - to.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
        to.resize(n, T::default());
    }
    Ok(())
}

/// Two rows of a picture, each read once while it is needed.
struct Rows {
    from: GuestPtr<u32>,
    width: usize,
    kept: [(u32, Pixels); 2],
}

impl Rows {
    fn new(from: GuestPtr<u32>, width: usize) -> Result<Rows, u32> {
        let row = || {
            let mut row = Vec::new_in(ProcessHeap::new());
            room(&mut row, width).map(|()| (u32::MAX, row))
        };
        Ok(Rows { from, width, kept: [row()?, row()?] })
    }

    /// The rows `y` and `next`, which is the one after it or the same.
    fn get(&mut self, y: u32, next: u32) -> (&[u32], &[u32]) {
        if self.kept[1].0 == y && self.kept[0].0 != y {
            self.kept.swap(0, 1);
        }
        for (i, y) in [y, next].into_iter().enumerate() {
            let (at, row) = &mut self.kept[i];
            if *at != y {
                GuestSlice::new(self.from.add(y as usize * self.width), self.width).read_into(row);
                *at = y;
            }
        }
        (&self.kept[0].1, &self.kept[1].1)
    }
}

/// Draw `picture` into `target` of a surface, whose pixels are `to`, and the
/// border around it.
fn draw(
    picture: &Picture,
    from: GuestPtr<u32>,
    way: &Way,
    target: Area,
    blue_first: bool,
    to: &mut Pixels,
    pixel: (u32, u32),
) -> Result<(), u32> {
    let [left, top, width, height] = way.source;
    // A pixel's shape counts where its picture keeps its proportions.
    let wide = width * f64::from(pixel.0.max(1)) / f64::from(pixel.1.max(1));
    let inner = rules::fit(wide, height, Area { x: 0, y: 0, ..target });
    let row = target.w as usize;
    room(to, row * target.h as usize)?;
    let mut border = [u32::from_le_bytes(way.border)];
    if !blue_first {
        rules::swap_red_and_blue(&mut border);
    }
    let mut across: Vec<Between, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    room(&mut across, inner.w as usize)?;
    for (i, x) in across.iter_mut().enumerate() {
        *x = rules::between(i as u32, inner.w, left, width, picture.width);
    }
    let same = across.iter().enumerate().all(|(i, x)| x.part == 0 && x.at as usize == across[0].at as usize + i);
    let mut rows = Rows::new(from, picture.width as usize)?;
    for (y, out) in to.chunks_exact_mut(row).take(target.h as usize).enumerate() {
        let inside = (y as u32).checked_sub(inner.y).filter(|&y| y < inner.h);
        let Some(y) = inside else {
            out.fill(border[0]);
            continue;
        };
        let (x, end) = (inner.x as usize, (inner.x + inner.w) as usize);
        out[..x].fill(border[0]);
        out[end..].fill(border[0]);
        let out = &mut out[x..end];
        let down = rules::between(y, inner.h, top, height, picture.height);
        let (a, b) = rows.get(down.at, (down.at + u32::from(down.part > 0)).min(picture.height - 1));
        if same && down.part == 0 {
            let first = across[0].at as usize;
            out.copy_from_slice(&a[first..first + out.len()]);
        } else {
            rules::scale_row(a, b, down.part, &across, out);
        }
        if !blue_first {
            rules::swap_red_and_blue(out);
        }
    }
    Ok(())
}

/// Copy `picture` to the surface `to`. `spare` is memory that is kept from one
/// picture to the next.
pub fn transfer(picture: &Picture, pixel: (u32, u32), to: GuestPtr<IUnknown>, way: &Way, spare: &mut Pixels) -> Answer {
    let Ok(texture) = to.query::<ID3D11Texture2D>() else {
        note(Note::NotATexture, &[b"mfmediaengine: limit TransferVideoFrame to a surface that is no ID3D11Texture2D (a WIC bitmap, a Direct3D 9 surface) is not built (D1660); E_NOTIMPL"]);
        return Err(hr::E_NOTIMPL);
    };
    let t = texture.ptr();
    let mut desc = Texture2dDesc::default();
    t.get_desc(GuestPtr::of(&mut desc));
    let Some(blue_first) = rules::blue_first(desc.format) else {
        if base::first(Note::TextureFormat) {
            let format = desc.format;
            base::say(format_args!(
                "limit TransferVideoFrame to a texture of DXGI format {format} is not built, only to B8G8R8A8, B8G8R8X8 and R8G8B8A8 (D1660); MF_E_INVALIDMEDIATYPE"
            ));
        }
        return Err(hr::MF_E_INVALIDMEDIATYPE);
    };
    // D3D11_USAGE_DEFAULT and _STAGING take an update; the others do not.
    if !matches!(desc.usage, 0 | 3) || desc.sample_count != 1 {
        note(Note::TextureUse, &[b"mfmediaengine: limit TransferVideoFrame to an immutable, dynamic or multisampled texture is not built (D1660); E_INVALIDARG"]);
        return Err(hr::E_INVALIDARG);
    }
    let whole = Area { x: 0, y: 0, w: desc.width, h: desc.height };
    let target = match way.target {
        None => whole,
        Some(r) => Area::of_rect(r, desc.width, desc.height).ok_or_else(|| {
            if base::first(Note::BadArea) {
                let (w, h) = (desc.width, desc.height);
                base::say(format_args!("TransferVideoFrame to {r:?} of a texture of {w}x{h}: E_INVALIDARG (D1660)"));
            }
            hr::E_INVALIDARG
        })?,
    };
    let locked = Locked::new(&picture.pixels)?;
    let from = locked.data().cast::<u32>();
    let own = [0.0, 0.0, f64::from(picture.width), f64::from(picture.height)];
    let as_it_is = blue_first
        && way.source == own
        && pixel.0 == pixel.1
        && (target.w, target.h) == (picture.width, picture.height);
    let data = if as_it_is {
        from.cast()
    } else {
        draw(picture, from, way, target, blue_first, spare, pixel)?;
        ptr::start_of(spare.as_slice()).cast()
    };
    let device = given(|out: GuestPtr<GuestPtr<ID3D11Device>>| t.base().base().get_device(out))?;
    let context = given(|out: GuestPtr<GuestPtr<ID3D11DeviceContext>>| device.ptr().get_immediate_context(out))?;
    let mut region = [target.x, target.y, 0, target.x + target.w, target.y + target.h, 1];
    context.ptr().update_subresource(t.base(), 0, GuestPtr::of(&mut region), data, target.w * 4, 0);
    OK
}

/// What a method without a result gives.
fn given<I: guest_common::com::Interface>(f: impl FnOnce(GuestPtr<GuestPtr<I>>)) -> Result<Com<I>, u32> {
    let mut out = GuestPtr::null();
    f(GuestPtr::of(&mut out));
    Com::from_raw(out).ok_or(hr::E_FAIL)
}
