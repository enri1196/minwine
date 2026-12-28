//! The console functions (M9 Task 40; D57, D650, D651).
//!
//! A process whose host std descriptors include a terminal is attached to a
//! console (D651 item 1); one without is D57's process without a console.
//! The calls slice 2 implements reach the NT layer's `console` module
//! through the private call `MinwineConsole` (`nt_types::console`), which
//! answers `STATUS_INVALID_HANDLE` (error 6) without a console: modes,
//! code pages, the title, the screen buffer's size, window and cursor.
//! Slice 3's input (D652) is real: `ReadConsoleW`/`A` (cooked and character
//! reads), `PeekConsoleInput*`, `ReadConsoleInput*` and their `Ex` forms,
//! `GetNumberOfConsoleInputEvents`, `FlushConsoleInputBuffer` and
//! `WriteConsoleInput*`. Slice 4's output (D653, D658) is real too:
//! `WriteConsoleW`/`A` through the output code page and mode onto the
//! shadow screen buffer, and the screen-buffer calls on it
//! (`Read`/`WriteConsoleOutput*`, `FillConsoleOutput*`,
//! `ScrollConsoleScreenBuffer*`, `SetConsoleTextAttribute`,
//! `CreateConsoleScreenBuffer`, `SetConsoleActiveScreenBuffer`). Every
//! other console call keeps D57's answer.
//! Slice 5's control events (D654) are real too: `SetConsoleCtrlHandler`'s
//! handler chain and ignore flag, `GenerateConsoleCtrlEvent`, and
//! `CtrlRoutine`, which the runtime runs on a new thread for each event.
//! Slice 6 (D655, D658 item 5): `AllocConsole`, `AllocConsoleWithOptions`,
//! `AttachConsole`, `FreeConsole`, `GetConsoleProcessList`,
//! `GetConsoleWindow` (NULL for every console: minwine makes no window)
//! and the pseudoconsole calls over an owned PTY.

use core::mem::size_of;

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, read_u32, write_ptr, write_u8, write_u32};
use guest_common::sync::SpinLock;
use nt_types::abi::{
    CharInfo, ConsoleCursorInfo, ConsoleReadConsoleControl, ConsoleScreenBufferInfo, ConsoleScreenBufferInfoEx, Coord,
    InputRecord, IoStatusBlock, RtlUserProcessParameters, SmallRect,
};
use nt_types::console::{
    AllocReply, AllocRequest, AttachRequest, ClosePseudoRequest, CreatePseudoRequest, CreateScreenBufferRequest,
    FillRequest, GenerateRequest, InputHeader, MAX_TITLE, MAX_TRANSFER, ReadAttrsRequest, ReadCharsRequest, ReadHeader,
    RectRequest, ResizePseudoRequest, STATUS_READ_ABORTED, ScrollRequest, SetCpRequest, WindowInfoRequest,
    WriteCharsHeader, WriteInputHeader, ctrl_event, ctrl_op, input_op, op, output_op, read_flag as rf,
};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::base::{self, FALSE, INVALID_HANDLE_VALUE, TRUE, bool_of, err, fail};
use crate::codepage::{self, CodePage};
use crate::imports::{self, HeapBlock};
use nt_types::{Ptr, SPtr};

/// Define console functions that fail with `$e`, returning `$r`: D57's
/// answers, for the calls later slices implement.
macro_rules! no_console {
    ($e:expr, $r:expr => $( fn $name:ident($($a:ident: $t:ty),*) -> $ret:ty; )*) => {
        $(
            #[doc = concat!("`", stringify!($name), "`: no console (D57).")]
            #[unsafe(no_mangle)]
            pub extern "system" fn $name($(_: $t),*) -> $ret {
                base::set_error($e);
                $r
            }
        )*
    };
}

no_console! { err::INVALID_HANDLE, FALSE =>
    fn SetConsoleScreenBufferInfoEx(h: SPtr, i: Ptr) -> u32;
    fn GetCurrentConsoleFont(h: SPtr, m: u32, f: Ptr) -> u32;
    fn GetCurrentConsoleFontEx(h: SPtr, m: u32, f: Ptr) -> u32;
    fn SetCurrentConsoleFontEx(h: SPtr, m: u32, f: Ptr) -> u32;
    fn GetConsoleDisplayMode(m: Ptr) -> u32;
    fn SetConsoleDisplayMode(h: SPtr, f: u32, c: Ptr) -> u32;
    fn GetConsoleHistoryInfo(i: Ptr) -> u32;
    fn SetConsoleHistoryInfo(i: Ptr) -> u32;
    fn GetConsoleSelectionInfo(i: Ptr) -> u32;
    fn GetNumberOfConsoleMouseButtons(n: Ptr) -> u32;
    fn AddConsoleAliasW(s: Ptr, t: Ptr, e: Ptr) -> u32;
    fn AddConsoleAliasA(s: Ptr, t: Ptr, e: Ptr) -> u32;
    fn SetConsoleNumberOfCommandsW(n: u32, e: Ptr) -> u32;
    fn SetConsoleNumberOfCommandsA(n: u32, e: Ptr) -> u32;
    fn SetConsoleCursor(h: SPtr, c: SPtr) -> u32;
    fn ExpungeConsoleCommandHistoryW(e: Ptr) -> u32;
    fn ExpungeConsoleCommandHistoryA(e: Ptr) -> u32;
    fn VerifyConsoleIoHandle(h: SPtr) -> u32;
    fn CloseConsoleHandle(h: SPtr) -> u32;
}

no_console! { err::INVALID_HANDLE, 0 =>
    fn GetConsoleAliasW(s: Ptr, t: Ptr, n: u32, e: Ptr) -> u32;
    fn GetConsoleAliasA(s: Ptr, t: Ptr, n: u32, e: Ptr) -> u32;
    fn GetConsoleAliasesW(b: Ptr, n: u32, e: Ptr) -> u32;
    fn GetConsoleAliasesA(b: Ptr, n: u32, e: Ptr) -> u32;
    fn GetConsoleAliasesLengthW(e: Ptr) -> u32;
    fn GetConsoleAliasesLengthA(e: Ptr) -> u32;
    fn GetConsoleAliasExesW(b: Ptr, n: u32) -> u32;
    fn GetConsoleAliasExesA(b: Ptr, n: u32) -> u32;
    fn GetConsoleAliasExesLengthW() -> u32;
    fn GetConsoleAliasExesLengthA() -> u32;
    fn GetConsoleCommandHistoryW(b: Ptr, n: u32, e: Ptr) -> u32;
    fn GetConsoleCommandHistoryA(b: Ptr, n: u32, e: Ptr) -> u32;
    fn GetConsoleCommandHistoryLengthW(e: Ptr) -> u32;
    fn GetConsoleCommandHistoryLengthA(e: Ptr) -> u32;
    fn GetConsoleFontSize(h: SPtr, f: u32) -> u32;
}

/// `MinwineConsole(h, op, input, in_len, output, out_len, ret)`: the
/// NTSTATUS.
fn call(h: u64, op: u32, input: u64, in_len: usize, output: u64, out_len: usize, ret: u64) -> u32 {
    let args = [h, u64::from(op), input, in_len as u64, output, out_len as u64, ret];
    ptr::gate_call(&RawCall::new(Sysno::MinwineConsole, &args)).0
}

fn ok(s: u32) -> bool {
    NtStatus(s).is_success()
}

/// A `u32` the console answers, or 0 with the error set.
fn get_u32(h: u64, op: u32, input: u32) -> Result<u32, u32> {
    let (mut i, mut v) = (input, 0u32);
    let s = call(h, op, addr_of(&mut i), 4, addr_of(&mut v), 4, 0);
    if ok(s) { Ok(v) } else { Err(base::nt_error(s)) }
}

/// An operation with a `u32` input and no output, as a BOOL.
fn set_u32(h: u64, op: u32, v: u32) -> u32 {
    let mut v = v;
    bool_of(call(h, op, addr_of(&mut v), 4, 0, 0, 0))
}

/// `BOOL GetConsoleMode(HANDLE, LPDWORD)` (D651 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleMode(h: SPtr, mode: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let mode = nt_types::wide(mode);
    bool_of(call(h, op::GET_MODE, 0, 0, mode, 4, 0))
}

/// `BOOL SetConsoleMode(HANDLE, DWORD)`: an input mode is stored before it
/// is checked (D651 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleMode(h: SPtr, mode: u32) -> u32 {
    let h = nt_types::wide_s(h);
    set_u32(h, op::SET_MODE, mode)
}

/// `UINT GetConsoleCP(void)`: 0 with error 6 without a console.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleCP() -> u32 {
    get_u32(0, op::GET_CP, 0).unwrap_or(0)
}

/// `UINT GetConsoleOutputCP(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleOutputCP() -> u32 {
    get_u32(0, op::GET_CP, 1).unwrap_or(0)
}

fn set_cp(which: u32, cp: u32) -> u32 {
    let mut v = SetCpRequest { which, code_page: cp };
    bool_of(call(0, op::SET_CP, addr_of(&mut v), size_of::<SetCpRequest>(), 0, 0, 0))
}

/// `BOOL SetConsoleCP(UINT)`: a code page `IsValidCodePage` accepts, else
/// 87 (D651 item 5). The last error after success is left alone.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCP(cp: u32) -> u32 {
    set_cp(0, cp)
}

/// `BOOL SetConsoleOutputCP(UINT)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleOutputCP(cp: u32) -> u32 {
    set_cp(1, cp)
}

/// The title (`which` 0) or the original title (1) into `buf` of `n`
/// units (D651 item 6): at most `n - 1` units and a NUL, the whole length
/// returned; `n == 0` returns 0 and writes nothing.
fn title_w(which: u32, buf: u64, n: u32) -> u32 {
    let mut w = which;
    if n == 0 {
        let s = call(0, op::GET_TITLE, addr_of(&mut w), 4, 0, 0, 0);
        if !ok(s) {
            base::nt_error(s);
        }
        return 0;
    }
    let cap = (n as usize - 1).min(MAX_TITLE);
    let mut len = 0u32;
    let s = call(0, op::GET_TITLE, addr_of(&mut w), 4, buf, 2 * cap, addr_of(&mut len));
    if !ok(s) {
        base::nt_error(s);
        return 0;
    }
    GuestPtr::<u16>::new(buf).add((len as usize).min(cap)).write(0);
    len
}

/// The title through the input code page (D651 item 6): its bytes and a
/// NUL if they fit in `n`; else 0 with error 0 and an empty buffer.
fn title_a(which: u32, buf: u64, n: u32) -> u32 {
    let (mut w, mut len) = (which, 0u32);
    let s = call(0, op::GET_TITLE, addr_of(&mut w), 4, 0, 0, addr_of(&mut len));
    if !ok(s) {
        base::nt_error(s);
        return 0;
    }
    if n == 0 {
        return 0;
    }
    let Some(units) = HeapBlock::new(2 * u64::from(len) + 2) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let s = call(0, op::GET_TITLE, addr_of(&mut w), 4, units.addr(), 2 * len as usize, addr_of(&mut len));
    if !ok(s) {
        base::nt_error(s);
        return 0;
    }
    if len == 0 {
        write_u8(buf, 0);
        return 0;
    }
    let cp = CodePage(GetConsoleCP());
    let null = GuestPtr::null();
    let from = GuestPtr::new(units.addr());
    let need = codepage::WideCharToMultiByte(cp, 0, from, len as i32, null, 0, null, GuestPtr::null());
    if need <= 0 || need as u32 + 1 > n {
        write_u8(buf, 0);
        base::set_error(err::SUCCESS);
        return 0;
    }
    codepage::WideCharToMultiByte(cp, 0, from, len as i32, GuestPtr::new(buf), need, null, GuestPtr::null());
    GuestPtr::<u8>::new(buf).add(need as usize).write(0);
    need as u32
}

/// `DWORD GetConsoleTitleW(LPWSTR, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleTitleW(buf: Ptr, n: u32) -> u32 {
    let buf = nt_types::wide(buf);
    title_w(0, buf, n)
}

/// `DWORD GetConsoleTitleA(LPSTR, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleTitleA(buf: Ptr, n: u32) -> u32 {
    let buf = nt_types::wide(buf);
    title_a(0, buf, n)
}

/// `DWORD GetConsoleOriginalTitleW(LPWSTR, DWORD)`: the image path the
/// console's first process was started with.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleOriginalTitleW(buf: Ptr, n: u32) -> u32 {
    let buf = nt_types::wide(buf);
    title_w(1, buf, n)
}

/// `DWORD GetConsoleOriginalTitleA(LPSTR, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleOriginalTitleA(buf: Ptr, n: u32) -> u32 {
    let buf = nt_types::wide(buf);
    title_a(1, buf, n)
}

/// `BOOL SetConsoleTitleW(LPCWSTR)`: kept in the console, and sent to the
/// terminal as `OSC 0` (D651 item 6). Past `MAX_TITLE` units it is cut.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleTitleW(t: Ptr) -> u32 {
    let t = nt_types::wide(t);
    if t == 0 {
        return fail(err::NOACCESS);
    }
    let n = ptr::wcslen(t).min(MAX_TITLE);
    bool_of(call(0, op::SET_TITLE, t, 2 * n, 0, 0, 0))
}

/// `BOOL SetConsoleTitleA(LPCSTR)`: through the input code page.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleTitleA(t: Ptr) -> u32 {
    let t = nt_types::wide(t);
    if t == 0 {
        return fail(err::NOACCESS);
    }
    let n = ptr::strlen(t).min(MAX_TITLE);
    if n == 0 {
        return bool_of(call(0, op::SET_TITLE, 0, 0, 0, 0, 0));
    }
    let cp = match get_u32(0, op::GET_CP, 0) {
        Ok(cp) => cp,
        Err(_) => return FALSE,
    };
    let cp = CodePage(cp);
    let units = codepage::MultiByteToWideChar(cp, 0, GuestPtr::new(t), n as i32, GuestPtr::null(), 0);
    if units <= 0 {
        return FALSE;
    }
    let Some(w) = HeapBlock::new(2 * units as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    codepage::MultiByteToWideChar(cp, 0, GuestPtr::new(t), n as i32, GuestPtr::new(w.addr()), units);
    bool_of(call(0, op::SET_TITLE, w.addr(), 2 * (units as usize).min(MAX_TITLE), 0, 0, 0))
}

/// `BOOL GetConsoleScreenBufferInfo(HANDLE, PCONSOLE_SCREEN_BUFFER_INFO)`
/// (D651 item 7): the Ex structure's fields after `cbSize`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleScreenBufferInfo(h: SPtr, info: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    let mut b = ConsoleScreenBufferInfoEx::default();
    let s = call(h, op::GET_SCREEN_INFO, 0, 0, addr_of(&mut b), size_of::<ConsoleScreenBufferInfoEx>(), 0);
    if !ok(s) {
        return bool_of(s);
    }
    GuestPtr::<ConsoleScreenBufferInfo>::new(info).write(b.basic());
    TRUE
}

/// `BOOL GetConsoleScreenBufferInfoEx(HANDLE, PCONSOLE_SCREEN_BUFFER_INFOEX)`:
/// `cbSize` must be the structure's.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleScreenBufferInfoEx(h: SPtr, info: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    const SIZE: usize = size_of::<ConsoleScreenBufferInfoEx>();
    let p = GuestPtr::<ConsoleScreenBufferInfoEx>::new(info);
    if p.is_null() || field!(p, ConsoleScreenBufferInfoEx.cb_size).read() != SIZE as u32 {
        return fail(err::INVALID_PARAMETER);
    }
    bool_of(call(h, op::GET_SCREEN_INFO, 0, 0, info, SIZE, 0))
}

/// `BOOL SetConsoleCursorPosition(HANDLE, COORD)`: inside the buffer, else
/// 87; the terminal's cursor follows (`CUP`, D653 item 3).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCursorPosition(h: SPtr, c: u32) -> u32 {
    let h = nt_types::wide_s(h);
    set_u32(h, op::SET_CURSOR_POSITION, c)
}

/// `BOOL GetConsoleCursorInfo(HANDLE, PCONSOLE_CURSOR_INFO)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleCursorInfo(h: SPtr, info: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    bool_of(call(h, op::GET_CURSOR_INFO, 0, 0, info, size_of::<ConsoleCursorInfo>(), 0))
}

/// `BOOL SetConsoleCursorInfo(HANDLE, const CONSOLE_CURSOR_INFO*)`: a size
/// of 1 to 100; the terminal gets `DECTCEM` (D653 item 3).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCursorInfo(h: SPtr, info: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    bool_of(call(h, op::SET_CURSOR_INFO, info, size_of::<ConsoleCursorInfo>(), 0, 0, 0))
}

/// `BOOL SetConsoleScreenBufferSize(HANDLE, COORD)`: the console's record
/// only, never the terminal (D651 item 7).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleScreenBufferSize(h: SPtr, c: u32) -> u32 {
    let h = nt_types::wide_s(h);
    set_u32(h, op::SET_BUFFER_SIZE, c)
}

/// `BOOL SetConsoleWindowInfo(HANDLE, BOOL, const SMALL_RECT*)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleWindowInfo(h: SPtr, absolute: u32, rect: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let rect = nt_types::wide(rect);
    if rect == 0 {
        return fail(err::NOACCESS);
    }
    let mut v = WindowInfoRequest { absolute, window: GuestPtr::<SmallRect>::new(rect).read() };
    bool_of(call(h, op::SET_WINDOW_INFO, addr_of(&mut v), size_of::<WindowInfoRequest>(), 0, 0, 0))
}

/// `COORD GetLargestConsoleWindowSize(HANDLE)`: the terminal's size (D651
/// item 7); 0 with the error set.
#[unsafe(no_mangle)]
pub extern "system" fn GetLargestConsoleWindowSize(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    let mut c = 0u32;
    let s = call(h, op::GET_LARGEST_WINDOW, 0, 0, addr_of(&mut c), 4, 0);
    if ok(s) {
        c
    } else {
        base::nt_error(s);
        0
    }
}

/// `WriteConsoleW`/`A` (D653 item 1): the units (W) or bytes (A, through
/// the output code page) in calls of at most `MAX_TRANSFER` bytes; the
/// count is every character or byte. An input handle is error 6 (r1
/// `write-input-handle`), the count untouched.
fn write_console(h: u64, buf: u64, n: u32, written: u64, ansi: bool) -> u32 {
    let unit = if ansi { 1 } else { 2 };
    let per = MAX_TRANSFER as usize / unit;
    let opn = if ansi { output_op::WRITE_A } else { output_op::WRITE };
    let mut at = 0usize;
    loop {
        let mut take = (n as usize - at).min(per);
        // A surrogate pair stays in one call.
        if !ansi && take > 1 && at + take < n as usize {
            let last = GuestPtr::<u16>::new(buf).add(at + take - 1).read();
            if (0xD800..0xDC00).contains(&last) {
                take -= 1;
            }
        }
        let src = if take == 0 { 0 } else { buf + (unit * at) as u64 };
        let mut done = 0u32;
        let s = call(h, opn, src, unit * take, 0, 0, addr_of(&mut done));
        if !ok(s) {
            return bool_of(s);
        }
        at += take;
        if at >= n as usize {
            break;
        }
    }
    if written != 0 {
        write_u32(written, n);
    }
    TRUE
}

/// `BOOL WriteConsoleW(HANDLE, const VOID*, DWORD, LPDWORD, LPVOID)`:
/// through the screen buffer's output mode onto the shadow, then to the
/// terminal as UTF-8 (D653 items 1 and 2).
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleW(h: SPtr, buf: Ptr, n: u32, written: Ptr, _reserved: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let written = nt_types::wide(written);
    let _reserved = nt_types::wide(_reserved);
    write_console(h, buf, n, written, false)
}

/// `BOOL WriteConsoleA(HANDLE, const VOID*, DWORD, LPDWORD, LPVOID)`:
/// through the output code page; the count is in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleA(h: SPtr, buf: Ptr, n: u32, written: Ptr, _reserved: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let written = nt_types::wide(written);
    let _reserved = nt_types::wide(_reserved);
    write_console(h, buf, n, written, true)
}

/// The screen buffer's width, for calls split across rows.
fn buffer_width(h: u64) -> Option<i32> {
    let mut b = ConsoleScreenBufferInfoEx::default();
    let s = call(h, op::GET_SCREEN_INFO, 0, 0, addr_of(&mut b), size_of::<ConsoleScreenBufferInfoEx>(), 0);
    ok(s).then(|| i32::from(b.size.x).max(1))
}

/// `coord` moved `k` cells on in reading order, in a buffer `w` wide.
fn advance(coord: u32, k: usize, w: i32) -> u32 {
    let (x, y) = (i32::from(coord as u16 as i16), i32::from((coord >> 16) as u16 as i16));
    let p = i64::from(y) * i64::from(w) + i64::from(x) + k as i64;
    let (nx, ny) = ((p % i64::from(w)) as i32, (p / i64::from(w)).min(0x7FFF) as i32);
    (nx as u16 as u32) | (ny as u16 as u32) << 16
}

/// `ReadConsoleOutputCharacterW`/`A` and `ReadConsoleOutputAttribute`
/// (D658 item 4: clipped at the buffer's end; outside, success and 0):
/// `unit` bytes per element, `opn` and its flags.
#[allow(clippy::too_many_arguments)]
fn read_output(h: u64, buf: u64, n: u32, coord: u32, read: u64, opn: u32, flags: Option<u32>, unit: usize) -> u32 {
    let cap = (n as usize).min(MAX_TRANSFER as usize / unit);
    if cap > 0 && buf == 0 {
        return fail(err::NOACCESS);
    }
    let at = Coord::from_bits(coord);
    let mut got = 0u32;
    let s = match flags {
        Some(flags) => {
            let mut input = ReadCharsRequest { at, count: cap as u32, flags };
            call(h, opn, addr_of(&mut input), size_of::<ReadCharsRequest>(), buf, cap * unit, addr_of(&mut got))
        }
        None => {
            let mut input = ReadAttrsRequest { at, count: cap as u32 };
            call(h, opn, addr_of(&mut input), size_of::<ReadAttrsRequest>(), buf, cap * unit, addr_of(&mut got))
        }
    };
    if !ok(s) {
        return bool_of(s);
    }
    if read != 0 {
        write_u32(read, got);
    }
    TRUE
}

/// `BOOL ReadConsoleOutputCharacterW(HANDLE, LPWSTR, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputCharacterW(h: SPtr, buf: Ptr, n: u32, coord: u32, read: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let read = nt_types::wide(read);
    read_output(h, buf, n, coord, read, output_op::READ_CHARS, Some(0), 2)
}

/// `BOOL ReadConsoleOutputCharacterA(...)`: through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputCharacterA(h: SPtr, buf: Ptr, n: u32, coord: u32, read: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let read = nt_types::wide(read);
    read_output(h, buf, n, coord, read, output_op::READ_CHARS, Some(rf::ANSI), 1)
}

/// `BOOL ReadConsoleOutputAttribute(HANDLE, LPWORD, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputAttribute(h: SPtr, buf: Ptr, n: u32, coord: u32, read: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let read = nt_types::wide(read);
    read_output(h, buf, n, coord, read, output_op::READ_ATTRS, None, 2)
}

/// `WriteConsoleOutputCharacterW`/`A` and `WriteConsoleOutputAttribute`
/// (D658 item 4: on past a row's end, stopped at the buffer's; a start
/// outside is 87 with a count of 0; the cursor never moves): in calls of at
/// most `MAX_TRANSFER` bytes.
#[allow(clippy::too_many_arguments)]
fn write_output(h: u64, buf: u64, n: u32, coord: u32, written: u64, opn: u32, flags: Option<u32>, unit: usize) -> u32 {
    if written != 0 {
        write_u32(written, 0);
    }
    if n > 0 && buf == 0 {
        return fail(err::NOACCESS);
    }
    // The header: a `WriteCharsHeader` with flags, a bare `COORD` without.
    let head = if flags.is_some() { size_of::<WriteCharsHeader>() } else { size_of::<Coord>() };
    let per = (MAX_TRANSFER as usize - head) / unit;
    let Some(block) = HeapBlock::new((head + per.min(n as usize) * unit) as u64) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let width = if n as usize > per { buffer_width(h) } else { None };
    let (mut at, mut total) = (0usize, 0u32);
    loop {
        let take = (n as usize - at).min(per);
        let c = Coord::from_bits(width.map_or(coord, |w| advance(coord, at, w)));
        let data = match flags {
            Some(flags) => {
                let p = GuestPtr::<WriteCharsHeader>::new(block.addr());
                p.write(WriteCharsHeader { at: c, flags });
                p.add(1).addr()
            }
            None => {
                let p = GuestPtr::<Coord>::new(block.addr());
                p.write(c);
                p.add(1).addr()
            }
        };
        ptr::copy(data, buf + (at * unit) as u64, (take * unit) as u64);
        let mut done = 0u32;
        let s = call(h, opn, block.addr(), head + take * unit, 0, 0, addr_of(&mut done));
        if !ok(s) {
            if total > 0 {
                break;
            }
            return bool_of(s);
        }
        total += done;
        at += take;
        if at >= n as usize || (take > 0 && done == 0) {
            break;
        }
    }
    if written != 0 {
        write_u32(written, total);
    }
    TRUE
}

/// `BOOL WriteConsoleOutputCharacterW(HANDLE, LPCWSTR, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputCharacterW(h: SPtr, buf: Ptr, n: u32, coord: u32, written: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let written = nt_types::wide(written);
    write_output(h, buf, n, coord, written, output_op::WRITE_CHARS, Some(0), 2)
}

/// `BOOL WriteConsoleOutputCharacterA(...)`: through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputCharacterA(h: SPtr, buf: Ptr, n: u32, coord: u32, written: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let written = nt_types::wide(written);
    write_output(h, buf, n, coord, written, output_op::WRITE_CHARS, Some(rf::ANSI), 1)
}

/// `BOOL WriteConsoleOutputAttribute(HANDLE, const WORD*, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputAttribute(h: SPtr, buf: Ptr, n: u32, coord: u32, written: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let written = nt_types::wide(written);
    write_output(h, buf, n, coord, written, output_op::WRITE_ATTRS, None, 2)
}

/// `FillConsoleOutputCharacterW`/`A` and `FillConsoleOutputAttribute`
/// (D658 item 4: clipped at the buffer's end; a start outside succeeds
/// with 0).
fn fill_output(h: u64, kind: u32, value: u32, n: u32, coord: u32, written: u64) -> u32 {
    let mut input = FillRequest { at: Coord::from_bits(coord), count: n, kind, value };
    let mut done = 0u32;
    let s = call(h, output_op::FILL, addr_of(&mut input), size_of::<FillRequest>(), 0, 0, addr_of(&mut done));
    if !ok(s) {
        if written != 0 {
            write_u32(written, 0);
        }
        return bool_of(s);
    }
    if written != 0 {
        write_u32(written, done);
    }
    TRUE
}

/// `BOOL FillConsoleOutputCharacterW(HANDLE, WCHAR, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn FillConsoleOutputCharacterW(h: SPtr, ch: u16, n: u32, coord: u32, written: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let written = nt_types::wide(written);
    fill_output(h, output_op::fill::CHAR_W, u32::from(ch), n, coord, written)
}

/// `BOOL FillConsoleOutputCharacterA(HANDLE, CHAR, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn FillConsoleOutputCharacterA(h: SPtr, ch: u8, n: u32, coord: u32, written: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let written = nt_types::wide(written);
    fill_output(h, output_op::fill::CHAR_A, u32::from(ch), n, coord, written)
}

/// `BOOL FillConsoleOutputAttribute(HANDLE, WORD, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn FillConsoleOutputAttribute(h: SPtr, attr: u16, n: u32, coord: u32, written: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let written = nt_types::wide(written);
    fill_output(h, output_op::fill::ATTRIBUTE, u32::from(attr), n, coord, written)
}

/// A `SMALL_RECT`'s sides, left, top, right, bottom.
fn rect_of(r: SmallRect) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom].map(i32::from)
}

/// The `SMALL_RECT` of sides `r`, each cut to 16 bits.
fn small_rect(r: [i32; 4]) -> SmallRect {
    let [left, top, right, bottom] = r.map(|v| v as i16);
    SmallRect { left, top, right, bottom }
}

/// `ReadConsoleOutputW`/`A` (`write` false) and `WriteConsoleOutputW`/`A`
/// (D658 item 4): the region, limited by the caller's buffer, clipped to
/// the screen buffer, its cells mapped by buffer coordinate into the
/// caller's grid; the clipped region written back. In tiles of at most
/// `MAX_TRANSFER` bytes.
fn rect_io(h: u64, buf: u64, size: u32, coord: u32, region: u64, flags: u32, write: bool) -> u32 {
    if region == 0 || buf == 0 {
        return fail(err::NOACCESS);
    }
    let (size, coord) = (Coord::from_bits(size), Coord::from_bits(coord));
    let (sx, sy) = (i32::from(size.x), i32::from(size.y));
    let (cx, cy) = (i32::from(coord.x), i32::from(coord.y));
    let region = GuestPtr::<SmallRect>::new(region);
    let req = rect_of(region.read());
    // The caller's buffer bounds the region.
    let lim = [req[0], req[1], req[2].min(req[0] + sx - cx - 1), req[3].min(req[1] + sy - cy - 1)];
    if cx < 0 || cy < 0 || lim[0] > lim[2] || lim[1] > lim[3] {
        region.write(small_rect([lim[0], lim[1], lim[0] - 1, lim[1] - 1]));
        return TRUE;
    }
    let (head, cell) = (size_of::<RectRequest>(), size_of::<CharInfo>());
    let width = (lim[2] - lim[0] + 1) as usize;
    let max_cells = (MAX_TRANSFER as usize - head) / cell;
    let cols = width.min(max_cells);
    let rows = (max_cells / cols).max(1);
    let Some(block) = HeapBlock::new((head + cell * cols * rows) as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    // The request, its cells after it (WRITE_RECT); the reply, the clipped
    // region and its cells after it (READ_RECT).
    let request = GuestPtr::<RectRequest>::new(block.addr());
    let reply = GuestPtr::<SmallRect>::new(block.addr());
    let cells = GuestPtr::<CharInfo>::new(buf);
    let mut union: Option<[i32; 4]> = None;
    let mut first: Option<[i32; 4]> = None;
    let mut y = lim[1];
    while y <= lim[3] {
        let y1 = (y + rows as i32 - 1).min(lim[3]);
        let mut x = lim[0];
        while x <= lim[2] {
            let x1 = (x + cols as i32 - 1).min(lim[2]);
            let tile = [x, y, x1, y1];
            let cell_at = |xx: i32, yy: i32| cells.add(((cy + yy - req[1]) * sx + (cx + xx - req[0])) as usize);
            let mut clipped = SmallRect::default();
            request.write(RectRequest { region: small_rect(tile), flags });
            let s = if write {
                let sent = request.add(1).cast::<CharInfo>();
                let mut k = 0;
                for yy in y..=y1 {
                    for xx in x..=x1 {
                        sent.add(k).write(cell_at(xx, yy).read());
                        k += 1;
                    }
                }
                let len = head + cell * k;
                call(h, output_op::WRITE_RECT, block.addr(), len, addr_of(&mut clipped), size_of::<SmallRect>(), 0)
            } else {
                let n = size_of::<SmallRect>() + cell * ((x1 - x + 1) * (y1 - y + 1)) as usize;
                let s = call(h, output_op::READ_RECT, block.addr(), head, block.addr(), n, 0);
                if ok(s) {
                    clipped = reply.read();
                }
                s
            };
            if !ok(s) {
                return bool_of(s);
            }
            let c = rect_of(clipped);
            first.get_or_insert(c);
            if c[0] <= c[2] && c[1] <= c[3] {
                if !write {
                    let got = reply.add(1).cast::<CharInfo>();
                    let mut k = 0;
                    for yy in c[1]..=c[3] {
                        for xx in c[0]..=c[2] {
                            cell_at(xx, yy).write(got.add(k).read());
                            k += 1;
                        }
                    }
                }
                union = Some(match union {
                    None => c,
                    Some(u) => [u[0].min(c[0]), u[1].min(c[1]), u[2].max(c[2]), u[3].max(c[3])],
                });
            }
            x = x1 + 1;
        }
        y = y1 + 1;
    }
    if let Some(r) = union.or(first) {
        region.write(small_rect(r));
    }
    TRUE
}

/// `BOOL ReadConsoleOutputW(HANDLE, PCHAR_INFO, COORD, COORD, PSMALL_RECT)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputW(h: SPtr, b: Ptr, size: u32, coord: u32, region: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let b = nt_types::wide(b);
    let region = nt_types::wide(region);
    rect_io(h, b, size, coord, region, 0, false)
}

/// `BOOL ReadConsoleOutputA(...)`: characters through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputA(h: SPtr, b: Ptr, size: u32, coord: u32, region: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let b = nt_types::wide(b);
    let region = nt_types::wide(region);
    rect_io(h, b, size, coord, region, rf::ANSI, false)
}

/// `BOOL WriteConsoleOutputW(HANDLE, const CHAR_INFO*, COORD, COORD, PSMALL_RECT)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputW(h: SPtr, b: Ptr, size: u32, coord: u32, region: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let b = nt_types::wide(b);
    let region = nt_types::wide(region);
    rect_io(h, b, size, coord, region, 0, true)
}

/// `BOOL WriteConsoleOutputA(...)`: characters through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputA(h: SPtr, b: Ptr, size: u32, coord: u32, region: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let b = nt_types::wide(b);
    let region = nt_types::wide(region);
    rect_io(h, b, size, coord, region, rf::ANSI, true)
}

/// `ScrollConsoleScreenBufferW`/`A` (D658 item 4): the source moved to the
/// destination, its uncovered cells filled, only cells inside the clip
/// changed.
fn scroll(h: u64, src: u64, clip: u64, dest: u32, fill: u64, flags: u32) -> u32 {
    if src == 0 || fill == 0 {
        return fail(err::NOACCESS);
    }
    let clip = GuestPtr::<SmallRect>::new(clip);
    let mut v = ScrollRequest {
        source: GuestPtr::<SmallRect>::new(src).read(),
        has_clip: u32::from(!clip.is_null()),
        clip: if clip.is_null() { SmallRect::default() } else { clip.read() },
        dest: Coord::from_bits(dest),
        fill: GuestPtr::<CharInfo>::new(fill).read(),
        flags,
    };
    bool_of(call(h, output_op::SCROLL, addr_of(&mut v), size_of::<ScrollRequest>(), 0, 0, 0))
}

/// `BOOL ScrollConsoleScreenBufferW(HANDLE, const SMALL_RECT*, const SMALL_RECT*, COORD, const CHAR_INFO*)`.
#[unsafe(no_mangle)]
pub extern "system" fn ScrollConsoleScreenBufferW(h: SPtr, s: Ptr, c: Ptr, d: u32, f: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let s = nt_types::wide(s);
    let c = nt_types::wide(c);
    let f = nt_types::wide(f);
    scroll(h, s, c, d, f, 0)
}

/// `BOOL ScrollConsoleScreenBufferA(...)`: the fill through the output
/// code page.
#[unsafe(no_mangle)]
pub extern "system" fn ScrollConsoleScreenBufferA(h: SPtr, s: Ptr, c: Ptr, d: u32, f: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let s = nt_types::wide(s);
    let c = nt_types::wide(c);
    let f = nt_types::wide(f);
    scroll(h, s, c, d, f, rf::ANSI)
}

/// `BOOL SetConsoleTextAttribute(HANDLE, WORD)`: the attribute of later
/// writes (r2 `screen-text-attr`).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleTextAttribute(h: SPtr, a: u16) -> u32 {
    let h = nt_types::wide_s(h);
    set_u32(h, output_op::SET_TEXT_ATTRIBUTE, u32::from(a))
}

/// `BOOL SetConsoleActiveScreenBuffer(HANDLE)`: the terminal's alternate
/// screen for another buffer, the main screen back for the first (D653
/// item 4).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleActiveScreenBuffer(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    bool_of(call(h, output_op::SET_ACTIVE, 0, 0, 0, 0, 0))
}

/// `ERROR_OPERATION_ABORTED`.
const OPERATION_ABORTED: u32 = 995;

/// `ReadConsoleW` (`ansi` false) and `ReadConsoleA` (D652 item 3): a
/// cooked line or the characters queued, blocking without the NT-layer
/// lock. `control` (W only) gives `nInitialChars` and `dwCtrlWakeupMask`;
/// its `dwControlKeyState` reads back 0 (r1 `read-wakeup-tab
/// ctlstate=0x0`). A line Ctrl-C ended is TRUE, nothing read and
/// `ERROR_OPERATION_ABORTED` (r1 `ctrl-read-c 1 995 n=0`).
fn read_console(h: u64, buf: u64, n: u32, read: u64, control: u64, ansi: bool) -> u32 {
    let unit = if ansi { 1 } else { 2 };
    let cap = (n as usize).min(MAX_TRANSFER as usize / unit);
    if cap > 0 && buf == 0 {
        return fail(err::NOACCESS);
    }
    let control = GuestPtr::<ConsoleReadConsoleControl>::new(control);
    let (mut initial, mut wakeup) = (0usize, 0u32);
    if !control.is_null() && !ansi {
        initial = (field!(control, ConsoleReadConsoleControl.initial_chars).read() as usize).min(cap);
        wakeup = field!(control, ConsoleReadConsoleControl.ctrl_wakeup_mask).read();
    }
    let len = size_of::<ReadHeader>() + 2 * initial;
    let Some(block) = HeapBlock::new(len as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let mut iosb = IoStatusBlock::default();
    let hdr = GuestPtr::<ReadHeader>::new(block.addr());
    hdr.write(ReadHeader {
        flags: if ansi { rf::ANSI } else { 0 },
        initial: initial as u32,
        wakeup_mask: wakeup,
        reserved: 0,
        io_status: addr_of(&mut iosb),
    });
    if initial > 0 {
        ptr::copy(hdr.add(1).addr(), buf, 2 * initial as u64);
    }
    let s = call(h, input_op::READ, block.addr(), len, buf, cap * unit, 0);
    let got = if s == STATUS_READ_ABORTED {
        base::set_error(OPERATION_ABORTED);
        0
    } else if ok(s) {
        (iosb.information as usize / unit) as u32
    } else {
        return bool_of(s);
    };
    if read != 0 {
        write_u32(read, got);
    }
    if !control.is_null() && !ansi {
        field!(control, ConsoleReadConsoleControl.control_key_state).write(0);
    }
    TRUE
}

/// `BOOL ReadConsoleW(HANDLE, LPVOID, DWORD, LPDWORD, PCONSOLE_READCONSOLE_CONTROL)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleW(h: SPtr, buf: Ptr, n: u32, read: Ptr, control: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let read = nt_types::wide(read);
    let control = nt_types::wide(control);
    read_console(h, buf, n, read, control, false)
}

/// `BOOL ReadConsoleA(HANDLE, LPVOID, DWORD, LPDWORD, PCONSOLE_READCONSOLE_CONTROL)`:
/// through the input code page; counts are bytes.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleA(h: SPtr, buf: Ptr, n: u32, read: Ptr, control: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buf = nt_types::wide(buf);
    let read = nt_types::wide(read);
    let control = nt_types::wide(control);
    read_console(h, buf, n, read, control, true)
}

/// The records `PeekConsoleInput*`, `ReadConsoleInput*` and their `Ex`
/// forms give (D652 item 4), `flags` from `nt_types::console::read_flag`.
fn input_records(h: u64, buf: u64, n: u32, count: u64, flags: u32) -> u32 {
    const RECORD: usize = size_of::<InputRecord>();
    let max = (n as usize).min(MAX_TRANSFER as usize / RECORD);
    if max > 0 && buf == 0 {
        return fail(err::NOACCESS);
    }
    let mut iosb = IoStatusBlock::default();
    let mut hdr = InputHeader { flags, reserved: 0, io_status: addr_of(&mut iosb) };
    let s = call(h, input_op::READ_INPUT, addr_of(&mut hdr), size_of::<InputHeader>(), buf, max * RECORD, 0);
    if !ok(s) {
        return bool_of(s);
    }
    if count != 0 {
        write_u32(count, (iosb.information as usize / RECORD) as u32);
    }
    TRUE
}

/// `BOOL PeekConsoleInputW(HANDLE, PINPUT_RECORD, DWORD, LPDWORD)`: the
/// records stay queued.
#[unsafe(no_mangle)]
pub extern "system" fn PeekConsoleInputW(h: SPtr, b: Ptr, n: u32, r: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let b = nt_types::wide(b);
    let r = nt_types::wide(r);
    input_records(h, b, n, r, rf::NOREMOVE)
}

/// `BOOL PeekConsoleInputA(...)`: characters through the input code page.
#[unsafe(no_mangle)]
pub extern "system" fn PeekConsoleInputA(h: SPtr, b: Ptr, n: u32, r: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let b = nt_types::wide(b);
    let r = nt_types::wide(r);
    input_records(h, b, n, r, rf::NOREMOVE | rf::ANSI)
}

/// `BOOL ReadConsoleInputW(HANDLE, PINPUT_RECORD, DWORD, LPDWORD)`: waits
/// for one record.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputW(h: SPtr, b: Ptr, n: u32, r: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let b = nt_types::wide(b);
    let r = nt_types::wide(r);
    input_records(h, b, n, r, 0)
}

/// `BOOL ReadConsoleInputA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputA(h: SPtr, b: Ptr, n: u32, r: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let b = nt_types::wide(b);
    let r = nt_types::wide(r);
    input_records(h, b, n, r, rf::ANSI)
}

/// `CONSOLE_READ_NOREMOVE` and `CONSOLE_READ_NOWAIT` as read flags; any
/// other bit is 87.
fn ex_flags(f: u16) -> Option<u32> {
    (f & !3 == 0).then_some(((u32::from(f) & 1) * rf::NOREMOVE) | (((u32::from(f) >> 1) & 1) * rf::NOWAIT))
}

/// `BOOL ReadConsoleInputExW(HANDLE, PINPUT_RECORD, DWORD, LPDWORD, USHORT)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputExW(h: SPtr, b: Ptr, n: u32, r: Ptr, f: u16) -> u32 {
    let h = nt_types::wide_s(h);
    let b = nt_types::wide(b);
    let r = nt_types::wide(r);
    match ex_flags(f) {
        Some(flags) => input_records(h, b, n, r, flags),
        None => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL ReadConsoleInputExA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputExA(h: SPtr, b: Ptr, n: u32, r: Ptr, f: u16) -> u32 {
    let h = nt_types::wide_s(h);
    let b = nt_types::wide(b);
    let r = nt_types::wide(r);
    match ex_flags(f) {
        Some(flags) => input_records(h, b, n, r, flags | rf::ANSI),
        None => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL GetNumberOfConsoleInputEvents(HANDLE, LPDWORD)`: the terminal's
/// bytes parsed, then the records counted.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumberOfConsoleInputEvents(h: SPtr, n: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let n = nt_types::wide(n);
    if n == 0 {
        return fail(err::NOACCESS);
    }
    bool_of(call(h, input_op::GET_EVENT_COUNT, 0, 0, n, 4, 0))
}

/// `BOOL FlushConsoleInputBuffer(HANDLE)`.
#[unsafe(no_mangle)]
pub extern "system" fn FlushConsoleInputBuffer(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    bool_of(call(h, input_op::FLUSH_INPUT, 0, 0, 0, 0, 0))
}

/// `WriteConsoleInputW`/`A`: the records queued as typed, in calls of at
/// most `MAX_TRANSFER` bytes.
fn write_input(h: u64, buf: u64, n: u32, written: u64, ansi: bool) -> u32 {
    if n > 0 && buf == 0 {
        return fail(err::NOACCESS);
    }
    const HEAD: usize = size_of::<WriteInputHeader>();
    const RECORD: usize = size_of::<InputRecord>();
    let per = (MAX_TRANSFER as usize - HEAD) / RECORD;
    let Some(block) = HeapBlock::new((HEAD + per * RECORD) as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let hdr = GuestPtr::<WriteInputHeader>::new(block.addr());
    hdr.write(WriteInputHeader { flags: if ansi { rf::ANSI } else { 0 } });
    let (records, from) = (hdr.add(1).cast::<InputRecord>(), GuestPtr::<InputRecord>::new(buf));
    let mut done = 0usize;
    loop {
        let k = (n as usize - done).min(per);
        ptr::copy(records.addr(), from.add(done).addr(), (k * RECORD) as u64);
        let mut count = 0u32;
        let s = call(h, input_op::WRITE_INPUT, block.addr(), HEAD + k * RECORD, 0, 0, addr_of(&mut count));
        if !ok(s) {
            return bool_of(s);
        }
        done += count as usize;
        if done >= n as usize || count == 0 {
            break;
        }
    }
    if written != 0 {
        write_u32(written, done as u32);
    }
    TRUE
}

/// `BOOL WriteConsoleInputW(HANDLE, const INPUT_RECORD*, DWORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleInputW(h: SPtr, b: Ptr, n: u32, w: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let b = nt_types::wide(b);
    let w = nt_types::wide(w);
    write_input(h, b, n, w, false)
}

/// `BOOL WriteConsoleInputA(...)`: characters through the input code page.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleInputA(h: SPtr, b: Ptr, n: u32, w: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let b = nt_types::wide(b);
    let w = nt_types::wide(w);
    write_input(h, b, n, w, true)
}

/// `HANDLE CreateConsoleScreenBuffer(DWORD, DWORD, const SECURITY_ATTRIBUTES*, DWORD, LPVOID)`
/// (D658 item 4): a buffer of the console's size, mode 0x7, cursor 0,0,
/// attribute 0x7. The generic rights are the file rights of a console
/// handle; only `CONSOLE_TEXTMODE_BUFFER` is a buffer (87 for another).
#[unsafe(no_mangle)]
pub extern "system" fn CreateConsoleScreenBuffer(access: u32, _share: u32, sa: Ptr, flags: u32, _data: Ptr) -> u64 {
    let sa = nt_types::wide(sa);
    let _data = nt_types::wide(_data);
    use nt_types::file::access as fa;
    let mut a = access & !(0xF000_0000);
    if access & 0x8000_0000 != 0 || access & 0x1000_0000 != 0 {
        a |= fa::FILE_GENERIC_READ;
    }
    if access & 0x4000_0000 != 0 || access & 0x1000_0000 != 0 {
        a |= fa::FILE_GENERIC_WRITE;
    }
    let mut input = CreateScreenBufferRequest { access: a, attributes: base::inherit(sa), flags };
    let mut handle = 0u64;
    let len = size_of::<CreateScreenBufferRequest>();
    let s = call(0, output_op::CREATE_SCREEN_BUFFER, addr_of(&mut input), len, addr_of(&mut handle), 8, 0);
    if !ok(s) {
        base::nt_error(s);
        return INVALID_HANDLE_VALUE;
    }
    handle
}

// ------------------------------------------------------------ allocation (D655)

const S_OK: u32 = 0;
const E_INVALIDARG: u32 = 0x8007_0057;

/// `HRESULT_FROM_WIN32`.
fn hresult_of(error: u32) -> u32 {
    if error == 0 { S_OK } else { 0x8007_0000 | (error & 0xFFFF) }
}

/// The std slots that are NULL now (bit 0 stdin, 1 stdout, 2 stderr).
fn null_std_slots() -> u32 {
    let mut mask = 0;
    for (i, which) in [0xFFFF_FFF6u32, 0xFFFF_FFF5, 0xFFFF_FFF4].into_iter().enumerate() {
        if base::std_handle_slot(which).is_some_and(|slot| slot.read() == 0) {
            mask |= 1 << i;
        }
    }
    mask
}

/// After an `AllocConsole` or `AttachConsole` (D655 item 3, D658 item 5):
/// each slot that was NULL takes the console's new handle, a non-NULL one
/// is kept, stale or not; the connection is marked in `ConsoleHandle`; and
/// `CtrlRoutine` is registered with the new console.
fn attached(handles: &[u64; 3]) {
    for (i, which) in [0xFFFF_FFF6u32, 0xFFFF_FFF5, 0xFFFF_FFF4].into_iter().enumerate() {
        if let Some(slot) = base::std_handle_slot(which)
            && handles[i] != 0
            && slot.read() == 0
        {
            slot.write(nt_types::narrow(handles[i]));
        }
    }
    field!(base::params(), RtlUserProcessParameters.console_handle)
        .write(nt_types::narrow(nt_types::console::CONNECTION_MARKER));
    register_ctrl_routine();
}

/// `ALLOC` with `flags`: the NTSTATUS, the result, the handles.
fn alloc(flags: u32) -> (u32, u32, [u64; 3]) {
    let mut input = AllocRequest { flags, null_slots: null_std_slots() };
    let mut out = AllocReply::default();
    let (len, out_len) = (size_of::<AllocRequest>(), size_of::<AllocReply>());
    let s = call(0, nt_types::console::alloc_op::ALLOC, addr_of(&mut input), len, addr_of(&mut out), out_len, 0);
    (s, out.result, out.handles)
}

/// `BOOL AllocConsole(void)` (D655 items 2 and 3): a new console, headless
/// unless the user named a terminal command; while attached
/// `ERROR_ACCESS_DENIED` (r1 `alloc-attached` 5).
#[unsafe(no_mangle)]
pub extern "system" fn AllocConsole() -> u32 {
    let (s, _, handles) = alloc(0);
    if !ok(s) {
        base::nt_error(s);
        return FALSE;
    }
    attached(&handles);
    TRUE
}

/// `HRESULT AllocConsoleWithOptions(PALLOC_CONSOLE_OPTIONS allocOptions,
/// PALLOC_CONSOLE_RESULT result)` (D655 item 3): `S_OK` with result 2
/// while attached (`alloc-options-attached`), else a new console, result 1
/// (`alloc-options-nowindow`). `ALLOC_CONSOLE_MODE_NO_WINDOW` (2) is
/// `CREATE_NO_WINDOW`'s console (output mode 0x3, no terminal launched); a
/// mode past 2 is `E_INVALIDARG`. Both pointers are optional.
#[unsafe(no_mangle)]
pub extern "system" fn AllocConsoleWithOptions(options: Ptr, result: Ptr) -> u32 {
    let options = nt_types::wide(options);
    let result = nt_types::wide(result);
    use nt_types::console::{alloc_flag, alloc_result};
    let mode = if options != 0 { read_u32(options) } else { 0 };
    if mode > 2 {
        return E_INVALIDARG;
    }
    let flags = alloc_flag::OPTIONS | if mode == 2 { alloc_flag::NO_WINDOW } else { 0 };
    let (s, r, handles) = alloc(flags);
    if !ok(s) {
        return hresult_of(imports::RtlNtStatusToDosError(s));
    }
    if r == alloc_result::NEW {
        attached(&handles);
    }
    if result != 0 {
        write_u32(result, r);
    }
    S_OK
}

/// `BOOL AttachConsole(DWORD dwProcessId)` (D655 item 3):
/// `ATTACH_PARENT_PROCESS` is the creator; while attached 5, an id no
/// process has 87 (r1 `attach-bogus`), a process without a console 6.
#[unsafe(no_mangle)]
pub extern "system" fn AttachConsole(pid: u32) -> u32 {
    let mut input = AttachRequest { pid, null_slots: null_std_slots() };
    let mut out = AllocReply::default();
    let (len, out_len) = (size_of::<AttachRequest>(), size_of::<AllocReply>());
    let s = call(0, nt_types::console::alloc_op::ATTACH, addr_of(&mut input), len, addr_of(&mut out), out_len, 0);
    if !ok(s) {
        base::nt_error(s);
        return FALSE;
    }
    attached(&out.handles);
    TRUE
}

/// `BOOL FreeConsole(void)` (D655 item 3): the process's console handles
/// close, it detaches, and `ConsoleHandle` becomes NULL; the std slots keep
/// their values, which now name nothing (r1 `after-free-std-*`). Without a
/// console it succeeds too (`free-again`, `nocons-free`).
#[unsafe(no_mangle)]
pub extern "system" fn FreeConsole() -> u32 {
    let s = call(0, nt_types::console::alloc_op::FREE, 0, 0, 0, 0, 0);
    if !ok(s) {
        base::nt_error(s);
        return FALSE;
    }
    field!(base::params(), RtlUserProcessParameters.console_handle).write(0);
    TRUE
}

/// `DWORD GetConsoleProcessList(LPDWORD lpdwProcessList, DWORD
/// dwProcessCount)` (D655 item 3): the attached processes' ids, newest
/// first, and their count; a buffer too small gets nothing and the count
/// needed. 0 with error 6 without a console; a count of 0 is 87.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleProcessList(list: Ptr, n: u32) -> u32 {
    let list = nt_types::wide(list);
    if n == 0 || list == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let mut count = 0u32;
    let out_len = (n as usize).saturating_mul(4).min(MAX_TRANSFER as usize);
    let s = call(0, nt_types::console::alloc_op::PROCESS_LIST, 0, 0, list, out_len, addr_of(&mut count));
    if !ok(s) {
        base::nt_error(s);
        return 0;
    }
    count
}

/// `HWND GetConsoleWindow(void)`: NULL for every console (D655 item 2:
/// minwine makes no window, a recorded difference); without a console NULL
/// with error 6 (r1 `nocons-window`).
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleWindow() -> u64 {
    if get_u32(0, op::GET_CP, 1).is_err() {
        base::set_error(err::INVALID_HANDLE);
    }
    0
}

/// An HRESULT for a pseudoconsole call's NTSTATUS: a bad argument or
/// handle is `E_INVALIDARG` (D655 item 4).
fn pseudo_hresult(s: u32) -> u32 {
    if ok(s) {
        S_OK
    } else if s == NtStatus::INVALID_PARAMETER.0 || s == NtStatus::INVALID_HANDLE.0 {
        E_INVALIDARG
    } else {
        hresult_of(imports::RtlNtStatusToDosError(s))
    }
}

/// `HRESULT CreatePseudoConsole(COORD size, HANDLE hInput, HANDLE hOutput,
/// DWORD dwFlags, HPCON *phPC)` (D655 item 4): an owned host PTY relayed
/// to the two pipes. A NULL `phPC`, a size not positive, or a handle that
/// is no pipe or file is `E_INVALIDARG`.
#[unsafe(no_mangle)]
pub extern "system" fn CreatePseudoConsole(size: u32, input: SPtr, output: SPtr, flags: u32, pc: Ptr) -> u32 {
    let input = nt_types::wide_s(input);
    let output = nt_types::wide_s(output);
    let pc = nt_types::wide(pc);
    if pc == 0 {
        return E_INVALIDARG;
    }
    let mut req = CreatePseudoRequest { size: Coord::from_bits(size), flags, input, output };
    let mut hpc = 0u64;
    let len = size_of::<CreatePseudoRequest>();
    let s = call(0, nt_types::console::alloc_op::CREATE_PSEUDO, addr_of(&mut req), len, addr_of(&mut hpc), 8, 0);
    write_ptr(pc, if ok(s) { hpc } else { 0 });
    pseudo_hresult(s)
}

/// `HRESULT ResizePseudoConsole(HPCON hPC, COORD size)` (D655 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn ResizePseudoConsole(pc: Ptr, size: u32) -> u32 {
    let pc = nt_types::wide(pc);
    let mut req = ResizePseudoRequest { hpcon: pc, size: Coord::from_bits(size) };
    let len = size_of::<ResizePseudoRequest>();
    pseudo_hresult(call(0, nt_types::console::alloc_op::RESIZE_PSEUDO, addr_of(&mut req), len, 0, 0, 0))
}

/// `void ClosePseudoConsole(HPCON hPC)` (D655 item 4): `CTRL_CLOSE_EVENT`
/// to its processes, its output drained (at most 5 s), its PTY closed.
#[unsafe(no_mangle)]
pub extern "system" fn ClosePseudoConsole(pc: Ptr) {
    let pc = nt_types::wide(pc);
    let mut req = ClosePseudoRequest { hpcon: pc };
    call(0, nt_types::console::alloc_op::CLOSE_PSEUDO, addr_of(&mut req), size_of::<ClosePseudoRequest>(), 0, 0, 0);
}

/// `HRESULT ReleasePseudoConsole(HPCON hPC)` (D1122): the pseudoconsole
/// closes by itself once the processes attached to it have left; the
/// `HPCON` still needs [`ClosePseudoConsole`]. Another value is
/// `E_INVALIDARG`.
#[unsafe(no_mangle)]
pub extern "system" fn ReleasePseudoConsole(pc: Ptr) -> u32 {
    let pc = nt_types::wide(pc);
    let mut req = ClosePseudoRequest { hpcon: pc };
    let len = size_of::<ClosePseudoRequest>();
    pseudo_hresult(call(0, nt_types::console::alloc_op::RELEASE_PSEUDO, addr_of(&mut req), len, 0, 0, 0))
}

// ------------------------------------------------------------ control events (D654)

/// The most handlers `SetConsoleCtrlHandler` keeps (D57's 64); one more is
/// `ERROR_NOT_ENOUGH_MEMORY`.
const MAX_HANDLERS: usize = 64;
/// The registered handlers, oldest first: `list[..count]`.
struct Handlers {
    list: [u64; MAX_HANDLERS],
    count: usize,
}

/// The handler list, behind a spin lock: its changes and the chain's
/// snapshot are a few words.
static HANDLERS: SpinLock<Handlers> = SpinLock::new(Handlers { list: [0; MAX_HANDLERS], count: 0 });

/// The address of the process parameters' `ConsoleFlags` (D654 item 2),
/// which is changed with atomic operations.
fn console_flags() -> u64 {
    field!(base::params(), RtlUserProcessParameters.console_flags).addr()
}

fn ignores_ctrl_c() -> bool {
    ptr::load_u32(console_flags()) & RtlUserProcessParameters::CONSOLE_IGNORE_CTRL_C != 0
}

/// `BOOL SetConsoleCtrlHandler(PHANDLER_ROUTINE HandlerRoutine, BOOL Add)`
/// (D654 items 1 and 2). NULL sets (`TRUE`) or clears (`FALSE`) bit 0 of
/// the process parameters' `ConsoleFlags`, with or without a console (r1
/// `nocons-ctrl-ignore-*`, `ctrl-params-ignore`). A handler is added last
/// (it runs first); removing one takes its last registration, and one
/// that is not there is 87 (r1 `remove-again`).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCtrlHandler(handler: Ptr, add: u32) -> u32 {
    let handler = nt_types::wide(handler);
    const CONSOLE_IGNORE_CTRL_C: u32 = RtlUserProcessParameters::CONSOLE_IGNORE_CTRL_C;
    if handler == 0 {
        let at = console_flags();
        loop {
            let old = ptr::load_u32(at);
            let new = if add != 0 { old | CONSOLE_IGNORE_CTRL_C } else { old & !CONSOLE_IGNORE_CTRL_C };
            if old == new || ptr::cas_u32(at, old, new) {
                return TRUE;
            }
        }
    }
    let done = HANDLERS.with(|hs| {
        let n = hs.count;
        if add != 0 {
            if n == MAX_HANDLERS {
                return Err(err::NOT_ENOUGH_MEMORY);
            }
            hs.list[n] = handler;
            hs.count = n + 1;
            return Ok(());
        }
        // The last registration goes first.
        let i = hs.list[..n].iter().rposition(|&h| h == handler).ok_or(err::INVALID_PARAMETER)?;
        hs.list.copy_within(i + 1..n, i);
        hs.list[n - 1] = 0;
        hs.count = n - 1;
        Ok(())
    });
    match done {
        Ok(()) => TRUE,
        Err(e) => fail(e),
    }
}

/// `BOOL GenerateConsoleCtrlEvent(DWORD dwCtrlEvent, DWORD dwProcessGroupId)`
/// (D654 item 3): `CTRL_C_EVENT` or `CTRL_BREAK_EVENT` to every process
/// attached to the console (group 0, the caller included) or to those of
/// the group; another event, or an id that is no group on the console
/// (the caller's own when it leads none), is 87; without a console 6
/// (26100's, not the oracle's 998; D651 item 6, r1 `nocons-gen-*`).
#[unsafe(no_mangle)]
pub extern "system" fn GenerateConsoleCtrlEvent(event: u32, group: u32) -> u32 {
    let mut input = GenerateRequest { event, group };
    bool_of(call(0, ctrl_op::GENERATE, addr_of(&mut input), size_of::<GenerateRequest>(), 0, 0, 0))
}

/// The routine the runtime starts a new thread at for each control event
/// this process receives, with the event as its argument (D654 item 4;
/// Windows' `kernel32!CtrlRoutine`, which conhost starts remotely). It
/// runs the handler chain, newest first, on this thread (r1 `ctrl-term-c`
/// "h2:0:new h1:0:prev"); a handler that returns TRUE ends it (`chain-stop`).
/// `CTRL_C_EVENT` reaches no handler while the ignore bit is set
/// (`gen-c-ignored-calls n=0`). When no handler returns TRUE, the default
/// handler ends the process with `STATUS_CONTROL_C_EXIT` (r1
/// `grand-nohandler-exit 0xc000013a`).
extern "system" fn ctrl_routine(param: Ptr) -> u32 {
    let event = nt_types::wide(param) as u32;
    if event == ctrl_event::C && ignores_ctrl_c() {
        return 0;
    }
    let mut chain = [0u64; MAX_HANDLERS];
    let n = HANDLERS.with(|hs| {
        chain[..hs.count].copy_from_slice(&hs.list[..hs.count]);
        hs.count
    });
    for &h in chain[..n].iter().rev() {
        if ptr::call1(h, u64::from(event)) as u32 != 0 {
            return 0;
        }
    }
    crate::process::ExitProcess(NtStatus::CONTROL_C_EXIT.0)
}

/// Register `CtrlRoutine` with the runtime (D654 item 4), at kernelbase's
/// process attach. Without a console the call fails, and no event ever
/// comes.
pub(crate) fn register_ctrl_routine() {
    let routine: extern "system" fn(Ptr) -> u32 = ctrl_routine;
    let mut entry = routine as usize as u64;
    call(0, ctrl_op::REGISTER_ROUTINE, addr_of(&mut entry), 8, 0, 0, 0);
}
