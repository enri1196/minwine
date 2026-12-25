//! Where the tab stops of TabbedTextOut and GetTabbedTextExtent are (D1314),
//! by Learn's three rules for the array of positions.

/// The first tab stop right of `x`, both measured from the tabs' origin.
/// `count` positions come from `stop`: with none, a stop every eight
/// `average` character widths; with one, a stop at each multiple of it;
/// with more, a stop at each of them.
///
/// Learn does not say where a tab goes after the last position of several,
/// or with a distance that is not positive: it goes to the next multiple of
/// eight average widths (inferred).
pub fn next(x: i32, count: usize, stop: impl Fn(usize) -> i32, average: i32) -> i32 {
    let eight = average.max(1).saturating_mul(8);
    let every = match count {
        1 if stop(0) > 0 => stop(0),
        0 | 1 => eight,
        n => match (0..n).map(&stop).find(|&s| s > x) {
            Some(s) => return s,
            None => eight,
        },
    };
    (x.div_euclid(every)).saturating_add(1).saturating_mul(every)
}

#[cfg(test)]
mod tests {
    use super::next;

    fn at(x: i32, stops: &[i32]) -> i32 {
        next(x, stops.len(), |i| stops[i], 5)
    }

    #[test]
    fn no_positions_give_a_stop_every_eight_average_widths() {
        assert_eq!([0, 39, 40, 41].map(|x| at(x, &[])), [40, 40, 80, 80]);
        // Left of the origin the columns go on.
        assert_eq!(at(-1, &[]), 0);
    }

    #[test]
    fn one_position_is_a_distance() {
        assert_eq!([0, 6, 7, 8].map(|x| at(x, &[7])), [7, 7, 14, 14]);
        assert_eq!(at(3, &[0]), 40);
        assert_eq!(at(3, &[-7]), 40);
    }

    #[test]
    fn several_positions_are_the_stops() {
        let s = [10, 25, 100];
        assert_eq!([0, 9, 10, 25, 99].map(|x| at(x, &s)), [10, 10, 25, 100, 100]);
        assert_eq!(at(100, &s), 120);
    }

    #[test]
    fn far_positions_do_not_overflow() {
        assert_eq!(at(i32::MAX, &[3]), i32::MAX);
        assert_eq!(next(5, 0, |_| 0, i32::MAX), i32::MAX);
        assert_eq!(next(5, 0, |_| 0, i32::MIN), 8);
    }
}
