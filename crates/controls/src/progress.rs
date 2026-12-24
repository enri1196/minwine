//! `msctls_progress32`'s rules (D1142): the range, the position with
//! PBM_STEPIT's wrap, and where the bar is drawn.

use crate::theme::Rect;

pub const PBS_SMOOTH: u32 = 0x1;
pub const PBS_VERTICAL: u32 = 0x4;
pub const PBS_MARQUEE: u32 = 0x8;

/// A progress bar's numbers (Learn: the range starts as 0 to 100, the step
/// as 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub min: i32,
    pub max: i32,
    pub pos: i32,
    pub step: i32,
}

impl Default for Progress {
    fn default() -> Self {
        Progress { min: 0, max: 100, pos: 0, step: 10 }
    }
}

impl Progress {
    fn clamp(&self, v: i64) -> i32 {
        v.clamp(self.min.into(), i64::from(self.max).max(self.min.into())) as i32
    }

    /// PBM_SETRANGE and PBM_SETRANGE32: the position is moved into it.
    pub fn set_range(&mut self, min: i32, max: i32) {
        (self.min, self.max) = (min, max);
        self.pos = self.clamp(self.pos.into());
    }

    /// PBM_SETPOS: the position before (Learn: a position outside the range
    /// becomes the closest one in it).
    pub fn set(&mut self, pos: i32) -> i32 {
        let to = self.clamp(pos.into());
        core::mem::replace(&mut self.pos, to)
    }

    /// PBM_DELTAPOS: the position before.
    pub fn advance(&mut self, by: i32) -> i32 {
        let to = self.clamp(i64::from(self.pos) + i64::from(by));
        core::mem::replace(&mut self.pos, to)
    }

    /// PBM_STEPIT: past the maximum it starts again from the minimum
    /// (Learn), by what it went over (inferred).
    pub fn step(&mut self) -> i32 {
        let to = i64::from(self.pos) + i64::from(self.step);
        let length = i64::from(self.max) - i64::from(self.min);
        let to = if to > self.max.into() && length > 0 {
            i64::from(self.min) + (to - i64::from(self.min)) % length
        } else {
            to
        };
        let to = self.clamp(to);
        core::mem::replace(&mut self.pos, to)
    }

    /// How much of `length` pixels is done.
    pub fn done(&self, length: i32) -> i32 {
        let whole = i64::from(self.max) - i64::from(self.min);
        if whole <= 0 || length <= 0 {
            return 0;
        }
        ((i64::from(self.pos) - i64::from(self.min)) * i64::from(length) / whole) as i32
    }
}

/// The filled parts of a bar in `r`: `done` pixels from the left, or from
/// the bottom of a vertical one. A smooth bar is one part; the classic one
/// is blocks two thirds as long as the bar is thick, two pixels apart, the
/// last one whole as soon as it is begun (inferred).
pub fn parts(r: Rect, style: u32, done: i32) -> impl Iterator<Item = Rect> {
    let vertical = style & PBS_VERTICAL != 0;
    let (length, thick) = if vertical { (r.height(), r.width()) } else { (r.width(), r.height()) };
    let done = done.min(length);
    let smooth = style & PBS_SMOOTH != 0;
    let block = if smooth { done.max(1) } else { (thick * 2 / 3).max(1) };
    let pitch = if smooth { block } else { block + 2 };
    (0..).map(move |i: i32| i.saturating_mul(pitch)).take_while(move |&at| at < done).map(move |at| {
        let end = (at + block).min(length);
        if vertical {
            Rect { l: r.l, t: r.b - end, r: r.r, b: r.b - at }
        } else {
            Rect { l: r.l + at, t: r.t, r: r.l + end, b: r.b }
        }
    })
}

/// A marquee's moving part `tick` steps after it began: a fifth of the bar,
/// from one end past the other and again.
pub fn marquee(r: Rect, vertical: bool, tick: u32) -> Rect {
    let length = if vertical { r.height() } else { r.width() }.max(1);
    let part = (length / 5).max(8);
    let at = (i64::from(tick) * 8 % i64::from(length + part)) as i32 - part;
    let (from, to) = (at.max(0), (at + part).clamp(0, length));
    if vertical {
        Rect { l: r.l, t: r.b - to, r: r.r, b: r.b - from }
    } else {
        Rect { l: r.l + from, t: r.t, r: r.l + to, b: r.b }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_position_stays_in_the_range_and_a_step_wraps() {
        let mut p = Progress::default();
        assert_eq!((p.set(250), p.pos), (0, 100));
        assert_eq!((p.advance(-30), p.pos), (100, 70));
        p.step = 40;
        assert_eq!((p.step(), p.pos), (70, 10));
        p.set_range(20, 30);
        assert_eq!(p.pos, 20);
        p.set_range(5, 5);
        assert_eq!((p.pos, p.done(100)), (5, 0));
        assert_eq!((p.step(), p.pos), (5, 5));
        p.set_range(i32::MIN, i32::MAX);
        p.set(i32::MAX);
        assert_eq!(p.done(100), 100);
        p.set_range(10, 0);
        assert_eq!((p.pos, p.done(9)), (10, 0));
    }

    #[test]
    fn the_bar_is_blocks_or_one_part() {
        let r = Rect { l: 2, t: 2, r: 102, b: 14 };
        let v: [Rect; 2] = core::array::from_fn({
            let mut p = parts(r, 0, 15);
            move |_| p.next().unwrap()
        });
        assert_eq!(v, [Rect { l: 2, r: 10, ..r }, Rect { l: 12, r: 20, ..r }]);
        assert_eq!(parts(r, 0, 100).last().unwrap().r, 100);
        assert_eq!((parts(r, PBS_SMOOTH, 15).next(), parts(r, PBS_SMOOTH, 15).count()), (Some(Rect { r: 17, ..r }), 1));
        assert_eq!(parts(r, PBS_SMOOTH, 0).count(), 0);
        let up = Rect { l: 0, t: 0, r: 9, b: 50 };
        assert_eq!(parts(up, PBS_VERTICAL, 1).next(), Some(Rect { t: 44, ..up }));
        assert_eq!(marquee(r, false, 0).width(), 0);
        assert_eq!(marquee(r, false, 5), Rect { l: 22, r: 42, ..r });
    }
}
