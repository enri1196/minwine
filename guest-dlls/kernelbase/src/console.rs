//! The console functions (M9 Task 40; D57, D650, D651).
//!
//! A process whose host std descriptors include a terminal is attached to a
//! console (D651 item 1); one without is D57's process without a console.
//! The calls slice 2 implements reach the NT layer's `console` module
//! through the private call `MinwineConsole` (`nt_types::console`), which
//! answers `STATUS_INVALID_HANDLE` (error 6) without a console: modes,
//! code pages, the title, the screen buffer's size, window and cursor.
//! `WriteConsoleW` and `WriteConsoleA` write to the console's terminal with
//! `NtWriteFile` (UTF-8 for the wide call, the bytes as they are for the
//! ANSI call) until slice 4's output conversion (TODO(D653)). Slice 3's
//! input (D652) is real: `ReadConsoleW`/`A` (cooked and character reads),
//! `PeekConsoleInput*`, `ReadConsoleInput*` and their `Ex` forms,
//! `GetNumberOfConsoleInputEvents`, `FlushConsoleInputBuffer` and
//! `WriteConsoleInput*`. Every other console call keeps D57's answer.
//! `SetConsoleCtrlHandler` keeps a working handler list (no event arrives
//! before slice 5).

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::ptr::{self, addr_of, read_u32, write_u8, write_u16, write_u32, write_u64};
use nt_types::console::{
    INPUT_RECORD_SIZE, MAX_TRANSFER, MAX_TITLE, SCREEN_INFO_BASIC_SIZE, SCREEN_INFO_SIZE, STATUS_READ_ABORTED, input_op,
    op, read_flag as rf, read_header as rh,
};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::base::{self, Block, FALSE, INVALID_HANDLE_VALUE, IoStatus, TRUE, bool_of, err, fail};
use crate::imports;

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
    fn SetConsoleTextAttribute(h: u64, a: u16) -> u32;
    fn FillConsoleOutputCharacterW(h: u64, ch: u16, n: u32, c: u32, w: u64) -> u32;
    fn FillConsoleOutputCharacterA(h: u64, ch: u8, n: u32, c: u32, w: u64) -> u32;
    fn FillConsoleOutputAttribute(h: u64, a: u16, n: u32, c: u32, w: u64) -> u32;
    fn WriteConsoleOutputW(h: u64, b: u64, s: u32, c: u32, r: u64) -> u32;
    fn WriteConsoleOutputA(h: u64, b: u64, s: u32, c: u32, r: u64) -> u32;
    fn WriteConsoleOutputCharacterW(h: u64, b: u64, n: u32, c: u32, w: u64) -> u32;
    fn WriteConsoleOutputCharacterA(h: u64, b: u64, n: u32, c: u32, w: u64) -> u32;
    fn WriteConsoleOutputAttribute(h: u64, b: u64, n: u32, c: u32, w: u64) -> u32;
    fn ReadConsoleOutputW(h: u64, b: u64, s: u32, c: u32, r: u64) -> u32;
    fn ReadConsoleOutputA(h: u64, b: u64, s: u32, c: u32, r: u64) -> u32;
    fn ReadConsoleOutputCharacterW(h: u64, b: u64, n: u32, c: u32, r: u64) -> u32;
    fn ReadConsoleOutputCharacterA(h: u64, b: u64, n: u32, c: u32, r: u64) -> u32;
    fn ReadConsoleOutputAttribute(h: u64, b: u64, n: u32, c: u32, r: u64) -> u32;
    fn ScrollConsoleScreenBufferW(h: u64, s: u64, c: u64, d: u32, f: u64) -> u32;
    fn ScrollConsoleScreenBufferA(h: u64, s: u64, c: u64, d: u32, f: u64) -> u32;
    fn SetConsoleActiveScreenBuffer(h: u64) -> u32;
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
    fn GetConsoleProcessList(l: u64, n: u32) -> u32;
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
    fn GetConsoleWindow() -> u64;
    fn GetConsoleFontSize(h: u64, f: u32) -> u32;
}

// 26100's error without a console is 6, not the oracle's 998 (D651 item
// 6, r1 `nocons-gen-*`); the events themselves are slice 5's.
no_console! { err::INVALID_HANDLE, 0 =>
    fn GenerateConsoleCtrlEvent(e: u32, g: u32) -> u32;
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
    let Some(units) = Block::new(2 * u64::from(len) + 2) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let s = call(0, op::GET_TITLE, addr_of(&mut w), 4, units.0, 2 * len as usize, addr_of(&mut len));
    if !ok(s) {
        base::nt_error(s);
        return 0;
    }
    if len == 0 {
        write_u8(buf, 0);
        return 0;
    }
    let cp = GetConsoleCP();
    let need = crate::string::WideCharToMultiByte(cp, 0, units.0, len as i32, 0, 0, 0, 0);
    if need <= 0 || need as u32 + 1 > n {
        write_u8(buf, 0);
        base::set_error(err::SUCCESS);
        return 0;
    }
    crate::string::WideCharToMultiByte(cp, 0, units.0, len as i32, buf, need, 0, 0);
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
    let Some(w) = Block::new(2 * units as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    crate::string::MultiByteToWideChar(cp, 0, t, n as i32, w.0, units);
    bool_of(call(0, op::SET_TITLE, w.0, 2 * (units as usize).min(MAX_TITLE), 0, 0, 0))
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
/// 87. The terminal's cursor is slice 3's (TODO(D652)).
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
/// of 1 to 100.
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

/// Is `h` a screen buffer handle? Else error 6 (r1 `write-input-handle`),
/// or the console call's error.
fn screen_buffer(h: u64) -> Result<(), u32> {
    match get_u32(h, op::HANDLE_KIND, 0) {
        Ok(1) => Ok(()),
        Ok(_) => {
            base::set_error(err::INVALID_HANDLE);
            Err(err::INVALID_HANDLE)
        }
        Err(e) => Err(e),
    }
}

/// Write `len` bytes at `data` to the console handle `h`.
fn write_bytes(h: u64, data: u64, len: usize) -> Result<(), u32> {
    let mut iosb = IoStatus::default();
    let s = imports::NtWriteFile(h, 0, 0, 0, addr_of(&mut iosb), data, len as u32, 0, 0);
    if ok(s) { Ok(()) } else { Err(base::nt_error(s)) }
}

/// Units converted per write.
const CHUNK: usize = 4096;

/// `BOOL WriteConsoleW(HANDLE, const VOID*, DWORD, LPDWORD, LPVOID)`: the
/// text as UTF-8 on the terminal; the count is every character.
/// TODO(D652): slice 3's output modes and the shadow screen buffer.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleW(h: u64, buf: u64, n: u32, written: u64, _reserved: u64) -> u32 {
    if screen_buffer(h).is_err() {
        return FALSE;
    }
    let Some(out) = Block::new(3 * CHUNK as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let mut at = 0usize;
    while at < n as usize {
        let mut take = (n as usize - at).min(CHUNK);
        // A surrogate pair stays in one chunk.
        let last = ptr::read_u16(buf + 2 * (at + take - 1) as u64);
        if at + take < n as usize && take > 1 && (0xD800..0xDC00).contains(&last) {
            take -= 1;
        }
        let src = buf + 2 * at as u64;
        let bytes = crate::string::WideCharToMultiByte(65001, 0, src, take as i32, out.0, 3 * CHUNK as i32, 0, 0);
        if bytes > 0 && write_bytes(h, out.0, bytes as usize).is_err() {
            return FALSE;
        }
        at += take;
    }
    if written != 0 {
        write_u32(written, n);
    }
    TRUE
}

/// `BOOL WriteConsoleA(HANDLE, const VOID*, DWORD, LPDWORD, LPVOID)`: the
/// bytes as they are. TODO(D652): through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleA(h: u64, buf: u64, n: u32, written: u64, _reserved: u64) -> u32 {
    if screen_buffer(h).is_err() {
        return FALSE;
    }
    let mut at = 0usize;
    while at < n as usize {
        let take = (n as usize - at).min(1 << 16);
        if write_bytes(h, buf + at as u64, take).is_err() {
            return FALSE;
        }
        at += take;
    }
    if written != 0 {
        write_u32(written, n);
    }
    TRUE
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
    let Some(hdr) = Block::new((rh::SIZE + 2 * initial) as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let mut iosb = IoStatus::default();
    write_u32(hdr.0 + rh::FLAGS as u64, if ansi { rf::ANSI } else { 0 });
    write_u32(hdr.0 + rh::INITIAL as u64, initial as u32);
    write_u32(hdr.0 + rh::WAKEUP_MASK as u64, wakeup);
    write_u32(hdr.0 + 12, 0);
    write_u64(hdr.0 + rh::IO_STATUS as u64, addr_of(&mut iosb));
    if initial > 0 {
        ptr::copy(hdr.0 + rh::SIZE as u64, buf, 2 * initial as u64);
    }
    let s = call(h, input_op::READ, hdr.0, rh::SIZE + 2 * initial, buf, cap * unit, 0);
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
    (f & !3 == 0).then_some((u32::from(f) & 1) * rf::NOREMOVE | (u32::from(f) >> 1 & 1) * rf::NOWAIT)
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
    let Some(block) = Block::new((4 + per * INPUT_RECORD_SIZE) as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    write_u32(block.0, if ansi { rf::ANSI } else { 0 });
    let mut done = 0usize;
    loop {
        let k = (n as usize - done).min(per);
        ptr::copy(block.0 + 4, buf + (done * INPUT_RECORD_SIZE) as u64, (k * INPUT_RECORD_SIZE) as u64);
        let mut count = 0u32;
        let s = call(h, input_op::WRITE_INPUT, block.0, 4 + k * INPUT_RECORD_SIZE, 0, 0, addr_of(&mut count));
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

/// `HANDLE CreateConsoleScreenBuffer(...)`: no console.
#[unsafe(no_mangle)]
pub extern "system" fn CreateConsoleScreenBuffer(_access: u32, _share: u32, _sa: u64, _flags: u32, _data: u64) -> u64 {
    base::set_error(err::INVALID_HANDLE);
    INVALID_HANDLE_VALUE
}

/// `BOOL AllocConsole(void)`: a console needs a terminal window; none is
/// made.
#[unsafe(no_mangle)]
pub extern "system" fn AllocConsole() -> u32 {
    fail(err::ACCESS_DENIED)
}

/// `HRESULT AllocConsoleWithOptions(PALLOC_CONSOLE_OPTIONS, PALLOC_CONSOLE_RESULT)`
#[unsafe(no_mangle)]
pub extern "system" fn AllocConsoleWithOptions(_options: u64, _result: u64) -> u32 {
    // E_ACCESSDENIED
    0x8007_0005
}

/// `BOOL AttachConsole(DWORD dwProcessId)`: there is none to attach to.
#[unsafe(no_mangle)]
pub extern "system" fn AttachConsole(_pid: u32) -> u32 {
    fail(err::ACCESS_DENIED)
}

/// `BOOL FreeConsole(void)`: nothing to free; succeeds, as under the oracle.
#[unsafe(no_mangle)]
pub extern "system" fn FreeConsole() -> u32 {
    TRUE
}

/// `HRESULT CreatePseudoConsole(...)`: no console host.
#[unsafe(no_mangle)]
pub extern "system" fn CreatePseudoConsole(_size: u32, _in: u64, _out: u64, _flags: u32, pc: u64) -> u32 {
    if pc != 0 {
        write_u64(pc, 0);
    }
    // E_NOTIMPL
    0x8000_4001
}

/// `void ClosePseudoConsole(HPCON hPC)`
#[unsafe(no_mangle)]
pub extern "system" fn ClosePseudoConsole(_pc: u64) {}

/// `HRESULT ResizePseudoConsole(HPCON hPC, COORD size)`
#[unsafe(no_mangle)]
pub extern "system" fn ResizePseudoConsole(_pc: u64, _size: u32) -> u32 {
    0x8000_4001
}

/// The control handlers `SetConsoleCtrlHandler` registered.
const MAX_HANDLERS: usize = 64;
static HANDLERS: [AtomicU64; MAX_HANDLERS] = [const { AtomicU64::new(0) }; MAX_HANDLERS];
static IGNORE_CTRL_C: AtomicU64 = AtomicU64::new(0);

/// `BOOL SetConsoleCtrlHandler(PHANDLER_ROUTINE HandlerRoutine, BOOL Add)`:
/// kept, though no control event ever arrives without a console.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCtrlHandler(handler: u64, add: u32) -> u32 {
    if handler == 0 {
        IGNORE_CTRL_C.store(add as u64, Ordering::Relaxed);
        return TRUE;
    }
    if add != 0 {
        for h in &HANDLERS {
            if h.compare_exchange(0, handler, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
                return TRUE;
            }
        }
        return fail(err::NOT_ENOUGH_MEMORY);
    }
    // The last registration goes first.
    for h in HANDLERS.iter().rev() {
        if h.compare_exchange(handler, 0, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            return TRUE;
        }
    }
    fail(err::INVALID_PARAMETER)
}
