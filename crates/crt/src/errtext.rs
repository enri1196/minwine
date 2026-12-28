//! The C runtime's `errno` texts (`strerror`, `perror`, `_sys_errlist`),
//! for msvcrt (D178). Each ends with its NUL.

pub const MESSAGES: [&[u8]; 43] = [
    b"No error\0",
    b"Operation not permitted\0",
    b"No such file or directory\0",
    b"No such process\0",
    b"Interrupted function call\0",
    b"Input/output error\0",
    b"No such device or address\0",
    b"Arg list too long\0",
    b"Exec format error\0",
    b"Bad file descriptor\0",
    b"No child processes\0",
    b"Resource temporarily unavailable\0",
    b"Not enough space\0",
    b"Permission denied\0",
    b"Bad address\0",
    b"Unknown error\0",
    b"Resource device\0",
    b"File exists\0",
    b"Improper link\0",
    b"No such device\0",
    b"Not a directory\0",
    b"Is a directory\0",
    b"Invalid argument\0",
    b"Too many open files in system\0",
    b"Too many open files\0",
    b"Inappropriate I/O control operation\0",
    b"Unknown error\0",
    b"File too large\0",
    b"No space left on device\0",
    b"Invalid seek\0",
    b"Read-only file system\0",
    b"Too many links\0",
    b"Broken pipe\0",
    b"Domain error\0",
    b"Result too large\0",
    b"Unknown error\0",
    b"Resource deadlock avoided\0",
    b"Unknown error\0",
    b"Filename too long\0",
    b"No locks available\0",
    b"Function not implemented\0",
    b"Directory not empty\0",
    b"Illegal byte sequence\0",
];

/// Those of 100 to 140, which ucrtbase has and msvcrt has not (native run C26, D1463).
const LATER: [&[u8]; 41] = [
    b"address in use\0",
    b"address not available\0",
    b"address family not supported\0",
    b"connection already in progress\0",
    b"bad message\0",
    b"operation canceled\0",
    b"connection aborted\0",
    b"connection refused\0",
    b"connection reset\0",
    b"destination address required\0",
    b"host unreachable\0",
    b"identifier removed\0",
    b"operation in progress\0",
    b"already connected\0",
    b"too many symbolic link levels\0",
    b"message size\0",
    b"network down\0",
    b"network reset\0",
    b"network unreachable\0",
    b"no buffer space\0",
    b"no message available\0",
    b"no link\0",
    b"no message\0",
    b"no protocol option\0",
    b"no stream resources\0",
    b"not a stream\0",
    b"not connected\0",
    b"state not recoverable\0",
    b"not a socket\0",
    b"not supported\0",
    b"operation not supported\0",
    b"Unknown error\0",
    b"value too large\0",
    b"owner dead\0",
    b"protocol error\0",
    b"protocol not supported\0",
    b"wrong protocol type\0",
    b"stream timeout\0",
    b"timed out\0",
    b"text file busy\0",
    b"operation would block\0",
];

/// The length of the longest text without its NUL.
pub const LONGEST: usize = {
    let (first, later) = (longest(&MESSAGES), longest(&LATER));
    if first > later { first } else { later }
};

const fn longest(texts: &[&[u8]]) -> usize {
    let (mut n, mut i) = (0, 0);
    while i < texts.len() {
        if texts[i].len() - 1 > n {
            n = texts[i].len() - 1;
        }
        i += 1;
    }
    n
}

/// msvcrt's text for `errno` value `e`; "Unknown error" outside the table.
pub fn message(e: i32) -> &'static [u8] {
    usize::try_from(e).ok().and_then(|i| MESSAGES.get(i)).copied().unwrap_or(b"Unknown error\0")
}

/// ucrtbase's text for `errno` value `e`.
pub fn ucrt_message(e: i32) -> &'static [u8] {
    usize::try_from(e.wrapping_sub(100)).ok().and_then(|i| LATER.get(i)).copied().unwrap_or_else(|| message(e))
}

#[cfg(test)]
mod tests {
    #[test]
    fn known_and_unknown() {
        assert_eq!(super::message(2), b"No such file or directory\0");
        assert_eq!(super::message(42), b"Illegal byte sequence\0");
        assert_eq!(super::message(43), b"Unknown error\0");
        assert_eq!(super::message(-1), b"Unknown error\0");
        assert_eq!(super::message(138), b"Unknown error\0");
        assert_eq!(super::ucrt_message(138), b"timed out\0");
        assert_eq!(super::ucrt_message(140), b"operation would block\0");
        assert_eq!(super::LONGEST, "Inappropriate I/O control operation".len());
        for e in [i32::MIN, -1, 0, 2, 42, 99, 141, i32::MAX] {
            assert_eq!(super::ucrt_message(e), super::message(e), "{e}");
        }
    }
}
