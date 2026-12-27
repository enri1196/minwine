//! The buffered animation's buffers (D437, D438), and the handles by which the
//! program knows the live ones.

use controls::theme::{AnimationBuffer, Format, Rect};
use guest_common::sync::SpinLock;
use nt_types::abi;

use crate::handle::{HAnimationBuffer, HBitmap, HDc, HGdiObj, Handle, SavedDc};
use crate::imports as im;
use crate::ptr::GuestPtr;

/// A `BLENDFUNCTION` in the one word that gdi32 takes it in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Blend(u32);

/// What `BP_PAINTPARAMS` says of the final copy (D438).
#[derive(Clone, Copy, Debug, Default)]
pub struct Paint {
    /// The part of the target that stays as it is.
    pub exclude: Option<Rect>,
    /// How the buffer is blended with the target; `None` copies it.
    pub blend: Option<Blend>,
}

/// A buffer: a memory device context in the target's coordinates over a bitmap
/// of the target rectangle's size. Dropping it frees both.
pub struct Buffer {
    dc: HDc,
    bitmap: HBitmap,
    /// The bitmap that the device context was made with.
    first: HGdiObj,
    target: HDc,
    rect: Rect,
    paint: Paint,
}

impl Buffer {
    /// `None` without memory, or for a target that is no device context.
    pub fn new(target: HDc, shape: &AnimationBuffer, paint: Paint) -> Option<Buffer> {
        let dc = im::CreateCompatibleDC(target);
        if dc.is_null() {
            return None;
        }
        let bitmap = bitmap(target, shape);
        if bitmap.is_null() {
            im::DeleteDC(dc);
            return None;
        }
        let first = im::SelectObject(dc, bitmap.into());
        let rect = shape.target;
        // The target rectangle's top-left is the buffer's (0, 0).
        im::SetViewportOrgEx(dc, rect.l.wrapping_neg(), rect.t.wrapping_neg(), GuestPtr::null());
        Some(Buffer { dc, bitmap, first, target, rect, paint })
    }

    /// The device context that the program draws the final state into.
    pub fn dc(&self) -> HDc {
        self.dc
    }

    /// Copy the buffer to the target, as the paint parameters say.
    pub fn show(&self) {
        let Rect { l, t, .. } = self.rect;
        let (w, h) = (self.rect.width(), self.rect.height());
        let _saved = SavedDc::save(self.target);
        if let Some(ex) = self.paint.exclude {
            im::ExcludeClipRect(self.target, ex.l, ex.t, ex.r, ex.b);
        }
        match self.paint.blend {
            None => im::BitBlt(self.target, l, t, w, h, self.dc, l, t, SRCCOPY),
            Some(blend) => im::GdiAlphaBlend(self.target, l, t, w, h, self.dc, l, t, w, h, blend),
        };
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        im::SelectObject(self.dc, self.first);
        im::DeleteObject(self.bitmap.into());
        im::DeleteDC(self.dc);
    }
}

const SRCCOPY: u32 = 0x00CC_0020;

/// The buffer's bitmap; NULL when it cannot be made.
fn bitmap(target: HDc, shape: &AnimationBuffer) -> HBitmap {
    let (w, h) = (shape.width, shape.height);
    let (height, bit_count) = match shape.format {
        Format::Compatible => return im::CreateCompatibleBitmap(target, w, h),
        Format::Dib => (h, 32),
        Format::TopDownDib => (-h, 32),
        Format::TopDownMonoDib => (-h, 1),
    };
    // Two palette entries, black and white, for 1 bit.
    let mut info = abi::BitmapInfo2 {
        header: abi::BitmapInfoHeader {
            size: size_of::<abi::BitmapInfoHeader>() as u32,
            width: w,
            height,
            planes: 1,
            bit_count,
            ..Default::default()
        },
        colors: [0, 0x00FF_FFFF],
    };
    let mut bits = GuestPtr::<u8>::null();
    im::CreateDIBSection(target, GuestPtr::of(&mut info), 0, GuestPtr::of(&mut bits), Handle::NULL, 0)
}

// ------------------------------------------------------------ the live buffers

/// How many buffers can be live (D437).
const PLACES: usize = 64;

/// The live buffers, each at its place with the handle that was given out for
/// it.
struct Live {
    places: [Option<(HAnimationBuffer, Buffer)>; PLACES],
    /// How many handles were given out.
    given: u32,
}

static LIVE: SpinLock<Live> = SpinLock::new(Live { places: [const { None }; PLACES], given: 0 });

impl HAnimationBuffer {
    /// The `number`th handle, for `place`: 24 bits and 8, which a 32-bit
    /// program's handle holds too. A stale one names no newer buffer until the
    /// numbers begin again.
    fn numbered(number: u32, place: usize) -> HAnimationBuffer {
        HAnimationBuffer::from_wide(u64::from(number << 8 | (place as u32 + 1)))
    }
}

/// Make `buffer` live; back it comes when all places are taken.
pub fn keep(buffer: Buffer) -> Result<HAnimationBuffer, Buffer> {
    let mut live = LIVE.lock();
    let Some(place) = live.places.iter().position(Option::is_none) else { return Err(buffer) };
    live.given = live.given.wrapping_add(1);
    let handle = HAnimationBuffer::numbered(live.given, place);
    live.places[place] = Some((handle, buffer));
    Ok(handle)
}

/// Take the buffer of `handle` out: one thread gets it, and no handle names it
/// any more. `None` for a handle that is not live.
pub fn take(handle: HAnimationBuffer) -> Option<Buffer> {
    let mut live = LIVE.lock();
    let place = live.places.iter_mut().find(|p| p.as_ref().is_some_and(|(h, _)| *h == handle))?;
    place.take().map(|(_, buffer)| buffer)
}
