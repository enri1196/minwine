//! The shadow screen buffer's rules (M9 Task 40 slice 4, D653 items 2 and
//! 3, D658 item 3): what a console write does to a grid of cells, its
//! cursor and attribute, and the bytes the terminal gets for it. Pure: the
//! grid is a trait ([`Grid`]), so the console record's cells
//! (`super::output`) and the tests' vectors share every rule.
//!
//! - **Processed output, VT off** (legacy): `\n` is a new line (`\r\n` to
//!   the terminal; with `DISABLE_NEWLINE_AUTO_RETURN` a line feed only),
//!   `\t` writes spaces to the next multiple of 8, `\b` moves left without
//!   erasing (stopping at column 0), `\r` returns, `\a` rings. Any other
//!   C0 control is stored as its CP437 glyph (`ESC` is "←", r1
//!   `write-screen-vt-off`). A full row wraps at once: the cursor is at
//!   column 0 of the next row. Without `ENABLE_WRAP_AT_EOL_OUTPUT` the
//!   cursor returns to the column where the current write began, on the
//!   same row, and the write goes on there (D662 item 5: r4
//!   `nowrap-legacy-*-0x1`; r1 `write-screen-wrap-0x1` cursor 5,5 after 85
//!   characters from column 0).
//! - **VT on** (`ENABLE_VIRTUAL_TERMINAL_PROCESSING` with
//!   `ENABLE_PROCESSED_OUTPUT`; without it `0x4` changes nothing, D662
//!   item 3): the sequences [`Vt`] lists act on the grid and pass to the
//!   terminal; others pass and leave the grid as it was (a recorded limit).
//!   A full row's wrap is delayed until the next character, as a VT
//!   terminal's is; without wrap the last column is overwritten (r1
//!   `write-screen-wrap-0x5` cursor 79,5). C0 controls other than `BEL`,
//!   `BS`, `HT`, `LF`, `CR` and `ESC`, and `DEL`, are dropped.
//! - **Unprocessed output** (no `ENABLE_PROCESSED_OUTPUT`, whatever bit
//!   `0x4` says): every unit is stored as its own code and moves the cursor
//!   one column; the terminal gets a control's CP437 glyph (D658 item 3,
//!   r4 `vt-unprocessed-*`). The row's end is legacy output's.
//! - **Width.** East Asian wide and fullwidth characters and characters
//!   outside the BMP take two cells: the leading one marked
//!   `COMMON_LVB_LEADING_BYTE`, the trailing one `COMMON_LVB_TRAILING_BYTE`
//!   (a pair's high and low surrogate, or the character twice). One that
//!   does not fit in the last column wraps first (the column is blanked),
//!   as terminals do.

/// `FOREGROUND_INTENSITY`.
pub const INTENSITY: u16 = 0x8;
/// `COMMON_LVB_LEADING_BYTE`, `COMMON_LVB_TRAILING_BYTE`.
pub const LEADING: u16 = 0x0100;
pub const TRAILING: u16 = 0x0200;
/// `COMMON_LVB_REVERSE_VIDEO`, `COMMON_LVB_UNDERSCORE`.
pub const REVERSE: u16 = 0x4000;
pub const UNDERSCORE: u16 = 0x8000;
/// The attribute bits the terminal renders.
pub const RENDERED: u16 = 0x00FF | REVERSE | UNDERSCORE;
/// The default attribute (`ESC [ 0 m`, a new buffer's).
pub const DEFAULT_ATTR: u16 = 0x7;

use nt_types::console::mode;

/// One cell: a UTF-16 unit and its attribute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: u16,
    pub attr: u16,
}

impl Cell {
    pub const fn blank(attr: u16) -> Cell {
        Cell { ch: 0x20, attr }
    }

    pub fn to_word(self) -> u32 {
        u32::from(self.ch) | u32::from(self.attr) << 16
    }

    pub fn from_word(w: u32) -> Cell {
        Cell { ch: w as u16, attr: (w >> 16) as u16 }
    }
}

/// A grid of cells.
pub trait Grid {
    /// Columns, rows.
    fn size(&self) -> (i32, i32);
    fn get(&self, x: i32, y: i32) -> Cell;
    fn set(&mut self, x: i32, y: i32, c: Cell);

    /// Move rows `top..=bottom` up `n` rows; the rows freed at the bottom
    /// get `fill`.
    fn scroll_up(&mut self, top: i32, bottom: i32, n: i32, fill: Cell) {
        let (w, _) = self.size();
        for y in top..=bottom {
            for x in 0..w {
                let c = if y + n <= bottom { self.get(x, y + n) } else { fill };
                self.set(x, y, c);
            }
        }
    }

    /// Move rows `top..=bottom` down `n` rows; the rows freed at the top get
    /// `fill`.
    fn scroll_down(&mut self, top: i32, bottom: i32, n: i32, fill: Cell) {
        let (w, _) = self.size();
        for y in (top..=bottom).rev() {
            for x in 0..w {
                let c = if y - n >= top { self.get(x, y - n) } else { fill };
                self.set(x, y, c);
            }
        }
    }
}

/// A grid in a vector (the tests', and a buffer's copy).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VecGrid {
    pub w: i32,
    pub h: i32,
    pub cells: Vec<Cell>,
}

impl VecGrid {
    pub fn new(w: i32, h: i32) -> VecGrid {
        VecGrid { w, h, cells: vec![Cell::blank(DEFAULT_ATTR); (w * h) as usize] }
    }

    /// Row `y`'s characters, trailing spaces trimmed.
    pub fn row(&self, y: i32) -> String {
        let units: Vec<u16> = (0..self.w).map(|x| self.get(x, y).ch).collect();
        String::from_utf16_lossy(&units).trim_end_matches(' ').to_string()
    }
}

impl Grid for VecGrid {
    fn size(&self) -> (i32, i32) {
        (self.w, self.h)
    }
    fn get(&self, x: i32, y: i32) -> Cell {
        self.cells[(y * self.w + x) as usize]
    }
    fn set(&mut self, x: i32, y: i32, c: Cell) {
        self.cells[(y * self.w + x) as usize] = c;
    }
}

/// The VT parser's state between writes (per screen buffer).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vt {
    pub state: u8,
    /// The sequence so far (from its `ESC`), kept until it ends.
    pub buf: Vec<u16>,
}

/// The parser's states.
pub mod vt_state {
    pub const GROUND: u8 = 0;
    pub const ESCAPE: u8 = 1;
    /// `ESC` and intermediates (`ESC ( B`).
    pub const ESCAPE_INTER: u8 = 2;
    pub const CSI: u8 = 3;
    /// `OSC`, `DCS`, `SOS`, `PM`, `APC`: passed through as they come.
    pub const STRING: u8 = 4;
    /// An `ESC` inside a string (`ESC \` ends it).
    pub const STRING_ESC: u8 = 5;
}

/// The longest sequence kept; a longer one is dropped.
pub const VT_MAX: usize = 64;

/// A screen buffer's state beside its cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Buffer {
    pub mode: u32,
    pub x: i32,
    pub y: i32,
    pub attr: u16,
    /// A VT row's wrap waits for the next character.
    pub pending: bool,
    pub visible: bool,
    /// `DECSC`'s cursor and attribute.
    pub saved: Option<(i32, i32, u16)>,
    pub vt: Vt,
}

impl Default for Buffer {
    fn default() -> Buffer {
        Buffer {
            mode: 0x7,
            x: 0,
            y: 0,
            attr: DEFAULT_ATTR,
            pending: false,
            visible: true,
            saved: None,
            vt: Vt::default(),
        }
    }
}

/// What the terminal is known to have, and where its bytes go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    /// Its SGR state, as the attribute it renders.
    pub attr: u16,
    /// Its line discipline adds the carriage return to a line feed
    /// (`OPOST`/`ONLCR` while minwine does not own the output side, D653
    /// item 2): a new line is `\n` alone.
    pub onlcr: bool,
    /// The buffer is the active one: its changes are rendered.
    pub active: bool,
    /// The terminal's size (rendering stays inside it).
    pub cols: i32,
    pub rows: i32,
}

impl Default for Term {
    fn default() -> Term {
        Term { attr: DEFAULT_ATTR, onlcr: false, active: true, cols: 80, rows: 25 }
    }
}

/// The CP437 glyph of a control code (`0x00`–`0x1F`, `0x7F`): the IBM PC
/// character set's pictures, as conhost's raster font shows them.
pub fn glyph(c: u16) -> u16 {
    const C0: [u16; 32] = [
        0x0020, 0x263A, 0x263B, 0x2665, 0x2666, 0x2663, 0x2660, 0x2022, 0x25D8, 0x25CB, 0x25D9, 0x2642, 0x2640, 0x266A,
        0x266B, 0x263C, 0x25BA, 0x25C4, 0x2195, 0x203C, 0x00B6, 0x00A7, 0x25AC, 0x21A8, 0x2191, 0x2193, 0x2192, 0x2190,
        0x221F, 0x2194, 0x25B2, 0x25BC,
    ];
    match c {
        0..=0x1F => C0[c as usize],
        0x7F => 0x2302,
        _ => c,
    }
}

/// Does `c` take two cells? East Asian wide and fullwidth ranges (Unicode
/// `EastAsianWidth.txt` W and F blocks, coarsely) and emoji.
pub fn is_wide(c: u32) -> bool {
    matches!(c,
        0x1100..=0x115F
        | 0x2E80..=0x303E
        | 0x3041..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1F64F
        | 0x1F900..=0x1F9FF
        | 0x20000..=0x3FFFD)
}

/// The Windows colour index of an ANSI colour (red is 1 in ANSI, 4 in a
/// console attribute), and back.
fn ansi_to_win(i: u16) -> u16 {
    ((i & 1) << 2) | (i & 2) | ((i & 4) >> 2)
}

/// An `SGR`'s parameters applied to `attr` (D653 item 3: the 16-colour
/// attribute; bold or bright is `FOREGROUND_INTENSITY`). Extended colours
/// (`38;5;n`, `38;2;r;g;b`) keep the first 16 indices; others leave the
/// colour as it was.
pub fn sgr(attr: u16, params: &[u32]) -> u16 {
    let mut a = attr;
    let mut i = 0;
    let params = if params.is_empty() { &[0][..] } else { params };
    while i < params.len() {
        let p = params[i];
        match p {
            0 => a = DEFAULT_ATTR | (a & (LEADING | TRAILING)),
            1 => a |= INTENSITY,
            22 => a &= !INTENSITY,
            4 => a |= UNDERSCORE,
            24 => a &= !UNDERSCORE,
            7 => a |= REVERSE,
            27 => a &= !REVERSE,
            30..=37 => a = (a & !0x7) | ansi_to_win(p as u16 - 30),
            39 => a = (a & !0x7) | 0x7,
            40..=47 => a = (a & !0xF0) | ansi_to_win(p as u16 - 40) << 4,
            49 => a &= !0xF0,
            90..=97 => a = (a & !0xF) | ansi_to_win(p as u16 - 90) | INTENSITY,
            100..=107 => a = (a & !0xF0) | (ansi_to_win(p as u16 - 100) | INTENSITY) << 4,
            38 | 48 => {
                let fg = p == 38;
                match params.get(i + 1) {
                    Some(5) => {
                        if let Some(&n) = params.get(i + 2)
                            && n < 16
                        {
                            let c = ansi_to_win((n & 7) as u16) | if n >= 8 { INTENSITY } else { 0 };
                            a = if fg { (a & !0xF) | c } else { (a & !0xF0) | c << 4 };
                        }
                        i += 2;
                    }
                    Some(2) => i += 4,
                    _ => {}
                }
            }
            _ => {}
        }
        i += 1;
    }
    a
}

/// The `SGR` that makes the terminal render `attr`: light grey on black is
/// the terminal's default colours, so a user's terminal keeps its own.
pub fn sgr_of(attr: u16) -> Vec<u8> {
    let mut s = String::from("\x1b[0");
    let (fg, bg) = (attr & 0xF, (attr >> 4) & 0xF);
    if fg != 0x7 {
        let base = if fg & 8 != 0 { 90 } else { 30 };
        s += &format!(";{}", base + ansi_to_win(fg & 7));
    }
    if bg != 0 {
        let base = if bg & 8 != 0 { 100 } else { 40 };
        s += &format!(";{}", base + ansi_to_win(bg & 7));
    }
    if attr & REVERSE != 0 {
        s += ";7";
    }
    if attr & UNDERSCORE != 0 {
        s += ";4";
    }
    s.push('m');
    s.into_bytes()
}

/// `CUP` to the 0-based `x`, `y`.
pub fn cup(x: i32, y: i32) -> Vec<u8> {
    format!("\x1b[{};{}H", y + 1, x + 1).into_bytes()
}

fn push_char(out: &mut Vec<u8>, c: u32) {
    let ch = char::from_u32(c).unwrap_or(char::REPLACEMENT_CHARACTER);
    let mut b = [0u8; 4];
    out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
}

fn push_units(out: &mut Vec<u8>, units: &[u16]) {
    for c in char::decode_utf16(units.iter().copied()) {
        push_char(out, c.map_or(0xFFFD, u32::from));
    }
}

/// Does output mode `m` interpret VT sequences? Only with
/// `ENABLE_PROCESSED_OUTPUT` and `ENABLE_VIRTUAL_TERMINAL_PROCESSING` both
/// set (D662 item 3): without processing, `0x4` changes nothing and the
/// output is unprocessed (D658 item 3).
pub fn vt_applies(m: u32) -> bool {
    let both = mode::ENABLE_PROCESSED_OUTPUT | mode::ENABLE_VIRTUAL_TERMINAL_PROCESSING;
    m & both == both
}

/// A write in progress: the grid, the buffer, the terminal and its bytes.
#[allow(missing_debug_implementations)]
pub struct Writer<'a, G: Grid> {
    pub grid: &'a mut G,
    pub buf: &'a mut Buffer,
    pub term: &'a mut Term,
    pub out: &'a mut Vec<u8>,
    /// The column where the current [`Writer::write`] began: legacy output
    /// without wrap returns there at the row's end (D662 item 5).
    pub began: i32,
}

impl<G: Grid> Writer<'_, G> {
    fn emit(&mut self, bytes: &[u8]) {
        if self.term.active {
            self.out.extend_from_slice(bytes);
        }
    }

    fn wrap_on(&self) -> bool {
        self.buf.mode & mode::ENABLE_WRAP_AT_EOL_OUTPUT != 0
    }

    /// VT processing applies only with processed output (D662 item 3, r4
    /// `vt-unprocessed-*`): both bits.
    fn vt_on(&self) -> bool {
        vt_applies(self.buf.mode)
    }

    fn fill(&self) -> Cell {
        Cell::blank(self.buf.attr & !(LEADING | TRAILING))
    }

    /// Down one row; at the bottom the grid scrolls (the top row is lost).
    fn line_feed(&mut self) {
        let (_, h) = self.grid.size();
        if self.buf.y >= h - 1 {
            let fill = self.fill();
            self.grid.scroll_up(0, h - 1, 1, fill);
            self.buf.y = h - 1;
        } else {
            self.buf.y += 1;
        }
    }

    /// `\n` (D653 item 2): a new line, or with
    /// `DISABLE_NEWLINE_AUTO_RETURN` a line feed only.
    fn new_line(&mut self) {
        self.buf.pending = false;
        if self.buf.mode & mode::DISABLE_NEWLINE_AUTO_RETURN != 0 {
            self.emit(b"\n");
        } else {
            // At column 0 already (a `\r\n`), the line feed alone: no
            // second carriage return reaches the terminal.
            let nl: &[u8] = if self.term.onlcr || self.buf.x == 0 { b"\n" } else { b"\r\n" };
            self.buf.x = 0;
            self.emit(nl);
        }
        self.line_feed();
    }

    /// The terminal renders `attr` from here on.
    fn set_term_attr(&mut self, attr: u16) {
        if self.term.active && (attr & RENDERED) != (self.term.attr & RENDERED) {
            let s = sgr_of(attr);
            self.out.extend_from_slice(&s);
            self.term.attr = attr;
        }
    }

    /// Store one character of `width` cells at the cursor and advance:
    /// `cells` are its cells' units (one, or two for a wide character),
    /// `shown` what the terminal gets.
    fn print(&mut self, cells: [u16; 2], width: i32, shown: u32) {
        let (w, _) = self.grid.size();
        let vt = self.vt_on();
        if vt && self.buf.pending {
            self.buf.pending = false;
            if self.wrap_on() {
                // The terminal's own delayed wrap does the same.
                self.buf.x = 0;
                self.line_feed();
            }
        }
        if width == 2 && self.buf.x >= w - 1 {
            if self.wrap_on() && w > 1 {
                let fill = self.fill();
                let (x, y) = (self.buf.x, self.buf.y);
                self.grid.set(x, y, fill);
                self.set_term_attr(fill.attr);
                self.emit(b" ");
                self.buf.x = 0;
                self.buf.pending = false;
                self.emit(b"\r\n");
                self.line_feed();
            } else {
                // No room and no wrap: a narrow blank instead.
                return self.print([0x20, 0], 1, 0x20);
            }
        }
        let attr = self.buf.attr & !(LEADING | TRAILING);
        let (x, y) = (self.buf.x, self.buf.y);
        if width == 2 {
            self.grid.set(x, y, Cell { ch: cells[0], attr: attr | LEADING });
            self.grid.set(x + 1, y, Cell { ch: cells[1], attr: attr | TRAILING });
        } else {
            self.grid.set(x, y, Cell { ch: cells[0], attr });
        }
        self.set_term_attr(attr);
        if self.term.active {
            push_char(self.out, shown);
        }
        self.buf.x += width;
        if self.buf.x >= w {
            if vt {
                // The wrap waits for the next character; without wrap the
                // last column is written again.
                self.buf.x = w - 1;
                self.buf.pending = self.wrap_on();
            } else if self.wrap_on() {
                self.buf.x = 0;
                self.emit(b"\r\n");
                self.line_feed();
            } else {
                // Back to the column where this write began, and on there
                // (D662 item 5: r4 `nowrap-legacy-*-0x1`, r1
                // `write-screen-wrap-0x1` cursor 5,5 after 85 characters
                // from column 0).
                self.buf.x = self.began.clamp(0, w - 1);
                self.emit(b"\r");
                if self.buf.x > 0 {
                    let cuf = format!("\x1b[{}C", self.buf.x);
                    self.emit(cuf.as_bytes());
                }
            }
        }
    }

    fn print_char(&mut self, c: u32, stored: u16) {
        if c >= 0x10000 {
            let mut u = [0u16; 2];
            if let Some(ch) = char::from_u32(c) {
                ch.encode_utf16(&mut u);
            }
            self.print([u[0], u[1]], 2, c);
        } else if is_wide(c) {
            self.print([stored, stored], 2, c);
        } else {
            self.print([stored, 0], 1, u32::from(glyph(stored)));
        }
    }

    /// Write `units` through the buffer's output mode (D653 item 2).
    pub fn write(&mut self, units: &[u16]) {
        self.began = self.buf.x;
        let mut i = 0;
        while i < units.len() {
            let u = units[i];
            let mut c = u32::from(u);
            if (0xD800..0xDC00).contains(&u)
                && let Some(&lo) = units.get(i + 1)
                && (0xDC00..0xE000).contains(&lo)
            {
                c = 0x10000 + ((u32::from(u) - 0xD800) << 10) + (u32::from(lo) - 0xDC00);
                i += 1;
            }
            i += 1;
            self.unit(c);
        }
    }

    fn unit(&mut self, c: u32) {
        let m = self.buf.mode;
        if vt_applies(m) {
            if self.buf.vt.state != vt_state::GROUND || c == 0x1B {
                return self.vt_feed(c);
            }
            return match c {
                0x07 => self.emit(b"\x07"),
                0x08 => self.backspace(),
                0x09 => {
                    let (w, _) = self.grid.size();
                    self.buf.pending = false;
                    self.buf.x = ((self.buf.x / 8 + 1) * 8).min(w - 1);
                    self.emit(b"\t");
                }
                0x0A => self.new_line(),
                0x0D => self.carriage_return(),
                0..=0x1F | 0x7F => {}
                _ => self.print_char(c, c as u16),
            };
        }
        if m & mode::ENABLE_PROCESSED_OUTPUT != 0 {
            return match c {
                0x07 => self.emit(b"\x07"),
                0x08 => self.backspace(),
                0x09 => {
                    // Spaces to the next multiple of 8.
                    for _ in 0..8 - self.buf.x % 8 {
                        self.print([0x20, 0], 1, 0x20);
                    }
                }
                0x0A => self.new_line(),
                0x0D => self.carriage_return(),
                0..=0x1F => {
                    let g = glyph(c as u16);
                    self.print([g, 0], 1, u32::from(g));
                }
                _ => self.print_char(c, c as u16),
            };
        }
        // Unprocessed (D658 item 3): the code itself, one column.
        if c < 0x10000 && !is_wide(c) {
            self.print([c as u16, 0], 1, u32::from(glyph(c as u16)));
        } else {
            self.print_char(c, c as u16);
        }
    }

    fn backspace(&mut self) {
        self.buf.pending = false;
        if self.buf.x > 0 {
            self.buf.x -= 1;
            self.emit(b"\x08");
        }
    }

    fn carriage_return(&mut self) {
        self.buf.pending = false;
        self.buf.x = 0;
        self.emit(b"\r");
    }

    // ------------------------------------------------------------ VT

    fn pass(&mut self, units: &[u16]) {
        if self.term.active {
            push_units(self.out, units);
        }
    }

    fn vt_feed(&mut self, c: u32) {
        use vt_state::*;
        let u = if c >= 0x10000 { 0xFFFD } else { c as u16 };
        match self.buf.vt.state {
            GROUND => {
                self.buf.vt = Vt { state: ESCAPE, buf: vec![u] };
            }
            ESCAPE => match u {
                0x18 | 0x1A => self.buf.vt = Vt::default(),
                0x1B => self.buf.vt.buf = vec![0x1B],
                0..=0x1F => self.execute_in_sequence(u),
                0x5B => {
                    self.buf.vt.buf.push(u);
                    self.buf.vt.state = CSI;
                }
                0x5D | 0x50 | 0x58 | 0x5E | 0x5F => {
                    // OSC, DCS, SOS, PM, APC: passed through as they come.
                    self.buf.vt.buf.push(u);
                    let b = std::mem::take(&mut self.buf.vt.buf);
                    self.pass(&b);
                    self.buf.vt.state = STRING;
                }
                0x20..=0x2F => {
                    self.buf.vt.buf.push(u);
                    self.buf.vt.state = ESCAPE_INTER;
                }
                _ => {
                    self.buf.vt.buf.push(u);
                    let b = std::mem::take(&mut self.buf.vt.buf);
                    self.buf.vt.state = GROUND;
                    self.escape(u);
                    self.pass(&b);
                }
            },
            ESCAPE_INTER => match u {
                0x18 | 0x1A => self.buf.vt = Vt::default(),
                0..=0x1F => self.execute_in_sequence(u),
                0x20..=0x2F => self.keep(u),
                _ => {
                    self.buf.vt.buf.push(u);
                    let b = std::mem::take(&mut self.buf.vt.buf);
                    self.buf.vt.state = GROUND;
                    self.pass(&b);
                }
            },
            CSI => match u {
                0x18 | 0x1A => self.buf.vt = Vt::default(),
                0x1B => self.buf.vt = Vt { state: ESCAPE, buf: vec![0x1B] },
                0..=0x1F => self.execute_in_sequence(u),
                0x20..=0x3F => self.keep(u),
                0x40..=0x7E => {
                    self.buf.vt.buf.push(u);
                    let b = std::mem::take(&mut self.buf.vt.buf);
                    self.buf.vt.state = GROUND;
                    self.csi(&b[2..b.len() - 1], u as u8);
                    self.pass(&b);
                }
                _ => self.buf.vt = Vt::default(),
            },
            STRING => {
                if u == 0x1B {
                    self.buf.vt.state = STRING_ESC;
                } else {
                    self.pass(&[u]);
                    if u == 0x07 || u == 0x18 || u == 0x1A {
                        self.buf.vt = Vt::default();
                    }
                }
            }
            _ => {
                // STRING_ESC: `ESC \` ends the string; another `ESC` starts
                // a sequence after ending it.
                self.pass(&[0x1B]);
                if u == 0x5C {
                    self.pass(&[u]);
                    self.buf.vt = Vt::default();
                } else {
                    self.buf.vt = Vt::default();
                    self.vt_feed(0x1B);
                    self.vt_feed(c);
                }
            }
        }
    }

    /// A unit of a sequence being collected; an over-long one is dropped.
    fn keep(&mut self, u: u16) {
        if self.buf.vt.buf.len() >= VT_MAX {
            self.buf.vt = Vt::default();
        } else {
            self.buf.vt.buf.push(u);
        }
    }

    /// A C0 control inside a sequence runs now (as a VT parser executes
    /// it); the sequence goes on.
    fn execute_in_sequence(&mut self, u: u16) {
        let saved = std::mem::take(&mut self.buf.vt);
        self.unit(u32::from(u));
        self.buf.vt = saved;
    }

    fn save_cursor(&mut self) {
        self.buf.saved = Some((self.buf.x, self.buf.y, self.buf.attr));
    }

    fn restore_cursor(&mut self) {
        let (x, y, a) = self.buf.saved.unwrap_or((0, 0, DEFAULT_ATTR));
        let (w, h) = self.grid.size();
        self.buf.x = x.clamp(0, w - 1);
        self.buf.y = y.clamp(0, h - 1);
        self.buf.attr = a;
        self.term.attr = a;
        self.buf.pending = false;
    }

    fn reverse_index(&mut self) {
        if self.buf.y == 0 {
            let (_, h) = self.grid.size();
            let fill = self.fill();
            self.grid.scroll_down(0, h - 1, 1, fill);
        } else {
            self.buf.y -= 1;
        }
    }

    /// `ESC` and a final character.
    fn escape(&mut self, f: u16) {
        self.buf.pending = false;
        match f {
            0x37 => self.save_cursor(),
            0x38 => self.restore_cursor(),
            0x44 => self.line_feed(),
            0x45 => {
                self.buf.x = 0;
                self.line_feed();
            }
            0x4D => self.reverse_index(),
            0x63 => {
                // RIS: the screen cleared, the cursor home.
                let (w, h) = self.grid.size();
                self.buf.attr = DEFAULT_ATTR;
                self.term.attr = DEFAULT_ATTR;
                self.erase(0, 0, w - 1, h - 1);
                self.buf.x = 0;
                self.buf.y = 0;
            }
            _ => {}
        }
    }

    /// Blank the cells from `(x0, y0)` to `(x1, y1)` in reading order.
    fn erase(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let (w, _) = self.grid.size();
        let fill = self.fill();
        for y in y0..=y1 {
            let (a, b) = (if y == y0 { x0 } else { 0 }, if y == y1 { x1 } else { w - 1 });
            for x in a.max(0)..=b.min(w - 1) {
                self.grid.set(x, y, fill);
            }
        }
    }

    /// A complete CSI: `body` its parameters and intermediates, `f` its
    /// final byte (D653 item 3's list).
    fn csi(&mut self, body: &[u16], f: u8) {
        let (w, h) = self.grid.size();
        let private = body.first().is_some_and(|&b| (0x3C..=0x3F).contains(&b));
        let inter = body.iter().any(|&b| (0x20..=0x2F).contains(&b));
        let digits = if private { &body[1..] } else { body };
        let params: Vec<u32> = String::from_utf16_lossy(digits)
            .split([';', ':'])
            .map(|s| s.parse::<u32>().unwrap_or(0).min(0xFFFF))
            .collect();
        let p = |i: usize| params.get(i).copied().unwrap_or(0);
        let n = p(0).max(1) as i32;
        if inter {
            return;
        }
        if private {
            if body[0] != 0x3F || !(f == b'h' || f == b'l') {
                return;
            }
            let on = f == b'h';
            for &v in &params {
                match v {
                    // DECAWM: the output mode's wrap bit, as conhost keeps it.
                    7 => {
                        if on {
                            self.buf.mode |= mode::ENABLE_WRAP_AT_EOL_OUTPUT;
                        } else {
                            self.buf.mode &= !mode::ENABLE_WRAP_AT_EOL_OUTPUT;
                            self.buf.pending = false;
                        }
                    }
                    25 => self.buf.visible = on,
                    _ => {}
                }
            }
            return;
        }
        let (x, y) = (self.buf.x, self.buf.y);
        let moves = matches!(f, b'H' | b'f' | b'A' | b'B' | b'C' | b'D' | b'E' | b'F' | b'G' | b'd' | b'L' | b'M');
        if moves {
            self.buf.pending = false;
        }
        match f {
            b'H' | b'f' => {
                self.buf.y = (p(0).max(1) as i32 - 1).min(h - 1);
                self.buf.x = (p(1).max(1) as i32 - 1).min(w - 1);
            }
            b'A' => self.buf.y = (y - n).max(0),
            b'B' => self.buf.y = (y + n).min(h - 1),
            b'C' => self.buf.x = (x + n).min(w - 1),
            b'D' => self.buf.x = (x - n).max(0),
            b'E' => {
                self.buf.y = (y + n).min(h - 1);
                self.buf.x = 0;
            }
            b'F' => {
                self.buf.y = (y - n).max(0);
                self.buf.x = 0;
            }
            b'G' => self.buf.x = (n - 1).min(w - 1),
            b'd' => self.buf.y = (n - 1).min(h - 1),
            b'J' => match p(0) {
                0 => self.erase(x, y, w - 1, h - 1),
                1 => self.erase(0, 0, x, y),
                2 => self.erase(0, 0, w - 1, h - 1),
                _ => {}
            },
            b'K' => match p(0) {
                0 => self.erase(x, y, w - 1, y),
                1 => self.erase(0, y, x, y),
                2 => self.erase(0, y, w - 1, y),
                _ => {}
            },
            b'X' => self.erase(x, y, (x + n - 1).min(w - 1), y),
            b'@' | b'P' => {
                let fill = self.fill();
                let row: Vec<Cell> = (0..w).map(|i| self.grid.get(i, y)).collect();
                for i in x..w {
                    let src = if f == b'@' { i - n } else { i + n };
                    let c = if (f == b'@' && src >= x) || (f == b'P' && src < w) { row[src as usize] } else { fill };
                    self.grid.set(i, y, c);
                }
            }
            b'L' | b'M' => {
                let fill = self.fill();
                let n = n.min(h - y);
                if f == b'L' {
                    self.grid.scroll_down(y, h - 1, n, fill);
                } else {
                    self.grid.scroll_up(y, h - 1, n, fill);
                }
                self.buf.x = 0;
            }
            b'S' | b'T' => {
                let fill = self.fill();
                let n = n.min(h);
                if f == b'S' {
                    self.grid.scroll_up(0, h - 1, n, fill);
                } else {
                    self.grid.scroll_down(0, h - 1, n, fill);
                }
            }
            b'm' => {
                self.buf.attr = sgr(self.buf.attr, &params);
                // The terminal applies the same sequence.
                self.term.attr = self.buf.attr;
            }
            b's' if body.is_empty() => self.save_cursor(),
            b'u' if body.is_empty() => self.restore_cursor(),
            _ => {}
        }
    }
}

/// Render the cells of `rows` (`(y, first x, last x)`) to the terminal
/// (D653 item 4: `CUP` + `SGR` + text), then put its cursor back at the
/// buffer's: what a screen-buffer call that changed cells sends. Cells
/// past the terminal's size are not shown.
pub fn render<G: Grid>(grid: &G, buf: &Buffer, term: &mut Term, rows: &[(i32, i32, i32)], out: &mut Vec<u8>) {
    if !term.active || rows.is_empty() {
        return;
    }
    let (w, h) = grid.size();
    let (cols, lines) = (w.min(term.cols), h.min(term.rows));
    for &(y, x0, x1) in rows {
        if y < 0 || y >= lines {
            continue;
        }
        let (x0, x1) = (x0.max(0), x1.min(cols - 1));
        if x0 > x1 {
            continue;
        }
        out.extend(cup(x0, y));
        let mut x = x0;
        while x <= x1 {
            let c = grid.get(x, y);
            if c.attr & RENDERED != term.attr & RENDERED {
                out.extend(sgr_of(c.attr));
                term.attr = c.attr;
            }
            if c.attr & LEADING != 0 && x + 1 < w {
                let next = grid.get(x + 1, y);
                if (0xD800..0xDC00).contains(&c.ch) {
                    push_units(out, &[c.ch, next.ch]);
                } else {
                    push_units(out, &[c.ch]);
                }
                x += 2;
                continue;
            }
            if c.attr & TRAILING != 0 {
                out.push(b' ');
            } else {
                push_units(out, &[glyph(c.ch)]);
            }
            x += 1;
        }
    }
    put_cursor(grid, buf, term, out);
}

/// Put the terminal's cursor where the buffer's is: `CUP`, and for a VT
/// buffer whose wrap is pending the last cell written again so the
/// terminal's wrap is pending too.
pub fn put_cursor<G: Grid>(grid: &G, buf: &Buffer, term: &mut Term, out: &mut Vec<u8>) {
    if !term.active {
        return;
    }
    let (w, _) = grid.size();
    if buf.pending && buf.x == w - 1 && w <= term.cols {
        out.extend(cup(buf.x, buf.y));
        let c = grid.get(buf.x, buf.y);
        if c.attr & RENDERED != term.attr & RENDERED {
            out.extend(sgr_of(c.attr));
            term.attr = c.attr;
        }
        push_units(out, &[if c.attr & TRAILING != 0 { 0x20 } else { glyph(c.ch) }]);
    } else {
        out.extend(cup(buf.x, buf.y));
    }
}

/// Render the whole grid over a cleared screen (a buffer made active,
/// D653 item 4), with its wrap and cursor visibility.
pub fn render_all<G: Grid>(grid: &G, buf: &Buffer, term: &mut Term, out: &mut Vec<u8>) {
    if !term.active {
        return;
    }
    out.extend_from_slice(b"\x1b[0m\x1b[2J");
    term.attr = DEFAULT_ATTR;
    let (w, h) = grid.size();
    let rows: Vec<(i32, i32, i32)> = (0..h).map(|y| (y, 0, w - 1)).collect();
    render(grid, buf, term, &rows, out);
    out.extend_from_slice(if buf.mode & mode::ENABLE_WRAP_AT_EOL_OUTPUT != 0 { b"\x1b[?7h" } else { b"\x1b[?7l" });
    out.extend_from_slice(if buf.visible { b"\x1b[?25h" } else { b"\x1b[?25l" });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// Write `s` with output mode `m` on an 80×25 grid at `(x, y)`: the
    /// grid, the buffer and the terminal's bytes.
    fn run(m: u32, at: (i32, i32), s: &str) -> (VecGrid, Buffer, Vec<u8>) {
        let mut g = VecGrid::new(80, 25);
        let mut b = Buffer { mode: m, x: at.0, y: at.1, ..Buffer::default() };
        let mut t = Term::default();
        let mut out = Vec::new();
        Writer { grid: &mut g, buf: &mut b, term: &mut t, out: &mut out, began: 0 }.write(&units(s));
        (g, b, out)
    }

    #[test]
    fn processed_controls_follow_r1() {
        // r1 `write-screen-*-0x3`, `-0xb`, `-0x7`, `-0xf`.
        for m in [0x3, 0x7] {
            let (g, b, out) = run(m, (0, 1), "12345a\nb");
            assert_eq!((b.x, b.y, g.row(1), g.row(2)), (1, 2, "12345a".into(), "b".into()));
            assert_eq!(out, b"12345a\r\nb");
            assert_eq!(run(m, (0, 3), "12345\t").1.x, 8);
            let (g, b, _) = run(m, (0, 5), "12345\x08");
            assert_eq!((b.x, g.row(5)), (4, "12345".into()));
            assert_eq!(run(m, (0, 7), "12345\r").1.x, 0);
            let (_, b, out) = run(m, (0, 9), "12345\x07");
            assert_eq!(b.x, 5);
            assert!(out.ends_with(b"\x07"));
        }
        for m in [0xb, 0xf] {
            let (g, b, out) = run(m, (0, 1), "12345a\nb");
            assert_eq!((b.x, b.y, g.row(2)), (7, 2, "      b".into()));
            assert_eq!(out, b"12345a\nb");
        }
    }

    #[test]
    fn vt_on_and_off_follow_r1() {
        // r1 `write-screen-vt-on`: cursor 3, attributes 0x7 0xf 0x7.
        let (g, b, out) = run(0x7, (0, 2), "A\x1b[1mB\x1b[0mC");
        assert_eq!((b.x, g.row(2)), (3, "ABC".into()));
        assert_eq!([g.get(0, 2).attr, g.get(1, 2).attr, g.get(2, 2).attr], [0x7, 0xF, 0x7]);
        assert_eq!(out, b"A\x1b[1mB\x1b[0mC", "the sequences pass through");
        // r1 `write-screen-vt-off`: ESC is the glyph, the rest text.
        let (g, b, out) = run(0x3, (0, 4), "A\x1b[1mB\x1b[0mC");
        assert_eq!((b.x, g.row(4)), (11, "A\u{2190}[1mB\u{2190}[0mC".into()));
        assert!((0..3).all(|x| g.get(x, 4).attr == 0x7));
        assert_eq!(out, "A\u{2190}[1mB\u{2190}[0mC".as_bytes());
    }

    #[test]
    fn wrap_rules_follow_r1() {
        let w85 = "w".repeat(85);
        // r1 `write-screen-wrap-*`: (mode, cursor, next row).
        for (m, cur, next) in [(0x3, (5, 6), "wwwww"), (0x1, (5, 5), ""), (0x7, (5, 6), "wwwww"), (0x5, (79, 5), "")] {
            let (g, b, _) = run(m, (0, 5), &w85);
            assert_eq!(((b.x, b.y), g.row(5), g.row(6)), (cur, "w".repeat(80), next.to_string()), "mode {m:#x}");
        }
        // Legacy wraps at once; VT waits for the next character.
        let (_, b, out) = run(0x3, (0, 0), &"x".repeat(80));
        assert_eq!((b.x, b.y, b.pending), (0, 1, false));
        assert!(out.ends_with(b"x\r\n"));
        let (_, b, out) = run(0x7, (0, 0), &"x".repeat(80));
        assert_eq!((b.x, b.y, b.pending), (79, 0, true));
        assert!(out.ends_with(b"x"));
        // At the bottom row the grid scrolls.
        let (g, b, _) = run(0x7, (0, 24), &format!("{}y", "x".repeat(80)));
        assert_eq!((b.x, b.y, g.row(23), g.row(24)), (1, 24, "x".repeat(80), "y".into()));
    }

    #[test]
    fn vt_needs_processed_output() {
        // D662 item 3, r4 `vt-unprocessed-screen-sgr-0x4` and `-0x6`: the
        // sequence's units stored, cursor 11, attributes 0x7.
        for m in [0x4, 0x6] {
            let (g, b, _) = run(m, (0, 2), "A\x1b[1mB\x1b[0mC");
            assert_eq!((b.x, b.y, g.row(2)), (11, 2, "A\u{1b}[1mB\u{1b}[0mC".into()), "mode {m:#x}");
            assert!((0..11).all(|x| g.get(x, 2).attr == 0x7));
            // `vt-unprocessed-screen-lf-*`: "A\nB" is three cells, cursor
            // 3,4, the next row empty.
            let (g, b, _) = run(m, (0, 4), "A\nB");
            assert_eq!((b.x, b.y, g.row(4), g.row(5)), (3, 4, "A\nB".into(), String::new()), "mode {m:#x}");
            assert!((0..3).all(|x| g.get(x, 4).attr == 0x7));
        }
        assert!(!vt_applies(0x4) && !vt_applies(0x6) && vt_applies(0x5) && vt_applies(0x7));
    }

    #[test]
    fn legacy_no_wrap_returns_to_the_write_start() {
        // D662 item 5, r4 `nowrap-legacy-*`: eight writes of "0123456789"
        // from column 0 of row 5, then "ABCDE".
        let digits = units("0123456789");
        for (m, cursor, row, end) in
            [(0x1, 70, "0123456789".repeat(7) + "ABCDE56789", 75), (0x5, 79, "0123456789".repeat(7) + "012345678E", 79)]
        {
            let mut g = VecGrid::new(80, 25);
            let mut b = Buffer { mode: m, y: 5, ..Buffer::default() };
            let mut t = Term::default();
            let mut out = Vec::new();
            for _ in 0..8 {
                Writer { grid: &mut g, buf: &mut b, term: &mut t, out: &mut out, began: 0 }.write(&digits);
            }
            assert_eq!((b.x, b.y), (cursor, 5), "digits-{m:#x}");
            Writer { grid: &mut g, buf: &mut b, term: &mut t, out: &mut out, began: 0 }.write(&units("ABCDE"));
            assert_eq!((b.x, b.y, g.row(5), g.row(6)), (end, 5, row, String::new()), "row-{m:#x}");
        }
        // r1 `write-screen-wrap-0x1`: one 85-character write from column 0
        // ends at column 5, its last five over columns 0 to 4.
        let s = format!("{}{}", "w".repeat(80), "zzzzz");
        let (g, b, _) = run(0x1, (0, 5), &s);
        assert_eq!((b.x, b.y, g.row(5)), (5, 5, format!("zzzzz{}", "w".repeat(75))));
        // From column 10: back to 10.
        let (g, b, out) = run(0x1, (10, 3), &"q".repeat(75));
        assert_eq!((b.x, b.y), (15, 3));
        assert_eq!(g.row(3), format!("{}{}", " ".repeat(10), "q".repeat(70)));
        assert!(String::from_utf8_lossy(&out).contains("\r\x1b[10C"));
    }

    #[test]
    fn unprocessed_output_stores_the_codes_and_shows_glyphs() {
        // r2 `write-unprocessed-*`: every C0 and 0x7F one cell, cursor 3.
        for m in [0x0, 0x2] {
            for c in (0u16..0x20).chain([0x7F]) {
                let s = [u16::from(b'a'), c, u16::from(b'b')];
                let mut g = VecGrid::new(80, 25);
                let mut b = Buffer { mode: m, y: 2, ..Buffer::default() };
                let mut t = Term::default();
                let mut out = Vec::new();
                Writer { grid: &mut g, buf: &mut b, term: &mut t, out: &mut out, began: 0 }.write(&s);
                assert_eq!((b.x, b.y), (3, 2), "{c:#x}");
                assert_eq!([g.get(0, 2).ch, g.get(1, 2).ch, g.get(2, 2).ch, g.get(3, 2).ch], [0x61, c, 0x62, 0x20]);
                let mut want = b"a".to_vec();
                push_char(&mut want, u32::from(glyph(c)));
                want.push(b'b');
                assert_eq!(out, want, "{c:#x}");
            }
        }
        assert_eq!(glyph(0x01), 0x263A);
        assert_eq!(glyph(0x1B), 0x2190);
        assert_eq!(glyph(0x7F), 0x2302);
    }

    #[test]
    fn a_new_line_follows_the_line_discipline() {
        // `\r\n` (an echoed Return) reaches the terminal as it is.
        assert_eq!(run(0x7, (0, 0), "e1\r\n").2, b"e1\r\n");
        assert_eq!(run(0x3, (0, 0), "e1\r\n").2, b"e1\r\n");
        let mut g = VecGrid::new(80, 25);
        let mut b = Buffer::default();
        let mut t = Term { onlcr: true, ..Term::default() };
        let mut out = Vec::new();
        Writer { grid: &mut g, buf: &mut b, term: &mut t, out: &mut out, began: 0 }.write(&units("a\nb"));
        assert_eq!(out, b"a\nb", "the terminal's ONLCR returns");
        // An inactive buffer changes, the terminal gets nothing.
        let mut t = Term { active: false, ..Term::default() };
        let mut out = Vec::new();
        Writer { grid: &mut g, buf: &mut b, term: &mut t, out: &mut out, began: 0 }.write(&units("zz"));
        assert!(out.is_empty());
        assert_eq!(g.row(1), "bzz");
    }

    #[test]
    fn the_vt_subset_acts_on_the_grid() {
        let (_, b, _) = run(0x7, (0, 0), "\x1b[5;10H");
        assert_eq!((b.x, b.y), (9, 4));
        let (_, b, _) = run(0x7, (10, 10), "\x1b[2A\x1b[3C\x1b[B\x1b[4D");
        assert_eq!((b.x, b.y), (9, 9));
        let (_, b, _) = run(0x7, (10, 10), "\x1b[7G\x1b[3d");
        assert_eq!((b.x, b.y), (6, 2));
        let (_, b, _) = run(0x7, (10, 10), "\x1b[99;99H");
        assert_eq!((b.x, b.y), (79, 24), "clamped");
        // ED and EL.
        let (g, _, _) = run(0x7, (0, 0), "abcdef\x1b[1;3H\x1b[K");
        assert_eq!(g.row(0), "ab");
        let (g, _, _) = run(0x7, (0, 0), "abcdef\x1b[1;3H\x1b[1K");
        assert_eq!(g.row(0), "   def");
        let (g, b, _) = run(0x7, (0, 0), "abc\r\ndef\x1b[2J");
        assert_eq!((g.row(0), g.row(1), b.x, b.y), (String::new(), String::new(), 3, 1));
        // SGR colours, and the attribute erases with (BCE).
        let (g, b, _) = run(0x7, (0, 0), "\x1b[31;44mR\x1b[92mG\x1b[0m");
        assert_eq!((g.get(0, 0).attr, g.get(1, 0).attr, b.attr), (0x14, 0x1A, 0x7));
        // DECSC/DECRC, DECAWM, DECTCEM.
        let (_, b, _) = run(0x7, (3, 4), "\x1b7\x1b[10;10H\x1b8");
        assert_eq!((b.x, b.y), (3, 4));
        let (_, b, _) = run(0x7, (0, 0), "\x1b[?7l\x1b[?25l");
        assert_eq!((b.mode, b.visible), (0x5, false));
        // IL/DL, and a sequence split across writes.
        let (g, _, _) = run(0x7, (0, 0), "a\r\nb\r\nc\x1b[2;1H\x1b[L");
        assert_eq!((g.row(0), g.row(1), g.row(2), g.row(3)), ("a".into(), String::new(), "b".into(), "c".into()));
        let (g, _, _) = run(0x7, (0, 0), "a\r\nb\r\nc\x1b[1;1H\x1b[M");
        assert_eq!((g.row(0), g.row(1)), ("b".into(), "c".into()));
        let mut g = VecGrid::new(80, 25);
        let mut b = Buffer::default();
        let mut t = Term::default();
        let mut out = Vec::new();
        let mut w = Writer { grid: &mut g, buf: &mut b, term: &mut t, out: &mut out, began: 0 };
        w.write(&units("x\x1b[1"));
        assert!(w.out.ends_with(b"x"), "an unfinished sequence waits");
        w.write(&units("mY"));
        assert_eq!((g.get(1, 0).attr, &out[..]), (0xF, &b"x\x1b[1mY"[..]));
        // An OSC passes through whole and leaves the grid; unknown CSI too.
        let (g, b, out) = run(0x7, (0, 0), "\x1b]0;title\x07\x1b[?1049hZ");
        assert_eq!((g.row(0), b.x), ("Z".into(), 1));
        assert_eq!(out, b"\x1b]0;title\x07\x1b[?1049hZ");
    }

    #[test]
    fn wide_characters_take_two_cells() {
        let (g, b, _) = run(0x7, (0, 0), "\u{4E2D}a\u{1F600}");
        assert_eq!(b.x, 5);
        assert_eq!(g.get(0, 0), Cell { ch: 0x4E2D, attr: 0x7 | LEADING });
        assert_eq!(g.get(1, 0), Cell { ch: 0x4E2D, attr: 0x7 | TRAILING });
        assert_eq!((g.get(3, 0).ch, g.get(4, 0).ch), (0xD83D, 0xDE00));
        // One that does not fit wraps first.
        let (g, b, _) = run(0x7, (79, 0), "\u{4E2D}");
        assert_eq!((b.x, b.y, g.get(79, 0).ch, g.get(0, 1).ch), (2, 1, 0x20, 0x4E2D));
        assert!(is_wide(0xAC00) && !is_wide(0x41) && !is_wide(0xE9));
    }

    #[test]
    fn sgr_maps_to_the_sixteen_colours_and_back() {
        assert_eq!(sgr(0x7, &[1]), 0xF);
        assert_eq!(sgr(0xF, &[0]), 0x7);
        assert_eq!(sgr(0x7, &[30, 47]), 0x70);
        assert_eq!(sgr(0x7, &[38, 5, 9]), 0xC);
        assert_eq!(sgr(0x7, &[38, 2, 1, 2, 3, 4]), 0x7 | UNDERSCORE);
        assert_eq!(sgr(0x7, &[7, 4]), 0x7 | REVERSE | UNDERSCORE);
        assert_eq!(sgr_of(0x7), b"\x1b[0m");
        assert_eq!(sgr_of(0x1E), b"\x1b[0;93;44m");
        assert_eq!(sgr_of(0xC0), b"\x1b[0;30;101m");
    }

    #[test]
    fn rendering_moves_writes_and_restores_the_cursor() {
        let mut g = VecGrid::new(80, 25);
        g.set(78, 24, Cell { ch: 0x61, attr: 0x1E });
        g.set(79, 24, Cell { ch: 0x01, attr: 0x7 });
        let b = Buffer { x: 3, y: 4, ..Buffer::default() };
        let mut t = Term::default();
        let mut out = Vec::new();
        render(&g, &b, &mut t, &[(24, 78, 79)], &mut out);
        assert_eq!(out, "\x1b[25;79H\x1b[0;93;44ma\x1b[0m\u{263A}\x1b[5;4H".as_bytes());
        // Past the terminal: not shown.
        let mut t = Term { cols: 40, rows: 10, ..Term::default() };
        let mut out = Vec::new();
        render(&g, &b, &mut t, &[(24, 78, 79)], &mut out);
        assert_eq!(out, b"\x1b[5;4H");
    }
}
