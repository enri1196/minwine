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

#[cfg(test)]
mod tests {
    use super::*;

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
