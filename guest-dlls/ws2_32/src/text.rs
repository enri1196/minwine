//! Text the program gives and gets, in bytes or in UTF-16 (D1441): one
//! function serves both forms of an export, `T` being the character.

use alloc::vec::Vec;

use nt_types::socket::MAX_TRANSFER;

use crate::error::*;
use crate::imports::ProcessHeap;
use crate::ptr::{self, GuestPtr, GuestSlice, Pod};

/// Bytes of this DLL's own: a name in UTF-8, or a request.
pub type Bytes = Vec<u8, ProcessHeap>;

pub fn bytes() -> Bytes {
    Vec::new_in(ProcessHeap::new())
}

/// `b`, copied.
pub fn copy_of(b: &[u8]) -> R<Bytes> {
    let mut v = bytes();
    v.try_reserve_exact(b.len()).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
    v.extend_from_slice(b);
    Ok(v)
}

/// A character of an export's text: a byte or a UTF-16 unit.
pub trait Unit: Pod {
    /// The program's NUL-terminated text at `at`, copied in.
    fn read(at: GuestPtr<Self>) -> R<Bytes>;
    /// The characters of the NUL-terminated text at `at`.
    fn length(at: GuestPtr<Self>) -> usize;
    /// The characters of `text` without a NUL.
    fn count(text: &str) -> usize;
    /// Write `text` and its NUL.
    fn put(to: GuestPtr<Self>, text: &str);
    /// Write the first `count` characters of `text`, and no NUL.
    fn cut(to: GuestPtr<Self>, text: &str, count: usize);
    /// `getnameinfo`'s error for a host's name that has no room (native run B10).
    const SHORT_HOST: WsaError;
    /// The last error of `inet_pton` for text that is no address, if it sets one
    /// (native run B15).
    const NO_ADDRESS: WsaError;
    /// The NUL-terminated text at `at` as ASCII, for an address: `WSAEINVAL`
    /// for one of `N` characters or more, or with another character.
    fn short<const N: usize>(at: GuestPtr<Self>) -> R<Short<N>>;
}

/// A short text.
pub struct Short<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> Short<N> {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl Unit for u8 {
    fn read(at: GuestPtr<u8>) -> R<Bytes> {
        let n = Self::length(at);
        if n > MAX_TRANSFER as usize / 2 {
            return Err(WSAEINVAL);
        }
        let mut v = bytes();
        v.try_reserve_exact(n).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
        v.resize(n, 0);
        ptr::read_bytes_into(at, &mut v);
        Ok(v)
    }

    fn length(at: GuestPtr<u8>) -> usize {
        ptr::strlen(at.addr())
    }

    fn count(text: &str) -> usize {
        text.len()
    }

    fn put(to: GuestPtr<u8>, text: &str) {
        ptr::write_bytes(to, text.as_bytes());
        to.add(text.len()).write(0);
    }

    fn cut(to: GuestPtr<u8>, text: &str, count: usize) {
        ptr::write_bytes(to, &text.as_bytes()[..count.min(text.len())]);
    }

    const SHORT_HOST: WsaError = ERROR_INSUFFICIENT_BUFFER;
    const NO_ADDRESS: WsaError = WsaError::NONE;

    fn short<const N: usize>(at: GuestPtr<u8>) -> R<Short<N>> {
        let mut b = [0u8; N];
        for (i, c) in b.iter_mut().enumerate() {
            *c = at.add(i).read();
            if *c == 0 {
                return Ok(Short { bytes: b, len: i });
            }
        }
        Err(WSAEINVAL)
    }
}

impl Unit for u16 {
    /// As UTF-8; unpaired surrogates are `WSAHOST_NOT_FOUND`, a name no host
    /// has (inferred).
    fn read(at: GuestPtr<u16>) -> R<Bytes> {
        let units = ptr::wide_str(at);
        if units.len() > MAX_TRANSFER as usize / 8 {
            return Err(WSAEINVAL);
        }
        let mut v = bytes();
        v.try_reserve_exact(3 * units.len()).map_err(|_| WSA_NOT_ENOUGH_MEMORY)?;
        for c in char::decode_utf16(units.iter()) {
            let c = c.map_err(|_| WSAHOST_NOT_FOUND)?;
            let mut b = [0u8; 4];
            v.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
        }
        Ok(v)
    }

    fn length(at: GuestPtr<u16>) -> usize {
        ptr::wide_str(at).len()
    }

    fn count(text: &str) -> usize {
        text.encode_utf16().count()
    }

    fn put(to: GuestPtr<u16>, text: &str) {
        for (i, u) in text.encode_utf16().chain([0]).enumerate() {
            to.add(i).write(u);
        }
    }

    fn cut(to: GuestPtr<u16>, text: &str, count: usize) {
        for (i, u) in text.encode_utf16().take(count).enumerate() {
            to.add(i).write(u);
        }
    }

    const SHORT_HOST: WsaError = WSAEFAULT;
    const NO_ADDRESS: WsaError = WSAEINVAL;

    fn short<const N: usize>(at: GuestPtr<u16>) -> R<Short<N>> {
        let mut b = [0u8; N];
        for (i, c) in b.iter_mut().enumerate() {
            match at.add(i).read() {
                0 => return Ok(Short { bytes: b, len: i }),
                u => *c = u8::try_from(u).map_err(|_| WSAEINVAL)?,
            }
        }
        Err(WSAEINVAL)
    }
}

/// The program's text at `at`; `None` for NULL.
pub fn optional<T: Unit>(at: GuestPtr<T>) -> R<Option<Bytes>> {
    if at.is_null() { Ok(None) } else { T::read(at).map(Some) }
}

/// The program's text at `at`; NULL is `WSAEFAULT`.
pub fn needed<T: Unit>(at: GuestPtr<T>) -> R<Bytes> {
    optional(at)?.ok_or(WSAEFAULT)
}

/// Read the two texts to their ends, before the first of them is copied: a bad
/// second one would leave the copy.
pub fn touch<T: Unit>(texts: [GuestPtr<T>; 2]) {
    for at in texts.into_iter().filter(|at| !at.is_null()) {
        T::length(at);
    }
}

/// `name` as text; the host's answers are UTF-8.
pub fn str_of(name: &[u8]) -> &str {
    core::str::from_utf8(name).unwrap_or("")
}

/// A structure with what it points to, in one block: the room where it is
/// written, and where the program will read it. The two differ for an answer that
/// is made in this DLL's own memory and copied out whole (D1441). What does not
/// fit in the room panics, as an index past the end of a slice does.
#[derive(Clone, Copy)]
pub struct Place {
    room: GuestSlice<u8>,
    seen: GuestPtr<u8>,
}

impl Place {
    /// A block written where it is read.
    pub fn here(room: GuestSlice<u8>) -> Place {
        Place { room, seen: room.ptr() }
    }

    /// The image of a block that will be at `seen`.
    pub fn image(own: &mut [u8], seen: GuestPtr<u8>) -> Place {
        Place { room: GuestSlice::new(ptr::start_of_mut(own), own.len()), seen }
    }

    /// The part of `size` bytes at `offset`.
    fn part(self, offset: usize, size: usize) -> GuestPtr<u8> {
        let end = offset.checked_add(size);
        assert!(end.is_some_and(|end| end <= self.room.len()), "a part past the end of its block");
        self.room.ptr().add(offset)
    }

    /// Write `value` at `offset`.
    pub fn put<T: Pod>(self, offset: usize, value: T) {
        self.part(offset, size_of::<T>()).cast().write(value);
    }

    pub fn put_bytes(self, offset: usize, bytes: &[u8]) {
        ptr::write_bytes(self.part(offset, bytes.len()), bytes);
    }

    /// Write `text` and its NUL in `T`'s characters.
    pub fn put_text<T: Unit>(self, offset: usize, text: &str) {
        T::put(self.part(offset, (T::count(text) + 1) * size_of::<T>()).cast(), text);
    }

    /// The program's pointer to the byte at `offset`.
    pub fn pointer(self, offset: usize) -> nt_types::Ptr {
        self.part(offset, 1);
        self.seen.add(offset).arg()
    }
}
