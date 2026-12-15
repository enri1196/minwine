//! Time (D177, D178): the UTC clock through kernelbase, and calendar time
//! over `crt::calendar`.
//!
//! `_tzset` reads `TZ` from the CRT's environment, or else the operating
//! system's zone (`GetTimeZoneInformation`), into `_timezone`,
//! `_daylight`, `_dstbias` and `_tzname`, as Microsoft documents
//! ("_tzset"). `localtime` and `mktime` run it once if the program did
//! not. `gmtime`, `localtime` and `mktime` share one `tm` per thread.
//! `strftime` formats in the current `LC_TIME` locale (D107).

use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};

use crt::calendar::{self, Context, FtimeError, Rule, Rules, TimeLocale, Tm, Zone};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::TimeZoneInformation;

use crate::errno::{self, EINVAL, ERANGE, State};
use crate::imports::{GetTimeZoneInformation, WideCharToMultiByte};
use crate::invalid;

#[unsafe(no_mangle)]
pub extern "C" fn _time64(out: u64) -> i64 {
    let mut ticks = 0u64;
    crate::imports::GetSystemTimeAsFileTime(&mut ticks as *mut u64 as u64);
    let seconds = crt::time::filetime_to_time64(ticks).unwrap_or(-1);
    if out != 0 {
        ptr::write_u64(out, seconds as u64);
    }
    seconds
}

// ------------------------------------------------------------- zone

/// `_timezone`, `_daylight` and `_dstbias`, as the C objects (`long`,
/// `int`, `long`). Before `_tzset` they hold the documented PST8PDT
/// defaults.
static TIMEZONE: AtomicI32 = AtomicI32::new(28_800);
static DAYLIGHT: AtomicI32 = AtomicI32::new(1);
static DSTBIAS: AtomicI32 = AtomicI32::new(-3600);
/// The zone's daylight rules, for `localtime` and `mktime`.
static RULES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static RULE_KIND: AtomicI32 = AtomicI32::new(1);
/// `_tzname`: two pointers to 64-byte names.
static NAMES: [[AtomicU64; 8]; 2] = [const { [const { AtomicU64::new(0) }; 8] }; 2];
static TZNAME: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static SET: AtomicBool = AtomicBool::new(false);

const NAME_LEN: u64 = 64;

fn name_addr(i: usize) -> u64 {
    NAMES[i].as_ptr() as u64
}

fn set_name(i: usize, s: &[u8]) {
    let n = s.len().min(NAME_LEN as usize - 1);
    ptr::copy(name_addr(i), s.as_ptr() as u64, n as u64);
    GuestPtr::<u8>::new(name_addr(i)).add(n).write(0);
}

fn pack(r: &Rule) -> u64 {
    (r.month as u64) | (r.week as u64) << 8 | (r.wday as u64) << 16 | (r.time as u64) << 24
}

fn unpack(v: u64) -> Rule {
    Rule {
        month: (v & 0xff) as i64,
        week: (v >> 8 & 0xff) as i64,
        wday: (v >> 16 & 0xff) as i64,
        time: (v >> 24) as i64,
    }
}

/// The zone `_tzset` derived, running it first if nobody did.
pub fn zone() -> Zone {
    if !SET.load(Ordering::Acquire) {
        _tzset();
    }
    let rules = match RULE_KIND.load(Ordering::Relaxed) {
        0 => Rules::None,
        1 => Rules::Us,
        _ => {
            Rules::Os { start: unpack(RULES[0].load(Ordering::Relaxed)), end: unpack(RULES[1].load(Ordering::Relaxed)) }
        }
    };
    Zone {
        timezone: i64::from(TIMEZONE.load(Ordering::Relaxed)),
        dstbias: i64::from(DSTBIAS.load(Ordering::Relaxed)),
        daylight: DAYLIGHT.load(Ordering::Relaxed) != 0,
        rules,
    }
}

fn store(z: &Zone) {
    TIMEZONE.store(z.timezone as i32, Ordering::Relaxed);
    DAYLIGHT.store(i32::from(z.daylight), Ordering::Relaxed);
    DSTBIAS.store(z.dstbias as i32, Ordering::Relaxed);
    let kind = match z.rules {
        Rules::None => 0,
        Rules::Us => 1,
        Rules::Os { start, end } => {
            RULES[0].store(pack(&start), Ordering::Relaxed);
            RULES[1].store(pack(&end), Ordering::Relaxed);
            2
        }
    };
    RULE_KIND.store(kind, Ordering::Relaxed);
}

/// The operating system's zone, its names converted with the ANSI code
/// page.
fn from_os() {
    let mut tzi = TimeZoneInformation::default();
    let at = GuestPtr::<TimeZoneInformation>::new(ptr::addr_of(&mut tzi));
    GetTimeZoneInformation(at.addr());
    store(&calendar::zone_from_tzi(&at.read()));
    let names = [field!(at, TimeZoneInformation.standard_name), field!(at, TimeZoneInformation.daylight_name)];
    for (i, src) in names.into_iter().enumerate() {
        let n = WideCharToMultiByte(0, 0, src.addr(), -1, name_addr(i), NAME_LEN as i32 - 1, 0, 0);
        GuestPtr::<u8>::new(name_addr(i)).add(if n > 0 { n as usize - 1 } else { 0 }).write(0);
    }
}

/// `void _tzset(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _tzset() {
    TZNAME[0].store(name_addr(0), Ordering::Relaxed);
    TZNAME[1].store(name_addr(1), Ordering::Relaxed);
    let tz = crate::startup::getenv(c"TZ".as_ptr() as u64);
    let parsed = if tz == 0 { None } else { calendar::parse_tz(crate::ptr::cstr(tz)) };
    match parsed {
        Some((z, std, dst)) => {
            let s = crate::ptr::cstr(tz);
            store(&z);
            set_name(0, &s[..std]);
            set_name(1, &s[dst]);
        }
        None => from_os(),
    }
    SET.store(true, Ordering::Release);
}

/// `long *__timezone(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __timezone() -> u64 {
    TIMEZONE.as_ptr() as u64
}

/// `int *__daylight(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __daylight() -> u64 {
    DAYLIGHT.as_ptr() as u64
}

/// `long *__dstbias(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __dstbias() -> u64 {
    DSTBIAS.as_ptr() as u64
}

/// `char **__tzname(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __tzname() -> u64 {
    if TZNAME[0].load(Ordering::Relaxed) == 0 {
        // The documented PST8PDT defaults until `_tzset` runs.
        set_name(0, b"PST");
        set_name(1, b"PDT");
        TZNAME[0].store(name_addr(0), Ordering::Relaxed);
        TZNAME[1].store(name_addr(1), Ordering::Relaxed);
    }
    TZNAME.as_ptr() as u64
}

fn get_out(out: u64, v: i32) -> i32 {
    if out == 0 {
        return invalid::fail(EINVAL);
    }
    ptr::write_u32(out, v as u32);
    0
}

/// `errno_t _get_timezone(long *seconds)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_timezone(out: u64) -> i32 {
    get_out(out, TIMEZONE.load(Ordering::Relaxed))
}

/// `errno_t _get_daylight(int *hours)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_daylight(out: u64) -> i32 {
    get_out(out, DAYLIGHT.load(Ordering::Relaxed))
}

/// `errno_t _get_dstbias(long *seconds)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_dstbias(out: u64) -> i32 {
    get_out(out, DSTBIAS.load(Ordering::Relaxed))
}

/// `errno_t _get_tzname(size_t *returnValue, char *timeZoneName, size_t
/// sizeInBytes, int index)`: the size the name needs with its terminator,
/// and the name when a buffer is given.
#[unsafe(no_mangle)]
pub extern "C" fn _get_tzname(ret: u64, buf: u64, size: u64, index: i32) -> i32 {
    if ret == 0 || !(0..=1).contains(&index) || (buf == 0 && size != 0) || (buf != 0 && size == 0) {
        return invalid::fail(EINVAL);
    }
    __tzname();
    let name = crate::ptr::cstr(name_addr(index as usize));
    let need = name.len() as u64 + 1;
    ptr::write_u64(ret, need);
    if buf == 0 {
        return 0;
    }
    if need > size {
        ptr::write_u8(buf, 0);
        errno::set(ERANGE);
        return ERANGE;
    }
    ptr::copy(buf, name.as_ptr() as u64, need);
    0
}

// ------------------------------------------------------------- conversions

/// A whole `struct tm` (36 bytes, no padding).
fn write_tm(dst: u64, tm: &Tm) {
    GuestPtr::<Tm>::new(dst).write(*tm);
}

fn read_tm(src: u64) -> Tm {
    GuestPtr::<Tm>::new(src).read()
}

/// The `_s` conversions: `EINVAL` for a NULL pointer (with the handler)
/// or a time outside the range (without), the fields then all -1
/// ("localtime_s", "gmtime_s", Microsoft Learn), in `st` (D154).
fn convert_s(st: State, dst: u64, src: u64, f: impl FnOnce(i64) -> Option<Tm>) -> i32 {
    if dst == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    if src == 0 {
        write_tm(dst, &Tm::INVALID);
        return invalid::fail_in(st, EINVAL);
    }
    match f(ptr::read_u64(src) as i64) {
        Some(tm) => {
            write_tm(dst, &tm);
            0
        }
        None => {
            write_tm(dst, &Tm::INVALID);
            errno::set_in(st, EINVAL);
            EINVAL
        }
    }
}

/// The plain conversions: the thread's `tm`, or NULL with `EINVAL` (a NULL
/// or negative time is an invalid parameter; a time past year 3000 is not).
fn convert(src: u64, f: impl FnOnce(i64) -> Option<Tm>) -> u64 {
    convert_in(State::App, src, f)
}

/// [`convert`] in `st` (D154): `st`'s own `tm` of the thread (D888, r1
/// `buffers-gmtime-*`) and its errors.
fn convert_in(st: State, src: u64, f: impl FnOnce(i64) -> Option<Tm>) -> u64 {
    if src == 0 || (ptr::read_u64(src) as i64) < 0 {
        return invalid::fail_in(st, 0);
    }
    match f(ptr::read_u64(src) as i64) {
        Some(tm) => {
            write_tm(st.tm(), &tm);
            st.tm()
        }
        None => {
            errno::set_in(st, EINVAL);
            0
        }
    }
}

fn gmtime64_in(st: State, src: u64) -> u64 {
    convert_in(st, src, calendar::gmtime)
}

twin! {
    /// `struct tm *_gmtime64(const __time64_t *time)`: the twin fills the
    /// OS state's own `tm` (D888); no time zone is read.
    _gmtime64, _o__gmtime64 => gmtime64_in(src: u64) -> u64
}

/// `errno_t _gmtime64_s(struct tm *tmDest, const __time64_t *time)`
#[unsafe(no_mangle)]
pub extern "C" fn _gmtime64_s(dst: u64, src: u64) -> i32 {
    convert_s(State::App, dst, src, calendar::gmtime)
}

/// `_gmtime64_s`'s OS-mode twin (D154, D887): no time zone is read.
#[unsafe(no_mangle)]
pub extern "C" fn _o__gmtime64_s(dst: u64, src: u64) -> i32 {
    convert_s(State::Os, dst, src, calendar::gmtime)
}

/// `struct tm *_localtime64(const __time64_t *time)`
#[unsafe(no_mangle)]
pub extern "C" fn _localtime64(src: u64) -> u64 {
    let z = zone();
    convert(src, |t| calendar::localtime(t, &z))
}

/// `errno_t _localtime64_s(struct tm *tmDest, const __time64_t *time)`
#[unsafe(no_mangle)]
pub extern "C" fn _localtime64_s(dst: u64, src: u64) -> i32 {
    let z = zone();
    convert_s(State::App, dst, src, |t| calendar::localtime(t, &z))
}

/// `mktime` and `_mkgmtime`: the time, with the caller's `tm` normalized;
/// -1 with `EINVAL` outside the range (the `tm` is then unchanged), in
/// `st` (D154).
fn make(st: State, tm: u64, f: impl FnOnce(&Tm) -> Option<(i64, Tm)>) -> i64 {
    if tm == 0 {
        return invalid::fail_in(st, -1);
    }
    match f(&read_tm(tm)) {
        Some((t, n)) => {
            write_tm(tm, &n);
            t
        }
        None => {
            errno::set_in(st, EINVAL);
            -1
        }
    }
}

/// `__time64_t _mktime64(struct tm *timeptr)`
#[unsafe(no_mangle)]
pub extern "C" fn _mktime64(tm: u64) -> i64 {
    let z = zone();
    make(State::App, tm, |t| calendar::mktime(t, &z))
}

/// `__time64_t _mkgmtime64(struct tm *timeptr)`
#[unsafe(no_mangle)]
pub extern "C" fn _mkgmtime64(tm: u64) -> i64 {
    make(State::App, tm, calendar::mkgmtime)
}

/// `_mkgmtime64`'s OS-mode twin (D154, D887): no time zone is read.
#[unsafe(no_mangle)]
pub extern "C" fn _o__mkgmtime64(tm: u64) -> i64 {
    make(State::Os, tm, calendar::mkgmtime)
}

fn difftime64_in(st: State, end: i64, start: i64) -> f64 {
    if end < 0 || start < 0 {
        return invalid::fail_in(st, 0.0);
    }
    (end - start) as f64
}

twin! {
    /// `double _difftime64(__time64_t end, __time64_t start)`: both must be in
    /// the range `_time64` returns.
    _difftime64, _o__difftime64 => difftime64_in(end: i64, start: i64) -> f64
}

// ------------------------------------------------------------- strftime

/// The program's buffer as `strftime`'s output: each piece copied into it
/// when it is formatted, where it lands (D688 rule 7's streaming sink: the
/// size can be up to `i32::MAX`, so no copy of it is allocated).
struct ProgramBuffer {
    at: GuestPtr<u8>,
    len: usize,
}

impl calendar::Output for ProgramBuffer {
    fn capacity(&self) -> usize {
        self.len
    }

    fn store(&mut self, at: usize, s: &[u8]) {
        ptr::write_bytes(self.at.add(at), s);
    }
}

/// `strftime` into `buf` of `size` bytes; 0 when the result and its
/// terminator do not fit.
fn ftime(buf: u64, size: u64, format: u64, tm: u64) -> u64 {
    if buf == 0 || size == 0 {
        return invalid::fail(0);
    }
    ptr::write_u8(buf, 0);
    if format == 0 || tm == 0 {
        return invalid::fail(0);
    }
    let t = read_tm(tm);
    let z = zone();
    let locale = match crate::locale::state().get(5) {
        crt::locale::Locale::C => TimeLocale::C,
        _ => TimeLocale::EnglishUs,
    };
    let cx = Context {
        locale,
        zone: &z,
        std_name: crate::ptr::cstr(name_addr(0)),
        dst_name: crate::ptr::cstr(name_addr(1)),
    };
    let size = size.min(i32::MAX as u64) as usize;
    let mut out = ProgramBuffer { at: GuestPtr::new(buf), len: size - 1 };
    match calendar::strftime(&mut out, crate::ptr::cstr(format), &t, &cx) {
        Ok(n) => {
            GuestPtr::<u8>::new(buf).add(n).write(0);
            n as u64
        }
        Err(FtimeError::Full) => {
            ptr::write_u8(buf, 0);
            errno::set(ERANGE);
            0
        }
        Err(FtimeError::Invalid) => {
            ptr::write_u8(buf, 0);
            invalid::fail(0)
        }
    }
}

/// `size_t strftime(char *dest, size_t maxsize, const char *format, const
/// struct tm *timeptr)`
#[unsafe(no_mangle)]
pub extern "C" fn strftime(buf: u64, size: u64, format: u64, tm: u64) -> u64 {
    ftime(buf, size, format, tm)
}

/// `size_t wcsftime(wchar_t *dest, size_t maxsize, const wchar_t *format,
/// const struct tm *timeptr)` (D764): `strftime`'s conversions, one at a
/// time, their text widened from the ANSI code page (the zone names'); the
/// format's other characters are copied as they are. 0 when the result and
/// its terminator do not fit (`ERANGE`), as `strftime`.
#[unsafe(no_mangle)]
pub extern "C" fn wcsftime(buf: u64, size: u64, format: u64, tm: u64) -> u64 {
    if buf == 0 || size == 0 {
        return invalid::fail(0);
    }
    let out = GuestPtr::<u16>::new(buf);
    out.write(0);
    if format == 0 || tm == 0 {
        return invalid::fail(0);
    }
    let cap = size.min(i32::MAX as u64);
    let fmt = GuestPtr::<u16>::new(format);
    let (mut i, mut n) = (0usize, 0u64);
    let full = || {
        out.write(0);
        errno::set(ERANGE);
        0
    };
    loop {
        let c = fmt.add(i).read();
        if c == 0 {
            break;
        }
        if c != u16::from(b'%') {
            if n + 1 >= cap {
                return full();
            }
            out.add(n as usize).write(c);
            n += 1;
            i += 1;
            continue;
        }
        // `%`, the `#` flag or an `E`/`O` modifier, then the conversion; a
        // character that is not ASCII is one `strftime` rejects.
        let mut spec = [b'%', 0, 0, 0, 0];
        let mut k = 1;
        i += 1;
        loop {
            let c = fmt.add(i).read();
            spec[k] = if c < 0x80 { c as u8 } else { 0xff };
            k += 1;
            if c == 0 {
                break;
            }
            i += 1;
            if k == 4 || !matches!(c, 0x23 | 0x45 | 0x4f) {
                break;
            }
        }
        spec[k] = 0;
        let mut narrow = [0u8; 256];
        // errno tells an empty conversion (a blank zone name) from a
        // failure; the caller's value stays when there is none.
        let saved = errno::get();
        errno::set(0);
        let m = ftime(ptr::addr_of(&mut narrow), narrow.len() as u64, spec.as_ptr() as u64, tm);
        match errno::get() {
            0 => errno::set(saved),
            ERANGE => return full(),
            _ => {
                out.write(0);
                return 0;
            }
        }
        if m == 0 {
            continue;
        }
        let room = (cap - 1 - n).min(i32::MAX as u64) as i32;
        // 0 units would ask MultiByteToWideChar for the size instead.
        if room == 0 {
            return full();
        }
        let w = crate::imports::MultiByteToWideChar(
            0,
            0,
            narrow.as_ptr() as u64,
            m as i32,
            out.add(n as usize).addr(),
            room,
        );
        if w <= 0 {
            return full();
        }
        n += w as u64;
    }
    out.add(n as usize).write(0);
    n
}

/// `asctime`'s text into `out`, a failure reported in `st` (D154).
fn asctime_buffer(st: State, out: u64, cap: u64, src: u64, wide: bool) -> i32 {
    if out != 0 && cap != 0 {
        if wide {
            ptr::write_u16(out, 0);
        } else {
            ptr::write_u8(out, 0);
        }
    }
    if out == 0 || cap < 26 || src == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let Some(text) = calendar::asctime(&read_tm(src)) else {
        return invalid::fail_in(st, EINVAL);
    };
    for (i, &c) in text.iter().enumerate() {
        if wide {
            GuestPtr::<u16>::new(out).add(i).write(c as u16);
        } else {
            GuestPtr::<u8>::new(out).add(i).write(c);
        }
    }
    0
}
fn asctime_s_in(st: State, out: u64, cap: u64, src: u64) -> i32 {
    asctime_buffer(st, out, cap, src, false)
}
fn wasctime_s_in(st: State, out: u64, cap: u64, src: u64) -> i32 {
    asctime_buffer(st, out, cap, src, true)
}
twin! {
    /// `errno_t asctime_s(char *buffer, size_t size, const struct tm *tm)`
    asctime_s, _o_asctime_s => asctime_s_in(out: u64, cap: u64, src: u64) -> i32
}
twin! {
    /// `errno_t _wasctime_s(wchar_t *buffer, size_t size, const struct tm *tm)`
    _wasctime_s, _o__wasctime_s => wasctime_s_in(out: u64, cap: u64, src: u64) -> i32
}
fn asctime_in(st: State, src: u64) -> u64 {
    let out = st.asctime();
    if asctime_buffer(st, out, 26, src, false) != 0 { 0 } else { out }
}
twin! {
    /// `char *asctime(const struct tm *tm)`: the thread's text buffer; the
    /// twin's is the OS state's own (D888, r1 `buffers-asctime-*`).
    asctime, _o_asctime => asctime_in(src: u64) -> u64
}
fn wasctime_in(st: State, src: u64) -> u64 {
    let out = st.wasctime();
    if asctime_buffer(st, out, 26, src, true) != 0 { 0 } else { out }
}
twin! {
    /// `wchar_t *_wasctime(const struct tm *tm)`: as [`asctime`], wide; the
    /// twin's buffer is the OS state's own (D888, r1 `buffers-wasctime-*`).
    _wasctime, _o__wasctime => wasctime_in(src: u64) -> u64
}

/// `char *_ctime64(const __time64_t *sourceTime)` (D796), Learn "ctime,
/// ...": `asctime(_localtime64(sourceTime))`, so it shares the thread's
/// `tm` with `gmtime` and `localtime` and its text buffer with `asctime`.
/// A NULL or negative time is an invalid parameter (NULL, `EINVAL`); a
/// time past 23:59:59 December 31, 3000 UTC is NULL with `EINVAL` without
/// the handler, as `_localtime64` reports it.
#[unsafe(no_mangle)]
pub extern "C" fn _ctime64(src: u64) -> u64 {
    let tm = _localtime64(src);
    if tm == 0 {
        return 0;
    }
    asctime(tm)
}
