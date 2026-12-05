//! `RECT`: left and top inclusive, right and bottom exclusive.

use nt_types::abi::{self, Plain};

/// A rectangle in device or logical units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    /// `0, 0, w, h`.
    pub const fn sized(w: i32, h: i32) -> Self {
        Self::new(0, 0, w, h)
    }

    /// The same area with left <= right and top <= bottom (FillRect,
    /// InvalidateRect and CreateRectRgn take reversed corners, run r1).
    pub fn normalized(self) -> Self {
        Self::new(
            self.left.min(self.right),
            self.top.min(self.bottom),
            self.left.max(self.right),
            self.top.max(self.bottom),
        )
    }

    pub fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    pub fn width(&self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    pub fn height(&self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }

    /// The common part; an empty answer is [`Rect::default`].
    pub fn intersect(&self, o: &Rect) -> Rect {
        let r =
            Rect::new(self.left.max(o.left), self.top.max(o.top), self.right.min(o.right), self.bottom.min(o.bottom));
        if r.is_empty() { Rect::default() } else { r }
    }

    pub fn offset(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(
            self.left.saturating_add(dx),
            self.top.saturating_add(dy),
            self.right.saturating_add(dx),
            self.bottom.saturating_add(dy),
        )
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    /// The smallest rectangle holding both (an empty one adds nothing).
    pub fn union(&self, o: &Rect) -> Rect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        Rect::new(self.left.min(o.left), self.top.min(o.top), self.right.max(o.right), self.bottom.max(o.bottom))
    }

    /// A guest `RECT` (`nt_types::abi::Rect`'s bytes).
    pub fn from_bytes(b: &[u8; 16]) -> Self {
        Self::from(abi::Rect::read_from(b).expect("16 bytes"))
    }

    pub fn to_bytes(&self) -> [u8; 16] {
        let mut b = [0; 16];
        abi::Rect::from(*self).write_to(&mut b);
        b
    }
}

impl From<abi::Rect> for Rect {
    fn from(r: abi::Rect) -> Self {
        Self::new(r.left, r.top, r.right, r.bottom)
    }
}

impl From<Rect> for abi::Rect {
    fn from(r: Rect) -> Self {
        abi::Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}
