//! argv and the environment (D104, D181, D182, D211, D883), for the calling
//! runtime (D1329): its own tables, in blocks of its heap, over the process's
//! command line and the environment the OS keeps.
//!
//! The tables are read and changed with the runtime's environment lock held
//! (D1461). `getenv` gives a pointer into them all the same, which a later
//! change of the variable frees: the program has to see to that (Learn,
//! "getenv").

use alloc::vec::Vec;

use crt::argv::{self, ArgSink};
use guest_common::atomic::Atomic;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::abi::Win32FindDataW;

use crate::block::Block;
use crate::errno::{self, EINVAL, ENOMEM, ERANGE};
use crate::findfile::Search;
use crate::imports::{
    FreeEnvironmentStringsW, GetCommandLineA, GetCommandLineW, GetEnvironmentStringsW, GetLastError,
    GetModuleFileNameW, ProcessHeap, SetEnvironmentVariableA, SetEnvironmentVariableW,
};
use crate::locale::file_codepage_in;
use crate::lock::{hold, holding};
use crate::names::{CP_ACP, narrow_text, widen_text};
use crate::runtime::Runtime;
use crate::unit::{Unit, answer, copy_units};
use crate::{Crt, invalid};

/// A NULL-terminated table of strings: `argv`, `_environ`.
pub type Table<U> = GuestPtr<GuestPtr<U>>;

/// The variable that holds a table: `_environ`, `_wenviron`, `__argv`.
pub type TableSlot<U> = Atomic<Table<U>>;

/// A runtime's environment: the program's variables, and the tables they held
/// first, which `main` was given. Those tables and their strings stay when
/// `_putenv` puts others in their place.
#[derive(Clone, Copy)]
pub struct Environment {
    pub narrow: &'static TableSlot<u8>,
    pub wide: &'static TableSlot<u16>,
    pub first: &'static FirstTables,
}

pub struct FirstTables {
    pub narrow: TableSlot<u8>,
    pub wide: TableSlot<u16>,
}

impl FirstTables {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> FirstTables {
        FirstTables { narrow: Atomic::zero(), wide: Atomic::zero() }
    }
}

/// What differs between the narrow and the wide environment.
pub trait EnvUnit: Unit {
    type Other: EnvUnit;
    /// The variable of this width, and the first table it held.
    fn slots(tables: &Environment) -> (&'static TableSlot<Self>, &'static TableSlot<Self>);
    /// The process's command line.
    fn command_line() -> GuestPtr<Self>;
    /// `SetEnvironmentVariable`: NULL removes the variable.
    fn set_os(name: GuestPtr<Self>, value: GuestPtr<Self>) -> u32;
    /// `text` in the ANSI code page and in UTF-16.
    fn to_other<S: Crt>(st: S, text: GuestPtr<Self>) -> Option<Block<S, Self::Other>>;
    /// The UTF-16 text `text` in this width.
    fn from_wide<S: Crt>(st: S, text: GuestPtr<u16>) -> Option<Block<S, Self>>;
    /// A copy of `text` in UTF-16, a narrow one in the code page `cp`.
    fn to_wide<S: Crt>(st: S, cp: u32, text: GuestPtr<Self>) -> Option<Block<S, u16>>;
}

impl EnvUnit for u8 {
    type Other = u16;

    fn slots(tables: &Environment) -> (&'static TableSlot<u8>, &'static TableSlot<u8>) {
        (tables.narrow, &tables.first.narrow)
    }

    fn command_line() -> GuestPtr<u8> {
        GetCommandLineA()
    }

    fn set_os(name: GuestPtr<u8>, value: GuestPtr<u8>) -> u32 {
        SetEnvironmentVariableA(name, value)
    }

    fn to_other<S: Crt>(st: S, text: GuestPtr<u8>) -> Option<Block<S, u16>> {
        widen_text(st, CP_ACP, text)
    }

    fn from_wide<S: Crt>(st: S, text: GuestPtr<u16>) -> Option<Block<S, u8>> {
        narrow_text(st, CP_ACP, text)
    }

    fn to_wide<S: Crt>(st: S, cp: u32, text: GuestPtr<u8>) -> Option<Block<S, u16>> {
        widen_text(st, cp, text)
    }
}

impl EnvUnit for u16 {
    type Other = u8;

    fn slots(tables: &Environment) -> (&'static TableSlot<u16>, &'static TableSlot<u16>) {
        (tables.wide, &tables.first.wide)
    }

    fn command_line() -> GuestPtr<u16> {
        GetCommandLineW()
    }

    fn set_os(name: GuestPtr<u16>, value: GuestPtr<u16>) -> u32 {
        SetEnvironmentVariableW(name, value)
    }

    fn to_other<S: Crt>(st: S, text: GuestPtr<u16>) -> Option<Block<S, u8>> {
        narrow_text(st, CP_ACP, text)
    }

    fn from_wide<S: Crt>(st: S, text: GuestPtr<u16>) -> Option<Block<S, u16>> {
        own_text(st, text)
    }

    fn to_wide<S: Crt>(st: S, _: u32, text: GuestPtr<u16>) -> Option<Block<S, u16>> {
        own_text(st, text)
    }
}

/// A copy of the string `s`, which the program may change meanwhile: what
/// follows works on the copy, whose length is its own.
pub fn own_text<S: Crt, U: Unit>(st: S, s: GuestPtr<U>) -> Option<Block<S, U>> {
    let n = U::length(s);
    let copy = Block::new(st, n + 1)?;
    copy_units(copy.ptr(), s, n);
    copy.ptr().add(n).write(U::NUL);
    Some(copy)
}

/// The strings of the table `table`; none for NULL.
pub(crate) fn entries<U>(table: Table<U>) -> impl Iterator<Item = GuestPtr<U>> {
    let slots = (0..).map(move |k| table.add(k).read());
    slots.take(if table.is_null() { 0 } else { usize::MAX }).take_while(|s| !s.is_null())
}

// ------------------------------------------------------------------ argv

/// An argument table and its strings in one block, which goes with it.
pub struct Argv<S: Crt, U> {
    /// The pointers and their NULL, then the text.
    block: Block<S, GuestPtr<U>>,
    count: usize,
}

impl<S: Crt, U: Unit> Argv<S, U> {
    /// Room for `count` arguments of `units` units in all, their ends included,
    /// and where the text goes.
    fn new(st: S, count: usize, units: usize) -> Option<(Argv<S, U>, GuestPtr<U>)> {
        let slots = count + 1 + (units * size_of::<U>()).div_ceil(size_of::<GuestPtr<U>>());
        let block = Block::new(st, slots)?;
        let table: Table<U> = block.ptr();
        table.add(count).write(GuestPtr::null());
        Some((Argv { block, count }, table.add(count + 1).cast()))
    }

    pub fn count(&self) -> usize {
        self.count
    }

    /// The table for the program, which the runtime's `free` takes.
    pub fn into_raw(self) -> Table<U> {
        self.block.into_raw()
    }
}

#[derive(Default)]
struct Count {
    args: usize,
    units: usize,
}

impl ArgSink for Count {
    fn unit(&mut self, _c: u32) {
        self.units += 1;
    }
    fn end(&mut self) {
        self.args += 1;
        self.units += 1;
    }
}

struct Fill<U> {
    /// The next argument's place in the table.
    slot: Table<U>,
    start: GuestPtr<U>,
    end: GuestPtr<U>,
}

impl<U: Unit> ArgSink for Fill<U> {
    fn unit(&mut self, c: u32) {
        self.end.write(U::of(c as u16));
        self.end = self.end.add(1);
    }
    fn end(&mut self) {
        self.unit(0);
        self.slot.write(self.start);
        self.slot = self.slot.add(1);
        self.start = self.end;
    }
}

/// The process's command line split into arguments. An allocation failure is
/// `ENOMEM` in `st` (D154).
pub fn build_argv<S: Runtime, U: EnvUnit>(st: S) -> Option<Argv<S, U>> {
    // `_acmdln` and `_wcmdln` point to the line itself, which the program may
    // write.
    let line = own_text(st, U::command_line())?;
    let at = |i: usize| u32::from(line.ptr().add(i).read().code());
    let mut count = Count::default();
    argv::split(at, &mut count);
    let (argv, text) = Argv::new(st, count.args, count.units)?;
    argv::split(at, &mut Fill { slot: argv.block.ptr(), start: text, end: text });
    Some(argv)
}

fn has_wildcard<U: Unit>(s: GuestPtr<U>) -> bool {
    GuestSlice::new(s, U::length(s)).iter().any(|c| matches!(c.code(), 0x2a | 0x3f))
}

/// Case-insensitive (ASCII) order of two strings, for sorting matches.
fn less<U: Unit>(a: &[U], b: &[U]) -> bool {
    let lower = |c: &U| match c.code() {
        c @ 0x41..=0x5a => c + 0x20,
        c => c,
    };
    a.iter().map(lower).lt(b.iter().map(lower))
}

/// Text of ours on the process heap, without a NUL.
type Text<U> = Vec<U, ProcessHeap>;

/// `v` behind the others, or `None` with `ENOMEM` in `st`.
fn push<T>(st: impl Crt, list: &mut Vec<T, ProcessHeap>, at: usize, v: T) -> Option<()> {
    if list.try_reserve(1).is_err() {
        errno::set_in(st, ENOMEM);
        return None;
    }
    list.insert(at, v);
    Some(())
}

/// The files matching the wildcard argument `arg`, each with the pattern's
/// directory part, sorted. A narrow pattern is widened with the file code page
/// of the calling state's locale (D888, D890).
fn matches<U: EnvUnit>(st: impl Runtime, arg: GuestPtr<U>) -> Option<Vec<Text<U>, ProcessHeap>> {
    let mut found = Vec::new_in(ProcessHeap::new());
    let pattern = U::to_wide(st, file_codepage_in(st), arg)?;
    let units = GuestSlice::new(pattern.ptr(), u16::length(pattern.ptr()));
    let prefix = (0..units.len()).rev().find(|&i| matches!(units.get(i), 0x5c | 0x2f | 0x3a)).map_or(0, |i| i + 1);
    let mut data = Win32FindDataW::default();
    let Some(search) = Search::first(pattern.ptr(), &mut data) else { return Some(found) };
    loop {
        let name = field!(GuestPtr::of(&mut data), Win32FindDataW.file_name).cast();
        let len = u16::length(name);
        let dots = GuestSlice::new(name, len).iter().all(|c| c == 0x2e);
        if !(dots && matches!(len, 1 | 2)) {
            // The pattern's directory, then the name.
            let wide = Block::new(st, prefix + len + 1)?;
            copy_units(wide.ptr(), pattern.ptr(), prefix);
            copy_units(wide.ptr().add(prefix), name, len + 1);
            let own = U::from_wide(st, wide.ptr())?;
            let text = GuestSlice::new(own.ptr(), U::length(own.ptr()));
            let Some(text) = guest_common::to_vec_in!(text, ProcessHeap::new()) else {
                errno::set_in(st, ENOMEM);
                return None;
            };
            let at = found.partition_point(|other: &Text<U>| !less(&text, other));
            push(st, &mut found, at, text)?;
        }
        if !search.next(&mut data) {
            return Some(found);
        }
    }
}

/// An argument of an expanded table.
enum Arg<U> {
    /// As the command line has it.
    Given(GuestPtr<U>),
    Found(Text<U>),
}

/// `_crt_argv_expanded_arguments`: each argument after the program name
/// with `*` or `?` becomes the files it matches (sorted, with its
/// directory part), or stays as it is if none match ("Expanding wildcard
/// arguments", Microsoft Learn).
pub fn expand<S: Runtime, U: EnvUnit>(st: S, argv: Argv<S, U>) -> Option<Argv<S, U>> {
    let given = argv.block.ptr();
    if !entries(given).skip(1).any(has_wildcard) {
        return Some(argv);
    }
    let mut args = Vec::new_in(ProcessHeap::new());
    for (i, arg) in entries(given).enumerate() {
        let found = if i > 0 && has_wildcard(arg) { matches(st, arg)? } else { Vec::new_in(ProcessHeap::new()) };
        if found.is_empty() {
            let end = args.len();
            push(st, &mut args, end, Arg::Given(arg))?;
        }
        for file in found {
            let end = args.len();
            push(st, &mut args, end, Arg::Found(file))?;
        }
    }
    let length = |arg: &Arg<U>| match arg {
        Arg::Given(s) => U::length(*s),
        Arg::Found(s) => s.len(),
    };
    let units = args.iter().map(|arg| length(arg) + 1).sum();
    let (expanded, mut text) = Argv::new(st, args.len(), units)?;
    for (i, arg) in args.iter().enumerate() {
        let (n, from) = match arg {
            Arg::Given(s) => (U::length(*s), *s),
            Arg::Found(s) => (s.len(), ptr::start_of(s)),
        };
        copy_units(text, from, n);
        text.add(n).write(U::NUL);
        expanded.block.ptr().add(i).write(text);
        text = text.add(n + 1);
    }
    Some(expanded)
}

/// The executable's path.
pub fn module_path<S: Runtime>(st: S) -> Option<Block<S, u16>> {
    let mut size = 260;
    loop {
        let path = Block::zeroed(st, size as usize)?;
        let n = GetModuleFileNameW(guest_common::handle::HModule::NULL, path.ptr(), size);
        if n == 0 {
            return None;
        }
        if n < size {
            return Some(path);
        }
        if size >= 32768 {
            return None;
        }
        size *= 4;
    }
}

/// Put `value` in `slot` unless another thread did first; the slot's value.
pub fn publish_path<S: Crt, U>(slot: &Atomic<GuestPtr<U>>, value: Block<S, U>) -> GuestPtr<U> {
    match slot.compare_exchange(GuestPtr::null(), value.ptr()) {
        Ok(()) => value.into_raw(),
        Err(other) => other,
    }
}

// ----------------------------------------------------------- environment

/// `GetEnvironmentStringsW`'s copy of the process's environment.
pub struct OsStrings(GuestPtr<u16>);

impl OsStrings {
    pub fn get() -> Option<OsStrings> {
        let block = GetEnvironmentStringsW();
        (!block.is_null()).then(|| OsStrings(block))
    }

    pub fn ptr(&self) -> GuestPtr<u16> {
        self.0
    }
}

impl Drop for OsStrings {
    fn drop(&mut self) {
        FreeEnvironmentStringsW(self.0);
    }
}

/// The strings of an environment block.
pub fn block_strings(block: GuestPtr<u16>) -> impl Iterator<Item = GuestPtr<u16>> {
    let mut next = block;
    core::iter::from_fn(move || {
        let s = next;
        let n = u16::length(s);
        next = s.add(n + 1);
        (n != 0).then_some(s)
    })
}

/// Whether `s` is one of the `=C:=C:\dir` entries, the current directory of a
/// drive.
pub fn is_drive(s: GuestPtr<u16>) -> bool {
    s.read() == u16::from(b'=')
}

/// A table under construction: its strings go with it.
pub struct NewTable<S: Crt, U>(Block<S, GuestPtr<U>>);

impl<S: Crt, U> NewTable<S, U> {
    /// The table for the slot of its width, which has none yet, and the first
    /// one there. The caller holds the environment's lock.
    pub fn publish(self, tables: &Environment) -> Table<U>
    where
        U: EnvUnit,
    {
        let table = self.0.ptr();
        core::mem::forget(self);
        let (slot, first) = U::slots(tables);
        slot.store(table);
        let _ = first.compare_exchange(GuestPtr::null(), table);
        table
    }
}

impl<S: Crt, U> Drop for NewTable<S, U> {
    fn drop(&mut self) {
        // The strings, then the table itself (the field).
        entries(self.0.ptr()).for_each(|s| self.0.runtime().free(s.cast()));
    }
}

/// The variables of an environment block, without the drives' directories, as a
/// table of separate strings.
pub fn build_environment<S: Runtime, U: EnvUnit>(st: S, block: GuestPtr<u16>) -> Option<NewTable<S, U>> {
    let variables = || block_strings(block).filter(|&s| !is_drive(s));
    let table = NewTable(Block::zeroed(st, variables().count() + 1)?);
    for (i, s) in variables().enumerate() {
        table.0.ptr().add(i).write(U::from_wide(st, s)?.into_raw());
    }
    Some(table)
}

/// Make `st`'s table of the width from the process's environment if there is
/// none; whether there is one now. The caller holds the lock.
pub fn make_from_os<U: EnvUnit>(st: impl Runtime) -> bool {
    let tables = st.environment();
    if !U::slots(&tables).0.load().is_null() {
        return true;
    }
    let Some(os) = OsStrings::get() else { return false };
    let Some(table) = build_environment::<_, U>(st, os.ptr()) else { return false };
    table.publish(&tables);
    true
}

/// Free a table or a string of it that a change replaced, unless `main` was
/// given it.
fn forget(st: impl Runtime, block: GuestPtr<u8>) {
    fn given<U>(first: &TableSlot<U>, block: GuestPtr<u8>) -> bool {
        let table = first.load();
        table.cast() == block || entries(table).any(|s| s.cast() == block)
    }
    let first = st.environment().first;
    if !block.is_null() && !given(&first.narrow, block) && !given(&first.wide, block) {
        st.free(block);
    }
}

/// The entry of `table` for the variable whose name has `len` units, `name(i)`
/// each, compared without ASCII case.
fn find<U: Unit>(table: Table<U>, len: usize, name: impl Fn(usize) -> u16) -> Option<GuestPtr<U>> {
    let upper = |c: u16| if (0x61..=0x7a).contains(&c) { c - 32 } else { c };
    entries(table).find(|entry| {
        (0..len).all(|i| upper(entry.add(i).read().code()) == upper(name(i)))
            && entry.add(len).read() == U::of(b'='.into())
    })
}

const SHORT: usize = 40;

/// A variable's name as a program gave it, read before the lock is held: what is the
/// program's may be gone the next moment, and a fault then would leave the lock.
struct Key<'a, S: Crt, U> {
    len: usize,
    short: &'a [U; SHORT],
    long: Option<Block<S, U>>,
}

impl<'a, S: Crt, U: Unit> Key<'a, S, U> {
    /// `None` with `ENOMEM` for a long name when there is no memory. A short name
    /// stays where it is written first: moving it at once cost `getenv` 9 ns.
    fn new(st: S, name: GuestPtr<U>, short: &'a mut [U; SHORT]) -> Option<Self> {
        for len in 0..SHORT {
            let unit = name.add(len).read();
            if unit == U::NUL {
                return Some(Key { len, short, long: None });
            }
            short[len] = unit;
        }
        let long = own_text(st, name)?;
        Some(Key { len: U::length(long.ptr()), short, long: Some(long) })
    }

    /// The value of the variable in `table`.
    fn value(&self, table: Table<U>) -> Option<GuestPtr<U>> {
        let name = self.long.as_ref().map_or(ptr::start_of(self.short), |long| long.ptr());
        find(table, self.len, |i| name.add(i).read().code()).map(|entry| entry.add(self.len + 1))
    }
}

/// `st`'s table of the width, made on first use; NULL if it cannot be made. The
/// caller holds the lock.
fn table_held<U: EnvUnit>(st: impl Runtime) -> Table<U> {
    st.make_environment::<U>();
    U::slots(&st.environment()).0.load()
}

/// The environment table of a width (D676 items 2 and 3), made on first use;
/// NULL if it cannot be made.
pub fn table_of<U: EnvUnit>(st: impl Runtime) -> Table<U> {
    let _held = hold(st.environment_lock());
    table_held(st)
}

/// `getenv` and `_wgetenv` in `st`'s table of the width (D888: the OS state
/// reads its own, r1 `env-after-app-putenv`, `env-after-os-putenv`).
pub fn getenv_in<U: EnvUnit>(st: impl Runtime, name: GuestPtr<U>) -> GuestPtr<U> {
    if name.is_null() {
        return invalid::fail_in(st, name);
    }
    let mut short = [U::NUL; SHORT];
    let Some(name) = Key::new(st, name, &mut short) else { return GuestPtr::null() };
    holding(st.environment_lock(), || name.value(table_held(st))).unwrap_or(GuestPtr::null())
}

/// Run `f` on the value of the ASCII `name`, `None` when it is not defined,
/// which stays as it is until `f` returns.
pub fn with_value<U: EnvUnit, T>(st: impl Runtime, name: &[u8], f: impl FnOnce(Option<GuestPtr<U>>) -> T) -> T {
    holding(st.environment_lock(), || {
        let entry = find(table_held::<U>(st), name.len(), |i| name[i].into());
        f(entry.map(|entry| entry.add(name.len() + 1)))
    })
}

/// There was no memory; `ENOMEM` is set.
#[derive(Clone, Copy, Debug)]
pub struct NoMemory;

/// A copy of the value of `name`, `None` when it is not defined.
pub fn value_copy<S: Runtime, U: EnvUnit>(st: S, name: GuestPtr<U>) -> Result<Option<Block<S, U>>, NoMemory> {
    let mut short = [U::NUL; SHORT];
    let name = Key::new(st, name, &mut short).ok_or(NoMemory)?;
    holding(st.environment_lock(), || match name.value(table_held(st)) {
        Some(value) => own_text(st, value).map(Some).ok_or(NoMemory),
        None => Ok(None),
    })
}

/// `getenv_s` and `_wgetenv_s`: `ERANGE` for a buffer too small, without setting
/// `errno` (native runs 52106714478 for msvcrt's wide form, D1418, and C4 for
/// both runtimes, D1461). A buffer without a size, or a size without one, is an invalid
/// parameter, and `required` then 0; a NULL name is only one that is not found (C16).
pub fn getenv_s_in<U: EnvUnit>(
    st: impl Runtime,
    required: GuestPtr<usize>,
    buffer: GuestPtr<U>,
    size: usize,
    name: GuestPtr<U>,
) -> i32 {
    if required.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    required.write(0);
    if buffer.is_null() != (size == 0) {
        return invalid::fail_in(st, EINVAL);
    }
    if size > 0 {
        buffer.write(U::NUL);
    }
    if name.is_null() {
        return 0;
    }
    let value = match value_copy(st, name) {
        Ok(Some(value)) => value,
        Ok(None) => return 0,
        Err(NoMemory) => return ENOMEM,
    };
    let need = U::length(value.ptr()) + 1;
    required.write(need);
    if buffer.is_null() {
        return 0;
    }
    if size < need {
        return ERANGE;
    }
    copy_units(buffer, value.ptr(), need);
    0
}

/// `_dupenv_s` and `_wdupenv_s` (M10, D780): the value copied into a
/// `malloc` block the caller frees, and its length in elements with the
/// terminator (inferred: Learn says "size"); not found is NULL, 0 and
/// success; NULL `buffer` or `varname` is the invalid parameter (Learn).
/// On EINVAL a given `buffer` and `numberOfElements` are NULL and 0
/// (inferred).
/// In `st` (D154): its table, its `errno` and handler, and its `malloc`
/// (the OS new mode and handler, D888).
pub fn dupenv_s_in<U: EnvUnit>(
    st: impl Runtime,
    buffer: GuestPtr<GuestPtr<U>>,
    count: GuestPtr<usize>,
    name: GuestPtr<U>,
) -> i32 {
    answer(buffer, GuestPtr::null());
    answer(count, 0);
    if buffer.is_null() || name.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    match value_copy(st, name) {
        Ok(Some(value)) => {
            answer(count, U::length(value.ptr()) + 1);
            buffer.write(value.into_raw());
            0
        }
        Ok(None) => 0,
        Err(NoMemory) => ENOMEM,
    }
}

/// A table with one variable changed, before the program sees it. Unchanged
/// strings are the old table's.
struct Update<S: Crt, U> {
    old: Table<U>,
    table: Block<S, GuestPtr<U>>,
    /// The new string, `None` when the variable goes.
    added: Option<Block<S, U>>,
    /// The old string, NULL when there was none.
    replaced: GuestPtr<U>,
}

impl<S: Runtime, U: EnvUnit> Update<S, U> {
    /// `old` with `text`, "name=value" whose name has `name_len` units; without
    /// the variable when the value is empty.
    fn new(st: S, old: Table<U>, text: GuestPtr<U>, name_len: usize) -> Option<Update<S, U>> {
        let replaced = find(old, name_len, |i| text.add(i).read().code()).unwrap_or(GuestPtr::null());
        // The program may write its table meanwhile: no more go into the new one than this.
        let count = entries(old).count();
        let table = Block::zeroed(st, count + 2)?;
        let added = if U::length(text) == name_len + 1 { None } else { Some(own_text(st, text)?) };
        let mut pending = added.as_ref().map(Block::ptr);
        let mut at = table.ptr();
        let mut put = |s| {
            at.write(s);
            at = at.add(1);
        };
        for s in entries(old).take(count) {
            // A new value takes the old one's place.
            if let Some(s) = if s == replaced { pending.take() } else { Some(s) } {
                put(s);
            }
        }
        if let Some(s) = pending {
            put(s);
        }
        Some(Update { old, table, added, replaced })
    }

    /// Put the table in `slot`, and free what it replaced.
    fn publish(self, st: S, slot: &TableSlot<U>) {
        if let Some(added) = self.added {
            added.into_raw();
        }
        slot.store(self.table.into_raw());
        forget(st, self.replaced.cast());
        forget(st, self.old.cast());
    }
}

/// Tell the operating system of the change in `text`, "name=value": an empty
/// value removes the variable.
fn set_os_environment<U: EnvUnit>(st: impl Runtime, text: GuestPtr<U>, name_len: usize) -> bool {
    let Some(name) = Block::<_, U>::zeroed(st, name_len + 1) else { return false };
    copy_units(name.ptr(), text, name_len);
    let value = text.add(name_len + 1);
    let ok = U::set_os(name.ptr(), if value.read() == U::NUL { GuestPtr::null() } else { value }) != 0;
    if !ok {
        st.os_error(GetLastError());
    }
    ok
}

/// The length of the name in "name=value".
fn name_length<U: Unit>(text: GuestPtr<U>) -> Option<usize> {
    GuestSlice::new(text, U::length(text)).iter().position(|c| c == U::of(b'='.into())).filter(|&n| n > 0)
}

/// The table update shared by `_putenv` and `_wputenv` (D181, D182):
/// `text`, a "name=value" of ours, goes into the table of its own width first; the
/// other width's table, if it was created, gets the ACP conversion. In
/// `st` (D888): the OS state's `_o__putenv` changes the OS state's tables
/// and the process environment, never the application's tables, and the
/// application's `_putenv` never the OS state's (r1 `env-after-app-putenv`,
/// `env-after-os-putenv`). The caller holds the lock.
fn change<U: EnvUnit>(st: impl Runtime, text: GuestPtr<U>, name_len: usize) -> Option<()> {
    if !st.make_environment::<U>() {
        return None;
    }
    let tables = st.environment();
    let (own, _) = U::slots(&tables);
    let (other, _) = <U::Other>::slots(&tables);
    let update = Update::new(st, own.load(), text, name_len)?;
    let other_update = if other.load().is_null() {
        None
    } else {
        let converted = U::to_other(st, text)?;
        let name_len = name_length(converted.ptr())?;
        Some(Update::new(st, other.load(), converted.ptr(), name_len)?)
    };
    // D104/D211: prepare both CRT tables, then update the OS before publishing.
    // A failed OS update must leave both published tables intact.
    if !set_os_environment(st, text, name_len) {
        return None;
    }
    if let Some(update) = other_update {
        update.publish(st, other);
    }
    update.publish(st, own);
    Some(())
}

/// `_putenv` and `_wputenv`: 0, or -1. A text without a name or a `=` is
/// `EINVAL`, but no invalid parameter (native run C4, D1461).
pub fn putenv_in<U: EnvUnit>(st: impl Runtime, text: GuestPtr<U>) -> i32 {
    if text.is_null() {
        return invalid::fail_in(st, -1);
    }
    let Some(own) = own_text(st, text) else { return -1 };
    let Some(name_len) = name_length(own.ptr()) else {
        errno::set_in(st, EINVAL);
        return -1;
    };
    holding(st.environment_lock(), || change(st, own.ptr(), name_len)).map_or(-1, |()| 0)
}

/// `_putenv_s` and `_wputenv_s` (D883): a NULL `varname` or `value_string`
/// is the invalid parameter, `EINVAL` returned and set (Learn's table); an
/// empty value removes the variable (Learn), as `_putenv("name=")` does.
/// A name with a `=` ends there, as `_putenv` would have it (native run C4,
/// D1461); an empty one is `EINVAL` as there (inferred). The "name=value" text
/// goes as `_putenv`'s, so both CRT tables and the OS block change together
/// (D211). A failure that set no errno (an allocation) is `ENOMEM` (inferred).
pub fn putenv_s_in<U: EnvUnit>(st: impl Runtime, name: GuestPtr<U>, value: GuestPtr<U>) -> i32 {
    if name.is_null() || value.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    let (n, v) = (U::length(name), U::length(value));
    let Some(text) = Block::<_, U>::zeroed(st, n + v + 2) else { return ENOMEM };
    let equals = U::of(b'='.into());
    copy_units(text.ptr(), name, n);
    text.ptr().add(n).write(equals);
    copy_units(text.ptr().add(n + 1), value, v);
    let Some(n) = name_length(text.ptr()) else {
        errno::set_in(st, EINVAL);
        return EINVAL;
    };
    let saved = errno::get_in(st);
    errno::set_in(st, 0);
    if holding(st.environment_lock(), || change(st, text.ptr(), n)).is_some() {
        errno::set_in(st, saved);
        return 0;
    }
    if errno::get_in(st) == 0 {
        errno::set_in(st, ENOMEM);
    }
    errno::get_in(st)
}
