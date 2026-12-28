//! The Edit logic against run r3's `ctl-edit-*` lines and Windows'
//! documented rules.

extern crate std;

use crate::edit::*;
use std::vec::Vec;

/// Every unit 8 pixels wide; CJK 16.
struct Mono;

impl Measure for Mono {
    fn extents(&mut self, s: &[u16], dx: &mut [i32]) {
        let mut x = 0;
        for (i, &c) in s.iter().enumerate() {
            x += if c >= 0x3000 { 16 } else { 8 };
            dx[i] = x;
        }
    }
}

struct V(Vec<u16>, usize);

impl V {
    fn new(s: &str) -> V {
        V(s.encode_utf16().collect(), usize::MAX)
    }
    fn s(&self) -> std::string::String {
        std::string::String::from_utf16(&self.0).unwrap()
    }
}

impl Store for V {
    fn units(&self) -> &[u16] {
        &self.0
    }
    fn reserve(&mut self, n: usize) -> bool {
        n <= self.1
    }
    fn splice(&mut self, at: usize, remove: usize, insert: &[u16]) {
        self.0.splice(at..at + remove, insert.iter().copied());
    }
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn lay<'a>(m: &'a mut Mono, wrap: Option<i32>) -> Layout<'a, Mono> {
    Layout { m, tabs: Tabs { stops: &[], every: 64 }, wrap }
}

#[test]
fn lines_and_their_queries_follow_r3() {
    // ctl-edit-multi-*: "one\r\ntwo\r\nthree".
    let t = w("one\r\ntwo\r\nthree");
    let mut m = Mono;
    let mut l = lay(&mut m, Some(146));
    assert_eq!(l.count(&t), 3, "linecount 3");
    assert_eq!(l.nth(&t, 1).unwrap().start, 5, "lineindex-1 5");
    let (n, line) = l.line_of(&t, 5);
    assert_eq!((n, line.end - line.start), (1, 3), "linelength-5 3");
    assert_eq!(l.line_of(&t, 6).0, 1, "linefromchar-6 1");
    let two = l.nth(&t, 2).unwrap();
    assert_eq!(&t[two.start..two.end], w("three").as_slice(), "getline-2 three");
    assert_eq!(l.nth(&t, 3), None);
    // The empty text is one line; a final CR LF starts an empty one.
    assert_eq!(l.count(&[]), 1);
    assert_eq!(l.count(&w("a\r\n")), 2);
    assert_eq!(l.line_of(&w("a\r\n"), 3), (1, Line { start: 3, end: 3, next: 3 }));
    // A lone CR or LF is a character; CR CR LF is a soft break.
    assert_eq!(l.count(&w("a\rb\nc")), 1);
    assert_eq!(l.nth(&w("ab\r\r\ncd"), 1).unwrap().start, 5);
}

#[test]
fn wrapping_breaks_after_spaces() {
    let mut m = Mono;
    // 10 units of 8 pixels fit in 80.
    let mut l = lay(&mut m, Some(80));
    let t = w("hello world again");
    let a = l.line(&t, 0);
    assert_eq!((a.start, a.end, a.next), (0, 6, 6), "after the space");
    let b = l.line(&t, a.next);
    assert_eq!(&t[b.start..b.end], w("world ").as_slice());
    assert_eq!(l.count(&t), 3);
    // A word longer than the line breaks where it overflows.
    let t = w("abcdefghijklmnop");
    assert_eq!(l.line(&t, 0), Line { start: 0, end: 10, next: 10 });
    // Spaces hang at the end of a line.
    let t = w("abcdefghi   x");
    assert_eq!(l.line(&t, 0), Line { start: 0, end: 12, next: 12 });
    // The end of a wrapped line belongs to the next one.
    let t = w("hello world");
    assert_eq!(l.line_of(&t, 6).0, 1);
    // No wrap: one line however long.
    let mut m2 = Mono;
    let mut nl = lay(&mut m2, None);
    assert_eq!(nl.count(&w("hello world again and again")), 1);
}

#[test]
fn positions_tabs_and_hits() {
    let mut m = Mono;
    let mut l = lay(&mut m, None);
    let t = w("ab\tc");
    assert_eq!(l.x_of(&t, 2), 16);
    assert_eq!(l.x_of(&t, 3), 64, "a tab to the next stop");
    assert_eq!(l.width(&t), 72);
    assert_eq!(l.hit(&t, 3), 0);
    assert_eq!(l.hit(&t, 4), 0, "the left half is before");
    assert_eq!(l.hit(&t, 5), 1);
    assert_eq!(l.hit(&t, 500), 4);
    assert_eq!(l.fit(&t, 20), 2);
    assert_eq!(l.start_at(&t, 9), 2);
    // Tab stops: one is an interval, several are places.
    assert_eq!(Tabs { stops: &[40], every: 64 }.next(41), 80);
    assert_eq!(Tabs { stops: &[10, 30], every: 64 }.next(12), 30);
    assert_eq!(Tabs { stops: &[10, 30], every: 64 }.next(31), 64);
    // A surrogate pair is one place.
    let t = w("a\u{1F600}b");
    assert_eq!(fix(&t, 2), 1);
    assert_eq!(next(&t, 1), 3);
    assert_eq!(prev(&t, 3), 1);
}

#[test]
fn moves_and_words() {
    let t = w("one two\r\n  three");
    assert_eq!(next(&t, 7), 9, "a line break is one character");
    assert_eq!(prev(&t, 9), 7);
    assert_eq!(fix(&t, 8), 7);
    assert_eq!(word_right(&t, 0), 4);
    assert_eq!(word_right(&t, 4), 7);
    assert_eq!(word_right(&t, 7), 9);
    assert_eq!(word_left(&t, 9), 7);
    assert_eq!(word_left(&t, 7), 4);
    assert_eq!(word_left(&t, 16), 11);
    assert_eq!(word_at(&t, 1), (0, 4), "the word and its space");
    assert_eq!(word_at(&t, 10), (9, 11), "a run of spaces");
    assert!(is_number_char(b'7' as u16) && !is_number_char(b'a' as u16));
}

#[test]
fn a_word_drag_follows_r5() {
    // r5 `t-ed-dbl-drag`: "beta " (6..11) double-clicked, then dragged into
    // "gamma": 6..17; back before it: from its end to the word's start.
    let t: Vec<u16> = "alpha beta gamma delta epsilon".encode_utf16().collect();
    assert_eq!(word_at(&t, 8), (6, 11), "r5 ed-dbl-word 6,11");
    assert_eq!(word_drag(&t, (6, 11), 13), (6, 17), "r5 ed-dbl-drag 6,17");
    assert_eq!(word_drag(&t, (6, 11), 8), (6, 11), "inside the word");
    assert_eq!(word_drag(&t, (6, 11), 2), (11, 0), "before it");
    assert_eq!(word_drag(&t, (6, 11), 30), (6, 30), "past the end");
}

#[test]
fn selection_follows_em_setsel() {
    let t = w("hello");
    let mut st = State::new();
    set_sel(&mut st, &t, 1, 3);
    assert_eq!(st.sel(), (1, 3));
    set_sel(&mut st, &t, 4, 2);
    assert_eq!((st.anchor, st.caret, st.sel()), (4, 2, (2, 4)), "the caret at the end given");
    set_sel(&mut st, &t, 0, -1);
    assert_eq!(st.sel(), (0, 5), "0, -1 selects all");
    set_sel(&mut st, &t, -1, 0);
    assert_eq!(st.sel(), (5, 5), "-1 deselects, the caret stays");
    set_sel(&mut st, &t, 2, 99);
    assert_eq!(st.sel(), (2, 5));
}

#[test]
fn replace_and_undo_follow_r3() {
    let mut st = State::new();
    let (mut t, mut u) = (V::new(""), V::new(""));
    assert!(set_text(&mut st, &mut t, &mut u, &w("hello")));
    assert_eq!((st.sel(), st.modified, st.undo.kind), ((0, 0), 0, UNDO_NONE), "ctl-edit-getsel-pair 0 0");
    set_sel(&mut st, t.units(), 1, 3);
    assert_eq!(replace_sel(&mut st, &mut t, &mut u, &w("XY"), Kind::Other), Outcome::Changed { truncated: false });
    assert_eq!(t.s(), "hXYlo", "ctl-edit-text-after-replace");
    assert_eq!((st.undo.kind != UNDO_NONE, st.modified), (true, 1), "canundo 1, getmodify 1");
    assert!(undo(&mut st, &mut t, &mut u));
    assert_eq!(t.s(), "hello", "ctl-edit-text-after-undo");
    assert_eq!(st.sel(), (1, 3), "the restored text selected");
    // Undoing again redoes.
    assert!(undo(&mut st, &mut t, &mut u));
    assert_eq!(t.s(), "hXYlo");
    // Select all, type, backspace (ctl-edit-text-after-char, -backspace).
    set_sel(&mut st, t.units(), 0, -1);
    replace_sel(&mut st, &mut t, &mut u, &w("z"), Kind::Typing);
    assert_eq!(t.s(), "z");
    let c = st.caret as usize;
    st.anchor = prev(t.units(), c) as u32;
    replace_sel(&mut st, &mut t, &mut u, &[], Kind::Backspace);
    assert_eq!(t.s(), "");
    assert!(undo(&mut st, &mut t, &mut u));
    assert_eq!(t.s(), "hXYlo", "typing and its backspace are one record");
}

#[test]
fn typing_and_deleting_merge() {
    let mut st = State::new();
    let (mut t, mut u) = (V::new(""), V::new(""));
    set_text(&mut st, &mut t, &mut u, &w("ab"));
    set_sel(&mut st, t.units(), 2, 2);
    for c in "cde".encode_utf16() {
        replace_sel(&mut st, &mut t, &mut u, &[c], Kind::Typing);
    }
    assert_eq!((t.s().as_str(), st.undo.inserted), ("abcde", 3));
    assert!(undo(&mut st, &mut t, &mut u));
    assert_eq!(t.s(), "ab");
    // Backspaces in a row are one record.
    set_text(&mut st, &mut t, &mut u, &w("abcdef"));
    set_sel(&mut st, t.units(), 6, 6);
    for _ in 0..3 {
        let c = st.caret as usize;
        st.anchor = prev(t.units(), c) as u32;
        replace_sel(&mut st, &mut t, &mut u, &[], Kind::Backspace);
    }
    assert_eq!(t.s(), "abc");
    assert!(undo(&mut st, &mut t, &mut u));
    assert_eq!(t.s(), "abcdef");
    // Deletes at one place are one record.
    set_text(&mut st, &mut t, &mut u, &w("abcdef"));
    set_sel(&mut st, t.units(), 1, 1);
    for _ in 0..2 {
        st.caret = next(t.units(), st.anchor as usize) as u32;
        replace_sel(&mut st, &mut t, &mut u, &[], Kind::Delete);
    }
    assert_eq!(t.s(), "adef");
    assert!(undo(&mut st, &mut t, &mut u));
    assert_eq!(t.s(), "abcdef");
    // A change that cannot be undone empties the record.
    replace_sel(&mut st, &mut t, &mut u, &w("q"), Kind::NoUndo);
    assert!(!undo(&mut st, &mut t, &mut u));
}

#[test]
fn the_limit_follows_r3() {
    let mut st = State::new();
    assert_eq!(st.limit, 30000, "ctl-edit-limit-get-default 30000");
    let (mut t, mut u) = (V::new(""), V::new(""));
    st.limit = 3;
    set_text(&mut st, &mut t, &mut u, &w("abcdef"));
    assert_eq!(t.s(), "abcdef", "ctl-edit-text-over-limit-settext");
    set_sel(&mut st, t.units(), 6, 6);
    assert_eq!(replace_sel(&mut st, &mut t, &mut u, &w("g"), Kind::Typing), Outcome::Limit);
    assert_eq!(t.s(), "abcdef", "ctl-edit-text-after-char-over-limit");
    // An insertion longer than the room is cut.
    set_text(&mut st, &mut t, &mut u, &w("a"));
    set_sel(&mut st, t.units(), 1, 1);
    assert_eq!(replace_sel(&mut st, &mut t, &mut u, &w("bcd"), Kind::Other), Outcome::Changed { truncated: true });
    assert_eq!(t.s(), "abc");
    // No memory: nothing changes.
    let mut tight = V(w("ab"), 2);
    st.limit = 100;
    set_sel(&mut st, tight.units(), 2, 2);
    assert_eq!(replace_sel(&mut st, &mut tight, &mut u, &w("c"), Kind::Typing), Outcome::NoMemory);
    assert_eq!(tight.s(), "ab");
}

#[test]
fn scrolling_by_thirds() {
    let mut m = Mono;
    let mut l = lay(&mut m, None);
    let t = w("abcdefghijklmnopqrstuvwxyz");
    // A view 80 pixels wide: 10 characters.
    assert_eq!(scroll_single(&mut l, &t, 0, 9, 80), 0);
    let f = scroll_single(&mut l, &t, 0, 10, 80);
    assert!(f > 0 && 10 - f < 10, "the caret in view: {f}");
    assert_eq!(scroll_single(&mut l, &t, 20, 18, 80), 15, "a third back past the caret");
    // Text that no longer fills the view scrolls back.
    let short = w("abcdef");
    assert_eq!(scroll_single(&mut l, &short, 4, 6, 80), 0);
    assert_eq!(scroll_x(0, 100, 80), 47);
    assert_eq!(scroll_x(60, 10, 80), 0);
    assert_eq!(scroll_lines(0, 5, 3), 3);
    assert_eq!(scroll_lines(4, 2, 3), 2);
}

mod scroll_bars {
    use crate::scroll::*;

    #[test]
    fn a_controls_bar_follows_r3() {
        let mut b = Bar::default();
        assert_eq!(b, Bar::default(), "ctl-sb-default: all zero");
        assert_eq!(b.set(SIF_ALL, 0, 100, 10, 95), 91, "ctl-sb-setinfo 91");
        assert_eq!((b.min, b.max, b.page, b.pos, b.track), (0, 100, 10, 91, 91), "ctl-sb-after-set");
        assert_eq!(b.set(SIF_POS, 0, 0, 0, 50), 50, "ctl-sb-getpos 50");
        assert_eq!(b.set(SIF_POS, 0, 0, 0, 500), 91, "ctl-sb-getpos-after-over 91");
        b.set(SIF_RANGE, 5, 7, 0, 0);
        assert_eq!((b.min, b.max, b.page, b.pos, b.track), (5, 7, 3, 5, 5), "ctl-sb-after-setrange");
        // An inverted range is empty.
        let mut c = Bar::default();
        c.set(SIF_RANGE, 10, 3, 0, 0);
        assert_eq!((c.min, c.max), (10, 10));
    }

    #[test]
    fn a_windows_bar_shows_and_hides_as_r3() {
        let mut b = Bar::window();
        assert_eq!((b.min, b.max), (0, 100), "ctl-win-vscroll-default");
        assert_eq!(b.set(SIF_RANGE | SIF_PAGE | SIF_POS, 0, 200, 50, 30), 30, "ctl-win-setinfo 30");
        assert_eq!(after_set(&mut b, SIF_RANGE, false), Shown::Show, "ctl-win-nv-style-after-set");
        assert_eq!(after_set(&mut b, SIF_RANGE, true), Shown::Keep);
        b.set(SIF_PAGE, 0, 0, 300, 0);
        assert_eq!(b.page, 201, "the page fits the range");
        assert_eq!(after_set(&mut b, SIF_PAGE, true), Shown::Hide, "ctl-win-style-page-covers");
        assert_eq!(after_set(&mut b, SIF_PAGE | SIF_DISABLENOSCROLL, false), Shown::Keep, "-disablenoscroll");
        assert_eq!(after_set(&mut b, SIF_PAGE | SIF_DISABLENOSCROLL, true), Shown::Keep);
        assert_eq!(b.disabled, DISABLE_BOTH, "disabled, not hidden");
    }

    #[test]
    fn parts_and_hits() {
        let mut b = Bar::window();
        b.set(SIF_ALL, 0, 99, 25, 0);
        // 200 long, 17 thick: 166 of track, a quarter of it the thumb.
        let p = parts(&b, 200, 17);
        assert_eq!((p.arrow, p.thumb), (17, (17, 58)));
        assert_eq!(hit(&p, 3), Some(0));
        assert_eq!(hit(&p, 199), Some(1));
        assert_eq!(hit(&p, 30), Some(5));
        assert_eq!(hit(&p, 100), Some(3));
        b.set(SIF_POS, 0, 0, 0, 75);
        let p = parts(&b, 200, 17);
        assert_eq!(p.thumb, (142, 183), "at the end");
        assert_eq!(hit(&p, 100), Some(2));
        assert_eq!(pos_at(&b, &p, 142), 75);
        assert_eq!(pos_at(&b, &p, 17), 0);
        // A bar that cannot scroll has no thumb; a short one halves its arrows.
        b.set(SIF_PAGE, 0, 0, 500, 0);
        let p = parts(&b, 20, 17);
        assert_eq!((p.arrow, p.thumb.0 == p.thumb.1), (10, true));
        assert_eq!(hit(&p, 12), Some(1));
    }

    #[test]
    fn wheel_fractions_scroll_lines_as_r5() {
        // r5 ed-multi-wheel-40x3 and ls-wheel-40x3: three turns of -40 with
        // three lines a notch scroll a line each.
        let mut rest = 0;
        assert_eq!(
            [wheel_lines(&mut rest, -40, 3), wheel_lines(&mut rest, -40, 3), wheel_lines(&mut rest, -40, 3)],
            [1, 1, 1]
        );
        assert_eq!(rest, 0);
        assert_eq!(wheel_lines(&mut rest, 120, 3), -3, "a notch up");
        assert_eq!(wheel_lines(&mut rest, -20, 3), 0, "half a line kept");
        assert_eq!(rest, -60);
        assert_eq!(wheel_lines(&mut rest, -20, 3), 1, "the rest adds up");
        assert_eq!(wheel_lines(&mut rest, -20, 3), 0);
        assert_eq!(wheel_lines(&mut rest, 30, 3), 0, "the other way drops the rest");
        assert_eq!(rest, 90);
        assert_eq!(wheel_lines(&mut rest, -120, 0), 0, "no lines a notch");
        assert_eq!(rest, 0);
    }

    #[test]
    fn a_thumb_far_beside_its_bar_goes_back() {
        // r5 t-sb-ctl-thumb-away: 150 pixels beside a 17-pixel bar.
        assert!(thumb_follows(0, 17) && thumb_follows(16, 17) && thumb_follows(40, 17));
        assert!(thumb_follows(-40, 17) && thumb_follows(84, 17));
        assert!(!thumb_follows(150 - 8, 17), "r5: back to 0");
        assert!(!thumb_follows(-68, 17) && !thumb_follows(85, 17));
    }
}

mod list_boxes {
    use super::std::string::String;
    use super::std::vec::Vec;
    use crate::listbox::*;
    use core::cmp::Ordering;

    fn ci(a: &str, b: &str) -> Ordering {
        a.to_lowercase().cmp(&b.to_lowercase())
    }

    #[test]
    fn sorted_adds_and_inserts_follow_r3() {
        // ctl-lb-add-*: pear 0, apple 0, Fig 1; insert zzz at 1.
        let mut items: Vec<String> = Vec::new();
        let mut s = Sel::default();
        let add = |items: &mut Vec<String>, s: &mut Sel, t: &str| {
            let at = sorted_pos(items.len() as u32, |i| ci(t, &items[i as usize]));
            items.insert(at as usize, t.into());
            inserted(s, at);
            at
        };
        assert_eq!(add(&mut items, &mut s, "pear"), 0);
        assert_eq!(add(&mut items, &mut s, "apple"), 0);
        assert_eq!(add(&mut items, &mut s, "Fig"), 1);
        items.insert(1, "zzz".into());
        inserted(&mut s, 1);
        assert_eq!(items, ["apple", "zzz", "Fig", "pear"], "ctl-lb-item-*");
        assert_eq!(s.count, 4);
        // Equal items: the new one after them.
        assert_eq!(sorted_pos(2, |_| Ordering::Equal), 2);
        // ctl-lb-find "fi" and -find-exact "fig": 2.
        let pre = |p: &str| search(-1, 4, |i| items[i as usize].to_lowercase().starts_with(p));
        assert_eq!(pre("fi"), Some(2));
        assert_eq!(search(-1, 4, |i| items[i as usize].eq_ignore_ascii_case("fig")), Some(2));
        assert_eq!(pre("pe"), Some(3), "ctl-lb-select 3");
        assert_eq!(search(3, 4, |i| items[i as usize].starts_with('a')), Some(0), "wraps");
        assert_eq!(search(-1, 0, |_| true), None);
    }

    #[test]
    fn selection_follows_inserts_and_deletes() {
        let mut s = Sel { count: 4, caret: 2, anchor: 1, single: 2, top: 0 };
        inserted(&mut s, 0);
        assert_eq!((s.count, s.caret, s.anchor, s.single), (5, 3, 2, 3));
        deleted(&mut s, 3);
        assert_eq!((s.count, s.caret, s.single), (4, 3, -1), "the selected item went");
        deleted(&mut s, 0);
        assert_eq!((s.count, s.caret, s.anchor), (3, 2, 1));
        for _ in 0..3 {
            deleted(&mut s, 0);
        }
        assert_eq!((s.count, s.caret, s.top), (0, -1, 0));
    }

    #[test]
    fn views_and_keys() {
        assert_eq!(top_for(0, 6, 4), 3);
        assert_eq!(top_for(5, 2, 4), 2);
        assert_eq!(top_for(2, 4, 4), 2);
        assert_eq!(max_top(10, 4), 6);
        assert_eq!(integral(78, 16), 64);
        assert_eq!(integral(10, 16), 16);
        assert_eq!(key_target(-1, 0x28, 5, 3), Some(0));
        assert_eq!(key_target(2, 0x26, 5, 3), Some(1));
        assert_eq!(key_target(0, 0x22, 5, 3), Some(2));
        assert_eq!(key_target(1, 0x23, 5, 3), Some(4));
        assert_eq!(key_target(4, 0x28, 5, 3), Some(4));
        assert_eq!(key_target(0, 0x41, 5, 3), None);
    }

    #[test]
    fn a_drag_held_outside_steps_as_r5() {
        // r5 t-ls-drag-below-hold: 12 items, 6 shown; held below, one item
        // past the view each step, up to a11 at the end.
        assert_eq!(drag_step(0, 6, 12, true), Some(6));
        assert_eq!(drag_step(6, 6, 12, true), Some(11));
        assert_eq!(drag_step(3, 6, 12, false), Some(2));
        assert_eq!(drag_step(0, 6, 12, false), Some(0));
        assert_eq!(drag_step(0, 6, 0, true), None);
    }
}

mod dialogs {
    use super::std::vec::Vec;
    use crate::dialog::*;

    /// The probe's template (m9_focus_probe.c build_template).
    fn probe_template() -> Vec<u16> {
        let mut t: Vec<u16> = Vec::new();
        let dw = |t: &mut Vec<u16>, v: u32| {
            t.push(v as u16);
            t.push((v >> 16) as u16);
        };
        let s = |t: &mut Vec<u16>, x: &str| {
            t.extend(x.encode_utf16());
            t.push(0);
        };
        dw(&mut t, 0x80C8_00C0);
        dw(&mut t, 0);
        t.extend([11, 10, 10, 220, 130, 0, 0]);
        s(&mut t, "Probe Dialog");
        t.push(8);
        s(&mut t, "MS Shell Dlg");
        let items: [(u32, [i16; 4], u16, u16, &str); 11] = [
            (0x5000_0000, [7, 7, 40, 8], 200, 0x82, "&Name:"),
            (0x5081_0080, [50, 5, 100, 12], 201, 0x81, "abc"),
            (0x5081_0080, [50, 20, 40, 12], 202, 0x81, "17"),
            (0x5001_0003, [7, 36, 60, 10], 203, 0x80, "Check"),
            (0x5003_0009, [7, 50, 40, 10], 204, 0x80, "R1"),
            (0x5000_0009, [50, 50, 40, 10], 205, 0x80, "R2"),
            (0x50A3_0003, [110, 36, 60, 40], 206, 0x83, ""),
            (0x5021_0003, [7, 80, 80, 60], 207, 0x85, ""),
            (0x5000_0000, [100, 82, 60, 10], 208, 0x84, ""),
            (0x5003_0001, [40, 108, 50, 14], 1, 0x80, "OK"),
            (0x5001_0000, [110, 108, 50, 14], 2, 0x80, "Cancel"),
        ];
        for (style, r, id, atom, text) in items {
            if t.len() % 2 == 1 {
                t.push(0);
            }
            dw(&mut t, style);
            dw(&mut t, 0);
            t.extend(r.map(|v| v as u16));
            t.push(id);
            t.extend([0xFFFF, atom]);
            s(&mut t, text);
            t.push(0);
        }
        t
    }

    #[test]
    fn the_probes_template_reads_as_r3_shows() {
        let t = probe_template();
        let h = header(t.as_slice());
        assert!(!h.ex);
        assert_eq!((h.count, h.cx, h.cy), (11, 220, 130));
        let f = h.font.unwrap();
        assert_eq!((f.points, f.weight), (8, 400), "dlg-font-weight 400");
        let mut at = h.items;
        let mut ids = Vec::new();
        for _ in 0..h.count {
            let it = item(t.as_slice(), false, at);
            ids.push(it.id);
            if it.id == 201 {
                assert_eq!(it.class, Name::Ordinal(0x81));
                assert_eq!(class_name(0x81), Some("Edit"));
                assert!(matches!(it.title, Name::Text { len: 3, .. }));
            }
            at = it.next;
        }
        assert_eq!(ids, [200, 201, 202, 203, 204, 205, 206, 207, 208, 1, 2]);
    }

    /// A DLGTEMPLATEEX (dlgVer 1, signature 0xFFFF, help ID, extended
    /// style, style, item count, x, y, cx, cy; menu, class and title; with
    /// DS_SETFONT the point size, weight, italic and charset bytes and the
    /// face) and two DLGITEMTEMPLATEEX items (help ID, extended style,
    /// style, x, y, cx, cy, a 32-bit ID, class, title, creation data), as
    /// "DLGTEMPLATEEX structure" and "DLGITEMTEMPLATEEX structure"
    /// (Microsoft Learn) lay them out, built here word by word.
    #[test]
    fn an_extended_template_reads_field_by_field() {
        let mut t: Vec<u16> = Vec::new();
        let dw = |t: &mut Vec<u16>, v: u32| {
            t.push(v as u16);
            t.push((v >> 16) as u16);
        };
        let s = |t: &mut Vec<u16>, x: &str| {
            t.extend(x.encode_utf16());
            t.push(0);
        };
        t.extend([1, 0xFFFF]);
        dw(&mut t, 0x1234_5678); // helpID
        dw(&mut t, 0x0000_0100); // exStyle
        dw(&mut t, 0x80C8_00C0 | DS_SETFONT); // style
        t.extend([2, (-5i16) as u16, 6, 300, 200]);
        t.extend([0xFFFF, 77]); // menu ordinal
        s(&mut t, "MyClass");
        s(&mut t, "Title");
        t.extend([9, 700, 0x0201]); // points, weight, italic 1 and charset 2
        s(&mut t, "Tahoma");
        let h = header(t.as_slice());
        assert!(h.ex);
        assert_eq!((h.help_id, h.ex_style, h.style), (0x1234_5678, 0x100, 0x80C8_00C0 | DS_SETFONT));
        assert_eq!((h.count, h.x, h.y, h.cx, h.cy), (2, -5, 6, 300, 200));
        assert_eq!(h.menu, Name::Ordinal(77));
        assert_eq!(h.class, Name::Text { at: 30, len: 7 });
        assert_eq!(h.title, Name::Text { at: 46, len: 5 });
        let f = h.font.unwrap();
        assert_eq!((f.points, f.weight, f.italic, f.charset), (9, 700, true, 2));
        assert_eq!(f.face, Name::Text { at: 64, len: 6 });
        assert_eq!(h.items, 80, "aligned to 4 after the face's NUL at 76");
        while t.len() * 2 < h.items {
            t.push(0);
        }
        // Item 1: a class ordinal, a text title, 3 bytes of creation data.
        dw(&mut t, 0xAAAA_0001); // helpID
        dw(&mut t, 0x0000_0200); // exStyle
        dw(&mut t, 0x5001_0000); // style
        t.extend([1, 2, (-3i16) as u16, 4]);
        dw(&mut t, 0x0001_0005); // a 32-bit ID
        t.extend([0xFFFF, 0x80]);
        s(&mut t, "OK");
        t.extend([3, 0x2211, 0x0033]);
        let it = item(t.as_slice(), true, h.items);
        assert_eq!((it.help_id, it.ex_style, it.style), (0xAAAA_0001, 0x200, 0x5001_0000));
        assert_eq!((it.x, it.y, it.cx, it.cy, it.id), (1, 2, -3, 4, 0x0001_0005));
        assert_eq!(it.class, Name::Ordinal(0x80));
        assert_eq!(it.title, Name::Text { at: h.items + 28, len: 2 });
        assert_eq!((it.data_len, it.data_at), (3, h.items + 36));
        assert_eq!(it.next, h.items + 40, "the data's 3 bytes, aligned to 4");
        while t.len() * 2 < it.next {
            t.push(0);
        }
        // Item 2: a text class, an ordinal title, no creation data.
        dw(&mut t, 0);
        dw(&mut t, 0);
        dw(&mut t, 0x5000_0000);
        t.extend([7, 8, 9, 10]);
        dw(&mut t, 42);
        s(&mut t, "Edit");
        t.extend([0xFFFF, 0x55, 0]);
        let it2 = item(t.as_slice(), true, it.next);
        assert_eq!((it2.x, it2.y, it2.cx, it2.cy, it2.id), (7, 8, 9, 10, 42));
        assert_eq!(it2.class, Name::Text { at: it.next + 24, len: 4 });
        assert_eq!(it2.title, Name::Ordinal(0x55));
        assert_eq!((it2.data_len, it2.next), (0, it.next + 40));
        // A DLGTEMPLATE item keeps a 16-bit ID right after cy.
        let plain: [u16; 12] = [0x0001, 0x5000, 0, 0, 1, 2, 3, 4, 0xBEEF, 0, 0, 0];
        let p = item(plain.as_slice(), false, 0);
        assert_eq!((p.style, p.id, p.class, p.title, p.next), (0x5000_0001, 0xBEEF, Name::None, Name::None, 24));
    }

    #[test]
    fn dialog_units_follow_r3() {
        // Base units 6 by 13 (dlg-mapdialogrect-4-8 6,13).
        let r = |v: [i32; 4]| {
            [to_pixels(v[0], 6, true), to_pixels(v[1], 13, false), to_pixels(v[2], 6, true), to_pixels(v[3], 13, false)]
        };
        assert_eq!(r([4, 8, 4, 8]), [6, 13, 6, 13]);
        assert_eq!(r([7, 7, 47, 15]), [11, 11, 71, 24], "dlg-item-Lbl");
        assert_eq!(r([50, 5, 150, 17]), [75, 8, 225, 28], "dlg-item-Ed");
        assert_eq!(r([0, 0, 220, 130]), [0, 0, 330, 211], "dlg-client");
        assert_eq!(mul_div(-7, 6, 4), -11);
        assert_eq!(base_x(312), 6);
    }

    #[test]
    fn tab_and_group_order_follow_r3() {
        let c = |style: u32| Ctl { style, usable: true };
        let ctls = [
            c(0),
            c(WS_TABSTOP),
            c(WS_TABSTOP),
            c(WS_TABSTOP),
            c(WS_TABSTOP | WS_GROUP),
            c(0),
            c(WS_TABSTOP | WS_GROUP),
            c(WS_TABSTOP),
            c(0),
            c(WS_TABSTOP | WS_GROUP),
            c(WS_TABSTOP),
        ];
        assert_eq!(next_tab(&ctls, None, false), Some(1), "dlg-nexttab-from-null Ed");
        assert_eq!(next_tab(&ctls, Some(1), false), Some(2), "-from-ed Num");
        assert_eq!(next_tab(&ctls, Some(1), true), Some(10), "-prev-from-ed Cancel");
        assert_eq!(next_tab(&ctls, Some(10), false), Some(1), "-from-cancel Ed");
        assert_eq!(next_group(&ctls, 4, false), 5, "dlg-nextgroup-from-r1 R2");
        assert_eq!(next_group(&ctls, 5, false), 4, "-from-r2 R1");
        assert_eq!(next_group(&ctls, 4, true), 5, "-prev-from-r1 R2");
        let mut off = ctls;
        off[2].usable = false;
        assert_eq!(next_tab(&off, Some(1), false), Some(3), "a disabled control is skipped");
    }

    #[test]
    fn item_numbers_follow_r3() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        assert_eq!(item_int(&w("17"), true), (17, true));
        assert_eq!(item_int(&w("-5"), true), (4294967291, true));
        assert_eq!(item_int(&w("-5"), false), (0, false));
        assert_eq!(item_int(&w(" 12a"), true), (12, false));
        assert_eq!(item_int(&w("99999999999"), true), (0, false));
        assert_eq!(item_int(&w(""), true), (0, false));
        assert_eq!(item_int(&w("4294967295"), false), (u32::MAX, true));
    }
}

mod image_lists {
    use crate::imagelist::*;

    #[test]
    fn version_5_is_a_row_and_version_6_a_column() {
        assert_eq!(cell(1, 16, 16, false), (16, 0));
        assert_eq!(cell(1, 16, 16, true), (0, 16));
        assert_eq!(bitmap_size(4, 16, 16, false), (64, 16));
        assert_eq!(bitmap_size(4, 16, 16, true), (16, 64));
        assert_eq!(bitmap_size(0, 16, 16, true), (16, 16));
    }

    #[test]
    fn growth_and_indexes_follow_run_r3() {
        assert_eq!(grown(4, 0, 2, 4), 4);
        assert_eq!(grown(4, 4, 1, 4), 8);
        assert_eq!(grown(4, 3, 9, 0), 12);
        assert_eq!(images_in(32, 16), 2);
        assert_eq!(images_in(15, 16), 0);
        assert_eq!(images_in(32, 0), 0);
        // cc-il-replaceicon-append 4, -0 0, -bad -1 (99 of 5).
        assert_eq!(replace_target(-1, 4), Some((4, true)));
        assert_eq!(replace_target(0, 5), Some((0, false)));
        assert_eq!(replace_target(99, 5), None);
        assert_eq!(replace_target(-2, 5), None);
        assert!(valid(0, 1) && !valid(1, 1) && !valid(-1, 1));
    }

    #[test]
    fn masks_and_strides() {
        // Magenta: RGB(255, 0, 255) is 0x00FF00FF either way round.
        assert!(masked(0x00FF_00FF, 0x00FF_00FF));
        // Pure red in memory (0x00FF0000) is COLORREF 0x000000FF.
        assert!(masked(0x00FF_0000, 0x0000_00FF));
        assert!(!masked(0x00FF_0000, 0x00FF_0000));
        assert!(masked(0xFF00_00FF, 0x00FF_0000), "the alpha byte is ignored");
        assert_eq!((mono_stride(16), mono_stride(33), mono_stride(0)), (4, 8, 0));
    }
}

mod icons {
    use crate::icons::*;

    fn im(w: u32, bits: u16, missing: bool) -> Image {
        Image { w, h: w, bits, missing }
    }

    fn pick(set: &[Image], size: u32) -> Option<usize> {
        scale_down_choice(set.len(), |i| set[i], size, size)
    }

    #[test]
    fn the_smallest_larger_image_is_scaled_down() {
        let set = [im(24, 32, false), im(48, 32, false), im(16, 32, false)];
        // LoadImage's closest size would be 24 for 32; scaling down takes 48.
        assert_eq!(pick(&set, 32), Some(1));
        assert_eq!(pick(&set, 24), Some(0), "an exact size");
        assert_eq!(pick(&set, 17), Some(0));
        assert_eq!(pick(&set, 8), Some(2));
        // Nothing larger: the largest.
        assert_eq!(pick(&set, 64), Some(1));
        // A size covers only when both sides do.
        assert_eq!(scale_down_choice(set.len(), |i| set[i], 20, 40), Some(1));
    }

    #[test]
    fn colour_depth_breaks_ties_and_missing_images_are_left_out() {
        let set = [im(48, 4, false), im(48, 32, false), im(48, 8, false)];
        assert_eq!(pick(&set, 32), Some(1));
        // D441: a 256-pixel image (PNG in practice) covers 64; without it
        // (missing), the largest left.
        let set = [im(256, 32, false), im(48, 32, false), im(32, 32, false)];
        assert_eq!(pick(&set, 64), Some(0));
        let set = [im(256, 32, true), im(48, 32, false), im(32, 32, false)];
        assert_eq!(pick(&set, 64), Some(1), "the 256 is missing: the largest left");
        assert_eq!(pick(&[im(256, 32, true)], 16), None);
        assert_eq!(pick(&[], 16), None);
        assert_eq!((dir_size(0), dir_size(48)), (256, 48));
    }
}

mod themes {
    use crate::theme::*;

    fn args(target: Option<Rect>, duration: u32) -> AnimationArgs {
        AnimationArgs { target, format: 0, paint: None, animation: Some((ANIMATION_PARAMS_SIZE, duration)) }
    }

    const R: Rect = Rect { l: 0, t: 0, r: 30, b: 20 };

    #[test]
    fn the_animation_buffer_is_the_target_rectangle() {
        let b = animation_buffer(&args(Some(R), 0)).unwrap();
        assert_eq!((b.format, b.width, b.height, b.animated), (Format::Compatible, 30, 20, false));
        let inner = Rect { l: 5, t: 6, r: 15, b: 16 };
        let b = animation_buffer(&args(Some(inner), 200)).unwrap();
        assert_eq!((b.width, b.height, b.target, b.animated), (10, 10, inner, true));
        // Left of and above the DC's origin too (D438).
        let before = Rect { l: -4, t: -2, r: 3, b: 9 };
        assert_eq!(animation_buffer(&args(Some(before), 0)).map(|b| (b.width, b.height)), Ok((7, 11)));
        // As large as a size can say, and one more each way (D1357).
        let wide = Rect { l: -1, t: 0, r: i32::MAX - 1, b: 9 };
        assert_eq!(animation_buffer(&args(Some(wide), 0)).map(|b| b.width), Ok(i32::MAX));
        for r in [Rect { l: -1, t: 0, r: i32::MAX, b: 9 }, Rect { l: 0, t: i32::MIN, r: 9, b: i32::MAX }] {
            assert_eq!(animation_buffer(&args(Some(r), 0)), Err(Refusal::TooLarge));
        }
        for (raw, f) in [(1, Format::Dib), (2, Format::TopDownDib), (3, Format::TopDownMonoDib)] {
            let a = AnimationArgs { format: raw, ..args(Some(R), 0) };
            assert_eq!(animation_buffer(&a).unwrap().format, f);
        }
    }

    #[test]
    fn bad_animation_arguments_are_refused() {
        assert_eq!(animation_buffer(&args(None, 0)), Err(Refusal::BadArgument));
        let a = AnimationArgs { animation: None, ..args(Some(R), 0) };
        assert_eq!(animation_buffer(&a), Err(Refusal::BadArgument));
        let a = AnimationArgs { animation: Some((12, 0)), ..args(Some(R), 0) };
        assert_eq!(animation_buffer(&a), Err(Refusal::BadArgument));
        let a = AnimationArgs { format: 4, ..args(Some(R), 0) };
        assert_eq!(animation_buffer(&a), Err(Refusal::BadArgument));
        let a = AnimationArgs { paint: Some(16), ..args(Some(R), 0) };
        assert_eq!(animation_buffer(&a), Err(Refusal::BadArgument));
        let a = AnimationArgs { paint: Some(PAINT_PARAMS_SIZE), ..args(Some(R), 0) };
        assert!(animation_buffer(&a).is_ok());
        assert_eq!(animation_buffer(&args(Some(Rect { l: 3, t: 0, r: 3, b: 9 }), 0)), Err(Refusal::Empty));
    }
}

mod dwm_attributes {
    use crate::dwm::*;

    #[test]
    fn settable_attributes_take_four_bytes_and_more() {
        assert_eq!(set_attribute(20, 4, || 1), Ok(Effect::Restriction("dwm-frame-rendering")));
        assert_eq!(set_attribute(19, 4, || 1), Ok(Effect::Restriction("dwm-frame-rendering")));
        assert_eq!(set_attribute(20, 4, || 0), Ok(Effect::None), "the default asks for nothing");
        assert_eq!(set_attribute(20, 2, || 1), Err(Refusal::InvalidArg));
        // Native run D45.
        assert_eq!(set_attribute(20, 8, || 1), Ok(Effect::Restriction("dwm-frame-rendering")));
        for id in [17, 34, 35, 36] {
            assert_eq!(set_attribute(id, 8, || 0), Err(Refusal::InvalidArg), "attribute {id}");
        }
        assert_eq!(set_attribute(2, 4, || 2), Ok(Effect::Restriction("dwm-frame-rendering")));
        assert_eq!(set_attribute(2, 4, || 3), Ok(Effect::Restriction("dwm-frame-rendering")));
        assert_eq!(set_attribute(3, 4, || 7), Ok(Effect::Restriction("dwm-transitions")));
        assert_eq!(set_attribute(11, 4, || 1), Ok(Effect::Restriction("dwm-taskbar-preview")));
        assert_eq!(set_attribute(13, 4, || 1), Ok(Effect::NotImplemented));
        assert_eq!(set_attribute(13, 4, || 0), Ok(Effect::None));
        assert_eq!(name(20), Some("DWMWA_USE_IMMERSIVE_DARK_MODE"));
    }

    /// Native run r1 of m9_version_probe (10.0.26100, D599): the
    /// attributes that take a zero DWORD, and the answers of the others.
    #[test]
    fn a_zero_dword_is_answered_as_r1_shows() {
        let settable = [2, 3, 4, 6, 7, 10, 11, 12, 13, 16, 17, 19, 20, 33, 34, 35, 36, 38, 39];
        for id in 0..=48 {
            let want = if settable.contains(&id) {
                Ok(if (34..=36).contains(&id) { Effect::Restriction("dwm-frame-rendering") } else { Effect::None })
            } else if [5, 9, 40].contains(&id) {
                Err(Refusal::TooSmall)
            } else {
                Err(Refusal::InvalidArg)
            };
            assert_eq!(set_attribute(id, 4, || 0), want, "attribute {id}");
        }
    }

    #[test]
    fn windows_11_attributes() {
        assert_eq!(set_attribute(17, 4, || 1), Ok(Effect::Restriction("dwm-backdrop")));
        assert_eq!(set_attribute(33, 4, || 3), Ok(Effect::Restriction("dwm-frame-rendering")));
        // Native runs D40, D45 and D46: the corners' values end at 4, a backdrop's do not, and a colour has 24 bits.
        assert_eq!(set_attribute(33, 4, || 4), Ok(Effect::Restriction("dwm-frame-rendering")));
        assert_eq!(set_attribute(33, 4, || 5), Err(Refusal::InvalidArg));
        assert_eq!(set_attribute(34, 4, || 0x0100_0000), Err(Refusal::InvalidArg));
        assert_eq!(set_attribute(36, 4, || 0xFFFF_FFFE), Err(Refusal::InvalidArg), "a text has a colour");
        assert_eq!(set_attribute(34, 4, || 0xFFFF_FFFF), Ok(Effect::None), "DWMWA_COLOR_DEFAULT");
        assert_eq!(set_attribute(35, 4, || 0xFFFF_FFFE), Ok(Effect::Restriction("dwm-frame-rendering")));
        assert_eq!(set_attribute(36, 4, || 0x00FF_0000), Ok(Effect::Restriction("dwm-frame-rendering")));
        assert_eq!(set_attribute(38, 4, || 4), Ok(Effect::Restriction("dwm-backdrop")));
        assert_eq!(set_attribute(38, 4, || 5), Ok(Effect::Restriction("dwm-backdrop")));
        assert_eq!(set_attribute(39, 4, || 1), Ok(Effect::NotImplemented));
        assert_eq!(set_attribute(5, 16, || 0), Err(Refusal::InvalidArg), "get-only, with a RECT's size");
        for (size, want) in
            [(3, Err(Refusal::InvalidArg)), (15, Err(Refusal::TooSmall)), (16, Err(Refusal::InvalidArg))]
        {
            assert_eq!(set_attribute(9, size, || 0), want, "{size} bytes");
        }
        for (size, v, want) in [
            (3, 0, Err(Refusal::InvalidArg)),
            (5, 0, Err(Refusal::TooSmall)),
            (8, 0, Ok(Effect::None)),
            (8, 1, Err(Refusal::InvalidArg)),
        ] {
            assert_eq!(set_attribute(40, size, || v), want, "{size} bytes of {v}");
        }
        assert_eq!(name(38), Some("DWMWA_SYSTEMBACKDROP_TYPE"));
    }

    #[test]
    fn get_only_windows_10_only_and_unknown_attributes_are_refused() {
        for id in [0, 1, 8, 14, 15, 18, 21, 32, 37, 41, u32::MAX] {
            assert_eq!(set_attribute(id, 4, || 0), Err(Refusal::InvalidArg), "attribute {id}");
            assert_eq!(name(id), None);
        }
    }

    #[test]
    fn frame_extension_and_colorization() {
        assert!(!extends_frame([0; 4]));
        assert!(extends_frame([0, 0, 25, 0]));
        assert!(extends_frame([-1; 4]));
        assert_eq!(COLORIZATION, (0xE300_6FC4, true), "10.0.26100's default (D606)");
    }
}

mod tab_layout {
    use super::std;
    use crate::tabs::*;
    use crate::theme::Rect;
    use std::vec::Vec;

    fn metrics(style: u32, width: i32) -> Metrics {
        Metrics { width, height: 200, style, tab_height: 20, fixed_width: 0, min_width: MIN_WIDTH, first: 0, arrow: 16 }
    }

    fn lay(m: &Metrics, widths: &[i32], sel: Option<usize>) -> (Placed, Vec<Rect>) {
        let mut out = std::vec![Rect::default(); widths.len()];
        let p = layout(m, widths.len(), sel, &|i| widths[i], &mut |i, r| out[i] = r);
        (p, out)
    }

    #[test]
    fn a_single_line_sits_side_by_side_after_the_edge() {
        let (p, r) = lay(&metrics(0, 400), &[60, 80, 50], Some(0));
        assert_eq!(p, Placed { rows: 1, scroll: false, first: 0 });
        assert_eq!(r[0], Rect { l: EDGE, t: EDGE, r: EDGE + 60, b: EDGE + 20 });
        assert_eq!(r[1].l, r[0].r);
        assert_eq!(r[2].l, r[1].r);
        // The minimum width (TCM_SETMINTABWIDTH) widens a narrow tab.
        let (_, r) = lay(&metrics(0, 400), &[10], None);
        assert_eq!(r[0].width(), MIN_WIDTH);
    }

    #[test]
    fn a_long_single_line_scrolls_from_the_first_tab_shown() {
        let mut m = metrics(0, 200);
        let w = [80, 80, 80, 80];
        let (p, r) = lay(&m, &w, None);
        assert!(p.scroll);
        assert_eq!(r[0].l, EDGE);
        m.first = 2;
        let (p, r) = lay(&m, &w, None);
        assert_eq!(p.first, 2);
        assert_eq!(r[2].l, EDGE);
        assert!(r[0].r <= 0, "the hidden tabs sit before the control");
        assert!(more_right(&metrics(0, 200), 4, 0, &|i| w[i]));
        assert!(!more_right(&metrics(0, 200), 4, 3, &|i| w[i]));
        let (left, right) = arrows(&m);
        assert_eq!(right.r, 200);
        assert_eq!(left.r, right.l);
    }

    #[test]
    fn multiline_rows_stretch_and_the_selected_row_moves_next_to_the_panel() {
        let m = metrics(TCS_MULTILINE, 204);
        let w = [80, 80, 80, 80, 80];
        // Two tabs a row: 3 rows.
        let (p, r) = lay(&m, &w, Some(0));
        assert_eq!(p.rows, 3);
        // Stretched to fill the 200 pixels of room (TCS_RAGGEDRIGHT off).
        assert_eq!(r[0].width() + r[1].width(), 200);
        // Tab 0's row is the panel's neighbour: the lowest.
        assert!(r[0].t > r[2].t && r[0].t > r[4].t);
        let (_, r) = lay(&m, &w, Some(4));
        assert!(r[4].t > r[0].t);
        // Ragged right keeps the widths.
        let (_, r) = lay(&metrics(TCS_MULTILINE | TCS_RAGGEDRIGHT, 204), &w, Some(0));
        assert_eq!(r[0].width(), 80);
        // Buttons do not rotate rows.
        let (_, r) = lay(&metrics(TCS_MULTILINE | TCS_BUTTONS, 204), &w, Some(4));
        assert!(r[4].t > r[0].t);
        let (_, r) = lay(&metrics(TCS_MULTILINE | TCS_BUTTONS, 204), &w, Some(0));
        assert_eq!(r[0].t, 0);
    }

    #[test]
    fn bottom_and_vertical_tabs_turn_the_layout() {
        let (_, r) = lay(&metrics(TCS_BOTTOM, 400), &[60], None);
        assert_eq!(r[0].b, 200 - EDGE);
        let (_, r) = lay(&metrics(TCS_VERTICAL, 400), &[60], None);
        assert_eq!(r[0], Rect { l: EDGE, t: EDGE, r: EDGE + 20, b: EDGE + 60 });
        let (_, r) = lay(&metrics(TCS_VERTICAL | TCS_BOTTOM, 400), &[60], None);
        assert_eq!(r[0].r, 400 - EDGE);
    }

    #[test]
    fn fixed_width_tabs_take_the_size_set() {
        let mut m = metrics(TCS_FIXEDWIDTH, 400);
        m.fixed_width = 70;
        let (_, r) = lay(&m, &[10, 300], None);
        assert_eq!((r[0].width(), r[1].width()), (70, 70));
    }

    #[test]
    fn adjust_rect_round_trips_and_keeps_the_display_below_the_tabs() {
        let m = metrics(0, 400);
        let w = Rect { l: 0, t: 0, r: 400, b: 200 };
        let d = adjust(&m, 1, w, false);
        assert!(d.t >= EDGE + 20 && d.l > 0 && d.r < 400 && d.b < 200);
        assert_eq!(adjust(&m, 1, d, true), w);
        let two = adjust(&m, 2, w, false);
        assert_eq!(two.t - d.t, 20);
        let b = adjust(&metrics(TCS_BOTTOM, 400), 1, w, false);
        assert!(b.b <= 200 - EDGE - 20 && b.t < d.t);
        assert_eq!(panel(&m, 1).t, d.t - EDGE);
    }

    #[test]
    fn hit_testing_tries_the_larger_selected_tab_first() {
        let rects = [Rect { l: 2, t: 2, r: 62, b: 22 }, Rect { l: 62, t: 2, r: 122, b: 22 }];
        assert_eq!(hit(2, None, 0, &|i| rects[i], 70, 10), Some(1));
        // The selected tab 0 covers 2 pixels of tab 1.
        assert_eq!(hit(2, Some(0), 0, &|i| rects[i], 63, 10), Some(0));
        assert_eq!(hit(2, Some(0), 0, &|i| rects[i], 1, 1), Some(0));
        assert_eq!(hit(2, None, 0, &|i| rects[i], 300, 10), None);
        assert_eq!(hit_flags(rects[0], 16, 6, 10, 10), TCHT_ONITEMICON);
        assert_eq!(hit_flags(rects[0], 16, 6, 40, 10), TCHT_ONITEMLABEL);
        assert_eq!(hit_flags(rects[0], 0, 6, 10, 10), TCHT_ONITEMLABEL);
        assert_eq!(hit_flags(rects[0], 16, 6, 100, 10), TCHT_NOWHERE);
    }

    #[test]
    fn widths_and_heights_come_from_the_label() {
        assert_eq!(natural_width(40, 0, 6), 52);
        assert_eq!(natural_width(40, 16, 6), 52 + 16 + ICON_GAP);
        assert_eq!(natural_width(0, 16, 6), 28);
        assert_eq!(tab_height(13, 16, 3), 24);
    }
}

mod toolbar_layout {
    use super::std;
    use crate::theme::Rect;
    use crate::toolbar::*;
    use std::vec::Vec;

    fn metrics() -> Metrics {
        Metrics {
            width: 300,
            style: CCS_NODIVIDER,
            ex_style: 0,
            button: button_size(BUTTON_SIZE, BITMAP_SIZE, PADDING, false, (0, 0)),
            bitmap: BITMAP_SIZE,
            padding: PADDING,
            indent: 0,
            spacing: (0, 0),
            labels: false,
        }
    }

    fn lay(m: &Metrics, b: &[Button]) -> ((u32, i32, i32), Vec<Rect>) {
        let mut out = std::vec![Rect::default(); b.len()];
        let r = layout(m, b.len(), &|i| b[i], &mut |i, r| out[i] = r);
        (r, out)
    }

    fn button() -> Button {
        Button { style: 0, state: TBSTATE_ENABLED, bitmap: 0, cx: 0, text: 0 }
    }

    #[test]
    fn learn_defaults_give_24_by_22() {
        assert_eq!(button_size(BUTTON_SIZE, BITMAP_SIZE, PADDING, false, (0, 0)), (24, 22));
        // A size set smaller than the bitmap and padding is raised to it.
        assert_eq!(button_size((16, 16), (16, 16), PADDING, false, (0, 0)), (23, 22));
        // Labels under the image, or beside it with TBSTYLE_LIST.
        assert_eq!(button_size(BUTTON_SIZE, BITMAP_SIZE, PADDING, false, (40, 13)), (47, 34));
        assert_eq!(button_size(BUTTON_SIZE, BITMAP_SIZE, PADDING, true, (40, 13)), (16 + LIST_GAP + 40 + 7, 22));
    }

    #[test]
    fn buttons_separators_and_hidden_buttons() {
        let m = metrics();
        let sep = Button { style: BTNS_SEP, ..button() };
        let hidden = Button { state: TBSTATE_HIDDEN, ..button() };
        let wide_sep = Button { style: BTNS_SEP, bitmap: 20, ..button() };
        let ((rows, w, h), r) = lay(&m, &[button(), sep, hidden, wide_sep, button()]);
        assert_eq!(rows, 1);
        assert_eq!(r[0], Rect { l: 0, t: 0, r: 24, b: 22 });
        assert_eq!(r[1].width(), SEPARATOR);
        assert!(r[2].is_empty());
        assert_eq!(r[3].width(), 20);
        assert_eq!(r[4].l, 24 + SEPARATOR + 20);
        assert_eq!((w, h), (r[4].r, 22));
    }

    #[test]
    fn dropdowns_autosize_and_mixed_buttons() {
        let mut m = metrics();
        let dd = Button { style: BTNS_DROPDOWN, ..button() };
        assert_eq!(width(&m, &dd), 24);
        m.ex_style = TBSTYLE_EX_DRAWDDARROWS;
        assert_eq!(width(&m, &dd), 24 + DROPDOWN);
        assert!(split_arrow(&m, &dd));
        assert_eq!(width(&m, &Button { style: BTNS_WHOLEDROPDOWN, ..button() }), 24 + DROPDOWN);
        assert_eq!(width(&m, &Button { cx: 50, ..button() }), 50);
        // Mixed buttons: a label shows only with BTNS_SHOWTEXT.
        m.ex_style = TBSTYLE_EX_MIXEDBUTTONS;
        m.style |= TBSTYLE_LIST;
        let quiet = Button { text: 40, ..button() };
        let loud = Button { style: BTNS_SHOWTEXT, text: 40, ..button() };
        assert!(!shows_text(&m, &quiet));
        assert!(shows_text(&m, &loud));
        assert_eq!(width(&m, &quiet), 16 + 7);
        assert_eq!(width(&m, &loud), 16 + 7 + LIST_GAP + 40);
    }

    #[test]
    fn wrapping_and_the_divider() {
        let mut m = metrics();
        m.style |= TBSTYLE_WRAPABLE;
        m.width = 60;
        let ((rows, _, h), r) = lay(&m, &[button(), button(), button()]);
        assert_eq!(rows, 2);
        assert_eq!(r[2], Rect { l: 0, t: 22, r: 24, b: 44 });
        assert_eq!(h, 44);
        assert_eq!(height(&m, rows), 44);
        // TBSTATE_WRAP breaks after its button.
        let mut m = metrics();
        let (_, r) = lay(&m, &[Button { state: TBSTATE_ENABLED | TBSTATE_WRAP, ..button() }, button()]);
        assert_eq!(r[1].t, 22);
        m.style = 0;
        assert_eq!(top(&m), DIVIDER);
        assert_eq!(height(&m, 1), DIVIDER + 22);
    }

    #[test]
    fn content_places_the_image_and_label() {
        let m = metrics();
        let r = Rect { l: 0, t: 0, r: 24, b: 22 };
        let (img, _) = content(&m, r, false, 0, false);
        assert_eq!(img, Rect { l: 4, t: 3, r: 20, b: 18 });
        let (moved, _) = content(&m, r, false, 0, true);
        assert_eq!((moved.l, moved.t), (5, 4));
        assert_eq!(arrow_part(Rect { l: 0, t: 0, r: 38, b: 22 }).l, 38 - DROPDOWN);
    }
}

mod status_layout {
    use super::std;
    use crate::status::*;
    use crate::theme::Rect;

    #[test]
    fn parts_run_from_edge_to_edge_with_the_gap() {
        let e = [100, 200, -1];
        let p = |i| part(400, 24, 3, &|k| e[k], i);
        assert_eq!(p(0), Rect { l: BORDERS[0], t: BORDERS[1], r: 100, b: 24 });
        assert_eq!(p(1).l, 100 + BORDERS[2]);
        assert_eq!(p(2).r, 400);
        // An edge past the window ends at the window.
        assert_eq!(part(150, 24, 3, &|k| e[k], 1).r, 150);
        // A simple bar is one part.
        assert_eq!(part(400, 24, 0, &|_| 0, 0).r, 400);
        assert_eq!(part_at(400, 24, 3, &|k| e[k], 150), Some(1));
        assert_eq!(part_at(400, 24, 3, &|k| e[k], 399), Some(2));
    }

    #[test]
    fn tabs_split_the_text_into_three_alignments() {
        let s: std::vec::Vec<u16> = "L\tC\tR".encode_utf16().collect();
        assert_eq!(runs(s.iter().copied(), true), [(0, 1), (2, 3), (4, 5)]);
        assert_eq!(runs(s.iter().copied(), false), [(0, 5), (5, 5), (5, 5)]);
        let one: std::vec::Vec<u16> = "A\tB".encode_utf16().collect();
        assert_eq!(runs(one.iter().copied(), true), [(0, 1), (2, 3), (3, 3)]);
    }

    #[test]
    fn height_and_the_grip() {
        // SB_SETMINHEIGHT: the minimum plus twice the vertical border.
        assert_eq!(height(13, 40), 40 + 2 * BORDERS[1]);
        assert_eq!(height(13, 0), 13 + 4 + 2 * BORDERS[1]);
        assert!(on_grip(400, 24, 395, 20));
        assert!(!on_grip(400, 24, 300, 20));
    }
}

mod rebar_layout {
    use super::std;
    use crate::rebar::*;
    use crate::theme::Rect;
    use std::vec::Vec;

    fn band(cx: i32, cy: i32) -> Band {
        Band { style: 0, cx, min_cx: 20, min_cy: cy, max_cy: 0, cy: 0, ideal: 0, header: 0, has_child: true }
    }

    fn lay(m: &Metrics, b: &[Band]) -> ((i32, u32), Vec<Placed>) {
        let mut out = std::vec![Placed::default(); b.len()];
        let r = layout(m, b.len(), &|i| b[i], &mut |i, p| out[i] = p);
        (r, out)
    }

    #[test]
    fn one_band_fills_its_row_without_a_gripper() {
        let m = Metrics { width: 300, style: 0, shown: 1 };
        let ((h, rows), p) = lay(&m, &[band(100, 30)]);
        assert_eq!((h, rows), (30, 1));
        assert_eq!(p[0].band, Rect { l: 0, t: 0, r: 300, b: 30 });
        assert_eq!(p[0].child.l, 0);
        // RBBS_GRIPPERALWAYS gives one anyway.
        let ((_, _), p) = lay(&m, &[Band { style: RBBS_GRIPPERALWAYS, ..band(100, 30) }]);
        assert_eq!(p[0].child.l, GRIPPER);
    }

    #[test]
    fn bands_share_a_row_and_break_into_rows() {
        let m = Metrics { width: 300, style: RBS_VARHEIGHT | RBS_BANDBORDERS, shown: 3 };
        let b = [band(100, 30), band(100, 20), Band { style: RBBS_BREAK, ..band(100, 24) }];
        let ((h, rows), p) = lay(&m, &b);
        assert_eq!(rows, 2);
        assert_eq!(p[0].band.r, 100);
        assert_eq!(p[1].band.l, 100 + BORDER);
        assert_eq!(p[1].band.r, 300, "the last band of a row takes the rest");
        assert_eq!(p[2].band.t, 30 + BORDER);
        assert_eq!(h, 30 + BORDER + 24);
        // Without RBS_VARHEIGHT every row is as high as the highest band.
        let m = Metrics { width: 300, style: 0, shown: 3 };
        let ((h, _), _) = lay(&m, &b);
        assert_eq!(h, 60);
    }

    #[test]
    fn hidden_bands_and_chevrons() {
        let m = Metrics { width: 300, style: 0, shown: 1 };
        let b = [
            Band { style: RBBS_HIDDEN, ..band(100, 30) },
            Band { style: RBBS_USECHEVRON, ideal: 500, ..band(100, 20) },
        ];
        let ((h, rows), p) = lay(&m, &b);
        assert_eq!((h, rows), (20, 1));
        assert_eq!(p[1].band.l, 0);
        let c = p[1].chevron.expect("a chevron");
        assert_eq!(c.r, 300);
        assert_eq!(p[1].child.r, c.l);
    }

    #[test]
    fn a_row_too_long_shrinks_from_its_last_band() {
        let m = Metrics { width: 200, style: 0, shown: 2 };
        let ((_, _), p) = lay(&m, &[band(150, 20), band(150, 20)]);
        // Band 1 gives first (down to its minimum), so band 0 keeps its 150.
        assert_eq!(p[0].band.r, 150);
        assert_eq!(p[1].band, Rect { l: 150, t: 0, r: 200, b: 20 });
        // When the last band is at its minimum, the one before gives.
        let ((_, _), p) = lay(&m, &[band(250, 20), band(150, 20)]);
        assert_eq!(p[1].band.width(), 30);
        assert_eq!(p[0].band.r, 170);
    }

    #[test]
    fn heights_follow_the_child_sizes() {
        assert_eq!(band_height(&band(0, 25)), 25);
        assert_eq!(band_height(&Band { style: RBBS_CHILDEDGE, ..band(0, 25) }), 25 + 2 * CHILD_EDGE);
        let v = Band { style: RBBS_VARIABLEHEIGHT, cy: 40, max_cy: 35, ..band(0, 25) };
        assert_eq!(band_height(&v), 35);
    }
}

mod tooltip_timing {
    use crate::theme::Rect;
    use crate::tooltip::*;

    #[test]
    fn learn_delays_from_the_double_click_time() {
        let mut d = Delays::automatic(500);
        assert_eq!(d, Delays { initial: 500, autopop: 5000, reshow: 100 });
        d.set(TTDT_INITIAL, 300, 500);
        assert_eq!(d.get(TTDT_INITIAL), 300);
        d.set(TTDT_AUTOMATIC, 200, 500);
        assert_eq!(d, Delays { initial: 200, autopop: 2000, reshow: 40 });
        d.set(TTDT_AUTOMATIC, -1, 500);
        assert_eq!(d, Delays::automatic(500));
        d.set(TTDT_RESHOW, -1, 400);
        assert_eq!(d.get(TTDT_RESHOW), 80);
    }

    #[test]
    fn the_tip_goes_below_the_cursor_and_stays_on_the_screen() {
        let screen = Rect { l: 0, t: 0, r: 800, b: 600 };
        let r = place((100, 100), (50, 20), true, screen);
        assert_eq!(r, Rect { l: 100, t: 100 + BELOW_CURSOR, r: 150, b: 140 });
        let r = place((790, 595), (50, 20), true, screen);
        assert_eq!((r.r, r.b), (800, 595));
        let r = place((120, 130), (50, 20), false, screen);
        assert_eq!((r.l, r.t), (120, 130));
        let c = centred(Rect { l: 100, t: 0, r: 200, b: 30 }, (40, 20), screen);
        assert_eq!((c.l, c.t), (130, 30));
    }

    #[test]
    fn size_and_text_rect_agree() {
        let m = Rect { l: 1, t: 2, r: 3, b: 4 };
        let s = size((100, 13), m);
        let t = text_rect(s, m);
        assert_eq!((t.width(), t.height()), (100, 13));
    }
}

mod icon_directories {
    use crate::icons::*;

    #[test]
    fn a_header_is_three_words() {
        let h = DirHeader::parse(&[0, 0, 1, 0, 3, 0]).unwrap();
        assert_eq!((h.reserved, h.ty, h.count), (0, DirHeader::ICON, 3));
        assert_eq!(DirHeader::parse(&[0, 0, 2, 0, 1]), None);
    }

    #[test]
    fn a_group_entry_is_an_icon_or_a_cursor() {
        // 48 by 0 (256), 16 colours, 1 plane, 32 bits, 0x2E8 bytes, id 7.
        let b = [48, 0, 16, 0, 1, 0, 32, 0, 0xE8, 2, 0, 0, 7, 0];
        let e = GroupEntry::parse(&b).unwrap();
        assert_eq!(e.icon_size(), (48, 256));
        assert_eq!({ e.bit_count }, 32);
        assert_eq!({ e.bytes_in_res }, 0x2E8);
        assert_eq!({ e.id }, 7);
        // A cursor's words: 32 by 64 (both masks), so 32 by 32.
        let c = GroupEntry::parse(&[32, 0, 64, 0, 1, 0, 1, 0, 0, 1, 0, 0, 2, 0]).unwrap();
        assert_eq!(c.cursor_size(), (32, 32));
        assert_eq!(GroupEntry::parse(&b[..13]), None);
    }

    #[test]
    fn a_file_entry_spans_its_image_inside_the_file() {
        // 16 by 16, 0x28 bytes at 22.
        let b = [16, 16, 0, 0, 1, 0, 32, 0, 0x28, 0, 0, 0, 22, 0, 0, 0];
        let e = FileEntry::parse(&b).unwrap();
        assert_eq!(e.size(), (16, 16));
        assert_eq!(e.span(62), Some((22, 0x28)));
        assert_eq!(e.span(61), None);
        let short = FileEntry { bytes_in_res: 7, ..e };
        assert_eq!(short.span(1000), None);
        let far = FileEntry { image_offset: u32::MAX, bytes_in_res: u32::MAX, ..e };
        assert_eq!(far.span(u64::from(u32::MAX)), None);
        assert_eq!(FileEntry::parse(&b[..15]), None);
    }
}

mod trackbar_layout {
    use super::std;
    use crate::trackbar::*;
    use std::vec::Vec;

    fn layout(style: u32, width: i32, height: i32) -> Layout {
        Layout { style, width, height, min: 0, max: 100, fixed_length: 0 }
    }

    #[test]
    fn the_position_is_clamped_into_the_range() {
        // Learn, TBM_SETPOS: outside the range is the maximum or minimum.
        assert_eq!(clamp(150, 0, 100), 100);
        assert_eq!(clamp(-5, 0, 100), 0);
        assert_eq!(clamp(42, 0, 100), 42);
        assert_eq!(clamp(10, 20, 200), 20);
        // Notepad++'s range: page a fifth of it.
        assert_eq!(default_page(20, 200), 36);
        assert_eq!(default_page(0, 100), 20);
        assert_eq!(default_page(0, 3), 1);
    }

    #[test]
    fn automatic_tics_stay_inside_the_range() {
        // Learn's TBM_GETTICPOS illustration: 0..9 has interior marks 1..8.
        let t: Vec<i32> = auto_tics(0, 9, 1).collect();
        assert_eq!(t, (1..9).collect::<Vec<_>>());
        assert_eq!(num_tics(TBS_AUTOTICKS, t.len()), 10);
        let t: Vec<i32> = auto_tics(0, 100, 10).collect();
        assert_eq!(t, [10, 20, 30, 40, 50, 60, 70, 80, 90]);
        assert_eq!(auto_tics(0, 1, 1).count(), 0);
        assert_eq!(auto_tics(0, 100, 0).count(), 0);
        assert_eq!(auto_tics(i32::MIN, i32::MAX, 1).count(), MAX_AUTO_TICS);
        // TBS_NOTICKS: none; no tick flag: the first and the last.
        assert_eq!(num_tics(TBS_NOTICKS, 5), 0);
        assert_eq!(num_tics(0, 0), 2);
    }

    #[test]
    fn keys_follow_learns_table() {
        assert_eq!(key_code(0x25, 0), Some(TB_LINEUP));
        assert_eq!(key_code(0x26, 0), Some(TB_LINEUP));
        assert_eq!(key_code(0x27, 0), Some(TB_LINEDOWN));
        assert_eq!(key_code(0x28, 0), Some(TB_LINEDOWN));
        assert_eq!(key_code(0x21, 0), Some(TB_PAGEUP));
        assert_eq!(key_code(0x22, 0), Some(TB_PAGEDOWN));
        assert_eq!(key_code(0x24, 0), Some(TB_TOP));
        assert_eq!(key_code(0x23, 0), Some(TB_BOTTOM));
        assert_eq!(key_code(0x41, 0), None);
        // TBS_DOWNISLEFT: down is left, up is right.
        assert_eq!(key_code(0x28, TBS_DOWNISLEFT), Some(TB_LINEUP));
        assert_eq!(key_code(0x26, TBS_DOWNISLEFT), Some(TB_LINEDOWN));
        assert_eq!(key_code(0x25, TBS_DOWNISLEFT), Some(TB_LINEUP));
        assert_eq!(step(TB_LINEDOWN, 99, 0, 100, 5, 20), 100);
        assert_eq!(step(TB_PAGEUP, 10, 0, 100, 1, 20), 0);
        assert_eq!(step(TB_TOP, 50, 20, 200, 1, 36), 20);
        assert_eq!(step(TB_BOTTOM, 50, 20, 200, 1, 36), 200);
        assert_eq!(step(TB_LINEUP, i32::MIN, i32::MIN, 0, 1, 1), i32::MIN);
    }

    #[test]
    fn positions_and_coordinates_round_trip() {
        let l = layout(TBS_BOTH | TBS_NOTICKS, 128, 16);
        let c = l.channel();
        assert!(c.l < l.coord(0) && l.coord(100) < c.r);
        for p in 0..=100 {
            assert_eq!(l.pos_at(l.coord(p)), p, "position {p}");
        }
        assert_eq!(l.pos_at(-50), 0);
        assert_eq!(l.pos_at(500), 100);
        // The slider is centred on its position and inside the client.
        let t = l.thumb(50);
        assert_eq!(t.width(), THUMB_WIDTH);
        assert!(t.l <= l.coord(50) && l.coord(50) < t.r);
        assert!(t.t >= 0 && t.b <= 16 && l.thumb_length() <= 16);
        // An empty range puts the slider at the start.
        let e = Layout { min: 5, max: 5, ..l };
        assert_eq!(e.coord(5), e.coord(0));
    }

    #[test]
    fn hits_and_sides() {
        let l = layout(0, 200, 30);
        let t = l.thumb(50);
        assert_eq!(l.hit(50, (t.l + t.r) / 2, (t.t + t.b) / 2), Hit::Thumb);
        assert_eq!(l.hit(50, 2, 15), Hit::Before);
        assert_eq!(l.hit(50, 198, 15), Hit::After);
        // The default horizontal trackbar has its marks below, its slider
        // pointing down.
        assert_eq!(l.tic_sides(), (false, true));
        assert_eq!(l.points(), Some(Point::After));
        let [above, below] = l.tic(0);
        assert!(above.is_none() && below.is_some_and(|r| r.t >= t.b));
        assert_eq!(layout(TBS_TOP, 200, 30).points(), Some(Point::Before));
        assert_eq!(layout(TBS_BOTH, 200, 30).points(), None);
        assert_eq!(layout(TBS_BOTH, 200, 30).tic_sides(), (true, true));
        // A vertical trackbar runs top to bottom.
        let v = layout(TBS_VERT, 30, 200);
        assert!(v.coord(0) < v.coord(100));
        assert_eq!(v.hit(50, 15, 2), Hit::Before);
        assert!(v.channel().height() > v.channel().width());
        // TBS_FIXEDLENGTH takes TBM_SETTHUMBLENGTH's length.
        let f = Layout { style: TBS_FIXEDLENGTH, fixed_length: 9, ..l };
        assert_eq!(f.thumb_length(), 9);
        assert_eq!(Layout { fixed_length: 9, ..l }.thumb_length(), THUMB_LENGTH);
    }
}
