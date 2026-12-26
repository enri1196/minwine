//! How well a touch meets a control (EvaluateProximityToRect and
//! EvaluateProximityToPolygon, D1314).
//!
//! Learn: a touch point inside the control is not changed; only a control that
//! meets the contact area is a candidate; the closest one gets the best score,
//! TOUCH_HIT_TESTING_PROXIMITY_CLOSEST (0), and TOUCH_HIT_TESTING_PROXIMITY_
//! FARTHEST (0xFFF) is no candidate at all. The scores in between are
//! minwine's: the distance as a share of the contact area's diagonal.

use crate::caption::Edges;

pub const CLOSEST: u16 = 0;
pub const FARTHEST: u16 = 0xFFF;

type Point = (i32, i32);

fn wide(p: Point) -> (i64, i64) {
    (i64::from(p.0), i64::from(p.1))
}

/// Which side of the line from `a` to `b` is `p` on?
fn side(a: Point, b: Point, p: Point) -> i128 {
    let ((ax, ay), (bx, by), (px, py)) = (wide(a), wide(b), wide(p));
    i128::from(bx - ax) * i128::from(py - ay) - i128::from(by - ay) * i128::from(px - ax)
}

fn between(a: i32, b: i32, v: i32) -> bool {
    v >= a.min(b) && v <= a.max(b)
}

/// Do the segments `a`-`b` and `c`-`d` meet?
fn cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    let on = |a: Point, b: Point, p: Point| side(a, b, p) == 0 && between(a.0, b.0, p.0) && between(a.1, b.1, p.1);
    let apart = |a: Point, b: Point, c: Point, d: Point| side(a, b, c).signum() * side(a, b, d).signum() < 0;
    (apart(a, b, c, d) && apart(c, d, a, b)) || on(a, b, c) || on(a, b, d) || on(c, d, a) || on(c, d, b)
}

fn square(a: Point, b: Point) -> u128 {
    let ((ax, ay), (bx, by)) = (wide(a), wide(b));
    let (dx, dy) = (u128::from((ax - bx).unsigned_abs()), u128::from((ay - by).unsigned_abs()));
    dx * dx + dy * dy
}

/// The point of the segment `a`-`b` closest to `p`, in whole pixels.
fn nearest(a: Point, b: Point, p: Point) -> Point {
    let ((ax, ay), (bx, by), (px, py)) = (wide(a), wide(b), wide(p));
    let (dx, dy) = (i128::from(bx - ax), i128::from(by - ay));
    let long = dx * dx + dy * dy;
    if long == 0 {
        return a;
    }
    let t = (i128::from(px - ax) * dx + i128::from(py - ay) * dy).clamp(0, long);
    let along = |from: i64, d: i128| (i128::from(from) + (2 * t * d + long).div_euclid(2 * long)) as i32;
    (along(ax, dx), along(ay, dy))
}

/// The score and the adjusted point for a touch at `touch` with the contact
/// area `contact`, against the polygon of `n` corners that `corner` gives.
pub fn polygon(n: u32, corner: impl Fn(u32) -> Point, touch: Point, contact: Edges) -> (u16, Point) {
    let [l, t, r, b] = contact;
    let frame = [(l, t), (r, t), (r, b), (l, b)];
    // Even-odd, with the outline inside, for the touch and one corner of the
    // contact area; and whether an edge meets the area.
    let (mut inside, mut around, mut meets) = (false, false, false);
    let mut best = (u128::MAX, touch);
    let mut a = corner(n.saturating_sub(1));
    for i in 0..n {
        let c = corner(i);
        for (p, state) in [(touch, &mut inside), (frame[0], &mut around)] {
            if (a.1 > p.1) != (c.1 > p.1) && (side(a, c, p) > 0) == (c.1 > a.1) {
                *state = !*state;
            }
        }
        let near = nearest(a, c, touch);
        best = best.min((square(near, touch), near));
        meets |= (l..=r).contains(&c.0) && (t..=b).contains(&c.1);
        meets |= (0..4).any(|k| cross(a, c, frame[k], frame[(k + 1) % 4]));
        a = c;
    }
    if inside || best.0 == 0 {
        return (CLOSEST, touch);
    }
    if !meets && !around {
        return (FARTHEST, touch);
    }
    let long = square(frame[0], frame[2]).isqrt().max(1);
    let score = 1 + best.0.isqrt().min(long) * u128::from(FARTHEST - 2) / long;
    (score as u16, best.1)
}

/// The same for a rectangle, whose right and bottom edges are outside it.
pub fn rect(control: Edges, touch: Point, contact: Edges) -> (u16, Point) {
    let [l, t, r, b] = control;
    if l >= r || t >= b {
        return (FARTHEST, touch);
    }
    let corners = [(l, t), (r - 1, t), (r - 1, b - 1), (l, b - 1)];
    polygon(4, |i| corners[i as usize % 4], touch, contact)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_touch_inside_stays() {
        assert_eq!(rect([10, 10, 50, 30], (20, 20), [15, 15, 25, 25]), (CLOSEST, (20, 20)));
        assert_eq!(rect([10, 10, 50, 30], (49, 29), [40, 20, 60, 40]), (CLOSEST, (49, 29)));
        assert_eq!(rect([10, 10, 50, 30], (12, 12), [0, 0, 100, 100]), (CLOSEST, (12, 12)));
    }

    #[test]
    fn a_contact_that_misses_is_no_candidate() {
        assert_eq!(rect([10, 10, 50, 30], (100, 100), [90, 90, 110, 110]), (FARTHEST, (100, 100)));
        assert_eq!(rect([10, 10, 10, 30], (10, 10), [0, 0, 20, 20]), (FARTHEST, (10, 10)), "an empty control");
    }

    #[test]
    fn the_nearer_control_scores_better_and_pulls_the_point() {
        let contact = [40, 0, 80, 40];
        let near = rect([10, 10, 50, 30], (60, 20), contact);
        let far = rect([10, 10, 45, 30], (60, 20), contact);
        assert_eq!((near.1, far.1), ((49, 20), (44, 20)));
        assert!(CLOSEST < near.0 && near.0 < far.0 && far.0 < FARTHEST);
    }

    #[test]
    fn polygons() {
        let triangle = [(0, 0), (100, 0), (0, 100)];
        let at = |p, c| polygon(3, |i| triangle[i as usize], p, c);
        assert_eq!(at((20, 20), [10, 10, 30, 30]), (CLOSEST, (20, 20)));
        assert_eq!(at((50, 50), [45, 45, 55, 55]), (CLOSEST, (50, 50)), "on the edge");
        let (score, p) = at((60, 60), [40, 40, 80, 80]);
        assert!(score > CLOSEST && score < FARTHEST);
        assert_eq!(p, (50, 50));
        assert_eq!(at((90, 90), [80, 80, 99, 99]), (FARTHEST, (90, 90)), "inside its bounds only");
        // An edge that passes through the area without a corner in it.
        let edge = [(-1000, 10), (1000, 10), (0, -5000)];
        assert_eq!(polygon(3, |i| edge[i as usize], (0, 15), [-5, 5, 5, 25]).1, (0, 10));
        // The largest coordinates do not overflow.
        let big = [(i32::MIN, i32::MIN), (i32::MAX, i32::MIN), (i32::MAX, i32::MAX)];
        let all = [i32::MIN, i32::MIN, i32::MAX, i32::MAX];
        assert!(polygon(3, |i| big[i as usize], (i32::MIN, i32::MAX), all).0 < FARTHEST);
    }
}
