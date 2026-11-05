//! The root of a path, for `PathCchSkipRoot` (D179).
//!
//! Supported forms: a drive root (`C:` and `C:\`), a rooted path (`\dir`),
//! and a UNC root (`\\server\share\` or `\\server\share`). The root is the
//! shortest prefix that names the drive, the UNC share or the rooted
//! separator, including one trailing separator when the path has one.
//! Device paths (`\\?\`, `\\.\`) are not modelled: they are reported as
//! having no root, which is a documented limitation of D179.
//!
//! Returns the root length in UTF-16 code units. Zero means no root.

const SEP: u16 = b'\\' as u16;

/// The UTF-16 length of the root of `p`.
pub fn root_len(p: &[u16]) -> usize {
    root_len_by(p.len(), |i| p[i])
}

/// The root length of a path of `n` code units, read through `at` (so the
/// caller can read guest memory without building a slice).
pub fn root_len_by(n: usize, at: impl Fn(usize) -> u16) -> usize {
    let ch = |i: usize| if i < n { at(i) } else { 0 };
    let is_sep = |c: u16| c == SEP;
    if n >= 2 && is_sep(ch(0)) && is_sep(ch(1)) {
        // Device prefixes are not modelled; see the module documentation.
        if n >= 4 && (ch(2) == b'?' as u16 || ch(2) == b'.' as u16) && is_sep(ch(3)) {
            return 0;
        }
        // UNC: server, then share, then one optional trailing separator.
        let mut i = 2;
        while i < n && !is_sep(ch(i)) {
            i += 1;
        }
        if i >= n {
            return n;
        }
        i += 1; // the separator after the server
        while i < n && !is_sep(ch(i)) {
            i += 1;
        }
        if i < n && is_sep(ch(i)) {
            i += 1;
        }
        return i;
    }
    if n >= 2 && ch(1) == b':' as u16 && is_ascii_letter(ch(0)) {
        return if n >= 3 && is_sep(ch(2)) { 3 } else { 2 };
    }
    if n >= 1 && is_sep(ch(0)) {
        return 1;
    }
    0
}

fn is_ascii_letter(c: u16) -> bool {
    (c >= b'A' as u16 && c <= b'Z' as u16) || (c >= b'a' as u16 && c <= b'z' as u16)
}

#[cfg(test)]
mod tests {
    use super::root_len;

    /// The root length of `s`, copied into a fixed buffer (this crate is `no_std`).
    fn root(s: &str) -> usize {
        let mut b = [0u16; 32];
        let mut n = 0;
        for c in s.encode_utf16() {
            b[n] = c;
            n += 1;
        }
        root_len(&b[..n])
    }

    #[test]
    fn drive_roots() {
        assert_eq!(root("C:\\dir\\f"), 3);
        assert_eq!(root("C:\\"), 3);
        assert_eq!(root("c:dir"), 2);
        assert_eq!(root("C:"), 2);
        assert_eq!(root("1:\\x"), 0);
    }

    #[test]
    fn rooted_paths() {
        assert_eq!(root("\\dir"), 1);
        assert_eq!(root("\\"), 1);
        assert_eq!(root("dir\\x"), 0);
        assert_eq!(root(""), 0);
    }

    #[test]
    fn unc_roots() {
        assert_eq!(root("\\\\srv\\share\\x"), 12);
        assert_eq!(root("\\\\srv\\share"), 11);
        assert_eq!(root("\\\\srv"), 5);
        assert_eq!(root("\\\\srv\\share\\"), 12);
    }

    #[test]
    fn device_prefixes_have_no_modelled_root() {
        assert_eq!(root("\\\\?\\C:\\x"), 0);
        assert_eq!(root("\\\\.\\pipe\\x"), 0);
    }
}
