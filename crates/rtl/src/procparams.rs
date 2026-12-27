//! `RTL_USER_PROCESS_PARAMETERS` blocks built by
//! `RtlCreateProcessParametersEx`, and the pointer form changes of
//! `RtlNormalizeProcessParams` and `RtlDeNormalizeProcessParams` (D986).
//!
//! A block is one allocation: the structure, then its eight strings, then a
//! copy of the environment. Nothing here was observed on Windows; the rules
//! are inferred from the functions' documented prototypes (phnt) and
//! ReactOS's description of them, read for behaviour (D986, "Inferred").

use nt_types::abi::{BuffPtr, Plain, RtlUserProcessParameters, UnicodeString};

/// `RTL_USER_PROC_PARAMS_NORMALIZED`: the string buffers hold addresses,
/// not offsets from the block.
pub const NORMALIZED: u32 = RtlUserProcessParameters::FLAG_NORMALIZED;

/// Bytes the current directory's buffer always has room for: `MAX_PATH`
/// units.
const CURRENT_DIRECTORY_BYTES: usize = 2 * RtlUserProcessParameters::CURRENT_DIRECTORY_CHARS;

/// A caller's string: its `Length` bytes and its `MaximumLength`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Text<'a> {
    pub bytes: &'a [u8],
    pub maximum_length: u16,
}

/// What a block is made from, after the defaults
/// (`RtlCreateProcessParametersEx` fills in the NULL arguments).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inputs<'a> {
    /// The current directory's DOS path; a trailing backslash is added.
    pub current_directory: &'a [u8],
    pub dll_path: Text<'a>,
    pub image_path_name: Text<'a>,
    pub command_line: Text<'a>,
    pub window_title: Text<'a>,
    pub desktop_info: Text<'a>,
    pub shell_info: Text<'a>,
    /// `None`: an empty `RuntimeData` with no buffer.
    pub runtime_data: Option<Text<'a>>,
    /// The environment block's bytes, its final empty entry included;
    /// empty for none.
    pub environment: &'a [u8],
    /// Taken from the creating process.
    pub current_directory_handle: u64,
    pub console_handle: u64,
    pub console_flags: u32,
}

/// The block's sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// `Length` and `MaximumLength`: the structure and its strings.
    pub length: usize,
    /// Where the environment's copy starts.
    pub environment: usize,
    /// The whole allocation.
    pub total: usize,
}

fn align8(n: usize) -> usize {
    n.next_multiple_of(8)
}

const BACKSLASH: [u8; 2] = [b'\\', 0];

/// The current directory with its trailing backslash: does it need one?
fn needs_backslash(dir: &[u8]) -> bool {
    dir.len() >= 2 && dir[dir.len() - 2..] != BACKSLASH
}

/// Room for a string of `len` bytes, its NUL and at least `declared`.
fn room(len: usize, declared: usize) -> usize {
    (len + 2).max(declared)
}

/// The eight strings in the order they are laid out: their bytes, the
/// bytes added after them (the directory's backslash) and their room.
fn strings<'a>(i: &Inputs<'a>) -> [(&'a [u8], bool, usize); 8] {
    let t = |t: Text<'a>| (t.bytes, false, room(t.bytes.len(), t.maximum_length.into()));
    let slash = needs_backslash(i.current_directory);
    let dir_len = i.current_directory.len() + if slash { 2 } else { 0 };
    [
        (i.current_directory, slash, room(dir_len, CURRENT_DIRECTORY_BYTES)),
        t(i.dll_path),
        (i.image_path_name.bytes, false, i.image_path_name.bytes.len() + 2),
        (i.command_line.bytes, false, i.command_line.bytes.len() + 2),
        t(i.window_title),
        t(i.desktop_info),
        t(i.shell_info),
        i.runtime_data.map_or((&[][..], false, 0), t),
    ]
}

/// The sizes of the block for `i`; `None` when a string does not fit a
/// `UNICODE_STRING`.
pub fn layout(i: &Inputs) -> Option<Layout> {
    let mut off = RtlUserProcessParameters::SIZE;
    for (_, _, room) in strings(i) {
        if room > 0xFFFF {
            return None;
        }
        off = align8(off) + room;
    }
    let environment = align8(off);
    Some(Layout { length: off, environment, total: environment + i.environment.len() })
}

/// The string fields of `p`, in layout order.
fn fields(p: &mut RtlUserProcessParameters) -> [&mut UnicodeString; 8] {
    [
        &mut p.current_directory.dos_path,
        &mut p.dll_path,
        &mut p.image_path_name,
        &mut p.command_line,
        &mut p.window_title,
        &mut p.desktop_info,
        &mut p.shell_info,
        &mut p.runtime_data,
    ]
}

/// Write the block for `i`, to be placed at `base`, through `put(offset,
/// bytes)` into [`layout`]'s `total` bytes, which the caller has zeroed.
/// With `normalized` the buffers are addresses; without, offsets from
/// `base`. The structure written comes back; `None` when `i` has no layout
/// (nothing is written then).
pub fn write(
    i: &Inputs,
    base: u64,
    normalized: bool,
    mut put: impl FnMut(usize, &[u8]),
) -> Option<RtlUserProcessParameters> {
    let l = layout(i)?;
    let mut p = RtlUserProcessParameters {
        maximum_length: l.length as u32,
        length: l.length as u32,
        flags: NORMALIZED,
        console_handle: nt_types::narrow(i.console_handle),
        console_flags: i.console_flags,
        ..RtlUserProcessParameters::default()
    };
    p.current_directory.handle = nt_types::narrow(i.current_directory_handle);
    let mut off = RtlUserProcessParameters::SIZE;
    let runtime_present = i.runtime_data.is_some();
    for (n, ((bytes, slash, room), field)) in strings(i).into_iter().zip(fields(&mut p)).enumerate() {
        off = align8(off);
        if n == 7 && !runtime_present {
            continue;
        }
        put(off, bytes);
        let mut len = bytes.len();
        if slash {
            put(off + len, &BACKSLASH);
            len += 2;
        }
        *field = UnicodeString {
            length: len as u16,
            maximum_length: room as u16,
            buffer: BuffPtr::new(base.wrapping_add(off as u64)),
        };
        off += room;
    }
    if !i.environment.is_empty() {
        put(l.environment, i.environment);
        p.environment = nt_types::narrow(base.wrapping_add(l.environment as u64));
        p.environment_size = nt_types::narrow(i.environment.len() as u64);
    }
    if !normalized {
        denormalize(&mut p, base);
    }
    let mut head = [0u8; RtlUserProcessParameters::SIZE];
    p.write_to(&mut head);
    put(0, &head);
    Some(p)
}

/// The structure `made` with `template`'s settings, for
/// `RtlCreateProcessParametersWithTemplate`: the standard handles, the window
/// placement and the debug flags, which a block's [`Inputs`] do not have.
pub fn with_settings(made: RtlUserProcessParameters, template: &RtlUserProcessParameters) -> RtlUserProcessParameters {
    let t = template;
    RtlUserProcessParameters {
        flags: made.flags | t.flags & !NORMALIZED,
        debug_flags: t.debug_flags,
        standard_input: t.standard_input,
        standard_output: t.standard_output,
        standard_error: t.standard_error,
        starting_x: t.starting_x,
        starting_y: t.starting_y,
        count_x: t.count_x,
        count_y: t.count_y,
        count_chars_x: t.count_chars_x,
        count_chars_y: t.count_chars_y,
        fill_attribute: t.fill_attribute,
        window_flags: t.window_flags,
        show_window_flags: t.show_window_flags,
        ..made
    }
}

/// `RtlNormalizeProcessParams` on a block at `base`: each non-NULL string
/// buffer, an offset, becomes `base` plus it, and the flag is set. A block
/// already normalized is left as it is. `Environment` is not changed.
pub fn normalize(p: &mut RtlUserProcessParameters, base: u64) {
    if p.flags & NORMALIZED != 0 {
        return;
    }
    for s in fields(p) {
        if !s.buffer.is_null() {
            s.buffer = BuffPtr::new(s.buffer.addr().wrapping_add(base));
        }
    }
    p.flags |= NORMALIZED;
}

/// `RtlDeNormalizeProcessParams`: [`normalize`]'s inverse, for a block
/// flagged as normalized.
pub fn denormalize(p: &mut RtlUserProcessParameters, base: u64) {
    if p.flags & NORMALIZED == 0 {
        return;
    }
    for s in fields(p) {
        if !s.buffer.is_null() {
            s.buffer = BuffPtr::new(s.buffer.addr().wrapping_sub(base));
        }
    }
    p.flags &= !NORMALIZED;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;
    use std::vec::Vec;

    extern crate std;

    fn w(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn text(b: &[u8]) -> Text<'_> {
        Text { bytes: b, maximum_length: b.len() as u16 }
    }

    /// The block for `i` at `base`, as bytes.
    fn build(i: &Inputs, base: u64, normalized: bool) -> Option<(RtlUserProcessParameters, Vec<u8>)> {
        let mut out = vec![0u8; layout(i)?.total];
        let p = write(i, base, normalized, |at, b| out[at..at + b.len()].copy_from_slice(b))?;
        Some((p, out))
    }

    fn string_at(out: &[u8], s: UnicodeString, base: u64) -> &[u8] {
        let at = (s.buffer.addr() - base) as usize;
        &out[at..at + s.length as usize]
    }

    #[test]
    fn a_normalized_block_holds_its_strings_after_the_structure_and_the_environment_last() {
        let (dir, image, title) = (w("C:\\work"), w("\\??\\C:\\app\\a.dll"), w("t"));
        let env = w("A=1\0B=2\0\0");
        let i = Inputs {
            current_directory: &dir,
            image_path_name: text(&image),
            command_line: text(&image),
            window_title: text(&title),
            environment: &env,
            current_directory_handle: 0x24,
            console_handle: 0x7,
            console_flags: 1,
            ..Inputs::default()
        };
        let l = layout(&i).unwrap();
        let base = 0x10_0000;
        let (p, out) = build(&i, base, true).unwrap();
        assert_eq!(out.len(), l.total);
        assert_eq!(RtlUserProcessParameters::read_from(&out).unwrap(), p);
        assert_eq!((p.length as usize, p.maximum_length as usize), (l.length, l.length));
        assert_eq!(p.flags, NORMALIZED);
        assert_eq!((p.current_directory.handle, p.console_handle, p.console_flags), (0x24, 0x7, 1));
        // The directory gains its backslash and keeps MAX_PATH units of room.
        assert_eq!(string_at(&out, p.current_directory.dos_path, base), &w("C:\\work\\")[..]);
        assert_eq!(p.current_directory.dos_path.maximum_length, 520);
        assert_eq!(p.current_directory.dos_path.buffer.addr(), base + RtlUserProcessParameters::SIZE as u64);
        assert_eq!(string_at(&out, p.image_path_name, base), &image[..]);
        assert_eq!(p.image_path_name.maximum_length as usize, image.len() + 2);
        assert_eq!(string_at(&out, p.command_line, base), &image[..]);
        assert_eq!(string_at(&out, p.window_title, base), &title[..]);
        // Empty strings are terminated; no RuntimeData has no buffer.
        assert_eq!((p.dll_path.length, p.dll_path.maximum_length), (0, 2));
        assert!(!p.dll_path.buffer.is_null());
        assert_eq!(p.runtime_data, UnicodeString::default());
        // Every buffer is 8-aligned, inside the block, NUL-terminated.
        let mut q = p;
        for s in fields(&mut q).into_iter().take(7) {
            let at = (s.buffer.addr() - base) as usize;
            assert_eq!(at % 8, 0);
            assert!(at + s.maximum_length as usize <= l.length);
            assert_eq!(&out[at + s.length as usize..at + s.length as usize + 2], &[0, 0]);
        }
        assert_eq!(p.environment, base + l.environment as u64);
        assert_eq!(p.environment_size as usize, env.len());
        assert_eq!(&out[l.environment..], &env[..]);
    }

    #[test]
    fn without_the_flag_the_buffers_are_offsets_and_normalizing_restores_them() {
        let image = w("x.exe");
        let rd = [1u8, 2, 3];
        let i = Inputs {
            image_path_name: text(&image),
            command_line: text(&image),
            runtime_data: Some(text(&rd)),
            ..Inputs::default()
        };
        let base = 0x7000_0000;
        let (normal, _) = build(&i, base, true).unwrap();
        let (mut p, out) = build(&i, base, false).unwrap();
        assert_eq!(RtlUserProcessParameters::read_from(&out).unwrap(), p, "the offset form is what is stored");
        assert_eq!(p.flags & NORMALIZED, 0);
        assert!(p.image_path_name.buffer.addr() < 0x1000, "an offset");
        assert_eq!(p.environment, 0, "no environment: none copied");
        normalize(&mut p, base);
        assert_eq!(p, normal);
        normalize(&mut p, base);
        assert_eq!(p, normal, "normalizing twice changes nothing");
        denormalize(&mut p, base);
        denormalize(&mut p, base);
        assert_eq!(p.image_path_name.buffer.addr(), normal.image_path_name.buffer.addr() - base);
        assert_eq!(p.runtime_data.length, 3);
    }

    #[test]
    fn declared_room_is_kept_and_oversized_strings_have_no_layout() {
        let (path, dir) = (w("C:\\x"), w("C:\\"));
        let i = Inputs {
            current_directory: &dir,
            dll_path: Text { bytes: &path, maximum_length: 100 },
            ..Inputs::default()
        };
        let (p, _) = build(&i, 0, true).unwrap();
        assert_eq!(p.dll_path.maximum_length, 100);
        assert_eq!(p.current_directory.dos_path.length, 6, "a backslash already there is not doubled");
        let big = vec![0u8; 0xFFFE];
        assert_eq!(layout(&Inputs { image_path_name: text(&big), ..Inputs::default() }), None);
        let mut wrote = false;
        let none = write(&Inputs { image_path_name: text(&big), ..Inputs::default() }, 0, true, |_, _| wrote = true);
        assert_eq!((none, wrote), (None, false), "nothing is written without a layout");
    }

    #[test]
    fn a_templates_settings_stay_and_its_strings_do_not() {
        let made = RtlUserProcessParameters { flags: NORMALIZED, length: 7, console_flags: 1, ..Default::default() };
        let template = RtlUserProcessParameters {
            flags: 0x4000,
            length: 9,
            console_flags: 2,
            starting_x: 3,
            show_window_flags: 5,
            standard_error: 0x40,
            environment: 0x1000,
            ..Default::default()
        };
        let p = with_settings(made, &template);
        assert_eq!((p.flags, p.length, p.console_flags), (0x4001, 7, 1));
        assert_eq!((p.starting_x, p.show_window_flags, p.standard_error, p.environment), (3, 5, 0x40, 0));
        let offsets = with_settings(
            RtlUserProcessParameters::default(),
            &RtlUserProcessParameters { flags: 0x4001, ..Default::default() },
        );
        assert_eq!(offsets.flags, 0x4000, "a block with offsets does not say it is normalized");
    }
}
