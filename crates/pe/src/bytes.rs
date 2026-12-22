//! A laid-out image as the directory readers see it: bytes at RVAs, in
//! memory ([`crate::map`]) or read from the file where a reader looks
//! ([`FileBytes`], D1064).

use std::cell::{Cell, OnceCell};

use crate::{Image, MAX_NAME_LEN, PeError, layout};

/// The bytes of a laid-out image (RVA = offset).
pub trait ImageBytes {
    /// `SizeOfImage`.
    fn size(&self) -> usize;
    /// The bytes from `rva` on, as many as lie together in memory: empty
    /// only at and past the image's end.
    fn at_rva(&self, rva: usize) -> &[u8];
}

impl ImageBytes for [u8] {
    fn size(&self) -> usize {
        self.len()
    }
    fn at_rva(&self, rva: usize) -> &[u8] {
        self.get(rva..).unwrap_or_default()
    }
}

impl ImageBytes for Vec<u8> {
    fn size(&self) -> usize {
        self.len()
    }
    fn at_rva(&self, rva: usize) -> &[u8] {
        self.get(rva..).unwrap_or_default()
    }
}

/// The part of the image [`FileBytes`] reads at once.
const CHUNK: usize = 16 << 10;

/// A laid-out image whose bytes are read from its file, in chunks, when a
/// reader first looks at them: what the loader needs of a DLL whose sections
/// it maps is a small part of it (D1064). Every byte is what [`crate::map`]
/// would hold there. A read that fails gives zeros and is remembered: check
/// [`FileBytes::intact`] before relying on anything read.
pub struct FileBytes<R> {
    read: R,
    plan: Vec<(usize, usize, usize)>,
    size: usize,
    chunks: Vec<OnceCell<Box<[u8]>>>,
    failed: Cell<bool>,
}

impl<R> std::fmt::Debug for FileBytes<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileBytes").field("size", &self.size).field("failed", &self.failed).finish_non_exhaustive()
    }
}

impl<R: Fn(usize, &mut [u8]) -> bool> FileBytes<R> {
    /// The image `image` describes, in a file of `file_len` bytes. `read`
    /// fills a buffer from a file offset and says whether it could.
    pub fn new(image: &Image, file_len: usize, read: R) -> Self {
        let size = image.size_of_image as usize;
        let mut chunks = Vec::new();
        chunks.resize_with(size.div_ceil(CHUNK), OnceCell::new);
        FileBytes { read, plan: layout(image, file_len), size, chunks, failed: Cell::new(false) }
    }

    /// Whether every read so far succeeded.
    pub fn intact(&self) -> bool {
        !self.failed.get()
    }

    fn chunk(&self, i: usize) -> &[u8] {
        self.chunks[i].get_or_init(|| {
            let start = i * CHUNK;
            let mut out = vec![0u8; CHUNK.min(self.size - start)].into_boxed_slice();
            let end = start + out.len();
            for &(dst, src, n) in &self.plan {
                let (a, b) = (dst.max(start), (dst + n).min(end));
                if a < b && !(self.read)(src + (a - dst), &mut out[a - start..b - start]) {
                    self.failed.set(true);
                }
            }
            out
        })
    }

    /// Change bytes of the image as read here (the file stays as it is).
    pub fn write(&mut self, rva: usize, bytes: &[u8]) -> bool {
        if rva.checked_add(bytes.len()).is_none_or(|e| e > self.size) {
            return false;
        }
        let mut done = 0;
        while done < bytes.len() {
            let at = rva + done;
            self.chunk(at / CHUNK);
            let chunk = self.chunks[at / CHUNK].get_mut().expect("just read");
            let to = &mut chunk[at % CHUNK..];
            let n = to.len().min(bytes.len() - done);
            to[..n].copy_from_slice(&bytes[done..done + n]);
            done += n;
        }
        true
    }
}

impl<R: Fn(usize, &mut [u8]) -> bool> ImageBytes for FileBytes<R> {
    fn size(&self) -> usize {
        self.size
    }
    fn at_rva(&self, rva: usize) -> &[u8] {
        if rva >= self.size {
            return &[];
        }
        &self.chunk(rva / CHUNK)[rva % CHUNK..]
    }
}

// Bounds-checked readers.

fn array_at<const N: usize>(m: &(impl ImageBytes + ?Sized), rva: u32) -> Option<[u8; N]> {
    let (at, first) = (rva as usize, m.at_rva(rva as usize));
    if let Some(b) = first.first_chunk::<N>() {
        return Some(*b);
    }
    let mut out = [0u8; N];
    let mut done = 0;
    while done < N {
        let part = m.at_rva(at + done);
        let n = part.len().min(N - done);
        if n == 0 {
            return None;
        }
        out[done..done + n].copy_from_slice(&part[..n]);
        done += n;
    }
    Some(out)
}

pub(crate) fn u16_at(m: &(impl ImageBytes + ?Sized), rva: u32) -> Option<u16> {
    array_at(m, rva).map(u16::from_le_bytes)
}

pub(crate) fn u32_at(m: &(impl ImageBytes + ?Sized), rva: u32) -> Option<u32> {
    array_at(m, rva).map(u32::from_le_bytes)
}

pub(crate) fn u64_at(m: &(impl ImageBytes + ?Sized), rva: u32) -> Option<u64> {
    array_at(m, rva).map(u64::from_le_bytes)
}

/// `len` bytes from `rva`.
pub fn bytes_at(m: &(impl ImageBytes + ?Sized), rva: u32, len: usize) -> Option<Vec<u8>> {
    let end = (rva as usize).checked_add(len).filter(|&e| e <= m.size())?;
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        let part = m.at_rva(rva as usize + out.len());
        out.extend_from_slice(&part[..part.len().min(len - out.len())]);
    }
    debug_assert_eq!(rva as usize + out.len(), end);
    Some(out)
}

/// How many printable ASCII bytes (`0x21..=0x7E`) `bytes` starts with.
pub(crate) fn graphic_len(bytes: &[u8]) -> usize {
    const ONES: u64 = u64::MAX / 0xFF;
    let (words, rest) = bytes.as_chunks::<8>();
    for (i, word) in words.iter().enumerate() {
        let w = u64::from_le_bytes(*word);
        // The top bit of each byte below 0x21, above 0x7E or above 0x7F. A
        // borrow or carry reaches only the bytes after such a one, so the
        // lowest bit is right.
        let other = ((w.wrapping_sub(0x21 * ONES) & !w) | w.wrapping_add(ONES) | w) & (0x80 * ONES);
        if other != 0 {
            return 8 * i + other.trailing_zeros() as usize / 8;
        }
    }
    8 * words.len() + rest.iter().take_while(|b| b.is_ascii_graphic()).count()
}

/// Append the NUL-terminated, non-empty name of printable ASCII at `rva`,
/// at most [`MAX_NAME_LEN`] bytes, to `out`; nothing is appended when it is
/// no such name.
pub(crate) fn append_name(m: &(impl ImageBytes + ?Sized), rva: u32, out: &mut Vec<u8>) -> Result<(), PeError> {
    let start = out.len();
    let mut at = rva as usize;
    loop {
        // The rest of the longest name and its NUL.
        let part = m.at_rva(at);
        let part = &part[..part.len().min(MAX_NAME_LEN + 1 - (out.len() - start))];
        let n = graphic_len(part);
        out.extend_from_slice(&part[..n]);
        match part.get(n) {
            Some(0) if out.len() > start => return Ok(()),
            // The name goes on in the next part.
            None if n != 0 => at += n,
            _ => {
                out.truncate(start);
                return Err(PeError::BadName { rva });
            }
        }
    }
}

/// [`append_name`] as a string.
pub(crate) fn name_at(m: &(impl ImageBytes + ?Sized), rva: u32) -> Result<String, PeError> {
    let mut name = Vec::new();
    append_name(m, rva, &mut name)?;
    String::from_utf8(name).map_err(|_| PeError::BadName { rva })
}

#[cfg(test)]
mod tests {
    use super::graphic_len;

    #[test]
    fn a_name_ends_at_the_first_byte_that_is_not_printable() {
        for len in 0..20 {
            assert_eq!(graphic_len(&vec![b'a'; len]), len);
            for at in 0..len {
                for b in 0..=255u8 {
                    // What follows the byte must not matter.
                    for fill in [b'!', b'~', 0, 0x80, 0xFF] {
                        let mut s = vec![b'!'; len];
                        s[at + 1..].fill(fill);
                        s[at] = b;
                        let want = s.iter().take_while(|b| (0x21..=0x7E).contains(*b)).count();
                        assert_eq!(graphic_len(&s), want, "{s:?}");
                    }
                }
            }
        }
    }
}
