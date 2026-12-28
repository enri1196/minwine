//! `CommandLineToArgvW` (D435) over `shell::argv`'s splitting.

use shell::argv::{self, Count, Sink};

use crate::handle::{HModule, Win32};
use crate::imports::{self as k, HeapBlock, LocalBlock};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::{Text, Unit};

/// The longest module path `GetModuleFileNameW` gives (a long path).
const PATH_UNITS: usize = 32768;

/// Writes the arguments into the block: each string after the pointer array, its
/// pointer in the array.
struct Fill {
    table: GuestSlice<GuestPtr<u16>>,
    strings: GuestSlice<u16>,
    /// How many units are written, and where the current argument starts.
    at: usize,
    start: usize,
    index: usize,
}

impl Sink for Fill {
    fn unit(&mut self, c: u16) {
        self.strings.set(self.at, c);
        self.at += 1;
    }
    fn end(&mut self) {
        self.unit(0);
        self.table.set(self.index, self.strings.ptr().add(self.start));
        self.index += 1;
        self.start = self.at;
    }
}

impl Fill {
    /// A block for the pointers of `count`, a NULL after them, and the strings.
    fn new(count: &Count) -> Option<(LocalBlock, Fill)> {
        let pointers = count.args + 1;
        let block = LocalBlock::new((pointers * size_of::<GuestPtr<u16>>() + 2 * count.units) as u64)?;
        let table = GuestSlice::new(block.ptr(), pointers);
        let strings = GuestSlice::new(table.ptr().add(pointers).cast(), count.units);
        table.set(count.args, GuestPtr::null());
        Some((block, Fill { table, strings, at: 0, start: 0, index: 0 }))
    }
}

/// `argv::split` wants a sink of a known size.
struct To<'a>(&'a mut dyn Sink);

impl Sink for To<'_> {
    fn unit(&mut self, c: u16) {
        self.0.unit(c);
    }
    fn end(&mut self) {
        self.0.end();
    }
}

/// The arguments that `split` makes, the same each time, and how many they are.
fn arguments(split: impl Fn(&mut dyn Sink)) -> Option<(LocalBlock, usize)> {
    let mut count = Count::default();
    split(&mut count);
    let (block, mut fill) = Fill::new(&count)?;
    split(&mut fill);
    Some((block, count.args))
}

/// The process's module path as the only argument (an empty command line).
fn module_path() -> Option<(LocalBlock, usize)> {
    let block = HeapBlock::new(2 * PATH_UNITS as u64)?;
    let n = k::GetModuleFileNameW(HModule::NULL, block.ptr(), PATH_UNITS as u32) as usize;
    let path = GuestSlice::<u16>::new(block.ptr(), n.min(PATH_UNITS));
    arguments(|sink| {
        path.iter().for_each(|c| sink.unit(c));
        sink.end();
    })
}

/// `LPWSTR *CommandLineToArgvW(LPCWSTR lpCmdLine, int *pNumArgs)`: the arguments in
/// one `LocalAlloc` block the caller frees with `LocalFree`, `argv[argc]` NULL. An
/// empty line gives the module's path. A NULL `pNumArgs` is
/// `ERROR_INVALID_PARAMETER` and NULL, and no line faults (run C37).
///
/// The line is copied: it is gone through twice, and another thread may write to it.
#[unsafe(no_mangle)]
pub extern "system" fn CommandLineToArgvW(line: GuestPtr<u16>, num: GuestPtr<i32>) -> GuestPtr<GuestPtr<u16>> {
    if num.is_null() {
        k::SetLastError(Win32::INVALID_PARAMETER);
        return GuestPtr::null();
    }
    let line = u16::measure(line);
    num.probe_write();
    let made = if line.is_empty() {
        module_path()
    } else {
        u16::copied(line).and_then(|line: Text| {
            let line = GuestSlice::new(line.ptr(), line.units().len() + 1);
            arguments(|sink| argv::split(|i| line.get(i), &mut To(sink)))
        })
    };
    let Some((block, args)) = made else {
        k::SetLastError(Win32::NOT_ENOUGH_MEMORY);
        return GuestPtr::null();
    };
    let argv = block.into_ptr();
    ptr::give(num, args as i32, || drop(LocalBlock::from_ptr(argv)));
    argv
}
