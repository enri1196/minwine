//! GetMouseMovePointsEx's history (M11, P13, D1317): the last 64 points the
//! mouse was at over the process's surfaces.
use std::collections::VecDeque;

/// How many points Learn has Windows keep.
pub const KEPT: usize = 64;

/// A point of the physical view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub x: i32,
    pub y: i32,
    pub time: u32,
    pub extra: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Trail(VecDeque<Step>);

impl Trail {
    pub fn push(&mut self, s: Step) {
        if self.0.len() == KEPT {
            self.0.pop_front();
        }
        self.0.push_back(s);
    }

    /// The newest step at (`x`, `y`), at `time` unless that is 0, then the
    /// older ones, at most `n` in all: each with its point as `view` has it.
    /// Points are compared in their low 16 bits, as Learn's example passes
    /// them. `None` when there is no such step.
    pub fn up_to(
        &self,
        (x, y): (i32, i32),
        time: u32,
        n: usize,
        view: impl Fn(i32, i32) -> (i32, i32),
    ) -> Option<Vec<Step>> {
        let low = |v: i32| v as u16;
        let seen = |s: &Step| {
            let (x, y) = view(s.x, s.y);
            Step { x, y, ..*s }
        };
        let is = |s: &Step| low(s.x) == low(x) && low(s.y) == low(y) && (time == 0 || time == s.time);
        let mut steps = self.0.iter().rev().map(seen).skip_while(|s| !is(s)).peekable();
        steps.peek()?;
        Some(steps.take(n).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_found_with_the_ones_before_it() {
        let mut t = Trail::default();
        assert_eq!(t.up_to((0, 0), 0, 64, |x, y| (x, y)), None);
        for i in 0..70 {
            t.push(Step { x: i, y: -i, time: 100 + i as u32, extra: 0 });
        }
        let at = |p, time, n| t.up_to(p, time, n, |x, y| (x, y)).map(|v| v.iter().map(|s| s.x).collect::<Vec<_>>());
        assert_eq!(at((69, -69), 0, 3), Some(vec![69, 68, 67]));
        // As Learn's example masks a negative coordinate.
        assert_eq!(at((60, -60 & 0xFFFF), 160, 2), Some(vec![60, 59]));
        assert_eq!(at((60, -60), 161, 2), None);
        // 64 are kept, 6 to 69.
        assert_eq!(at((5, -5), 0, 1), None);
        assert_eq!(at((8, -8), 0, 64), Some(vec![8, 7, 6]));
        assert_eq!(at((69, -69), 0, 0), Some(vec![]));
    }

    #[test]
    fn equal_points_differ_by_their_time_and_the_view_is_the_callers() {
        let mut t = Trail::default();
        for time in [1, 2, 3] {
            t.push(Step { x: 10, y: 20, time, extra: u64::from(time) });
        }
        let half = |x, y| (x / 2, y / 2);
        let v = t.up_to((5, 10), 2, 8, half).unwrap();
        assert_eq!(v.iter().map(|s| (s.x, s.time, s.extra)).collect::<Vec<_>>(), [(5, 2, 2), (5, 1, 1)]);
        assert_eq!(t.up_to((5, 10), 0, 1, half).unwrap()[0].time, 3);
    }
}
