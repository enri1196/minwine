//! Windows' DPI and display model for minwine (M9 Task 25, D339 to D343).
//!
//! - [`dpi`]: awareness contexts (their values, validity, the manifest
//!   rules and the process setters), `MulDiv` and the one scaling rule;
//! - [`metrics`]: `GetSystemMetrics(ForDpi)`, `AdjustWindowRectEx(ForDpi)`,
//!   the non-client metrics and the default window procedure's frame;
//! - [`topology`]: monitors from the compositor's outputs, their stable
//!   identity, the synthetic virtual desktop in each coordinate view, the
//!   conversions between views and emulated display modes.
//!
//! Every rule is a native observation (`m9_dpi_probe` runs r1 to r3) or a
//! decision; nothing here talks to SDL or guest memory.

use nt_types::abi::{self, Plain};

pub mod dpi;
pub mod edid;
pub mod metrics;
pub mod topology;

/// A rectangle: left, top, right, bottom (exclusive), as Windows' RECT.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }
    pub const fn sized(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { left: x, top: y, right: x.saturating_add(w), bottom: y.saturating_add(h) }
    }
    pub fn width(&self) -> i32 {
        self.right.saturating_sub(self.left)
    }
    pub fn height(&self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }
    pub fn is_empty(&self) -> bool {
        self.width() <= 0 || self.height() <= 0
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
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
    /// The area shared with `o` (0 when they do not overlap).
    pub fn overlap(&self, o: &Rect) -> i64 {
        let i = self.intersect(o);
        i64::from(i.width().max(0)) * i64::from(i.height().max(0))
    }
    /// RECT's bytes (`nt_types::abi::Rect`).
    pub fn to_bytes(&self) -> [u8; 16] {
        let mut b = [0u8; 16];
        self.to_abi().write_to(&mut b);
        b
    }
    pub fn from_bytes(b: &[u8; 16]) -> Rect {
        let r = abi::Rect::read_from(b).expect("16 bytes");
        Rect::new(r.left, r.top, r.right, r.bottom)
    }
    /// The `RECT`.
    pub fn to_abi(&self) -> abi::Rect {
        abi::Rect { left: self.left, top: self.top, right: self.right, bottom: self.bottom }
    }
}
