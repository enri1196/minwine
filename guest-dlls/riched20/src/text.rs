//! Text on the process heap, and its ways to and from the program: UTF-16,
//! the code pages, RTF.

use alloc::vec::Vec;
use core::ops::Range;

use controls::richedit::{self as re, Piece};
use nt_types::abi::CharRange;

use crate::imports::{self as im, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, start_of, start_of_mut};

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
pub fn wide(p: GuestPtr<u16>) -> W {
    let mut w = units();
    if !p.is_null() {
        w.extend(ptr::wide_str(p).iter());
    }
    w
}

/// The program's bytes at `p` up to their NUL (none for NULL).
pub fn narrow(p: GuestPtr<u8>) -> B {
    let mut b = bytes();
    if !p.is_null() {
        b.extend(GuestSlice::new(p, ptr::strlen(p.addr())).iter());
    }
    b
}

/// What the strings of a message or a structure are made of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Bytes of the ANSI code page.
    Ansi,
    /// UTF-16 units.
    Wide,
}

impl Form {
    /// The program's NUL-terminated string at `p` (empty for NULL).
    pub fn read(self, p: GuestPtr<u8>) -> W {
        match self {
            Form::Wide => wide(p.cast()),
            Form::Ansi => from_code_page(CP_ACP, &narrow(p)),
        }
    }

    /// Write `s` and a NUL to the program's buffer at `p`; the characters
    /// written.
    pub fn write(self, p: GuestPtr<u8>, s: &[u16]) -> usize {
        if p.is_null() {
            return 0;
        }
        match self {
            Form::Wide => {
                let out = p.cast::<u16>();
                GuestSlice::new(out, s.len()).copy_from(s);
                out.add(s.len()).write(0);
                s.len()
            }
            Form::Ansi => write_bytes(p, &to_code_page(CP_ACP, s)),
        }
    }
}

/// Write `s` and a NUL to the program's buffer at `p`; the bytes of `s`.
pub fn write_bytes(p: GuestPtr<u8>, s: &[u8]) -> usize {
    ptr::write_bytes(p, s);
    p.add(s.len()).write(0);
    s.len()
}

/// `s` in code page `cp`; one the system lacks reads as Latin 1.
pub fn from_code_page(cp: u32, s: &[u8]) -> W {
    let mut w = units();
    append(cp, s, &mut w);
    w
}

/// Put [`from_code_page`]'s text behind `out`.
fn append(cp: u32, s: &[u8], out: &mut W) {
    if s.is_empty() {
        return;
    }
    let n = im::MultiByteToWideChar(cp, 0, start_of(s), s.len() as i32, GuestPtr::null(), 0);
    if n <= 0 {
        out.extend(s.iter().map(|&b| u16::from(b)));
        return;
    }
    let at = out.len();
    out.resize(at + n as usize, 0);
    let got = im::MultiByteToWideChar(cp, 0, start_of(s), s.len() as i32, start_of_mut(&mut out[at..]), n);
    out.truncate(at + got.max(0) as usize);
}

/// `s` as bytes of code page `cp`.
pub fn to_code_page(cp: u32, s: &[u16]) -> B {
    let mut b = bytes();
    if s.is_empty() {
        return b;
    }
    let convert = |to: GuestPtr<u8>, room: i32| {
        im::WideCharToMultiByte(cp, 0, start_of(s), s.len() as i32, to, room, GuestPtr::null(), GuestPtr::null()).max(0)
    };
    let n = convert(GuestPtr::null(), 0);
    b.resize(n as usize, 0);
    let got = convert(start_of_mut(&mut b), n);
    b.truncate(got as usize);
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
            append(run_cp, &run, &mut out);
            run.clear();
            run_cp = cp;
        }
        match p {
            Piece::Byte(b, _) => run.push(b),
            Piece::Unit(u) => out.push(u),
        }
    });
    append(run_cp, &run, &mut out);
    ok.then_some(out)
}

/// The text a program's string sets: RTF when it starts as RTF does.
pub fn of_string(s: W) -> W {
    let rtf_start = s.first() == Some(&0x7B) && s.get(1) == Some(&0x5C);
    if rtf_start && let Some(t) = rtf(&to_code_page(CP_ACP, &s)) { t } else { s }
}

/// As [`of_string`], for bytes in code page `cp`.
pub fn of_bytes(cp: u32, s: &[u8]) -> W {
    rtf(s).unwrap_or_else(|| from_code_page(cp, s))
}

/// `s` as the Edit control holds text: paragraphs end in CR LF, and a NUL
/// ends the string.
pub fn for_edit(s: &[u16]) -> W {
    let mut w = units();
    re::paragraphs(s.iter().copied(), &mut |u| w.push(u));
    w.push(0);
    w
}

/// `s`, a part of the Edit control's text, as RichEdit gives it out: a
/// paragraph ends in CR alone.
pub fn given_out(s: &[u16]) -> W {
    let mut w = units();
    w.extend(re::units(s));
    w
}

/// A control's text as the Edit control has it. Its positions are the Edit
/// control's, a `usize`; a RichEdit's, an `i32`, count a paragraph's end once.
pub struct Text(pub W);

impl Text {
    /// The RichEdit position of `at`.
    pub fn to_rich(&self, at: usize) -> i32 {
        re::to_rich(&self.0, at) as i32
    }

    /// The Edit control's position of `at`; one below 0 is the text's end.
    pub fn to_edit(&self, at: i32) -> usize {
        if at < 0 { self.0.len() } else { re::to_edit(&self.0, at as usize) }
    }

    /// The part `range`, as far as there is text.
    pub fn part(&self, range: Range<usize>) -> &[u16] {
        let end = range.end.min(self.0.len());
        &self.0[range.start.min(end)..end]
    }

    /// `range` of RichEdit positions, as RichEdit gives it out.
    pub fn range(&self, range: CharRange) -> W {
        given_out(self.part(self.to_edit(range.min.max(0))..self.to_edit(range.max)))
    }
}
