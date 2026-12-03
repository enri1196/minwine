//! The pure parts of UCRT's spawn and exec family and of `_pipe` (D674
//! item 3, as native probe runs r1 to r3 corrected it in D675 and D676),
//! without guest memory: text reaches them through [`Text`], and the file
//! system and `CreateProcessW` through callbacks.
//!
//! - [`join`]: the command line from `argv` (D675 item 2): the arguments
//!   joined with single spaces, nothing quoted, `argv[0]` as given, at most
//!   [`MAX_COMMAND_LINE`] units (`CreateProcessW`'s bound: r2 ran 32,766
//!   and refused 32,767 with 206);
//! - [`env_block`]: the environment block from `envp` (D675 item 3, D676
//!   items 1 and 6): the process's `=` variables first, then the list in
//!   its order with duplicates kept, then `SystemRoot=<the process value>`
//!   when the list has no `SystemRoot` (any case); an entry without `=` is
//!   refused with 87, as native `CreateProcessW` refuses the block;
//! - [`search`]: which file to start (D675 item 6);
//! - [`pipe_mode`]: the `textmode` `_pipe` accepts (D675 item 8).

use crate::dosmap;

/// The longest command line, in units without its NUL.
pub const MAX_COMMAND_LINE: usize = 32_766;

/// The Win32 errors these functions give.
pub mod dos {
    pub const FILE_NOT_FOUND: u32 = 2;
    pub const INVALID_PARAMETER: u32 = 87;
    pub const FILENAME_EXCED_RANGE: u32 = 206;
}

/// A string of UTF-16 units (guest memory in the DLL, a slice in tests).
pub trait Text {
    fn len(&self) -> usize;
    fn unit(&self, i: usize) -> u16;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Text for &[u16] {
    fn len(&self) -> usize {
        <[u16]>::len(self)
    }
    fn unit(&self, i: usize) -> u16 {
        self[i]
    }
}

const SPACE: u16 = b' ' as u16;
const EQUALS: u16 = b'=' as u16;

/// The command line of the `n` arguments `arg(0..n)`, each unit given to
/// `put`, then a NUL. Returns its length without the NUL, or 206 when it
/// would be longer than [`MAX_COMMAND_LINE`] (nothing past the bound is
/// given to `put`).
pub fn join<T: Text>(n: usize, arg: impl Fn(usize) -> T, mut put: impl FnMut(u16)) -> Result<usize, u32> {
    let mut len = 0usize;
    for i in 0..n {
        let a = arg(i);
        len += a.len() + usize::from(i > 0);
        if len > MAX_COMMAND_LINE {
            return Err(dos::FILENAME_EXCED_RANGE);
        }
    }
    for i in 0..n {
        if i > 0 {
            put(SPACE);
        }
        let a = arg(i);
        for k in 0..a.len() {
            put(a.unit(k));
        }
    }
    put(0);
    Ok(len)
}

/// Whether the environment string `e` names `name` (ASCII, compared
/// without ASCII case): the name ends at the first `=` after the first
/// unit, as a `=C:` string keeps its leading `=`.
pub fn names<T: Text>(e: &T, name: &[u8]) -> bool {
    let end = (1..e.len()).find(|&i| e.unit(i) == EQUALS).unwrap_or(e.len());
    end == name.len()
        && name.iter().enumerate().all(|(i, &c)| {
            let u = e.unit(i);
            u < 0x80 && (u as u8).eq_ignore_ascii_case(&c)
        })
}

const SYSTEM_ROOT: &[u8] = b"SystemRoot";

/// The environment block for `envp`: the `nd` strings `drive(..)` (the
/// process's own `=` variables), the `n` strings `entry(..)` in their
/// order, then `SystemRoot=` and `system_root` when that is given and no
/// entry names `SystemRoot`. Each string goes to `put` with its NUL, then
/// the block's final NUL (an empty block is two NULs). Returns the units
/// given, or 87 when an entry has no `=` (nothing is given to `put` then).
pub fn env_block<T: Text, D: Text, S: Text>(
    n: usize,
    entry: impl Fn(usize) -> T,
    nd: usize,
    drive: impl Fn(usize) -> D,
    system_root: Option<&S>,
    mut put: impl FnMut(u16),
) -> Result<usize, u32> {
    let mut has_root = false;
    for i in 0..n {
        let e = entry(i);
        if !(0..e.len()).any(|k| e.unit(k) == EQUALS) {
            return Err(dos::INVALID_PARAMETER);
        }
        has_root |= names(&e, SYSTEM_ROOT);
    }
    let mut count = 0usize;
    let mut strings = 0usize;
    let mut emit = |t: &dyn Fn(usize) -> u16, len: usize| {
        for k in 0..len {
            put(t(k));
        }
        put(0);
        count += len + 1;
        strings += 1;
    };
    for i in 0..nd {
        let d = drive(i);
        emit(&|k| d.unit(k), d.len());
    }
    for i in 0..n {
        let e = entry(i);
        emit(&|k| e.unit(k), e.len());
    }
    if let (false, Some(v)) = (has_root, system_root) {
        let prefix = SYSTEM_ROOT.len() + 1;
        emit(
            &|k| {
                if k < SYSTEM_ROOT.len() {
                    u16::from(SYSTEM_ROOT[k])
                } else if k == SYSTEM_ROOT.len() {
                    EQUALS
                } else {
                    v.unit(k - prefix)
                }
            },
            prefix + v.len(),
        );
    }
    if strings == 0 {
        put(0);
        count += 1;
    }
    put(0);
    Ok(count + 1)
}

/// What a path names, as `GetFileAttributesW` tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Missing,
    File,
    Directory,
}

/// The extensions a name without one is tried with, in order (D675 item
/// 6). `PATHEXT` plays no part.
pub const EXTENSIONS: [&[u8; 4]; 4] = [b".com", b".exe", b".bat", b".cmd"];

fn is_separator(u: u16) -> bool {
    u == u16::from(b'\\') || u == u16::from(b'/') || u == u16::from(b':')
}

/// Whether `name` holds a path separator (`\`, `/`, or a drive's `:`): it
/// is then not searched on `PATH`.
pub fn has_separator<T: Text>(name: &T) -> bool {
    (0..name.len()).any(|i| is_separator(name.unit(i)))
}

/// Whether `name` has an extension: a `.` after its last separator (a
/// trailing `.` counts, an empty extension).
pub fn has_extension<T: Text>(name: &T) -> bool {
    (0..name.len()).rev().take_while(|&i| !is_separator(name.unit(i))).any(|i| name.unit(i) == u16::from(b'.'))
}

/// A NUL-terminated candidate built in a caller's buffer.
struct Builder<'a> {
    buf: &'a mut [u16],
    len: usize,
}

impl Builder<'_> {
    fn push(&mut self, u: u16) -> bool {
        if self.len + 1 >= self.buf.len() {
            return false;
        }
        self.buf[self.len] = u;
        self.len += 1;
        true
    }
    fn text<T: Text>(&mut self, t: &T) -> bool {
        (0..t.len()).all(|i| self.push(t.unit(i)))
    }
    fn done(&mut self) -> &[u16] {
        self.buf[self.len] = 0;
        &self.buf[..=self.len]
    }
}

/// Start `base` (already in `b`): as given if it has an extension, else
/// the first of `base` + [`EXTENSIONS`] that is a file (a directory is
/// skipped), else 2.
fn try_base<R>(
    b: &mut Builder<'_>,
    kind: &mut impl FnMut(&[u16]) -> Kind,
    start: &mut impl FnMut(&[u16]) -> Result<R, u32>,
) -> Result<R, u32> {
    let base_len = b.len;
    let base: &[u16] = &b.buf[..base_len];
    if has_extension(&base) {
        return start(b.done());
    }
    for ext in EXTENSIONS {
        b.len = base_len;
        if !ext.iter().all(|&c| b.push(u16::from(c))) {
            return Err(dos::FILENAME_EXCED_RANGE);
        }
        if kind(b.done()) == Kind::File {
            return start(b.done());
        }
    }
    Err(dos::FILE_NOT_FOUND)
}

/// Find and start the program `name` (D675 item 6). `buf` holds each
/// candidate, NUL-terminated (32,768 units fit any path); `kind` says
/// what a candidate is, `start` runs `CreateProcessW` on one and gives its
/// result or its Win32 error.
///
/// - A name with an extension is started as given (even an unknown
///   extension or a directory: `CreateProcessW` decides). One without is
///   tried with `.com`, `.exe`, `.bat` and `.cmd`, the first that is a
///   file is started, and none is error 2.
/// - With `use_path` (the `p` forms) and a name without a separator, the
///   name is tried first as it is (the working directory, even with
///   `PATH` empty or absent), then in each non-empty `;`-separated entry
///   of `path`, for as long as each failure is one `errno` reports as
///   `ENOENT`. The last failure is the result.
pub fn search<N: Text, P: Text, R>(
    name: &N,
    path: Option<&P>,
    use_path: bool,
    buf: &mut [u16],
    mut kind: impl FnMut(&[u16]) -> Kind,
    mut start: impl FnMut(&[u16]) -> Result<R, u32>,
) -> Result<R, u32> {
    let mut b = Builder { buf, len: 0 };
    if !b.text(name) {
        return Err(dos::FILENAME_EXCED_RANGE);
    }
    let first = try_base(&mut b, &mut kind, &mut start);
    let (true, false, &Err(mut last)) = (use_path, has_separator(name), &first) else { return first };
    let Some(path) = path else { return first };
    let mut at = 0;
    while at < path.len() && dosmap::errno_of(last) == dosmap::ENOENT {
        let end = (at..path.len()).find(|&i| path.unit(i) == u16::from(b';')).unwrap_or(path.len());
        if end > at {
            b.len = 0;
            let fits = (at..end).all(|i| b.push(path.unit(i)));
            let tail = path.unit(end - 1);
            let fits = fits && (tail == u16::from(b'\\') || tail == u16::from(b'/') || b.push(u16::from(b'\\')));
            if fits && b.text(name) {
                match try_base(&mut b, &mut kind, &mut start) {
                    Ok(r) => return Ok(r),
                    Err(e) => last = e,
                }
            }
        }
        at = end + 1;
    }
    Err(last)
}

/// `_O_NOINHERIT`, `_O_TEXT`, `_O_BINARY`.
pub const O_NOINHERIT: i32 = 0x0080;
pub const O_TEXT: i32 = 0x4000;
pub const O_BINARY: i32 = 0x8000;

/// What `_pipe`'s `textmode` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipeMode {
    /// Text (`true`), binary (`false`), or `_fmode`'s default (`None`).
    pub text: Option<bool>,
    /// Whether the handles are inheritable (no `_O_NOINHERIT`).
    pub inherit: bool,
}

/// The `textmode` `_pipe` accepts (D675 item 8): 0, `_O_TEXT` or
/// `_O_BINARY`, each optionally with `_O_NOINHERIT`. Text with binary, the
/// Unicode text modes, `_O_RDWR` and any other bit are `None` (an invalid
/// parameter, `EINVAL`).
pub fn pipe_mode(mode: i32) -> Option<PipeMode> {
    if mode & !(O_NOINHERIT | O_TEXT | O_BINARY) != 0 || mode & (O_TEXT | O_BINARY) == O_TEXT | O_BINARY {
        return None;
    }
    let text = if mode & O_TEXT != 0 {
        Some(true)
    } else if mode & O_BINARY != 0 {
        Some(false)
    } else {
        None
    };
    Some(PipeMode { text, inherit: mode & O_NOINHERIT == 0 })
}

// ------------------------------------------------------- the interpreter

/// The switch `system` and `_popen` put between the interpreter and the
/// command (D676 item 2: `<ComSpec> /c <command>`, nothing quoted), as a
/// NUL-terminated wide string.
pub const SWITCH: [u16; 3] = [b'/' as u16, b'c' as u16, 0];

/// The interpreter searched for on `PATH` when `ComSpec` is unset or names
/// nothing that runs (D676 item 2, UCRT's fallback), NUL-terminated.
pub const INTERPRETER: [u16; 8] =
    [b'c' as u16, b'm' as u16, b'd' as u16, b'.' as u16, b'e' as u16, b'x' as u16, b'e' as u16, 0];

/// Whether a failed start of `ComSpec`, with this `errno`, falls back to
/// searching [`INTERPRETER`] on `PATH`: a missing file (`ENOENT`) or one
/// that cannot be opened (`EACCES`). Any other failure is the result.
pub fn interpreter_fallback(errno: i32) -> bool {
    errno == dosmap::ENOENT || errno == dosmap::EACCES
}

/// What `_popen`'s `mode` asks for (D675 item 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PopenMode {
    /// The parent writes the child's standard input (`w`) rather than
    /// reading its standard output (`r`).
    pub write: bool,
    /// Text (`t`), binary (`b`), or `_fmode`'s default (`None`).
    pub text: Option<bool>,
    /// A character after the first that is neither `t` nor `b` (r3
    /// `popen-rplus`: `r+` gives a stream, and the invalid-parameter
    /// handler runs once with `EINVAL`).
    pub stray: bool,
}

/// The `mode` `_popen` accepts (D675 item 8): `r` or `w` first, then `t`
/// or `b` (the last one counts). An empty mode or another first character
/// is `None` (an invalid parameter: NULL with `EINVAL`). Any other later
/// character sets [`PopenMode::stray`] and is otherwise ignored.
pub fn popen_mode<T: Text>(mode: &T) -> Option<PopenMode> {
    let write = match mode.len() {
        0 => return None,
        _ if mode.unit(0) == u16::from(b'r') => false,
        _ if mode.unit(0) == u16::from(b'w') => true,
        _ => return None,
    };
    let mut m = PopenMode { write, text: None, stray: false };
    for i in 1..mode.len() {
        match mode.unit(i) {
            u if u == u16::from(b't') => m.text = Some(true),
            u if u == u16::from(b'b') => m.text = Some(false),
            _ => m.stray = true,
        }
    }
    Some(m)
}

#[cfg(test)]
mod tests;
