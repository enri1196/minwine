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

#[test]
fn state_words_round_trip() {
    let st = State {
        anchor: 3,
        caret: 9,
        len: 12,
        limit: 30000,
        undo: Undo { pos: 1, inserted: 2, deleted: 3, kind: UNDO_TYPING },
        modified: 1,
        flags: FOCUSED | FMTLINES,
        first: 4,
        x_offset: -5,
        password: 42,
        margin_left: 2,
        margin_right: 3,
        rect: [1, 2, 3, 4],
        font: 0x0A0B_0C0D,
        line_height: 16,
        ave_width: 7,
        text: 0x1234_5678_9ABC,
        undo_buf: 0xDEAD_BEEF_0001,
        undo_cap: 64,
        tabs: 0x7000_0000_0010,
        tab_count: 2,
        word_break: 0x1_0000_2000,
        ime_status: 1,
        goal_x: 77,
    };
    assert_eq!(State::from_words(&st.to_words()), st);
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
    fn page_sizes_masks_and_strides() {
        assert!(psp_size_ok(104) && psp_size_ok(72) && !psp_size_ok(8) && !psp_size_ok(112));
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

    fn im(w: u32, bits: u16, png: bool) -> Image {
        Image { w, h: w, bits, png }
    }

    fn pick(set: &[Image], size: u32, skip_png: bool) -> Option<usize> {
        scale_down_choice(set.len(), |i| set[i], size, size, skip_png)
    }

    #[test]
    fn the_smallest_larger_image_is_scaled_down() {
        let set = [im(24, 32, false), im(48, 32, false), im(16, 32, false)];
        // LoadImage's closest size would be 24 for 32; scaling down takes 48.
        assert_eq!(pick(&set, 32, true), Some(1));
        assert_eq!(pick(&set, 24, true), Some(0), "an exact size");
        assert_eq!(pick(&set, 17, true), Some(0));
        assert_eq!(pick(&set, 8, true), Some(2));
        // Nothing larger: the largest.
        assert_eq!(pick(&set, 64, true), Some(1));
        // A size covers only when both sides do.
        assert_eq!(scale_down_choice(set.len(), |i| set[i], 20, 40, true), Some(1));
    }

    #[test]
    fn colour_depth_breaks_ties_and_png_is_left_out() {
        let set = [im(48, 4, false), im(48, 32, false), im(48, 8, false)];
        assert_eq!(pick(&set, 32, true), Some(1));
        let set = [im(256, 32, true), im(48, 32, false), im(32, 32, false)];
        assert_eq!(pick(&set, 64, false), Some(0));
        assert_eq!(pick(&set, 64, true), Some(1), "without PNG: the largest DIB");
        assert_eq!(pick(&[im(256, 32, true)], 16, true), None);
        assert_eq!(pick(&[], 16, false), None);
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
    fn the_animation_buffer_covers_the_target_from_the_origin() {
        let b = animation_buffer(&args(Some(R), 0)).unwrap();
        assert_eq!((b.format, b.width, b.height, b.animated), (Format::Compatible, 30, 20, false));
        let inner = Rect { l: 5, t: 6, r: 15, b: 16 };
        let b = animation_buffer(&args(Some(inner), 200)).unwrap();
        assert_eq!((b.width, b.height, b.target, b.animated), (15, 16, inner, true));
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
        let a = AnimationArgs { paint: Some((16, 0, 0)), ..args(Some(R), 0) };
        assert_eq!(animation_buffer(&a), Err(Refusal::BadArgument));
        let a = AnimationArgs { paint: Some((PAINT_PARAMS_SIZE, 0, 0)), ..args(Some(R), 0) };
        assert!(animation_buffer(&a).is_ok());
        let a = AnimationArgs { paint: Some((PAINT_PARAMS_SIZE, 0, 0x1000)), ..args(Some(R), 0) };
        assert_eq!(animation_buffer(&a), Err(Refusal::Unsupported));
        let a = AnimationArgs { paint: Some((PAINT_PARAMS_SIZE, 0x1000, 0)), ..args(Some(R), 0) };
        assert_eq!(animation_buffer(&a), Err(Refusal::Unsupported));
        assert_eq!(animation_buffer(&args(Some(Rect { l: 3, t: 0, r: 3, b: 9 }), 0)), Err(Refusal::Empty));
        assert_eq!(animation_buffer(&args(Some(Rect { l: -1, t: 0, r: 3, b: 9 }), 0)), Err(Refusal::BeforeOrigin));
    }

    #[test]
    fn the_parent_paints_the_part_at_its_own_coordinates() {
        // The child at (10, 20) in its parent.
        let (c, p) = parent_area(R, 10, 20).unwrap();
        assert_eq!((c, p), (R, Rect { l: 10, t: 20, r: 40, b: 40 }));
        let inner = Rect { l: 5, t: 5, r: 15, b: 15 };
        assert_eq!(parent_area(inner, 10, 20).unwrap().1, Rect { l: 15, t: 25, r: 25, b: 35 });
        // A child partly left of and above the parent's client area.
        let (c, p) = parent_area(R, -10, -5).unwrap();
        assert_eq!((c, p), (Rect { l: 10, t: 5, r: 30, b: 20 }, Rect { l: 0, t: 0, r: 20, b: 15 }));
        assert_eq!(parent_area(R, -30, 0), None);
        assert_eq!(parent_area(Rect { l: 4, t: 4, r: 4, b: 9 }, 0, 0), None);
    }
}

mod dwm_attributes {
    use crate::dwm::*;

    #[test]
    fn settable_attributes_take_four_bytes_and_their_range() {
        assert_eq!(set_attribute(20, 4, || 1), Some(Effect::Restriction("dwm-frame-rendering")));
        assert_eq!(set_attribute(19, 4, || 1), Some(Effect::Restriction("dwm-frame-rendering")));
        assert_eq!(set_attribute(20, 4, || 0), Some(Effect::None), "the default asks for nothing");
        assert_eq!(set_attribute(20, 2, || 1), None);
        assert_eq!(set_attribute(20, 8, || 1), None);
        assert_eq!(set_attribute(2, 4, || 2), Some(Effect::Restriction("dwm-frame-rendering")));
        assert_eq!(set_attribute(2, 4, || 3), None);
        assert_eq!(set_attribute(8, 4, || 2), Some(Effect::None));
        assert_eq!(set_attribute(8, 4, || 3), None);
        assert_eq!(set_attribute(3, 4, || 7), Some(Effect::Restriction("dwm-transitions")));
        assert_eq!(set_attribute(11, 4, || 1), Some(Effect::Restriction("dwm-taskbar-preview")));
        assert_eq!(set_attribute(13, 4, || 1), Some(Effect::NotImplemented));
        assert_eq!(set_attribute(13, 4, || 0), Some(Effect::None));
        assert_eq!(name(20), Some("DWMWA_USE_IMMERSIVE_DARK_MODE"));
    }

    #[test]
    fn get_only_windows_11_and_unknown_attributes_are_refused() {
        for id in [0, 1, 5, 9, 14, 17, 18, 21, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, u32::MAX] {
            assert_eq!(set_attribute(id, 4, || 0), None, "attribute {id}");
            assert_eq!(name(id), None);
        }
    }

    #[test]
    fn frame_extension_and_colorization() {
        assert!(!extends_frame([0; 4]));
        assert!(extends_frame([0, 0, 25, 0]));
        assert!(extends_frame([-1; 4]));
        assert_eq!(COLORIZATION, (0xC400_78D7, false));
    }
}
