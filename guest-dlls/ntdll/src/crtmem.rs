//! ntdll's C runtime over the program's memory: what its byte and UTF-16
//! strings have in common ([`crate::crtnarrow`], [`crate::crtwide`]), and
//! `memchr`, `memcpy_s`, `memmove_s`, `_memccpy` and `_memicmp` (M11, D1271).
//!
//! `memcpy`, `memmove`, `memset`, `memcmp` and `strlen` are guest-common's
//! symbols, exported by alias lines (`exports.def`, D11, D972), but for
//! `memcmp`, a thunk in `ptr.rs` that keeps the result's sign alone (D1400).
//! ntdll's C runtime has the "C" locale and no invalid parameter handler, and
//! only `strtol` and its relatives set `errno` (D987, D1400): what Learn
//! reports through the handler is the value it gives when execution goes on.
//! A bad pointer faults in the caller (D14).
//!
//! Every function goes over a text once and bounds each write by what it has
//! counted itself, so a text that another thread changes meanwhile is never
//! written past the size the caller gave (D1436).

use crt::cstring;
use crt::secure::{self, EINVAL, ERANGE, MemCopy, STRUNCATE};

use crate::ptr::{self, GuestPtr, GuestSlice, Text, copy_until, difference, seek};

/// A count that means the whole string, and `_TRUNCATE`.
pub(crate) const ALL: usize = usize::MAX;

/// The end of a text.
pub(crate) fn nul<C: Text>() -> C {
    C::from_u32(0)
}

/// `strnlen` (`strlen` with [`ALL`]): at most `max` units are read.
pub(crate) fn length<C: Text>(s: GuestPtr<C>, max: usize) -> usize {
    seek(s, [nul(); 2], max).0
}

/// `strchr`: the first `c`; the terminator is part of the string.
pub(crate) fn find<C: Text>(s: GuestPtr<C>, c: C) -> GuestPtr<C> {
    match seek(s, [c, nul()], ALL) {
        (i, true) => s.add(i),
        _ => GuestPtr::null(),
    }
}

/// `strncmp` (`strcmp` with [`ALL`]): the difference of the first units that
/// differ, 0 when none does. With `FOLD`, A to Z compare as a to z.
pub(crate) fn compare<C: Text, const FOLD: bool>(a: GuestPtr<C>, b: GuestPtr<C>, max: usize) -> i32 {
    let (x, y): (u32, u32) = {
        let (x, y) = difference::<C, FOLD, true>(a, b, max);
        (x.into(), y.into())
    };
    x as i32 - y as i32
}

/// The set of `strspn`, `strtok_s` and their relatives: each unit of it is
/// read when it is needed first.
struct Set<C> {
    text: GuestPtr<C>,
    /// How many units are in `latin`, and whether that is all of them.
    seen: usize,
    ended: bool,
    /// A bit for each unit up to 0xff seen.
    latin: [u32; 8],
}

impl<C: Text> Set<C> {
    fn new(text: GuestPtr<C>) -> Set<C> {
        Set { text, seen: 0, ended: false, latin: [0; 8] }
    }

    /// Whether `c`, which is not NUL, is in the set.
    fn holds(&mut self, c: C) -> bool {
        let place = |v: u32| (v as usize / 32, 1u32 << (v % 32));
        let wanted: u32 = c.into();
        if wanted > 0xff {
            return seek(self.text, [c, nul()], ALL).1;
        }
        let (word, bit) = place(wanted);
        while self.latin[word] & bit == 0 {
            if self.ended {
                return false;
            }
            let unit: u32 = self.text.add(self.seen).read().into();
            self.seen += 1;
            self.ended = unit == 0;
            if (1..=0xff).contains(&unit) {
                let (word, bit) = place(unit);
                self.latin[word] |= bit;
            }
        }
        true
    }

    /// The first unit of `s` that is in the set or not in it, as `member` says,
    /// or its NUL: where it is, and what.
    fn first(&mut self, s: GuestPtr<C>, member: bool) -> (GuestPtr<C>, C) {
        let mut at = s;
        loop {
            let c = at.read();
            if c == nul() || self.holds(c) == member {
                return (at, c);
            }
            at = at.add(1);
        }
    }
}

/// The length of the start of `s` whose units are all in `set` (`member`,
/// `strspn`) or all outside it (`strcspn`).
pub(crate) fn span<C: Text>(s: GuestPtr<C>, set: GuestPtr<C>, member: bool) -> usize {
    Set::new(set).first(s, !member).0.count_from(s)
}

/// `strpbrk`: the first unit of `s` that is in `set`.
pub(crate) fn find_any<C: Text>(s: GuestPtr<C>, set: GuestPtr<C>) -> GuestPtr<C> {
    match Set::new(set).first(s, true) {
        (_, c) if c == nul() => GuestPtr::null(),
        (at, _) => at,
    }
}

/// `strstr`: the first place `sub` occurs in `s`. An empty `sub` is found at
/// the start, of an empty string too (Learn "strstr").
pub(crate) fn find_text<C: Text>(s: GuestPtr<C>, sub: GuestPtr<C>) -> GuestPtr<C> {
    let first = sub.read_once();
    if first == nul() {
        return s;
    }
    let mut at = s;
    loop {
        let (i, true) = seek(at, [first, nul()], ALL) else { return GuestPtr::null() };
        at = at.add(i);
        let mut k = 1;
        loop {
            let want = sub.add(k).read_once();
            if want == nul() {
                return at;
            }
            let have = at.add(k).read_once();
            if have == nul() {
                // What is left of `s` is shorter than `sub`.
                return GuestPtr::null();
            }
            if have != want {
                break;
            }
            k += 1;
        }
        at = at.add(1);
    }
}

/// `strtok_s`: the next token, whose end becomes a NUL, or NULL. NULL
/// `delimiters` or `context`, or nothing to go on with, is NULL too.
pub(crate) fn token<C: Text>(s: GuestPtr<C>, delimiters: GuestPtr<C>, context: GuestPtr<GuestPtr<C>>) -> GuestPtr<C> {
    if delimiters.is_null() || context.is_null() {
        return GuestPtr::null();
    }
    let from = if s.is_null() { context.read_once() } else { s };
    if from.is_null() {
        return GuestPtr::null();
    }
    let mut set = Set::new(delimiters);
    let (start, c) = set.first(from, false);
    if c == nul() {
        context.write(start);
        return GuestPtr::null();
    }
    let (end, c) = set.first(start.add(1), true);
    if c == nul() {
        context.write(end);
    } else {
        end.write(nul());
        context.write(end.add(1));
    }
    start
}

/// `strncat` (`strcat` with [`ALL`]): at most `max` units of `src` after the
/// string at `dest`, always terminated.
pub(crate) fn concat<C: Text>(dest: GuestPtr<C>, src: GuestPtr<C>, max: usize) -> GuestPtr<C> {
    let end = dest.add(length(dest, ALL));
    if copy_until(end, src, nul(), max).is_none() {
        end.add(max).write(nul());
    }
    dest
}

/// `strcpy`.
pub(crate) fn copy<C: Text>(dest: GuestPtr<C>, src: GuestPtr<C>) -> GuestPtr<C> {
    copy_until(dest, src, nul(), ALL);
    dest
}

/// `strncpy`: exactly `count` units written, NULs after a shorter string, no
/// terminator after a longer one.
pub(crate) fn copy_n<C: Text>(dest: GuestPtr<C>, src: GuestPtr<C>, count: usize) -> GuestPtr<C> {
    if let Some(n) = copy_until(dest, src, nul(), count) {
        GuestSlice::new(dest.add(n), count - n).fill(nul());
    }
    dest
}

/// A destination of `size` units, for the `_s` functions.
struct Room<C> {
    at: GuestPtr<C>,
    size: usize,
}

impl<C: Text> Room<C> {
    /// `None` for one that is not there.
    fn new(at: GuestPtr<C>, size: usize) -> Option<Room<C>> {
        (!at.is_null() && size != 0).then_some(Room { at, size })
    }

    /// A failure leaves an empty string, whatever was wrong.
    fn fail(&self, errno: i32) -> i32 {
        self.at.write(nul());
        errno
    }

    /// `src`, but at most `count` units of it, behind the first `used` units,
    /// which are fewer than the size. What does not fit is `ERANGE`, or with
    /// `_TRUNCATE` cut. The units go over one after the other, so a source that
    /// cannot be read leaves what came before (native run E2).
    fn append(&self, used: usize, src: GuestPtr<C>, count: usize) -> i32 {
        let (to, left) = (self.at.add(used), self.size - used);
        let most = if count == ALL { left - 1 } else { count.min(left) };
        if copy_until(to, src, nul(), most).is_some() {
            return 0;
        }
        if most == left {
            return self.fail(ERANGE);
        }
        let cut = count == ALL && src.add(most).read_once() != nul();
        to.add(most).write(nul());
        if cut { STRUNCATE } else { 0 }
    }
}

/// `strcpy_s`.
pub(crate) fn copy_s<C: Text>(dest: GuestPtr<C>, size: usize, src: GuestPtr<C>) -> i32 {
    let Some(room) = Room::new(dest, size) else { return EINVAL };
    if src.is_null() { room.fail(EINVAL) } else { room.append(0, src, size) }
}

/// `strncpy_s`. A `count` of 0 empties `dest` and is 0, whatever `src` is;
/// with no destination of no size it is 0 too (Learn "strncpy_s, ...").
pub(crate) fn copy_n_s<C: Text>(dest: GuestPtr<C>, size: usize, src: GuestPtr<C>, count: usize) -> i32 {
    let Some(room) = Room::new(dest, size) else {
        return if count == 0 && dest.is_null() && size == 0 { 0 } else { EINVAL };
    };
    match count {
        0 => room.fail(0),
        _ if src.is_null() => room.fail(EINVAL),
        _ => room.append(0, src, count),
    }
}

/// `strcat_s`.
pub(crate) fn concat_s<C: Text>(dest: GuestPtr<C>, size: usize, src: GuestPtr<C>) -> i32 {
    let Some(room) = Room::new(dest, size) else { return EINVAL };
    if src.is_null() {
        return room.fail(EINVAL);
    }
    match length(dest, size) {
        n if n == size => room.fail(EINVAL),
        n => room.append(n, src, size),
    }
}

/// `strncat_s`. A `count` of 0 adds nothing, whatever `src` is, and with no
/// destination of no size it is 0 too (native run E2).
pub(crate) fn concat_n_s<C: Text>(dest: GuestPtr<C>, size: usize, src: GuestPtr<C>, count: usize) -> i32 {
    let Some(room) = Room::new(dest, size) else {
        return if count == 0 && dest.is_null() && size == 0 { 0 } else { EINVAL };
    };
    if src.is_null() && count != 0 {
        return room.fail(EINVAL);
    }
    match length(dest, size) {
        n if n == size => room.fail(EINVAL),
        n => room.append(n, src, count),
    }
}

/// `_strlwr` and `_strupr`: every unit of the string through `f`.
pub(crate) fn map<C: Text>(s: GuestPtr<C>, f: impl Fn(C) -> C) -> GuestPtr<C> {
    let mut at = s;
    loop {
        let c = at.read();
        if c == nul() {
            return s;
        }
        at.write(f(c));
        at = at.add(1);
    }
}

/// `_strlwr_s` and `_strupr_s`: a string that does not end within `size`
/// units is emptied and nothing else of it changed.
pub(crate) fn map_s<C: Text>(s: GuestPtr<C>, size: usize, f: impl Fn(C) -> C) -> i32 {
    let Some(room) = Room::new(s, size) else { return EINVAL };
    let n = length(s, size);
    if n == size {
        return room.fail(EINVAL);
    }
    // The units that were counted and no others: the string's end may be gone.
    for at in (0..n).map(|i| s.add(i)) {
        at.write(f(at.read()));
    }
    0
}

/// `_strnset_s` (`_strset_s` with [`ALL`]): at most `count` units of the string
/// become `c`. Its end is looked for on the way: when it is not within `size`
/// units, the string is emptied, with the `c`s behind (native run E2).
pub(crate) fn set_s<C: Text>(s: GuestPtr<C>, size: usize, c: C, count: usize) -> i32 {
    let Some(room) = Room::new(s, size) else {
        return if count == 0 && s.is_null() && size == 0 { 0 } else { EINVAL };
    };
    for i in 0..size {
        if s.add(i).read_once() == nul() {
            return 0;
        }
        if i < count && i + 1 < size {
            s.add(i).write(c);
        }
    }
    room.fail(EINVAL)
}

/// `void *memchr(const void *buffer, int c, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn memchr(buffer: GuestPtr<u8>, c: i32, count: usize) -> GuestPtr<u8> {
    match seek(buffer, [c as u8; 2], count) {
        (i, true) => buffer.add(i),
        _ => GuestPtr::null(),
    }
}

/// `int _memicmp(const void *buffer1, const void *buffer2, size_t count)`:
/// the difference of the first bytes that differ, A to Z as a to z; its sign
/// alone in the 32-bit ntdll (run r1).
#[unsafe(no_mangle)]
pub extern "C" fn _memicmp(a: GuestPtr<u8>, b: GuestPtr<u8>, count: usize) -> i32 {
    let (x, y) = difference::<u8, true, false>(a, b, count);
    let v = i32::from(x) - i32::from(y);
    if cfg!(target_arch = "x86") { v.signum() } else { v }
}

/// `void *_memccpy(void *dest, const void *src, int c, size_t count)`: the
/// byte after the copied `c`, or NULL when all `count` bytes were copied.
#[unsafe(no_mangle)]
pub extern "C" fn _memccpy(dest: GuestPtr<u8>, src: GuestPtr<u8>, c: i32, count: usize) -> GuestPtr<u8> {
    copy_until(dest, src, c as u8, count).map_or(GuestPtr::null(), |i| dest.add(i + 1))
}

/// `memmove` of `n` bytes.
fn move_bytes(to: GuestPtr<u8>, from: GuestPtr<u8>, n: usize) {
    ptr::copy(to.addr(), from.addr(), n as u64); // raw-address: guest-common's copy takes numbers
}

fn copy_checked(what: MemCopy, dest: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32 {
    match what {
        MemCopy::Nothing => 0,
        MemCopy::Copy => {
            move_bytes(dest, src, count);
            0
        }
        MemCopy::Fail { errno, zero } => {
            if zero {
                GuestSlice::new(dest, size).fill(0);
            }
            errno
        }
    }
}

/// `errno_t memcpy_s(void *dest, size_t destSize, const void *src, size_t
/// count)`: Learn's table, the destination zeroed for a NULL source or a
/// size too small.
#[unsafe(no_mangle)]
pub extern "C" fn memcpy_s(dest: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32 {
    let what = secure::mem_copy(!dest.is_null(), size as u64, !src.is_null(), count as u64);
    copy_checked(what, dest, size, src, count)
}

/// `errno_t memmove_s(void *dest, size_t destSize, const void *src, size_t
/// count)`: the destination unchanged on failure.
#[unsafe(no_mangle)]
pub extern "C" fn memmove_s(dest: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32 {
    let what = cstring::mem_move(!dest.is_null(), size as u64, !src.is_null(), count as u64);
    copy_checked(what, dest, size, src, count)
}
