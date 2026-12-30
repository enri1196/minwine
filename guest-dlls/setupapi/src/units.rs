//! UTF-16 text on the process heap: what a program gives and is given, in
//! either width (its A functions' text is in the process code page).

use alloc::vec::Vec;

use inf::append;

use crate::error::Error;
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{GuestPtr, start_of, start_of_mut, wide_str};
use crate::text::{BACKSLASH, Chars};

pub type Units = Vec<u16, ProcessHeap>;

pub fn empty() -> Units {
    Vec::new_in(ProcessHeap::new())
}

/// `parts`, one after the other.
pub fn join(parts: &[&[u16]]) -> Result<Units, Error> {
    let mut out = empty();
    for part in parts {
        append(&mut out, part)?;
    }
    Ok(out)
}

/// `name` in `folder`; either may be empty.
pub fn path(folder: &[u16], name: &[u16]) -> Result<Units, Error> {
    let separate = !folder.is_empty() && !name.is_empty() && folder.last() != Some(&BACKSLASH);
    join(&[folder, if separate { &[BACKSLASH] } else { &[] }, name])
}

/// `text` with its NUL, for a function that takes one.
pub fn z(text: &[u16]) -> Result<Units, Error> {
    join(&[text, &[0]])
}

/// An ASCII text.
pub fn ascii(text: &str) -> Result<Units, Error> {
    let mut out = empty();
    out.try_reserve_exact(text.len()).map_err(|_| Error::NotEnoughMemory)?;
    out.extend(text.encode_utf16());
    Ok(out)
}

/// What the program wrote at `from`, to its NUL; `None` for no pointer.
pub fn given(from: Chars) -> Result<Option<Units>, Error> {
    if from.is_null() {
        return Ok(None);
    }
    let mut out = empty();
    match from {
        Chars::Wide(p) => {
            let s = wide_str(p);
            out.try_reserve_exact(s.len()).map_err(|_| Error::NotEnoughMemory)?;
            out.extend(s.iter());
        }
        Chars::Ansi(p) => {
            // CP_ACP, the NUL among the units.
            let n = k::MultiByteToWideChar(0, 0, p, -1, GuestPtr::null(), 0).max(1);
            out.try_reserve_exact(n as usize).map_err(|_| Error::NotEnoughMemory)?;
            out.resize(n as usize, 0);
            k::MultiByteToWideChar(0, 0, p, -1, start_of_mut(&mut out), n);
            out.pop();
        }
    }
    Ok(Some(out))
}

/// [`given`], where a text must be.
pub fn wanted(from: Chars) -> Result<Units, Error> {
    given(from)?.ok_or(Error::InvalidParameter)
}

/// Bytes in the process code page as UTF-16.
pub fn from_ansi(bytes: &[u8], page: u32) -> Result<Units, Error> {
    let mut out = empty();
    if bytes.is_empty() {
        return Ok(out);
    }
    let len = i32::try_from(bytes.len()).map_err(|_| Error::NotEnoughMemory)?;
    let n = k::MultiByteToWideChar(page, 0, start_of(bytes), len, GuestPtr::null(), 0);
    out.try_reserve_exact(n as usize).map_err(|_| Error::NotEnoughMemory)?;
    out.resize(n as usize, 0);
    k::MultiByteToWideChar(page, 0, start_of(bytes), len, start_of_mut(&mut out), n);
    Ok(out)
}

/// The width of the characters a callback or a buffer takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Width {
    Ansi,
    Wide,
}

/// A NUL-terminated text of either width, for the program to read.
pub enum Text {
    Ansi(Vec<u8, ProcessHeap>),
    Wide(Units),
}

impl Text {
    pub fn new(text: &[u16], width: Width) -> Result<Text, Error> {
        let wide = z(text)?;
        if width == Width::Wide {
            return Ok(Text::Wide(wide));
        }
        let len = wide.len() as i32;
        let none = GuestPtr::null();
        let n = k::WideCharToMultiByte(0, 0, start_of(&wide), len, GuestPtr::null(), 0, none, GuestPtr::null());
        let mut out = Vec::new_in(ProcessHeap::new());
        out.try_reserve_exact(n as usize).map_err(|_| Error::NotEnoughMemory)?;
        out.resize(n as usize, 0);
        k::WideCharToMultiByte(0, 0, start_of(&wide), len, start_of_mut(&mut out), n, none, GuestPtr::null());
        Ok(Text::Ansi(out))
    }

    /// Its characters, the NUL among them.
    fn len(&self) -> usize {
        match self {
            Text::Ansi(t) => t.len(),
            Text::Wide(t) => t.len(),
        }
    }

    pub fn arg(&self) -> crate::cabinet::Param {
        match self {
            Text::Ansi(t) => start_of(t).arg(),
            Text::Wide(t) => start_of(t).arg(),
        }
    }

    /// Store it in a buffer of its own width that has the room.
    fn store(&self, to: Chars) {
        match (self, to) {
            (Text::Ansi(t), Chars::Ansi(to)) => crate::ptr::write_bytes(to, t),
            (Text::Wide(t), Chars::Wide(to)) => crate::ptr::GuestSlice::new(to, t.len()).copy_from(t),
            _ => {}
        }
    }
}

/// Give `text` in a buffer of `size` characters, as `SetupGetLineText` and its
/// like do (Learn): how many it takes goes to `required`; no buffer and no size
/// asks for that alone.
pub fn give(text: &[u16], to: Chars, size: u32, required: GuestPtr<u32>) -> Result<(), Error> {
    let width = if matches!(to, Chars::Ansi(_)) { Width::Ansi } else { Width::Wide };
    let text = Text::new(text, width)?;
    if !required.is_null() {
        required.write(text.len() as u32);
    }
    match (to.is_null(), size) {
        (true, 0) => Ok(()),
        (true, _) => Err(Error::InvalidParameter),
        (false, n) if (n as usize) < text.len() => Err(Error::InsufficientBuffer),
        _ => {
            text.store(to);
            Ok(())
        }
    }
}
