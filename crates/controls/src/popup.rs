//! Where a pop-up window goes (CalculatePopupWindowPosition, D1314).

use crate::caption::Edges;

const TPM_CENTERALIGN: u32 = 0x4;
const TPM_RIGHTALIGN: u32 = 0x8;
const TPM_VCENTERALIGN: u32 = 0x10;
const TPM_BOTTOMALIGN: u32 = 0x20;
const TPM_VERTICAL: u32 = 0x40;

/// One direction of a rectangle: where it starts and where it ends.
type Span = (i64, i64);

/// `at` moved into `room`; its start is there when it is longer.
fn within(at: Span, room: Span) -> Span {
    let long = at.1 - at.0;
    let start = at.0.min(room.1 - long).max(room.0);
    (start, start + long)
}

/// `at` beside `out`: after it, or before it when `before` is asked first; the
/// first of the two that `room` holds.
fn beside(at: Span, out: Span, room: Span, before: bool) -> Option<Span> {
    let long = at.1 - at.0;
    let mut sides = [(out.1, out.1 + long), (out.0 - long, out.0)];
    if before {
        sides.reverse();
    }
    sides.into_iter().find(|s| s.0 >= room.0 && s.1 <= room.1)
}

fn overlap(a: Span, b: Span) -> bool {
    a.0.max(b.0) < a.1.min(b.1)
}

/// The rectangle of a window of `size` at `anchor`, aligned as the TPM_*
/// `flags` say, moved into `room`, and beside `exclude` where the two meet:
/// left or right of it, and otherwise above or below it; with TPM_VERTICAL the
/// other way round. Native run r2 (D1419) refuted the opposite reading of
/// Learn's "the system tries to accommodate the requested horizontal alignment
/// before the requested vertical alignment" for both flags; that it is this one
/// is inferred. Which side of the two comes first follows the alignment, and a
/// window that finds no place beside the rectangle stays over it (inferred).
pub fn place(anchor: (i32, i32), size: (i32, i32), flags: u32, exclude: Option<Edges>, room: Edges) -> Edges {
    let span = |a: i32, long: i32, middle: bool, end: bool| {
        let (a, long) = (i64::from(a), i64::from(long.max(0)));
        let start = a - if middle {
            long / 2
        } else if end {
            long
        } else {
            0
        };
        (start, start + long)
    };
    let axis = |e: Edges, i: usize| (i64::from(e[i]), i64::from(e[i + 2]));
    let room = [axis(room, 0), axis(room, 1)];
    let ends = [flags & TPM_RIGHTALIGN != 0, flags & TPM_BOTTOMALIGN != 0];
    let mut at = [
        within(span(anchor.0, size.0, flags & TPM_CENTERALIGN != 0, ends[0]), room[0]),
        within(span(anchor.1, size.1, flags & TPM_VCENTERALIGN != 0, ends[1]), room[1]),
    ];
    if let Some(out) = exclude.map(|e| [axis(e, 0), axis(e, 1)])
        && overlap(at[0], out[0])
        && overlap(at[1], out[1])
    {
        let order = if flags & TPM_VERTICAL != 0 { [1, 0] } else { [0, 1] };
        if let Some((i, s)) = order.into_iter().find_map(|i| beside(at[i], out[i], room[i], ends[i]).map(|s| (i, s))) {
            at[i] = s;
        }
    }
    let edge = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    [edge(at[0].0), edge(at[1].0), edge(at[0].1), edge(at[1].1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Edges = [0, 0, 1000, 800];

    #[test]
    fn the_flags_align_the_window_at_the_anchor() {
        let at = |flags| place((500, 400), (100, 60), flags, None, ROOM);
        assert_eq!(at(0), [500, 400, 600, 460]);
        assert_eq!(at(TPM_CENTERALIGN | TPM_VCENTERALIGN), [450, 370, 550, 430]);
        assert_eq!(at(TPM_RIGHTALIGN | TPM_BOTTOMALIGN), [400, 340, 500, 400]);
    }

    #[test]
    fn the_window_stays_in_the_room() {
        assert_eq!(place((980, 790), (100, 60), 0, None, ROOM), [900, 740, 1000, 800]);
        assert_eq!(place((-50, 5), (100, 60), TPM_BOTTOMALIGN, None, ROOM), [0, 0, 100, 60]);
        assert_eq!(place((10, 10), (2000, 60), 0, None, ROOM), [0, 10, 2000, 70], "wider than the room");
        assert_eq!(place((10, 10), (-5, 60), 0, None, ROOM), [10, 10, 10, 70]);
        let far = place((i32::MAX, i32::MIN), (i32::MAX, i32::MAX), 0, None, ROOM);
        assert_eq!(far, [0, 0, i32::MAX, i32::MAX]);
    }

    #[test]
    fn the_excluded_rectangle_moves_it_aside() {
        let button = Some([450, 390, 550, 420]);
        let at = |flags| place((500, 400), (100, 60), flags, button, ROOM);
        assert_eq!(at(TPM_VERTICAL), [500, 420, 600, 480], "below");
        assert_eq!(at(TPM_VERTICAL | TPM_BOTTOMALIGN), [500, 330, 600, 390], "above");
        assert_eq!(at(0), [550, 400, 650, 460], "to the right");
        assert_eq!(at(TPM_RIGHTALIGN), [350, 400, 450, 460], "to the left");
        let low = Some([450, 720, 550, 790]);
        assert_eq!(place((500, 730), (100, 60), TPM_VERTICAL, low, ROOM), [500, 660, 600, 720], "no room below");
        let tall = Some([450, 10, 550, 790]);
        assert_eq!(
            place((500, 730), (100, 60), TPM_VERTICAL, tall, ROOM),
            [550, 730, 650, 790],
            "neither above nor below"
        );
        assert_eq!(place((500, 400), (100, 60), 0, Some(ROOM), ROOM), [500, 400, 600, 460], "nowhere");
        assert_eq!(place((500, 400), (100, 60), 0, Some([0, 0, 10, 10]), ROOM), [500, 400, 600, 460], "apart");
    }
}
