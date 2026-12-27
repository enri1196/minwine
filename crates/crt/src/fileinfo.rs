//! UCRT's low-level open flags and `struct _stat64`'s values, without guest
//! memory (D178). The DLL turns these into `CreateFileW` arguments and fills
//! the public structure (`crate::abi::Stat64`) through its own pointers.

/// `_open` access and creation bits (`fcntl.h`).
pub mod oflag {
    pub const RDONLY: i32 = 0x0000;
    pub const WRONLY: i32 = 0x0001;
    pub const RDWR: i32 = 0x0002;
    pub const APPEND: i32 = 0x0008;
    pub const RANDOM: i32 = 0x0010;
    pub const SEQUENTIAL: i32 = 0x0020;
    pub const TEMPORARY: i32 = 0x0040;
    pub const NOINHERIT: i32 = 0x0080;
    pub const CREAT: i32 = 0x0100;
    pub const TRUNC: i32 = 0x0200;
    pub const EXCL: i32 = 0x0400;
    pub const SHORT_LIVED: i32 = 0x1000;
    pub const OBTAIN_DIR: i32 = 0x2000;
    pub const TEXT: i32 = 0x4000;
    pub const BINARY: i32 = 0x8000;
    pub const WTEXT: i32 = 0x10000;
    pub const U16TEXT: i32 = 0x20000;
    pub const U8TEXT: i32 = 0x40000;
}

/// `_sopen_s` sharing modes (`share.h`).
pub mod share {
    pub const DENYRW: i32 = 0x10;
    pub const DENYWR: i32 = 0x20;
    pub const DENYRD: i32 = 0x30;
    pub const DENYNO: i32 = 0x40;
    /// `_SH_SECURE`: others may read a file opened only for reading, and
    /// nothing else (D958).
    pub const SECURE: i32 = 0x80;
}

/// `_S_IREAD` and `_S_IWRITE`, the `pmode` bits.
pub const S_IREAD: i32 = 0x0100;
pub const S_IWRITE: i32 = 0x0080;

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const DELETE: u32 = 0x0001_0000;
const FILE_SHARE_READ: u32 = 0x1;
const FILE_SHARE_WRITE: u32 = 0x2;
const CREATE_NEW: u32 = 1;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const OPEN_ALWAYS: u32 = 4;
const TRUNCATE_EXISTING: u32 = 5;
const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const FILE_ATTRIBUTE_TEMPORARY: u32 = 0x100;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
const FILE_FLAG_SEQUENTIAL_SCAN: u32 = 0x0800_0000;
const FILE_FLAG_RANDOM_ACCESS: u32 = 0x1000_0000;

/// What `CreateFileW` gets for an `_open`/`_sopen_s` call.
#[derive(Debug, PartialEq, Eq)]
pub struct CreateArgs {
    pub access: u32,
    pub share: u32,
    pub disposition: u32,
    pub attributes: u32,
    pub inherit: bool,
}

/// The `CreateFileW` arguments for `oflag`, `shflag` and `pmode` (after the
/// `_umask` mask), or `None` for an invalid combination: an access mode
/// other than read, write or both, or an unknown sharing mode
/// ("_open, _wopen", "_sopen_s, _wsopen_s", Microsoft Learn).
pub fn create_args(oflag: i32, shflag: i32, pmode: i32) -> Option<CreateArgs> {
    let mut access = match oflag & 3 {
        oflag::RDONLY => GENERIC_READ,
        oflag::WRONLY => GENERIC_WRITE,
        oflag::RDWR => GENERIC_READ | GENERIC_WRITE,
        _ => return None,
    };
    let share = match shflag {
        share::DENYRW => 0,
        share::DENYWR => FILE_SHARE_READ,
        share::DENYRD => FILE_SHARE_WRITE,
        share::DENYNO => FILE_SHARE_READ | FILE_SHARE_WRITE,
        share::SECURE if access == GENERIC_READ => FILE_SHARE_READ,
        share::SECURE => 0,
        _ => return None,
    };
    let disposition = match oflag & (oflag::CREAT | oflag::EXCL | oflag::TRUNC) {
        x if x & (oflag::CREAT | oflag::EXCL) == oflag::CREAT | oflag::EXCL => CREATE_NEW,
        x if x == oflag::CREAT | oflag::TRUNC => CREATE_ALWAYS,
        oflag::CREAT => OPEN_ALWAYS,
        x if x & oflag::TRUNC != 0 => TRUNCATE_EXISTING,
        _ => OPEN_EXISTING,
    };
    let mut attributes = FILE_ATTRIBUTE_NORMAL;
    if oflag & oflag::CREAT != 0 && pmode & S_IWRITE == 0 {
        attributes = FILE_ATTRIBUTE_READONLY;
    }
    if oflag & oflag::SHORT_LIVED != 0 {
        attributes |= FILE_ATTRIBUTE_TEMPORARY;
    }
    if oflag & oflag::TEMPORARY != 0 {
        attributes |= FILE_FLAG_DELETE_ON_CLOSE;
        access |= DELETE;
    }
    if oflag & oflag::OBTAIN_DIR != 0 {
        attributes |= FILE_FLAG_BACKUP_SEMANTICS;
    }
    if oflag & oflag::SEQUENTIAL != 0 {
        attributes |= FILE_FLAG_SEQUENTIAL_SCAN;
    } else if oflag & oflag::RANDOM != 0 {
        attributes |= FILE_FLAG_RANDOM_ACCESS;
    }
    Some(CreateArgs { access, share, disposition, attributes, inherit: oflag & oflag::NOINHERIT == 0 })
}

/// `st_mode`'s bits (`sys/stat.h`). The structures themselves are
/// [`crate::abi::Stat64`] and its relatives.
pub mod stat {
    pub const S_IFIFO: u16 = 0x1000;
    pub const S_IFCHR: u16 = 0x2000;
    pub const S_IFDIR: u16 = 0x4000;
    pub const S_IFREG: u16 = 0x8000;
    pub const S_IREAD: u16 = 0x0100;
    pub const S_IWRITE: u16 = 0x0080;
    pub const S_IEXEC: u16 = 0x0040;
}

/// `st_mode` for a file or directory with attributes `attributes`, named
/// with extension `ext` (lowercase, without the dot): the owner's read,
/// write (unless read-only) and execute (directories and `.exe`, `.com`,
/// `.bat`, `.cmd`) bits, copied to group and other ("_stat functions",
/// Microsoft Learn).
pub fn mode(attributes: u32, ext: &[u8]) -> u16 {
    let dir = attributes & 0x10 != 0;
    let mut owner = stat::S_IREAD;
    if attributes & FILE_ATTRIBUTE_READONLY == 0 {
        owner |= stat::S_IWRITE;
    }
    if dir || matches!(ext, b"exe" | b"com" | b"bat" | b"cmd") {
        owner |= stat::S_IEXEC;
    }
    let kind = if dir { stat::S_IFDIR } else { stat::S_IFREG };
    kind | owner | (owner >> 3) | (owner >> 6)
}

/// Seconds since 1970 of a `FILETIME` value (100 ns ticks since 1601),
/// rounded toward negative infinity.
pub fn unix_time(ft: u64) -> i64 {
    (ft as i64 - crate::time::UNIX_EPOCH as i64).div_euclid(crate::time::TICKS_PER_SECOND as i64)
}

/// The `FILETIME` value of `t` seconds since 1970, or `None` for a time
/// before 1970 or past `_MAX__TIME64_T`.
pub fn filetime(t: i64) -> Option<u64> {
    if !(0..=crate::time::MAX_TIME64).contains(&t) {
        return None;
    }
    Some(t as u64 * crate::time::TICKS_PER_SECOND + crate::time::UNIX_EPOCH)
}

/// A `time_t` as `__time32_t`: -1 when it does not fit (D892's rule,
/// inferred: the "no time" value).
pub fn time32(t: i64) -> i32 {
    i32::try_from(t).unwrap_or(-1)
}

/// The `X`s `_mktemp_s` replaces: the template's last six characters.
pub const MKTEMP_XS: usize = 6;

/// `_mktemp_s`'s template check (D796, Learn "_mktemp_s, _wmktemp_s"):
/// `len` is the template's length measured up to `size` units (equal to
/// `size` when it is not terminated within it), `xs` how many of its last
/// [`MKTEMP_XS`] units are uppercase `X`. The form is `baseXXXXXX`, and a
/// size at or below the number of `X`s is `EINVAL`; an unterminated
/// template counts as the wrong form (inferred: Learn names no such row).
/// The index of the first `X`, or `None` for `EINVAL`.
pub fn mktemp_template(len: u64, size: u64, xs: usize) -> Option<usize> {
    if size <= MKTEMP_XS as u64 || len >= size || len < MKTEMP_XS as u64 || xs != MKTEMP_XS {
        return None;
    }
    Some(len as usize - MKTEMP_XS)
}

/// The five digits after `_mktemp_s`'s letter: Learn's "unique number that
/// identifies ... the calling thread", here the thread id modulo 100000,
/// zero-padded (the exact derivation on Windows is not observed).
pub fn mktemp_digits(id: u32) -> [u8; 5] {
    let mut d = [b'0'; 5];
    let mut v = id % 100_000;
    for slot in d.iter_mut().rev() {
        *slot = b'0' + (v % 10) as u8;
        v /= 10;
    }
    d
}

/// The four characters before the dot of a `tmpnam_s` (`wide` false) or
/// `_wtmpnam_s` name (D897). r3 shows a stem of a letter, a digit and two
/// letters (`form=class:a9aa.9`) that holds no form of the process id and
/// differs between the widths (`tmpnam-wide-stem-vs-narrow other`). How
/// Windows derives it is not observed: here a width letter (`s` narrow, `t`
/// wide), then nine minus the process id's last decimal digit (so a small
/// id does not show as itself) and two letters from the rest of it
/// (inferred; names that exist are skipped anyway).
pub fn tmpnam_stem(pid: u32, wide: bool) -> [u8; 4] {
    let rest = pid / 10;
    [if wide { b't' } else { b's' }, b'9' - (pid % 10) as u8, b'a' + (rest % 26) as u8, b'a' + (rest / 26 % 26) as u8]
}

/// `n` in decimal, in the last bytes of the array from the index returned
/// (`_tempnam`'s number, D1271).
pub fn decimal(mut n: u32) -> ([u8; 10], usize) {
    let mut d = [b'0'; 10];
    let mut at = d.len();
    loop {
        at -= 1;
        d[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            return (d, at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_digits() {
        for (n, text) in [(0, "0"), (7, "7"), (10, "10"), (4096, "4096"), (u32::MAX, "4294967295")] {
            let (d, at) = decimal(n);
            assert_eq!(&d[at..], text.as_bytes());
        }
    }

    /// r3's class pattern for both widths, the widths' stems apart.
    #[test]
    fn tmpnam_stems_follow_the_r3_pattern() {
        for pid in [4, 1234, 7000, 65_532, u32::MAX] {
            for wide in [false, true] {
                let s = tmpnam_stem(pid, wide);
                assert!(s[0].is_ascii_lowercase() && s[1].is_ascii_digit(), "{pid}");
                assert!(s[2].is_ascii_lowercase() && s[3].is_ascii_lowercase(), "{pid}");
            }
            assert_ne!(tmpnam_stem(pid, false), tmpnam_stem(pid, true));
        }
    }

    #[test]
    fn mktemp_checks_the_template() {
        // "fnXXXXXX" (8) in 9 units: the X's start at 2.
        assert_eq!(mktemp_template(8, 9, 6), Some(2));
        assert_eq!(mktemp_template(6, 7, 6), Some(0));
        // Unterminated, too few X's, a size at or below the X's.
        assert_eq!(mktemp_template(8, 8, 6), None);
        assert_eq!(mktemp_template(8, 9, 5), None);
        assert_eq!(mktemp_template(5, 9, 5), None);
        assert_eq!(mktemp_template(6, 6, 6), None);
        assert_eq!(mktemp_digits(3188), *b"03188");
        assert_eq!(mktemp_digits(1_234_567), *b"34567");
        assert_eq!(mktemp_digits(0), *b"00000");
    }

    #[test]
    fn open_flags_become_create_arguments() {
        let a = create_args(oflag::RDONLY, share::DENYNO, 0).unwrap();
        assert_eq!(
            a,
            CreateArgs { access: GENERIC_READ, share: 3, disposition: OPEN_EXISTING, attributes: 0x80, inherit: true }
        );
        let a = create_args(oflag::WRONLY | oflag::CREAT | oflag::TRUNC, share::DENYWR, S_IREAD | S_IWRITE).unwrap();
        assert_eq!((a.access, a.share, a.disposition, a.attributes), (GENERIC_WRITE, 1, CREATE_ALWAYS, 0x80));
        let a = create_args(oflag::RDWR | oflag::CREAT | oflag::EXCL, share::DENYRW, S_IREAD).unwrap();
        assert_eq!((a.disposition, a.attributes, a.share), (CREATE_NEW, FILE_ATTRIBUTE_READONLY, 0));
        let a = create_args(oflag::RDWR | oflag::CREAT, share::DENYRD, S_IWRITE).unwrap();
        assert_eq!((a.disposition, a.share), (OPEN_ALWAYS, 2));
        let a = create_args(oflag::WRONLY | oflag::TRUNC, share::DENYNO, 0).unwrap();
        assert_eq!(a.disposition, TRUNCATE_EXISTING);
        let a = create_args(oflag::RDWR | oflag::TEMPORARY | oflag::SEQUENTIAL | oflag::NOINHERIT, share::DENYNO, 0)
            .unwrap();
        assert_eq!(a.access, GENERIC_READ | GENERIC_WRITE | DELETE);
        assert_eq!(a.attributes, 0x80 | FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_SEQUENTIAL_SCAN);
        assert!(!a.inherit);
        assert_eq!(create_args(3, share::DENYNO, 0), None);
        assert_eq!(create_args(0, 0, 0), None);
        assert_eq!(create_args(0, 0x50, 0), None);
    }

    /// D958: `_SH_SECURE` shares reading with a file opened only for
    /// reading, and nothing with one opened for writing.
    #[test]
    fn sh_secure_shares_reading_with_readers_only() {
        assert_eq!(create_args(oflag::RDONLY, share::SECURE, 0).unwrap().share, FILE_SHARE_READ);
        assert_eq!(create_args(oflag::WRONLY, share::SECURE, 0).unwrap().share, 0);
        assert_eq!(create_args(oflag::RDWR | oflag::CREAT, share::SECURE, S_IWRITE).unwrap().share, 0);
        assert_eq!(create_args(oflag::BINARY, 0x80 | share::DENYNO, 0), None);
    }

    #[test]
    fn modes_and_times() {
        assert_eq!(mode(0x20, b"txt"), 0x8000 | 0x180 | 0x30 | 0x6);
        assert_eq!(mode(0x21, b"txt"), 0x8000 | 0x100 | 0x20 | 0x4);
        assert_eq!(mode(0x10, b""), 0x4000 | 0x1c0 | 0x38 | 0x7);
        assert_eq!(mode(0x80, b"exe"), 0x81ff);
        assert_eq!(unix_time(crate::time::UNIX_EPOCH), 0);
        assert_eq!(unix_time(crate::time::UNIX_EPOCH - 1), -1);
        assert_eq!(unix_time(crate::time::UNIX_EPOCH + 15_000_000), 1);
        assert_eq!((time32(5), time32(1 << 31), time32(i64::MIN)), (5, -1, -1));
        assert_eq!(filetime(1), Some(crate::time::UNIX_EPOCH + 10_000_000));
        assert_eq!(filetime(-1), None);
        assert_eq!(filetime(crate::time::MAX_TIME64 + 1), None);
    }
}
