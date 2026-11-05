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

/// The text for `errno` value `e`; "Unknown error" outside the table.
pub fn message(e: i32) -> &'static [u8] {
    usize::try_from(e).ok().and_then(|i| MESSAGES.get(i)).copied().unwrap_or(b"Unknown error\0")
}

#[cfg(test)]
mod tests {
    #[test]
    fn known_and_unknown() {
        assert_eq!(super::message(2), b"No such file or directory\0");
        assert_eq!(super::message(42), b"Illegal byte sequence\0");
        assert_eq!(super::message(43), b"Unknown error\0");
        assert_eq!(super::message(-1), b"Unknown error\0");
    }
}
