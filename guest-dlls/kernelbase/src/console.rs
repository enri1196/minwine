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

use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use guest_common::ptr::{self, addr_of, read_u32, read_u64, write_u8, write_u16, write_u32, write_u64};
use nt_types::console::{
    INPUT_RECORD_SIZE, MAX_TITLE, MAX_TRANSFER, SCREEN_INFO_BASIC_SIZE, SCREEN_INFO_SIZE, STATUS_READ_ABORTED,
    ctrl_event, ctrl_op, input_op, op, output_op, read_flag as rf, read_header as rh,
};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::base::{self, FALSE, INVALID_HANDLE_VALUE, IoStatus, TRUE, bool_of, err, fail};
use crate::imports::{self, HeapBlock};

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
    fn SetConsoleScreenBufferInfoEx(h: u64, i: u64) -> u32;
    fn GetCurrentConsoleFont(h: u64, m: u32, f: u64) -> u32;
    fn GetCurrentConsoleFontEx(h: u64, m: u32, f: u64) -> u32;
    fn SetCurrentConsoleFontEx(h: u64, m: u32, f: u64) -> u32;
    fn GetConsoleDisplayMode(m: u64) -> u32;
    fn SetConsoleDisplayMode(h: u64, f: u32, c: u64) -> u32;
    fn GetConsoleHistoryInfo(i: u64) -> u32;
    fn SetConsoleHistoryInfo(i: u64) -> u32;
    fn GetConsoleSelectionInfo(i: u64) -> u32;
    fn GetNumberOfConsoleMouseButtons(n: u64) -> u32;
    fn AddConsoleAliasW(s: u64, t: u64, e: u64) -> u32;
    fn AddConsoleAliasA(s: u64, t: u64, e: u64) -> u32;
    fn SetConsoleNumberOfCommandsW(n: u32, e: u64) -> u32;
    fn SetConsoleNumberOfCommandsA(n: u32, e: u64) -> u32;
    fn SetConsoleCursor(h: u64, c: u64) -> u32;
    fn ExpungeConsoleCommandHistoryW(e: u64) -> u32;
    fn ExpungeConsoleCommandHistoryA(e: u64) -> u32;
    fn VerifyConsoleIoHandle(h: u64) -> u32;
    fn CloseConsoleHandle(h: u64) -> u32;
}

no_console! { err::INVALID_HANDLE, 0 =>
    fn GetConsoleAliasW(s: u64, t: u64, n: u32, e: u64) -> u32;
    fn GetConsoleAliasA(s: u64, t: u64, n: u32, e: u64) -> u32;
    fn GetConsoleAliasesW(b: u64, n: u32, e: u64) -> u32;
    fn GetConsoleAliasesA(b: u64, n: u32, e: u64) -> u32;
    fn GetConsoleAliasesLengthW(e: u64) -> u32;
    fn GetConsoleAliasesLengthA(e: u64) -> u32;
    fn GetConsoleAliasExesW(b: u64, n: u32) -> u32;
    fn GetConsoleAliasExesA(b: u64, n: u32) -> u32;
    fn GetConsoleAliasExesLengthW() -> u32;
    fn GetConsoleAliasExesLengthA() -> u32;
    fn GetConsoleCommandHistoryW(b: u64, n: u32, e: u64) -> u32;
    fn GetConsoleCommandHistoryA(b: u64, n: u32, e: u64) -> u32;
    fn GetConsoleCommandHistoryLengthW(e: u64) -> u32;
    fn GetConsoleCommandHistoryLengthA(e: u64) -> u32;
    fn GetConsoleFontSize(h: u64, f: u32) -> u32;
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
pub extern "system" fn GetConsoleMode(h: u64, mode: u64) -> u32 {
    bool_of(call(h, op::GET_MODE, 0, 0, mode, 4, 0))
}

/// `BOOL SetConsoleMode(HANDLE, DWORD)`: an input mode is stored before it
/// is checked (D651 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleMode(h: u64, mode: u32) -> u32 {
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
    let mut v = [which, cp];
    bool_of(call(0, op::SET_CP, addr_of(&mut v), 8, 0, 0, 0))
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
    write_u16(buf + 2 * (len as usize).min(cap) as u64, 0);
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
    let cp = GetConsoleCP();
    let need = crate::string::WideCharToMultiByte(cp, 0, units.addr(), len as i32, 0, 0, 0, 0);
    if need <= 0 || need as u32 + 1 > n {
        write_u8(buf, 0);
        base::set_error(err::SUCCESS);
        return 0;
    }
    crate::string::WideCharToMultiByte(cp, 0, units.addr(), len as i32, buf, need, 0, 0);
    write_u8(buf + need as u64, 0);
    need as u32
}

/// `DWORD GetConsoleTitleW(LPWSTR, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleTitleW(buf: u64, n: u32) -> u32 {
    title_w(0, buf, n)
}

/// `DWORD GetConsoleTitleA(LPSTR, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleTitleA(buf: u64, n: u32) -> u32 {
    title_a(0, buf, n)
}

/// `DWORD GetConsoleOriginalTitleW(LPWSTR, DWORD)`: the image path the
/// console's first process was started with.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleOriginalTitleW(buf: u64, n: u32) -> u32 {
    title_w(1, buf, n)
}

/// `DWORD GetConsoleOriginalTitleA(LPSTR, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleOriginalTitleA(buf: u64, n: u32) -> u32 {
    title_a(1, buf, n)
}

/// `BOOL SetConsoleTitleW(LPCWSTR)`: kept in the console, and sent to the
/// terminal as `OSC 0` (D651 item 6). Past `MAX_TITLE` units it is cut.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleTitleW(t: u64) -> u32 {
    if t == 0 {
        return fail(err::NOACCESS);
    }
    let n = ptr::wcslen(t).min(MAX_TITLE);
    bool_of(call(0, op::SET_TITLE, t, 2 * n, 0, 0, 0))
}

/// `BOOL SetConsoleTitleA(LPCSTR)`: through the input code page.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleTitleA(t: u64) -> u32 {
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
    let units = crate::string::MultiByteToWideChar(cp, 0, t, n as i32, 0, 0);
    if units <= 0 {
        return FALSE;
    }
    let Some(w) = HeapBlock::new(2 * units as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    crate::string::MultiByteToWideChar(cp, 0, t, n as i32, w.addr(), units);
    bool_of(call(0, op::SET_TITLE, w.addr(), 2 * (units as usize).min(MAX_TITLE), 0, 0, 0))
}

/// `BOOL GetConsoleScreenBufferInfo(HANDLE, PCONSOLE_SCREEN_BUFFER_INFO)`
/// (D651 item 7): the Ex structure's fields after `cbSize`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleScreenBufferInfo(h: u64, info: u64) -> u32 {
    let mut b = [0u64; SCREEN_INFO_SIZE / 8];
    let s = call(h, op::GET_SCREEN_INFO, 0, 0, addr_of(&mut b), SCREEN_INFO_SIZE, 0);
    if !ok(s) {
        return bool_of(s);
    }
    ptr::copy(info, addr_of(&mut b) + 4, SCREEN_INFO_BASIC_SIZE as u64);
    TRUE
}

/// `BOOL GetConsoleScreenBufferInfoEx(HANDLE, PCONSOLE_SCREEN_BUFFER_INFOEX)`:
/// `cbSize` must be the structure's.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleScreenBufferInfoEx(h: u64, info: u64) -> u32 {
    if info == 0 || read_u32(info) != SCREEN_INFO_SIZE as u32 {
        return fail(err::INVALID_PARAMETER);
    }
    bool_of(call(h, op::GET_SCREEN_INFO, 0, 0, info, SCREEN_INFO_SIZE, 0))
}

/// `BOOL SetConsoleCursorPosition(HANDLE, COORD)`: inside the buffer, else
/// 87; the terminal's cursor follows (`CUP`, D653 item 3).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCursorPosition(h: u64, c: u32) -> u32 {
    set_u32(h, op::SET_CURSOR_POSITION, c)
}

/// `BOOL GetConsoleCursorInfo(HANDLE, PCONSOLE_CURSOR_INFO)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleCursorInfo(h: u64, info: u64) -> u32 {
    bool_of(call(h, op::GET_CURSOR_INFO, 0, 0, info, 8, 0))
}

/// `BOOL SetConsoleCursorInfo(HANDLE, const CONSOLE_CURSOR_INFO*)`: a size
/// of 1 to 100; the terminal gets `DECTCEM` (D653 item 3).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCursorInfo(h: u64, info: u64) -> u32 {
    bool_of(call(h, op::SET_CURSOR_INFO, info, 8, 0, 0, 0))
}

/// `BOOL SetConsoleScreenBufferSize(HANDLE, COORD)`: the console's record
/// only, never the terminal (D651 item 7).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleScreenBufferSize(h: u64, c: u32) -> u32 {
    set_u32(h, op::SET_BUFFER_SIZE, c)
}

/// `BOOL SetConsoleWindowInfo(HANDLE, BOOL, const SMALL_RECT*)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleWindowInfo(h: u64, absolute: u32, rect: u64) -> u32 {
    if rect == 0 {
        return fail(err::NOACCESS);
    }
    let mut v = [absolute, read_u32(rect), read_u32(rect + 4)];
    bool_of(call(h, op::SET_WINDOW_INFO, addr_of(&mut v), 12, 0, 0, 0))
}

/// `COORD GetLargestConsoleWindowSize(HANDLE)`: the terminal's size (D651
/// item 7); 0 with the error set.
#[unsafe(no_mangle)]
pub extern "system" fn GetLargestConsoleWindowSize(h: u64) -> u32 {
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
            let last = ptr::read_u16(buf + 2 * (at + take - 1) as u64);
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
pub extern "system" fn WriteConsoleW(h: u64, buf: u64, n: u32, written: u64, _reserved: u64) -> u32 {
    write_console(h, buf, n, written, false)
}

/// `BOOL WriteConsoleA(HANDLE, const VOID*, DWORD, LPDWORD, LPVOID)`:
/// through the output code page; the count is in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleA(h: u64, buf: u64, n: u32, written: u64, _reserved: u64) -> u32 {
    write_console(h, buf, n, written, true)
}

/// The screen buffer's width, for calls split across rows.
fn buffer_width(h: u64) -> Option<i32> {
    let mut b = [0u64; SCREEN_INFO_SIZE / 8];
    let s = call(h, op::GET_SCREEN_INFO, 0, 0, addr_of(&mut b), SCREEN_INFO_SIZE, 0);
    ok(s).then(|| i32::from(ptr::read_u16(addr_of(&mut b) + 4) as i16).max(1))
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
    let mut input = [coord, cap as u32, flags.unwrap_or(0)];
    let len = if flags.is_some() { 12 } else { 8 };
    let mut got = 0u32;
    let s = call(h, opn, addr_of(&mut input), len, buf, cap * unit, addr_of(&mut got));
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
pub extern "system" fn ReadConsoleOutputCharacterW(h: u64, buf: u64, n: u32, coord: u32, read: u64) -> u32 {
    read_output(h, buf, n, coord, read, output_op::READ_CHARS, Some(0), 2)
}

/// `BOOL ReadConsoleOutputCharacterA(...)`: through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputCharacterA(h: u64, buf: u64, n: u32, coord: u32, read: u64) -> u32 {
    read_output(h, buf, n, coord, read, output_op::READ_CHARS, Some(rf::ANSI), 1)
}

/// `BOOL ReadConsoleOutputAttribute(HANDLE, LPWORD, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputAttribute(h: u64, buf: u64, n: u32, coord: u32, read: u64) -> u32 {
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
    let head = if flags.is_some() { 8 } else { 4 };
    let per = (MAX_TRANSFER as usize - head) / unit;
    let Some(block) = HeapBlock::new((head + per.min(n as usize) * unit) as u64) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let width = if n as usize > per { buffer_width(h) } else { None };
    let (mut at, mut total) = (0usize, 0u32);
    loop {
        let take = (n as usize - at).min(per);
        let c = width.map_or(coord, |w| advance(coord, at, w));
        write_u32(block.addr(), c);
        if let Some(f) = flags {
            write_u32(block.addr() + 4, f);
        }
        ptr::copy(block.addr() + head as u64, buf + (at * unit) as u64, (take * unit) as u64);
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
pub extern "system" fn WriteConsoleOutputCharacterW(h: u64, buf: u64, n: u32, coord: u32, written: u64) -> u32 {
    write_output(h, buf, n, coord, written, output_op::WRITE_CHARS, Some(0), 2)
}

/// `BOOL WriteConsoleOutputCharacterA(...)`: through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputCharacterA(h: u64, buf: u64, n: u32, coord: u32, written: u64) -> u32 {
    write_output(h, buf, n, coord, written, output_op::WRITE_CHARS, Some(rf::ANSI), 1)
}

/// `BOOL WriteConsoleOutputAttribute(HANDLE, const WORD*, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputAttribute(h: u64, buf: u64, n: u32, coord: u32, written: u64) -> u32 {
    write_output(h, buf, n, coord, written, output_op::WRITE_ATTRS, None, 2)
}

/// `FillConsoleOutputCharacterW`/`A` and `FillConsoleOutputAttribute`
/// (D658 item 4: clipped at the buffer's end; a start outside succeeds
/// with 0).
fn fill_output(h: u64, kind: u32, value: u32, n: u32, coord: u32, written: u64) -> u32 {
    let mut input = [coord, n, kind, value];
    let mut done = 0u32;
    let s = call(h, output_op::FILL, addr_of(&mut input), 16, 0, 0, addr_of(&mut done));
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
pub extern "system" fn FillConsoleOutputCharacterW(h: u64, ch: u16, n: u32, coord: u32, written: u64) -> u32 {
    fill_output(h, output_op::fill::CHAR_W, u32::from(ch), n, coord, written)
}

/// `BOOL FillConsoleOutputCharacterA(HANDLE, CHAR, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn FillConsoleOutputCharacterA(h: u64, ch: u8, n: u32, coord: u32, written: u64) -> u32 {
    fill_output(h, output_op::fill::CHAR_A, u32::from(ch), n, coord, written)
}

/// `BOOL FillConsoleOutputAttribute(HANDLE, WORD, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn FillConsoleOutputAttribute(h: u64, attr: u16, n: u32, coord: u32, written: u64) -> u32 {
    fill_output(h, output_op::fill::ATTRIBUTE, u32::from(attr), n, coord, written)
}

/// A `SMALL_RECT` at `p`.
fn read_rect(p: u64) -> [i32; 4] {
    [0, 2, 4, 6].map(|o| i32::from(ptr::read_u16(p + o) as i16))
}

fn write_rect(p: u64, r: [i32; 4]) {
    for (k, v) in r.iter().enumerate() {
        write_u16(p + 2 * k as u64, *v as i16 as u16);
    }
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
    let (sx, sy) = (i32::from(size as u16 as i16), i32::from((size >> 16) as u16 as i16));
    let (cx, cy) = (i32::from(coord as u16 as i16), i32::from((coord >> 16) as u16 as i16));
    let req = read_rect(region);
    // The caller's buffer bounds the region.
    let lim = [req[0], req[1], req[2].min(req[0] + sx - cx - 1), req[3].min(req[1] + sy - cy - 1)];
    if cx < 0 || cy < 0 || lim[0] > lim[2] || lim[1] > lim[3] {
        write_rect(region, [lim[0], lim[1], lim[0] - 1, lim[1] - 1]);
        return TRUE;
    }
    let width = (lim[2] - lim[0] + 1) as usize;
    let max_cells = (MAX_TRANSFER as usize - 12) / 4;
    let cols = width.min(max_cells);
    let rows = (max_cells / cols).max(1);
    let Some(block) = HeapBlock::new(12 + 4 * (cols * rows) as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let mut union: Option<[i32; 4]> = None;
    let mut first: Option<[i32; 4]> = None;
    let mut y = lim[1];
    while y <= lim[3] {
        let y1 = (y + rows as i32 - 1).min(lim[3]);
        let mut x = lim[0];
        while x <= lim[2] {
            let x1 = (x + cols as i32 - 1).min(lim[2]);
            let tile = [x, y, x1, y1];
            let cell_at = |xx: i32, yy: i32| buf + 4 * ((cy + yy - req[1]) * sx + (cx + xx - req[0])) as u64;
            let mut clipped = [0u16; 4];
            write_rect(block.addr(), tile);
            write_u32(block.addr() + 8, flags);
            let s = if write {
                let mut k = 0u64;
                for yy in y..=y1 {
                    for xx in x..=x1 {
                        write_u32(block.addr() + 12 + 4 * k, read_u32(cell_at(xx, yy)));
                        k += 1;
                    }
                }
                call(h, output_op::WRITE_RECT, block.addr(), 12 + 4 * k as usize, addr_of(&mut clipped), 8, 0)
            } else {
                let n = 8 + 4 * ((x1 - x + 1) * (y1 - y + 1)) as usize;
                let s = call(h, output_op::READ_RECT, block.addr(), 12, block.addr(), n, 0);
                if ok(s) {
                    ptr::copy(addr_of(&mut clipped), block.addr(), 8);
                }
                s
            };
            if !ok(s) {
                return bool_of(s);
            }
            let c = clipped.map(|v| i32::from(v as i16));
            first.get_or_insert(c);
            if c[0] <= c[2] && c[1] <= c[3] {
                if !write {
                    let mut k = 0u64;
                    for yy in c[1]..=c[3] {
                        for xx in c[0]..=c[2] {
                            write_u32(cell_at(xx, yy), read_u32(block.addr() + 8 + 4 * k));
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
        write_rect(region, r);
    }
    TRUE
}

/// `BOOL ReadConsoleOutputW(HANDLE, PCHAR_INFO, COORD, COORD, PSMALL_RECT)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputW(h: u64, b: u64, size: u32, coord: u32, region: u64) -> u32 {
    rect_io(h, b, size, coord, region, 0, false)
}

/// `BOOL ReadConsoleOutputA(...)`: characters through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputA(h: u64, b: u64, size: u32, coord: u32, region: u64) -> u32 {
    rect_io(h, b, size, coord, region, rf::ANSI, false)
}

/// `BOOL WriteConsoleOutputW(HANDLE, const CHAR_INFO*, COORD, COORD, PSMALL_RECT)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputW(h: u64, b: u64, size: u32, coord: u32, region: u64) -> u32 {
    rect_io(h, b, size, coord, region, 0, true)
}

/// `BOOL WriteConsoleOutputA(...)`: characters through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputA(h: u64, b: u64, size: u32, coord: u32, region: u64) -> u32 {
    rect_io(h, b, size, coord, region, rf::ANSI, true)
}

/// `ScrollConsoleScreenBufferW`/`A` (D658 item 4): the source moved to the
/// destination, its uncovered cells filled, only cells inside the clip
/// changed.
fn scroll(h: u64, src: u64, clip: u64, dest: u32, fill: u64, flags: u32) -> u32 {
    if src == 0 || fill == 0 {
        return fail(err::NOACCESS);
    }
    let mut v = [0u32; 8];
    v[0] = read_u32(src);
    v[1] = read_u32(src + 4);
    if clip != 0 {
        v[2] = 1;
        v[3] = read_u32(clip);
        v[4] = read_u32(clip + 4);
    }
    v[5] = dest;
    v[6] = read_u32(fill);
    v[7] = flags;
    bool_of(call(h, output_op::SCROLL, addr_of(&mut v), 32, 0, 0, 0))
}

/// `BOOL ScrollConsoleScreenBufferW(HANDLE, const SMALL_RECT*, const SMALL_RECT*, COORD, const CHAR_INFO*)`.
#[unsafe(no_mangle)]
pub extern "system" fn ScrollConsoleScreenBufferW(h: u64, s: u64, c: u64, d: u32, f: u64) -> u32 {
    scroll(h, s, c, d, f, 0)
}

/// `BOOL ScrollConsoleScreenBufferA(...)`: the fill through the output
/// code page.
#[unsafe(no_mangle)]
pub extern "system" fn ScrollConsoleScreenBufferA(h: u64, s: u64, c: u64, d: u32, f: u64) -> u32 {
    scroll(h, s, c, d, f, rf::ANSI)
}

/// `BOOL SetConsoleTextAttribute(HANDLE, WORD)`: the attribute of later
/// writes (r2 `screen-text-attr`).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleTextAttribute(h: u64, a: u16) -> u32 {
    set_u32(h, output_op::SET_TEXT_ATTRIBUTE, u32::from(a))
}

/// `BOOL SetConsoleActiveScreenBuffer(HANDLE)`: the terminal's alternate
/// screen for another buffer, the main screen back for the first (D653
/// item 4).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleActiveScreenBuffer(h: u64) -> u32 {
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
    let (mut initial, mut wakeup) = (0usize, 0u32);
    if control != 0 && !ansi {
        initial = (read_u32(control + 4) as usize).min(cap);
        wakeup = read_u32(control + 8);
    }
    let Some(hdr) = HeapBlock::new((rh::SIZE + 2 * initial) as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let mut iosb = IoStatus::default();
    write_u32(hdr.addr() + rh::FLAGS as u64, if ansi { rf::ANSI } else { 0 });
    write_u32(hdr.addr() + rh::INITIAL as u64, initial as u32);
    write_u32(hdr.addr() + rh::WAKEUP_MASK as u64, wakeup);
    write_u32(hdr.addr() + 12, 0);
    write_u64(hdr.addr() + rh::IO_STATUS as u64, addr_of(&mut iosb));
    if initial > 0 {
        ptr::copy(hdr.addr() + rh::SIZE as u64, buf, 2 * initial as u64);
    }
    let s = call(h, input_op::READ, hdr.addr(), rh::SIZE + 2 * initial, buf, cap * unit, 0);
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
    if control != 0 && !ansi {
        write_u32(control + 12, 0);
    }
    TRUE
}

/// `BOOL ReadConsoleW(HANDLE, LPVOID, DWORD, LPDWORD, PCONSOLE_READCONSOLE_CONTROL)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleW(h: u64, buf: u64, n: u32, read: u64, control: u64) -> u32 {
    read_console(h, buf, n, read, control, false)
}

/// `BOOL ReadConsoleA(HANDLE, LPVOID, DWORD, LPDWORD, PCONSOLE_READCONSOLE_CONTROL)`:
/// through the input code page; counts are bytes.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleA(h: u64, buf: u64, n: u32, read: u64, control: u64) -> u32 {
    read_console(h, buf, n, read, control, true)
}

/// The records `PeekConsoleInput*`, `ReadConsoleInput*` and their `Ex`
/// forms give (D652 item 4), `flags` from `nt_types::console::read_flag`.
fn input_records(h: u64, buf: u64, n: u32, count: u64, flags: u32) -> u32 {
    let max = (n as usize).min(MAX_TRANSFER as usize / INPUT_RECORD_SIZE);
    if max > 0 && buf == 0 {
        return fail(err::NOACCESS);
    }
    let mut iosb = IoStatus::default();
    let mut hdr = [u64::from(flags), addr_of(&mut iosb)];
    let s = call(h, input_op::READ_INPUT, addr_of(&mut hdr), 16, buf, max * INPUT_RECORD_SIZE, 0);
    if !ok(s) {
        return bool_of(s);
    }
    if count != 0 {
        write_u32(count, (iosb.information as usize / INPUT_RECORD_SIZE) as u32);
    }
    TRUE
}

/// `BOOL PeekConsoleInputW(HANDLE, PINPUT_RECORD, DWORD, LPDWORD)`: the
/// records stay queued.
#[unsafe(no_mangle)]
pub extern "system" fn PeekConsoleInputW(h: u64, b: u64, n: u32, r: u64) -> u32 {
    input_records(h, b, n, r, rf::NOREMOVE)
}

/// `BOOL PeekConsoleInputA(...)`: characters through the input code page.
#[unsafe(no_mangle)]
pub extern "system" fn PeekConsoleInputA(h: u64, b: u64, n: u32, r: u64) -> u32 {
    input_records(h, b, n, r, rf::NOREMOVE | rf::ANSI)
}

/// `BOOL ReadConsoleInputW(HANDLE, PINPUT_RECORD, DWORD, LPDWORD)`: waits
/// for one record.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputW(h: u64, b: u64, n: u32, r: u64) -> u32 {
    input_records(h, b, n, r, 0)
}

/// `BOOL ReadConsoleInputA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputA(h: u64, b: u64, n: u32, r: u64) -> u32 {
    input_records(h, b, n, r, rf::ANSI)
}

/// `CONSOLE_READ_NOREMOVE` and `CONSOLE_READ_NOWAIT` as read flags; any
/// other bit is 87.
fn ex_flags(f: u16) -> Option<u32> {
    (f & !3 == 0).then_some(((u32::from(f) & 1) * rf::NOREMOVE) | (((u32::from(f) >> 1) & 1) * rf::NOWAIT))
}

/// `BOOL ReadConsoleInputExW(HANDLE, PINPUT_RECORD, DWORD, LPDWORD, USHORT)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputExW(h: u64, b: u64, n: u32, r: u64, f: u16) -> u32 {
    match ex_flags(f) {
        Some(flags) => input_records(h, b, n, r, flags),
        None => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL ReadConsoleInputExA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputExA(h: u64, b: u64, n: u32, r: u64, f: u16) -> u32 {
    match ex_flags(f) {
        Some(flags) => input_records(h, b, n, r, flags | rf::ANSI),
        None => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL GetNumberOfConsoleInputEvents(HANDLE, LPDWORD)`: the terminal's
/// bytes parsed, then the records counted.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumberOfConsoleInputEvents(h: u64, n: u64) -> u32 {
    if n == 0 {
        return fail(err::NOACCESS);
    }
    bool_of(call(h, input_op::GET_EVENT_COUNT, 0, 0, n, 4, 0))
}

/// `BOOL FlushConsoleInputBuffer(HANDLE)`.
#[unsafe(no_mangle)]
pub extern "system" fn FlushConsoleInputBuffer(h: u64) -> u32 {
    bool_of(call(h, input_op::FLUSH_INPUT, 0, 0, 0, 0, 0))
}

/// `WriteConsoleInputW`/`A`: the records queued as typed, in calls of at
/// most `MAX_TRANSFER` bytes.
fn write_input(h: u64, buf: u64, n: u32, written: u64, ansi: bool) -> u32 {
    if n > 0 && buf == 0 {
        return fail(err::NOACCESS);
    }
    let per = (MAX_TRANSFER as usize - 4) / INPUT_RECORD_SIZE;
    let Some(block) = HeapBlock::new((4 + per * INPUT_RECORD_SIZE) as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    write_u32(block.addr(), if ansi { rf::ANSI } else { 0 });
    let mut done = 0usize;
    loop {
        let k = (n as usize - done).min(per);
        ptr::copy(block.addr() + 4, buf + (done * INPUT_RECORD_SIZE) as u64, (k * INPUT_RECORD_SIZE) as u64);
        let mut count = 0u32;
        let s = call(h, input_op::WRITE_INPUT, block.addr(), 4 + k * INPUT_RECORD_SIZE, 0, 0, addr_of(&mut count));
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
pub extern "system" fn WriteConsoleInputW(h: u64, b: u64, n: u32, w: u64) -> u32 {
    write_input(h, b, n, w, false)
}

/// `BOOL WriteConsoleInputA(...)`: characters through the input code page.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleInputA(h: u64, b: u64, n: u32, w: u64) -> u32 {
    write_input(h, b, n, w, true)
}

/// `HANDLE CreateConsoleScreenBuffer(DWORD, DWORD, const SECURITY_ATTRIBUTES*, DWORD, LPVOID)`
/// (D658 item 4): a buffer of the console's size, mode 0x7, cursor 0,0,
/// attribute 0x7. The generic rights are the file rights of a console
/// handle; only `CONSOLE_TEXTMODE_BUFFER` is a buffer (87 for another).
#[unsafe(no_mangle)]
pub extern "system" fn CreateConsoleScreenBuffer(access: u32, _share: u32, sa: u64, flags: u32, _data: u64) -> u64 {
    use nt_types::file::access as fa;
    let mut a = access & !(0xF000_0000);
    if access & 0x8000_0000 != 0 || access & 0x1000_0000 != 0 {
        a |= fa::FILE_GENERIC_READ;
    }
    if access & 0x4000_0000 != 0 || access & 0x1000_0000 != 0 {
        a |= fa::FILE_GENERIC_WRITE;
    }
    let inherit = sa != 0 && read_u32(sa + 16) != 0;
    let mut input = [a, if inherit { nt_types::file::OBJ_INHERIT } else { 0 }, flags];
    let mut handle = 0u64;
    let s = call(0, output_op::CREATE_SCREEN_BUFFER, addr_of(&mut input), 12, addr_of(&mut handle), 8, 0);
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
        if base::std_handle_slot(which).is_some_and(|slot| read_u64(slot) == 0) {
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
            && read_u64(slot) == 0
        {
            write_u64(slot, handles[i]);
        }
    }
    write_u64(
        base::params() + nt_types::layout::process_parameters::CONSOLE_HANDLE as u64,
        nt_types::console::CONNECTION_MARKER,
    );
    register_ctrl_routine();
}

/// `ALLOC` with `flags`: the NTSTATUS, the result, the handles.
fn alloc(flags: u32) -> (u32, u32, [u64; 3]) {
    let mut input = [flags, null_std_slots()];
    let mut out = [0u64; 4];
    let s = call(0, nt_types::console::alloc_op::ALLOC, addr_of(&mut input), 8, addr_of(&mut out), 32, 0);
    (s, out[0] as u32, [out[1], out[2], out[3]])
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
pub extern "system" fn AllocConsoleWithOptions(options: u64, result: u64) -> u32 {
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
    let mut input = [pid, null_std_slots()];
    let mut out = [0u64; 4];
    let s = call(0, nt_types::console::alloc_op::ATTACH, addr_of(&mut input), 8, addr_of(&mut out), 32, 0);
    if !ok(s) {
        base::nt_error(s);
        return FALSE;
    }
    attached(&[out[1], out[2], out[3]]);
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
    write_u64(base::params() + nt_types::layout::process_parameters::CONSOLE_HANDLE as u64, 0);
    TRUE
}

/// `DWORD GetConsoleProcessList(LPDWORD lpdwProcessList, DWORD
/// dwProcessCount)` (D655 item 3): the attached processes' ids, newest
/// first, and their count; a buffer too small gets nothing and the count
/// needed. 0 with error 6 without a console; a count of 0 is 87.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleProcessList(list: u64, n: u32) -> u32 {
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
pub extern "system" fn CreatePseudoConsole(size: u32, input: u64, output: u64, flags: u32, pc: u64) -> u32 {
    if pc == 0 {
        return E_INVALIDARG;
    }
    let mut req = [u64::from(size) | u64::from(flags) << 32, input, output];
    let mut hpc = 0u64;
    let s = call(0, nt_types::console::alloc_op::CREATE_PSEUDO, addr_of(&mut req), 24, addr_of(&mut hpc), 8, 0);
    write_u64(pc, if ok(s) { hpc } else { 0 });
    pseudo_hresult(s)
}

/// `HRESULT ResizePseudoConsole(HPCON hPC, COORD size)` (D655 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn ResizePseudoConsole(pc: u64, size: u32) -> u32 {
    let mut req = [pc, u64::from(size)];
    pseudo_hresult(call(0, nt_types::console::alloc_op::RESIZE_PSEUDO, addr_of(&mut req), 12, 0, 0, 0))
}

/// `void ClosePseudoConsole(HPCON hPC)` (D655 item 4): `CTRL_CLOSE_EVENT`
/// to its processes, its output drained (at most 5 s), its PTY closed.
#[unsafe(no_mangle)]
pub extern "system" fn ClosePseudoConsole(pc: u64) {
    let mut req = pc;
    call(0, nt_types::console::alloc_op::CLOSE_PSEUDO, addr_of(&mut req), 8, 0, 0, 0);
}

// ------------------------------------------------------------ control events (D654)

/// The most handlers `SetConsoleCtrlHandler` keeps (D57's 64); one more is
/// `ERROR_NOT_ENOUGH_MEMORY`.
const MAX_HANDLERS: usize = 64;
/// The registered handlers, oldest first: `HANDLERS[..COUNT]`, under
/// `LOCK`.
static HANDLERS: [AtomicU64; MAX_HANDLERS] = [const { AtomicU64::new(0) }; MAX_HANDLERS];
static COUNT: AtomicUsize = AtomicUsize::new(0);
static LOCK: AtomicBool = AtomicBool::new(false);

/// Run `f` with the handler list locked (a spin lock: the list's changes
/// and the chain's snapshot are a few words).
fn with_handlers<R>(f: impl FnOnce() -> R) -> R {
    while LOCK.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        core::hint::spin_loop();
    }
    let r = f();
    LOCK.store(false, Ordering::Release);
    r
}

/// The process parameters' `ConsoleFlags` (D654 item 2).
fn console_flags() -> u64 {
    base::params() + nt_types::layout::process_parameters::CONSOLE_FLAGS as u64
}

fn ignores_ctrl_c() -> bool {
    ptr::load_u32(console_flags()) & nt_types::layout::process_parameters::CONSOLE_IGNORE_CTRL_C != 0
}

/// `BOOL SetConsoleCtrlHandler(PHANDLER_ROUTINE HandlerRoutine, BOOL Add)`
/// (D654 items 1 and 2). NULL sets (`TRUE`) or clears (`FALSE`) bit 0 of
/// the process parameters' `ConsoleFlags`, with or without a console (r1
/// `nocons-ctrl-ignore-*`, `ctrl-params-ignore`). A handler is added last
/// (it runs first); removing one takes its last registration, and one
/// that is not there is 87 (r1 `remove-again`).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCtrlHandler(handler: u64, add: u32) -> u32 {
    use nt_types::layout::process_parameters::CONSOLE_IGNORE_CTRL_C;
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
    let done = with_handlers(|| {
        let n = COUNT.load(Ordering::Relaxed);
        if add != 0 {
            if n == MAX_HANDLERS {
                return Err(err::NOT_ENOUGH_MEMORY);
            }
            HANDLERS[n].store(handler, Ordering::Relaxed);
            COUNT.store(n + 1, Ordering::Relaxed);
            return Ok(());
        }
        // The last registration goes first.
        let i = (0..n).rev().find(|&i| HANDLERS[i].load(Ordering::Relaxed) == handler).ok_or(err::INVALID_PARAMETER)?;
        for j in i..n - 1 {
            HANDLERS[j].store(HANDLERS[j + 1].load(Ordering::Relaxed), Ordering::Relaxed);
        }
        HANDLERS[n - 1].store(0, Ordering::Relaxed);
        COUNT.store(n - 1, Ordering::Relaxed);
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
    let mut input = [event, group];
    bool_of(call(0, ctrl_op::GENERATE, addr_of(&mut input), 8, 0, 0, 0))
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
extern "system" fn ctrl_routine(param: u64) -> u32 {
    let event = param as u32;
    if event == ctrl_event::C && ignores_ctrl_c() {
        return 0;
    }
    let mut chain = [0u64; MAX_HANDLERS];
    let n = with_handlers(|| {
        let n = COUNT.load(Ordering::Relaxed);
        for (i, h) in chain.iter_mut().enumerate().take(n) {
            *h = HANDLERS[i].load(Ordering::Relaxed);
        }
        n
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
    let routine: extern "system" fn(u64) -> u32 = ctrl_routine;
    let mut entry = routine as usize as u64;
    call(0, ctrl_op::REGISTER_ROUTINE, addr_of(&mut entry), 8, 0, 0, 0);
}
