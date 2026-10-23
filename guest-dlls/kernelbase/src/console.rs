//! The console functions. There is no console object (D57): the process
//! is like a Windows process started without one, and every call fails as
//! it does there and under the oracle, with `ERROR_INVALID_HANDLE` for
//! calls on a handle and `ERROR_INVALID_ACCESS` for the console's own
//! state (code pages, title). `SetConsoleCtrlHandler` keeps a working
//! handler list (no event ever arrives). Std handles stay redirected files
//! and pipes, so programs fall back to `WriteFile`.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::ptr::write_u64;

use crate::base::{self, FALSE, INVALID_HANDLE_VALUE, TRUE, err, fail};

/// Define console functions that fail with `$e`, returning `$r`.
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
    fn GetConsoleMode(h: u64, mode: u64) -> u32;
    fn SetConsoleMode(h: u64, mode: u32) -> u32;
    fn WriteConsoleW(h: u64, b: u64, n: u32, w: u64, r: u64) -> u32;
    fn WriteConsoleA(h: u64, b: u64, n: u32, w: u64, r: u64) -> u32;
    fn ReadConsoleW(h: u64, b: u64, n: u32, r: u64, c: u64) -> u32;
    fn ReadConsoleA(h: u64, b: u64, n: u32, r: u64, c: u64) -> u32;
    fn GetConsoleScreenBufferInfo(h: u64, i: u64) -> u32;
    fn GetConsoleScreenBufferInfoEx(h: u64, i: u64) -> u32;
    fn SetConsoleScreenBufferInfoEx(h: u64, i: u64) -> u32;
    fn SetConsoleTextAttribute(h: u64, a: u16) -> u32;
    fn GetNumberOfConsoleInputEvents(h: u64, n: u64) -> u32;
    fn FlushConsoleInputBuffer(h: u64) -> u32;
    fn PeekConsoleInputW(h: u64, b: u64, n: u32, r: u64) -> u32;
    fn PeekConsoleInputA(h: u64, b: u64, n: u32, r: u64) -> u32;
    fn ReadConsoleInputW(h: u64, b: u64, n: u32, r: u64) -> u32;
    fn ReadConsoleInputA(h: u64, b: u64, n: u32, r: u64) -> u32;
    fn ReadConsoleInputExW(h: u64, b: u64, n: u32, r: u64, f: u16) -> u32;
    fn ReadConsoleInputExA(h: u64, b: u64, n: u32, r: u64, f: u16) -> u32;
    fn WriteConsoleInputW(h: u64, b: u64, n: u32, w: u64) -> u32;
    fn WriteConsoleInputA(h: u64, b: u64, n: u32, w: u64) -> u32;
    fn GetConsoleCursorInfo(h: u64, i: u64) -> u32;
    fn SetConsoleCursorInfo(h: u64, i: u64) -> u32;
    fn SetConsoleCursorPosition(h: u64, c: u32) -> u32;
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
    fn SetConsoleWindowInfo(h: u64, a: u32, r: u64) -> u32;
    fn SetConsoleScreenBufferSize(h: u64, s: u32) -> u32;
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
    fn GetConsoleOriginalTitleW(b: u64, n: u32) -> u32;
    fn GetConsoleOriginalTitleA(b: u64, n: u32) -> u32;
    fn GetLargestConsoleWindowSize(h: u64) -> u32;
    fn GetConsoleWindow() -> u64;
    fn GetConsoleFontSize(h: u64, f: u32) -> u32;
}

no_console! { err::INVALID_ACCESS, 0 =>
    fn GetConsoleCP() -> u32;
    fn GetConsoleOutputCP() -> u32;
    fn SetConsoleCP(cp: u32) -> u32;
    fn SetConsoleOutputCP(cp: u32) -> u32;
    fn GetConsoleTitleW(b: u64, n: u32) -> u32;
    fn GetConsoleTitleA(b: u64, n: u32) -> u32;
    fn SetConsoleTitleW(t: u64) -> u32;
    fn SetConsoleTitleA(t: u64) -> u32;
    fn GenerateConsoleCtrlEvent(e: u32, g: u32) -> u32;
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
