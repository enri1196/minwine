//! The CRT's table from a Win32 error code (`_doserrno`) to `errno`
//! (D104, D675 item 7), shared by low-level I/O and the process functions.
//!
//! The codes not listed are `EINVAL`, the table's default. 206 (a name or
//! command line too long) is `ENOENT` (native probe run r2, `errno-long`),
//! 216 (a file that is not an image) takes the default `EINVAL`, and the
//! executable-format codes 11 and 188 to 202 (193 `ERROR_BAD_EXE_FORMAT`
//! among them) are `ENOEXEC`.

pub const ENOENT: i32 = 2;
pub const E2BIG: i32 = 7;
pub const ENOEXEC: i32 = 8;
pub const EBADF: i32 = 9;
pub const ENOMEM: i32 = 12;
pub const EACCES: i32 = 13;
pub const EEXIST: i32 = 17;
pub const EXDEV: i32 = 18;
pub const EINVAL: i32 = 22;
pub const EMFILE: i32 = 24;
pub const ENOSPC: i32 = 28;
pub const EPIPE: i32 = 32;

/// Windows' `errno` for the Win32 error `dos`.
pub fn errno_of(dos: u32) -> i32 {
    match dos {
        2 | 3 | 15 | 18 | 53 | 161 | 206 => ENOENT,
        4 => EMFILE,
        5 | 19 | 32 | 33 | 36 | 65 | 67 | 89 | 108 | 132 | 145 | 158 => EACCES,
        6 | 130 => EBADF,
        8 | 14 => ENOMEM,
        10 => E2BIG,
        11 | 188..=202 => ENOEXEC,
        17 => EXDEV,
        80 | 183 => EEXIST,
        109 => EPIPE,
        112 => ENOSPC,
        _ => EINVAL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_process_codes_of_the_native_runs() {
        // r2/r3 errno family: missing file and path, a directory, a long
        // command line, not an image, a bad environment block.
        assert_eq!(errno_of(2), ENOENT);
        assert_eq!(errno_of(3), ENOENT);
        assert_eq!(errno_of(5), EACCES);
        assert_eq!(errno_of(206), ENOENT);
        assert_eq!(errno_of(216), EINVAL);
        assert_eq!(errno_of(87), EINVAL);
        assert_eq!(errno_of(8), ENOMEM);
        assert_eq!(errno_of(193), ENOEXEC);
        assert_eq!(errno_of(10), E2BIG);
    }

    #[test]
    fn the_io_codes_low_level_io_relies_on() {
        assert_eq!(errno_of(4), EMFILE);
        assert_eq!(errno_of(6), EBADF);
        assert_eq!(errno_of(32), EACCES);
        assert_eq!(errno_of(80), EEXIST);
        assert_eq!(errno_of(183), EEXIST);
        assert_eq!(errno_of(17), EXDEV);
        assert_eq!(errno_of(109), EPIPE);
        assert_eq!(errno_of(112), ENOSPC);
        assert_eq!(errno_of(0), EINVAL);
        assert_eq!(errno_of(u32::MAX), EINVAL);
    }
}
