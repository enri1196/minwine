//! Strings with a NUL at the end: the program's in UTF-16, Mono's in UTF-8.

use alloc::vec::Vec;

use guest_common::ptr::{start_of, start_of_mut, wide_str};

use crate::GuestPtr;
use crate::imports::{self as k, ProcessHeap};

/// The longest path `GetModuleFileNameW` gives.
const LONG_PATH: usize = 32768;

/// Memory ran out. Nothing in here can go on without it, so whoever starts a
/// program ends it.
#[derive(Debug)]
pub struct NoMemory;

/// A string being written, or finished: always with its NUL.
pub struct Text<T: Copy + Default>(Vec<T, ProcessHeap>);

/// A string for a Windows function.
pub type Wide = Text<u16>;
/// A string for Mono.
pub type Utf8 = Text<u8>;

impl<T: Copy + Default> Text<T> {
    pub fn new() -> Result<Text<T>, NoMemory> {
        let mut t = Vec::new_in(ProcessHeap::new());
        t.try_reserve(1).map_err(|_| NoMemory)?;
        t.push(T::default());
        Ok(Text(t))
    }

    /// `more` at the end.
    pub fn push(&mut self, more: &[T]) -> Result<(), NoMemory> {
        self.0.try_reserve(more.len()).map_err(|_| NoMemory)?;
        self.0.pop();
        self.0.extend_from_slice(more);
        self.0.push(T::default());
        Ok(())
    }

    /// Without the NUL.
    pub fn get(&self) -> &[T] {
        &self.0[..self.0.len() - 1]
    }

    /// For a function that reads it.
    pub fn at(&self) -> GuestPtr<T> {
        start_of(&self.0)
    }
}

impl Wide {
    /// What `fill` writes to a buffer of the given units; it returns how many
    /// it wrote.
    fn filled(room: usize, fill: impl FnOnce(GuestPtr<u16>, u32) -> u32) -> Result<Wide, NoMemory> {
        let mut t = Vec::new_in(ProcessHeap::new());
        t.try_reserve_exact(room).map_err(|_| NoMemory)?;
        t.resize(room, 0u16);
        let n = fill(start_of_mut(&mut t), room as u32) as usize;
        t.truncate(n.min(room - 1));
        t.push(0);
        Ok(Text(t))
    }

    /// The path of the program.
    pub fn program() -> Result<Wide, NoMemory> {
        Wide::module(crate::HModule::NULL)
    }

    /// The path of a module.
    pub fn module(base: crate::HModule) -> Result<Wide, NoMemory> {
        Wide::filled(LONG_PATH, |at, n| k::GetModuleFileNameW(base, at, n))
    }

    /// UTF-8 text, a byte that is none as U+FFFD.
    pub fn of(text: &[u8]) -> Result<Wide, NoMemory> {
        let mut t = Wide::new()?;
        for chunk in text.utf8_chunks() {
            chunk.valid().encode_utf16().try_for_each(|c| t.push(&[c]))?;
            if !chunk.invalid().is_empty() {
                t.push(&[char::REPLACEMENT_CHARACTER as u16])?;
            }
        }
        Ok(t)
    }

    /// `C:\Windows`.
    pub fn windows() -> Result<Wide, NoMemory> {
        Wide::filled(260, k::GetSystemWindowsDirectoryW)
    }

    /// ASCII `more` at the end.
    pub fn push_str(&mut self, more: &str) -> Result<(), NoMemory> {
        more.bytes().try_for_each(|b| self.push(&[u16::from(b)]))
    }

    /// In UTF-8, a lone surrogate as U+FFFD.
    pub fn utf8(&self) -> Result<Utf8, NoMemory> {
        let mut t = Utf8::new()?;
        t.push_wide(self.get().iter().copied())?;
        Ok(t)
    }

    /// The path's folder with its separator, and the file's name.
    pub fn split_path(&self) -> (&[u16], &[u16]) {
        let is = |c: u16| c == u16::from(b'\\') || c == u16::from(b'/');
        let name = self.get().iter().rposition(|&c| is(c)).map_or(0, |i| i + 1);
        self.get().split_at(name)
    }
}

impl Utf8 {
    /// A copy of Mono's string.
    pub fn read(from: GuestPtr<u8>) -> Result<Utf8, NoMemory> {
        let mut t = Utf8::new()?;
        (0..).map(|i| from.add(i).read()).take_while(|&b| b != 0).try_for_each(|b| t.push(&[b]))?;
        Ok(t)
    }

    pub fn push_wide(&mut self, more: impl IntoIterator<Item = u16>) -> Result<(), NoMemory> {
        char::decode_utf16(more).try_for_each(|c| {
            let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
            self.push(c.encode_utf8(&mut [0; 4]).as_bytes())
        })
    }

    pub fn of(units: &[u16]) -> Result<Utf8, NoMemory> {
        let mut t = Utf8::new()?;
        t.push_wide(units.iter().copied())?;
        Ok(t)
    }
}

/// The program's command line.
pub fn command_line() -> guest_common::ptr::GuestSlice<u16> {
    wide_str(k::GetCommandLineW())
}
