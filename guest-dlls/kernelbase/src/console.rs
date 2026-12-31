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

use core::ffi::c_void;

use guest_common::field;
use guest_common::hwnd::Hwnd;
use guest_common::sync::SpinLock;
use nt_types::abi::{
    CharInfo, ConsoleCursorInfo, ConsoleReadConsoleControl, ConsoleScreenBufferInfo, ConsoleScreenBufferInfoEx, Coord,
    InputRecord, IoStatusBlock, RtlUserProcessParameters, SecurityAttributes, SmallRect,
};
use nt_types::console::{
    AllocReply, AllocRequest, AttachRequest, ClosePseudoRequest, CreatePseudoRequest, CreateScreenBufferRequest,
    FillRequest, GenerateRequest, InputHeader, MAX_TITLE, MAX_TRANSFER, ReadAttrsRequest, ReadCharsRequest, ReadHeader,
    RectRequest, ResizePseudoRequest, STATUS_READ_ABORTED, ScrollRequest, SetCpRequest, WindowInfoRequest,
    WriteCharsHeader, WriteInputHeader, alloc_op, ctrl_event, ctrl_op, input_op, op, output_op, read_flag as rf,
};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::answer::*;
use crate::codepage::{self, CodePage};
use crate::handle::Handle;
use crate::list::{List, Node};
use crate::nt::{self, Param};
use crate::process::std_handle;
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice, Pod};
use crate::text::{Bytes, Char, Units, touch_out, with_room, zeroed};

/// Define console functions that fail with `ERROR_INVALID_HANDLE`: D57's
/// answers, for the calls later slices implement.
macro_rules! no_console {
    ($( fn $name:ident($($a:ident: $t:ty),*); )*) => {
        $(
            #[doc = concat!("`", stringify!($name), "`: no console (D57).")]
            #[unsafe(no_mangle)]
            pub extern "system" fn $name($(_: $t),*) -> u32 {
                or_zero(Err(Win32::INVALID_HANDLE))
            }
        )*
    };
}

no_console! {
    fn SetConsoleScreenBufferInfoEx(h: Handle, i: GuestPtr<ConsoleScreenBufferInfoEx>);
    fn GetCurrentConsoleFont(h: Handle, m: u32, f: GuestPtr<c_void>);
    fn GetCurrentConsoleFontEx(h: Handle, m: u32, f: GuestPtr<c_void>);
    fn SetCurrentConsoleFontEx(h: Handle, m: u32, f: GuestPtr<c_void>);
    fn GetConsoleDisplayMode(m: GuestPtr<u32>);
    fn SetConsoleDisplayMode(h: Handle, f: u32, c: GuestPtr<Coord>);
    fn GetConsoleHistoryInfo(i: GuestPtr<c_void>);
    fn SetConsoleHistoryInfo(i: GuestPtr<c_void>);
    fn GetConsoleSelectionInfo(i: GuestPtr<c_void>);
    fn GetNumberOfConsoleMouseButtons(n: GuestPtr<u32>);
    fn AddConsoleAliasW(s: GuestPtr<u16>, t: GuestPtr<u16>, e: GuestPtr<u16>);
    fn AddConsoleAliasA(s: GuestPtr<u8>, t: GuestPtr<u8>, e: GuestPtr<u8>);
    fn SetConsoleNumberOfCommandsW(n: u32, e: GuestPtr<u16>);
    fn SetConsoleNumberOfCommandsA(n: u32, e: GuestPtr<u8>);
    fn SetConsoleCursor(h: Handle, c: Handle);
    fn ExpungeConsoleCommandHistoryW(e: GuestPtr<u16>);
    fn ExpungeConsoleCommandHistoryA(e: GuestPtr<u8>);
    fn VerifyConsoleIoHandle(h: Handle);
    fn CloseConsoleHandle(h: Handle);
    fn GetConsoleAliasW(s: GuestPtr<u16>, t: GuestPtr<u16>, n: u32, e: GuestPtr<u16>);
    fn GetConsoleAliasA(s: GuestPtr<u8>, t: GuestPtr<u8>, n: u32, e: GuestPtr<u8>);
    fn GetConsoleAliasesW(b: GuestPtr<u16>, n: u32, e: GuestPtr<u16>);
    fn GetConsoleAliasesA(b: GuestPtr<u8>, n: u32, e: GuestPtr<u8>);
    fn GetConsoleAliasesLengthW(e: GuestPtr<u16>);
    fn GetConsoleAliasesLengthA(e: GuestPtr<u8>);
    fn GetConsoleAliasExesW(b: GuestPtr<u16>, n: u32);
    fn GetConsoleAliasExesA(b: GuestPtr<u8>, n: u32);
    fn GetConsoleAliasExesLengthW();
    fn GetConsoleAliasExesLengthA();
    fn GetConsoleCommandHistoryW(b: GuestPtr<u16>, n: u32, e: GuestPtr<u16>);
    fn GetConsoleCommandHistoryA(b: GuestPtr<u8>, n: u32, e: GuestPtr<u8>);
    fn GetConsoleCommandHistoryLengthW(e: GuestPtr<u16>);
    fn GetConsoleCommandHistoryLengthA(e: GuestPtr<u8>);
    fn GetConsoleFontSize(h: Handle, f: u32);
}

// ------------------------------------------------------------ the call

/// No input, or no output.
const NOTHING: GuestSlice<u8> = GuestSlice::new(GuestPtr::null(), 0);

/// The bytes of `of`.
fn bytes<T>(of: GuestSlice<T>) -> GuestSlice<u8> {
    GuestSlice::new(of.ptr().cast(), of.byte_len())
}

/// The bytes of a value of ours, for a call that reads or fills it.
fn bytes_of<T: Pod>(of: &mut T) -> GuestSlice<u8> {
    bytes(GuestSlice::new(GuestPtr::of(of), 1))
}

/// `MinwineConsole(h, op, input, in_len, output, out_len, length)`. It looks at each place
/// itself: one that is nowhere is `STATUS_ACCESS_VIOLATION`, and nothing faults.
fn call(
    h: Handle,
    op: u32,
    input: GuestSlice<u8>,
    output: GuestSlice<u8>,
    length: GuestPtr<u32>,
) -> Result<NtStatus, Win32> {
    let (from, to) = (input.ptr().addr(), output.ptr().addr()); // raw-address: a call of the gate takes numbers
    let length = length.addr(); // raw-address: a call of the gate takes numbers
    let args = [h.wide(), op.into(), from, input.len() as u64, to, output.len() as u64, length]; // raw-address: a call of the gate takes numbers
    let status = ptr::gate_call(&RawCall::new(Sysno::MinwineConsole, &args));
    check(status).map(|()| status)
}

/// `request` for `op`, which answers nothing.
fn tell<Q: Pod>(h: Handle, op: u32, mut request: Q) -> R<()> {
    call(h, op, bytes_of(&mut request), NOTHING, GuestPtr::null()).map(drop)
}

/// `op`, which takes nothing and answers nothing.
fn order(h: Handle, op: u32) -> R<()> {
    call(h, op, NOTHING, NOTHING, GuestPtr::null()).map(drop)
}

/// What `op` answers.
fn ask<A: Pod + Default>(h: Handle, op: u32) -> R<A> {
    let mut answer = A::default();
    call(h, op, NOTHING, bytes_of(&mut answer), GuestPtr::null()).map(|_| answer)
}

/// What `op` answers to `request`.
fn answer_to<Q: Pod, A: Pod + Default>(h: Handle, op: u32, mut request: Q) -> R<A> {
    let mut answer = A::default();
    call(h, op, bytes_of(&mut request), bytes_of(&mut answer), GuestPtr::null()).map(|_| answer)
}

/// The number that `op` tells of its `output`.
fn number(h: Handle, op: u32, input: GuestSlice<u8>, output: GuestSlice<u8>) -> R<u32> {
    let mut n = 0u32;
    call(h, op, input, output, GuestPtr::of(&mut n)).map(|_| n)
}

/// `head` and the program's `data` in one piece, as an operation takes them.
fn joined<H: Pod, T: Pod>(head: H, data: GuestSlice<T>) -> R<Bytes> {
    let mut all = zeroed::<u8>(size_of::<H>() + data.byte_len())?;
    let at = ptr::start_of_mut(&mut all);
    at.cast().write(head);
    nt::take(data, at.add(size_of::<H>()).cast())?;
    Ok(all)
}

/// The bytes of a block of ours, for a call that reads them.
fn whole(block: &Bytes) -> GuestSlice<u8> {
    GuestSlice::new(ptr::start_of(block), block.len())
}

/// The `BOOL` of a function whose `count` gets how many it did, 0 when it fails.
fn counted(done: R<u32>, count: GuestPtr<u32>) -> u32 {
    if done.is_ok() || !count.is_null() {
        count.write(done.unwrap_or(0));
    }
    boolean(done.map(drop))
}

// ------------------------------------------------------------ modes, code pages, titles

/// `BOOL GetConsoleMode(HANDLE, LPDWORD)` (D651 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleMode(h: Handle, mode: GuestPtr<u32>) -> u32 {
    boolean(ask(h, op::GET_MODE).map(|now| mode.write(now)))
}

/// `BOOL SetConsoleMode(HANDLE, DWORD)`: an input mode is stored before it
/// is checked (D651 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleMode(h: Handle, mode: u32) -> u32 {
    boolean(tell(h, op::SET_MODE, mode))
}

/// The console's code pages, as the operations number them.
#[derive(Clone, Copy)]
enum Side {
    Input = 0,
    Output = 1,
}

fn code_page(side: Side) -> R<CodePage> {
    answer_to(Handle::NULL, op::GET_CP, side as u32).map(CodePage)
}

/// `UINT GetConsoleCP(void)`: 0 with error 6 without a console.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleCP() -> CodePage {
    or(code_page(Side::Input), CodePage(0))
}

/// `UINT GetConsoleOutputCP(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleOutputCP() -> CodePage {
    or(code_page(Side::Output), CodePage(0))
}

fn set_code_page(side: Side, page: CodePage) -> u32 {
    boolean(tell(Handle::NULL, op::SET_CP, SetCpRequest { which: side as u32, code_page: page.0 }))
}

/// `BOOL SetConsoleCP(UINT)`: a code page `IsValidCodePage` accepts, else
/// 87 (D651 item 5). The last error after success is left alone.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCP(page: CodePage) -> u32 {
    set_code_page(Side::Input, page)
}

/// `BOOL SetConsoleOutputCP(UINT)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleOutputCP(page: CodePage) -> u32 {
    set_code_page(Side::Output, page)
}

/// A console's title, or the one that it started with, as the operation numbers them.
#[derive(Clone, Copy)]
enum Title {
    Now = 0,
    Original = 1,
}

impl Title {
    /// As much of it as `room` has place for, and how long it is.
    fn read(self, room: GuestSlice<u16>) -> R<usize> {
        number(Handle::NULL, op::GET_TITLE, bytes_of(&mut (self as u32)), bytes(room)).map(|n| n as usize)
    }

    /// All of it. It may be another one each time it is asked for.
    fn whole(self) -> R<Units> {
        let mut room = 260;
        loop {
            let mut title = zeroed::<u16>(room)?;
            let n = self.read(GuestSlice::new(ptr::start_of_mut(&mut title), room))?;
            if n <= room {
                title.truncate(n);
                return Ok(title);
            }
            room = n;
        }
    }

    /// Into the `n` units at `buf` (D651 item 6): at most `n - 1` and a NUL, the whole length
    /// returned; `n == 0` returns 0 and writes nothing.
    fn wide(self, buf: GuestPtr<u16>, n: u32) -> R<u32> {
        let room = GuestSlice::new(buf, (n as usize).saturating_sub(1).min(MAX_TITLE));
        let length = self.read(room)?;
        if n == 0 {
            return Ok(0);
        }
        buf.add(length.min(room.len())).write(0);
        Ok(length as u32)
    }

    /// Through the input code page into the `n` bytes at `buf`: with a NUL if that fits too,
    /// and without one where the bytes fill it; else no title, and 0 (run B43).
    fn narrow(self, buf: GuestPtr<u8>, n: u32) -> R<u32> {
        let title = self.whole()?;
        if n == 0 {
            return Ok(0);
        }
        let mut title = narrowed(code_page(Side::Input)?, &title)?;
        if title.len() > n as usize {
            title.clear();
        }
        let length = title.len();
        if length < n as usize {
            title.push(0);
        }
        nt::give(buf, &title)?;
        Ok(length as u32)
    }
}

/// `units` in the code page `page`, with room for a NUL behind them.
fn narrowed(page: CodePage, units: &[u16]) -> R<Bytes> {
    let convert = |to: GuestPtr<u8>, room: i32| {
        let (from, n) = (ptr::start_of(units), units.len() as i32);
        codepage::WideCharToMultiByte(page, 0, from, n, to, room, GuestPtr::null(), GuestPtr::null())
    };
    if units.is_empty() {
        return with_room(1);
    }
    let n = convert(GuestPtr::null(), 0);
    if n <= 0 {
        return Err(last());
    }
    let mut made = zeroed(n as usize + 1)?;
    convert(ptr::start_of_mut(&mut made), n);
    made.truncate(n as usize);
    Ok(made)
}

/// `bytes`, which are in the code page `page`, as UTF-16.
fn widened(page: CodePage, bytes: &[u8]) -> R<Units> {
    let convert = |to: GuestPtr<u16>, room: i32| {
        codepage::MultiByteToWideChar(page, 0, ptr::start_of(bytes), bytes.len() as i32, to, room)
    };
    if bytes.is_empty() {
        return with_room(0);
    }
    let n = convert(GuestPtr::null(), 0);
    if n <= 0 {
        return Err(last());
    }
    let mut made = zeroed(n as usize)?;
    convert(ptr::start_of_mut(&mut made), n);
    Ok(made)
}

/// `DWORD GetConsoleTitleW(LPWSTR, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleTitleW(buf: GuestPtr<u16>, n: u32) -> u32 {
    or_zero(Title::Now.wide(buf, n))
}

/// `DWORD GetConsoleTitleA(LPSTR, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleTitleA(buf: GuestPtr<u8>, n: u32) -> u32 {
    or_zero(Title::Now.narrow(buf, n))
}

/// `DWORD GetConsoleOriginalTitleW(LPWSTR, DWORD)`: the image path the
/// console's first process was started with.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleOriginalTitleW(buf: GuestPtr<u16>, n: u32) -> u32 {
    or_zero(Title::Original.wide(buf, n))
}

/// `DWORD GetConsoleOriginalTitleA(LPSTR, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleOriginalTitleA(buf: GuestPtr<u8>, n: u32) -> u32 {
    or_zero(Title::Original.narrow(buf, n))
}

/// The program's title at `at`, of at most `MAX_TITLE` characters. One that is nowhere is
/// `ERROR_INVALID_ACCESS` in 64 bits, and faults in 32 (run B43).
fn title_at<T: Char>(at: GuestPtr<T>) -> R<GuestSlice<T>> {
    const INVALID_ACCESS: Win32 = Win32(12);
    let n = ptr::or_fault(|| T::length(at)).ok_or(INVALID_ACCESS)?;
    Ok(GuestSlice::new(at, n.min(MAX_TITLE)))
}

fn set_title(title: GuestSlice<u16>) -> R<()> {
    call(Handle::NULL, op::SET_TITLE, bytes(title), NOTHING, GuestPtr::null()).map(drop)
}

/// `BOOL SetConsoleTitleW(LPCWSTR)`: kept in the console, and sent to the
/// terminal as `OSC 0` (D651 item 6). Past `MAX_TITLE` units it is cut.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleTitleW(title: GuestPtr<u16>) -> u32 {
    boolean(title_at(title).and_then(set_title))
}

/// `BOOL SetConsoleTitleA(LPCSTR)`: through the input code page.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleTitleA(title: GuestPtr<u8>) -> u32 {
    let set = || {
        let theirs = title_at(title)?;
        let page = code_page(Side::Input)?;
        let mut own = zeroed(theirs.len())?;
        nt::take(theirs, ptr::start_of_mut(&mut own))?;
        let units = widened(page, &own)?;
        set_title(GuestSlice::new(ptr::start_of(&units), units.len().min(MAX_TITLE)))
    };
    boolean(set())
}

// ------------------------------------------------------------ the screen buffer

/// `BOOL GetConsoleScreenBufferInfo(HANDLE, PCONSOLE_SCREEN_BUFFER_INFO)`
/// (D651 item 7): the Ex structure's fields after `cbSize`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleScreenBufferInfo(h: Handle, info: GuestPtr<ConsoleScreenBufferInfo>) -> u32 {
    boolean(ask(h, op::GET_SCREEN_INFO).map(|now: ConsoleScreenBufferInfoEx| info.write(now.basic())))
}

/// `BOOL GetConsoleScreenBufferInfoEx(HANDLE, PCONSOLE_SCREEN_BUFFER_INFOEX)`:
/// `cbSize` must be the structure's.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleScreenBufferInfoEx(h: Handle, info: GuestPtr<ConsoleScreenBufferInfoEx>) -> u32 {
    if field!(info, ConsoleScreenBufferInfoEx.cb_size).read() as usize != size_of::<ConsoleScreenBufferInfoEx>() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    boolean(ask(h, op::GET_SCREEN_INFO).map(|now| info.write(now)))
}

/// `BOOL SetConsoleCursorPosition(HANDLE, COORD)`: inside the buffer, else
/// 87; the terminal's cursor follows (`CUP`, D653 item 3).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCursorPosition(h: Handle, at: Coord) -> u32 {
    boolean(tell(h, op::SET_CURSOR_POSITION, at))
}

/// `BOOL GetConsoleCursorInfo(HANDLE, PCONSOLE_CURSOR_INFO)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleCursorInfo(h: Handle, info: GuestPtr<ConsoleCursorInfo>) -> u32 {
    boolean(ask(h, op::GET_CURSOR_INFO).map(|now| info.write(now)))
}

/// `BOOL SetConsoleCursorInfo(HANDLE, const CONSOLE_CURSOR_INFO*)`: a size
/// of 1 to 100; the terminal gets `DECTCEM` (D653 item 3).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCursorInfo(h: Handle, info: GuestPtr<ConsoleCursorInfo>) -> u32 {
    boolean(tell(h, op::SET_CURSOR_INFO, info.read()))
}

/// `BOOL SetConsoleScreenBufferSize(HANDLE, COORD)`: the console's record
/// only, never the terminal (D651 item 7).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleScreenBufferSize(h: Handle, size: Coord) -> u32 {
    boolean(tell(h, op::SET_BUFFER_SIZE, size))
}

/// `BOOL SetConsoleWindowInfo(HANDLE, BOOL, const SMALL_RECT*)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleWindowInfo(h: Handle, absolute: u32, window: GuestPtr<SmallRect>) -> u32 {
    boolean(tell(h, op::SET_WINDOW_INFO, WindowInfoRequest { absolute, window: window.read() }))
}

/// `COORD GetLargestConsoleWindowSize(HANDLE)`: the terminal's size (D651
/// item 7); 0 with the error set.
#[unsafe(no_mangle)]
pub extern "system" fn GetLargestConsoleWindowSize(h: Handle) -> Coord {
    or(ask(h, op::GET_LARGEST_WINDOW), Coord::default())
}

/// `WriteConsoleW`/`A` (D653 item 1): the units (W) or bytes (A, through
/// the output code page) in calls of at most `MAX_TRANSFER` bytes; the
/// count is every character or byte. An input handle is error 6 (r1
/// `write-input-handle`), the count untouched.
fn write_console<T: Pod>(h: Handle, op: u32, text: GuestSlice<T>, written: GuestPtr<u32>) -> R<()> {
    let per = MAX_TRANSFER as usize / size_of::<T>();
    let mut at = 0;
    loop {
        let mut take = (text.len() - at).min(per);
        // A surrogate pair stays in one call.
        if op == output_op::WRITE && at + take < text.len() {
            let end = nt::peek(text.ptr().add(at + take - 1).cast::<u16>()).ok_or(NOACCESS)?;
            take -= usize::from((0xD800..0xDC00).contains(&end));
        }
        number(h, op, bytes(GuestSlice::new(text.ptr().add(at), take)), NOTHING)?;
        at += take;
        if at >= text.len() {
            break;
        }
    }
    if !written.is_null() {
        written.write(text.len() as u32);
    }
    Ok(())
}

/// `BOOL WriteConsoleW(HANDLE, const VOID*, DWORD, LPDWORD, LPVOID)`:
/// through the screen buffer's output mode onto the shadow, then to the
/// terminal as UTF-8 (D653 items 1 and 2).
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleW(
    h: Handle,
    text: GuestPtr<u16>,
    n: u32,
    written: GuestPtr<u32>,
    _reserved: GuestPtr<c_void>,
) -> u32 {
    boolean(write_console(h, output_op::WRITE, GuestSlice::new(text, n as usize), written))
}

/// `BOOL WriteConsoleA(HANDLE, const VOID*, DWORD, LPDWORD, LPVOID)`:
/// through the output code page; the count is in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleA(
    h: Handle,
    text: GuestPtr<u8>,
    n: u32,
    written: GuestPtr<u32>,
    _reserved: GuestPtr<c_void>,
) -> u32 {
    boolean(write_console(h, output_op::WRITE_A, GuestSlice::new(text, n as usize), written))
}

/// `at` moved `k` cells on in reading order, in a buffer `width` wide.
fn advance(at: Coord, k: usize, width: i32) -> Coord {
    let width = i64::from(width);
    let p = i64::from(at.y) * width + i64::from(at.x) + k as i64;
    Coord { x: (p % width) as i16, y: (p / width).min(0x7FFF) as i16 }
}

/// `ReadConsoleOutputCharacterW`/`A` and `ReadConsoleOutputAttribute` into the `n` elements at
/// `buf` (D658 item 4: clipped at the buffer's end; outside, success and 0): `request` is what
/// `op` takes for so many of them. `read` gets how many there are.
fn read_output<T: Pod, Q: Pod>(
    h: Handle,
    op: u32,
    (buf, n): (GuestPtr<T>, u32),
    read: GuestPtr<u32>,
    request: impl FnOnce(u32) -> Q,
) -> u32 {
    let room = (n as usize).min(MAX_TRANSFER as usize / size_of::<T>());
    let go = || {
        if room > 0 && buf.is_null() {
            return Err(NOACCESS);
        }
        number(h, op, bytes_of(&mut request(room as u32)), bytes(GuestSlice::new(buf, room)))
    };
    boolean(go().map(|n| read.write(n)))
}

/// `BOOL ReadConsoleOutputCharacterW(HANDLE, LPWSTR, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputCharacterW(
    h: Handle,
    buf: GuestPtr<u16>,
    n: u32,
    at: Coord,
    read: GuestPtr<u32>,
) -> u32 {
    read_output(h, output_op::READ_CHARS, (buf, n), read, |count| ReadCharsRequest { at, count, flags: 0 })
}

/// `BOOL ReadConsoleOutputCharacterA(...)`: through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputCharacterA(
    h: Handle,
    buf: GuestPtr<u8>,
    n: u32,
    at: Coord,
    read: GuestPtr<u32>,
) -> u32 {
    read_output(h, output_op::READ_CHARS, (buf, n), read, |count| ReadCharsRequest { at, count, flags: rf::ANSI })
}

/// `BOOL ReadConsoleOutputAttribute(HANDLE, LPWORD, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputAttribute(
    h: Handle,
    buf: GuestPtr<u16>,
    n: u32,
    at: Coord,
    read: GuestPtr<u32>,
) -> u32 {
    read_output(h, output_op::READ_ATTRS, (buf, n), read, |count| ReadAttrsRequest { at, count })
}

/// `WriteConsoleOutputCharacterW`/`A` and `WriteConsoleOutputAttribute` of `data`
/// (D658 item 4: on past a row's end, stopped at the buffer's; a start
/// outside is 87 with a count of 0; the cursor never moves): in calls of at
/// most `MAX_TRANSFER` bytes, each with the `head` of where it starts.
fn write_output<T: Pod, H: Pod>(
    h: Handle,
    op: u32,
    data: GuestSlice<T>,
    start: Coord,
    head: impl Fn(Coord) -> H,
) -> R<u32> {
    let per = (MAX_TRANSFER as usize - size_of::<H>()) / size_of::<T>();
    let width = if data.len() > per {
        ask(h, op::GET_SCREEN_INFO).map_or(1, |now: ConsoleScreenBufferInfoEx| i32::from(now.size.x).max(1))
    } else {
        1
    };
    let (mut at, mut total) = (0, 0u32);
    loop {
        let piece = GuestSlice::new(data.ptr().add(at), (data.len() - at).min(per));
        let from = if at == 0 { start } else { advance(start, at, width) };
        let done = match joined(head(from), piece).and_then(|block| number(h, op, whole(&block), NOTHING)) {
            Ok(done) => done,
            Err(_) if total > 0 => break,
            Err(e) => return Err(e),
        };
        total += done;
        at += piece.len();
        if at >= data.len() || done == 0 {
            break;
        }
    }
    Ok(total)
}

/// `BOOL WriteConsoleOutputCharacterW(HANDLE, LPCWSTR, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputCharacterW(
    h: Handle,
    text: GuestPtr<u16>,
    n: u32,
    at: Coord,
    written: GuestPtr<u32>,
) -> u32 {
    let head = |at| WriteCharsHeader { at, flags: 0 };
    counted(write_output(h, output_op::WRITE_CHARS, GuestSlice::new(text, n as usize), at, head), written)
}

/// `BOOL WriteConsoleOutputCharacterA(...)`: through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputCharacterA(
    h: Handle,
    text: GuestPtr<u8>,
    n: u32,
    at: Coord,
    written: GuestPtr<u32>,
) -> u32 {
    let head = |at| WriteCharsHeader { at, flags: rf::ANSI };
    counted(write_output(h, output_op::WRITE_CHARS, GuestSlice::new(text, n as usize), at, head), written)
}

/// `BOOL WriteConsoleOutputAttribute(HANDLE, const WORD*, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputAttribute(
    h: Handle,
    attributes: GuestPtr<u16>,
    n: u32,
    at: Coord,
    written: GuestPtr<u32>,
) -> u32 {
    counted(write_output(h, output_op::WRITE_ATTRS, GuestSlice::new(attributes, n as usize), at, |at| at), written)
}

/// `FillConsoleOutputCharacterW`/`A` and `FillConsoleOutputAttribute`
/// (D658 item 4: clipped at the buffer's end; a start outside succeeds
/// with 0).
fn fill_output(h: Handle, request: FillRequest, written: GuestPtr<u32>) -> u32 {
    counted(number(h, output_op::FILL, bytes_of(&mut { request }), NOTHING), written)
}

/// `BOOL FillConsoleOutputCharacterW(HANDLE, WCHAR, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn FillConsoleOutputCharacterW(
    h: Handle,
    ch: u16,
    count: u32,
    at: Coord,
    written: GuestPtr<u32>,
) -> u32 {
    fill_output(h, FillRequest { at, count, kind: output_op::fill::CHAR_W, value: ch.into() }, written)
}

/// `BOOL FillConsoleOutputCharacterA(HANDLE, CHAR, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn FillConsoleOutputCharacterA(
    h: Handle,
    ch: u8,
    count: u32,
    at: Coord,
    written: GuestPtr<u32>,
) -> u32 {
    fill_output(h, FillRequest { at, count, kind: output_op::fill::CHAR_A, value: ch.into() }, written)
}

/// `BOOL FillConsoleOutputAttribute(HANDLE, WORD, DWORD, COORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn FillConsoleOutputAttribute(
    h: Handle,
    attribute: u16,
    count: u32,
    at: Coord,
    written: GuestPtr<u32>,
) -> u32 {
    fill_output(h, FillRequest { at, count, kind: output_op::fill::ATTRIBUTE, value: attribute.into() }, written)
}

/// The sides of a rectangle of cells, left, top, right, bottom, all of them in it.
type Sides = [i32; 4];

fn sides_of(r: SmallRect) -> Sides {
    [r.left, r.top, r.right, r.bottom].map(i32::from)
}

/// The `SMALL_RECT` of sides `r`, each cut to 16 bits.
fn small_rect(r: Sides) -> SmallRect {
    let [left, top, right, bottom] = r.map(|v| v as i16);
    SmallRect { left, top, right, bottom }
}

/// The program's grid of cells, `size` large, of which the one at `from` is the first of a
/// region's.
#[derive(Clone, Copy)]
struct Grid {
    cells: GuestPtr<CharInfo>,
    size: Coord,
    from: Coord,
}

/// Which way the cells go.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    FromScreen,
    ToScreen,
}

/// `ReadConsoleOutputW`/`A` and `WriteConsoleOutputW`/`A`
/// (D658 item 4): the region, limited by the caller's grid, clipped to
/// the screen buffer, its cells mapped by buffer coordinate into the
/// grid; the clipped region written back. In tiles of at most
/// `MAX_TRANSFER` bytes.
fn rect_io(h: Handle, grid: Grid, region: GuestPtr<SmallRect>, flags: u32, way: Way) -> R<()> {
    let (sx, sy) = (i32::from(grid.size.x), i32::from(grid.size.y));
    let (cx, cy) = (i32::from(grid.from.x), i32::from(grid.from.y));
    let asked = sides_of(region.read());
    // The grid bounds the region.
    let all = [asked[0], asked[1], asked[2].min(asked[0] + sx - cx - 1), asked[3].min(asked[1] + sy - cy - 1)];
    if cx < 0 || cy < 0 || all[0] > all[2] || all[1] > all[3] {
        region.write(small_rect([all[0], all[1], all[0] - 1, all[1] - 1]));
        return Ok(());
    }
    let cell_at = |x: i32, y: i32| grid.cells.add(((cy + y - asked[1]) * sx + (cx + x - asked[0])) as usize);
    let (head, cell) = (size_of::<RectRequest>(), size_of::<CharInfo>());
    let most = (MAX_TRANSFER as usize - head) / cell;
    let cols = ((all[2] - all[0] + 1) as usize).min(most);
    let rows = (most / cols).max(1);
    // The request, its cells after it (WRITE_RECT); the reply, the clipped
    // region and its cells after it (READ_RECT).
    let (block, clipped) = ptr::keeping(zeroed::<u8>(head + cell * cols * rows)?, |block| -> R<Option<Sides>> {
        let request = ptr::start_of_mut(block).cast::<RectRequest>();
        let reply = request.cast::<SmallRect>();
        // `op` of a request with `n` cells behind it.
        let send = |op: u32, n: usize, output: GuestSlice<u8>| {
            call(h, op, GuestSlice::new(request.cast(), head + cell * n), output, GuestPtr::null())
        };
        let (mut union, mut first) = (None::<Sides>, None::<Sides>);
        for y in (all[1]..=all[3]).step_by(rows) {
            let y1 = (y + rows as i32 - 1).min(all[3]);
            for x in (all[0]..=all[2]).step_by(cols) {
                let x1 = (x + cols as i32 - 1).min(all[2]);
                // For each row of `sides` what the program has of it, where it is behind `ours`, and
                // how many cells it has.
                let rows_of = |[x, y, x1, y1]: Sides, ours: GuestPtr<CharInfo>| {
                    let n = (x1 - x + 1) as usize;
                    (y..=y1).enumerate().map(move |(row, y)| (cell_at(x, y), ours.add(row * n), n))
                };
                let n = ((x1 - x + 1) * (y1 - y + 1)) as usize;
                request.write(RectRequest { region: small_rect([x, y, x1, y1]), flags });
                let done = if way == Way::ToScreen {
                    rows_of([x, y, x1, y1], request.add(1).cast())
                        .for_each(|(theirs, ours, n)| ptr::copy_places(ours, theirs, n));
                    let mut done = SmallRect::default();
                    send(output_op::WRITE_RECT, n, bytes_of(&mut done))?;
                    done
                } else {
                    let room = GuestSlice::new(reply.cast(), size_of::<SmallRect>() + cell * n);
                    send(output_op::READ_RECT, 0, room)?;
                    reply.read()
                };
                let done = sides_of(done);
                first.get_or_insert(done);
                if done[0] > done[2] || done[1] > done[3] {
                    continue;
                }
                if way == Way::FromScreen {
                    rows_of(done, reply.add(1).cast()).for_each(|(theirs, ours, n)| ptr::copy_places(theirs, ours, n));
                }
                union = Some(match union {
                    None => done,
                    Some(u) => [u[0].min(done[0]), u[1].min(done[1]), u[2].max(done[2]), u[3].max(done[3])],
                });
            }
        }
        Ok(union.or(first))
    });
    drop(block);
    if let Some(sides) = clipped? {
        region.write(small_rect(sides));
    }
    Ok(())
}

/// `BOOL ReadConsoleOutputW(HANDLE, PCHAR_INFO, COORD, COORD, PSMALL_RECT)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputW(
    h: Handle,
    cells: GuestPtr<CharInfo>,
    size: Coord,
    from: Coord,
    region: GuestPtr<SmallRect>,
) -> u32 {
    boolean(rect_io(h, Grid { cells, size, from }, region, 0, Way::FromScreen))
}

/// `BOOL ReadConsoleOutputA(...)`: characters through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleOutputA(
    h: Handle,
    cells: GuestPtr<CharInfo>,
    size: Coord,
    from: Coord,
    region: GuestPtr<SmallRect>,
) -> u32 {
    boolean(rect_io(h, Grid { cells, size, from }, region, rf::ANSI, Way::FromScreen))
}

/// `BOOL WriteConsoleOutputW(HANDLE, const CHAR_INFO*, COORD, COORD, PSMALL_RECT)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputW(
    h: Handle,
    cells: GuestPtr<CharInfo>,
    size: Coord,
    from: Coord,
    region: GuestPtr<SmallRect>,
) -> u32 {
    boolean(rect_io(h, Grid { cells, size, from }, region, 0, Way::ToScreen))
}

/// `BOOL WriteConsoleOutputA(...)`: characters through the output code page.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleOutputA(
    h: Handle,
    cells: GuestPtr<CharInfo>,
    size: Coord,
    from: Coord,
    region: GuestPtr<SmallRect>,
) -> u32 {
    boolean(rect_io(h, Grid { cells, size, from }, region, rf::ANSI, Way::ToScreen))
}

/// `ScrollConsoleScreenBufferW`/`A` (D658 item 4): the source moved to the
/// destination, its uncovered cells filled, only cells inside the clip
/// changed.
fn scroll(
    h: Handle,
    source: GuestPtr<SmallRect>,
    clip: GuestPtr<SmallRect>,
    dest: Coord,
    fill: GuestPtr<CharInfo>,
    flags: u32,
) -> u32 {
    let request = ScrollRequest {
        source: source.read(),
        has_clip: (!clip.is_null()).into(),
        clip: if clip.is_null() { SmallRect::default() } else { clip.read() },
        dest,
        fill: fill.read(),
        flags,
    };
    boolean(tell(h, output_op::SCROLL, request))
}

/// `BOOL ScrollConsoleScreenBufferW(HANDLE, const SMALL_RECT*, const SMALL_RECT*, COORD, const CHAR_INFO*)`.
#[unsafe(no_mangle)]
pub extern "system" fn ScrollConsoleScreenBufferW(
    h: Handle,
    source: GuestPtr<SmallRect>,
    clip: GuestPtr<SmallRect>,
    dest: Coord,
    fill: GuestPtr<CharInfo>,
) -> u32 {
    scroll(h, source, clip, dest, fill, 0)
}

/// `BOOL ScrollConsoleScreenBufferA(...)`: the fill through the output
/// code page.
#[unsafe(no_mangle)]
pub extern "system" fn ScrollConsoleScreenBufferA(
    h: Handle,
    source: GuestPtr<SmallRect>,
    clip: GuestPtr<SmallRect>,
    dest: Coord,
    fill: GuestPtr<CharInfo>,
) -> u32 {
    scroll(h, source, clip, dest, fill, rf::ANSI)
}

/// `BOOL SetConsoleTextAttribute(HANDLE, WORD)`: the attribute of later
/// writes (r2 `screen-text-attr`).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleTextAttribute(h: Handle, attribute: u16) -> u32 {
    boolean(tell(h, output_op::SET_TEXT_ATTRIBUTE, u32::from(attribute)))
}

/// `BOOL SetConsoleActiveScreenBuffer(HANDLE)`: the terminal's alternate
/// screen for another buffer, the main screen back for the first (D653
/// item 4).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleActiveScreenBuffer(h: Handle) -> u32 {
    boolean(order(h, output_op::SET_ACTIVE))
}

/// `HANDLE CreateConsoleScreenBuffer(DWORD, DWORD, const SECURITY_ATTRIBUTES*, DWORD, LPVOID)`
/// (D658 item 4): a buffer of the console's size, mode 0x7, cursor 0,0,
/// attribute 0x7. The generic rights are the file rights of a console
/// handle; only `CONSOLE_TEXTMODE_BUFFER` is a buffer (87 for another).
#[unsafe(no_mangle)]
pub extern "system" fn CreateConsoleScreenBuffer(
    access: u32,
    _share: u32,
    security: GuestPtr<SecurityAttributes>,
    flags: u32,
    _data: GuestPtr<c_void>,
) -> Handle {
    use nt_types::file::access as fa;
    const GENERIC: u32 = 0xF000_0000;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const GENERIC_ALL: u32 = 0x1000_0000;
    let mut rights = access & !GENERIC;
    if access & (GENERIC_READ | GENERIC_ALL) != 0 {
        rights |= fa::FILE_GENERIC_READ;
    }
    if access & (GENERIC_WRITE | GENERIC_ALL) != 0 {
        rights |= fa::FILE_GENERIC_WRITE;
    }
    let request = CreateScreenBufferRequest { access: rights, attributes: nt::inherit(security), flags };
    or(answer_to(Handle::NULL, output_op::CREATE_SCREEN_BUFFER, request).map(Handle::from_wide), Handle::INVALID)
}

// ------------------------------------------------------------ input

/// How `ReadConsoleW` begins its line, and what ends it.
#[derive(Clone, Copy, Default)]
struct Line {
    initial: u32,
    wakeup_mask: u32,
}

/// The program's characters at `buf` for `ReadConsoleW`/`A` (D652 item 3): a
/// cooked line or the characters queued, blocking without the NT-layer
/// lock. How many there are.
fn read_line<T: Pod>(h: Handle, buf: GuestPtr<T>, n: u32, flags: u32, line: Line) -> R<u32> {
    let room = GuestSlice::new(buf, (n as usize).min(MAX_TRANSFER as usize / size_of::<T>()));
    if !room.is_empty() && room.is_null() {
        return Err(NOACCESS);
    }
    if line.initial > n {
        return Err(Win32::INVALID_PARAMETER);
    }
    let initial = GuestSlice::new(buf.cast::<u16>(), (line.initial as usize).min(room.len()));
    let mut iosb = IoStatusBlock::default();
    let head = ReadHeader {
        flags,
        initial: initial.len() as u32,
        wakeup_mask: line.wakeup_mask,
        reserved: 0,
        io_status: GuestPtr::of(&mut iosb).addr(), // raw-address: the request has it as a number
    };
    let request = joined(head, initial)?;
    let status = call(h, input_op::READ, whole(&request), bytes(room), GuestPtr::null())?;
    if status.to_raw() == STATUS_READ_ABORTED {
        set_last(OPERATION_ABORTED);
        return Ok(0);
    }
    Ok((iosb.information as usize / size_of::<T>()) as u32)
}

/// `BOOL ReadConsoleW(HANDLE, LPVOID, DWORD, LPDWORD, PCONSOLE_READCONSOLE_CONTROL)`:
/// `control` gives `nInitialChars` and `dwCtrlWakeupMask`, and
/// its `dwControlKeyState` reads back 0 (r1 `read-wakeup-tab
/// ctlstate=0x0`); one whose `nLength` is another structure's is as none, and more characters
/// than there is room for are `ERROR_INVALID_PARAMETER` (run B43). A line Ctrl-C ended is TRUE,
/// nothing read and `ERROR_OPERATION_ABORTED` (r1 `ctrl-read-c 1 995 n=0`).
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleW(
    h: Handle,
    buf: GuestPtr<u16>,
    n: u32,
    read: GuestPtr<u32>,
    control: GuestPtr<ConsoleReadConsoleControl>,
) -> u32 {
    type Control = ConsoleReadConsoleControl;
    let asked = (!control.is_null()).then(|| control.read_once());
    let asked = asked.filter(|asked| asked.length as usize == size_of::<Control>());
    let line = asked
        .map_or(Line::default(), |asked| Line { initial: asked.initial_chars, wakeup_mask: asked.ctrl_wakeup_mask });
    boolean(read_line(h, buf, n, 0, line).map(|got| {
        if !read.is_null() {
            read.write(got);
        }
        if asked.is_some() {
            field!(control, Control.control_key_state).write(0);
        }
    }))
}

/// `BOOL ReadConsoleA(HANDLE, LPVOID, DWORD, LPDWORD, PCONSOLE_READCONSOLE_CONTROL)`:
/// through the input code page; counts are bytes.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleA(
    h: Handle,
    buf: GuestPtr<u8>,
    n: u32,
    read: GuestPtr<u32>,
    _control: GuestPtr<ConsoleReadConsoleControl>,
) -> u32 {
    boolean(read_line(h, buf, n, rf::ANSI, Line::default()).map(|got| {
        if !read.is_null() {
            read.write(got);
        }
    }))
}

/// The records `PeekConsoleInput*`, `ReadConsoleInput*` and their `Ex`
/// forms give (D652 item 4), `flags` from `nt_types::console::read_flag`. A buffer that is
/// nowhere is `ERROR_NOACCESS` before a record is taken out for it (run B43).
fn input_records(h: Handle, buf: GuestPtr<InputRecord>, n: u32, count: GuestPtr<u32>, flags: u32) -> u32 {
    let room = GuestSlice::new(buf, (n as usize).min(MAX_TRANSFER as usize / size_of::<InputRecord>()));
    let go = || {
        if !room.is_empty() {
            nt::writable(buf)?;
        }
        let mut iosb = IoStatusBlock::default();
        let io_status = GuestPtr::of(&mut iosb).addr(); // raw-address: the request has it as a number
        let mut head = InputHeader { flags, reserved: 0, io_status };
        call(h, input_op::READ_INPUT, bytes_of(&mut head), bytes(room), GuestPtr::null())?;
        Ok((iosb.information as usize / size_of::<InputRecord>()) as u32)
    };
    boolean(go().map(|n| count.write(n)))
}

/// `BOOL PeekConsoleInputW(HANDLE, PINPUT_RECORD, DWORD, LPDWORD)`: the
/// records stay queued.
#[unsafe(no_mangle)]
pub extern "system" fn PeekConsoleInputW(
    h: Handle,
    records: GuestPtr<InputRecord>,
    n: u32,
    read: GuestPtr<u32>,
) -> u32 {
    input_records(h, records, n, read, rf::NOREMOVE)
}

/// `BOOL PeekConsoleInputA(...)`: characters through the input code page.
#[unsafe(no_mangle)]
pub extern "system" fn PeekConsoleInputA(
    h: Handle,
    records: GuestPtr<InputRecord>,
    n: u32,
    read: GuestPtr<u32>,
) -> u32 {
    input_records(h, records, n, read, rf::NOREMOVE | rf::ANSI)
}

/// `BOOL ReadConsoleInputW(HANDLE, PINPUT_RECORD, DWORD, LPDWORD)`: waits
/// for one record.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputW(
    h: Handle,
    records: GuestPtr<InputRecord>,
    n: u32,
    read: GuestPtr<u32>,
) -> u32 {
    input_records(h, records, n, read, 0)
}

/// `BOOL ReadConsoleInputA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputA(
    h: Handle,
    records: GuestPtr<InputRecord>,
    n: u32,
    read: GuestPtr<u32>,
) -> u32 {
    input_records(h, records, n, read, rf::ANSI)
}

/// `CONSOLE_READ_NOREMOVE` and `CONSOLE_READ_NOWAIT` as read flags; any
/// other bit is 87.
fn ex_flags(f: u16) -> R<u32> {
    if f & !3 != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let when = |bit: u16, flag: u32| if f & bit != 0 { flag } else { 0 };
    Ok(when(1, rf::NOREMOVE) | when(2, rf::NOWAIT))
}

/// `BOOL ReadConsoleInputExW(HANDLE, PINPUT_RECORD, DWORD, LPDWORD, USHORT)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputExW(
    h: Handle,
    records: GuestPtr<InputRecord>,
    n: u32,
    read: GuestPtr<u32>,
    flags: u16,
) -> u32 {
    ex_flags(flags).map_or_else(|e| boolean(Err(e)), |flags| input_records(h, records, n, read, flags))
}

/// `BOOL ReadConsoleInputExA(...)`.
#[unsafe(no_mangle)]
pub extern "system" fn ReadConsoleInputExA(
    h: Handle,
    records: GuestPtr<InputRecord>,
    n: u32,
    read: GuestPtr<u32>,
    flags: u16,
) -> u32 {
    ex_flags(flags).map_or_else(|e| boolean(Err(e)), |flags| input_records(h, records, n, read, flags | rf::ANSI))
}

/// `BOOL GetNumberOfConsoleInputEvents(HANDLE, LPDWORD)`: the terminal's
/// bytes parsed, then the records counted.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumberOfConsoleInputEvents(h: Handle, count: GuestPtr<u32>) -> u32 {
    boolean(ask(h, input_op::GET_EVENT_COUNT).map(|n| count.write(n)))
}

/// `BOOL FlushConsoleInputBuffer(HANDLE)`.
#[unsafe(no_mangle)]
pub extern "system" fn FlushConsoleInputBuffer(h: Handle) -> u32 {
    boolean(order(h, input_op::FLUSH_INPUT))
}

/// `WriteConsoleInputW`/`A`: the records queued as typed, in calls of at
/// most `MAX_TRANSFER` bytes. How many.
fn write_input(h: Handle, records: GuestSlice<InputRecord>, flags: u32) -> R<u32> {
    let per = (MAX_TRANSFER as usize - size_of::<WriteInputHeader>()) / size_of::<InputRecord>();
    let mut done = 0;
    loop {
        let piece = GuestSlice::new(records.ptr().add(done), (records.len() - done).min(per));
        let request = joined(WriteInputHeader { flags }, piece)?;
        let n = number(h, input_op::WRITE_INPUT, whole(&request), NOTHING)?;
        done += n as usize;
        if done >= records.len() || n == 0 {
            return Ok(done as u32);
        }
    }
}

/// `BOOL WriteConsoleInputW(HANDLE, const INPUT_RECORD*, DWORD, LPDWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleInputW(
    h: Handle,
    records: GuestPtr<InputRecord>,
    n: u32,
    written: GuestPtr<u32>,
) -> u32 {
    boolean(write_input(h, GuestSlice::new(records, n as usize), 0).map(|n| written.write(n)))
}

/// `BOOL WriteConsoleInputA(...)`: characters through the input code page.
#[unsafe(no_mangle)]
pub extern "system" fn WriteConsoleInputA(
    h: Handle,
    records: GuestPtr<InputRecord>,
    n: u32,
    written: GuestPtr<u32>,
) -> u32 {
    boolean(write_input(h, GuestSlice::new(records, n as usize), rf::ANSI).map(|n| written.write(n)))
}

// ------------------------------------------------------------ allocation (D655)

/// `STD_INPUT_HANDLE`, `STD_OUTPUT_HANDLE` and `STD_ERROR_HANDLE`.
const STD_HANDLES: [u32; 3] = [0xFFFF_FFF6, 0xFFFF_FFF5, 0xFFFF_FFF4];

/// Where the process parameters have the three.
fn std_slots() -> impl Iterator<Item = GuestPtr<Handle>> {
    STD_HANDLES.into_iter().flat_map(std_handle)
}

/// The std slots that are NULL now (bit 0 stdin, 1 stdout, 2 stderr).
fn null_std_slots() -> u32 {
    std_slots().enumerate().filter(|(_, slot)| slot.read().is_null()).map(|(i, _)| 1 << i).sum()
}

/// After an `AllocConsole` or `AttachConsole` (D655 item 3, D658 item 5):
/// each slot that was NULL takes the console's new handle, a non-NULL one
/// is kept, stale or not; the connection is marked in `ConsoleHandle`; and
/// `CtrlRoutine` is registered with the new console.
fn attached(reply: &AllocReply) {
    for (slot, handle) in std_slots().zip(reply.handles.map(Handle::from_wide)) {
        if !handle.is_null() && slot.read().is_null() {
            slot.write(handle);
        }
    }
    connection().write(Handle::from_wide(nt_types::console::CONNECTION_MARKER));
    register_ctrl_routine();
}

/// The process parameters' `ConsoleHandle`.
fn connection() -> GuestPtr<Handle> {
    field!(ptr::process_parameters(), RtlUserProcessParameters.console_handle).cast()
}

/// `ALLOC` with `flags`.
fn alloc(flags: u32) -> R<AllocReply> {
    answer_to(Handle::NULL, alloc_op::ALLOC, AllocRequest { flags, null_slots: null_std_slots() })
}

/// `BOOL AllocConsole(void)` (D655 items 2 and 3): a new console, headless
/// unless the user named a terminal command; while attached
/// `ERROR_ACCESS_DENIED` (r1 `alloc-attached` 5).
#[unsafe(no_mangle)]
pub extern "system" fn AllocConsole() -> u32 {
    boolean(alloc(0).map(|reply| attached(&reply)))
}

/// `HRESULT AllocConsoleWithOptions(PALLOC_CONSOLE_OPTIONS allocOptions,
/// PALLOC_CONSOLE_RESULT result)` (D655 item 3): `S_OK` with result 2
/// while attached (`alloc-options-attached`), else a new console, result 1
/// (`alloc-options-nowindow`). `ALLOC_CONSOLE_MODE_NO_WINDOW` (2) is
/// `CREATE_NO_WINDOW`'s console (output mode 0x3, no terminal launched); a
/// mode past 2 is `E_INVALIDARG`. Both pointers are optional.
#[unsafe(no_mangle)]
pub extern "system" fn AllocConsoleWithOptions(options: GuestPtr<u32>, result: GuestPtr<u32>) -> HResult {
    use nt_types::console::{alloc_flag, alloc_result};
    // The structure begins with the mode.
    let mode = if options.is_null() { 0 } else { options.read() };
    if mode > 2 {
        return HResult::INVALID_ARG;
    }
    // Before there is a console that nobody is told of.
    touch_out(result);
    let flags = alloc_flag::OPTIONS | if mode == 2 { alloc_flag::NO_WINDOW } else { 0 };
    match alloc(flags) {
        Ok(reply) => {
            if reply.result == alloc_result::NEW {
                attached(&reply);
            }
            if !result.is_null() {
                result.write(reply.result);
            }
            HResult::OK
        }
        Err(e) => e.into(),
    }
}

/// `BOOL AttachConsole(DWORD dwProcessId)` (D655 item 3):
/// `ATTACH_PARENT_PROCESS` is the creator; while attached 5, an id no
/// process has 87 (r1 `attach-bogus`), a process without a console 6.
#[unsafe(no_mangle)]
pub extern "system" fn AttachConsole(pid: u32) -> u32 {
    let request = AttachRequest { pid, null_slots: null_std_slots() };
    boolean(answer_to(Handle::NULL, alloc_op::ATTACH, request).map(|reply| attached(&reply)))
}

/// `BOOL FreeConsole(void)` (D655 item 3): the process's console handles
/// close, it detaches, and `ConsoleHandle` becomes NULL; the std slots keep
/// their values, which now name nothing (r1 `after-free-std-*`). Without a
/// console it succeeds too (`free-again`, `nocons-free`).
#[unsafe(no_mangle)]
pub extern "system" fn FreeConsole() -> u32 {
    boolean(order(Handle::NULL, alloc_op::FREE).map(|()| connection().write(Handle::NULL)))
}

/// `DWORD GetConsoleProcessList(LPDWORD lpdwProcessList, DWORD
/// dwProcessCount)` (D655 item 3): the attached processes' ids, newest
/// first, and their count; a buffer too small gets nothing and the count
/// needed. 0 with error 6 without a console; a count of 0 is 87.
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleProcessList(list: GuestPtr<u32>, n: u32) -> u32 {
    let room = GuestSlice::new(list, (n as usize).min(MAX_TRANSFER as usize / size_of::<u32>()));
    if room.is_empty() || room.is_null() {
        return or_zero(Err(Win32::INVALID_PARAMETER));
    }
    or_zero(number(Handle::NULL, alloc_op::PROCESS_LIST, NOTHING, bytes(room)))
}

/// `HWND GetConsoleWindow(void)`: NULL for every console (D655 item 2:
/// minwine makes no window, a recorded difference); without a console NULL
/// with error 6 (r1 `nocons-window`).
#[unsafe(no_mangle)]
pub extern "system" fn GetConsoleWindow() -> Hwnd {
    or(code_page(Side::Output).map(|_| Hwnd::NULL), Hwnd::NULL)
}

// ------------------------------------------------------------ pseudoconsoles

guest_common::handle_types! {
    /// An `HPCON`: a number of the NT layer's.
    HPcon;
}

/// An HRESULT for what a pseudoconsole call fails with: a bad argument or
/// handle is `E_INVALIDARG` (D655 item 4).
fn pseudo_error(e: Win32) -> HResult {
    if e == Win32::INVALID_HANDLE { HResult::INVALID_ARG } else { e.into() }
}

fn pseudo_hresult(r: R<()>) -> HResult {
    r.map_or_else(pseudo_error, |()| HResult::OK)
}

/// `HRESULT CreatePseudoConsole(COORD size, HANDLE hInput, HANDLE hOutput,
/// DWORD dwFlags, HPCON *phPC)` (D655 item 4): an owned host PTY relayed
/// to the two pipes. A NULL `phPC`, a size not positive, or a handle that
/// is no pipe or file is `E_INVALIDARG`.
#[unsafe(no_mangle)]
pub extern "system" fn CreatePseudoConsole(
    size: Coord,
    input: Handle,
    output: Handle,
    flags: u32,
    console: GuestPtr<HPcon>,
) -> HResult {
    if console.is_null() {
        return HResult::INVALID_ARG;
    }
    console.write(HPcon::NULL);
    let request = CreatePseudoRequest { size, flags, input: input.wide(), output: output.wide() }; // raw-address: the request has 64 bits for a handle
    match answer_to(Handle::NULL, alloc_op::CREATE_PSEUDO, request).map(HPcon::from_wide) {
        Ok(made) => {
            ptr::give(console, made, || ClosePseudoConsole(made));
            HResult::OK
        }
        Err(e) => pseudo_error(e),
    }
}

/// `HRESULT ResizePseudoConsole(HPCON hPC, COORD size)` (D655 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn ResizePseudoConsole(console: HPcon, size: Coord) -> HResult {
    let request = ResizePseudoRequest { hpcon: console.wide(), size }; // raw-address: the request has 64 bits for a handle
    pseudo_hresult(tell(Handle::NULL, alloc_op::RESIZE_PSEUDO, request))
}

/// The request that names `console` alone.
fn pseudo(console: HPcon) -> ClosePseudoRequest {
    ClosePseudoRequest { hpcon: console.wide() } // raw-address: the request has 64 bits for a handle
}

/// `void ClosePseudoConsole(HPCON hPC)` (D655 item 4): `CTRL_CLOSE_EVENT`
/// to its processes, its output drained (at most 5 s), its PTY closed.
#[unsafe(no_mangle)]
pub extern "system" fn ClosePseudoConsole(console: HPcon) {
    let _ = tell(Handle::NULL, alloc_op::CLOSE_PSEUDO, pseudo(console));
}

/// `HRESULT ReleasePseudoConsole(HPCON hPC)` (D1122): the pseudoconsole
/// closes by itself once the processes attached to it have left; the
/// `HPCON` still needs [`ClosePseudoConsole`]. Another value is
/// `E_INVALIDARG`.
#[unsafe(no_mangle)]
pub extern "system" fn ReleasePseudoConsole(console: HPcon) -> HResult {
    pseudo_hresult(tell(Handle::NULL, alloc_op::RELEASE_PSEUDO, pseudo(console)))
}

// ------------------------------------------------------------ control events (D654)

/// `PHANDLER_ROUTINE`.
type HandlerRoutine = extern "system" fn(u32) -> u32;

/// The registered handlers, the newest first.
static HANDLERS: SpinLock<List<FnPtr<HandlerRoutine>>> = SpinLock::new(List::new());

/// The process parameters' `ConsoleFlags` (D654 item 2),
/// which is changed with atomic operations.
fn console_flags() -> GuestPtr<u32> {
    field!(ptr::process_parameters(), RtlUserProcessParameters.console_flags)
}

const IGNORE_CTRL_C: u32 = RtlUserProcessParameters::CONSOLE_IGNORE_CTRL_C;

/// `BOOL SetConsoleCtrlHandler(PHANDLER_ROUTINE HandlerRoutine, BOOL Add)`
/// (D654 items 1 and 2). NULL sets (`TRUE`) or clears (`FALSE`) bit 0 of
/// the process parameters' `ConsoleFlags`, with or without a console (r1
/// `nocons-ctrl-ignore-*`, `ctrl-params-ignore`). A handler is added last
/// (it runs first), and there may be any number of them (run B43); removing one takes its last
/// registration, and one that is not there is 87 (r1 `remove-again`).
#[unsafe(no_mangle)]
pub extern "system" fn SetConsoleCtrlHandler(handler: FnPtr<HandlerRoutine>, add: u32) -> u32 {
    let set = || {
        if handler.is_null() {
            let flags = console_flags();
            loop {
                let old = flags.load();
                let new = if add != 0 { old | IGNORE_CTRL_C } else { old & !IGNORE_CTRL_C };
                if old == new || flags.compare_exchange(old, new) {
                    return Ok(());
                }
            }
        }
        if add != 0 {
            let node = Node::new(handler)?;
            HANDLERS.with(|all| all.push(node));
            return Ok(());
        }
        // It is freed when the lock is no longer held.
        let gone = HANDLERS.with(|all| all.take(|&one| one == handler));
        gone.map(drop).ok_or(Win32::INVALID_PARAMETER)
    };
    boolean(set())
}

/// The handlers there are now, the newest first: one may remove itself, or another, while they
/// run.
fn handlers() -> R<alloc::vec::Vec<FnPtr<HandlerRoutine>, crate::imports::ProcessHeap>> {
    let mut chain = with_room(16)?;
    loop {
        // Nothing allocates while the lock is held.
        let n = HANDLERS.with(|all| {
            let n = all.iter().count();
            if n <= chain.capacity() {
                chain.extend(all.iter().copied());
            }
            n
        });
        if chain.len() == n {
            return Ok(chain);
        }
        chain = with_room(n)?;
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
    boolean(tell(Handle::NULL, ctrl_op::GENERATE, GenerateRequest { event, group }))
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
extern "system" fn ctrl_routine(event: Param) -> u32 {
    let event = event.wide() as u32;
    if event == ctrl_event::C && console_flags().load() & IGNORE_CTRL_C != 0 {
        return 0;
    }
    let handled = |chain: &[FnPtr<HandlerRoutine>]| {
        chain.iter().filter_map(|handler| handler.get()).any(|handler| handler.call((event,)) != 0)
    };
    if handlers().is_ok_and(|chain| handled(&chain)) {
        return 0;
    }
    crate::process::ExitProcess(NtStatus::CONTROL_C_EXIT.0)
}

/// Register `CtrlRoutine` with the runtime (D654 item 4), at kernelbase's
/// process attach. Without a console the call fails, and no event ever
/// comes.
pub(crate) fn register_ctrl_routine() {
    let routine: extern "system" fn(Param) -> u32 = ctrl_routine;
    let _ = tell(Handle::NULL, ctrl_op::REGISTER_ROUTINE, FnPtr::of(routine).addr()); // raw-address: the request has 64 bits for it
}
