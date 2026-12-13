//! `_splitpath_s` and its family (M10, D780): a path's drive, directory,
//! file name and extension, as Learn describes them. The rules Learn does
//! not spell out are inferred: the drive is the first two units when the
//! second is a colon; the directory runs to the last `\` or `/`; the
//! extension starts at the last `.` after it; everything between is the
//! file name.

/// The four components as unit ranges `(start, end)` of the path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Split {
    pub drive: (usize, usize),
    pub dir: (usize, usize),
    pub fname: (usize, usize),
    pub ext: (usize, usize),
}

const COLON: u32 = b':' as u32;
const DOT: u32 = b'.' as u32;

fn is_separator(u: u32) -> bool {
    u == u32::from(b'\\') || u == u32::from(b'/')
}

/// Split the path's units (without its terminator).
pub fn split(path: &[u32]) -> Split {
    split_by(path.len(), |i| path[i])
}

/// Split a path of `n` units, unit `i` being `at(i)`.
pub fn split_by(n: usize, at: impl Fn(usize) -> u32) -> Split {
    let drive_end = if n >= 2 && at(1) == COLON { 2 } else { 0 };
    let dir_end = (drive_end..n).rev().find(|&i| is_separator(at(i))).map_or(drive_end, |i| i + 1);
    let ext_start = (dir_end..n).rev().find(|&i| at(i) == DOT).unwrap_or(n);
    Split { drive: (0, drive_end), dir: (drive_end, dir_end), fname: (dir_end, ext_start), ext: (ext_start, n) }
}

/// `_splitpath_s`'s argument checks (Learn's table): each buffer and its
/// size are both given or both absent.
pub fn arguments_ok(buffers: [(bool, usize); 4]) -> bool {
    buffers.iter().all(|&(given, size)| given == (size != 0))
}

/// Whether every component fits its buffer with a terminator; a buffer
/// not given takes nothing.
pub fn fits(s: &Split, buffers: [(bool, usize); 4]) -> bool {
    let parts = [s.drive, s.dir, s.fname, s.ext];
    parts.iter().zip(buffers).all(|(&(a, b), (given, size))| !given || b - a < size)
}

/// The units `_makepath_s` composes (D865, Learn "_makepath_s,
/// _wmakepath_s") from the drive, directory, file name and extension,
/// `lens[k]` units each (0 for NULL or empty), unit `i` of component `k`
/// being `at(k, i)`, given one by one to `put`. Learn: the drive gets a
/// colon when it lacks one, the directory a `\` when it ends in neither `\`
/// nor `/`, the extension a leading `.` when it has none. Inferred: the
/// drive is its first unit, as a drive letter is one.
fn compose(lens: [usize; 4], at: &impl Fn(usize, usize) -> u32, put: &mut impl FnMut(u32)) {
    if lens[0] > 0 {
        put(at(0, 0));
        put(COLON);
    }
    for i in 0..lens[1] {
        put(at(1, i));
    }
    if lens[1] > 0 && !is_separator(at(1, lens[1] - 1)) {
        put(u32::from(b'\\'));
    }
    for i in 0..lens[2] {
        put(at(2, i));
    }
    if lens[3] > 0 && at(3, 0) != DOT {
        put(DOT);
    }
    for i in 0..lens[3] {
        put(at(3, i));
    }
}

/// `_makepath_s`'s path in a buffer of `size` units: `put(i, unit)` for
/// each unit and the terminator, and the length without it; `None`, with
/// nothing put, when the path and its terminator do not fit.
pub fn make_by(
    lens: [usize; 4],
    at: impl Fn(usize, usize) -> u32,
    size: usize,
    mut put: impl FnMut(usize, u32),
) -> Option<usize> {
    let mut n = 0usize;
    compose(lens, &at, &mut |_| n += 1);
    if n >= size {
        return None;
    }
    let mut i = 0usize;
    compose(lens, &at, &mut |u| {
        put(i, u);
        i += 1;
    });
    put(n, 0);
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The path's units, in a fixed buffer (this crate is `no_std`).
    fn units(s: &str) -> ([u32; 64], usize) {
        let mut u = [0u32; 64];
        for (i, c) in s.chars().enumerate() {
            u[i] = u32::from(c);
        }
        (u, s.chars().count())
    }

    fn parts(p: &str) -> [&str; 4] {
        let (u, n) = units(p);
        let s = split(&u[..n]);
        [s.drive, s.dir, s.fname, s.ext].map(|(a, b)| &p[a..b])
    }

    #[test]
    fn learn_example_and_edges() {
        assert_eq!(parts(r"c:\sample\crt\crt_makepath_s.c"), [r"c:", r"\sample\crt\", "crt_makepath_s", ".c"]);
        assert_eq!(parts("dir/sub/file.tar.gz"), ["", "dir/sub/", "file.tar", ".gz"]);
        assert_eq!(parts("file"), ["", "", "file", ""]);
        assert_eq!(parts("a.b/c"), ["", "a.b/", "c", ""]);
        assert_eq!(parts("d:"), ["d:", "", "", ""]);
        assert_eq!(parts(r"\\server\share\"), ["", r"\\server\share\", "", ""]);
        assert_eq!(parts(".bashrc"), ["", "", "", ".bashrc"]);
        assert_eq!(parts(""), ["", "", "", ""]);
    }

    #[test]
    fn checks() {
        assert!(arguments_ok([(true, 3), (false, 0), (true, 1), (false, 0)]));
        assert!(!arguments_ok([(true, 0), (false, 0), (false, 0), (false, 0)]));
        assert!(!arguments_ok([(false, 3), (false, 0), (false, 0), (false, 0)]));
        let (u, n) = units(r"c:\x\name.ext");
        let s = split(&u[..n]);
        assert!(fits(&s, [(true, 3), (true, 4), (true, 5), (true, 5)]));
        assert!(!fits(&s, [(true, 2), (false, 0), (false, 0), (false, 0)]));
        assert!(fits(&s, [(false, 0), (false, 0), (false, 0), (false, 0)]));
    }

    /// `make_by` over four strings in a buffer of `size` units.
    fn make(parts: [&str; 4], size: usize) -> Option<([u32; 64], usize)> {
        let u = parts.map(units);
        let mut out = [0xffu32; 64];
        let n = make_by(u.map(|(_, n)| n), |k, i| u[k].0[i], size, |i, c| out[i] = c)?;
        assert_eq!(out[n], 0, "terminated");
        Some((out, n))
    }

    fn made(parts: [&str; 4]) -> [u8; 64] {
        let (out, n) = make(parts, 64).unwrap();
        let mut b = [0u8; 64];
        for (d, &c) in b.iter_mut().zip(&out[..n]) {
            *d = c as u8;
        }
        b
    }

    fn text(b: &[u8; 64]) -> &str {
        core::str::from_utf8(&b[..b.iter().position(|&c| c == 0).unwrap()]).unwrap()
    }

    #[test]
    fn makepath_follows_learn() {
        // Learn's example.
        let p = made(["c", r"\sample\crt\", "crt_makepath_s", "c"]);
        assert_eq!(text(&p), r"c:\sample\crt\crt_makepath_s.c");
        assert_eq!(text(&made(["d:", "dir", "name", ".txt"])), r"d:dir\name.txt");
        assert_eq!(text(&made(["", "a/b/", "f", ""])), "a/b/f");
        assert_eq!(text(&made(["", "", "f", "e"])), "f.e");
        assert_eq!(text(&made(["", "", "", ""])), "");
        assert_eq!(text(&made(["x", "", "", ""])), "x:");
        assert_eq!(text(&made(["", r"\", "", ".."])), r"\..");
        assert_eq!(text(&made(["", "d", "", "e"])), r"d\.e");
    }

    #[test]
    fn makepath_needs_room_for_the_terminator() {
        // "c:d\f.e" is 7 units.
        assert_eq!(make(["c", "d", "f", "e"], 8).map(|(_, n)| n), Some(7));
        assert!(make(["c", "d", "f", "e"], 7).is_none());
        assert!(make(["", "", "", ""], 0).is_none());
        assert_eq!(make(["", "", "", ""], 1).map(|(_, n)| n), Some(0));
    }
}
