//! The text of a C runtime error, as msvcrt's `_amsg_exit` writes it
//! before it ends the process (D118).
//!
//! A runtime error `n` is reported as `R6` followed by `n` in three
//! digits (`R6008` for 8). The descriptions are those of Microsoft
//! Learn's "C Runtime errors" pages (R6002 to R6032); a number without a
//! documented description gets the banner and its number only.

/// The documented description of runtime error `n`, without the `- `.
pub fn description(n: i32) -> Option<&'static str> {
    Some(match n {
        2 => "floating-point support not loaded",
        8 => "not enough space for arguments",
        9 => "not enough space for environment",
        16 => "not enough space for thread data",
        17 => "unexpected multithread lock error",
        18 => "unexpected heap error",
        19 => "unable to open console device",
        24 => "not enough space for _onexit/atexit table",
        25 => "pure virtual function call",
        26 => "not enough space for stdio initialization",
        27 => "not enough space for lowio initialization",
        28 => "unable to initialize heap",
        30 => "CRT not initialized",
        31 => "Attempt to initialize the CRT more than once.",
        32 => "not enough space for locale information",
        _ => return None,
    })
}

/// Write the report of runtime error `n` to `out` in pieces:
/// `\r\nruntime error R6nnn\r\n`, then `- description\r\n` when the
/// number has one. A number outside 0 to 999 is written in full.
pub fn report(n: i32, mut out: impl FnMut(&[u8])) {
    out(b"\r\nruntime error R6");
    let mut digits = [0u8; 11];
    let mut len = 0;
    let mut v = n.unsigned_abs();
    loop {
        digits[digits.len() - 1 - len] = b'0' + (v % 10) as u8;
        len += 1;
        v /= 10;
        // Three digits at least, except after a sign.
        if v == 0 && (len >= 3 || n < 0) {
            break;
        }
    }
    if n < 0 {
        out(b"-");
    }
    out(&digits[digits.len() - len..]);
    out(b"\r\n");
    if let Some(d) = description(n) {
        out(b"- ");
        out(d.as_bytes());
        out(b"\r\n");
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn text(n: i32) -> Vec<u8> {
        let mut v = Vec::new();
        report(n, |b| v.extend_from_slice(b));
        v
    }

    #[test]
    fn documented_errors_have_their_description() {
        assert_eq!(text(8), b"\r\nruntime error R6008\r\n- not enough space for arguments\r\n");
        assert_eq!(text(17), b"\r\nruntime error R6017\r\n- unexpected multithread lock error\r\n");
        assert_eq!(text(32), b"\r\nruntime error R6032\r\n- not enough space for locale information\r\n");
    }

    #[test]
    fn other_numbers_get_the_banner_only() {
        assert_eq!(text(0), b"\r\nruntime error R6000\r\n");
        assert_eq!(text(99), b"\r\nruntime error R6099\r\n");
        assert_eq!(text(1234), b"\r\nruntime error R61234\r\n");
        assert_eq!(text(-5), b"\r\nruntime error R6-5\r\n");
        assert_eq!(text(i32::MIN), b"\r\nruntime error R6-2147483648\r\n");
    }
}
