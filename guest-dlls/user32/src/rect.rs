//! The rectangle helpers (M9 Task 26, D365's cheap helpers, D387): run r3's
//! `help-*` lines. A NULL rectangle answers FALSE with no error.

use crate::old::ptr::GuestPtr;
use nt_types::Ptr;
use nt_types::abi::Rect;

/// A rectangle's four edges, as user32's code computes with them. Its
/// layout in memory is `RECT`'s, `nt_types::abi::Rect` (D688 rule 5):
/// [`read`](Self::read), [`write`](Self::write) and [`abi`](Self::abi) go
/// through it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rc {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rc {
    pub fn read(p: u64) -> Rc {
        GuestPtr::<Rect>::new(p).read().into()
    }

    pub fn write(&self, p: u64) {
        GuestPtr::<Rect>::new(p).write(self.abi());
    }

    pub fn empty(&self) -> bool {
        self.l >= self.r || self.t >= self.b
    }

    /// The `RECT`, for a local whose address a function takes.
    pub fn abi(self) -> Rect {
        Rect { left: self.l, top: self.t, right: self.r, bottom: self.b }
    }
}

impl From<Rect> for Rc {
    fn from(r: Rect) -> Rc {
        Rc { l: r.left, t: r.top, r: r.right, b: r.bottom }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn SetRect(rc: Ptr, l: i32, t: i32, r: i32, b: i32) -> u32 {
    let rc = nt_types::wide(rc);
    if rc == 0 {
        return 0;
    }
    Rc { l, t, r, b }.write(rc);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn SetRectEmpty(rc: Ptr) -> u32 {
    let rc = nt_types::wide(rc);
    SetRect(nt_types::narrow(rc), 0, 0, 0, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn CopyRect(dst: Ptr, src: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    if dst == 0 || src == 0 {
        return 0;
    }
    Rc::read(src).write(dst);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn IsRectEmpty(rc: Ptr) -> u32 {
    let rc = nt_types::wide(rc);
    u32::from(rc == 0 || Rc::read(rc).empty())
}

/// IntersectRect: an empty intersection (or an empty or inverted source,
/// run r3 help-intersect-inverted) sets the destination empty, FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn IntersectRect(dst: Ptr, a: Ptr, b: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    if dst == 0 || a == 0 || b == 0 {
        return 0;
    }
    let (x, y) = (Rc::read(a), Rc::read(b));
    let r = Rc { l: x.l.max(y.l), t: x.t.max(y.t), r: x.r.min(y.r), b: x.b.min(y.b) };
    if x.empty() || y.empty() || r.empty() {
        Rc::default().write(dst);
        return 0;
    }
    r.write(dst);
    1
}

/// UnionRect: an empty source does not count; both empty is FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn UnionRect(dst: Ptr, a: Ptr, b: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    if dst == 0 || a == 0 || b == 0 {
        return 0;
    }
    let (x, y) = (Rc::read(a), Rc::read(b));
    let r = match (x.empty(), y.empty()) {
        (true, true) => {
            Rc::default().write(dst);
            return 0;
        }
        (true, false) => y,
        (false, true) => x,
        (false, false) => Rc { l: x.l.min(y.l), t: x.t.min(y.t), r: x.r.max(y.r), b: x.b.max(y.b) },
    };
    r.write(dst);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn InflateRect(rc: Ptr, dx: i32, dy: i32) -> u32 {
    let rc = nt_types::wide(rc);
    if rc == 0 {
        return 0;
    }
    let r = Rc::read(rc);
    Rc { l: r.l - dx, t: r.t - dy, r: r.r + dx, b: r.b + dy }.write(rc);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn OffsetRect(rc: Ptr, dx: i32, dy: i32) -> u32 {
    let rc = nt_types::wide(rc);
    if rc == 0 {
        return 0;
    }
    let r = Rc::read(rc);
    Rc { l: r.l + dx, t: r.t + dy, r: r.r + dx, b: r.b + dy }.write(rc);
    1
}

/// PtInRect: the right and bottom edges are outside (run r3
/// help-ptinrect-right-edge 0).
#[unsafe(no_mangle)]
pub extern "system" fn PtInRect(rc: Ptr, pt: u64) -> u32 {
    let rc = nt_types::wide(rc);
    if rc == 0 {
        return 0;
    }
    let r = Rc::read(rc);
    let (x, y) = (pt as u32 as i32, (pt >> 32) as u32 as i32);
    u32::from(x >= r.l && x < r.r && y >= r.t && y < r.b)
}

#[unsafe(no_mangle)]
pub extern "system" fn EqualRect(a: Ptr, b: Ptr) -> u32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    if a == 0 || b == 0 {
        return 0;
    }
    u32::from(Rc::read(a) == Rc::read(b))
}

/// SubtractRect: `a` less `b` when `b` covers a whole side of it, else `a`.
#[unsafe(no_mangle)]
pub extern "system" fn SubtractRect(dst: Ptr, a: Ptr, b: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    if dst == 0 || a == 0 || b == 0 {
        return 0;
    }
    let (mut x, y) = (Rc::read(a), Rc::read(b));
    if x.empty() {
        Rc::default().write(dst);
        return 0;
    }
    if !y.empty() {
        let covers_h = y.l <= x.l && y.r >= x.r;
        let covers_v = y.t <= x.t && y.b >= x.b;
        if covers_h && y.t <= x.t && y.b > x.t {
            x.t = y.b.min(x.b);
        } else if covers_h && y.b >= x.b && y.t < x.b {
            x.b = y.t.max(x.t);
        } else if covers_v && y.l <= x.l && y.r > x.l {
            x.l = y.r.min(x.r);
        } else if covers_v && y.r >= x.r && y.l < x.r {
            x.r = y.l.max(x.l);
        }
    }
    x.write(dst);
    u32::from(!x.empty())
}
