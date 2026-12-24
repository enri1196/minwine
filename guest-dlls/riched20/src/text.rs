//! Text on the process heap, and its ways to and from the program: UTF-16,
//! the code pages, RTF.

use alloc::vec::Vec;
use controls::richedit::{self as re, Piece};
use guest_common::ptr::{self, GuestPtr, GuestSlice};

use crate::imports::{self as im, ProcessHeap};

/// UTF-16 text of riched20's own.
pub type W = Vec<u16, ProcessHeap>;
/// Bytes of riched20's own.
pub type B = Vec<u8, ProcessHeap>;

/// `CP_ACP` and UTF-16's number.
pub const CP_ACP: u32 = 0;
pub const CP_UTF16: u32 = 1200;

pub fn units() -> W {
    Vec::new_in(ProcessHeap::new())
}

pub fn bytes() -> B {
    Vec::new_in(ProcessHeap::new())
}

/// The program's NUL-terminated string at `p` (empty for NULL).
pub fn wide(p: u64) -> W {
    let mut w = units();
    if p != 0 {
        w.extend(ptr::wide_str(GuestPtr::new(p)).iter());
    }
    w
}

/// The program's bytes at `p` up to their NUL (none for NULL).
pub fn narrow(p: u64) -> B {
    let mut b = bytes();
    if p != 0 {
        b.extend(GuestSlice::<u8>::new(GuestPtr::new(p), ptr::strlen(p)).iter());
    }
    b
}

/// `s` in code page `cp`; one the system lacks reads as Latin 1.
pub fn from_code_page(cp: u32, s: &[u8], out: &mut W) {
    if s.is_empty() {
        return;
    }
    let src = s.as_ptr() as u64;
    let n = im::MultiByteToWideChar(cp, 0, src, s.len() as i32, 0, 0);
    if n <= 0 {
        out.extend(s.iter().map(|&b| u16::from(b)));
        return;
    }
    let at = out.len();
    out.resize(at + n as usize, 0);
    let got = im::MultiByteToWideChar(cp, 0, src, s.len() as i32, out[at..].as_mut_ptr() as u64, n);
    out.truncate(at + got.max(0) as usize);
}

/// `s` as bytes of code page `cp`.
pub fn to_code_page(cp: u32, s: &[u16]) -> B {
    let mut b = bytes();
    if s.is_empty() {
        return b;
    }
    let src = s.as_ptr() as u64;
    let n = im::WideCharToMultiByte(cp, 0, src, s.len() as i32, 0, 0, 0, 0).max(0);
    b.resize(n as usize, 0);
    let got = im::WideCharToMultiByte(cp, 0, src, s.len() as i32, b.as_mut_ptr() as u64, n, 0, 0);
    b.truncate(got.max(0) as usize);
    b
}

/// The text of RTF document `s`, or `None` when it is no RTF.
pub fn rtf(s: &[u8]) -> Option<W> {
    let mut out = units();
    // The bytes of one code page not yet converted.
    let mut run = bytes();
    let mut run_cp = CP_ACP;
    let ok = re::rtf_text(s, &mut |p| {
        let (byte, cp) = match p {
            Piece::Byte(b, cp) => (Some(b), cp),
            Piece::Unit(_) => (None, run_cp),
        };
        if byte.is_none() || cp != run_cp {
            from_code_page(run_cp, &run, &mut out);
            run.clear();
            run_cp = cp;
        }
        match p {
            Piece::Byte(b, _) => run.push(b),
            Piece::Unit(u) => out.push(u),
        }
    });
    from_code_page(run_cp, &run, &mut out);
    ok.then_some(out)
}

/// The text a program's string sets: RTF when it starts as RTF does.
pub fn of_string(s: W) -> W {
    let rtf_start = s.first() == Some(&0x7B) && s.get(1) == Some(&0x5C);
    if rtf_start && let Some(t) = rtf(&to_code_page(CP_ACP, &s)) { t } else { s }
}

/// As [`of_string`], for bytes in code page `cp`.
pub fn of_bytes(cp: u32, s: &[u8]) -> W {
    if let Some(t) = rtf(s) {
        return t;
    }
    let mut w = units();
    from_code_page(cp, s, &mut w);
    w
}

/// `s` as the Edit control holds text: paragraphs end in CR LF, and a NUL
/// ends the string.
pub fn for_edit(s: &[u16]) -> W {
    let mut w = units();
    re::paragraphs(s.iter().copied(), &mut |u| w.push(u));
    w.push(0);
    w
}

/// Write `s` and a NUL to the program's buffer at `p`, as units or as bytes
/// of the ANSI code page; the characters written.
pub fn put(p: u64, s: impl Iterator<Item = u16>, ansi: bool) -> u64 {
    if p == 0 {
        return 0;
    }
    if ansi {
        let mut w = units();
        w.extend(s);
        let b = to_code_page(CP_ACP, &w);
        ptr::write_bytes(GuestPtr::new(p), &b);
        GuestPtr::<u8>::new(p).add(b.len()).write(0);
        return b.len() as u64;
    }
    let out = GuestPtr::<u16>::new(p);
    let mut n = 0;
    for u in s {
        out.add(n).write(u);
        n += 1;
    }
    out.add(n).write(0);
    n as u64
}
