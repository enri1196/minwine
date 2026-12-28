//! Directory lists (D1314): LB_DIR, CB_DIR and LB_ADDFILE, and the dialog
//! functions over them. The rules are [`controls::dirlist`]'s.

use crate::old::imports::{self as k, HeapBlock};
use crate::old::{SendMessageW, call, proc, ptr};
use controls::boxtext::{CB_DIR, CB_GETLBTEXT, CB_GETLBTEXTLEN, ERR, ERRSPACE, LB_DIR, LB_GETTEXT, LB_GETTEXTLEN};
use controls::dirlist as dir;
use guest_common::sync::SpinLock;
use nt_types::abi::Win32FindDataW;
use nt_types::window as op;
use nt_types::{Ptr, SPtr, narrow, wide};
use ptr::GuestPtr;

const DIRECTORY: u32 = 0x10;
const LB_RESETCONTENT: u32 = 0x184;
const LB_GETCURSEL: u32 = 0x188;
const CB_RESETCONTENT: u32 = 0x14B;
const CB_GETCURSEL: u32 = 0x147;
/// LBS_MULTIPLESEL and LBS_EXTENDEDSEL.
const MULTIPLE: u32 = 0x8 | 0x800;
/// `ERROR_MESSAGE_SYNC_ONLY`, a pointer for another process's window.
const SYNC_ONLY: u32 = 1159;

/// The entry of a file, in brackets for a directory, NUL-terminated.
fn entry(d: &Win32FindDataW) -> [u16; 264] {
    let mut e = [0u16; 264];
    let name = d.file_name;
    let n = name.iter().position(|&u| u == 0).unwrap_or(name.len());
    if d.file_attributes & DIRECTORY == 0 {
        e[..n].copy_from_slice(&name[..n]);
    } else {
        e[0] = u16::from(b'[');
        e[1..=n].copy_from_slice(&name[..n]);
        e[n + 1] = u16::from(b']');
    }
    e
}

/// Give `add` the entries of the files `spec` names that `flags` lists, and
/// of the drives: the index of the last one added, or an error. Nothing found
/// is LB_ERR (inferred).
pub(crate) fn fill(flags: u32, spec: u64, mut add: impl FnMut(u64) -> u64) -> u64 {
    if spec == 0 {
        ptr::set_last_error(87);
        return ERR;
    }
    let mut last = ERR;
    let mut d = Win32FindDataW::default();
    let find = k::FindFirstFileW(spec, ptr::addr_of(&mut d));
    if !matches!(find, u64::MAX | 0xFFFF_FFFF) {
        loop {
            // The directory itself is no name to choose; its parent is.
            let itself = d.file_name[..2] == [u16::from(b'.'), 0];
            if !itself && dir::listed(d.file_attributes, flags) {
                let mut e = entry(&d);
                last = add(ptr::addr_of(&mut e));
                if last == ERR || last == ERRSPACE {
                    break;
                }
            }
            if k::FindNextFileW(find, ptr::addr_of(&mut d)) == 0 {
                break;
            }
        }
        k::FindClose(find);
    }
    if flags & dir::DDL_DRIVES != 0 && last != ERRSPACE {
        let drives = k::GetLogicalDrives();
        for i in (0..26u16).filter(|i| drives & 1 << i != 0) {
            let mut e = [b'[', b'-', b'a', b'-', b']', 0].map(u16::from);
            e[2] += i;
            last = add(ptr::addr_of(&mut e));
            if last == ERR || last == ERRSPACE {
                break;
            }
        }
    }
    last
}

/// The paths that DDL_POSTMSGS posted and no list box has read yet: the first
/// block, each with the next one's address before its path. Nothing in the
/// message marks it, as its parameters are the program's to choose.
static POSTED: SpinLock<u64> = SpinLock::new(0);
const PATH: u64 = 8;

/// The slot, of this list, that holds the block of the path at `lp`.
fn find(first: &mut u64, lp: u64) -> Option<GuestPtr<u64>> {
    let mut slot = GuestPtr::<u64>::of(first);
    while slot.read() != 0 {
        if slot.read() + PATH == lp {
            return Some(slot);
        }
        slot = GuestPtr::new(slot.read());
    }
    None
}

/// Is `lp` a path of user32's own, in UTF-16 whatever procedure gets it?
pub(crate) fn is_posted(lp: u64) -> bool {
    find(&mut POSTED.lock(), lp).is_some()
}

/// Keep a copy of `path` until a list box reads it: the address to post.
fn post_copy(path: &[u16]) -> Option<u64> {
    let block = proc::buf(PATH + 2 * (path.len() as u64 + 1))?.into_raw();
    ptr::copy(block + PATH, path.as_ptr() as u64, 2 * path.len() as u64);
    let mut first = POSTED.lock();
    GuestPtr::<u64>::new(block).write(*first);
    *first = block;
    Some(block + PATH)
}

/// The block of the path at `lp`, if [`post_copy`] made it: the caller's now.
pub(crate) fn posted(lp: u64) -> Option<HeapBlock> {
    let mut first = POSTED.lock();
    let slot = find(&mut first, lp)?;
    let block = slot.read();
    slot.write(GuestPtr::<u64>::new(block).read());
    HeapBlock::from_raw(block)
}

/// LB_DIR for a list box: a path that DDL_POSTMSGS had copied is freed here.
/// Learn has it answer "the index of the last name added"; in a sorted list
/// Windows answers another one (native run r2, D1419): the list's last index,
/// from `count` (inferred).
pub(crate) fn lb_dir(wp: u64, lp: u64, add: impl FnMut(u64) -> u64, count: impl FnOnce() -> u64) -> u64 {
    let _copy = posted(lp);
    let last = fill(wp as u32, lp, add);
    if last == ERR || last == ERRSPACE { last } else { count().saturating_sub(1) }
}

/// LB_ADDFILE: the file's entry, in a list that DlgDirList filled.
pub(crate) fn lb_addfile(name: u64, add: impl FnMut(u64) -> u64) -> u64 {
    fill(0x37, name, add)
}

fn list(dlg: SPtr, path: u64, id: i32, id_path: i32, flags: u32, combo: bool, ansi: bool) -> u32 {
    if path == 0 {
        ptr::set_last_error(87);
        return 0;
    }
    // Both controls are looked for before anything changes (inferred).
    let control =
        |id: i32| if id == 0 { Some(0) } else { Some(crate::old::state::GetDlgItem(dlg, id)).filter(|&c| c != 0) };
    let (Some(list), Some(label)) = (control(id), control(id_path)) else { return 0 };
    if list != 0 && crate::old::state::foreign(list) {
        ptr::set_last_error(SYNC_ONLY);
        return 0;
    }
    let Some(whole) = (if ansi { proc::a_to_w(path) } else { proc::w_copy(path) }) else {
        ptr::set_last_error(8);
        return 0;
    };
    let units = ptr::units(whole.addr(), ptr::wcslen(whole.addr()));
    let (folder, filter) = match dir::filter_at(units) {
        Some(at) => (&units[..at], &units[at..]),
        None => (units, &[u16::from(b'*')][..]),
    };
    let zero_ended = |s: &[u16]| HeapBlock::from_units(s.iter().copied());
    let (Some(folder_z), Some(filter_z)) = (zero_ended(folder), zero_ended(filter)) else {
        ptr::set_last_error(8);
        return 0;
    };
    if !folder.is_empty() && k::SetCurrentDirectoryW(folder_z.addr()) == 0 {
        return 0;
    }
    // The path is [in, out], and Learn warns of a buffer that cannot be
    // written: it is left with the file name (inferred). An empty one has no
    // room for the `*`.
    if !folder.is_empty() {
        if ansi {
            let Some(a) = proc::w_to_a(filter_z.addr()) else { return 0 };
            ptr::copy(path, a.addr(), ptr::strlen(a.addr()) as u64 + 1);
        } else {
            ptr::copy(path, filter_z.addr(), 2 * (filter.len() as u64 + 1));
        }
    }
    if list != 0 {
        let (reset, fill) = if combo { (CB_RESETCONTENT, CB_DIR) } else { (LB_RESETCONTENT, LB_DIR) };
        let what = flags & !dir::DDL_POSTMSGS & 0xFFFF;
        if flags & dir::DDL_POSTMSGS == 0 {
            SendMessageW(narrow(list), reset, 0, 0);
            SendMessageW(narrow(list), fill, what as Ptr, narrow(filter_z.addr()));
        } else {
            // The box reads the path after this call: it gets a copy, its own.
            let Some(copy) = post_copy(filter) else {
                ptr::set_last_error(8);
                return 0;
            };
            if crate::old::PostMessageW(narrow(list), reset, 0, 0) == 0
                || call(op::POST, &[list, u64::from(fill), u64::from(what), copy, 1]) == 0
            {
                drop(posted(copy));
                return 0;
            }
        }
    }
    if label != 0 {
        let n = k::GetCurrentDirectoryW(0, 0);
        let Some(now) = proc::buf(2 * u64::from(n)) else {
            ptr::set_last_error(8);
            return 0;
        };
        k::GetCurrentDirectoryW(n, now.addr());
        crate::old::state::SetWindowTextW(narrow(label), narrow(now.addr()));
    }
    1
}

/// `int DlgDirListW(HWND, LPWSTR path, int list, int label, UINT flags)`: the
/// path's directory becomes the current one, the list box gets what matches
/// its file name, the label the directory's name.
#[unsafe(no_mangle)]
pub extern "system" fn DlgDirListW(dlg: SPtr, path: Ptr, id: i32, id_path: i32, flags: u32) -> u32 {
    list(dlg, wide(path), id, id_path, flags, false, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn DlgDirListA(dlg: SPtr, path: Ptr, id: i32, id_path: i32, flags: u32) -> u32 {
    list(dlg, wide(path), id, id_path, flags, false, true)
}

/// DlgDirListW for a combo box.
#[unsafe(no_mangle)]
pub extern "system" fn DlgDirListComboBoxW(dlg: SPtr, path: Ptr, id: i32, id_path: i32, flags: u32) -> u32 {
    list(dlg, wide(path), id, id_path, flags, true, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn DlgDirListComboBoxA(dlg: SPtr, path: Ptr, id: i32, id_path: i32, flags: u32) -> u32 {
    list(dlg, wide(path), id, id_path, flags, true, true)
}

fn select(dlg: SPtr, out: u64, count: i32, id: i32, combo: bool, ansi: bool) -> u32 {
    let c = crate::old::state::GetDlgItem(dlg, id);
    if c == 0 {
        return 0;
    }
    // Learn, of a list box of several selections: the buffer stays as it is
    // and the value is not zero.
    if !combo && crate::old::style_of(c, -16) & MULTIPLE != 0 {
        return 1;
    }
    let (current, text, length) =
        if combo { (CB_GETCURSEL, CB_GETLBTEXT, CB_GETLBTEXTLEN) } else { (LB_GETCURSEL, LB_GETTEXT, LB_GETTEXTLEN) };
    let i = SendMessageW(narrow(c), current, 0, 0) as i32;
    if i < 0 {
        return 0;
    }
    let n = SendMessageW(narrow(c), length, i as Ptr, 0) as i32;
    // Room for the end that is added, and for a box that keeps values.
    let Some(b) = proc::buf(2 * (n.max(4) as u64 + 2)) else {
        ptr::set_last_error(8);
        return 0;
    };
    if n < 0 || SendMessageW(narrow(c), text, i as Ptr, narrow(b.addr())) as i32 != n {
        return 0;
    }
    let (name, end) = dir::name(ptr::units(b.addr(), n as usize));
    let last = GuestPtr::<u16>::new(b.addr()).add(name.end);
    last.write(end.map_or(0, |c| c as u16));
    last.add(usize::from(end.is_some())).write(0);
    let start = b.addr() + 2 * name.start as u64;
    if count > 0 && out != 0 {
        let room = count as u64 - 1;
        if ansi {
            let Some(a) = proc::w_to_a(start) else { return 0 };
            let n = (ptr::strlen(a.addr()) as u64).min(room);
            ptr::copy(out, a.addr(), n);
            GuestPtr::<u8>::new(out).add(n as usize).write(0);
        } else {
            let n = (ptr::wcslen(start) as u64).min(room);
            ptr::copy(out, start, 2 * n);
            GuestPtr::<u16>::new(out).add(n as usize).write(0);
        }
    }
    u32::from(end.is_some())
}

/// `BOOL DlgDirSelectExW(HWND, LPWSTR out, int count, int list)`: the chosen
/// entry as the start of a path, and whether it is a directory or a drive.
#[unsafe(no_mangle)]
pub extern "system" fn DlgDirSelectExW(dlg: SPtr, out: Ptr, count: i32, id: i32) -> u32 {
    select(dlg, wide(out), count, id, false, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn DlgDirSelectExA(dlg: SPtr, out: Ptr, count: i32, id: i32) -> u32 {
    select(dlg, wide(out), count, id, false, true)
}

/// DlgDirSelectExW for a combo box.
#[unsafe(no_mangle)]
pub extern "system" fn DlgDirSelectComboBoxExW(dlg: SPtr, out: Ptr, count: i32, id: i32) -> u32 {
    select(dlg, wide(out), count, id, true, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn DlgDirSelectComboBoxExA(dlg: SPtr, out: Ptr, count: i32, id: i32) -> u32 {
    select(dlg, wide(out), count, id, true, true)
}
