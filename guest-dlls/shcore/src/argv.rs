//! `CommandLineToArgvW` (D435) over `shell::argv`'s splitting.

use nt_types::Ptr;
use shell::argv::{self, Count, Sink};

use crate::imports::{self as k, LocalBlock};
use crate::ptr::{self, GuestPtr};

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
/// The longest module path `GetModuleFileNameW` gives (a long path).
const PATH_UNITS: u32 = 32768;

/// Writes the arguments into the block: each string after the pointer
/// array, its pointer in the array.
struct Fill {
    table: GuestPtr<Ptr>,
    at: GuestPtr<u16>,
    start: GuestPtr<u16>,
    index: usize,
}

impl Sink for Fill {
    fn unit(&mut self, c: u16) {
        self.at.write(c);
        self.at = self.at.add(1);
    }
    fn end(&mut self) {
        self.at.write(0);
        self.at = self.at.add(1);
        self.table.add(self.index).write(nt_types::narrow(self.start.addr()));
        self.index += 1;
        self.start = self.at;
    }
}

/// A fixed `LocalAlloc` block of `size` bytes; `None` when it cannot be
/// had (the error set).
fn local(size: u64) -> Option<LocalBlock> {
    let b = LocalBlock::new(size);
    if b.is_none() {
        k::SetLastError(ERROR_NOT_ENOUGH_MEMORY);
    }
    b
}

/// The block for `count`: the `args + 1` pointers (the last NULL), then
/// the strings.
fn block(count: &Count) -> Option<LocalBlock> {
    local(ptr::PTR_BYTES * (count.args as u64 + 1) + 2 * count.units as u64)
}

/// The process's module path as the only argument (an empty command line).
fn module_path(num: u64) -> u64 {
    let Some(tmp) = local(2 * u64::from(PATH_UNITS)) else { return 0 };
    let n = k::GetModuleFileNameW(0, tmp.addr(), PATH_UNITS) as usize;
    let Some(b) = block(&Count { args: 1, units: n + 1 }) else { return 0 };
    // `argv[0]` and the NULL, then the string.
    let table = GuestPtr::<Ptr>::new(b.addr());
    let s = table.add(2).cast::<u16>();
    ptr::copy(s.addr(), tmp.addr(), 2 * n as u64);
    s.add(n).write(0);
    table.write(nt_types::narrow(s.addr()));
    table.add(1).write(0);
    ptr::write_u32(num, 1);
    // The caller's, for `LocalFree`.
    b.into_raw()
}

/// `LPWSTR *CommandLineToArgvW(LPCWSTR lpCmdLine, int *pNumArgs)`: the
/// arguments in one `LocalAlloc` block the caller frees with `LocalFree`,
/// `argv[argc]` NULL. An empty line gives the module's path. A NULL
/// `pNumArgs` is ERROR_INVALID_PARAMETER and NULL.
#[unsafe(no_mangle)]
pub extern "system" fn CommandLineToArgvW(line: Ptr, num: Ptr) -> u64 {
    let line = nt_types::wide(line);
    let num = nt_types::wide(num);
    if num == 0 {
        k::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let line = GuestPtr::<u16>::new(line);
    let at = |i: usize| line.add(i).read();
    if at(0) == 0 {
        return module_path(num);
    }
    let mut count = Count::default();
    argv::split(at, &mut count);
    let Some(block) = block(&count) else { return 0 };
    let table = GuestPtr::<Ptr>::new(block.addr());
    let strings = table.add(count.args + 1).cast::<u16>();
    let mut fill = Fill { table, at: strings, start: strings, index: 0 };
    argv::split(at, &mut fill);
    table.add(count.args).write(0);
    ptr::write_u32(num, count.args as u32);
    // The caller's, for `LocalFree`.
    block.into_raw()
}
