//! msvcrt's time (D177, D178): the UTC clock through kernelbase, and
//! calendar time over `crt::calendar` with msvcrt's own zone state.
//!
//! `_tzset` reads `TZ` from msvcrt's environment, else the operating
//! system's zone, into `_timezone` (a data export) and the daylight rules
//! ("_tzset", Microsoft Learn). `_localtime64` and `_mktime64` run it once
//! if the program did not. The three conversions share one `tm` per
//! thread. msvcrt has no invalid-parameter handler ABI here (D177): a bad
//! argument sets `EINVAL`.

use core::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use nt_types::Ptr;

use crt::calendar::{self, Context, FtimeError, TimeLocale, Tm, Zone};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::TimeZoneInformation;

use crate::errno::{self, EINVAL, ERANGE, Ptd};
use crate::imports::{GetTimeZoneInformation, WideCharToMultiByte};

#[unsafe(no_mangle)]
pub extern "C" fn _time64(out: Ptr) -> i64 {
    let out = nt_types::wide(out);
    let mut ticks = 0u64;
    crate::imports::GetSystemTimeAsFileTime(&mut ticks as *mut u64 as u64);
    let seconds = crt::time::filetime_to_time64(ticks).unwrap_or(-1);
    if out != 0 {
        ptr::write_u64(out, seconds as u64);
    }
    seconds
}

/// `long _timezone`: PST8PDT's 28800 until `_tzset` runs.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _timezone: AtomicI32 = AtomicI32::new(28_800);

/// The rest of the zone, behind a lock-free snapshot: written once per
/// `_tzset`.
static ZONE: [core::sync::atomic::AtomicU64; 6] = [const { core::sync::atomic::AtomicU64::new(0) }; 6];
static SET: AtomicBool = AtomicBool::new(false);
/// The standard and daylight names for `%Z`.
static NAMES: [[core::sync::atomic::AtomicU64; 8]; 2] =
    [const { [const { core::sync::atomic::AtomicU64::new(0) }; 8] }; 2];

pub fn name_addr(i: usize) -> u64 {
    NAMES[i].as_ptr() as u64
}

fn set_name(i: usize, s: &[u8]) {
    let n = s.len().min(63);
    ptr::copy(name_addr(i), s.as_ptr() as u64, n as u64);
    GuestPtr::<u8>::new(name_addr(i)).add(n).write(0);
}

fn save(z: &Zone) {
    _timezone.store(z.timezone as i32, Ordering::Relaxed);
    let (kind, a, b) = match z.rules {
        calendar::Rules::None => (0u64, None, None),
        calendar::Rules::Us => (1, None, None),
        calendar::Rules::Os { start, end } => (2, Some(start), Some(end)),
    };
    let pack = |r: Option<calendar::Rule>| {
        r.map_or(0, |r| (r.month as u64) | (r.week as u64) << 8 | (r.wday as u64) << 16 | (r.time as u64) << 24)
    };
    ZONE[0].store(z.dstbias as u64, Ordering::Relaxed);
    ZONE[1].store(u64::from(z.daylight), Ordering::Relaxed);
    ZONE[2].store(kind, Ordering::Relaxed);
    ZONE[3].store(pack(a), Ordering::Relaxed);
    ZONE[4].store(pack(b), Ordering::Relaxed);
}

pub fn zone() -> Zone {
    if !SET.load(Ordering::Acquire) {
        _tzset();
    }
    let unpack = |v: u64| calendar::Rule {
        month: (v & 0xff) as i64,
        week: (v >> 8 & 0xff) as i64,
        wday: (v >> 16 & 0xff) as i64,
        time: (v >> 24) as i64,
    };
    let rules = match ZONE[2].load(Ordering::Relaxed) {
        0 => calendar::Rules::None,
        1 => calendar::Rules::Us,
        _ => calendar::Rules::Os {
            start: unpack(ZONE[3].load(Ordering::Relaxed)),
            end: unpack(ZONE[4].load(Ordering::Relaxed)),
        },
    };
    Zone {
        timezone: i64::from(_timezone.load(Ordering::Relaxed)),
        dstbias: ZONE[0].load(Ordering::Relaxed) as i64,
        daylight: ZONE[1].load(Ordering::Relaxed) != 0,
        rules,
    }
}

fn cstr<'a>(addr: u64) -> &'a [u8] {
    ptr::bytes(addr, ptr::strlen(addr))
}

/// `void _tzset(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _tzset() {
    let tz = crate::startup::getenv(nt_types::narrow(c"TZ".as_ptr() as u64));
    match (tz != 0).then(|| calendar::parse_tz(cstr(tz))).flatten() {
        Some((z, std, dst)) => {
            save(&z);
            set_name(0, &cstr(tz)[..std]);
            set_name(1, &cstr(tz)[dst]);
        }
        None => {
            let mut tzi = TimeZoneInformation::default();
            let at = GuestPtr::<TimeZoneInformation>::new(ptr::addr_of(&mut tzi));
            GetTimeZoneInformation(at.addr());
            save(&calendar::zone_from_tzi(&at.read()));
            let names = [field!(at, TimeZoneInformation.standard_name), field!(at, TimeZoneInformation.daylight_name)];
            for (i, src) in names.into_iter().enumerate() {
                let n = WideCharToMultiByte(0, 0, src.addr(), -1, name_addr(i), 63, 0, 0);
                GuestPtr::<u8>::new(name_addr(i)).add(if n > 0 { n as usize - 1 } else { 0 }).write(0);
            }
        }
    }
    SET.store(true, Ordering::Release);
}

fn convert(src: u64, f: impl FnOnce(i64) -> Option<Tm>) -> u64 {
    if src == 0 {
        errno::set(EINVAL);
        return 0;
    }
    match f(ptr::read_u64(src) as i64) {
        Some(tm) => {
            let out = field!(errno::ptd(), Ptd.tm);
            out.write(tm);
            out.addr()
        }
        None => {
            errno::set(EINVAL);
            0
        }
    }
}

/// `struct tm *_gmtime64(const __time64_t *time)`: NULL with `EINVAL`
/// before 1970 or after year 3000.
#[unsafe(no_mangle)]
pub extern "C" fn _gmtime64(src: Ptr) -> u64 {
    let src = nt_types::wide(src);
    convert(src, calendar::gmtime)
}

/// `struct tm *_localtime64(const __time64_t *time)`
#[unsafe(no_mangle)]
pub extern "C" fn _localtime64(src: Ptr) -> u64 {
    let src = nt_types::wide(src);
    let z = zone();
    convert(src, |t| calendar::localtime(t, &z))
}

/// `__time64_t _mktime64(struct tm *timeptr)`: -1 outside the range.
#[unsafe(no_mangle)]
pub extern "C" fn _mktime64(tm: Ptr) -> i64 {
    let tm = nt_types::wide(tm);
    if tm == 0 {
        errno::set(EINVAL);
        return -1;
    }
    let tm = GuestPtr::<Tm>::new(tm);
    match calendar::mktime(&tm.read(), &zone()) {
        Some((t, n)) => {
            tm.write(n);
            t
        }
        None => -1,
    }
}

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

/// `size_t strftime(char *dest, size_t maxsize, const char *format, const
/// struct tm *timeptr)`: 0 when the result and its terminator do not fit
/// (`ERANGE`) or an argument is bad (`EINVAL`).
#[unsafe(no_mangle)]
pub extern "C" fn strftime(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr) -> u64 {
    let buf = nt_types::wide(buf);
    let size = nt_types::wide(size);
    let format = nt_types::wide(format);
    let tm = nt_types::wide(tm);
    if buf == 0 || size == 0 || format == 0 || tm == 0 {
        errno::set(EINVAL);
        return 0;
    }
    let t = GuestPtr::<Tm>::new(tm).read();
    let z = zone();
    let locale =
        if crate::locale::state().get(5) == crt::locale::Locale::C { TimeLocale::C } else { TimeLocale::EnglishUs };
    let cx = Context { locale, zone: &z, std_name: cstr(name_addr(0)), dst_name: cstr(name_addr(1)), legacy: true };
    let size = size.min(i32::MAX as u64) as usize;
    let mut out = ProgramBuffer { at: GuestPtr::new(buf), len: size - 1 };
    match calendar::strftime(&mut out, cstr(format), &t, &cx) {
        Ok(n) => {
            GuestPtr::<u8>::new(buf).add(n).write(0);
            n as u64
        }
        Err(e) => {
            ptr::write_u8(buf, 0);
            errno::set(if e == FtimeError::Full { ERANGE } else { EINVAL });
            0
        }
    }
}
