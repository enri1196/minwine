//! UTF-16 strings of comdlg32's own on the process heap, and their way to
//! and from the program's memory and windows.

use alloc::vec::Vec;

use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice};

/// A string of comdlg32's own, without its NUL.
pub type W = Vec<u16, ProcessHeap>;

pub fn new() -> W {
    Vec::new_in(ProcessHeap::new())
}

pub fn of(s: &[u16]) -> W {
    let mut w = new();
    w.extend_from_slice(s);
    w
}

pub fn lit(s: &str) -> W {
    let mut w = new();
    w.extend(s.encode_utf16());
    w
}

/// `s` with a NUL, for a call that takes a C string; the pointer is the
/// returned vector's, valid while it lives.
pub fn z(s: &[u16]) -> W {
    let mut w = of(s);
    w.push(0);
    w
}

/// The address of a NUL-terminated copy's units.
pub fn addr(w: &W) -> u64 {
    w.as_ptr() as u64
}

/// The program's NUL-terminated string at `p` (empty for NULL).
pub fn read(p: u64) -> W {
    if p == 0 {
        return new();
    }
    of_slice(ptr::wide_str(GuestPtr::new(p)))
}

/// At most `max` units of the program's string at `p`, to its NUL.
pub fn read_max(p: u64, max: usize) -> W {
    let mut w = new();
    if p == 0 {
        return w;
    }
    let s = GuestPtr::<u16>::new(p);
    for i in 0..max {
        let c = s.add(i).read();
        if c == 0 {
            break;
        }
        w.push(c);
    }
    w
}

fn of_slice(s: GuestSlice<u16>) -> W {
    let mut w = new();
    w.extend(s.iter());
    w
}

/// The program's double-NUL-terminated block at `p` (a filter list), its
/// final empty string's NUL included; at most `max` units.
pub fn read_block(p: u64, max: usize) -> W {
    let mut w = new();
    if p == 0 {
        return w;
    }
    let s = GuestPtr::<u16>::new(p);
    let mut prev_nul = false;
    for i in 0..max {
        let c = s.add(i).read();
        w.push(c);
        if c == 0 {
            // An empty first string, or a string's NUL after another's.
            if prev_nul || i == 0 {
                break;
            }
            prev_nul = true;
        } else {
            prev_nul = false;
        }
    }
    w
}

/// Write `s` and a NUL into the program's buffer of `cap` units at `dst`;
/// false (and nothing written) when it does not fit.
pub fn write(dst: u64, cap: usize, s: &[u16]) -> bool {
    if dst == 0 || s.len() + 1 > cap {
        return false;
    }
    let out = GuestSlice::<u16>::new(GuestPtr::new(dst), s.len() + 1);
    for (i, &c) in s.iter().enumerate() {
        out.set(i, c);
    }
    out.set(s.len(), 0);
    true
}

/// A window's text.
pub fn window(h: u64) -> W {
    let n = k::GetWindowTextLengthW(h).max(0) as usize;
    let mut w = new();
    w.resize(n + 1, 0);
    let got = k::GetWindowTextW(h, w.as_mut_ptr() as u64, (n + 1) as i32).max(0) as usize;
    w.truncate(got.min(n));
    w
}

/// Set a window's text.
pub fn set_window(h: u64, s: &[u16]) {
    let t = z(s);
    k::SetWindowTextW(h, addr(&t));
}

/// `CP_ACP`.
pub const CP_ACP: u32 = 0;

/// The program's ANSI string at `p` (NULL gives an empty string), through
/// the ANSI code page.
pub fn read_a(p: u64) -> W {
    if p == 0 {
        return new();
    }
    from_a(p, ptr::strlen(p))
}

/// `len` bytes of ANSI text at `p`, through the ANSI code page.
pub fn from_a(p: u64, len: usize) -> W {
    let mut w = new();
    if len == 0 {
        return w;
    }
    let n = k::MultiByteToWideChar(CP_ACP, 0, p, len as i32, 0, 0).max(0) as usize;
    w.resize(n, 0);
    let got = k::MultiByteToWideChar(CP_ACP, 0, p, len as i32, w.as_mut_ptr() as u64, n as i32).max(0) as usize;
    w.truncate(got);
    w
}

/// `s` in the ANSI code page, without a NUL.
pub fn to_a(s: &[u16]) -> Vec<u8, ProcessHeap> {
    let mut b = Vec::new_in(ProcessHeap::new());
    if s.is_empty() {
        return b;
    }
    let src = s.as_ptr() as u64;
    let n = k::WideCharToMultiByte(CP_ACP, 0, src, s.len() as i32, 0, 0, 0, 0).max(0) as usize;
    b.resize(n, 0);
    let got = k::WideCharToMultiByte(CP_ACP, 0, src, s.len() as i32, b.as_mut_ptr() as u64, n as i32, 0, 0);
    b.truncate(got.max(0) as usize);
    b
}

/// Write `s` as ANSI and a NUL into the program's `cap`-byte buffer;
/// false (nothing written) when it does not fit.
pub fn write_a(dst: u64, cap: usize, s: &[u16]) -> bool {
    let b = to_a(s);
    if dst == 0 || b.len() + 1 > cap {
        return false;
    }
    ptr::write_bytes(GuestPtr::new(dst), &b);
    GuestPtr::<u8>::new(dst).add(b.len()).write(0);
    true
}

/// A message box over `owner` with comdlg32's text; its answer.
pub fn message(owner: u64, text: &[u16], caption: &[u16], flags: u32) -> i32 {
    let (t, c) = (z(text), z(caption));
    k::MessageBoxW(owner, addr(&t), addr(&c), flags)
}

/// `a`, then `b`, then `c`.
pub fn cat(a: &[u16], b: &str, c: &[u16]) -> W {
    let mut w = of(a);
    w.extend(b.encode_utf16());
    w.extend_from_slice(c);
    w
}
