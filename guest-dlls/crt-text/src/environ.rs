//! argv and the environment (D104, D181, D182, D211, D883), for the calling
//! runtime (D1329): its own tables, in blocks of its heap, over the process's
//! command line and the environment the OS keeps.

use core::sync::atomic::Ordering;

use crt::argv::{self, ArgSink};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, PTR_BYTES};
use guest_common::sync::AtomicPointer;
use nt_types::abi::Win32FindDataW;

use crate::errno::{self, EINVAL, ENOMEM, ERANGE};
use crate::imports::{
    FindClose, FindFirstFileW, FindNextFileW, FreeEnvironmentStringsW, GetEnvironmentStringsW, GetLastError,
    GetModuleFileNameW, MultiByteToWideChar, SetEnvironmentVariableA, SetEnvironmentVariableW, WideCharToMultiByte,
};
use crate::invalid;
use crate::runtime::Runtime;

const CP_ACP: u32 = 0;

/// Entry `k` of the NULL-terminated pointer table at `table` (`argv`,
/// `environ`).
pub fn table_slot(table: u64, k: u64) -> Slot {
    Slot(table + PTR_BYTES * k)
}

/// One pointer of a table a program can see: as wide as its own (D1150).
#[derive(Clone, Copy)]
pub struct Slot(u64);

impl Slot {
    pub fn read(self) -> u64 {
        ptr::read_ptr(self.0)
    }

    pub fn write(self, v: u64) {
        ptr::write_ptr(self.0, v);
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

struct Fill {
    table: u64,
    pos: u64,
    start: u64,
    index: u64,
    unit: u64,
}

impl ArgSink for Fill {
    fn unit(&mut self, c: u32) {
        if self.unit == 2 {
            ptr::write_u16(self.pos, c as u16)
        } else {
            ptr::write_u8(self.pos, c as u8)
        }
        self.pos += self.unit;
    }
    fn end(&mut self) {
        self.unit(0);
        table_slot(self.table, self.index).write(self.start);
        self.index += 1;
        self.start = self.pos;
    }
}

/// Split the command line at `line` (units of `unit` bytes) into one
/// block: the pointer table, then the strings. Returns (argc, table).
/// An allocation failure is `ENOMEM` in `st` (D154).
pub fn build_argv(st: impl Runtime, line: u64, unit: u64) -> Option<(usize, u64)> {
    let at = |i: usize| unit_at(line, i as u64, unit);
    let mut count = Count::default();
    argv::split(at, &mut count);
    let table_size = PTR_BYTES * (count.args as u64 + 1);
    let block = st.alloc(table_size + unit * count.units as u64, false);
    if block == 0 {
        return None;
    }
    let mut fill = Fill { table: block, pos: block + table_size, start: block + table_size, index: 0, unit };
    argv::split(at, &mut fill);
    table_slot(block, count.args as u64).write(0);
    Some((count.args, block))
}

/// A growable table of pointers on the heap; its growth fails with
/// `ENOMEM` in `st` (D154).
struct List<R> {
    st: R,
    p: u64,
    len: u64,
    cap: u64,
}

impl<R: Runtime> List<R> {
    fn push(&mut self, v: u64) -> bool {
        if self.len == self.cap {
            let cap = (self.cap * 2).max(16);
            let p = if self.p == 0 {
                self.st.alloc(PTR_BYTES * cap, false)
            } else {
                self.st.realloc(self.p, PTR_BYTES * cap)
            };
            if p == 0 {
                return false;
            }
            self.p = p;
            self.cap = cap;
        }
        table_slot(self.p, self.len).write(v);
        self.len += 1;
        true
    }
}

/// Unit `i` of the string at `s` of `unit`-byte units.
pub fn unit_at(s: u64, i: u64, unit: u64) -> u32 {
    let i = i as usize;
    if unit == 2 {
        u32::from(GuestPtr::<u16>::new(s).add(i).read())
    } else {
        u32::from(GuestPtr::<u8>::new(s).add(i).read())
    }
}

fn has_wildcard(s: u64, unit: u64) -> bool {
    let mut i = 0;
    loop {
        match unit_at(s, i, unit) {
            0 => return false,
            0x2a | 0x3f => return true,
            _ => i += 1,
        }
    }
}

/// Case-insensitive (ASCII) order of two strings, for sorting matches.
fn less(a: u64, b: u64, unit: u64) -> bool {
    let f = |c: u32| if (0x41..=0x5a).contains(&c) { c + 0x20 } else { c };
    let mut i = 0;
    loop {
        let (x, y) = (f(unit_at(a, i, unit)), f(unit_at(b, i, unit)));
        if x != y || x == 0 {
            return x < y;
        }
        i += 1;
    }
}

/// Append to `out` the files matching the wildcard argument `arg`, each
/// with the pattern's directory part, sorted. Returns how many. A narrow
/// pattern is widened with the application locale's file code page, so
/// only the plain `_configure_narrow_argv` comes here with narrow units:
/// its OS-mode twin waits for the OS locale (D888).
fn matches(arg: u64, unit: u64, out: &mut List<impl Runtime>) -> Option<u64> {
    // A narrow pattern widens with the file code page of the calling
    // state's locale (D888, D890).
    let pattern = if unit == 2 { arg } else { crate::names::widen_in(out.st, arg) };
    if pattern == 0 {
        return None;
    }
    let n = ptr::wcslen(pattern) as u64;
    let units = GuestPtr::<u16>::new(pattern);
    let prefix =
        (0..n).rev().find(|&i| matches!(units.add(i as usize).read(), 0x5c | 0x2f | 0x3a)).map_or(0, |i| i + 1);
    let mut data = Win32FindDataW::default();
    let h = FindFirstFileW(pattern, ptr::addr_of(&mut data));
    let start = out.len;
    let mut ok = true;
    if h != u64::MAX {
        loop {
            let name = field!(GuestPtr::of(&mut data), Win32FindDataW.file_name).addr();
            let len = ptr::wcslen(name) as u64;
            let dot = ptr::read_u16(name) == 0x2e;
            let skip = dot && (len == 1 || (len == 2 && GuestPtr::<u16>::new(name).add(1).read() == 0x2e));
            if !skip {
                // The wide path: the pattern's directory, then the name.
                let wide = out.st.alloc(2 * (prefix + len + 1), false);
                if wide == 0 {
                    ok = false;
                    break;
                }
                ptr::copy(wide, pattern, 2 * prefix);
                ptr::copy(wide + 2 * prefix, name, 2 * (len + 1));
                let entry = if unit == 2 {
                    wide
                } else {
                    let size = WideCharToMultiByte(CP_ACP, 0, wide, -1, 0, 0, 0, 0);
                    let narrow = if size > 0 { out.st.alloc(size as u64, false) } else { 0 };
                    if narrow != 0 {
                        WideCharToMultiByte(CP_ACP, 0, wide, -1, narrow, size, 0, 0);
                    }
                    out.st.free(wide);
                    narrow
                };
                if entry == 0 || !out.push(entry) {
                    ok = false;
                    break;
                }
            }
            if FindNextFileW(h, ptr::addr_of(&mut data)) == 0 {
                break;
            }
        }
        FindClose(h);
    }
    if unit != 2 {
        out.st.free(pattern);
    }
    // Insertion sort of this argument's matches.
    for i in start + 1..out.len {
        let v = table_slot(out.p, i).read();
        let mut j = i;
        while j > start && less(v, table_slot(out.p, j - 1).read(), unit) {
            table_slot(out.p, j).write(table_slot(out.p, j - 1).read());
            j -= 1;
        }
        table_slot(out.p, j).write(v);
    }
    ok.then_some(out.len - start)
}

/// `_crt_argv_expanded_arguments`: each argument after the program name
/// with `*` or `?` becomes the files it matches (sorted, with its
/// directory part), or stays as it is if none match ("Expanding wildcard
/// arguments", Microsoft Learn).
pub fn expand(st: impl Runtime, argc: usize, table: u64, unit: u64) -> Option<(usize, u64)> {
    if !(1..argc).any(|i| has_wildcard(table_slot(table, i as u64).read(), unit)) {
        return Some((argc, table));
    }
    let mut out = List { st, p: 0, len: 0, cap: 0 };
    for i in 0..argc {
        let arg = table_slot(table, i as u64).read();
        let found = if i > 0 && has_wildcard(arg, unit) { matches(arg, unit, &mut out)? } else { 0 };
        if found == 0 && !out.push(arg) {
            return None;
        }
    }
    if !out.push(0) {
        return None;
    }
    // The original strings stay in use; only the old table could go, and
    // it shares their block, so it is kept.
    Some((out.len as usize - 1, out.p))
}

/// The wide path in a block of its own, or 0.
pub fn module_path(st: impl Runtime) -> u64 {
    let mut size = 260u32;
    loop {
        let block = st.alloc(2 * u64::from(size), true);
        if block == 0 {
            return 0;
        }
        let n = GetModuleFileNameW(0, block, size);
        if n == 0 {
            st.free(block);
            return 0;
        }
        if n < size {
            return block;
        }
        st.free(block);
        if size >= 32768 {
            return 0;
        }
        size *= 4;
    }
}

/// Store `value` in `slot` unless another thread did first; the slot's value.
pub fn publish_path(st: impl Runtime, slot: &AtomicPointer, value: u64) -> u64 {
    match slot.compare_exchange(0, value, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => value,
        Err(other) => {
            st.free(value);
            other
        }
    }
}

/// The OS environment block's strings, without the `=C:`-style entries,
/// as (address, length in units) of each.
fn for_each_os_string(block: u64, mut f: impl FnMut(u64, usize) -> bool) -> bool {
    let mut p = block;
    loop {
        let n = ptr::wcslen(p);
        if n == 0 {
            return true;
        }
        if ptr::read_u16(p) != u16::from(b'=') && !f(p, n) {
            return false;
        }
        p += 2 * (n as u64 + 1);
    }
}

/// Build the narrow (`wide == false`) or wide copy of the environment: a
/// NULL-terminated table of separately allocated strings.
pub fn build_environment(st: impl Runtime, wide: bool) -> Option<u64> {
    let block = GetEnvironmentStringsW();
    if block == 0 {
        return None;
    }
    let table = build_environment_from(st, block, wide);
    FreeEnvironmentStringsW(block);
    table
}

/// [`build_environment`] from the OS block `block`, which stays the
/// caller's.
pub fn build_environment_from(st: impl Runtime, block: u64, wide: bool) -> Option<u64> {
    let mut n = 0u64;
    for_each_os_string(block, |_, _| {
        n += 1;
        true
    });
    let table = st.alloc(PTR_BYTES * (n + 1), true);
    if table == 0 {
        return None;
    }
    let mut i = 0u64;
    let ok = for_each_os_string(block, |s, len| {
        let copy = if wide {
            let c = st.alloc(2 * (len as u64 + 1), false);
            if c != 0 {
                ptr::copy(c, s, 2 * (len as u64 + 1));
            }
            c
        } else {
            let size = WideCharToMultiByte(CP_ACP, 0, s, -1, 0, 0, 0, 0);
            let c = if size > 0 { st.alloc(size as u64, false) } else { 0 };
            if c != 0 {
                WideCharToMultiByte(CP_ACP, 0, s, -1, c, size, 0, 0);
            }
            c
        };
        if copy == 0 {
            return false;
        }
        table_slot(table, i).write(copy);
        i += 1;
        true
    });
    if !ok {
        for k in 0..i {
            st.free(table_slot(table, k).read());
        }
        st.free(table);
        return None;
    }
    Some(table)
}

pub fn publish(st: impl Runtime, slot: &AtomicPointer, table: Option<u64>) -> u64 {
    let Some(t) = table else { return slot.load(Ordering::Acquire) };
    match slot.compare_exchange(0, t, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => t,
        Err(theirs) => {
            let mut k = 0;
            while table_slot(t, k).read() != 0 {
                st.free(table_slot(t, k).read());
                k += 1;
            }
            st.free(t);
            theirs
        }
    }
}

/// The value of the ASCII `name` in the environment table `table` of
/// `unit`-byte strings, compared without ASCII case; 0 if absent.
pub fn find_ascii(table: u64, name: &[u8], unit: u64) -> u64 {
    if table == 0 {
        return 0;
    }
    let get = |a: u64| -> u32 { if unit == 2 { u32::from(ptr::read_u16(a)) } else { u32::from(ptr::read_u8(a)) } };
    let len = name.len() as u64;
    let mut k = 0;
    loop {
        let entry = table_slot(table, k).read();
        if entry == 0 {
            return 0;
        }
        k += 1;
        let same = name.iter().enumerate().all(|(i, &c)| {
            let u = get(entry + unit * i as u64);
            u < 0x80 && (u as u8).eq_ignore_ascii_case(&c)
        });
        if same && get(entry + unit * len) == u32::from(b'=') {
            return entry + unit * (len + 1);
        }
    }
}

/// The value of `name` (`len` units of `unit` bytes, no `=`) in the
/// environment copy `table`, compared without ASCII case.
fn find(table: u64, name: u64, len: usize, unit: u64) -> u64 {
    if table == 0 {
        return 0;
    }
    let get = |a: u64| -> u32 { if unit == 2 { u32::from(ptr::read_u16(a)) } else { u32::from(ptr::read_u8(a)) } };
    let upper = |c: u32| if (u32::from(b'a')..=u32::from(b'z')).contains(&c) { c - 32 } else { c };
    let mut k = 0;
    loop {
        let entry = table_slot(table, k).read();
        if entry == 0 {
            return 0;
        }
        k += 1;
        let same = (0..len as u64).all(|i| upper(get(entry + unit * i)) == upper(get(name + unit * i)));
        if same && get(entry + unit * len as u64) == u32::from(b'=') {
            return entry + unit * (len as u64 + 1);
        }
    }
}

/// The value of `name` in `st`'s table of the width (D888: the OS state
/// reads its own, r1 `env-after-app-putenv`, `env-after-os-putenv`).
pub fn getenv_impl(st: impl Runtime, name: u64, wide: bool) -> u64 {
    if name == 0 {
        return invalid::fail_in(st, 0);
    }
    st.make_environment(wide);
    let len = if wide { ptr::wcslen(name) } else { ptr::strlen(name) };
    find(st.env_slot(wide).load(Ordering::Acquire), name, len, if wide { 2 } else { 1 })
}

/// `getenv` in `st`: its narrow table (the OS state's `_tzset` reads `TZ`
/// there, D888).
pub fn getenv_in(st: impl Runtime, name: u64) -> u64 {
    getenv_impl(st, name, false)
}

pub fn wgetenv_in(st: impl Runtime, name: u64) -> u64 {
    getenv_impl(st, name, true)
}

/// msvcrt returns `ERANGE` for a buffer too small without setting `errno`, which
/// its wide form showed (native run 52106714478, D1418).
fn getenv_s_impl<R: Runtime>(st: R, required: u64, buffer: u64, size: u64, name: u64, wide: bool) -> i32 {
    if required == 0 || name == 0 || (buffer == 0 && size != 0) {
        return invalid::fail_in(st, EINVAL);
    }
    ptr::write_ptr(required, 0);
    if buffer != 0 && size > 0 {
        if wide { ptr::write_u16(buffer, 0) } else { ptr::write_u8(buffer, 0) }
    }
    let v = getenv_impl(st, name, wide);
    if v == 0 {
        return 0;
    }
    let unit = if wide { 2 } else { 1 };
    let need = if wide { ptr::wcslen(v) } else { ptr::strlen(v) } as u64 + 1;
    ptr::write_ptr(required, need);
    if buffer == 0 {
        return 0;
    }
    if size < need {
        if !R::LEGACY {
            errno::set_in(st, ERANGE);
        }
        return ERANGE;
    }
    ptr::copy(buffer, v, need * unit);
    0
}

pub fn getenv_s_in(st: impl Runtime, required: u64, buffer: u64, size: u64, name: u64) -> i32 {
    getenv_s_impl(st, required, buffer, size, name, false)
}

pub fn wgetenv_s_in(st: impl Runtime, required: u64, buffer: u64, size: u64, name: u64) -> i32 {
    getenv_s_impl(st, required, buffer, size, name, true)
}

/// Build an updated pointer table without publishing until both encodings are
/// ready. Unchanged strings retain their allocation; replaced strings are freed
/// only after publication. getenv/putenv require caller synchronization (Learn).
fn update_environment(st: impl Runtime, old: u64, text: u64, name_len: usize, wide: bool) -> Option<(u64, u64)> {
    let unit = if wide { 2 } else { 1 };
    let len = if wide { ptr::wcslen(text) } else { ptr::strlen(text) };
    let found = find(old, text, name_len, unit);
    let replaced = if found == 0 { 0 } else { found - unit * (name_len as u64 + 1) };
    let remove = len == name_len + 1;
    let mut count = 0;
    while old != 0 && table_slot(old, count).read() != 0 {
        count += 1;
    }
    let table = st.alloc(PTR_BYTES * (count + 2), true);
    if table == 0 {
        return None;
    }
    let copy = if remove {
        0
    } else {
        let p = st.alloc(unit * (len as u64 + 1), false);
        if p == 0 {
            st.free(table);
            return None;
        }
        ptr::copy(p, text, unit * (len as u64 + 1));
        p
    };
    // A new value takes the old one's place.
    let mut pending = copy;
    let mut at = 0;
    for i in 0..count {
        let s = table_slot(old, i).read();
        let s = if s == replaced { core::mem::take(&mut pending) } else { s };
        if s != 0 {
            table_slot(table, at).write(s);
            at += 1;
        }
    }
    if pending != 0 {
        table_slot(table, at).write(pending);
    }
    Some((table, copy))
}

/// Set through existing kernelbase/ntdll environment calls, including deletion.
/// Copy the name so the caller's name=value string is never modified.
fn set_os_environment(st: impl Runtime, text: u64, name_len: usize, len: usize, wide: bool) -> bool {
    let unit = if wide { 2 } else { 1 };
    let name_bytes = unit * name_len as u64;
    let name = st.alloc(name_bytes + unit, true);
    if name == 0 {
        return false;
    }
    ptr::copy(name, text, name_bytes);
    let value = if len == name_len + 1 { 0 } else { text + name_bytes + unit };
    let ok = if wide { SetEnvironmentVariableW(name, value) } else { SetEnvironmentVariableA(name, value) };
    if ok == 0 {
        st.os_error(GetLastError());
    }
    st.free(name);
    ok != 0
}

/// The table update shared by `_putenv` and `_wputenv` (D181, D182):
/// `text` ("name=value") goes into the table of its own width first; the
/// other width's table, if it was created, gets the ACP conversion. In
/// `st` (D888): the OS state's `_o__putenv` changes the OS state's tables
/// and the process environment, never the application's tables, and the
/// application's `_putenv` never the OS state's (r1 `env-after-app-putenv`,
/// `env-after-os-putenv`).
fn putenv_impl(st: impl Runtime, text: u64, wide: bool) -> i32 {
    if text == 0 {
        return invalid::fail_in(st, -1);
    }
    let (unit, len) = if wide { (2u64, ptr::wcslen(text)) } else { (1u64, ptr::strlen(text)) };
    let at = |i: usize| unit_at(text, i as u64, unit);
    let Some(name_len) = (0..len).find(|i| at(*i) == u32::from(b'=')) else {
        return invalid::fail_in(st, -1);
    };
    if name_len == 0 {
        return invalid::fail_in(st, -1);
    }
    if st.make_environment(wide) != 0 {
        return -1;
    }
    let (own, other) = (st.env_slot(wide), st.env_slot(!wide));
    let old = own.load(Ordering::Acquire);
    let other_old = other.load(Ordering::Acquire);
    let Some((table, copy)) = update_environment(st, old, text, name_len, wide) else {
        return -1;
    };
    let mut other_update = None;
    if other_old != 0 {
        // The other width: convert, then update its table the same way.
        let (need, ounit) = if wide {
            (WideCharToMultiByte(0, 0, text, -1, 0, 0, 0, 0), 1u64)
        } else {
            (MultiByteToWideChar(0, 0, text, -1, 0, 0), 2u64)
        };
        let t = if need > 0 { st.alloc(ounit * need as u64, false) } else { 0 };
        if t == 0 {
            st.free(copy);
            st.free(table);
            return -1;
        }
        if wide {
            WideCharToMultiByte(0, 0, text, -1, t, need, 0, 0);
        } else {
            MultiByteToWideChar(0, 0, text, -1, t, need);
        }
        let olen = if wide { ptr::strlen(t) } else { ptr::wcslen(t) };
        let oat = |i: usize| unit_at(t, i as u64, ounit);
        let sep = (0..olen).find(|i| oat(*i) == u32::from(b'=')).unwrap_or(olen);
        let updated = update_environment(st, other_old, t, sep, !wide);
        let replaced = find(other_old, t, sep, ounit);
        let replaced = if replaced == 0 { 0 } else { replaced - ounit * (sep as u64 + 1) };
        st.free(t);
        let Some((ot, ocopy)) = updated else {
            st.free(copy);
            st.free(table);
            return -1;
        };
        other_update = Some((ot, ocopy, replaced));
    }
    // D104/D211: prepare both CRT tables, then update the OS before publishing.
    // A failed OS update must leave both published tables intact.
    if !set_os_environment(st, text, name_len, len, wide) {
        if let Some((ot, ocopy, _)) = other_update {
            st.free(ocopy);
            st.free(ot);
        }
        st.free(copy);
        st.free(table);
        return -1;
    }
    if let Some((ot, _, replaced)) = other_update {
        other.store(ot, Ordering::Release);
        st.drop_environment(replaced);
        st.drop_environment(other_old);
    }
    let replaced = find(old, text, name_len, unit);
    let replaced = if replaced == 0 { 0 } else { replaced - unit * (name_len as u64 + 1) };
    own.store(table, Ordering::Release);
    st.drop_environment(replaced);
    st.drop_environment(old);
    0
}

pub fn putenv_in(st: impl Runtime, text: u64) -> i32 {
    putenv_impl(st, text, false)
}

pub fn wputenv_in(st: impl Runtime, text: u64) -> i32 {
    putenv_impl(st, text, true)
}

/// `_putenv_s` and `_wputenv_s` (D883): a NULL `varname` or `value_string`
/// is the invalid parameter, `EINVAL` returned and set (Learn's table); an
/// empty value removes the variable (Learn), as `_putenv("name=")` does.
/// An empty name or one holding `=` is `EINVAL` too (inferred: Learn does
/// not say). The "name=value" text goes through `putenv_impl`, so both CRT
/// tables and the OS block change together (D211). A failure that set no
/// errno (an allocation) is `ENOMEM` (inferred).
fn putenv_s_impl(st: impl Runtime, name: u64, value: u64, wide: bool) -> i32 {
    if name == 0 || value == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let unit = if wide { 2 } else { 1 };
    let len = |s: u64| if wide { ptr::wcslen(s) } else { ptr::strlen(s) } as u64;
    let (n, v) = (len(name), len(value));
    if n == 0 || (0..n).any(|i| unit_at(name, i, unit) == u32::from(b'=')) {
        return invalid::fail_in(st, EINVAL);
    }
    let text = st.alloc(unit * (n + v + 2), false);
    if text == 0 {
        errno::set_in(st, ENOMEM);
        return ENOMEM;
    }
    ptr::copy(text, name, unit * n);
    ptr::copy(text + unit * (n + 1), value, unit * v);
    if wide {
        let units = GuestPtr::<u16>::new(text);
        units.add(n as usize).write(u16::from(b'='));
        units.add((n + 1 + v) as usize).write(0);
    } else {
        let bytes = GuestPtr::<u8>::new(text);
        bytes.add(n as usize).write(b'=');
        bytes.add((n + 1 + v) as usize).write(0);
    }
    let saved = errno::get_in(st);
    errno::set_in(st, 0);
    let r = putenv_impl(st, text, wide);
    st.free(text);
    let e = errno::get_in(st);
    if r == 0 {
        errno::set_in(st, saved);
        return 0;
    }
    if e != 0 {
        return e;
    }
    errno::set_in(st, ENOMEM);
    ENOMEM
}

pub fn putenv_s_in(st: impl Runtime, name: u64, value: u64) -> i32 {
    putenv_s_impl(st, name, value, false)
}

pub fn wputenv_s_in(st: impl Runtime, name: u64, value: u64) -> i32 {
    putenv_s_impl(st, name, value, true)
}

/// The environment table of a width (D676 items 2 and 3), made on first use;
/// 0 if it cannot be made.
pub fn table_of(st: impl Runtime, wide: bool) -> u64 {
    st.make_environment(wide);
    st.env_slot(wide).load(Ordering::Acquire)
}
