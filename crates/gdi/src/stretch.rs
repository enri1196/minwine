//! Which source pixels each destination pixel of a stretch takes, along one
//! axis, in the default BLACKONWHITE mode (the subset has no
//! SetStretchBltMode): enlarging repeats source pixels, shrinking ANDs the
//! source pixels a destination pixel covers. The mappings are Windows' own
//! as runs r1 and r2 measured them (stretch-row-*, stretch-col-*, the
//! two-axis stretch-* and stretchdib-* cases), not a resampling rule:
//!
//! - enlarging `sw` to `dw`: destination `x` takes source
//!   `(x * sw + sw / 2) / dw` ([`general`]);
//! - shrinking: source `s` goes to destination `(s * dw + (sw - 1) / 2) /
//!   sw`, and pixels mapped past the end are dropped ([`general`]);
//! - one pixel more or fewer ([`axis`], where the caller says the rule
//!   holds): the source pixels in order, the last one repeated or dropped.

use std::ops::Range;

/// For each destination index, its source indices (one or more), with the
/// one-pixel-difference rule.
pub fn axis(sw: u32, dw: u32) -> Vec<Vec<u32>> {
    if dw == sw + 1 {
        return (0..dw).map(|x| vec![x.min(sw - 1)]).collect();
    }
    if dw + 1 == sw {
        return (0..dw).map(|x| vec![x]).collect();
    }
    general(sw, dw)
}

/// The general mapping.
pub fn general(sw: u32, dw: u32) -> Vec<Vec<u32>> {
    let (sw64, dw64) = (u64::from(sw), u64::from(dw));
    if sw == 0 || dw == 0 {
        return Vec::new();
    }
    if dw >= sw {
        let c = sw64 / 2;
        return (0..dw64).map(|x| vec![((x * sw64 + c) / dw64).min(sw64 - 1) as u32]).collect();
    }
    let c = (sw64 - 1) / 2;
    let mut out = vec![Vec::new(); dw as usize];
    for s in 0..sw64 {
        let d = (s * dw64 + c) / sw64;
        if d < dw64 {
            out[d as usize].push(s as u32);
        }
    }
    // A destination pixel no source pixel reached takes the one before it
    // (not seen natively: shrinking maps every destination pixel).
    for d in 0..out.len() {
        if out[d].is_empty() {
            let s = if d == 0 { 0 } else { *out[d - 1].last().expect("filled") };
            out[d].push(s);
        }
    }
    out
}

/// [`axis`] (`rule`) or [`general`] flat (D741) for the destination indices
/// of `to` and the source indices of `from` alone: every destination index's
/// source indices, group after group, and where each group ends; `None` for
/// the ends when every group is one index, which an enlarging or
/// one-pixel-difference axis gives without a list per pixel. What is not in
/// the two ranges costs nothing, however long the axis is.
pub fn flat(sw: u32, dw: u32, rule: bool, to: Range<u32>, from: Range<u32>) -> (Vec<u32>, Option<Vec<usize>>) {
    if sw == 0 || dw == 0 {
        return (Vec::new(), None);
    }
    let to = to.start.min(dw)..to.end.min(dw);
    if rule && u64::from(dw) == u64::from(sw) + 1 {
        return (to.map(|x| x.min(sw - 1)).collect(), None);
    }
    if rule && u64::from(dw) + 1 == u64::from(sw) {
        return (to.collect(), None);
    }
    let (sw64, dw64) = (u64::from(sw), u64::from(dw));
    if dw >= sw {
        let c = sw64 / 2;
        return (to.map(|x| ((u64::from(x) * sw64 + c) / dw64).min(sw64 - 1) as u32).collect(), None);
    }
    // Shrinking, every destination index has a source index of its own; one
    // whose are all outside `from` has none.
    let c = (sw64 - 1) / 2;
    let first = |d: u32| (u64::from(d) * sw64).saturating_sub(c).div_ceil(dw64).min(sw64) as u32;
    let (mut coords, mut ends) = (Vec::new(), Vec::with_capacity(to.len()));
    for d in to {
        coords.extend(first(d).max(from.start)..first(d + 1).min(from.end));
        ends.push(coords.len());
    }
    let singles = ends.iter().enumerate().all(|(i, &e)| e == i + 1);
    (coords, (!singles).then_some(ends))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_mappings_are_the_groups_in_order() {
        for sw in 0..40 {
            for dw in 0..40 {
                for rule in [false, true] {
                    if rule && sw == 0 {
                        continue;
                    }
                    let groups = if rule { axis(sw, dw) } else { general(sw, dw) };
                    let (coords, ends) = flat(sw, dw, rule, 0..dw, 0..sw);
                    let mut at = 0;
                    for (i, g) in groups.iter().enumerate() {
                        let end = ends.as_ref().map_or(i + 1, |e| e[i]);
                        assert_eq!(&coords[at..end], &g[..], "{sw} to {dw}, {rule}");
                        at = end;
                    }
                    assert_eq!(at, coords.len());
                    assert_eq!(ends.as_ref().map_or(coords.len(), Vec::len), groups.len());
                    assert_eq!(ends.is_none(), groups.iter().all(|g| g.len() == 1));
                }
            }
        }
    }

    #[test]
    fn a_part_of_a_mapping_is_that_part_of_it() {
        let of = |(coords, ends): (Vec<u32>, Option<Vec<usize>>)| {
            let ends = ends.unwrap_or_else(|| (1..=coords.len()).collect());
            let mut at = 0;
            ends.into_iter().map(|e| coords[std::mem::replace(&mut at, e)..e].to_vec()).collect::<Vec<_>>()
        };
        for (sw, dw) in [(8, 3), (30, 7), (7, 30), (8, 9), (9, 8), (5, 5)] {
            for rule in [false, true] {
                let whole = of(flat(sw, dw, rule, 0..dw, 0..sw));
                assert_eq!(of(flat(sw, dw, rule, 1..dw - 1, 0..sw)), whole[1..dw as usize - 1]);
                assert_eq!(of(flat(sw, dw, rule, 2..u32::MAX, 0..u32::MAX)), whole[2..]);
                if dw + 1 < sw {
                    let part = whole.iter().map(|g| g.iter().copied().filter(|s| (2..5).contains(s)).collect());
                    assert_eq!(of(flat(sw, dw, rule, 0..dw, 2..5)), part.collect::<Vec<Vec<u32>>>());
                }
            }
        }
        let far = 1 << 31;
        assert_eq!(flat(4, far, true, far - 2..far, 0..4).0, [3, 3]);
        assert_eq!(flat(far, 2, true, 0..2, 0..3), (vec![0, 1, 2], Some(vec![3, 3])));
        assert_eq!(flat(u32::MAX, u32::MAX - 1, true, 7..9, 0..9).0, [7, 8]);
    }

    #[test]
    fn rows_of_eight_and_columns_of_four_as_run_r2() {
        let v = |g: &[&[u32]]| g.iter().map(|x| x.to_vec()).collect::<Vec<_>>();
        assert_eq!(axis(8, 1), v(&[&[0, 1, 2, 3, 4]]));
        assert_eq!(axis(8, 2), v(&[&[0, 1, 2], &[3, 4, 5, 6]]));
        assert_eq!(axis(8, 3), v(&[&[0, 1], &[2, 3, 4], &[5, 6]]));
        assert_eq!(axis(8, 5), v(&[&[0], &[1, 2], &[3, 4], &[5], &[6, 7]]));
        assert_eq!(axis(8, 6), v(&[&[0], &[1, 2], &[3], &[4], &[5, 6], &[7]]));
        assert_eq!(axis(8, 7), v(&[&[0], &[1], &[2], &[3], &[4], &[5], &[6]]));
        let flat = |sw, dw| axis(sw, dw).into_iter().map(|g| g[0]).collect::<Vec<_>>();
        assert_eq!(flat(8, 9), [0, 1, 2, 3, 4, 5, 6, 7, 7]);
        assert_eq!(flat(8, 10), [0, 1, 2, 2, 3, 4, 5, 6, 6, 7]);
        assert_eq!(flat(8, 11), [0, 1, 1, 2, 3, 4, 4, 5, 6, 6, 7]);
        assert_eq!(axis(4, 1), v(&[&[0, 1, 2]]));
        assert_eq!(axis(4, 3), v(&[&[0], &[1], &[2]]));
        assert_eq!(flat(4, 5), [0, 1, 2, 3, 3]);
        assert_eq!(flat(4, 7), [0, 0, 1, 2, 2, 3, 3]);
        assert_eq!(flat(4, 11), [0, 0, 0, 1, 1, 2, 2, 2, 3, 3, 3]);
        assert_eq!(flat(3, 7), [0, 0, 1, 1, 1, 2, 2]);
        assert_eq!(flat(2, 5), [0, 0, 1, 1, 1]);
    }
}
