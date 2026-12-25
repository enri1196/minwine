//! `ComboBoxEx32`'s rules (D1224): where an item goes, where its image and
//! text are drawn, the order of a search and the words of a path.

use crate::theme::Rect;

pub const CBES_EX_NOEDITIMAGE: u32 = 0x1;
pub const CBES_EX_NOEDITIMAGEINDENT: u32 = 0x2;
pub const CBES_EX_PATHWORDBREAKPROC: u32 = 0x4;
pub const CBES_EX_NOSIZELIMIT: u32 = 0x8;
pub const CBES_EX_CASESENSITIVE: u32 = 0x10;
pub const CBES_EX_TEXTENDELLIPSIS: u32 = 0x20;

/// An indent space (Learn, COMBOBOXEXITEM).
pub const INDENT: i32 = 10;
/// Between the edge, the image and the text (inferred).
const GAP: i32 = 2;

/// Where CBEM_INSERTITEM's `iItem` goes among `count` items: -1 is the end
/// (Learn); no other place outside the list is one (inferred).
pub fn insert_at(item: i64, count: usize) -> Option<usize> {
    match item {
        -1 => Some(count),
        i => usize::try_from(i).ok().filter(|&i| i <= count),
    }
}

/// CBEM_SETEXTENDEDSTYLE: the styles in `mask` change, all of them when it is
/// 0 (Learn).
pub fn restyled(old: u32, mask: u32, new: u32) -> u32 {
    if mask == 0 { new } else { old & !mask | new & mask }
}

/// Where an item's parts go in its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    /// The image's corner; `None` when the styles show none.
    pub image: Option<(i32, i32)>,
    pub text: Rect,
}

/// The parts of an item in `row` with `indent` spaces, in a control whose
/// images are `image` big ((0, 0) without a list). Learn has both
/// CBES_EX_NOEDITIMAGE and CBES_EX_NOEDITIMAGEINDENT show no image; the second
/// also gives its room to the text (inferred from the name).
pub fn parts(row: Rect, indent: i32, image: (i32, i32), ex_style: u32) -> Parts {
    let shown = ex_style & (CBES_EX_NOEDITIMAGE | CBES_EX_NOEDITIMAGEINDENT) == 0 && image.0 > 0;
    let room = if image.0 > 0 && ex_style & CBES_EX_NOEDITIMAGEINDENT == 0 { image.0 + GAP } else { 0 };
    let left = row.l.saturating_add(GAP).saturating_add(indent.max(0).saturating_mul(INDENT)).min(row.r);
    Parts {
        image: shown.then_some((left, row.t + (row.height() - image.1) / 2)),
        text: Rect { l: left.saturating_add(room).min(row.r), ..row },
    }
}

/// The items CB_FINDSTRINGEXACT looks at, in order: those after `start`, then
/// from the top through `start`; all of them for -1.
pub fn search(start: i64, count: usize) -> impl Iterator<Item = usize> {
    let first = usize::try_from(start + 1).unwrap_or(0) % count.max(1);
    (0..count).map(move |i| (first + i) % count)
}

fn delimiter(u: u16) -> bool {
    br"/\.".iter().any(|&d| u == d.into())
}

/// CBES_EX_PATHWORDBREAKPROC's EditWordBreakProc over `len` units: slash,
/// backslash and period end a word (Learn). `code` is WB_LEFT (0), WB_RIGHT
/// (1) or WB_ISDELIMITER (2).
pub fn path_break(unit: impl Fn(usize) -> u16, len: usize, at: usize, code: i32) -> usize {
    let ends = |i: usize| delimiter(unit(i));
    let mut i = at.min(len);
    match code {
        0 => {
            while i > 0 && ends(i - 1) {
                i -= 1;
            }
            while i > 0 && !ends(i - 1) {
                i -= 1;
            }
            i
        }
        1 => {
            while i < len && !ends(i) {
                i += 1;
            }
            while i < len && ends(i) {
                i += 1;
            }
            i
        }
        _ => usize::from(i < len && ends(i)),
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    #[test]
    fn an_item_goes_where_it_is_asked() {
        assert_eq!((insert_at(-1, 3), insert_at(0, 3), insert_at(3, 3)), (Some(3), Some(0), Some(3)));
        assert_eq!((insert_at(4, 3), insert_at(-2, 3)), (None, None));
        assert_eq!((restyled(0x11, 0x1, 0), restyled(0x11, 0x2, 0x7), restyled(0x11, 0, 0x2)), (0x10, 0x13, 0x2));
    }

    #[test]
    fn the_image_is_left_of_the_text() {
        let row = Rect { l: 0, t: 10, r: 200, b: 30 };
        let p = parts(row, 2, (16, 16), 0);
        assert_eq!((p.image, p.text), (Some((22, 12)), Rect { l: 40, ..row }));
        assert_eq!(parts(row, 0, (0, 0), 0), Parts { image: None, text: Rect { l: 2, ..row } });
        assert_eq!(parts(row, 0, (16, 16), CBES_EX_NOEDITIMAGE).text.l, 20);
        assert_eq!(
            parts(row, 0, (16, 16), CBES_EX_NOEDITIMAGEINDENT),
            Parts { image: None, text: Rect { l: 2, ..row } }
        );
        assert_eq!(parts(row, i32::MAX, (16, 16), 0).text.l, 200);
    }

    #[test]
    fn a_search_starts_after_its_item_and_ends_with_it() {
        let order = |start, count| search(start, count).collect::<Vec<_>>();
        assert_eq!((order(-1, 3), order(0, 3), order(2, 3)), ([0, 1, 2].into(), [1, 2, 0].into(), [0, 1, 2].into()));
        assert_eq!(order(5, 0), []);
        assert_eq!(order(i64::from(i32::MIN), 2), [0, 1]);
    }

    #[test]
    fn a_path_breaks_at_its_separators() {
        let t: Vec<u16> = r"C:\one two\x.txt".encode_utf16().collect();
        let go = |at, code| path_break(|i| t[i], t.len(), at, code);
        assert_eq!((go(16, 0), go(13, 0), go(11, 0), go(3, 0), go(0, 0)), (13, 11, 3, 0, 0));
        assert_eq!((go(0, 1), go(3, 1), go(11, 1), go(13, 1), go(99, 1)), (3, 11, 13, 16, 16));
        assert_eq!((go(2, 2), go(3, 2), go(16, 2)), (1, 0, 0));
    }
}
