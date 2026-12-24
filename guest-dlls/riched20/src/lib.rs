//! riched20.dll (D1126): the RichEdit classes `RichEdit20W` and
//! `RichEdit20A` (msftedit.dll's `RICHEDIT50W` has the same procedure).
//!
//! A RichEdit here is user32's Edit control with RichEdit's messages over
//! it: text in one font and one colour, read from plain text or RTF. The
//! Edit control's procedure does the text, the layout, the selection and the
//! drawing; [`EM_RICH`] tells it the colours and the event mask. What
//! RichEdit counts otherwise is converted here: a paragraph ends in one
//! character, CR, where the Edit control has CR LF.
//!
//! The RTF reader and the arithmetic of positions are `controls::richedit`'s,
//! tested on the host.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod format;
mod imports;
mod text;

use controls::richedit::{self as re, EM_RICH, set};
use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};
use guest_common::field;
use guest_common::ptr::{self, GuestFn, GuestPtr};
use imports::{self as im, HeapBlock};
use nt_types::abi::{
    CharFormat, CharRange, CreateStructW, EditStream, FindTextEx, GetTextEx, MsgFilter, NmHdr, Point, Rect, ReqResize,
    SelChange, TextEx, TextRange, WndClassExW,
};
use nt_types::{Ptr, SPtr};
use text::W;

guest_common::dll_entry!(dll_main);

guest_common::explicit_allocators_only!();

const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;

/// "Edit".
const EDIT: [u16; 5] = [69, 100, 105, 116, 0];
/// "RichEdit20W" and "RichEdit20A".
const CLASS_W: [u16; 12] = [82, 105, 99, 104, 69, 100, 105, 116, 50, 48, 87, 0];
const CLASS_A: [u16; 12] = [82, 105, 99, 104, 69, 100, 105, 116, 50, 48, 65, 0];
/// CS_GLOBALCLASS | CS_DBLCLKS.
const CLASS_STYLE: u32 = 0x4008;
/// The Edit control's extra bytes, then [`Rich`]'s address.
const EXTRA: i32 = 16;
const SLOT: i32 = 8;
const IBEAM: u64 = 32513;

const WM_NCCREATE: u32 = 0x81;
const WM_NCDESTROY: u32 = 0x82;
const WM_SETTEXT: u32 = 0x0C;
const WM_GETTEXT: u32 = 0x0D;
const WM_GETTEXTLENGTH: u32 = 0x0E;
const WM_NOTIFY: u32 = 0x4E;
const WM_KEYFIRST: u32 = 0x100;
const WM_KEYLAST: u32 = 0x109;
const WM_MOUSEFIRST: u32 = 0x200;
const WM_MOUSELAST: u32 = 0x20E;
const WM_PASTE: u32 = 0x302;
const WM_UNDO: u32 = 0x304;

const EM_GETSEL: u32 = 0xB0;
const EM_SETSEL: u32 = 0xB1;
const EM_LINESCROLL: u32 = 0xB6;
const EM_SCROLLCARET: u32 = 0xB7;
const EM_SETMODIFY: u32 = 0xB9;
const EM_GETLINECOUNT: u32 = 0xBA;
const EM_LINEINDEX: u32 = 0xBB;
const EM_SETHANDLE: u32 = 0xBC;
const EM_GETHANDLE: u32 = 0xBD;
const EM_LINELENGTH: u32 = 0xC1;
const EM_REPLACESEL: u32 = 0xC2;
const EM_GETLINE: u32 = 0xC4;
const EM_LIMITTEXT: u32 = 0xC5;
const EM_UNDO: u32 = 0xC7;
const EM_FMTLINES: u32 = 0xC8;
const EM_LINEFROMCHAR: u32 = 0xC9;
const EM_EMPTYUNDOBUFFER: u32 = 0xCD;
const EM_GETFIRSTVISIBLELINE: u32 = 0xCE;
const EM_SETREADONLY: u32 = 0xCF;
const EM_GETLIMITTEXT: u32 = 0xD5;
const EM_POSFROMCHAR: u32 = 0xD6;
const EM_CHARFROMPOS: u32 = 0xD7;

const EM_CANPASTE: u32 = 0x432;
const EM_EXGETSEL: u32 = 0x434;
const EM_EXLIMITTEXT: u32 = 0x435;
const EM_EXLINEFROMCHAR: u32 = 0x436;
const EM_EXSETSEL: u32 = 0x437;
const EM_FINDTEXT: u32 = 0x438;
const EM_FORMATRANGE: u32 = 0x439;
const EM_GETCHARFORMAT: u32 = 0x43A;
const EM_GETEVENTMASK: u32 = 0x43B;
const EM_GETPARAFORMAT: u32 = 0x43D;
const EM_GETSELTEXT: u32 = 0x43E;
const EM_HIDESELECTION: u32 = 0x43F;
const EM_PASTESPECIAL: u32 = 0x440;
const EM_REQUESTRESIZE: u32 = 0x441;
const EM_SELECTIONTYPE: u32 = 0x442;
const EM_SETBKGNDCOLOR: u32 = 0x443;
const EM_SETCHARFORMAT: u32 = 0x444;
const EM_SETEVENTMASK: u32 = 0x445;
const EM_SETOLECALLBACK: u32 = 0x446;
const EM_SETPARAFORMAT: u32 = 0x447;
const EM_SETTARGETDEVICE: u32 = 0x448;
const EM_STREAMIN: u32 = 0x449;
const EM_STREAMOUT: u32 = 0x44A;
const EM_GETTEXTRANGE: u32 = 0x44B;
const EM_SETOPTIONS: u32 = 0x44D;
const EM_GETOPTIONS: u32 = 0x44E;
const EM_FINDTEXTEX: u32 = 0x44F;
const EM_SETUNDOLIMIT: u32 = 0x452;
const EM_REDO: u32 = 0x454;
const EM_CANREDO: u32 = 0x455;
const EM_GETUNDONAME: u32 = 0x456;
const EM_GETREDONAME: u32 = 0x457;
const EM_STOPGROUPTYPING: u32 = 0x458;
const EM_SETTEXTMODE: u32 = 0x459;
const EM_GETTEXTMODE: u32 = 0x45A;
const EM_AUTOURLDETECT: u32 = 0x45B;
const EM_GETAUTOURLDETECT: u32 = 0x45C;
const EM_GETTEXTEX: u32 = 0x45E;
const EM_GETTEXTLENGTHEX: u32 = 0x45F;
const EM_SHOWSCROLLBAR: u32 = 0x460;
const EM_SETTEXTEX: u32 = 0x461;
const EM_SETLANGOPTIONS: u32 = 0x478;
const EM_GETLANGOPTIONS: u32 = 0x479;
const EM_FINDTEXTW: u32 = 0x47B;
const EM_FINDTEXTEXW: u32 = 0x47C;
const EM_SETTYPOGRAPHYOPTIONS: u32 = 0x4CA;
const EM_GETTYPOGRAPHYOPTIONS: u32 = 0x4CB;
const EM_SETEDITSTYLE: u32 = 0x4CC;
const EM_GETEDITSTYLE: u32 = 0x4CD;
const EM_GETSCROLLPOS: u32 = 0x4DD;
const EM_SETSCROLLPOS: u32 = 0x4DE;
/// The last of RichEdit's own numbers; the messages a program makes up
/// follow them or are its own.
const EM_LAST: u32 = 0x4FF;
const EM_USER: u32 = 0x400;

const EN_MSGFILTER: u32 = 0x700;
const EN_REQUESTRESIZE: u32 = 0x701;
const EN_SELCHANGE: u32 = 0x702;
const ENM_KEYEVENTS: u32 = 0x1_0000;
const ENM_MOUSEEVENTS: u32 = 0x2_0000;
const ENM_SELCHANGE: u32 = 0x8_0000;

const SEL_TEXT: u32 = 1;
const SEL_MULTICHAR: u32 = 4;

const SF_TEXT: u32 = 1;
const SF_RTF: u32 = 2;
const SF_UNICODE: u32 = 0x10;
const SF_USECODEPAGE: u32 = 0x20;
const SFF_SELECTION: u32 = 0x8000;

const ST_KEEPUNDO: u32 = 1;
const ST_SELECTION: u32 = 2;
const GT_USECRLF: u32 = 1;
const GT_SELECTION: u32 = 2;
const GTL_USECRLF: u32 = 1;
const GTL_NUMBYTES: u32 = 16;
const CF_UNICODETEXT: u32 = 13;

const GWL_STYLE: i32 = -16;
const ES_NOHIDESEL: u32 = 0x100;
const ES_READONLY: u32 = 0x800;
/// The styles EM_SETOPTIONS changes: ECO_AUTOVSCROLL, ECO_AUTOHSCROLL,
/// ECO_NOHIDESEL, ECO_READONLY, ECO_WANTRETURN, ECO_SAVESEL and
/// ECO_SELECTIONBAR.
const OPTIONS: u32 = 0x0100_99C0;
const COLOR_WINDOW: i32 = 5;
const COLOR_WINDOWTEXT: i32 = 8;
/// The text limit of a new control, and the one a limit of 0 sets (Windows
/// documentation of EM_LIMITTEXT).
const DEFAULT_LIMIT: u64 = 32767;
const ZERO_LIMIT: u64 = 0x1_0000;

const E_FAIL: u32 = 0x8000_4005;

nt_types::abi_struct! {
    #[layout(size = 56, no_padding)]
    /// A RichEdit's block, whose address is in its window's second extra
    /// slot: reached through [`GuestPtr`] and read field by field where a
    /// field is used, since the program's callbacks and the parent may send
    /// the control messages meanwhile.
    #[repr(C)]
    struct Rich {
        /// The font EM_SETCHARFORMAT made, the control's to delete; 0 for
        /// none.
        font: u64 = 0,
        /// The event mask, `ENM_*`.
        events: u32 = 8,
        /// 1 for `RichEdit20A`: the messages with strings of its own have
        /// ANSI ones.
        ansi: u32 = 12,
        back: u32 = 16,
        text: u32 = 20,
        /// The selection EN_SELCHANGE told last, as the Edit control's.
        sel: [u32; 2] = 24,
        /// What EM_AUTOURLDETECT, EM_SETLANGOPTIONS,
        /// EM_SETTYPOGRAPHYOPTIONS, EM_SETEDITSTYLE and EM_SETTEXTMODE set,
        /// for their EM_GET* only.
        urls: u32 = 32,
        language: u32 = 36,
        typography: u32 = 40,
        edit_style: u32 = 44,
        text_mode: u32 = 48,
        undo_limit: u32 = 52,
    }
}

type Block = GuestPtr<Rich>;

fn block(h: u64) -> Block {
    GuestPtr::new(im::GetWindowLongPtrW(h, SLOT))
}

/// The diagnostics given once a process, a bit for each message.
static NOTED: guest_common::log::Once = guest_common::log::Once::new();

fn not_built(bit: u32, what: &[u8]) {
    NOTED.log(1 << (bit % 64), &[b"riched20: ", what, b" not built (D1126)"]);
}

// ------------------------------------------------------------ the classes

extern "system" fn dll_main(instance: Ptr, reason: u32, reserved: Ptr) -> u32 {
    let instance = nt_types::wide(instance);
    if reason == DLL_PROCESS_ATTACH {
        let p: extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64 = RichEditANSIWndProc;
        for name in [&CLASS_W, &CLASS_A] {
            let mut wc = WndClassExW {
                cb_size: size_of::<WndClassExW>() as u32,
                style: CLASS_STYLE,
                wnd_proc: nt_types::narrow(p as usize as u64),
                wnd_extra: EXTRA,
                instance: nt_types::narrow(instance),
                cursor: nt_types::narrow(im::LoadCursorW(0, IBEAM)),
                class_name: nt_types::narrow(name.as_ptr() as u64),
                ..WndClassExW::default()
            };
            im::RegisterClassExW(ptr::addr_of(&mut wc));
        }
    } else if reason == DLL_PROCESS_DETACH && nt_types::wide(reserved) == 0 {
        im::UnregisterClassW(CLASS_W.as_ptr() as u64, instance);
        im::UnregisterClassW(CLASS_A.as_ptr() as u64, instance);
    }
    1
}

/// The Edit class's procedure.
fn edit_proc() -> u64 {
    static PROC: AtomicU64 = AtomicU64::new(0);
    let known = PROC.load(Ordering::Relaxed);
    if known != 0 {
        return known;
    }
    let mut wc = WndClassExW { cb_size: size_of::<WndClassExW>() as u32, ..WndClassExW::default() };
    im::GetClassInfoExW(0, EDIT.as_ptr() as u64, ptr::addr_of(&mut wc));
    let p = nt_types::wide(wc.wnd_proc);
    PROC.store(p, Ordering::Relaxed);
    p
}

/// The Edit control's own handling of a message.
fn edit(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    im::CallWindowProcW(edit_proc(), h, m, wp, lp)
}

// ------------------------------------------------------------ text and positions

/// The control's text, as the Edit control has it.
fn contents(h: u64) -> W {
    let n = edit(h, WM_GETTEXTLENGTH, 0, 0) as usize;
    let mut w = text::units();
    w.resize(n + 1, 0);
    let got = edit(h, WM_GETTEXT, n as u64 + 1, w.as_mut_ptr() as u64) as usize;
    w.truncate(got.min(n));
    w
}

/// The selection, as the Edit control's positions.
fn selection(h: u64) -> (usize, usize) {
    let (mut s, mut e) = (0u32, 0u32);
    edit(h, EM_GETSEL, ptr::addr_of(&mut s), ptr::addr_of(&mut e));
    (s as usize, e as usize)
}

/// The selection as RichEdit's positions.
fn rich_selection(h: u64) -> CharRange {
    let t = contents(h);
    let (s, e) = selection(h);
    CharRange { min: re::to_rich(&t, s) as i32, max: re::to_rich(&t, e) as i32 }
}

/// EM_SETSEL and EM_EXSETSEL: a `max` of -1 is the text's end, a `min` of -1
/// deselects. The caret comes into view while the selection shows.
fn select(h: u64, min: i32, max: i32) {
    let t = contents(h);
    let at = |v: i32| if v < 0 { t.len() } else { re::to_edit(&t, v as usize) };
    if min < 0 {
        edit(h, EM_SETSEL, u64::MAX, 0);
    } else {
        edit(h, EM_SETSEL, at(min) as u64, at(max) as u64);
    }
    if im::GetFocus() == h || style(h) & ES_NOHIDESEL != 0 {
        edit(h, EM_SCROLLCARET, 0, 0);
    }
}

/// The text of `range`, as RichEdit gives it out.
fn range(h: u64, range: CharRange) -> W {
    let t = contents(h);
    let from = re::to_edit(&t, range.min.max(0) as usize);
    let to = if range.max < 0 { t.len() } else { re::to_edit(&t, range.max as usize) };
    let mut w = text::units();
    w.extend(re::units(&t[from.min(to)..to]));
    w
}

fn style(h: u64) -> u32 {
    im::GetWindowLongW(h, GWL_STYLE)
}

/// Replace the whole text, or the selection. Whole, the caret goes to the
/// start and the text counts as not modified.
fn put_text(h: u64, s: &[u16], selection: bool, undo: bool) {
    let z = text::for_edit(s);
    let p = z.as_ptr() as u64;
    if selection {
        edit(h, EM_REPLACESEL, u64::from(undo), p);
    } else {
        edit(h, WM_SETTEXT, 0, p);
        edit(h, EM_SETMODIFY, 0, 0);
    }
}

// ------------------------------------------------------------ streams

type StreamFn = extern "system" fn(Ptr, Ptr, i32, Ptr) -> u32;
/// The bytes asked of or given to a stream's callback at a time.
const CHUNK: usize = 4096;

/// EM_STREAMIN: read the callback's bytes to their end, which is a call
/// that gives none, and show them. The characters read.
fn stream_in(h: u64, format: u32, stream: GuestPtr<EditStream>) -> u64 {
    let es = stream.read();
    let callback = GuestFn::<StreamFn>::new(nt_types::wide(es.callback));
    let mut data = text::bytes();
    let mut error;
    loop {
        let at = data.len();
        data.resize(at + CHUNK, 0);
        let mut got = 0i32;
        let buffer = nt_types::narrow(data[at..].as_mut_ptr() as u64);
        error = callback.call((es.cookie, buffer, CHUNK as i32, nt_types::narrow(ptr::addr_of(&mut got))));
        data.truncate(at + got.clamp(0, CHUNK as i32) as usize);
        if error != 0 || got <= 0 {
            break;
        }
    }
    let mut t = text::units();
    if format & SF_RTF != 0 {
        match text::rtf(&data) {
            Some(w) => t = w,
            // No RTF: an error of the control's own (its value is inferred).
            None if error == 0 && !data.is_empty() => error = E_FAIL,
            None => {}
        }
    } else if format & SF_UNICODE != 0 {
        t.extend(data.as_chunks().0.iter().map(|&c| u16::from_ne_bytes(c)));
    } else {
        text::from_code_page(code_page(format), &data, &mut t);
    }
    field!(stream, EditStream.error).write(error);
    if error != 0 && t.is_empty() {
        return 0;
    }
    if format & SF_TEXT != 0 {
        // The limit holds for text that is not RTF (Windows documentation of
        // EM_EXLIMITTEXT).
        t.truncate(edit(h, EM_GETLIMITTEXT, 0, 0) as usize);
    }
    put_text(h, &t, format & SFF_SELECTION != 0, false);
    t.len() as u64
}

fn code_page(format: u32) -> u32 {
    if format & SF_USECODEPAGE != 0 { format >> 16 } else { text::CP_ACP }
}

/// EM_STREAMOUT: give the callback the text or the selection. The bytes
/// given.
fn stream_out(h: u64, format: u32, stream: GuestPtr<EditStream>) -> u64 {
    let t = contents(h);
    let part = if format & SFF_SELECTION != 0 {
        let (s, e) = selection(h);
        &t[s.min(t.len())..e.min(t.len())]
    } else {
        &t[..]
    };
    let mut data = text::bytes();
    if format & (SF_RTF | SF_TEXT) == SF_RTF {
        re::write_rtf(part, &format::face(h), &mut |b| data.extend_from_slice(b));
    } else if format & SF_UNICODE != 0 {
        part.iter().for_each(|u| data.extend_from_slice(&u.to_ne_bytes()));
    } else {
        data = text::to_code_page(code_page(format), part);
    }
    let es = stream.read();
    let callback = GuestFn::<StreamFn>::new(nt_types::wide(es.callback));
    let mut done = 0;
    let mut error = 0;
    while done < data.len() {
        let n = (data.len() - done).min(CHUNK);
        let mut took = 0i32;
        let buffer = nt_types::narrow(data[done..].as_mut_ptr() as u64);
        error = callback.call((es.cookie, buffer, n as i32, nt_types::narrow(ptr::addr_of(&mut took))));
        if error != 0 || took <= 0 {
            break;
        }
        done += (took as usize).min(n);
    }
    field!(stream, EditStream.error).write(error);
    done as u64
}

// ------------------------------------------------------------ the parent

/// The header of notification `code`.
fn header(h: u64, code: u32) -> NmHdr {
    NmHdr {
        hwnd_from: nt_types::narrow(h),
        id_from: nt_types::narrow(u64::from(im::GetDlgCtrlID(h) as u32)),
        code,
        ..NmHdr::default()
    }
}

/// Send the parent WM_NOTIFY with `n`, whose header is made.
fn notify<T>(h: u64, n: &mut T) -> u64 {
    let id = im::GetDlgCtrlID(h) as u32;
    let parent = im::GetParent(h);
    if parent == 0 { 0 } else { im::SendMessageW(parent, WM_NOTIFY, u64::from(id), ptr::addr_of(n)) }
}

/// EN_MSGFILTER: the parent may take a key or mouse message (a non-zero
/// answer) or change its parameters.
fn filtered(h: u64, b: Block, m: u32, wp: &mut u64, lp: &mut u64) -> bool {
    let events = field!(b, Rich.events).read();
    let asked = match m {
        WM_KEYFIRST..=WM_KEYLAST => events & ENM_KEYEVENTS != 0,
        WM_MOUSEFIRST..=WM_MOUSELAST => events & ENM_MOUSEEVENTS != 0,
        _ => false,
    };
    if !asked {
        return false;
    }
    let mut n = MsgFilter {
        hdr: header(h, EN_MSGFILTER),
        message: m,
        w_param: nt_types::narrow(*wp),
        l_param: nt_types::narrow(*lp),
    };
    let taken = notify(h, &mut n) != 0;
    *wp = nt_types::wide(n.w_param);
    *lp = nt_types::wide_s(n.l_param);
    taken
}

/// EN_SELCHANGE when the selection is no more the one told last.
fn tell_selection(h: u64) {
    let b = block(h);
    if b.is_null() || field!(b, Rich.events).read() & ENM_SELCHANGE == 0 {
        return;
    }
    let (s, e) = selection(h);
    let now = [s as u32, e as u32];
    if field!(b, Rich.sel).read() == now {
        return;
    }
    field!(b, Rich.sel).write(now);
    let range = rich_selection(h);
    let mut n = SelChange { hdr: header(h, EN_SELCHANGE), range, kind: selection_type(range) as u16, _pad0: 0 };
    notify(h, &mut n);
}

fn selection_type(r: CharRange) -> u32 {
    match r.max - r.min {
        0 => 0,
        1 => SEL_TEXT,
        _ => SEL_TEXT | SEL_MULTICHAR,
    }
}

/// EM_REQUESTRESIZE: the parent hears what the text needs.
fn request_resize(h: u64) {
    let mut rect = Rect::default();
    im::GetClientRect(h, ptr::addr_of(&mut rect));
    let lines = edit(h, EM_GETLINECOUNT, 0, 0) as i32;
    rect.bottom = rect.top + lines.saturating_mul(line_height(h));
    let mut n = ReqResize { hdr: header(h, EN_REQUESTRESIZE), rect };
    notify(h, &mut n);
}

fn line_height(h: u64) -> i32 {
    (edit(h, EM_RICH, set::LINE_HEIGHT, 0) as i32).max(1)
}

// ------------------------------------------------------------ creation

/// WM_NCCREATE: the Edit control, then RichEdit's part of it.
fn create(h: u64, wp: u64, lp: u64) -> u64 {
    let made = edit(h, WM_NCCREATE, wp, lp);
    if made == 0 {
        return 0;
    }
    let Some(b) = HeapBlock::new_zeroed(size_of::<Rich>() as u64) else { return 0 };
    let b: Block = GuestPtr::new(b.into_raw());
    im::SetWindowLongPtrW(h, SLOT, b.addr());
    let mut name = [0u16; 32];
    let n = im::GetClassNameW(h, name.as_mut_ptr() as u64, name.len() as i32).max(0) as usize;
    let ansi = name.get(n.wrapping_sub(1)) == Some(&u16::from(b'A'));
    field!(b, Rich.ansi).write(u32::from(ansi));
    let p: extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64 = RichEditANSIWndProc;
    edit(h, EM_RICH, set::START, p as usize as u64);
    set_back(h, b, im::GetSysColor(COLOR_WINDOW));
    set_color(h, b, im::GetSysColor(COLOR_WINDOWTEXT));
    edit(h, EM_LIMITTEXT, DEFAULT_LIMIT, 0);
    // The window's text went to the Edit control as it is.
    let cs = GuestPtr::<CreateStructW>::new(lp);
    let title = if lp == 0 { 0 } else { nt_types::wide(field!(cs, CreateStructW.name).read()) };
    if title != 0 && GuestPtr::<u16>::new(title).read() != 0xFFFF {
        put_text(h, &text::of_string(text::wide(title)), false, false);
    }
    made
}

fn destroy(h: u64) {
    let b = block(h);
    if !b.is_null() {
        im::SetWindowLongPtrW(h, SLOT, 0);
        let font = field!(b, Rich.font).read();
        drop(HeapBlock::from_raw(b.addr()));
        if font != 0 {
            im::DeleteObject(font);
        }
    }
}

fn set_back(h: u64, b: Block, color: u32) {
    field!(b, Rich.back).write(color);
    edit(h, EM_RICH, set::BACK, u64::from(color));
}

pub(crate) fn set_color(h: u64, b: Block, color: u32) {
    field!(b, Rich.text).write(color);
    edit(h, EM_RICH, set::TEXT, u64::from(color));
}

// ------------------------------------------------------------ the messages

/// The window procedure of every RichEdit class.
#[unsafe(no_mangle)]
pub extern "system" fn RichEditANSIWndProc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let mut wp = nt_types::wide(wp);
    let mut lp = nt_types::wide_s(lp);
    if m == WM_NCCREATE {
        return create(h, wp, lp);
    }
    let b = block(h);
    if b.is_null() {
        return im::DefWindowProcW(h, m, wp, lp);
    }
    if m == WM_NCDESTROY {
        destroy(h);
        return edit(h, m, wp, lp);
    }
    if filtered(h, b, m, &mut wp, &mut lp) {
        return 0;
    }
    let r = message(h, b, m, wp, lp);
    if matches!(m, WM_SETTEXT | WM_KEYFIRST..=WM_KEYLAST | WM_MOUSEFIRST..=WM_MOUSELAST | 0x300..=WM_UNDO)
        || matches!(m, EM_SETSEL | EM_REPLACESEL | EM_UNDO | EM_EXSETSEL | EM_STREAMIN | EM_SETTEXTEX)
    {
        tell_selection(h);
    }
    r
}

/// Write `v` where the field is and give back what it held.
fn swap(f: GuestPtr<u32>, v: u32) -> u64 {
    let old = f.read();
    f.write(v);
    u64::from(old)
}

fn message(h: u64, b: Block, m: u32, wp: u64, lp: u64) -> u64 {
    let ansi = || field!(b, Rich.ansi).read() != 0;
    match m {
        WM_SETTEXT => {
            put_text(h, &text::of_string(text::wide(lp)), false, false);
            1
        }
        // A RichEdit's text is nobody else's block.
        EM_SETHANDLE | EM_GETHANDLE | EM_FMTLINES => 0,
        EM_REPLACESEL => {
            put_text(h, &text::wide(lp), true, wp != 0);
            0
        }
        EM_LIMITTEXT | EM_EXLIMITTEXT => {
            let n = if m == EM_LIMITTEXT { wp } else { lp } & 0xFFFF_FFFF;
            edit(h, EM_LIMITTEXT, if n == 0 { ZERO_LIMIT } else { n }, 0)
        }

        // Positions.
        EM_GETSEL => {
            let r = rich_selection(h);
            for (p, v) in [(wp, r.min), (lp, r.max)] {
                if p != 0 {
                    GuestPtr::<i32>::new(p).write(v);
                }
            }
            if r.min > 0xFFFF || r.max > 0xFFFF { u64::from(u32::MAX) } else { (r.min | (r.max << 16)) as u32 as u64 }
        }
        EM_EXGETSEL => {
            GuestPtr::<CharRange>::new(lp).write(rich_selection(h));
            0
        }
        EM_SETSEL => {
            select(h, wp as i32, lp as i32);
            0
        }
        EM_EXSETSEL => {
            let r = GuestPtr::<CharRange>::new(lp).read();
            select(h, r.min, r.max);
            rich_selection(h).max as u32 as u64
        }
        EM_SELECTIONTYPE => u64::from(selection_type(rich_selection(h))),
        EM_LINEINDEX => match edit(h, m, wp, lp) {
            u64::MAX => u64::MAX,
            at => re::to_rich(&contents(h), at as usize) as u64,
        },
        EM_LINEFROMCHAR | EM_EXLINEFROMCHAR | EM_LINELENGTH => {
            let at = if m == EM_EXLINEFROMCHAR { lp } else { wp } as i32;
            let at = if at == -1 { u64::MAX } else { re::to_edit(&contents(h), at.max(0) as usize) as u64 };
            edit(h, if m == EM_LINELENGTH { m } else { EM_LINEFROMCHAR }, at, 0)
        }
        EM_GETLINE => {
            let n = edit(h, m, wp, lp);
            // The line's CR comes with it when there is room.
            let room = u64::from(GuestPtr::<u16>::new(lp).read());
            let t = contents(h);
            let start = edit(h, EM_LINEINDEX, wp, 0);
            if start != u64::MAX && n < room && t.get((start + n) as usize) == Some(&13) && room > 0 {
                GuestPtr::<u16>::new(lp).add(n as usize).write(13);
                return n + 1;
            }
            n
        }
        EM_POSFROMCHAR => {
            // `wParam` is a POINTL to fill and `lParam` the position, or
            // `wParam` the position (Windows documentation).
            let t = contents(h);
            let to_point = wp as usize > t.len();
            let at = if to_point { lp } else { wp } as usize;
            // The Edit control knows no place for the text's end.
            let at = re::to_edit(&t, at).min(t.len().saturating_sub(1));
            let r = edit(h, m, at as u64, 0);
            if to_point {
                let xy = if r == u64::from(u32::MAX) { 0 } else { r };
                let y = i32::from((xy >> 16) as u16 as i16);
                GuestPtr::<Point>::new(wp).write(Point { x: i32::from(xy as u16 as i16), y });
                return 0;
            }
            r
        }
        EM_CHARFROMPOS => {
            let p = GuestPtr::<Point>::new(lp).read();
            let at = edit(h, m, 0, u64::from(p.x as u16) | (u64::from(p.y as u16) << 16));
            // The Edit control gives a position's low 16 bits and its line.
            let line = edit(h, EM_LINEINDEX, at >> 16, 0);
            let low = at & 0xFFFF;
            let whole = if line == u64::MAX { low } else { line + (low.wrapping_sub(line) & 0xFFFF) };
            re::to_rich(&contents(h), whole as usize) as u64
        }
        EM_GETSELTEXT => text::put(lp, range(h, rich_selection(h)).into_iter(), ansi()),
        EM_GETTEXTRANGE => {
            let r = GuestPtr::<TextRange>::new(lp).read();
            text::put(nt_types::wide(r.text), range(h, r.range).into_iter(), ansi())
        }
        EM_FINDTEXT | EM_FINDTEXTW => {
            find(h, wp as u32, lp, m == EM_FINDTEXT && ansi()).map_or(u64::MAX, |r| r.0 as u64)
        }
        EM_FINDTEXTEX | EM_FINDTEXTEXW => {
            let found = find(h, wp as u32, lp, m == EM_FINDTEXTEX && ansi());
            let r = found.map_or(CharRange { min: -1, max: -1 }, |(s, e)| CharRange { min: s as i32, max: e as i32 });
            field!(GuestPtr::<FindTextEx>::new(lp), FindTextEx.found).write(r);
            i64::from(r.min) as u64
        }

        // Text.
        EM_STREAMIN => stream_in(h, wp as u32, GuestPtr::new(lp)),
        EM_STREAMOUT => stream_out(h, wp as u32, GuestPtr::new(lp)),
        EM_SETTEXTEX => {
            let how = GuestPtr::<TextEx>::new(wp).read();
            let t = if how.code_page == text::CP_UTF16 {
                text::of_string(text::wide(lp))
            } else {
                text::of_bytes(how.code_page, &text::narrow(lp))
            };
            let selection = how.flags & ST_SELECTION != 0;
            put_text(h, &t, selection, how.flags & ST_KEEPUNDO != 0);
            if selection { t.len() as u64 } else { 1 }
        }
        EM_GETTEXTEX => get_text_ex(h, GuestPtr::new(wp), lp),
        EM_GETTEXTLENGTHEX => {
            let how = GuestPtr::<TextEx>::new(wp).read();
            let mut t = contents(h);
            if how.flags & GTL_USECRLF == 0 {
                t = plain(&t);
            }
            if how.flags & GTL_NUMBYTES == 0 {
                t.len() as u64
            } else if how.code_page == text::CP_UTF16 {
                2 * t.len() as u64
            } else {
                text::to_code_page(how.code_page, &t).len() as u64
            }
        }

        // Looks.
        EM_SETBKGNDCOLOR => {
            let old = field!(b, Rich.back).read();
            set_back(h, b, if wp != 0 { im::GetSysColor(COLOR_WINDOW) } else { lp as u32 });
            u64::from(old)
        }
        EM_SETCHARFORMAT => format::set_char(h, b, wp as u32, lp),
        EM_GETCHARFORMAT => format::get_char(h, b, lp),
        EM_SETPARAFORMAT => format::set_para(lp),
        EM_GETPARAFORMAT => format::get_para(lp),
        // A line width, or 0 to wrap at the window's; with no device, 1 is
        // no wrapping.
        EM_SETTARGETDEVICE => edit(h, EM_RICH, set::NO_WRAP, u64::from(wp == 0 && lp != 0)),
        EM_SHOWSCROLLBAR => {
            im::ShowScrollBar(h, wp as i32, u32::from(lp != 0));
            0
        }
        EM_REQUESTRESIZE => {
            request_resize(h);
            0
        }
        EM_GETSCROLLPOS => {
            let y = (edit(h, EM_GETFIRSTVISIBLELINE, 0, 0) as i32).saturating_mul(line_height(h));
            GuestPtr::<Point>::new(lp).write(Point { x: 0, y });
            1
        }
        EM_SETSCROLLPOS => {
            let y = field!(GuestPtr::<Point>::new(lp), Point.y).read();
            let first = edit(h, EM_GETFIRSTVISIBLELINE, 0, 0) as i32;
            edit(h, EM_LINESCROLL, 0, (y / line_height(h) - first) as i64 as u64);
            1
        }

        // Settings.
        EM_SETEVENTMASK => {
            edit(h, EM_RICH, set::EVENTS, lp);
            let (s, e) = selection(h);
            field!(b, Rich.sel).write([s as u32, e as u32]);
            swap(field!(b, Rich.events), lp as u32)
        }
        EM_GETEVENTMASK => u64::from(field!(b, Rich.events).read()),
        EM_GETOPTIONS => u64::from(style(h) & OPTIONS),
        EM_SETOPTIONS => {
            let (old, v) = (style(h), lp as u32);
            let new = match wp {
                1 => v,
                2 => old | v,
                3 => old & v,
                4 => old ^ v,
                _ => old,
            } & OPTIONS;
            im::SetWindowLongW(h, GWL_STYLE, (old & !OPTIONS) | new);
            if (old ^ new) & ES_READONLY != 0 {
                edit(h, EM_SETREADONLY, u64::from(new & ES_READONLY != 0), 0);
            }
            u64::from(new)
        }
        EM_AUTOURLDETECT => {
            if wp != 0 {
                not_built(m, b"links (EM_AUTOURLDETECT)");
            }
            field!(b, Rich.urls).write(wp as u32);
            0
        }
        EM_GETAUTOURLDETECT => u64::from(field!(b, Rich.urls).read()),
        EM_SETLANGOPTIONS => {
            field!(b, Rich.language).write(lp as u32);
            1
        }
        EM_GETLANGOPTIONS => u64::from(field!(b, Rich.language).read()),
        EM_SETTYPOGRAPHYOPTIONS => {
            let f = field!(b, Rich.typography);
            f.write((f.read() & !(lp as u32)) | (wp as u32 & lp as u32));
            1
        }
        EM_GETTYPOGRAPHYOPTIONS => u64::from(field!(b, Rich.typography).read()),
        EM_SETEDITSTYLE => {
            let f = field!(b, Rich.edit_style);
            f.write((f.read() & !(lp as u32)) | (wp as u32 & lp as u32));
            u64::from(f.read())
        }
        EM_GETEDITSTYLE => u64::from(field!(b, Rich.edit_style).read()),
        EM_SETTEXTMODE => {
            field!(b, Rich.text_mode).write(wp as u32);
            0
        }
        EM_GETTEXTMODE => u64::from(field!(b, Rich.text_mode).read()),
        // The Edit control undoes one step: 0 forgets it, more changes
        // nothing.
        EM_SETUNDOLIMIT => {
            if wp == 0 {
                edit(h, EM_EMPTYUNDOBUFFER, 0, 0);
            }
            field!(b, Rich.undo_limit).write(wp as u32);
            wp.min(1)
        }
        EM_CANREDO | EM_REDO | EM_GETUNDONAME | EM_GETREDONAME | EM_STOPGROUPTYPING | EM_HIDESELECTION => 0,
        EM_CANPASTE => {
            let plain = wp == 0 || wp as u32 == CF_UNICODETEXT || wp == 1;
            u64::from(plain && im::IsClipboardFormatAvailable(CF_UNICODETEXT) != 0)
        }
        EM_PASTESPECIAL => {
            edit(h, WM_PASTE, 0, 0);
            0
        }
        // No object comes into the text, so nothing asks the callback.
        EM_SETOLECALLBACK => 1,
        EM_FORMATRANGE => {
            not_built(m, b"printing (EM_FORMATRANGE)");
            // All of the text is done, so that a printing loop ends.
            plain(&contents(h)).len() as u64
        }
        EM_USER..=EM_LAST => {
            let digit = |n: u32| b"0123456789ABCDEF"[(m >> n) as usize & 15];
            not_built(m, &[b'm', b'e', b's', b's', b'a', b'g', b'e', b' ', digit(8), digit(4), digit(0)]);
            0
        }
        _ => edit(h, m, wp, lp),
    }
}

/// `t` as RichEdit gives it out.
fn plain(t: &[u16]) -> W {
    let mut w = text::units();
    w.extend(re::units(t));
    w
}

/// EM_FINDTEXT and EM_FINDTEXTEX: where the text at `lp` (both structures
/// start alike) stands.
fn find(h: u64, flags: u32, lp: u64, ansi: bool) -> Option<(usize, usize)> {
    let ft = GuestPtr::<TextRange>::new(lp).read();
    let mut what = text::units();
    if ansi {
        text::from_code_page(text::CP_ACP, &text::narrow(nt_types::wide(ft.text)), &mut what);
    } else {
        what = text::wide(nt_types::wide(ft.text));
    }
    let what = text::for_edit(&what);
    let end = |v: i32| if v < 0 { usize::MAX } else { v as usize };
    let mut same =
        |a: u16, b: u16| im::CompareStringOrdinal(ptr::addr_of(&mut { a }), 1, ptr::addr_of(&mut { b }), 1, 1) == 2;
    re::find(&contents(h), &what[..what.len() - 1], flags, (end(ft.range.min), end(ft.range.max)), &mut same)
}

/// EM_GETTEXTEX: the text or the selection in a code page, as many
/// characters as fit before a NUL.
fn get_text_ex(h: u64, how: GuestPtr<GetTextEx>, out: u64) -> u64 {
    let how = how.read();
    let all = contents(h);
    let part = if how.flags & GT_SELECTION != 0 {
        let (s, e) = selection(h);
        &all[s.min(all.len())..e.min(all.len())]
    } else {
        &all[..]
    };
    let mut t = text::units();
    if how.flags & GT_USECRLF != 0 {
        t.extend_from_slice(part);
    } else {
        t.extend(re::units(part));
    }
    if how.code_page == text::CP_UTF16 {
        let room = (how.size as usize / 2).saturating_sub(1);
        t.truncate(room);
        return if how.size < 2 { 0 } else { text::put(out, t.into_iter(), false) };
    }
    if how.size == 0 {
        return 0;
    }
    let mut b = text::to_code_page(how.code_page, &t);
    // Characters whole: units go until the bytes fit.
    while b.len() + 1 > how.size as usize {
        let over = b.len() + 1 - how.size as usize;
        t.truncate(t.len().saturating_sub(over.div_ceil(4).max(1)));
        b = text::to_code_page(how.code_page, &t);
    }
    ptr::write_bytes(GuestPtr::new(out), &b);
    GuestPtr::<u8>::new(out).add(b.len()).write(0);
    b.len() as u64
}
