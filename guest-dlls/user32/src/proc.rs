//! Calling window procedures (M9 Task 23): user32 calls every procedure in
//! guest code, converting text and character messages between the
//! caller's character set and the procedure's (D332), under the exception
//! policy of the path that calls it (run r2's fatal family):
//! - `DispatchMessage` and a send to a window of the calling thread call
//!   the procedure as a plain call: an exception reaches the caller's
//!   handlers (fatal 1, 2);
//! - sent work from another thread and the creation and destruction
//!   notifications arrive as Windows' kernel callbacks do: an exception
//!   leaving the procedure ends the process with
//!   `STATUS_FATAL_USER_CALLBACK_EXCEPTION` (fatal 3, 4);
//! - a timer procedure's exception is swallowed (fatal 5).
//!
//! What a call holds while a procedure of the program runs, a converted text or the
//! thread's DPI context, is in a [`keeping`]: an exception that the program catches
//! ends the call, and lets go of it (D1499).

use controls::boxtext::{self, Text as BoxText};
use controls::edittext::{self, EM_GETLINE, EM_REPLACESEL, EM_SETPASSWORDCHAR};
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{CreateStructW, ExceptionRecord, disposition as disp};
use nt_types::window::{self as op, dpi};

use crate::bridge::{Win32, ask, set_last};
use crate::handle::{DpiContext, Hwnd};
use crate::imports as k;
use crate::message::{AsyncFn, Charset, HookFn, LParam, LResult, Message, TimerFn, WParam, WndProc, WndProcFn, wm};
use crate::ptr::{self, FnPtr, GuestFn, GuestPtr, GuestSlice, keeping};
use crate::strings::{Text, Unit, byte_to_w, converted_len, max_char_size, w_to_byte};
use crate::window::{Window, writable};

/// `STATUS_FATAL_USER_CALLBACK_EXCEPTION`.
const FATAL_CALLBACK: u32 = 0xC000_041D;

/// What becomes of an exception that leaves a procedure of the program's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Guard {
    /// A plain call: the caller's handlers get it.
    None,
    /// A callback Windows makes from the kernel: it ends the process.
    Fatal,
    /// A timer procedure: it is swallowed.
    Swallow,
}

/// An exception leaves a procedure Windows calls back from the kernel: the
/// process ends (run r2, fatal 3 and 4: exit code 0xC000041D, and the
/// receiver's own handler around its GetMessage loop never runs).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) extern "system" fn fatal_handler(record: Ptr, _frame: Ptr, _context: Ptr, _dispatcher: Ptr) -> u32 {
    if !unwinding(record_of(record)) {
        k::NtTerminateProcess(crate::handle::Handle::from_wide(u64::MAX), FATAL_CALLBACK);
    }
    disp::CONTINUE_SEARCH
}

fn record_of(record: Ptr) -> GuestPtr<ExceptionRecord> {
    GuestPtr::new(nt_types::wide(record))
}

/// Is this a handler's second call, while the frames go?
fn unwinding(record: GuestPtr<ExceptionRecord>) -> bool {
    field!(record, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND != 0
}

/// An exception leaves a timer procedure: unwound and dropped.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) extern "system" fn swallow_handler(record: Ptr, frame: Ptr, context: Ptr, _dispatcher: Ptr) -> u32 {
    if unwinding(record_of(record)) {
        return disp::CONTINUE_SEARCH;
    }
    let code = field!(record_of(record), ExceptionRecord.exception_code).read();
    #[cfg(target_arch = "x86")]
    {
        let _ = context;
        k::RtlUnwind(nt_types::wide(frame), 0, nt_types::wide(record), 0);
        ptr::guarded_caught32(nt_types::wide(frame), code)
    }
    #[cfg(not(target_arch = "x86"))]
    {
        k::RtlUnwindEx(frame, ptr::caught_landing(), record, u64::from(code), context, 0);
        disp::CONTINUE_SEARCH
    }
}

impl Guard {
    /// `f` with four pointer-sized arguments; 0 when its exception was swallowed.
    fn guarded(self, f: u64, args: [Ptr; 4]) -> Ptr {
        ptr::guarded_call4(self == Guard::Fatal, f, args).unwrap_or(0)
    }

    /// Give `m` to window procedure `f`.
    pub(crate) fn window(self, f: WndProc, m: Message) -> LResult {
        if self == Guard::None {
            return GuestFn::<WndProcFn>::new(f.addr()).call((m.hwnd, m.id, m.wp, m.lp));
        }
        let answer = self.guarded(f.addr(), [m.hwnd.raw(), m.id as Ptr, m.wp.raw(), m.lp.raw()]);
        LResult::number(nt_types::wide(answer))
    }

    /// Call the timer procedure `f` for timer `id`, at `time`.
    /// What it leaves is what `DispatchMessage` answers.
    pub(crate) fn timer(self, f: FnPtr<TimerFn>, hwnd: Hwnd, message: u32, id: WParam, time: u32) -> LResult {
        if self == Guard::None {
            return GuestFn::<TimerFn>::new(f.addr()).call((hwnd, message, id, time));
        }
        let answer = self.guarded(f.addr(), [hwnd.raw(), message as Ptr, id.raw(), time as Ptr]);
        LResult::number(nt_types::wide(answer))
    }
}

/// Call hook procedure `f`, as the kernel does. Windows passes three arguments;
/// the fourth is what is in its register.
pub(crate) fn call_hook(f: FnPtr<HookFn>, code: i32, wp: WParam, lp: LParam) -> LResult {
    // The code widens with its sign on x64, as the registers of a C caller may.
    let code = nt_types::narrow(i64::from(code) as u64);
    #[cfg(not(target_arch = "x86"))]
    let answer = Guard::Fatal.guarded(f.addr(), [code, wp.raw(), lp.raw(), 0]);
    #[cfg(target_arch = "x86")]
    let answer = ptr::guarded_call3(f.addr(), [code, wp.raw(), lp.raw()]);
    LResult::number(nt_types::wide(answer))
}

/// Tell the program's `f` that the message it sent got `answer`.
pub(crate) fn call_back(f: FnPtr<AsyncFn>, hwnd: Hwnd, message: u32, data: WParam, answer: LResult) {
    if let Some(f) = f.get() {
        f.call((hwnd, message, data, answer));
    }
}

// ------------------------------------------------------------ the DPI context

/// The thread's DPI context, which it gets back.
struct Context(DpiContext);

impl Drop for Context {
    fn drop(&mut self) {
        let _: DpiContext = ask(op::DPI, (dpi::SET_THREAD, self.0)).quiet();
    }
}

/// `f` with the thread in the DPI awareness context of window `hwnd`.
pub(crate) fn in_context_of<R>(hwnd: Hwnd, f: impl FnOnce() -> R) -> R {
    let old: DpiContext = ask(op::DPI, (dpi::ENTER, hwnd)).quiet();
    // NULL: it is in that one already.
    if old.is_null() { f() } else { keeping(Context(old), |_| f()).1 }
}

// ------------------------------------------------------------ the procedure

/// A window procedure and the character set of the texts it takes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Target {
    pub procedure: WndProc,
    pub charset: Charset,
}

impl Target {
    /// Give it `m`, whose text is in the character set `from`, converting what the
    /// sets change: WM_SETTEXT's string, WM_GETTEXT's buffer and
    /// WM_GETTEXTLENGTH's answer, the character messages' WPARAM, the names of
    /// WM_NCCREATE's and WM_CREATE's CREATESTRUCT (run r1, the aw family), a list
    /// box's or combo box's strings, buffers and lengths ([`box_text`]), and an edit
    /// control's string and line buffer (D1104). Other messages pass unchanged.
    pub(crate) fn call(self, guard: Guard, m: Message, from: Charset) -> LResult {
        let call = |m| guard.window(self.procedure, m);
        if self.charset == from {
            call(m)
        } else if from.is_ansi() {
            across::<u8>(m, call)
        } else {
            across::<u16>(m, call)
        }
    }

    /// [`call`](Self::call) as the system does it: the thread runs the procedure in
    /// the window's DPI awareness context and gets its own back after (M9 Task 25,
    /// D339). `entered`: it is in it already, as the host's record says (D600).
    pub(crate) fn call_in_context(self, entered: bool, guard: Guard, m: Message, from: Charset) -> LResult {
        let call = || self.call(guard, m, from);
        if entered { call() } else { in_context_of(m.hwnd, call) }
    }
}

/// Give `m`, whose text is of `U`, to the procedure of the other set that `call`
/// reaches.
fn across<U: Unit>(m: Message, call: impl Fn(Message) -> LResult + Copy) -> LResult {
    match m.id {
        wm::GETTEXT => get_text::<U>(m, call),
        wm::GETTEXTLENGTH => text_length::<U>(m, call),
        EM_GETLINE if is_address(m.lp) => edit_line::<U>(m, call),
        _ => match box_text(m) {
            Some(BoxText::Out { length }) if is_address(m.lp) => box_get_text::<U>(m, length, call),
            Some(BoxText::Length { text }) => box_text_length::<U>(m, text, call),
            _ => text_in::<U>(m, call),
        },
    }
}

/// Is `lp` a string's address, and not a number in its place?
fn is_address(lp: LParam) -> bool {
    lp.wide() > 0xFFFF
}

/// The text of a list box's or combo box's message, by its number and the window's
/// style: a program's class around the system's has a name of its own, and the
/// numbers below WM_USER are the system's (Learn, WM_USER).
fn box_text(m: Message) -> Option<BoxText> {
    boxtext::text_of(m.id, || m.hwnd.style())
}

// ------------------------------------------------------------ text that goes in

/// `f` with `m`, whose text is of the set other than `to`, converted to `to`:
/// WM_SETTEXT's string (0 and no call when there is no memory for it), the
/// character messages' WPARAM, the names of WM_NCCREATE's and WM_CREATE's
/// CREATESTRUCT, the string of a list box's, combo box's or edit control's message (a
/// number is none). Other messages pass unchanged.
pub(crate) fn with_text(m: Message, to: Charset, f: impl FnOnce(Message) -> LResult) -> LResult {
    if to.is_ansi() { text_in::<u16>(m, f) } else { text_in::<u8>(m, f) }
}

fn text_in<U: Unit>(m: Message, f: impl FnOnce(Message) -> LResult) -> LResult {
    let to = U::Other::SET;
    match m.id {
        wm::SETTEXT if !m.lp.is_zero() => string_in::<U>(m, 0, f),
        wm::NCCREATE | wm::CREATE if !m.lp.is_zero() => {
            // What refuses the window.
            let no_memory = LResult::signed(if m.id == wm::CREATE { -1 } else { 0 });
            with_names(m.lp.ptr(), to, no_memory, |cs| f(m.with_lp(LParam::at(cs))))
        }
        crate::mdi::WM_MDICREATE if !m.lp.is_zero() => {
            LResult::number(crate::mdi::with_names(m.lp.wide(), to.is_ansi(), |names| {
                f(m.with_lp(LParam::number(names))).wide()
            }))
        }
        // EM_REPLACESEL has no answer: nothing to say without memory.
        EM_REPLACESEL if is_address(m.lp) => string_in::<U>(m, 0, f),
        // A posted path is user32's own, in UTF-16 always (D1315).
        id if controls::pointers::is_directory(id) && crate::dirlist::is_posted(m.lp.wide()) => f(m),
        id => match box_text(m) {
            Some(BoxText::In { no_memory }) if is_address(m.lp) => string_in::<U>(m, no_memory, f),
            _ => f(m.with_wp(convert_char(id, m.wp, to))),
        },
    }
}

/// `f` with `m`, whose LPARAM is a string.
fn string_in<U: Unit>(m: Message, no_memory: u64, f: impl FnOnce(Message) -> LResult) -> LResult {
    with_string::<U>(m.lp.ptr(), LResult::number(no_memory), |s| f(m.with_lp(LParam::at(s))))
}

/// `f` with a copy of the string at `s` in the other character set; `no_memory` and
/// no call when there is none for it.
pub(crate) fn with_string<U: Unit>(
    s: GuestPtr<U>,
    no_memory: LResult,
    f: impl FnOnce(GuestPtr<U::Other>) -> LResult,
) -> LResult {
    match Text::<U::Other>::from_other(s) {
        Some(copy) => keeping(copy, |copy| f(copy.ptr())).1,
        None => no_memory,
    }
}

/// The messages whose WPARAM is a character (D408): WM_IME_CHAR too (r2
/// and r4 cp-*-sendw-imechar-to-a-3042: `?`), and an edit control's password
/// character (inferred, D1104).
fn is_char(m: u32) -> bool {
    matches!(m, wm::CHAR | wm::DEADCHAR | wm::SYSCHAR | wm::SYSDEADCHAR | wm::IME_CHAR | EM_SETPASSWORDCHAR)
}

/// A character message's WPARAM, ANSI to Unicode: each of its two low
/// bytes converts through the system code page, the second into the high
/// word (D408, D420; run r1 aw-send-a-char-high-to-w: 0x1E9 is 0x100E9;
/// r2 and r4 cp-*-senda-to-w-82a0: 0x201A00A0, -a082: 0xA0201A).
pub(crate) fn char_a_to_w(wp: WParam) -> WParam {
    let [low, high] = wp.low().to_le_bytes();
    WParam::pair(byte_to_w(low), if high == 0 { 0 } else { byte_to_w(high) })
}

/// A character message's WPARAM, Unicode to ANSI through the system code
/// page (D408): `?` for a character it lacks (run r1,
/// aw-send-w-char-cjk-to-a).
pub(crate) fn char_w_to_a(wp: WParam) -> WParam {
    // The high word back to its byte, as [`char_a_to_w`] made it: an ANSI
    // character message posted and retrieved as ANSI keeps its WPARAM
    // (r2 and r4 cp-*-defa-imechar-82a0: 0x82A0).
    let high = if wp.high() == 0 { 0 } else { w_to_byte(wp.high()) };
    WParam::pair(u16::from_le_bytes([w_to_byte(wp.low()), high]), 0)
}

/// Message `m`'s WPARAM for the character set `to`, from the other.
pub(crate) fn convert_char(m: u32, wp: WParam, to: Charset) -> WParam {
    if !is_char(m) {
        wp
    } else if to.is_ansi() {
        char_w_to_a(wp)
    } else {
        char_a_to_w(wp)
    }
}

/// `f` with a copy of the CREATESTRUCT at `at`, its names converted to `to` from the
/// other set; `no_memory` and no call when there is none for them.
pub(crate) fn with_names(
    at: GuestPtr<CreateStructW>,
    to: Charset,
    no_memory: LResult,
    f: impl FnOnce(GuestPtr<CreateStructW>) -> LResult,
) -> LResult {
    if to.is_ansi() { names_in::<u16>(at, no_memory, f) } else { names_in::<u8>(at, no_memory, f) }
}

fn names_in<U: Unit>(
    at: GuestPtr<CreateStructW>,
    no_memory: LResult,
    f: impl FnOnce(GuestPtr<CreateStructW>) -> LResult,
) -> LResult {
    let mut cs = at.read();
    let converted = |p: Ptr, none: bool| {
        if none { Some(None) } else { Text::<U::Other>::from_other(GuestPtr::new(nt_types::wide(p))).map(Some) }
    };
    let names = converted(cs.name, cs.name == 0).and_then(|name| {
        let (name, class) = keeping(name, |_| converted(cs.class, nt_types::wide(cs.class) <= 0xFFFF));
        Some((name, class?))
    });
    let Some(names) = names else {
        set_last(Win32::NOT_ENOUGH_MEMORY);
        return no_memory;
    };
    if let Some(name) = &names.0 {
        cs.name = name.ptr().arg();
    }
    if let Some(class) = &names.1 {
        cs.class = class.ptr().arg();
    }
    // An MDI child's parameter is its MDICREATESTRUCT, with names of its own
    // (D1314).
    let mdi = cs.ex_style & crate::mdi::WS_EX_MDICHILD != 0
        && cs.create_params != 0
        && crate::mdi::is_client(nt_types::wide_s(cs.hwnd_parent));
    let call = move || {
        if mdi {
            let answer = crate::mdi::with_names(nt_types::wide(cs.create_params), U::Other::SET.is_ansi(), |m| {
                cs.create_params = nt_types::narrow(m);
                f(GuestPtr::of(&mut cs)).wide()
            });
            return LResult::number(answer);
        }
        f(GuestPtr::of(&mut cs))
    };
    keeping(names, |_| call()).1
}

// ------------------------------------------------------------ text that comes out

/// The text WM_GETTEXT gives in a buffer of user32's own with room for `size` units
/// and one more, and the procedure's answer; `None` without memory. A text is as long
/// as the answer says, at most (native run D35).
fn asked_text<P: Unit>(hwnd: Hwnd, size: usize, call: impl Fn(Message) -> LResult) -> Option<(Text<P>, LResult)> {
    let room = Text::<P>::room(size)?;
    let (mut text, answer) = keeping(room, |room| {
        call(Message::new(hwnd, wm::GETTEXT, WParam::number(size as u64), LParam::at(room.ptr())))
    });
    text.end_at(usize::try_from(answer.wide()).unwrap_or(usize::MAX));
    Some((text, answer))
}

/// WM_GETTEXT for a buffer of `U`s (run r1): an ANSI procedure gets a buffer of twice
/// the units in bytes, a Unicode one the same count; the text is converted into the
/// caller's buffer as far as it fits, with a terminator only if one fits. The answer
/// is the procedure's, at most the size it was given and 2. A buffer that is not
/// there, or not all of it, gets nothing, and the procedure no message (native runs
/// D35 and D36).
fn get_text<U: Unit>(m: Message, call: impl Fn(Message) -> LResult) -> LResult {
    let to = GuestSlice::<U>::new(m.lp.ptr(), m.wp.wide() as usize);
    let size = to.len().saturating_mul(size_of::<U>());
    if to.is_null() || !writable(to.ptr().cast(), size) {
        return LResult::ZERO;
    }
    let Some((text, answer)) = asked_text::<U::Other>(m.hwnd, size, call) else { return LResult::ZERO };
    let Some(text) = Text::<U>::converted(text.all()) else { return LResult::ZERO };
    let fit = text.len().min(to.len());
    ptr::copy(to.ptr().addr(), text.ptr().addr(), (fit * size_of::<U>()) as u64);
    if fit < to.len() {
        to.set(fit, U::default());
    }
    let most = LResult::number(size as u64 + 2);
    if answer.wide() > most.wide() {
        most
    } else if !answer.is_zero() && max_char_size() != 1 {
        // In UTF-8 the procedure's count is not the caller's (inferred).
        LResult::number(fit as u64)
    } else {
        answer
    }
}

/// WM_GETTEXTLENGTH of a procedure of the other set: when it says that there is a text, how
/// long the first units of its buffer are in `U`s, as many as WM_GETTEXT's answer says
/// (native runs D35 and D36).
fn text_length<U: Unit>(m: Message, call: impl Fn(Message) -> LResult) -> LResult {
    /// Longer than any window's text; what a procedure says may be anything.
    const MOST: u32 = 1 << 24;
    let n = call(m);
    if n.int() <= 0 {
        return n;
    }
    let size = n.uint().min(MOST) as usize + 1;
    let Some(room) = Text::<U::Other>::room(size) else { return n };
    let (room, answer) = keeping(room, |room| {
        call(Message::new(m.hwnd, wm::GETTEXT, WParam::number(size as u64), LParam::at(room.ptr())))
    });
    if answer.int() <= 0 {
        return answer;
    }
    let given = GuestSlice::new(room.ptr(), size.min(answer.uint() as usize));
    LResult::number(converted_len(given) as u64)
}

/// Item `m.wp`'s text from a list box or combo box, as its procedure gives it
/// (message `text`) in a buffer of the `n` characters it says and a NUL; the error it
/// answers, or LB_ERR without memory.
fn box_item<P: Unit>(m: Message, text: u32, n: LResult, call: impl Fn(Message) -> LResult) -> Result<Text<P>, LResult> {
    const ERR: LResult = LResult::number(boxtext::ERR);
    let n = usize::try_from(n.wide()).ok().filter(|n| *n <= i32::MAX as usize).ok_or(ERR)?;
    let room = Text::<P>::room(n).ok_or(ERR)?;
    let (mut item, answer) = keeping(room, |room| call(Message { id: text, lp: LParam::at(room.ptr()), ..m }));
    if (answer.wide() as i64) < 0 {
        return Err(answer);
    }
    item.end_at(n);
    Ok(item)
}

/// LB_GETTEXT and CB_GETLBTEXT across character sets. The caller's buffer has no
/// size: Learn has it hold the text and its NUL, so the text goes in whole. The answer
/// is its length in the caller's characters, "excluding the terminating null
/// character".
fn box_get_text<U: Unit>(m: Message, length: u32, call: impl Fn(Message) -> LResult + Copy) -> LResult {
    let n = call(Message { id: length, lp: LParam::ZERO, ..m });
    if (n.wide() as i64) < 0 {
        return n;
    }
    let item = match box_item::<U::Other>(m, m.id, n, call) {
        Ok(item) => item,
        Err(answer) => return answer,
    };
    let Some(text) = Text::<U>::converted(item.all()) else { return LResult::number(boxtext::ERR) };
    let (_, n) = keeping((item, text), |(_, text)| text.copy_to(GuestSlice::new(m.lp.ptr(), text.len() + 1)));
    LResult::number(n as u64)
}

/// LB_GETTEXTLEN and CB_GETLBTEXTLEN across character sets: the text's length in the
/// caller's characters. Learn lets the answer be larger, never smaller. A code page of
/// single bytes has as many bytes as units, so the procedure's own answer does;
/// another one's text is asked for and measured.
fn box_text_length<U: Unit>(m: Message, text: u32, call: impl Fn(Message) -> LResult + Copy) -> LResult {
    let n = call(m);
    if n.wide() as i64 <= 0 || max_char_size() == 1 {
        return n;
    }
    match box_item::<U::Other>(m, text, n, call) {
        Ok(item) => LResult::number(converted_len(item.all()) as u64),
        Err(_) => n,
    }
}

/// EM_GETLINE across character sets, the buffer at `m.lp` with its size in its first
/// WORD: the line the procedure gives, converted, as many whole characters as the
/// buffer holds and no terminator; their number in the caller's characters (D1104).
fn edit_line<U: Unit>(m: Message, call: impl Fn(Message) -> LResult) -> LResult {
    let max = m.lp.ptr::<u16>().read_once();
    let request = edittext::line_request(max, max_char_size(), !U::SET.is_ansi());
    // A word at least, for the size.
    let Some(line) = Text::<U::Other>::room(usize::from(request) + 1) else { return LResult::ZERO };
    let (answer, n) = keeping(line, |line| {
        line.ptr().cast::<u16>().write(request);
        call(m.with_lp(LParam::at(line.ptr()))).wide().min(u64::from(request)) as usize
    });
    let line = GuestSlice::new(answer.ptr(), n);
    let to = GuestSlice::<U>::new(m.lp.ptr(), usize::from(max));
    let Some(text) = Text::<U>::converted(line) else { return LResult::ZERO };
    let fit = if text.len() <= to.len() { text.len() } else { whole::<U>(line, &text, to.len()) };
    keeping((answer, text), |(_, text)| {
        ptr::copy(to.ptr().addr(), text.ptr().addr(), (fit * size_of::<U>()) as u64);
    });
    LResult::number(fit as u64)
}

/// How many of the units of `text`, which is `line` converted, are its whole
/// characters that fit in `max`.
fn whole<U: Unit>(line: GuestSlice<U::Other>, text: &Text<U>, max: usize) -> usize {
    if !U::SET.is_ansi() {
        let units = GuestSlice::<u16>::new(text.ptr().cast(), text.len());
        return edittext::whole_characters(units.len(), max, |i| units.get(i), |_, n| n);
    }
    // The units of the line that fit, then the bytes they take.
    let units = GuestSlice::<u16>::new(line.ptr().cast(), line.len());
    let bytes = |at: usize, n: usize| converted_len(GuestSlice::new(units.ptr().add(at), n));
    let fit = edittext::whole_characters(units.len(), max, |i| units.get(i), bytes);
    bytes(0, fit)
}
