//! The A and W forms' strings (D835): arguments read as UTF-8 for the
//! host, answers written back in the caller's form. The A form's code
//! page is the process's ANSI one, through ntdll's
//! `RtlMultiByteToUnicodeN` and `RtlUnicodeToMultiByteN`.

use alloc::vec::Vec;
use guest_common::ptr::{self, GuestPtr, addr_of};

use crate::imports::{self as k, ProcessHeap};
use crate::{Bytes, ERROR_NOT_ENOUGH_MEMORY, bytes};

/// Which form a function is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cs {
    A,
    W,
}

impl Cs {
    /// Bytes per unit.
    pub fn unit(self) -> usize {
        match self {
            Cs::A => 1,
            Cs::W => 2,
        }
    }
}

type Units = Vec<u16, ProcessHeap>;

fn units(n: usize) -> Result<Units, u32> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    Ok(v)
}

fn to_utf8(w: &[u16]) -> Result<Bytes, u32> {
    let mut out = bytes();
    for c in char::decode_utf16(w.iter().copied()) {
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
        let mut b = [0u8; 4];
        let s = c.encode_utf8(&mut b);
        out.try_reserve(s.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
        out.extend_from_slice(s.as_bytes());
    }
    Ok(out)
}

/// The string at `p` (`n` units, or up to its NUL) as UTF-8; unpaired
/// surrogates become U+FFFD.
pub fn arg(p: u64, n: Option<usize>, cs: Cs) -> Result<Bytes, u32> {
    match cs {
        Cs::W => {
            let n = n.unwrap_or_else(|| ptr::wcslen(p));
            let mut w = units(n)?;
            w.extend((0..n).map(|i| GuestPtr::<u16>::new(p).add(i).read()));
            to_utf8(&w)
        }
        Cs::A => {
            let n = n.unwrap_or_else(|| ptr::strlen(p));
            if n == 0 {
                return Ok(bytes());
            }
            let n32 = u32::try_from(n).map_err(|_| crate::ERROR_INVALID_PARAMETER)?;
            let mut w = units(n)?;
            w.resize(n, 0);
            let mut got = 0u32;
            k::RtlMultiByteToUnicodeN(w.as_mut_ptr() as u64, n32.saturating_mul(2), addr_of(&mut got), p, n32);
            w.truncate(got as usize / 2);
            to_utf8(&w)
        }
    }
}

/// `s` (UTF-8) in the caller's form, without a NUL: UTF-16LE bytes for W,
/// ANSI bytes for A.
pub fn encode(s: &[u8], cs: Cs) -> Result<Bytes, u32> {
    let text = core::str::from_utf8(s).unwrap_or("");
    let mut w = units(text.len())?;
    w.extend(text.encode_utf16());
    let mut out = bytes();
    match cs {
        Cs::W => {
            out.try_reserve_exact(w.len() * 2).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
            w.iter().for_each(|u| out.extend_from_slice(&u.to_le_bytes()));
        }
        Cs::A => {
            if w.is_empty() {
                return Ok(out);
            }
            // At most two bytes per unit (a double-byte code page).
            let max = w.len() * 2;
            out.try_reserve_exact(max).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
            out.resize(max, 0);
            let mut got = 0u32;
            k::RtlUnicodeToMultiByteN(
                out.as_mut_ptr() as u64,
                max as u32,
                addr_of(&mut got),
                w.as_ptr() as u64,
                (w.len() * 2) as u32,
            );
            out.truncate(got as usize);
        }
    }
    Ok(out)
}

/// Write `s` (UTF-8) as a string answer to `buf`, whose size in bytes is
/// at `len` (D835 item 5): with its NUL when it fits, `len` then the bytes
/// without the NUL; else `ERROR_INSUFFICIENT_BUFFER` with the bytes
/// needed, the NUL included, at `len`.
pub fn put_string(s: &[u8], cs: Cs, buf: u64, len: u64) -> Result<u32, u32> {
    let raw = encode(s, cs)?;
    let need = raw.len() + cs.unit();
    let have = ptr::read_u32(len) as usize;
    if buf == 0 || have < need {
        ptr::write_u32(len, need as u32);
        return Err(crate::ERROR_INSUFFICIENT_BUFFER);
    }
    ptr::write_bytes(GuestPtr::new(buf), &raw);
    let end = GuestPtr::<u8>::new(buf).add(raw.len());
    for i in 0..cs.unit() {
        end.add(i).write(0);
    }
    ptr::write_u32(len, raw.len() as u32);
    Ok(1)
}

/// Write the `size` bytes of a binary answer (a number, a `SYSTEMTIME`)
/// with `write`, or `ERROR_INSUFFICIENT_BUFFER` with `size` at `len`.
pub fn put_fixed(size: u32, buf: u64, len: u64, write: impl FnOnce(u64)) -> Result<u32, u32> {
    if buf == 0 || ptr::read_u32(len) < size {
        ptr::write_u32(len, size);
        return Err(crate::ERROR_INSUFFICIENT_BUFFER);
    }
    write(buf);
    ptr::write_u32(len, size);
    Ok(1)
}
