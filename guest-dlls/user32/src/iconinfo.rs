//! Icons and cursors beyond their bits (D1314): where one was loaded from
//! (GetIconInfoEx), a program's own system cursors, copies, and the icons of a
//! file in both sizes.

use crate::old::cursor::{GetIconInfo, LoadCursorW, cur};
use crate::old::ptr::{self, GuestPtr};
use crate::old::query::fail;
use crate::old::{call_e, geometry, iconfile, imports as k, proc};
use guest_common::field;
use nt_types::abi::{IconInfo, IconInfoExW};
use nt_types::window::{self as op, cursor as c};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_CURSOR_HANDLE: u32 = 1402;

const NAME: usize = 260;

/// `HICON CopyIcon(HICON)`: the program's own copy, which DestroyIcon frees.
#[unsafe(no_mangle)]
pub extern "system" fn CopyIcon(h: SPtr) -> u64 {
    cur(c::COPY, &[wide_s(h), 0, 0, 0])
}

/// The names of `ICONINFOEXA`, which follows the W form up to them.
const A_NAMES: usize = core::mem::offset_of!(IconInfoExW, mod_name);
const A_SIZE: usize = (A_NAMES + 2 * NAME).next_multiple_of(core::mem::align_of::<IconInfoExW>());

/// `BOOL GetIconInfoExW(HICON, PICONINFOEXW)`: GetIconInfo, the module and the
/// resource. An icon that came from no resource has neither. A system one is
/// said to come from user32.dll, and an icon whose module is gone from no
/// module (inferred).
fn icon_info_ex(h: SPtr, out: Ptr, ansi: bool) -> u32 {
    let out = wide(out);
    let size = if ansi { A_SIZE } else { size_of::<IconInfoExW>() };
    if out == 0 || GuestPtr::<u32>::new(out).read() as usize != size {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut info = IconInfo::default();
    if GetIconInfo(h, narrow(ptr::addr_of(&mut info))) == 0 {
        return 0;
    }
    let p = GuestPtr::<IconInfoExW>::new(out);
    field!(p, IconInfoExW.icon).write(info.icon);
    field!(p, IconInfoExW.x_hotspot).write(info.x_hotspot);
    field!(p, IconInfoExW.y_hotspot).write(info.y_hotspot);
    field!(p, IconInfoExW.mask).write(info.mask);
    field!(p, IconInfoExW.color).write(info.color);
    let (mut module, mut name) = ([0u16; NAME], [0u16; NAME]);
    let id = call_e(op::CURSOR, &[c::ORIGIN, wide_s(h), 2]).0;
    let base = call_e(op::CURSOR, &[c::ORIGIN, wide_s(h), 1, ptr::addr_of(&mut name)]).0;
    let base = if id >> 32 != 0 {
        let mut user32 = [0u16; 11];
        for (to, from) in user32.iter_mut().zip("user32.dll".encode_utf16()) {
            *to = from;
        }
        k::GetModuleHandleW(ptr::addr_of(&mut user32))
    } else {
        base
    };
    if base != 0 {
        k::GetModuleFileNameW(base, ptr::addr_of(&mut module), NAME as u32);
        module[NAME - 1] = 0;
    }
    field!(p, IconInfoExW.res_id).write(id as u16);
    if !ansi {
        field!(p, IconInfoExW.mod_name).write(module);
        field!(p, IconInfoExW.res_name).write(name);
        return 1;
    }
    let names = GuestPtr::<[u8; NAME]>::new(out + A_NAMES as u64);
    for (i, name) in [&mut module, &mut name].into_iter().enumerate() {
        let mut bytes = [0u8; NAME];
        if let Some(a) = proc::w_to_a(ptr::addr_of(name)) {
            for (to, from) in bytes[..NAME - 1].iter_mut().zip(ptr::bytes(a.addr(), ptr::strlen(a.addr()))) {
                *to = *from;
            }
        }
        names.add(i).write(bytes);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn GetIconInfoExW(h: SPtr, out: Ptr) -> u32 {
    icon_info_ex(h, out, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetIconInfoExA(h: SPtr, out: Ptr) -> u32 {
    icon_info_ex(h, out, true)
}

/// `BOOL SetSystemCursor(HCURSOR, DWORD id)`: the system cursor `id` looks
/// like the given one from now on, which is destroyed (Learn). It does so in
/// this program: the desktop's own cursors are the compositor's.
#[unsafe(no_mangle)]
pub extern "system" fn SetSystemCursor(h: SPtr, id: u32) -> u32 {
    if !crate::old::cursor::is_image(wide_s(h)) {
        return fail(ERROR_INVALID_CURSOR_HANDLE);
    }
    cur(c::REPLACE, &[u64::from(id), wide_s(h)]) as u32
}

/// `HICON GetCursorFrameInfo(HICON, LPCWSTR name, UINT step, PDWORD rate,
/// PLONG steps)` (phnt). A cursor here has one image: an animated one shows
/// its first (D430), so step 0 is the cursor itself, for no time. Another step
/// has a cursor too (native run r2, D1419): the same one (inferred). Without a
/// cursor the system's `name` is loaded, and neither number is written (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn GetCursorFrameInfo(h: SPtr, name: Ptr, _step: u32, rate: Ptr, steps: Ptr) -> u64 {
    if wide_s(h) == 0 {
        return LoadCursorW(0, name);
    }
    if !crate::old::cursor::is_image(wide_s(h)) {
        return u64::from(fail(ERROR_INVALID_CURSOR_HANDLE));
    }
    for (to, v) in [(wide(rate), 0), (wide(steps), 1)] {
        if to != 0 {
            GuestPtr::<u32>::new(to).write(v);
        }
    }
    wide_s(h)
}

/// `UINT PrivateExtractIconExW(LPCWSTR file, int index, HICON *large, HICON
/// *small, UINT count)` (phnt): the icons from the `index`th on, at the
/// system's two sizes; how many there were of the larger of the two sets. A
/// file that is not there is not 0 (native run r2, D1419) but PrivateExtractIcons'
/// 0xFFFFFFFF (Learn on that function; inferred here).
#[unsafe(no_mangle)]
pub extern "system" fn PrivateExtractIconExW(file: Ptr, index: i32, large: Ptr, small: Ptr, count: u32) -> u32 {
    /// SM_CXICON, SM_CYICON, SM_CXSMICON and SM_CYSMICON.
    const SIZES: [(i32, i32); 2] = [(11, 12), (49, 50)];
    /// PrivateExtractIcons: there is no such file.
    const NO_FILE: u32 = u32::MAX;
    let mut most = 0;
    for (icons, (cx, cy)) in [large, small].into_iter().zip(SIZES) {
        if icons == 0 || count == 0 {
            continue;
        }
        let (cx, cy) = (geometry::GetSystemMetrics(cx), geometry::GetSystemMetrics(cy));
        match iconfile::PrivateExtractIconsW(file, index, cx, cy, icons, 0, count, 0) {
            NO_FILE => return NO_FILE,
            n => most = most.max(n),
        }
    }
    most
}

#[unsafe(no_mangle)]
pub extern "system" fn PrivateExtractIconExA(file: Ptr, index: i32, large: Ptr, small: Ptr, count: u32) -> u32 {
    let Some(w) = (wide(file) != 0).then(|| proc::a_to_w(wide(file))).flatten() else { return 0 };
    PrivateExtractIconExW(narrow(w.addr()), index, large, small, count)
}
