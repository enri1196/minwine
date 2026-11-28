//! The Edit control's logic (D394), apart from its window, its DC and its
//! memory.
//!
//! The text is UTF-16 in a [`Store`] (user32 keeps it in an `HLOCAL`, as
//! Windows does, so `EM_GETHANDLE` gives it out). A line ends at CR LF, or
//! at the soft break CR CR LF (`EM_FMTLINES`); a lone CR or LF is a
//! character. A multi-line control without `ES_AUTOHSCROLL` wraps its lines
//! at a width, after the last space that fits ([`Layout::line`]). Widths come
//! from a [`Measure`] (the DC's font) with tabs expanded to [`Tabs`].
//!
//! The control's state is [`State`], kept by user32 as [`WORDS`] 32-bit
//! words between messages. Its undo is Windows' single level: one record of
//! what the last change put in and took out; consecutive typing,
//! backspacing or deleting extends it, and undoing swaps it.

pub const TAB: u16 = 9;
pub const LF: u16 = 10;
pub const CR: u16 = 13;
pub const SPACE: u16 = 32;

/// The default text limit (run r3 ctl-edit-limit-get-default 30000).
pub const DEFAULT_LIMIT: u32 = 30000;
/// `EM_LIMITTEXT` 0: single-line and multi-line maximums (Windows
/// documentation of EM_SETLIMITTEXT).
pub const MAX_SINGLE: u32 = 0x7FFF_FFFE;
pub const MAX_MULTI: u32 = 0xFFFF_FFFF;

fn is_high(c: u16) -> bool {
    (0xD800..0xDC00).contains(&c)
}

fn is_low(c: u16) -> bool {
    (0xDC00..0xE000).contains(&c)
}

/// A word separator for the default word-break rule.
pub fn is_delim(c: u16) -> bool {
    c == SPACE || c == TAB
}

fn is_eol(c: u16) -> bool {
    c == CR || c == LF
}

/// The width of runs of text without tabs.
pub trait Measure {
    /// `dx[i]` = the width of `s[..=i]` (`dx.len() == s.len()`).
    fn extents(&mut self, s: &[u16], dx: &mut [i32]);
}

/// Tab stops in pixels from the line's start: `stops` ascending; one stop
/// is an interval; none, or past the last, every `every` pixels.
#[derive(Clone, Copy, Debug)]
pub struct Tabs<'a> {
    pub stops: &'a [i32],
    pub every: i32,
}

impl Tabs<'_> {
    /// The stop after `x`.
    pub fn next(&self, x: i32) -> i32 {
        let every = self.every.max(1);
        match self.stops {
            [one] if *one > 0 => (x / one + 1) * one,
            stops => stops.iter().copied().find(|&s| s > x).unwrap_or((x / every + 1) * every),
        }
    }
}

/// One displayed line: `[start, end)` is drawn; the next starts at `next`
/// (after a CR LF, or at `end` after a wrap).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub start: usize,
    pub end: usize,
    pub next: usize,
}

/// How text is laid out: a measure, the tab stops, and a wrapping width
/// (multi-line controls without `ES_AUTOHSCROLL`).
pub struct Layout<'a, M: Measure> {
    pub m: &'a mut M,
    pub tabs: Tabs<'a>,
    pub wrap: Option<i32>,
}

impl<M: Measure> core::fmt::Debug for Layout<'_, M> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Layout").field("tabs", &self.tabs).field("wrap", &self.wrap).finish()
    }
}

/// Units measured at once.
const CHUNK: usize = 128;

impl<M: Measure> Layout<'_, M> {
    /// Each unit of `s` laid out from x = 0: `f(i, left, right)`, until `f`
    /// answers false.
    fn walk(&mut self, s: &[u16], mut f: impl FnMut(usize, i32, i32) -> bool) {
        let mut x = 0;
        let mut i = 0;
        let mut dx = [0i32; CHUNK];
        while i < s.len() {
            if s[i] == TAB {
                let to = self.tabs.next(x);
                if !f(i, x, to) {
                    return;
                }
                x = to;
                i += 1;
                continue;
            }
            let mut j = i;
            while j < s.len() && j - i < CHUNK && s[j] != TAB {
                j += 1;
            }
            // A surrogate pair stays in one run.
            if j < s.len() && j - i > 1 && is_high(s[j - 1]) {
                j -= 1;
            }
            let n = j - i;
            self.m.extents(&s[i..j], &mut dx[..n]);
            let mut prev = 0;
            for (k, &d) in dx[..n].iter().enumerate() {
                if !f(i + k, x + prev, x + d) {
                    return;
                }
                prev = d;
            }
            x += prev;
            i = j;
        }
    }

    /// The width of `s` from x = 0.
    pub fn width(&mut self, s: &[u16]) -> i32 {
        let mut w = 0;
        self.walk(s, |_, _, r| {
            w = r;
            true
        });
        w
    }

    /// The x of position `i` of a line `s`.
    pub fn x_of(&mut self, s: &[u16], i: usize) -> i32 {
        self.width(&s[..i.min(s.len())])
    }

    /// The position of line `s` nearest `x`: before a unit whose left half
    /// holds `x`, after it otherwise; never inside a surrogate pair.
    pub fn hit(&mut self, s: &[u16], x: i32) -> usize {
        if x <= 0 {
            return 0;
        }
        let mut at = s.len();
        self.walk(s, |i, l, r| {
            if x < r {
                at = if x - l <= r - x { i } else { i + 1 };
                false
            } else {
                true
            }
        });
        if at > 0 && at < s.len() && is_low(s[at]) && is_high(s[at - 1]) {
            at -= 1;
        }
        at
    }

    /// How many units of `s` end within `max`.
    pub fn fit(&mut self, s: &[u16], max: i32) -> usize {
        let mut n = 0;
        self.walk(s, |i, _, r| {
            if r <= max {
                n = i + 1;
                true
            } else {
                false
            }
        });
        n
    }

    /// The first unit of `s` that starts at or after `x`.
    pub fn start_at(&mut self, s: &[u16], x: i32) -> usize {
        let mut n = s.len();
        self.walk(s, |i, l, _| {
            if l >= x {
                n = i;
                false
            } else {
                true
            }
        });
        n
    }

    /// The line that starts at `start`.
    pub fn line(&mut self, t: &[u16], start: usize) -> Line {
        let (end, next) = hard_end(t, start);
        let Some(w) = self.wrap else { return Line { start, end, next } };
        let s = &t[start..end];
        let n = self.fit(s, w);
        if n >= s.len() {
            return Line { start, end, next };
        }
        // After the last space that fits (or the one that overflows),
        // with the spaces after it.
        if let Some(k) = (0..=n).rev().find(|&k| s[k] == SPACE) {
            let mut e = start + k + 1;
            while e < end && t[e] == SPACE {
                e += 1;
            }
            if e == end {
                return Line { start, end, next };
            }
            return Line { start, end: e, next: e };
        }
        // A word longer than the line breaks where it overflows: at least
        // one character.
        let mut e = start + n.max(1);
        if n == 0 && is_high(t[start]) && start + 1 < end {
            e += 1;
        } else if e < end && is_low(t[e]) && e > start + 1 {
            e -= 1;
        }
        Line { start, end: e, next: e }
    }

    /// The lines from the first: `f(index, line)` until it answers false.
    pub fn lines(&mut self, t: &[u16], mut f: impl FnMut(usize, Line) -> bool) {
        let mut start = 0;
        let mut n = 0;
        loop {
            let l = self.line(t, start);
            if !f(n, l) || l.end >= t.len() {
                return;
            }
            start = l.next;
            n += 1;
        }
    }

    pub fn count(&mut self, t: &[u16]) -> usize {
        let mut c = 0;
        self.lines(t, |n, _| {
            c = n + 1;
            true
        });
        c
    }

    /// Line `n`, if there is one.
    pub fn nth(&mut self, t: &[u16], n: usize) -> Option<Line> {
        let mut r = None;
        self.lines(t, |i, l| {
            if i == n {
                r = Some(l);
                false
            } else {
                true
            }
        });
        r
    }

    /// The line holding position `pos` and its index: a wrapped line's end
    /// belongs to the next line.
    pub fn line_of(&mut self, t: &[u16], pos: usize) -> (usize, Line) {
        let mut r = (0, Line::default());
        self.lines(t, |n, l| {
            r = (n, l);
            pos >= l.next && l.next > l.start
        });
        r
    }
}

/// The end of the hard line from `start` (where its CR LF or CR CR LF is)
/// and where the next line starts.
fn hard_end(t: &[u16], start: usize) -> (usize, usize) {
    let mut i = start;
    while i < t.len() {
        if t[i] == CR {
            if t.get(i + 1) == Some(&LF) {
                return (i, i + 2);
            }
            if t.get(i + 1) == Some(&CR) && t.get(i + 2) == Some(&LF) {
                return (i, i + 3);
            }
        }
        i += 1;
    }
    (t.len(), t.len())
}

/// `pos` moved off the middle of a line break or a surrogate pair, within
/// the text.
pub fn fix(t: &[u16], pos: usize) -> usize {
    let mut p = pos.min(t.len());
    if p > 0 && p < t.len() {
        if t[p] == LF && t[p - 1] == CR {
            p -= 1;
            if p > 0 && t[p - 1] == CR {
                p -= 1;
            }
        } else if (t[p] == CR && t[p - 1] == CR && t.get(p + 1) == Some(&LF)) || (is_low(t[p]) && is_high(t[p - 1])) {
            // Inside CR CR LF, or a surrogate pair.
            p -= 1;
        }
    }
    p
}

/// The position one character before `pos`: a line break and a surrogate
/// pair are one.
pub fn prev(t: &[u16], pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    let p = pos - 1;
    if t[p] == LF && p > 0 && t[p - 1] == CR {
        return if p > 1 && t[p - 2] == CR { p - 2 } else { p - 1 };
    }
    if is_low(t[p]) && p > 0 && is_high(t[p - 1]) {
        return p - 1;
    }
    p
}

/// The position one character after `pos`.
pub fn next(t: &[u16], pos: usize) -> usize {
    if pos >= t.len() {
        return t.len();
    }
    if t[pos] == CR {
        if t.get(pos + 1) == Some(&LF) {
            return pos + 2;
        }
        if t.get(pos + 1) == Some(&CR) && t.get(pos + 2) == Some(&LF) {
            return pos + 3;
        }
    }
    if is_high(t[pos]) && t.get(pos + 1).is_some_and(|&c| is_low(c)) {
        return pos + 2;
    }
    pos + 1
}

/// Ctrl+Left: the start of the word before `pos` (a line break stops it).
pub fn word_left(t: &[u16], pos: usize) -> usize {
    let mut i = pos.min(t.len());
    if i > 0 && is_eol(t[i - 1]) {
        while i > 0 && is_eol(t[i - 1]) {
            i -= 1;
        }
        return i;
    }
    while i > 0 && is_delim(t[i - 1]) {
        i -= 1;
    }
    while i > 0 && !is_delim(t[i - 1]) && !is_eol(t[i - 1]) {
        i -= 1;
    }
    i
}

/// Ctrl+Right: the start of the word after `pos`.
pub fn word_right(t: &[u16], pos: usize) -> usize {
    let mut i = pos.min(t.len());
    if i < t.len() && is_eol(t[i]) {
        while i < t.len() && is_eol(t[i]) {
            i += 1;
        }
        return i;
    }
    while i < t.len() && !is_delim(t[i]) && !is_eol(t[i]) {
        i += 1;
    }
    while i < t.len() && is_delim(t[i]) {
        i += 1;
    }
    i
}

/// A double click's selection: the word at `pos` and the spaces after it,
/// or the run of spaces there.
pub fn word_at(t: &[u16], pos: usize) -> (usize, usize) {
    let pos = pos.min(t.len());
    let at = if pos < t.len() && !is_eol(t[pos]) {
        pos
    } else if pos > 0 && !is_eol(t[pos - 1]) {
        pos - 1
    } else {
        return (pos, pos);
    };
    let d = is_delim(t[at]);
    let same = |c: u16| is_delim(c) == d && !is_eol(c);
    let mut s = at;
    while s > 0 && same(t[s - 1]) {
        s -= 1;
    }
    let mut e = at + 1;
    while e < t.len() && same(t[e]) {
        e += 1;
    }
    if !d {
        while e < t.len() && is_delim(t[e]) {
            e += 1;
        }
    }
    (s, e)
}

/// A drag after a double click selects whole words (run r5 `t-ed-dbl-drag`:
/// the word "beta " at 6..11 dragged into "gamma" selects 6..17, D449):
/// from the double click's word `word` to the end of the word at `pos`
/// past it, or from its end to the start of the word at `pos` before it.
/// The new anchor and caret.
pub fn word_drag(t: &[u16], word: (usize, usize), pos: usize) -> (usize, usize) {
    let (s, e) = word;
    if pos < s {
        (e, word_at(t, pos).0)
    } else if pos >= e {
        (s, word_at(t, pos).1.max(e))
    } else {
        (s, e)
    }
}

/// `ES_NUMBER`'s characters (Windows documentation: digits only).
pub fn is_number_char(c: u16) -> bool {
    (b'0' as u16..=b'9' as u16).contains(&c)
}

/// Where the text lives.
pub trait Store {
    fn units(&self) -> &[u16];
    /// Room for `n` units (and a terminator); false when there is no
    /// memory.
    fn reserve(&mut self, n: usize) -> bool;
    /// Replace `remove` units at `at` with `insert`, within the room
    /// reserved.
    fn splice(&mut self, at: usize, remove: usize, insert: &[u16]);
}

/// The undo record: the change put `inserted` units at `pos` in place of
/// the `deleted` units the undo store keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Undo {
    pub pos: u32,
    pub inserted: u32,
    pub deleted: u32,
    pub kind: u32,
}

/// [`Undo::kind`]: nothing to undo, or what made the record.
pub const UNDO_NONE: u32 = 0;
pub const UNDO_TYPING: u32 = 1;
pub const UNDO_BACKSPACE: u32 = 2;
pub const UNDO_DELETE: u32 = 3;
pub const UNDO_OTHER: u32 = 4;

/// A change's kind, for its undo record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A typed character: extends a typing record it follows.
    Typing,
    /// Backspace: shortens typing it follows, or extends a backspace
    /// record.
    Backspace,
    /// Delete: extends a delete record at the same place.
    Delete,
    /// Anything else undoable (paste, cut, EM_REPLACESEL with TRUE).
    Other,
    /// Not undoable: the record goes (EM_REPLACESEL with FALSE).
    NoUndo,
}

/// What a change did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The text changed; `truncated` when the limit cut the insertion
    /// (EN_MAXTEXT after the change).
    Changed { truncated: bool },
    /// Nothing to do.
    Unchanged,
    /// The limit left no room: nothing changed (EN_MAXTEXT alone).
    Limit,
    /// No memory for the text (EN_ERRSPACE).
    NoMemory,
}

/// [`State::flags`].
pub const FOCUSED: u32 = 1;
pub const SELECTING: u32 = 2;
pub const FMTLINES: u32 = 4;
pub const CUSTOM_RECT: u32 = 8;
/// The mouse selects by words: the drag after a double click (D449).
pub const WORD_DRAG: u32 = 16;
/// The control is a combo box's edit (D449: the press that focuses it
/// keeps the combo box's selection).
pub const IN_COMBO: u32 = 32;

/// The control's state between messages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// The selection: the end that stays, and the caret's end.
    pub anchor: u32,
    pub caret: u32,
    pub len: u32,
    pub limit: u32,
    pub undo: Undo,
    pub modified: u32,
    pub flags: u32,
    /// The first visible line (multi-line) or character (single-line).
    pub first: u32,
    /// A multi-line control's horizontal scroll, in pixels.
    pub x_offset: i32,
    pub password: u32,
    pub margin_left: i32,
    pub margin_right: i32,
    /// The formatting rectangle set by EM_SETRECT (with CUSTOM_RECT).
    pub rect: [i32; 4],
    pub font: u32,
    pub line_height: i32,
    pub ave_width: i32,
    /// The text's HLOCAL, the undo store, the tab stops.
    pub text: u64,
    pub undo_buf: u64,
    pub undo_cap: u32,
    pub tabs: u64,
    pub tab_count: u32,
    pub word_break: u64,
    pub ime_status: u32,
    /// Up and Down keep to this x.
    pub goal_x: i32,
    /// The double click's word, which a word drag keeps (D449).
    pub word: (u32, u32),
    /// The wheel's turn not yet scrolled, in 120ths of a line
    /// ([`crate::scroll::wheel_lines`]).
    pub wheel: i32,
}

/// The words [`State`] is kept in.
pub const WORDS: usize = 40;

impl State {
    pub fn new() -> State {
        State { limit: DEFAULT_LIMIT, ..State::default() }
    }

    /// The selection, low to high.
    pub fn sel(&self) -> (usize, usize) {
        let (a, c) = (self.anchor as usize, self.caret as usize);
        (a.min(c), a.max(c))
    }

    pub fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    pub fn set(&mut self, flag: u32, on: bool) {
        if on {
            self.flags |= flag;
        } else {
            self.flags &= !flag;
        }
    }

    pub fn to_words(&self) -> [u32; WORDS] {
        let mut w = [0u32; WORDS];
        let lo = |v: u64| v as u32;
        let hi = |v: u64| (v >> 32) as u32;
        let v: [u32; 37] = [
            self.anchor,
            self.caret,
            self.len,
            self.limit,
            self.undo.pos,
            self.undo.inserted,
            self.undo.deleted,
            self.undo.kind,
            self.modified,
            self.flags,
            self.first,
            self.x_offset as u32,
            self.password,
            self.margin_left as u32,
            self.margin_right as u32,
            self.rect[0] as u32,
            self.rect[1] as u32,
            self.rect[2] as u32,
            self.rect[3] as u32,
            self.font,
            self.line_height as u32,
            self.ave_width as u32,
            lo(self.text),
            hi(self.text),
            lo(self.undo_buf),
            hi(self.undo_buf),
            self.undo_cap,
            lo(self.tabs),
            hi(self.tabs),
            self.tab_count,
            lo(self.word_break),
            hi(self.word_break),
            self.ime_status,
            self.goal_x as u32,
            self.word.0,
            self.word.1,
            self.wheel as u32,
        ];
        w[..v.len()].copy_from_slice(&v);
        w
    }

    pub fn from_words(w: &[u32; WORDS]) -> State {
        let q = |i: usize| u64::from(w[i]) | (u64::from(w[i + 1]) << 32);
        State {
            anchor: w[0],
            caret: w[1],
            len: w[2],
            limit: w[3],
            undo: Undo { pos: w[4], inserted: w[5], deleted: w[6], kind: w[7] },
            modified: w[8],
            flags: w[9],
            first: w[10],
            x_offset: w[11] as i32,
            password: w[12],
            margin_left: w[13] as i32,
            margin_right: w[14] as i32,
            rect: [w[15] as i32, w[16] as i32, w[17] as i32, w[18] as i32],
            font: w[19],
            line_height: w[20] as i32,
            ave_width: w[21] as i32,
            text: q(22),
            undo_buf: q(24),
            undo_cap: w[26],
            tabs: q(27),
            tab_count: w[29],
            word_break: q(30),
            ime_status: w[32],
            goal_x: w[33] as i32,
            word: (w[34], w[35]),
            wheel: w[36] as i32,
        }
    }
}

/// EM_SETSEL: a start of -1 deselects (the caret stays); a negative end,
/// or one past the text, is its end (0, -1 selects all); the caret goes to
/// the end given (Windows documentation of EM_SETSEL).
pub fn set_sel(st: &mut State, t: &[u16], start: i32, end: i32) {
    if start == -1 {
        st.anchor = st.caret;
        return;
    }
    let clamp = |v: i32| fix(t, if v < 0 { t.len() } else { (v as usize).min(t.len()) }) as u32;
    st.anchor = clamp(start);
    st.caret = clamp(end);
}

/// Replace the selection with `ins` under the text limit, keeping the undo
/// record; the caret goes after the insertion.
pub fn replace_sel(st: &mut State, text: &mut impl Store, undo: &mut impl Store, ins: &[u16], kind: Kind) -> Outcome {
    let len = text.units().len();
    let (s, e) = st.sel();
    let (s, e) = (s.min(len), e.min(len));
    let removed = e - s;
    let room = (st.limit as usize).saturating_sub(len - removed);
    let mut ins = ins;
    let mut truncated = false;
    if ins.len() > room {
        if room == 0 {
            return Outcome::Limit;
        }
        let mut n = room;
        if is_high(ins[n - 1]) {
            n -= 1;
        }
        ins = &ins[..n];
        truncated = true;
    }
    if ins.is_empty() && removed == 0 {
        return if truncated { Outcome::Limit } else { Outcome::Unchanged };
    }
    let new_len = len - removed + ins.len();
    if !text.reserve(new_len) {
        return Outcome::NoMemory;
    }
    record(st, text, undo, s, e, ins.len(), kind);
    text.splice(s, removed, ins);
    st.len = new_len as u32;
    st.anchor = (s + ins.len()) as u32;
    st.caret = st.anchor;
    st.modified = 1;
    Outcome::Changed { truncated }
}

fn clear_undo(st: &mut State, undo: &mut impl Store) {
    st.undo = Undo::default();
    let n = undo.units().len();
    if n > 0 {
        undo.splice(0, n, &[]);
    }
}

/// The undo record for replacing `[s, e)` with `n` units.
fn record(st: &mut State, text: &impl Store, undo: &mut impl Store, s: usize, e: usize, n: usize, kind: Kind) {
    let u = st.undo;
    let (pos, ins) = (u.pos as usize, u.inserted as usize);
    match kind {
        Kind::NoUndo => {
            clear_undo(st, undo);
            return;
        }
        Kind::Typing if u.kind == UNDO_TYPING && s == e && s == pos + ins => {
            st.undo.inserted += n as u32;
            return;
        }
        Kind::Backspace if n == 0 && u.kind == UNDO_TYPING && ins > 0 && e == pos + ins && s >= pos => {
            st.undo.inserted -= (e - s) as u32;
            return;
        }
        Kind::Backspace if n == 0 && matches!(u.kind, UNDO_TYPING | UNDO_BACKSPACE) && ins == 0 && e == pos => {
            let deleted = &text.units()[s..e];
            if undo.reserve(undo.units().len() + deleted.len()) {
                undo.splice(0, 0, deleted);
                st.undo =
                    Undo { pos: s as u32, inserted: 0, deleted: u.deleted + (e - s) as u32, kind: UNDO_BACKSPACE };
            } else {
                clear_undo(st, undo);
            }
            return;
        }
        Kind::Delete if n == 0 && u.kind == UNDO_DELETE && ins == 0 && s == pos => {
            let deleted = &text.units()[s..e];
            let at = undo.units().len();
            if undo.reserve(at + deleted.len()) {
                undo.splice(at, 0, deleted);
                st.undo.deleted += (e - s) as u32;
            } else {
                clear_undo(st, undo);
            }
            return;
        }
        _ => {}
    }
    let deleted = &text.units()[s..e];
    if !undo.reserve(deleted.len()) {
        clear_undo(st, undo);
        return;
    }
    let old = undo.units().len();
    undo.splice(0, old, deleted);
    let kind = match kind {
        Kind::Typing => UNDO_TYPING,
        Kind::Backspace => UNDO_BACKSPACE,
        Kind::Delete => UNDO_DELETE,
        _ => UNDO_OTHER,
    };
    st.undo = Undo { pos: s as u32, inserted: n as u32, deleted: (e - s) as u32, kind };
}

/// EM_UNDO: swap what the last change put in for what it took out; the
/// restored text is selected and the record becomes the change's reverse
/// (undoing again redoes). False with nothing to undo.
pub fn undo(st: &mut State, text: &mut impl Store, undo: &mut impl Store) -> bool {
    let u = st.undo;
    if u.kind == UNDO_NONE {
        return false;
    }
    let (p, ni, nd) = (u.pos as usize, u.inserted as usize, u.deleted as usize);
    let len = text.units().len();
    if p + ni > len || nd != undo.units().len() {
        clear_undo(st, undo);
        return false;
    }
    if !text.reserve(len + nd) || !undo.reserve(ni.max(nd)) {
        return false;
    }
    text.splice(p + ni, 0, undo.units());
    undo.splice(0, nd, &text.units()[p..p + ni]);
    text.splice(p, ni, &[]);
    st.undo = Undo { pos: p as u32, inserted: nd as u32, deleted: ni as u32, kind: UNDO_OTHER };
    st.len = (len - ni + nd) as u32;
    st.anchor = p as u32;
    st.caret = (p + nd) as u32;
    st.modified = 1;
    true
}

/// WM_SETTEXT: the whole text replaced, the limit ignored (run r3
/// ctl-edit-text-over-limit-settext), the selection at the start, nothing
/// to undo, not modified, scrolled home.
pub fn set_text(st: &mut State, text: &mut impl Store, undo: &mut impl Store, new: &[u16]) -> bool {
    if !text.reserve(new.len()) {
        return false;
    }
    let len = text.units().len();
    text.splice(0, len, new);
    clear_undo(st, undo);
    st.len = new.len() as u32;
    st.anchor = 0;
    st.caret = 0;
    st.modified = 0;
    st.first = 0;
    st.x_offset = 0;
    true
}

/// A single-line control's first visible character after keeping the caret
/// in a view `width` pixels wide: a caret past either edge scrolls a third
/// of the width beyond it; text that no longer fills the view scrolls back.
pub fn scroll_single<M: Measure>(lay: &mut Layout<'_, M>, t: &[u16], first: usize, caret: usize, width: i32) -> usize {
    let width = width.max(1);
    let first = first.min(t.len());
    let cx = lay.x_of(t, caret);
    let mut fx = lay.x_of(t, first);
    let mut first = first;
    if caret < first {
        first = lay.start_at(t, (cx - width / 3).max(0)).min(caret);
        fx = lay.x_of(t, first);
    } else if cx - fx >= width {
        first = lay.start_at(t, cx - width * 2 / 3);
        fx = lay.x_of(t, first);
    }
    let total = lay.width(t);
    if first > 0 && total - fx < width {
        let back = lay.start_at(t, (total - width + 1).max(0));
        if back < first {
            first = back;
        }
    }
    first
}

/// A multi-line control's horizontal scroll (pixels) after keeping caret x
/// `cx` in a view `width` pixels wide, by thirds.
pub fn scroll_x(offset: i32, cx: i32, width: i32) -> i32 {
    let width = width.max(1);
    if cx < offset {
        (cx - width / 3).max(0)
    } else if cx - offset >= width {
        cx - width * 2 / 3
    } else {
        offset
    }
}

/// A multi-line control's first visible line after keeping line `line` in
/// a view of `visible` lines.
pub fn scroll_lines(first: usize, line: usize, visible: usize) -> usize {
    let visible = visible.max(1);
    if line < first {
        line
    } else if line >= first + visible {
        line + 1 - visible
    } else {
        first
    }
}
