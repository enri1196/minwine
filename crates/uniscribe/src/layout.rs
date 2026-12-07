//! ScriptLayout (D752 §9) and ScriptGetLogicalWidths (D752 §10).

use alloc::vec;
use alloc::vec::Vec;

/// ScriptLayout: UAX #9 rule L2 over the runs' levels, in logical order.
/// The answer is, for each visual position from the left, the logical run
/// there.
#[must_use]
pub fn visual_to_logical(levels: &[u8]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..levels.len()).collect();
    let (Some(&max), Some(&min)) = (levels.iter().max(), levels.iter().min()) else {
        return order;
    };
    // From the highest level down to the lowest odd one, reverse every
    // maximal sequence at that level or higher.
    let lowest_odd = min | 1;
    let mut level = max;
    while level >= lowest_odd {
        let mut i = 0;
        while i < order.len() {
            if levels[order[i]] < level {
                i += 1;
                continue;
            }
            let start = i;
            while i < order.len() && levels[order[i]] >= level {
                i += 1;
            }
            order[start..i].reverse();
        }
        level -= 1;
    }
    order
}

/// The inverse of [`visual_to_logical`]: each logical run's visual
/// position.
#[must_use]
pub fn logical_to_visual(v2l: &[usize]) -> Vec<usize> {
    let mut l2v = vec![0; v2l.len()];
    for (v, &l) in v2l.iter().enumerate() {
        l2v[l] = v;
    }
    l2v
}

/// ScriptGetLogicalWidths: each character's share of its cluster's glyph
/// widths. `descending` is a run whose arrays are in RTL visual order
/// (`fRTL` without `fLogicalOrder`), where a cluster runs from its first
/// glyph towards lower indices. A cluster's width is divided evenly
/// (doc), the remainder going one unit each to its first characters
/// (inferred); glyphs before the logically first cluster join it.
#[must_use]
pub fn logical_widths(descending: bool, widths: &[i32], clusters: &[u16]) -> Vec<i32> {
    let mut dx = vec![0; clusters.len()];
    let glyphs = widths.len();
    if glyphs == 0 || clusters.is_empty() {
        return dx;
    }
    let start_of = |c: u16| usize::from(c).min(glyphs - 1);
    let mut starts: Vec<usize> = clusters.iter().map(|&c| start_of(c)).collect();
    starts.sort_unstable();
    starts.dedup();
    let last = starts.len() - 1;
    for (k, &s) in starts.iter().enumerate() {
        let (lo, hi) = if descending {
            (if k == 0 { 0 } else { starts[k - 1] + 1 }, if k == last { glyphs } else { s + 1 })
        } else {
            (if k == 0 { 0 } else { s }, if k == last { glyphs } else { starts[k + 1] })
        };
        let total: i64 = widths[lo..hi].iter().map(|&w| i64::from(w)).sum();
        let members: Vec<usize> = (0..clusters.len()).filter(|&i| start_of(clusters[i]) == s).collect();
        let m = members.len() as i64;
        let (base, rem) = (total / m, total % m);
        for (j, &i) in members.iter().enumerate() {
            let extra = if (j as i64) < rem.abs() { rem.signum() } else { 0 };
            dx[i] = (base + extra).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        }
    }
    dx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l2_reverses_from_the_highest_level_down() {
        // Learn's levels table: 0 LTR, 1 RTL inside it, 2 LTR inside that.
        assert_eq!(visual_to_logical(&[0, 1, 2, 1, 0]), [0, 3, 2, 1, 4]);
        assert_eq!(visual_to_logical(&[0, 0, 0]), [0, 1, 2]);
        assert_eq!(visual_to_logical(&[1, 1, 1]), [2, 1, 0]);
        // An RTL paragraph with a number (2) and Latin (2) runs.
        assert_eq!(visual_to_logical(&[1, 2, 1, 2]), [3, 2, 1, 0]);
        assert_eq!(visual_to_logical(&[1, 2, 2, 1]), [3, 1, 2, 0]);
        // A(3) B(2) C(1): AB reversed at 2, then all at 1: C A B.
        assert_eq!(visual_to_logical(&[3, 2, 1]), [2, 0, 1]);
        assert_eq!(visual_to_logical(&[]), [0usize; 0]);
        // Only levels down to the lowest odd one (255) are reversed.
        assert_eq!(visual_to_logical(&[255, 254]), [0, 1]);
        let v = visual_to_logical(&[0, 1, 2, 1, 0]);
        assert_eq!(logical_to_visual(&v), [0, 3, 2, 1, 4]);
        let v = visual_to_logical(&[1, 2, 2, 1]);
        assert_eq!(logical_to_visual(&v), [3, 1, 2, 0]);
    }

    #[test]
    fn one_glyph_per_character() {
        assert_eq!(logical_widths(false, &[5, 6, 7], &[0, 1, 2]), [5, 6, 7]);
        // RTL visual order: character 0 is the rightmost glyph.
        assert_eq!(logical_widths(true, &[7, 6, 5], &[2, 1, 0]), [5, 6, 7]);
    }

    #[test]
    fn a_ligature_s_width_is_divided_evenly() {
        // "ffi" as one glyph of 10, then "x" of 4.
        assert_eq!(logical_widths(false, &[10, 4], &[0, 0, 0, 1]), [4, 3, 3, 4]);
        // RTL: the ligature of characters 0 and 1 is glyph 1 (rightmost).
        assert_eq!(logical_widths(true, &[4, 9], &[1, 1, 0]), [5, 4, 4]);
    }

    #[test]
    fn a_cluster_of_several_glyphs_sums_them() {
        // Base and mark (0 advance) in one cluster of two characters.
        assert_eq!(logical_widths(false, &[8, 0, 3], &[0, 0, 2]), [4, 4, 3]);
        // RTL visual: the cluster of character 0 is glyphs 2 and 1.
        assert_eq!(logical_widths(true, &[3, 0, 8], &[2, 2, 0]), [4, 4, 3]);
        // Negative widths keep their sign in the remainder.
        assert_eq!(logical_widths(false, &[-5], &[0, 0]), [-3, -2]);
    }

    #[test]
    fn nothing_to_divide() {
        assert_eq!(logical_widths(false, &[], &[0, 0]), [0, 0]);
        assert_eq!(logical_widths(false, &[1, 2], &[]), [0i32; 0]);
        // Glyphs before the first cluster join it.
        assert_eq!(logical_widths(false, &[2, 3, 4], &[1, 2]), [5, 4]);
        // Cluster values past the glyphs are clamped to the last glyph.
        assert_eq!(logical_widths(false, &[2, 3], &[0, 9]), [2, 3]);
    }
}
