//! Matrices and a graphics' world transform (D746, D1623).

use guest_common::field;
use nt_types::window::GpTarget;

use crate::ptr::GuestPtr;
use crate::status::Status;
use crate::{Gp, Graphics, getters, need_start, objects::MatrixObject};

/// GDI+'s row-vector matrix: m11, m12, m21, m22, dx, dy.
#[derive(Clone, Copy)]
pub(crate) struct Matrix([f64; 6]);

impl Matrix {
    pub(crate) fn of(m: [f32; 6]) -> Matrix {
        Matrix(m.map(f64::from))
    }

    /// The world transform of `t`.
    pub(crate) fn world(t: &GpTarget) -> Matrix {
        Matrix::of([t.m11, t.m12, t.m21, t.m22, t.dx, t.dy])
    }

    /// This one, then `next`.
    pub(crate) fn then(self, next: Matrix) -> Matrix {
        let (a, b) = (self.0, next.0);
        Matrix([
            a[0] * b[0] + a[1] * b[2],
            a[0] * b[1] + a[1] * b[3],
            a[2] * b[0] + a[3] * b[2],
            a[2] * b[1] + a[3] * b[3],
            a[4] * b[0] + a[5] * b[2] + b[4],
            a[4] * b[1] + a[5] * b[3] + b[5],
        ])
    }

    /// This one, then `s` times as large.
    pub(crate) fn scaled(self, s: f32) -> Matrix {
        self.then(Matrix::of([s, 0.0, 0.0, s, 0.0, 0.0]))
    }

    pub(crate) fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let m = self.0;
        (x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5])
    }

    /// `None` for one that has no inverse.
    pub(crate) fn inverse(&self) -> Option<Matrix> {
        let [a, b, c, d, x, y] = self.0;
        let det = a * d - b * c;
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let (a, b, c, d) = (d / det, -b / det, -c / det, a / det);
        Some(Matrix([a, b, c, d, -(x * a + y * c), -(x * b + y * d)]))
    }

    /// Whether it only moves by whole pixels: by how much.
    pub(crate) fn whole_move(&self) -> Option<(i32, i32)> {
        let [a, b, c, d, x, y] = self.0;
        let whole = |v: f64| f64::from(v as i32) == v;
        ((a, b, c, d) == (1.0, 0.0, 0.0, 1.0) && whole(x) && whole(y)).then_some((x as i32, y as i32))
    }

    /// Whether rectangles stay upright.
    pub(crate) fn is_upright(&self) -> bool {
        (self.0[1] == 0.0 && self.0[2] == 0.0) || (self.0[0] == 0.0 && self.0[3] == 0.0)
    }

    /// The elements, which are finite REALs.
    pub(crate) fn elements(&self) -> Result<[f32; 6], Status> {
        let m = self.0.map(|v| v as f32);
        if m.iter().all(|v| v.is_finite()) { Ok(m) } else { Err(Status::InvalidParameter) }
    }
}

/// `MatrixOrder` (Learn).
const PREPEND: u32 = 0;
const APPEND: u32 = 1;

/// `old` multiplied by `m`: Prepend puts `m` on the left (applied first),
/// Append on the right. Another order, or a factor or result that is not a
/// finite REAL, is `InvalidParameter` (inferred).
pub(crate) fn multiplied(old: Matrix, m: [f32; 6], order: u32) -> Result<[f32; 6], Status> {
    if m.iter().any(|v| !v.is_finite()) {
        return Err(Status::InvalidParameter);
    }
    match order {
        PREPEND => Matrix::of(m).then(old).elements(),
        APPEND => old.then(Matrix::of(m)).elements(),
        _ => Err(Status::InvalidParameter),
    }
}

pub(crate) const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

impl Gp<Graphics> {
    /// Replace the world transform. Each element is stored by itself (D1356).
    fn set_world(self, m: [f32; 6]) -> Result<(), Status> {
        let target = self.target()?;
        let elements = [
            field!(target, GpTarget.m11),
            field!(target, GpTarget.m12),
            field!(target, GpTarget.m21),
            field!(target, GpTarget.m22),
            field!(target, GpTarget.dx),
            field!(target, GpTarget.dy),
        ];
        for (element, v) in elements.into_iter().zip(m) {
            element.store(v);
        }
        Ok(())
    }

    /// Multiply the world transform by `m` (D746).
    fn transform(self, m: [f32; 6], order: u32) -> Result<(), Status> {
        self.set_world(multiplied(Matrix::world(&self.target()?.read()), m, order)?)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipScaleWorldTransform(graphics: Gp<Graphics>, sx: f32, sy: f32, order: u32) -> Status {
    Status::of(|| graphics.transform([sx, 0.0, 0.0, sy, 0.0, 0.0], order))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipTranslateWorldTransform(graphics: Gp<Graphics>, dx: f32, dy: f32, order: u32) -> Status {
    Status::of(|| graphics.transform([1.0, 0.0, 0.0, 1.0, dx, dy], order))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipMultiplyWorldTransform(
    graphics: Gp<Graphics>,
    matrix: Gp<MatrixObject>,
    order: u32,
) -> Status {
    Status::of(|| graphics.transform(matrix.get()?.read().m, order))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipResetWorldTransform(graphics: Gp<Graphics>) -> Status {
    Status::of(|| graphics.set_world(IDENTITY))
}

/// A world transform has an inverse (Learn, `Graphics.Transform`; the status
/// is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GdipSetWorldTransform(graphics: Gp<Graphics>, matrix: Gp<MatrixObject>) -> Status {
    Status::of(|| {
        let m = matrix.get()?.read().m;
        Matrix::of(m).inverse().ok_or(Status::InvalidParameter)?;
        graphics.set_world(m)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetWorldTransform(graphics: Gp<Graphics>, matrix: Gp<MatrixObject>) -> Status {
    Status::of(|| {
        let t = graphics.target()?.read();
        matrix.get()?.write(MatrixObject { m: [t.m11, t.m12, t.m21, t.m22, t.dx, t.dy] });
        Ok(())
    })
}

// ------------------------------------------------------------ matrix objects

/// A new matrix of `m` at `out`.
fn give(m: [f32; 6], out: GuestPtr<Gp<MatrixObject>>) -> Result<(), Status> {
    if out.is_null() {
        return Err(Status::InvalidParameter);
    }
    need_start()?;
    out.write(Gp::create(MatrixObject { m })?);
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateMatrix(matrix: GuestPtr<Gp<MatrixObject>>) -> Status {
    Status::of(|| give(IDENTITY, matrix))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateMatrix2(
    m11: f32,
    m12: f32,
    m21: f32,
    m22: f32,
    dx: f32,
    dy: f32,
    matrix: GuestPtr<Gp<MatrixObject>>,
) -> Status {
    Status::of(|| give([m11, m12, m21, m22, dx, dy], matrix))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCloneMatrix(matrix: Gp<MatrixObject>, copy: GuestPtr<Gp<MatrixObject>>) -> Status {
    Status::of(|| give(matrix.get()?.read().m, copy))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteMatrix(matrix: Gp<MatrixObject>) -> Status {
    Status::of(|| matrix.get().map(|_| matrix.destroy()))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetMatrixElements(
    matrix: Gp<MatrixObject>,
    m11: f32,
    m12: f32,
    m21: f32,
    m22: f32,
    dx: f32,
    dy: f32,
) -> Status {
    Status::of(|| {
        matrix.get()?.write(MatrixObject { m: [m11, m12, m21, m22, dx, dy] });
        Ok(())
    })
}

getters! {
    GdipGetMatrixElements(MatrixObject) -> [f32; 6] = |m| m.m;
    GdipIsMatrixIdentity(MatrixObject) -> i32 = |m| i32::from(m.m == IDENTITY);
    GdipIsMatrixInvertible(MatrixObject) -> i32 = |m| i32::from(Matrix::of(m.m).inverse().is_some());
}

/// Multiply a matrix object by `m`.
fn multiply(matrix: Gp<MatrixObject>, m: [f32; 6], order: u32) -> Result<(), Status> {
    let at = matrix.get()?;
    at.write(MatrixObject { m: multiplied(Matrix::of(at.read().m), m, order)? });
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipMultiplyMatrix(matrix: Gp<MatrixObject>, by: Gp<MatrixObject>, order: u32) -> Status {
    Status::of(|| multiply(matrix, by.get()?.read().m, order))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipTranslateMatrix(matrix: Gp<MatrixObject>, dx: f32, dy: f32, order: u32) -> Status {
    Status::of(|| multiply(matrix, [1.0, 0.0, 0.0, 1.0, dx, dy], order))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipScaleMatrix(matrix: Gp<MatrixObject>, sx: f32, sy: f32, order: u32) -> Status {
    Status::of(|| multiply(matrix, [sx, 0.0, 0.0, sy, 0.0, 0.0], order))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipInvertMatrix(matrix: Gp<MatrixObject>) -> Status {
    Status::of(|| {
        let at = matrix.get()?;
        let inverse = Matrix::of(at.read().m).inverse().ok_or(Status::InvalidParameter)?;
        at.write(MatrixObject { m: inverse.elements()? });
        Ok(())
    })
}
