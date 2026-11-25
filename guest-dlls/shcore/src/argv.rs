//! `CommandLineToArgvW` (D435) over `shell::argv`'s splitting.

use shell::argv::{self, Count, Sink};

use crate::imports as k;
use crate::ptr;

const LMEM_FIXED: u32 = 0;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
/// The longest module path `GetModuleFileNameW` gives (a long path).
const PATH_UNITS: u32 = 32768;

/// Writes the arguments into the block: each string after the pointer
/// array, its pointer in the array.
struct Fill {
    table: u64,
    at: u64,
    start: u64,
    index: u64,
}

impl Sink for Fill {
    fn unit(&mut self, c: u16) {
        ptr::write_u16(self.at, c);
        self.at += 2;
    }
    fn end(&mut self) {
        ptr::write_u16(self.at, 0);
        self.at += 2;
        ptr::write_u64(self.table + 8 * self.index, self.start);
        self.index += 1;
        self.start = self.at;
    }
}

/// One `LocalAlloc` block: the `args + 1` pointers (the last NULL), then
/// the strings; 0 when it cannot be had (the error set).
fn block(count: &Count) -> u64 {
    let size = 8 * (count.args as u64 + 1) + 2 * count.units as u64;
    let b = k::LocalAlloc(LMEM_FIXED, size);
    if b == 0 {
        k::SetLastError(ERROR_NOT_ENOUGH_MEMORY);
    }
    b
}

/// The process's module path as the only argument (an empty command line).
fn module_path(num: u64) -> u64 {
    let tmp = k::LocalAlloc(LMEM_FIXED, 2 * u64::from(PATH_UNITS));
    if tmp == 0 {
        k::SetLastError(ERROR_NOT_ENOUGH_MEMORY);
        return 0;
    }
    let n = k::GetModuleFileNameW(0, tmp, PATH_UNITS) as usize;
    let b = block(&Count { args: 1, units: n + 1 });
    if b != 0 {
        let s = b + 16;
        ptr::copy(s, tmp, 2 * n as u64);
        ptr::write_u16(s + 2 * n as u64, 0);
        ptr::write_u64(b, s);
        ptr::write_u64(b + 8, 0);
        ptr::write_u32(num, 1);
    }
    k::LocalFree(tmp);
    b
}

/// `LPWSTR *CommandLineToArgvW(LPCWSTR lpCmdLine, int *pNumArgs)`: the
/// arguments in one `LocalAlloc` block the caller frees with `LocalFree`,
/// `argv[argc]` NULL. An empty line gives the module's path. A NULL
/// `pNumArgs` is ERROR_INVALID_PARAMETER and NULL.
#[unsafe(no_mangle)]
pub extern "system" fn CommandLineToArgvW(line: u64, num: u64) -> u64 {
    if num == 0 {
        k::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let at = |i: usize| ptr::read_u16(line + 2 * i as u64);
    if at(0) == 0 {
        return module_path(num);
    }
    let mut count = Count::default();
    argv::split(at, &mut count);
    let b = block(&count);
    if b == 0 {
        return 0;
    }
    let strings = b + 8 * (count.args as u64 + 1);
    let mut fill = Fill { table: b, at: strings, start: strings, index: 0 };
    argv::split(at, &mut fill);
    ptr::write_u64(b + 8 * count.args as u64, 0);
    ptr::write_u32(num, count.args as u32);
    b
}
