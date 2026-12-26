//! The `HDROP` functions and `DragAcceptFiles` (D435). An `HDROP` is a
//! global memory handle holding a `DROPFILES` block (`DropFiles`, the names
//! as `shell::drop` lists them); the names are read in place, bounded by
//! the block's size.

use guest_common::field;
use nt_types::abi::{DropFiles, Point};
use shell::drop as df;

use crate::handle::{HDrop, Hwnd};
use crate::imports::{self as k, GlobalBlock, LocalBlock};
use crate::ptr::{self, GuestPtr, GuestSlice};

const CP_ACP: u32 = 0;
const GWL_EXSTYLE: i32 = -20;
const WS_EX_ACCEPTFILES: u64 = 0x10;
/// `DragQueryFileW`'s index for the count.
const COUNT: u32 = 0xFFFF_FFFF;

/// The locked block of `h` and the units from its names' start to its end;
/// the handle is unlocked on drop.
struct Locked {
    h: HDrop,
    header: GuestPtr<DropFiles>,
    names: Names,
}

/// The names, each with its NUL.
#[derive(Clone, Copy)]
enum Names {
    Wide(GuestSlice<u16>),
    Ansi(GuestSlice<u8>),
}

impl Names {
    /// Unit `i`, 0 past the end.
    fn at(self, i: usize) -> u16 {
        match self {
            Names::Wide(s) if i < s.len() => s.get(i),
            Names::Ansi(s) if i < s.len() => u16::from(s.get(i)),
            _ => 0,
        }
    }
}

impl Locked {
    fn new(h: HDrop) -> Option<Locked> {
        let header = k::GlobalLock(h);
        if header.is_null() {
            return None;
        }
        let size = k::GlobalSize(h) as usize;
        let off = field!(header, DropFiles.files).read() as usize;
        let start = GuestPtr::<u8>::new(header.addr() + off as u64);
        let bytes = size.saturating_sub(off);
        let names = if field!(header, DropFiles.wide).read() != 0 {
            Names::Wide(GuestSlice::new(start.cast(), bytes / 2))
        } else {
            Names::Ansi(GuestSlice::new(start, bytes))
        };
        Some(Locked { h, header, names })
    }

    fn at(&self) -> impl Fn(usize) -> u16 + use<> {
        let names = self.names;
        move |i| names.at(i)
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        k::GlobalUnlock(self.h);
    }
}

/// `UINT DragQueryFileW(HDROP hDrop, UINT iFile, LPWSTR lpszFile, UINT cch)`:
/// 0xFFFFFFFF counts the names; with a NULL buffer, a name's length in
/// characters; else the characters copied (at most `cch` - 1) before the
/// NUL. ANSI names (`fWide` 0) are converted through the ANSI code page.
/// An index past the list, or a handle that does not lock, gives 0.
#[unsafe(no_mangle)]
pub extern "system" fn DragQueryFileW(h: HDrop, index: u32, buf: GuestPtr<u16>, cch: u32) -> u32 {
    let Some(l) = Locked::new(h) else { return 0 };
    if index == COUNT {
        return df::count(l.at());
    }
    let Some((start, len)) = df::name(l.at(), index) else { return 0 };
    let names = match l.names {
        Names::Wide(names) => {
            if buf.is_null() {
                return len as u32;
            }
            let n = df::copied(len, cch);
            ptr::copy(buf.addr(), names.ptr().add(start).addr(), 2 * n as u64);
            if cch != 0 {
                buf.add(n).write(0);
            }
            return n as u32;
        }
        Names::Ansi(names) => names,
    };
    let src = names.ptr().add(start);
    let wlen = k::MultiByteToWideChar(CP_ACP, 0, src, len as i32, GuestPtr::null(), 0).max(0) as usize;
    if buf.is_null() {
        return wlen as u32;
    }
    let n = df::copied(wlen, cch);
    if cch == 0 {
        return 0;
    }
    if n != 0 {
        let Some(tmp) = LocalBlock::new(2 * wlen as u64) else { return 0 };
        k::MultiByteToWideChar(CP_ACP, 0, src, len as i32, GuestPtr::new(tmp.addr()), wlen as i32);
        ptr::copy(buf.addr(), tmp.addr(), 2 * n as u64);
    }
    buf.add(n).write(0);
    n as u32
}

/// `BOOL DragQueryPoint(HDROP hDrop, POINT *ppt)`: the drop point, and
/// TRUE when it was in the client area (`fNC` 0).
#[unsafe(no_mangle)]
pub extern "system" fn DragQueryPoint(h: HDrop, pt: GuestPtr<Point>) -> u32 {
    let Some(l) = Locked::new(h) else { return 0 };
    let from = field!(l.header, DropFiles.pt);
    field!(pt, Point.x).write(field!(from, Point.x).read());
    field!(pt, Point.y).write(field!(from, Point.y).read());
    u32::from(field!(l.header, DropFiles.nc).read() == 0)
}

/// `void DragFinish(HDROP hDrop)`: frees the handle.
#[unsafe(no_mangle)]
pub extern "system" fn DragFinish(h: HDrop) {
    // The HDROP the window's WM_DROPFILES handed the program.
    drop(GlobalBlock::from_raw(h.wide()));
}

/// `void DragAcceptFiles(HWND hWnd, BOOL fAccept)`: sets or clears the
/// window's WS_EX_ACCEPTFILES; nothing for a window that does not exist.
#[unsafe(no_mangle)]
pub extern "system" fn DragAcceptFiles(hwnd: Hwnd, accept: u32) {
    if k::IsWindow(hwnd) == 0 {
        return;
    }
    let ex = k::GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let new = if accept != 0 { ex | WS_EX_ACCEPTFILES } else { ex & !WS_EX_ACCEPTFILES };
    k::SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new);
}
