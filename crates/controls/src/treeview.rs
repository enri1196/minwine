//! `SysTreeView32`'s rules (D1124): the tree's links, the order its items
//! show in, and where an item's parts are.
//!
//! The control keeps its items in slots numbered from 0. [`Tree`] gives and
//! takes the links of a slot; 0 in a link is "none" and `n` is slot `n - 1`.
//! The tree's own ends (its first and last root) are the links of
//! [`ROOT`].

use crate::theme::Rect;

pub const TVS_HASBUTTONS: u32 = 0x1;
pub const TVS_HASLINES: u32 = 0x2;
pub const TVS_LINESATROOT: u32 = 0x4;

/// The number of the tree itself in [`Tree::links`].
pub const ROOT: u32 = 0;

/// An item's neighbours, and whether its children show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Links {
    pub parent: u32,
    pub first: u32,
    pub last: u32,
    pub next: u32,
    pub prev: u32,
    pub expanded: bool,
}

/// The items' links. `item` is a slot's number plus one, or [`ROOT`].
pub trait Tree {
    fn links(&self, item: u32) -> Links;
    fn set_links(&mut self, item: u32, l: Links);

    fn change(&mut self, item: u32, f: impl FnOnce(&mut Links)) {
        let mut l = self.links(item);
        f(&mut l);
        self.set_links(item, l);
    }

    /// Put the unlinked `item` under `parent`, after its child `after`
    /// ([`ROOT`]: first).
    fn link(&mut self, item: u32, parent: u32, after: u32) {
        let next = if after == ROOT { self.links(parent).first } else { self.links(after).next };
        self.change(item, |l| (l.parent, l.prev, l.next) = (parent, after, next));
        match after {
            ROOT => self.change(parent, |l| l.first = item),
            a => self.change(a, |l| l.next = item),
        }
        match next {
            0 => self.change(parent, |l| l.last = item),
            n => self.change(n, |l| l.prev = item),
        }
    }

    /// Take `item`, with what is under it, out of its parent.
    fn unlink(&mut self, item: u32) {
        let Links { parent, next, prev, .. } = self.links(item);
        match prev {
            0 => self.change(parent, |l| l.first = next),
            p => self.change(p, |l| l.next = next),
        }
        match next {
            0 => self.change(parent, |l| l.last = prev),
            n => self.change(n, |l| l.prev = prev),
        }
        self.change(item, |l| (l.parent, l.next, l.prev) = (ROOT, 0, 0));
    }

    /// The item after `item` in the whole tree under `top`, children first;
    /// 0 at the end.
    fn after(&self, item: u32, top: u32) -> u32 {
        let l = self.links(item);
        if l.first != 0 { l.first } else { self.after_children(item, top) }
    }

    /// The item after `item` and everything under it.
    fn after_children(&self, mut item: u32, top: u32) -> u32 {
        while item != top && item != ROOT {
            let l = self.links(item);
            if l.next != 0 {
                return l.next;
            }
            item = l.parent;
        }
        0
    }

    /// The first item without children under `item`, where freeing it and
    /// what is under it starts.
    fn deepest(&self, mut item: u32) -> u32 {
        loop {
            match self.links(item).first {
                0 => return item,
                f => item = f,
            }
        }
    }

    /// The item shown below `item`; 0 for the last.
    fn next_shown(&self, item: u32) -> u32 {
        let l = self.links(item);
        if l.expanded && l.first != 0 { l.first } else { self.after_children(item, ROOT) }
    }

    /// The item shown above `item`; 0 for the first.
    fn prev_shown(&self, item: u32) -> u32 {
        let l = self.links(item);
        let mut at = l.prev;
        if at == 0 {
            return l.parent;
        }
        loop {
            match self.links(at) {
                Links { expanded: true, last, .. } if last != 0 => at = last,
                _ => return at,
            }
        }
    }

    /// Is every item above `item` expanded?
    fn is_shown(&self, item: u32) -> bool {
        let mut at = self.links(item).parent;
        while at != ROOT {
            let l = self.links(at);
            if !l.expanded {
                return false;
            }
            at = l.parent;
        }
        true
    }

    /// Is `item` under `above`, or `above` itself?
    fn is_under(&self, mut item: u32, above: u32) -> bool {
        while item != above && item != ROOT {
            item = self.links(item).parent;
        }
        item == above
    }

    fn level(&self, item: u32) -> i32 {
        let mut n = 0;
        let mut at = self.links(item).parent;
        while at != ROOT {
            n += 1;
            at = self.links(at).parent;
        }
        n
    }

    /// `item`'s place among the shown items, from 0; `None` when it is not
    /// shown.
    fn row(&self, item: u32) -> Option<usize> {
        self.shown().position(|i| i == item)
    }

    /// The shown items, from the top.
    fn shown(&self) -> impl Iterator<Item = u32> {
        let mut at = self.links(ROOT).first;
        core::iter::from_fn(move || {
            let now = at;
            (now != 0).then(|| {
                at = self.next_shown(now);
                now
            })
        })
    }
}

/// The widths of an item's parts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Widths {
    /// TVM_GETINDENT's.
    pub indent: i32,
    /// The state image list's, 0 for an item without one.
    pub state: i32,
    /// The image list's, 0 without one.
    pub image: i32,
    pub text: i32,
}

/// Where the parts of an item at `level` are, in a row that starts at `x`
/// (scrolled) and spans `t` to `b`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// The lines' and button's cell, empty for a root item without them.
    pub button: Rect,
    pub state: Rect,
    pub image: Rect,
    /// The text with the 2 pixels on each side the selection covers.
    pub label: Rect,
}

pub fn parts(style: u32, level: i32, w: Widths, x: i32, t: i32, b: i32) -> Parts {
    let root_cell = style & TVS_LINESATROOT != 0 && style & (TVS_HASLINES | TVS_HASBUTTONS) != 0;
    let at = |l: i32, w: i32| Rect { l, t, r: l + w, b };
    let start = x + (level + i32::from(root_cell)) * w.indent;
    let cell = if level > 0 || root_cell { w.indent } else { 0 };
    let button = at(start - cell, cell);
    let state = at(start, w.state);
    let image = at(state.r, w.image);
    let gap = if w.image > 0 { 3 } else { 0 };
    Parts { button, state, image, label: at(image.r + gap, w.text + 4) }
}

/// TVM_HITTEST's `TVHT_*` for `x` in the row of `p`.
pub fn hit(p: &Parts, has_button: bool, x: i32) -> u32 {
    let within = |r: Rect| x >= r.l && x < r.r;
    if within(p.label) {
        TVHT_ONITEMLABEL
    } else if within(p.image) {
        TVHT_ONITEMICON
    } else if within(p.state) {
        TVHT_ONITEMSTATEICON
    } else if within(p.button) && has_button {
        TVHT_ONITEMBUTTON
    } else if x < p.label.l {
        TVHT_ONITEMINDENT
    } else {
        TVHT_ONITEMRIGHT
    }
}

pub const TVHT_NOWHERE: u32 = 0x1;
pub const TVHT_ONITEMICON: u32 = 0x2;
pub const TVHT_ONITEMLABEL: u32 = 0x4;
pub const TVHT_ONITEMINDENT: u32 = 0x8;
pub const TVHT_ONITEMBUTTON: u32 = 0x10;
pub const TVHT_ONITEMRIGHT: u32 = 0x20;
pub const TVHT_ONITEMSTATEICON: u32 = 0x40;
pub const TVHT_ONITEM: u32 = TVHT_ONITEMICON | TVHT_ONITEMLABEL | TVHT_ONITEMSTATEICON;

#[cfg(test)]
mod tests {
    use super::*;

    struct Slots([Links; 8]);

    impl Tree for Slots {
        fn links(&self, item: u32) -> Links {
            self.0[item as usize]
        }
        fn set_links(&mut self, item: u32, l: Links) {
            self.0[item as usize] = l;
        }
    }

    /// 1 (2 (4), 3), 5, with 1 expanded and 2 not.
    fn tree() -> Slots {
        let mut t = Slots([Links::default(); 8]);
        t.link(5, ROOT, ROOT);
        t.link(1, ROOT, ROOT);
        t.link(3, 1, ROOT);
        t.link(2, 1, ROOT);
        t.link(4, 2, ROOT);
        t.change(1, |l| l.expanded = true);
        t
    }

    fn same(a: impl Iterator<Item = u32>, b: &[u32]) {
        let mut b = b.iter().copied();
        for x in a {
            assert_eq!(Some(x), b.next());
        }
        assert_eq!(b.next(), None);
    }

    #[test]
    fn items_show_under_their_expanded_parents() {
        let mut t = tree();
        same(t.shown(), &[1, 2, 3, 5]);
        assert_eq!([5, 3, 2, 1].map(|i| t.prev_shown(i)), [3, 2, 1, 0]);
        assert!(!t.is_shown(4) && t.is_shown(2));
        t.change(2, |l| l.expanded = true);
        same(t.shown(), &[1, 2, 4, 3, 5]);
        assert_eq!((t.prev_shown(3), t.row(4), t.level(4)), (4, Some(2), 2));
        // An item that says expanded without children is one row.
        t.change(5, |l| l.expanded = true);
        assert_eq!((t.next_shown(5), t.prev_shown(5)), (0, 3));
        assert!(t.is_under(4, 1) && t.is_under(1, 1) && !t.is_under(5, 1));
    }

    #[test]
    fn a_subtree_is_walked_and_taken_out_whole() {
        let mut t = tree();
        let mut at = 1;
        same(
            core::iter::from_fn(|| {
                let now = at;
                (now != 0).then(|| {
                    at = t.after(now, 1);
                    now
                })
            }),
            &[1, 2, 4, 3],
        );
        assert_eq!(t.deepest(1), 4);
        t.unlink(2);
        assert_eq!((t.links(1).first, t.links(1).last, t.links(3).prev), (3, 3, 0));
        t.link(2, 1, 3);
        assert_eq!((t.links(1).first, t.links(1).last), (3, 2));
        t.unlink(1);
        same(t.shown(), &[5]);
        t.unlink(5);
        same(t.shown(), &[]);
    }

    #[test]
    fn an_item_s_parts_follow_each_other() {
        let w = Widths { indent: 19, state: 16, image: 0, text: 30 };
        let p = parts(TVS_LINESATROOT | TVS_HASBUTTONS, 1, w, 0, 10, 26);
        assert_eq!((p.button.l, p.button.r), (19, 38));
        assert_eq!((p.state.l, p.label.l, p.label.r), (38, 54, 88));
        let q = parts(0, 0, Widths { image: 16, state: 0, ..w }, -5, 0, 16);
        assert_eq!((q.button.width(), q.image.l, q.label.l), (0, -5, 14));
        let h = |x| hit(&p, true, x);
        assert_eq!(
            [0, 20, 40, 60, 90].map(h),
            [TVHT_ONITEMINDENT, TVHT_ONITEMBUTTON, TVHT_ONITEMSTATEICON, TVHT_ONITEMLABEL, TVHT_ONITEMRIGHT]
        );
        assert_eq!(hit(&p, false, 20), TVHT_ONITEMINDENT);
    }
}
