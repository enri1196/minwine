//! riched20.dll (D1144): the RichEdit classes `RichEdit20W` and
//! `RichEdit20A` (msftedit.dll's `RICHEDIT50W` has the same procedure).
//!
//! A RichEdit here is user32's Edit control with RichEdit's messages over
//! it: text in one font and one colour, read from plain text or RTF. The
//! Edit control's procedure does the text, the layout, the selection and the
//! drawing; [`EM_RICH`](controls::richedit::EM_RICH) tells it the colours and
//! the event mask. What RichEdit counts otherwise is converted here: a
//! paragraph ends in one character, CR, where the Edit control has CR LF.
//!
//! The RTF reader and the arithmetic of positions are `controls::richedit`'s,
//! tested on the host.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod control;
mod format;
mod handle;
mod imports;
mod message;
mod ptr;
mod stream;
mod text;

use controls::richedit::{self as re, set};
use core::mem::size_of;
use guest_common::field;
use guest_common::log::Once;
use nt_types::Ptr;
use nt_types::abi::{CharRange, FindTextEx, GetTextEx, Point, TextEx, TextRange, WndClassExW};

use control::{COLOR_WINDOW, Control, EXTRA, Put, State, selection_type};
use handle::{HCursor, HModule, Hwnd};
use imports as im;
use message::*;
use ptr::{GuestPtr, start_of};
use text::Form;

guest_common::dll_entry!(dll_main);

guest_common::explicit_allocators_only!();

const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;

/// "RichEdit20W" and "RichEdit20A".
const CLASS_W: [u16; 12] = [82, 105, 99, 104, 69, 100, 105, 116, 50, 48, 87, 0];
const CLASS_A: [u16; 12] = [82, 105, 99, 104, 69, 100, 105, 116, 50, 48, 65, 0];
/// CS_GLOBALCLASS | CS_DBLCLKS.
const CLASS_STYLE: u32 = 0x4008;

const ST_KEEPUNDO: u32 = 1;
const ST_SELECTION: u32 = 2;
const GT_USECRLF: u32 = 1;
const GT_SELECTION: u32 = 2;
const GTL_USECRLF: u32 = 1;
const GTL_NUMBYTES: u32 = 16;
const CF_TEXT: u32 = 1;
const CF_UNICODETEXT: u32 = 13;

const ES_READONLY: u32 = 0x800;
/// The styles EM_SETOPTIONS changes: ECO_AUTOVSCROLL, ECO_AUTOHSCROLL,
/// ECO_NOHIDESEL, ECO_READONLY, ECO_WANTRETURN, ECO_SAVESEL and
/// ECO_SELECTIONBAR.
const OPTIONS: u32 = 0x0100_99C0;
/// The text limit that a limit of 0 sets (Windows documentation of
/// EM_LIMITTEXT).
const ZERO_LIMIT: u32 = 0x1_0000;
/// No program's memory is below it: a smaller number is no address.
const FIRST_ADDRESS: u64 = 0x1_0000;

// ------------------------------------------------------------ diagnostics

/// What a RichEdit of Windows has and this one has not (D1144).
#[derive(Clone, Copy)]
pub(crate) enum Missing {
    PartFormat,
    ParagraphFormat,
    Links,
    Printing,
    /// A message of RichEdit's own.
    Message(u32),
}

/// Say so in the log, once a process for each.
pub(crate) fn not_built(what: Missing) {
    static NOTED: Once = Once::new();
    static MESSAGES: [Once; 4] = [const { Once::new() }; 4];
    let (flag, name): (u64, &[u8]) = match what {
        Missing::PartFormat => (1, b"formatting a part of the text (EM_SETCHARFORMAT)"),
        Missing::ParagraphFormat => (2, b"paragraph formats (EM_SETPARAFORMAT)"),
        Missing::Links => (4, b"links (EM_AUTOURLDETECT)"),
        Missing::Printing => (8, b"printing (EM_FORMATRANGE)"),
        Missing::Message(id) => {
            let digit = |n: u32| b"0123456789ABCDEF"[(id >> n) as usize & 15];
            let name = [b"message ".as_slice(), &[digit(8), digit(4), digit(0)]];
            let parts = [b"riched20: ".as_slice(), name[0], name[1], b" not built (D1144)"];
            // EM_USER..=EM_LAST are 256 messages.
            MESSAGES[(id as usize & 0xFF) / 64].log(1 << (id % 64), &parts);
            return;
        }
    };
    NOTED.log(flag, &[b"riched20: ", name, b" not built (D1144)"]);
}

// ------------------------------------------------------------ the classes

extern "system" fn dll_main(instance: Ptr, reason: u32, reserved: Ptr) -> u32 {
    if reason == DLL_PROCESS_ATTACH {
        for name in [&CLASS_W, &CLASS_A] {
            let mut class = WndClassExW {
                cb_size: size_of::<WndClassExW>() as u32,
                style: CLASS_STYLE,
                wnd_proc: WndProc::ours(RichEditANSIWndProc).raw(),
                wnd_extra: EXTRA,
                instance,
                cursor: HCursor::ibeam().raw(),
                class_name: nt_types::narrow(start_of(name).addr()),
                ..WndClassExW::default()
            };
            im::RegisterClassExW(GuestPtr::of(&mut class));
        }
    } else if reason == DLL_PROCESS_DETACH && reserved == 0 {
        for name in [&CLASS_W, &CLASS_A] {
            im::UnregisterClassW(start_of(name), HModule::from_wide(nt_types::wide(instance)));
        }
    }
    1
}

/// The window procedure of every RichEdit class.
#[unsafe(no_mangle)]
pub extern "system" fn RichEditANSIWndProc(window: Hwnd, id: u32, wp: WParam, lp: LParam) -> LResult {
    let mut m = Message { id, wp, lp };
    if id == WM_NCCREATE {
        return Control::create(window, m);
    }
    let mut control = Control::of(window);
    if id == WM_NCDESTROY {
        // The Edit control's part is there also when RichEdit's could not be
        // made.
        if let Some(c) = control {
            c.destroy();
        }
        return m.to_edit(window);
    }
    if let Some(c) = control.filter(|c| c.asks_for(id)) {
        match c.filter(m) {
            Some(changed) => m = changed,
            None => return LResult::ZERO,
        }
        control = Control::of(window);
    }
    let Some(c) = control else { return m.to_default(window) };
    let r = message(c, m);
    // The parent can have ended the control meanwhile.
    if may_select(id)
        && let Some(c) = Control::of(window)
    {
        c.tell_selection();
    }
    r
}

/// Can the message move the selection?
fn may_select(id: u32) -> bool {
    matches!(id, WM_SETTEXT | WM_KEYFIRST..=WM_KEYLAST | WM_MOUSEFIRST..=WM_MOUSELAST | WM_CUT..=WM_UNDO)
        || matches!(id, EM_SETSEL | EM_REPLACESEL | EM_UNDO | EM_EXSETSEL | EM_STREAMIN | EM_SETTEXTEX)
}

// ------------------------------------------------------------ the messages

/// Change the bits `mask` of `setting` to those of `value`; what it is now.
fn set_bits(setting: GuestPtr<u32>, value: u32, mask: u32) -> u32 {
    let now = (setting.read() & !mask) | (value & mask);
    setting.write(now);
    now
}

fn message(c: Control, m: Message) -> LResult {
    let Message { id, wp, lp } = m;
    match id {
        WM_SETTEXT => {
            c.put(&text::of_string(text::wide(lp.ptr())), Put::Whole);
            LResult::TRUE
        }
        // A RichEdit's text is nobody else's block.
        EM_SETHANDLE | EM_GETHANDLE | EM_FMTLINES => LResult::ZERO,
        EM_REPLACESEL => {
            c.put(&text::wide(lp.ptr()), Put::Selection { undo: !wp.is_zero() });
            LResult::ZERO
        }
        EM_LIMITTEXT | EM_EXLIMITTEXT => {
            let limit = match if id == EM_LIMITTEXT { wp.uint() } else { lp.uint() } {
                0 => ZERO_LIMIT,
                n => n,
            };
            c.edit(EM_LIMITTEXT, WParam::number(u64::from(limit)), LParam::ZERO)
        }

        // Positions.
        EM_GETSEL => {
            let r = c.rich_selection();
            for (p, v) in [(wp.ptr::<i32>(), r.min), (lp.ptr::<i32>(), r.max)] {
                if !p.is_null() {
                    p.write(v);
                }
            }
            if r.min > 0xFFFF || r.max > 0xFFFF { LResult::from(u32::MAX) } else { LResult::pair(r.min, r.max) }
        }
        EM_EXGETSEL => {
            lp.ptr::<CharRange>().write(c.rich_selection());
            LResult::ZERO
        }
        EM_SETSEL => {
            c.select(CharRange { min: wp.int(), max: lp.int() });
            LResult::ZERO
        }
        EM_EXSETSEL => {
            c.select(lp.ptr::<CharRange>().read());
            LResult::from(c.rich_selection().max as u32)
        }
        EM_SELECTIONTYPE => LResult::from(selection_type(c.rich_selection())),
        EM_LINEINDEX => match line_start(c, wp) {
            Some(at) => LResult::from(c.text().to_rich(at) as u32),
            None => LResult::signed(-1),
        },
        EM_LINEFROMCHAR | EM_EXLINEFROMCHAR | EM_LINELENGTH => {
            let at = if id == EM_EXLINEFROMCHAR { lp.int() } else { wp.int() };
            // -1 is the line with the caret.
            let at = if at == -1 { u64::MAX } else { c.text().to_edit(at.max(0)) as u64 };
            c.edit(if id == EM_LINELENGTH { id } else { EM_LINEFROMCHAR }, WParam::number(at), LParam::ZERO)
        }
        EM_GETLINE => get_line(c, wp, lp),
        EM_POSFROMCHAR => pos_from_char(c, wp, lp),
        EM_CHARFROMPOS => {
            let p = lp.ptr::<Point>().read();
            // The Edit control gives a position's low 16 bits and its line.
            let hit = c.edit(id, WParam::ZERO, LParam::pair(p.x, p.y)).uint();
            let low = hit & 0xFFFF;
            let at = match line_start(c, WParam::number(u64::from(hit >> 16))) {
                Some(line) => line + (low.wrapping_sub(line as u32) & 0xFFFF) as usize,
                None => low as usize,
            };
            LResult::from(c.text().to_rich(at) as u32)
        }
        EM_GETSELTEXT => {
            LResult::number(c.form().write(lp.ptr(), &text::given_out(c.text().part(c.selection()))) as u64)
        }
        EM_GETTEXTRANGE => {
            let r = lp.ptr::<TextRange>().read();
            let to = GuestPtr::new(nt_types::wide(r.text));
            LResult::number(c.form().write(to, &c.text().range(r.range)) as u64)
        }
        EM_FINDTEXT | EM_FINDTEXTW => {
            let form = if id == EM_FINDTEXT { c.form() } else { Form::Wide };
            LResult::signed(find(c, wp.uint(), lp.ptr(), form).min)
        }
        EM_FINDTEXTEX | EM_FINDTEXTEXW => {
            let form = if id == EM_FINDTEXTEX { c.form() } else { Form::Wide };
            let p = lp.ptr::<FindTextEx>();
            let r = find(c, wp.uint(), field!(p, FindTextEx.find), form);
            field!(p, FindTextEx.found).write(r);
            LResult::signed(r.min)
        }

        // Text.
        EM_STREAMIN => c.stream_in(wp.uint(), lp.ptr()),
        EM_STREAMOUT => c.stream_out(wp.uint(), lp.ptr()),
        EM_SETTEXTEX => {
            let how = wp.ptr::<TextEx>().read();
            let t = if how.code_page == text::CP_UTF16 {
                text::of_string(text::wide(lp.ptr()))
            } else {
                text::of_bytes(how.code_page, &text::narrow(lp.ptr()))
            };
            if how.flags & ST_SELECTION != 0 {
                c.put(&t, Put::Selection { undo: how.flags & ST_KEEPUNDO != 0 });
                LResult::number(t.len() as u64)
            } else {
                c.put(&t, Put::Whole);
                LResult::TRUE
            }
        }
        EM_GETTEXTEX => get_text_ex(c, wp.ptr(), lp.ptr()),
        EM_GETTEXTLENGTHEX => {
            let how = wp.ptr::<TextEx>().read();
            let mut t = c.text().0;
            if how.flags & GTL_USECRLF == 0 {
                t = text::given_out(&t);
            }
            LResult::number(if how.flags & GTL_NUMBYTES == 0 {
                t.len()
            } else if how.code_page == text::CP_UTF16 {
                2 * t.len()
            } else {
                text::to_code_page(how.code_page, &t).len()
            } as u64)
        }

        // Looks.
        EM_SETBKGNDCOLOR => {
            let old = field!(c.state, State.back).read();
            c.set_back(if wp.is_zero() { lp.uint() } else { im::GetSysColor(COLOR_WINDOW) });
            LResult::from(old)
        }
        EM_SETCHARFORMAT => c.set_char_format(wp.uint(), lp.ptr()),
        EM_GETCHARFORMAT => c.char_format(lp.ptr()),
        EM_SETPARAFORMAT => format::set_para_format(lp.ptr()),
        EM_GETPARAFORMAT => format::para_format(lp.ptr()),
        // A line width, or 0 to wrap at the window's; with no device, 1 is
        // no wrapping.
        EM_SETTARGETDEVICE => c.configure(set::NO_WRAP, u32::from(wp.is_zero() && !lp.is_zero())),
        EM_SHOWSCROLLBAR => {
            im::ShowScrollBar(c.window, wp.int(), u32::from(!lp.is_zero()));
            LResult::ZERO
        }
        EM_REQUESTRESIZE => {
            c.request_resize();
            LResult::ZERO
        }
        EM_GETSCROLLPOS => {
            let y = c.ask(EM_GETFIRSTVISIBLELINE).int().saturating_mul(c.line_height());
            lp.ptr::<Point>().write(Point { x: 0, y });
            LResult::TRUE
        }
        EM_SETSCROLLPOS => {
            let y = field!(lp.ptr::<Point>(), Point.y).read();
            let lines = y / c.line_height() - c.ask(EM_GETFIRSTVISIBLELINE).int();
            c.edit(EM_LINESCROLL, WParam::ZERO, LParam::number(i64::from(lines) as u64));
            LResult::TRUE
        }

        // Settings.
        EM_SETEVENTMASK => c.set_events(lp.uint()),
        EM_GETEVENTMASK => LResult::from(field!(c.state, State.events).read()),
        EM_GETOPTIONS => LResult::from(c.style() & OPTIONS),
        EM_SETOPTIONS => {
            let (old, v) = (c.style(), lp.uint());
            let new = match wp.wide() {
                1 => v,
                2 => old | v,
                3 => old & v,
                4 => old ^ v,
                _ => old,
            } & OPTIONS;
            c.set_style((old & !OPTIONS) | new);
            if (old ^ new) & ES_READONLY != 0 {
                c.edit(EM_SETREADONLY, WParam::number(u64::from(new & ES_READONLY != 0)), LParam::ZERO);
            }
            LResult::from(new)
        }
        EM_AUTOURLDETECT => {
            if !wp.is_zero() {
                not_built(Missing::Links);
            }
            field!(c.state, State.urls).write(wp.uint());
            LResult::ZERO
        }
        EM_GETAUTOURLDETECT => LResult::from(field!(c.state, State.urls).read()),
        EM_SETLANGOPTIONS => {
            field!(c.state, State.language).write(lp.uint());
            LResult::TRUE
        }
        EM_GETLANGOPTIONS => LResult::from(field!(c.state, State.language).read()),
        EM_SETTYPOGRAPHYOPTIONS => {
            set_bits(field!(c.state, State.typography), wp.uint(), lp.uint());
            LResult::TRUE
        }
        EM_GETTYPOGRAPHYOPTIONS => LResult::from(field!(c.state, State.typography).read()),
        EM_SETEDITSTYLE => LResult::from(set_bits(field!(c.state, State.edit_style), wp.uint(), lp.uint())),
        EM_GETEDITSTYLE => LResult::from(field!(c.state, State.edit_style).read()),
        EM_SETTEXTMODE => {
            field!(c.state, State.text_mode).write(wp.uint());
            LResult::ZERO
        }
        EM_GETTEXTMODE => LResult::from(field!(c.state, State.text_mode).read()),
        // The Edit control undoes one step: 0 forgets it, more changes
        // nothing.
        EM_SETUNDOLIMIT => {
            if wp.is_zero() {
                c.ask(EM_EMPTYUNDOBUFFER);
            }
            field!(c.state, State.undo_limit).write(wp.uint());
            LResult::from(!wp.is_zero())
        }
        EM_CANREDO | EM_REDO | EM_GETUNDONAME | EM_GETREDONAME | EM_STOPGROUPTYPING | EM_HIDESELECTION => LResult::ZERO,
        EM_CANPASTE => {
            // 0 is any format.
            let text = matches!(wp.uint(), 0 | CF_TEXT | CF_UNICODETEXT);
            LResult::from(text && im::IsClipboardFormatAvailable(CF_UNICODETEXT) != 0)
        }
        EM_PASTESPECIAL => {
            c.ask(WM_PASTE);
            LResult::ZERO
        }
        // No object comes into the text, so nothing asks the callback.
        EM_SETOLECALLBACK => LResult::TRUE,
        EM_FORMATRANGE => {
            not_built(Missing::Printing);
            // All of the text is done, so that a printing loop ends.
            LResult::number(text::given_out(&c.text().0).len() as u64)
        }
        EM_USER..=EM_LAST => {
            not_built(Missing::Message(id));
            LResult::ZERO
        }
        _ => m.to_edit(c.window),
    }
}

/// Where line `line` starts, as the Edit control's position; -1 is the line
/// with the caret. `None` when there is no such line.
fn line_start(c: Control, line: WParam) -> Option<usize> {
    usize::try_from(c.edit(EM_LINEINDEX, line, LParam::ZERO).int()).ok()
}

/// EM_GETLINE: the line in the buffer at `lp`, whose first word is its size,
/// and with the line its CR if there is room.
fn get_line(c: Control, line: WParam, lp: LParam) -> LResult {
    let out = lp.ptr::<u16>();
    if out.is_null() {
        return LResult::ZERO;
    }
    // Before the line takes its place.
    let room = usize::from(out.read());
    let n = c.edit(EM_GETLINE, line, lp).uint() as usize;
    if n < room
        && let Some(start) = line_start(c, line)
        && c.text().0.get(start + n) == Some(&13)
    {
        out.add(n).write(13);
        return LResult::number(n as u64 + 1);
    }
    LResult::number(n as u64)
}

/// EM_POSFROMCHAR: `wp` is a POINTL to fill and `lp` the position, or `wp` the
/// position (Windows documentation).
fn pos_from_char(c: Control, wp: WParam, lp: LParam) -> LResult {
    let t = c.text();
    let len = t.0.len();
    let is_address = wp.wide() >= FIRST_ADDRESS && wp.wide() > len as u64;
    let at = if is_address { lp.wide() } else { wp.wide() };
    // The Edit control knows no place for the text's end.
    let at = re::to_edit(&t.0, at as usize).min(len.saturating_sub(1));
    let r = c.edit(EM_POSFROMCHAR, WParam::number(at as u64), LParam::ZERO);
    if !is_address {
        return r;
    }
    let (x, y) = if r.uint() == u32::MAX { (0, 0) } else { LParam::number(r.wide()).point() };
    wp.ptr().write(Point { x, y });
    LResult::ZERO
}

/// EM_FINDTEXT and EM_FINDTEXTEX: where the text of `what` stands in its
/// range; -1 and -1 when it does not.
fn find(c: Control, flags: u32, what: GuestPtr<TextRange>, form: Form) -> CharRange {
    let ft = what.read();
    let what = text::for_edit(&form.read(GuestPtr::new(nt_types::wide(ft.text))));
    let end = |v: i32| if v < 0 { usize::MAX } else { v as usize };
    let mut same = |a: u16, b: u16| im::CompareStringOrdinal(start_of(&[a]), 1, start_of(&[b]), 1, 1) == 2;
    let range = (end(ft.range.min), end(ft.range.max));
    re::find(&c.text().0, &what[..what.len() - 1], flags, range, &mut same)
        .map_or(CharRange { min: -1, max: -1 }, |(s, e)| CharRange { min: s as i32, max: e as i32 })
}

/// EM_GETTEXTEX: the text or the selection in a code page, as many
/// characters as fit before a NUL.
fn get_text_ex(c: Control, how: GuestPtr<GetTextEx>, out: GuestPtr<u8>) -> LResult {
    let how = how.read();
    let all = c.text();
    let part = if how.flags & GT_SELECTION != 0 { all.part(c.selection()) } else { &all.0[..] };
    let mut t = if how.flags & GT_USECRLF != 0 {
        let mut t = text::units();
        t.extend_from_slice(part);
        t
    } else {
        text::given_out(part)
    };
    let size = how.size as usize;
    if how.code_page == text::CP_UTF16 {
        if size < 2 {
            return LResult::ZERO;
        }
        t.truncate(size / 2 - 1);
        return LResult::number(Form::Wide.write(out, &t) as u64);
    }
    if size == 0 {
        return LResult::ZERO;
    }
    let mut b = text::to_code_page(how.code_page, &t);
    // Characters whole: units go until the bytes fit.
    while b.len() + 1 > size {
        let over = b.len() + 1 - size;
        t.truncate(t.len().saturating_sub(over.div_ceil(4).max(1)));
        b = text::to_code_page(how.code_page, &t);
    }
    LResult::number(text::write_bytes(out, &b) as u64)
}
