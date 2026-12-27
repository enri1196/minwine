//! A DC's coordinate spaces (D438): world space through the world
//! transform (GM_ADVANCED) to page space, then the window-to-viewport
//! mapping to device space, as Learn's "Coordinate Spaces and
//! Transformations" describes them:
//!
//! ```text
//! page   = world transform (logical)
//! device = (page - window origin) * viewport extent / window extent + viewport origin
//! ```
//!
//! Device coordinates are the DC's own (a window DC's are its client
//! coordinates). Results are rounded to the nearest unit, halves away from
//! zero.

/// SetMapMode's modes.
pub const MM_TEXT: i32 = 1;
pub const MM_LOMETRIC: i32 = 2;
pub const MM_HIMETRIC: i32 = 3;
pub const MM_LOENGLISH: i32 = 4;
pub const MM_HIENGLISH: i32 = 5;
pub const MM_TWIPS: i32 = 6;
pub const MM_ISOTROPIC: i32 = 7;
pub const MM_ANISOTROPIC: i32 = 8;

/// SetGraphicsMode's modes.
pub const GM_COMPATIBLE: i32 = 1;
pub const GM_ADVANCED: i32 = 2;

/// An XFORM: `x' = x * m11 + y * m21 + dx`, `y' = x * m12 + y * m22 + dy`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub m11: f64,
    pub m12: f64,
    pub m21: f64,
    pub m22: f64,
    pub dx: f64,
    pub dy: f64,
}

impl Matrix {
    pub const IDENTITY: Matrix = Matrix { m11: 1.0, m12: 0.0, m21: 0.0, m22: 1.0, dx: 0.0, dy: 0.0 };

    /// An XFORM's six FLOATs as stored (eM11, eM12, eM21, eM22, eDx, eDy).
    pub fn from_floats(f: [f32; 6]) -> Matrix {
        let [m11, m12, m21, m22, dx, dy] = f.map(f64::from);
        Matrix { m11, m12, m21, m22, dx, dy }
    }

    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        (x * self.m11 + y * self.m21 + self.dx, x * self.m12 + y * self.m22 + self.dy)
    }

    /// `self` then `then`.
    pub fn then(&self, t: &Matrix) -> Matrix {
        Matrix {
            m11: self.m11 * t.m11 + self.m12 * t.m21,
            m12: self.m11 * t.m12 + self.m12 * t.m22,
            m21: self.m21 * t.m11 + self.m22 * t.m21,
            m22: self.m21 * t.m12 + self.m22 * t.m22,
            dx: self.dx * t.m11 + self.dy * t.m21 + t.dx,
            dy: self.dx * t.m12 + self.dy * t.m22 + t.dy,
        }
    }

    pub fn determinant(&self) -> f64 {
        self.m11 * self.m22 - self.m12 * self.m21
    }

    pub fn invert(&self) -> Option<Matrix> {
        let d = self.determinant();
        if d == 0.0 || !d.is_finite() {
            return None;
        }
        let (m11, m12, m21, m22) = (self.m22 / d, -self.m12 / d, -self.m21 / d, self.m11 / d);
        Some(Matrix { m11, m12, m21, m22, dx: -(self.dx * m11 + self.dy * m21), dy: -(self.dx * m12 + self.dy * m22) })
    }

    /// No rotation or shear.
    pub fn axis_aligned(&self) -> bool {
        self.m12 == 0.0 && self.m21 == 0.0
    }
}

/// Round to the nearest integer, halves away from zero, saturating.
pub fn round(v: f64) -> i32 {
    let r = v.round();
    if r.is_nan() { 0 } else { r.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32 }
}

/// A DC's mapping: map mode, window and viewport origins and extents, and
/// the world transform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mapping {
    pub mode: i32,
    pub window_org: (i32, i32),
    pub window_ext: (i32, i32),
    pub viewport_org: (i32, i32),
    pub viewport_ext: (i32, i32),
    pub world: Matrix,
}

impl Default for Mapping {
    fn default() -> Self {
        Mapping {
            mode: MM_TEXT,
            window_org: (0, 0),
            window_ext: (1, 1),
            viewport_org: (0, 0),
            viewport_ext: (1, 1),
            world: Matrix::IDENTITY,
        }
    }
}

/// The device a fixed mapping mode measures: its size in pixels and in
/// millimetres (GetDeviceCaps HORZRES/VERTRES and HORZSIZE/VERTSIZE).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceSize {
    pub px: (i32, i32),
    pub mm: (i32, i32),
}

impl Mapping {
    /// SetMapMode's extents: MM_TEXT one to one; the metric and English
    /// modes from the device's size in millimetres, y up (Learn, SetMapMode:
    /// 0.1 mm, 0.01 mm, 0.01 in, 0.001 in, 1/1440 in); MM_ISOTROPIC and
    /// MM_ANISOTROPIC keep the extents they have, MM_ISOTROPIC starting
    /// from MM_LOMETRIC's when it comes from MM_TEXT.
    pub fn set_mode(&mut self, mode: i32, dev: DeviceSize) -> bool {
        let fixed = |mul: i64, div: i64| -> ((i32, i32), (i32, i32)) {
            let s = |mm: i32| (i64::from(mm) * mul / div).clamp(1, i64::from(i32::MAX)) as i32;
            ((s(dev.mm.0), s(dev.mm.1)), (dev.px.0.max(1), -dev.px.1.max(1)))
        };
        let (we, ve) = match mode {
            MM_TEXT => ((1, 1), (1, 1)),
            MM_LOMETRIC => fixed(10, 1),
            MM_HIMETRIC => fixed(100, 1),
            MM_LOENGLISH => fixed(1000, 254),
            MM_HIENGLISH => fixed(10000, 254),
            MM_TWIPS => fixed(14400, 254),
            MM_ISOTROPIC if self.mode == MM_TEXT => fixed(10, 1),
            MM_ISOTROPIC | MM_ANISOTROPIC => (self.window_ext, self.viewport_ext),
            _ => return false,
        };
        self.mode = mode;
        self.window_ext = we;
        self.viewport_ext = ve;
        true
    }

    /// SetWindowExtEx (`window`) and SetViewportExtEx, or with `set` `None`
    /// their getters: the previous extent. A mode with fixed units ignores
    /// the new one (Learn); an extent of 0 cannot be divided by and is
    /// refused (`None`; inferred). In MM_ISOTROPIC the viewport's extent is
    /// then made smaller along one axis, so that a unit is as long along
    /// both (Learn, SetMapMode; D1200).
    pub fn extent(&mut self, window: bool, set: Option<(i32, i32)>) -> Option<(i32, i32)> {
        let slot = if window { &mut self.window_ext } else { &mut self.viewport_ext };
        let old = *slot;
        let Some(v) = set.filter(|_| matches!(self.mode, MM_ISOTROPIC | MM_ANISOTROPIC)) else { return Some(old) };
        if v.0 == 0 || v.1 == 0 {
            return None;
        }
        *slot = v;
        if self.mode == MM_ISOTROPIC {
            self.even_out();
        }
        Some(old)
    }

    /// ScaleWindowExtEx (`window`) and ScaleViewportExtEx: the extent times
    /// `num` over `den` along each axis, as [`Mapping::extent`] sets it; the
    /// previous one. A zero factor is refused, and a result of 0 is kept at
    /// one unit (both inferred).
    pub fn scale_extent(&mut self, window: bool, num: (i32, i32), den: (i32, i32)) -> Option<(i32, i32)> {
        if num.0 == 0 || num.1 == 0 || den.0 == 0 || den.1 == 0 {
            return None;
        }
        let old = self.extent(window, None)?;
        let one = |v: i32, n: i32, d: i32| {
            let r = i64::from(v) * i64::from(n) / i64::from(d);
            let sign = if (v < 0) ^ (n < 0) ^ (d < 0) { -1 } else { 1 };
            if r == 0 { sign } else { r.clamp(-i64::from(i32::MAX), i64::from(i32::MAX)) as i32 }
        };
        self.extent(window, Some((one(old.0, num.0, den.0), one(old.1, num.1, den.1))))
    }

    /// MM_ISOTROPIC: the axis with the longer unit takes the other's.
    fn even_out(&mut self) {
        let len = |v: i32, w: i32| f64::from(v).abs() / f64::from(w).abs();
        let (x, y) = (len(self.viewport_ext.0, self.window_ext.0), len(self.viewport_ext.1, self.window_ext.1));
        let fit =
            |unit: f64, window: i32, viewport: i32| (round(unit * f64::from(window).abs()).max(1)) * viewport.signum();
        if x > y {
            self.viewport_ext.0 = fit(y, self.window_ext.0, self.viewport_ext.0);
        } else if y > x {
            self.viewport_ext.1 = fit(x, self.window_ext.1, self.viewport_ext.1);
        }
    }

    /// How long a logical unit is on the device along each axis.
    pub fn scales(&self) -> (f64, f64) {
        let m = self.matrix();
        ((m.m11 * m.m11 + m.m12 * m.m12).sqrt(), (m.m21 * m.m21 + m.m22 * m.m22).sqrt())
    }

    /// The page-to-device part.
    pub fn page(&self) -> Matrix {
        let sx = f64::from(self.viewport_ext.0) / f64::from(self.window_ext.0);
        let sy = f64::from(self.viewport_ext.1) / f64::from(self.window_ext.1);
        Matrix {
            m11: sx,
            m12: 0.0,
            m21: 0.0,
            m22: sy,
            dx: f64::from(self.viewport_org.0) - f64::from(self.window_org.0) * sx,
            dy: f64::from(self.viewport_org.1) - f64::from(self.window_org.1) * sy,
        }
    }

    /// Logical to device.
    pub fn matrix(&self) -> Matrix {
        self.world.then(&self.page())
    }

    /// The whole mapping is a whole-unit translation: (dx, dy).
    pub fn translation(&self) -> Option<(i32, i32)> {
        let m = self.matrix();
        let whole = |v: f64| v.fract() == 0.0 && v.abs() < f64::from(i32::MAX);
        (m.m11 == 1.0 && m.m22 == 1.0 && m.m12 == 0.0 && m.m21 == 0.0 && whole(m.dx) && whole(m.dy))
            .then_some((m.dx as i32, m.dy as i32))
    }

    pub fn to_device_f(&self, x: f64, y: f64) -> (f64, f64) {
        self.matrix().apply(x, y)
    }

    pub fn to_device(&self, x: i32, y: i32) -> (i32, i32) {
        if let Some((dx, dy)) = self.translation() {
            return (x.saturating_add(dx), y.saturating_add(dy));
        }
        let (a, b) = self.to_device_f(f64::from(x), f64::from(y));
        (round(a), round(b))
    }

    /// Device to logical (DPtoLP); `None` when the mapping cannot be
    /// inverted.
    pub fn to_logical(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        if let Some((dx, dy)) = self.translation() {
            return Some((x.saturating_sub(dx), y.saturating_sub(dy)));
        }
        let inv = self.matrix().invert()?;
        let (a, b) = inv.apply(f64::from(x), f64::from(y));
        Some((round(a), round(b)))
    }

    pub fn axis_aligned(&self) -> bool {
        self.matrix().axis_aligned()
    }

    /// How much a logical length grows in device space: the mean of the
    /// axes' scales (geometric pen widths, D438).
    pub fn scale(&self) -> f64 {
        let (sx, sy) = self.scales();
        (sx + sy) / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_translate_and_extents_scale() {
        let mut m = Mapping { viewport_org: (10, 20), window_org: (3, 4), ..Mapping::default() };
        assert_eq!(m.translation(), Some((7, 16)));
        assert_eq!(m.to_device(0, 0), (7, 16));
        assert_eq!(m.to_logical(7, 16), Some((0, 0)));
        let dev = DeviceSize { px: (1024, 768), mm: (271, 203) };
        assert!(m.set_mode(MM_LOMETRIC, dev));
        assert_eq!(m.window_ext, (2710, 2030));
        assert_eq!(m.viewport_ext, (1024, -768));
        // y grows upward: a logical point below the window origin is lower
        // on the device.
        let (_, y1) = m.to_device(3, 4);
        let (_, y2) = m.to_device(3, 104);
        assert!(y2 < y1);
        assert!(!m.set_mode(0, dev) && !m.set_mode(9, dev));
        m.world = Matrix { m11: 0.0, m12: 1.0, m21: -1.0, m22: 0.0, dx: 0.0, dy: 0.0 };
        assert!(!m.axis_aligned());
    }

    #[test]
    fn extents_are_set_scaled_and_kept_isotropic() {
        let dev = DeviceSize { px: (1024, 768), mm: (271, 203) };
        let mut m = Mapping::default();
        // A mode with fixed units ignores them.
        assert_eq!(m.extent(true, Some((100, 50))), Some((1, 1)));
        assert_eq!(m.scale_extent(false, (2, 2), (1, 1)), Some((1, 1)));
        assert_eq!((m.window_ext, m.viewport_ext), ((1, 1), (1, 1)));

        assert!(m.set_mode(MM_ANISOTROPIC, dev));
        assert_eq!(m.extent(true, Some((100, 50))), Some((1, 1)));
        assert_eq!(m.extent(false, Some((200, -200))), Some((1, 1)));
        assert_eq!(m.to_device(10, 10), (20, -40));
        assert_eq!(m.scales(), (2.0, 4.0));
        assert_eq!(m.scale_extent(false, (1, 3), (2, -4)), Some((200, -200)));
        assert_eq!(m.extent(false, None), Some((100, 150)));
        for bad in [(0, 5), (5, 0)] {
            assert_eq!(m.extent(true, Some(bad)), None);
            assert_eq!(m.scale_extent(true, bad, (1, 1)), None);
            assert_eq!(m.scale_extent(true, (1, 1), bad), None);
        }
        assert_eq!(m.extent(true, None), Some((100, 50)));
        assert_eq!(m.scale_extent(true, (1, -1), (1000, 1000)), Some((100, 50)));
        assert_eq!(m.window_ext, (1, -1));
        assert_eq!(m.scale_extent(true, (i32::MAX, i32::MIN), (1, 1)), Some((1, -1)));
        assert_eq!(m.window_ext, (i32::MAX, i32::MAX));

        // Learn's example for MM_ISOTROPIC: the viewport follows.
        let mut m = Mapping::default();
        assert!(m.set_mode(MM_ISOTROPIC, dev));
        m.extent(true, Some((100, 100))).unwrap();
        m.extent(false, Some((300, -200))).unwrap();
        assert_eq!((m.window_ext, m.viewport_ext), ((100, 100), (200, -200)));
        m.extent(true, Some((100, 400))).unwrap();
        assert_eq!(m.viewport_ext, (50, -200));
    }

    #[test]
    fn matrices_compose_and_invert() {
        let a = Matrix { m11: 2.0, m12: 0.0, m21: 0.0, m22: 3.0, dx: 5.0, dy: 7.0 };
        let b = Matrix { m11: 0.0, m12: 1.0, m21: -1.0, m22: 0.0, dx: 1.0, dy: 1.0 };
        let c = a.then(&b);
        let (x, y) = c.apply(2.0, 3.0);
        let (p, q) = a.apply(2.0, 3.0);
        assert_eq!((x, y), b.apply(p, q));
        let (u, v) = c.invert().unwrap().apply(x, y);
        assert!((u - 2.0).abs() < 1e-9 && (v - 3.0).abs() < 1e-9);
        assert!(Matrix { m11: 1.0, m12: 2.0, m21: 2.0, m22: 4.0, dx: 0.0, dy: 0.0 }.invert().is_none());
        assert_eq!(round(2.5), 3);
        assert_eq!(round(-2.5), -3);
    }
}
