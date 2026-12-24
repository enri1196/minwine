//! `SHFileOperation`'s work (D1136): copying, moving, renaming and deleting
//! files and whole directories, over a [`Disk`] that shell32 answers from
//! kernelbase and the tests from a tree in memory.
//!
//! Learn (`SHFILEOPSTRUCTW`): the sources are full paths, the last name of
//! one may have wildcards; the target of a copy or move is a directory, or
//! the new name of a single source; `FOF_MULTIDESTFILES` gives each source
//! its own target. A directory reached through a reparse point is removed as
//! the link it is: nothing behind it is touched.

use crate::known::PathBuf;
use crate::text::{BACKSLASH, COLON, DOT, QUESTION};

pub const FO_MOVE: u32 = 1;
pub const FO_COPY: u32 = 2;
pub const FO_DELETE: u32 = 3;
pub const FO_RENAME: u32 = 4;

pub const FOF_MULTIDESTFILES: u16 = 0x0001;
pub const FOF_RENAMEONCOLLISION: u16 = 0x0008;
pub const FOF_NOCONFIRMATION: u16 = 0x0010;
pub const FOF_FILESONLY: u16 = 0x0080;
pub const FOF_NORECURSION: u16 = 0x1000;

/// The function's own result codes (Learn, `SHFileOperationW`).
pub const DE_SAMEFILE: u32 = 0x71;
pub const DE_ROOTDIR: u32 = 0x74;
pub const DE_OPCANCELLED: u32 = 0x75;
pub const DE_MANYDEST: u32 = 0x76;
pub const DE_INVALIDFILES: u32 = 0x7C;
pub const DE_DESTSUBTREE: u32 = 0x7D;

pub const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_FILENAME_EXCED_RANGE: u32 = 206;
const ERROR_INVALID_PARAMETER: u32 = 87;

pub const ATTR_READONLY: u32 = 0x1;
pub const ATTR_DIRECTORY: u32 = 0x10;
pub const ATTR_REPARSE: u32 = 0x400;

const STAR: u16 = b'*' as u16;
/// Directories below a source that are entered: a path of [`PathBuf`]'s
/// length cannot nest deeper than half its units, and each level is a frame
/// on the caller's stack.
const MAX_DEPTH: u32 = 128;

/// One name of a directory listing.
#[derive(Clone, Debug)]
pub struct Entry {
    pub attributes: u32,
    pub name: [u16; 260],
}

impl Entry {
    pub fn new() -> Entry {
        Entry { attributes: 0, name: [0; 260] }
    }

    pub fn units(&self) -> &[u16] {
        let n = self.name.iter().position(|&c| c == 0).unwrap_or(self.name.len());
        &self.name[..n]
    }

    fn is_dots(&self) -> bool {
        matches!(self.units(), [DOT] | [DOT, DOT])
    }

    fn is_dir(&self) -> bool {
        self.attributes & ATTR_DIRECTORY != 0
    }
}

impl Default for Entry {
    fn default() -> Entry {
        Entry::new()
    }
}

/// What the user is asked, without `FOF_NOCONFIRMATION`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    /// Delete this for good? minwine has no Recycle Bin.
    Delete,
    /// Replace this file?
    Replace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    Cancel,
}

/// The file system, by full path. Each error is a Win32 error code.
pub trait Disk {
    /// Source `i`'s full path into `out`; false past the last.
    fn source(&mut self, i: usize, out: &mut PathBuf) -> Result<bool, u32>;
    /// Target `i`'s, the same way.
    fn target(&mut self, i: usize, out: &mut PathBuf) -> Result<bool, u32>;
    fn attributes(&mut self, path: &mut PathBuf) -> Option<u32>;
    fn find_first(&mut self, pattern: &mut PathBuf, e: &mut Entry) -> Option<u64>;
    fn find_next(&mut self, find: u64, e: &mut Entry) -> bool;
    fn find_close(&mut self, find: u64);
    /// Make a directory; one that is there is no error.
    fn mkdir(&mut self, path: &mut PathBuf) -> Result<(), u32>;
    fn rmdir(&mut self, path: &mut PathBuf) -> Result<(), u32>;
    /// Delete a file, read-only ones too.
    fn delete(&mut self, path: &mut PathBuf) -> Result<(), u32>;
    fn copy(&mut self, from: &mut PathBuf, to: &mut PathBuf) -> Result<(), u32>;
    /// Rename a file (replacing one that is there) or a directory.
    fn rename(&mut self, from: &mut PathBuf, to: &mut PathBuf) -> Result<(), u32>;
    fn ask(&mut self, q: Question, path: &mut PathBuf) -> Answer;
}

/// `SHFileOperation`'s result and `fAnyOperationsAborted`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub code: u32,
    pub aborted: bool,
}

struct Job<'a, D> {
    disk: &'a mut D,
    func: u32,
    flags: u16,
    aborted: bool,
}

/// Do operation `func` with `flags`.
pub fn run<D: Disk>(disk: &mut D, func: u32, flags: u16) -> Outcome {
    let mut j = Job { disk, func, flags, aborted: false };
    let r = match func {
        FO_MOVE | FO_COPY => j.transfer_all(),
        FO_DELETE => j.delete_all(),
        FO_RENAME => j.rename_one(),
        _ => Err(ERROR_INVALID_PARAMETER),
    };
    Outcome { code: r.err().unwrap_or(0), aborted: j.aborted }
}

fn is_sep(c: u16) -> bool {
    c == BACKSLASH || c == b'/' as u16
}

/// Where the last name of `path` starts.
fn name_at(path: &[u16]) -> usize {
    path.iter().rposition(|&c| is_sep(c)).map_or(0, |i| i + 1)
}

/// `C:\`, `C:` or a path without a name.
fn is_root(path: &[u16]) -> bool {
    let n = path.iter().rposition(|&c| !is_sep(c)).map_or(0, |i| i + 1);
    n == 0 || (n == 2 && path[1] == COLON)
}

fn has_wildcard(name: &[u16]) -> bool {
    name.iter().any(|&c| c == STAR || c == QUESTION)
}

/// Drop the separators a path ends with, but a root's.
fn trim(path: &mut PathBuf) {
    while path.len > 0 && is_sep(path.u[path.len - 1]) && !is_root(path.units()) {
        path.len -= 1;
    }
}

/// Append `\name`.
fn push_name(path: &mut PathBuf, name: &[u16]) -> Result<(), u32> {
    let sep = path.len == 0 || is_sep(path.u[path.len - 1]) || path.push(BACKSLASH);
    if sep && name.iter().all(|&c| path.push(c)) { Ok(()) } else { Err(ERROR_FILENAME_EXCED_RANGE) }
}

fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| crate::text::upper(x) == crate::text::upper(y))
}

/// Is `inner` below the directory `outer`?
fn below(outer: &[u16], inner: &[u16]) -> bool {
    inner.len() > outer.len() && same(outer, &inner[..outer.len()]) && is_sep(inner[outer.len()])
}

/// ` (n)` before the extension of the last name of `path`, for
/// `FOF_RENAMEONCOLLISION`; `at` is the name's start and `whole` its units.
fn numbered(path: &mut PathBuf, at: usize, whole: &[u16], n: u32) -> Result<(), u32> {
    path.len = at;
    let dot = whole.iter().rposition(|&c| c == DOT).filter(|&i| i > 0).unwrap_or(whole.len());
    let mut digits = [0u16; 10];
    let mut i = digits.len();
    let mut v = n;
    while i > 0 {
        i -= 1;
        digits[i] = b'0' as u16 + (v % 10) as u16;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    let ok = whole[..dot].iter().all(|&c| path.push(c))
        && path.push_str(" (")
        && digits[i..].iter().all(|&c| path.push(c))
        && path.push_str(")")
        && whole[dot..].iter().all(|&c| path.push(c));
    if ok { Ok(()) } else { Err(ERROR_FILENAME_EXCED_RANGE) }
}

impl<D: Disk> Job<'_, D> {
    fn has(&self, flag: u16) -> bool {
        self.flags & flag != 0
    }

    /// Ask unless `FOF_NOCONFIRMATION`; false for a no, an error for a
    /// cancel.
    fn confirm(&mut self, q: Question, path: &mut PathBuf) -> Result<bool, u32> {
        if self.has(FOF_NOCONFIRMATION) {
            return Ok(true);
        }
        match self.disk.ask(q, path) {
            Answer::Yes => Ok(true),
            Answer::No => {
                self.aborted = true;
                Ok(false)
            }
            Answer::Cancel => {
                self.aborted = true;
                Err(DE_OPCANCELLED)
            }
        }
    }

    /// Call `f` with each path source `path` names: itself, or its matches.
    fn expand(
        &mut self,
        path: &mut PathBuf,
        f: &mut dyn FnMut(&mut Self, &mut PathBuf, u32) -> Result<(), u32>,
    ) -> Result<(), u32> {
        let at = name_at(path.units());
        if !has_wildcard(&path.units()[at..]) {
            trim(path);
            let a = self.disk.attributes(path).ok_or(ERROR_FILE_NOT_FOUND)?;
            return f(self, path, a);
        }
        let mut e = Entry::new();
        let Some(h) = self.disk.find_first(path, &mut e) else { return Err(ERROR_FILE_NOT_FOUND) };
        let mut r = Ok(());
        loop {
            if !e.is_dots() && !(e.is_dir() && self.has(FOF_FILESONLY | FOF_NORECURSION)) {
                path.len = at;
                r = e.units().iter().all(|&c| path.push(c)).then_some(()).ok_or(ERROR_FILENAME_EXCED_RANGE);
                r = r.and_then(|()| f(self, path, e.attributes));
            }
            if r.is_err() || !self.disk.find_next(h, &mut e) {
                break;
            }
        }
        self.disk.find_close(h);
        r
    }

    fn delete_all(&mut self) -> Result<(), u32> {
        let mut path = PathBuf::new();
        // The question names the first source, once for the operation.
        if !self.disk.source(0, &mut path)? {
            return Err(DE_INVALIDFILES);
        }
        if !self.confirm(Question::Delete, &mut path)? {
            return Ok(());
        }
        let mut i = 0;
        while self.disk.source(i, &mut path)? {
            self.expand(&mut path, &mut |j, p, a| j.remove(p, a, 0))?;
            i += 1;
        }
        Ok(())
    }

    /// Delete the file or tree at `path`.
    fn remove(&mut self, path: &mut PathBuf, attributes: u32, depth: u32) -> Result<(), u32> {
        if is_root(path.units()) {
            return Err(DE_ROOTDIR);
        }
        if attributes & ATTR_DIRECTORY == 0 {
            return self.disk.delete(path);
        }
        if attributes & ATTR_REPARSE == 0 {
            self.each_child(path, depth, &mut |j, p, a| j.remove(p, a, depth + 1))?;
        }
        self.disk.rmdir(path)
    }

    /// Call `f` with each child of the directory `path`, which is `path`
    /// again afterwards.
    fn each_child(
        &mut self,
        path: &mut PathBuf,
        depth: u32,
        f: &mut dyn FnMut(&mut Self, &mut PathBuf, u32) -> Result<(), u32>,
    ) -> Result<(), u32> {
        if depth >= MAX_DEPTH {
            return Err(ERROR_FILENAME_EXCED_RANGE);
        }
        let base = path.len;
        let mut e = Entry::new();
        push_name(path, &[STAR])?;
        let found = self.disk.find_first(path, &mut e);
        path.len = base;
        let Some(h) = found else { return Ok(()) };
        let mut r = Ok(());
        loop {
            if !e.is_dots() {
                r = push_name(path, e.units()).and_then(|()| f(self, path, e.attributes));
                path.len = base;
            }
            if r.is_err() || !self.disk.find_next(h, &mut e) {
                break;
            }
        }
        self.disk.find_close(h);
        r
    }

    fn transfer_all(&mut self) -> Result<(), u32> {
        let mut from = PathBuf::new();
        let mut to = PathBuf::new();
        let mut one = false;
        let mut sources = 0;
        while self.disk.source(sources, &mut from)? {
            one = sources == 0 && !has_wildcard(&from.units()[name_at(from.units())..]);
            sources += 1;
        }
        if sources == 0 || !self.disk.target(0, &mut to)? {
            return Err(DE_INVALIDFILES);
        }
        let multi = self.has(FOF_MULTIDESTFILES) && self.disk.target(1, &mut to)?;
        for i in 0..sources {
            self.disk.source(i, &mut from)?;
            // One target for each source, or one for all.
            if !self.disk.target(if multi { i } else { 0 }, &mut to)? {
                return Err(DE_MANYDEST);
            }
            trim(&mut to);
            let dir = self.disk.attributes(&mut to).is_some_and(|a| a & ATTR_DIRECTORY != 0);
            // A name of its own, or a directory to go into, made if it is
            // missing.
            let own_name = multi || (one && !dir);
            if !own_name && !dir {
                self.disk.mkdir(&mut to)?;
            }
            let base = to.len;
            self.expand(&mut from, &mut |j, p, a| {
                to.len = base;
                if !own_name {
                    push_name(&mut to, &p.units()[name_at(p.units())..])?;
                }
                j.transfer(p, a, &mut to)
            })?;
        }
        Ok(())
    }

    /// Copy or move the file or tree `from` to `to`.
    fn transfer(&mut self, from: &mut PathBuf, attributes: u32, to: &mut PathBuf) -> Result<(), u32> {
        if is_root(from.units()) && self.func == FO_MOVE {
            return Err(DE_ROOTDIR);
        }
        let collide = self.has(FOF_RENAMEONCOLLISION);
        if same(from.units(), to.units()) && !collide {
            return Err(DE_SAMEFILE);
        }
        if attributes & ATTR_DIRECTORY != 0 && below(from.units(), to.units()) {
            return Err(DE_DESTSUBTREE);
        }
        if collide && self.disk.attributes(to).is_some() {
            self.free_name(to)?;
        }
        self.tree(from, attributes, to, 0)
    }

    /// `name (2).ext`, `name (3).ext`, … until one is free.
    fn free_name(&mut self, to: &mut PathBuf) -> Result<(), u32> {
        let at = name_at(to.units());
        let mut whole = PathBuf::new();
        if !to.units()[at..].iter().all(|&c| whole.push(c)) {
            return Err(ERROR_FILENAME_EXCED_RANGE);
        }
        for n in 2..10_000 {
            numbered(to, at, whole.units(), n)?;
            if self.disk.attributes(to).is_none() {
                return Ok(());
            }
        }
        Err(DE_SAMEFILE)
    }

    fn tree(&mut self, from: &mut PathBuf, attributes: u32, to: &mut PathBuf, depth: u32) -> Result<(), u32> {
        let there = self.disk.attributes(to);
        let moving = self.func == FO_MOVE;
        if attributes & ATTR_DIRECTORY == 0 {
            if there.is_some() && !self.confirm(Question::Replace, to)? {
                return Ok(());
            }
            return if moving { self.disk.rename(from, to) } else { self.disk.copy(from, to) };
        }
        // A directory moves whole when it can; else, and when the target
        // is there, its contents go one by one.
        if moving && there.is_none() && self.disk.rename(from, to).is_ok() {
            return Ok(());
        }
        self.disk.mkdir(to)?;
        let base = to.len;
        self.each_child(from, depth, &mut |j, p, a| {
            if a & ATTR_DIRECTORY != 0 && j.has(FOF_NORECURSION) {
                return Ok(());
            }
            to.len = base;
            push_name(to, &p.units()[name_at(p.units())..])?;
            let r = j.tree(p, a, to, depth + 1);
            to.len = base;
            r
        })?;
        // What a "no" left behind keeps its directory.
        if moving && !self.aborted { self.disk.rmdir(from) } else { Ok(()) }
    }

    fn rename_one(&mut self) -> Result<(), u32> {
        let mut from = PathBuf::new();
        let mut to = PathBuf::new();
        if !self.disk.source(0, &mut from)? || !self.disk.target(0, &mut to)? {
            return Err(DE_INVALIDFILES);
        }
        trim(&mut from);
        trim(&mut to);
        if self.disk.source(1, &mut PathBuf::new())? || has_wildcard(&from.units()[name_at(from.units())..]) {
            return Err(DE_MANYDEST);
        }
        if is_root(from.units()) {
            return Err(DE_ROOTDIR);
        }
        self.disk.attributes(&mut from).ok_or(ERROR_FILE_NOT_FOUND)?;
        if self.has(FOF_RENAMEONCOLLISION) && self.disk.attributes(&mut to).is_some() {
            self.free_name(&mut to)?;
        } else if self.disk.attributes(&mut to).is_some() && !same(from.units(), to.units()) {
            // Learn: renaming onto a name that is there fails.
            return Err(183);
        }
        self.disk.rename(&mut from, &mut to)
    }
}

/// The type name of a file the registry has none for: `XYZ File`, `File`
/// without an extension; Windows' own registry names the few in the table.
pub fn type_name(name: &[u16], directory: bool, out: &mut PathBuf) {
    out.clear();
    if directory {
        out.push_str("File folder");
        return;
    }
    let ext = name.iter().rposition(|&c| c == DOT).map_or(&[][..], |i| &name[i + 1..]);
    const KNOWN: [(&str, &str); 4] =
        [("EXE", "Application"), ("DLL", "Application extension"), ("LNK", "Shortcut"), ("TXT", "Text Document")];
    for (e, t) in KNOWN {
        if e.len() == ext.len() && e.bytes().zip(ext).all(|(a, &b)| u16::from(a) == crate::text::upper(b)) {
            out.push_str(t);
            return;
        }
    }
    if !ext.is_empty() {
        let _ = ext.iter().all(|&c| out.push(crate::text::upper(c))) && out.push_str(" ");
    }
    out.push_str("File");
}

#[cfg(test)]
mod tests;
