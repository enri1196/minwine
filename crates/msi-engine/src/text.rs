//! Where the engine writes text, and the small string rules the grammars
//! share.

/// Receives text, piece by piece. The guest writes into its own buffers;
/// the host tests into a `String`.
pub trait Sink {
    fn push_str(&mut self, s: &str);
}

/// A sink that keeps only whether anything non-empty was written, and how
/// many bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count(pub usize);

impl Sink for Count {
    fn push_str(&mut self, s: &str) {
        self.0 += s.len();
    }
}

/// A fixed buffer of `N` bytes: what fits, and whether anything did not.
#[derive(Clone, Debug)]
pub struct Fixed<const N: usize> {
    bytes: [u8; N],
    len: usize,
    overflow: bool,
}

impl<const N: usize> Default for Fixed<N> {
    fn default() -> Self {
        Fixed { bytes: [0; N], len: 0, overflow: false }
    }
}

impl<const N: usize> Fixed<N> {
    /// The text written, or `None` if some of it did not fit.
    pub fn get(&self) -> Option<&str> {
        if self.overflow {
            return None;
        }
        // Only whole `&str`s are copied in, so the bytes are UTF-8.
        core::str::from_utf8(&self.bytes[..self.len]).ok()
    }
}

impl<const N: usize> Sink for Fixed<N> {
    fn push_str(&mut self, s: &str) {
        if self.overflow || s.len() > N - self.len {
            self.overflow = true;
            return;
        }
        self.bytes[self.len..self.len + s.len()].copy_from_slice(s.as_bytes());
        self.len += s.len();
    }
}

/// ASCII case-insensitive equality, the rule of the grammars' keywords.
pub fn eq_ignore_case(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}
