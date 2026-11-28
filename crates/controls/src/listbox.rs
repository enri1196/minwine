//! The ListBox control's index logic (D396): where a sorted item goes,
//! the searches, the selection and caret through inserts and deletes, the
//! top item, integral heights and the keys. The items themselves (text,
//! data, selection bits) are user32's.

use core::cmp::Ordering;

/// The selection state of a list box with `count` items: the caret (focus)
/// item, the anchor of an extended selection, the selected item of a
/// single-selection list box (-1: none), and the first item shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sel {
    pub count: u32,
    pub caret: i32,
    pub anchor: i32,
    pub single: i32,
    pub top: u32,
}

impl Default for Sel {
    fn default() -> Sel {
        Sel { count: 0, caret: -1, anchor: -1, single: -1, top: 0 }
    }
}

fn shift_up(v: &mut i32, i: u32) {
    if *v >= i as i32 {
        *v += 1;
    }
}

/// After an item was inserted at `i`: the indexes at or after it move on.
pub fn inserted(s: &mut Sel, i: u32) {
    s.count += 1;
    shift_up(&mut s.caret, i);
    shift_up(&mut s.anchor, i);
    shift_up(&mut s.single, i);
}

/// After item `i` was deleted: its selection goes, the indexes after it
/// move back, the caret stays in range.
pub fn deleted(s: &mut Sel, i: u32) {
    s.count = s.count.saturating_sub(1);
    let back = |v: &mut i32| {
        if *v == i as i32 {
            *v = -1;
        } else if *v > i as i32 {
            *v -= 1;
        }
    };
    back(&mut s.single);
    back(&mut s.anchor);
    if s.caret > i as i32 {
        s.caret -= 1;
    }
    if s.caret >= s.count as i32 {
        s.caret = s.count as i32 - 1;
    }
    s.top = s.top.min(s.count.saturating_sub(1));
}

/// Where a new item goes in a sorted list: after the items that do not
/// sort after it (`cmp(i)` compares it with item `i`).
pub fn sorted_pos(count: u32, mut cmp: impl FnMut(u32) -> Ordering) -> u32 {
    let (mut lo, mut hi) = (0u32, count);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if cmp(mid) == Ordering::Less {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}

/// LB_FINDSTRING's walk: the items after `start` to the end, then from
/// the first up to `start` (-1, or past the end: all from the first).
pub fn search(start: i32, count: u32, mut hit: impl FnMut(u32) -> bool) -> Option<u32> {
    if count == 0 {
        return None;
    }
    let first = if start < 0 || start as u32 >= count { 0 } else { start as u32 + 1 };
    (0..count).map(|k| (first + k) % count).find(|&i| hit(i))
}

/// The first item shown once item `i` is in a view of `visible` items.
pub fn top_for(top: u32, i: u32, visible: u32) -> u32 {
    let visible = visible.max(1);
    if i < top {
        i
    } else if i >= top + visible {
        i + 1 - visible
    } else {
        top
    }
}

/// The item a drag held above (`below` false) or below the list moves the
/// selection to on each auto-scroll step: the one before the first shown,
/// or the one after the last shown, within the items (run r5
/// `t-ls-drag-below-hold`: held below, the list scrolls to its end, a11
/// selected, D449).
pub fn drag_step(top: u32, visible: u32, count: u32, below: bool) -> Option<u32> {
    if count == 0 {
        return None;
    }
    let last = count - 1;
    Some(if below { (top + visible.max(1)).min(last) } else { top.saturating_sub(1) })
}

/// The highest first item: the last page full.
pub fn max_top(count: u32, visible: u32) -> u32 {
    count.saturating_sub(visible.max(1))
}

/// A client height showing whole items of `item` pixels (no partial item,
/// Windows documentation of LBS_NOINTEGRALHEIGHT): at least one.
pub fn integral(height: i32, item: i32) -> i32 {
    let item = item.max(1);
    (height / item).max(1) * item
}

/// The item a navigation key moves the caret to: VK_UP, VK_DOWN, VK_PRIOR,
/// VK_NEXT, VK_HOME and VK_END over `count` items, `visible` a page.
pub fn key_target(caret: i32, key: u32, count: u32, visible: u32) -> Option<u32> {
    if count == 0 {
        return None;
    }
    let last = count as i64 - 1;
    let c = i64::from(caret.max(0));
    let page = i64::from(visible.max(1)) - 1;
    let to = match key {
        0x26 => c - 1,
        0x28 => {
            if caret < 0 {
                0
            } else {
                c + 1
            }
        }
        0x21 => c - page.max(1),
        0x22 => c + page.max(1),
        0x24 => 0,
        0x23 => last,
        _ => return None,
    };
    Some(to.clamp(0, last) as u32)
}
