//! Colour spaces and image colour management (P11, D1312). The display's
//! profile is sRGB, and colours are drawn as they are: managing them changes
//! nothing for a DC whose colour space is sRGB too, and any other pair would
//! need a colour engine there is none of, so it fails.

use crate::dc::{dc, dc_ok};
use crate::imports::{self as k, HeapBlock};
use crate::picture::{ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY};
use crate::ptr::{self, GuestPtr};
use crate::record::{host, host_ok};
use metafile::Fields;
use nt_types::window::{gdi_dc as d, gdi_ext as x};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_PROFILE_NOT_FOUND: u32 = 2016;
const ERROR_INVALID_COLORSPACE: u32 = 2017;
/// LOGCOLORSPACE: the fields before the file's name, and with it.
const NAME: usize = size_of::<Head>();
/// Those fields: the signature, the version, the size, and what the colour
/// space is.
type Head = [u32; 17];
/// The size's place among them.
const HEAD_SIZE: usize = 2;
const MAX_PATH: usize = 260;
const SIZE_A: usize = NAME + MAX_PATH;
const SIZE_W: usize = NAME + 2 * MAX_PATH;
const OBJ_COLORSPACE: u64 = 14;

fn fail(error: u32) -> u32 {
    ptr::set_last_error(error);
    0
}

/// The colour space a LOGCOLORSPACE describes; 0 with the error for one that
/// is none.
pub fn create(b: &[u8], unicode: bool) -> u64 {
    const SIGNATURE: u32 = 0x5053_4F43;
    const VERSION: u32 = 0x400;
    let mut w = [0u8; SIZE_W];
    let size = if unicode { SIZE_W } else { SIZE_A };
    let Some(b) = b.get(..size) else { return fail(ERROR_INVALID_PARAMETER).into() };
    let mut head = GuestPtr::<Head>::new(b.as_ptr() as u64).read();
    // Run 52106714478 for a wrong signature; for the others inferred.
    if head[..=HEAD_SIZE] != [SIGNATURE, VERSION, size as u32] {
        return fail(ERROR_INVALID_COLORSPACE).into();
    }
    if unicode {
        w.copy_from_slice(b);
    } else {
        let name = &b[NAME..];
        let n = name.iter().position(|&c| c == 0).unwrap_or(MAX_PATH - 1);
        let mut written = 0u32;
        let to = w[NAME..].as_mut_ptr() as u64;
        k::RtlMultiByteToUnicodeN(
            to,
            2 * MAX_PATH as u32 - 2,
            ptr::addr_of(&mut written),
            name.as_ptr() as u64,
            n as u32,
        );
    }
    head[HEAD_SIZE] = SIZE_W as u32;
    GuestPtr::<Head>::new(ptr::addr_of(&mut w)).write(head);
    dc(x::COLOR_SPACE, &[ptr::addr_of(&mut w)])
}

/// `HCOLORSPACE CreateColorSpaceW(LPLOGCOLORSPACEW)`: a LOGCOLORSPACE that is
/// not one is refused.
#[unsafe(no_mangle)]
pub extern "system" fn CreateColorSpaceW(about: Ptr) -> u64 {
    if wide(about) == 0 {
        return fail(ERROR_INVALID_PARAMETER).into();
    }
    create(ptr::bytes(wide(about), SIZE_W), true)
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateColorSpaceA(about: Ptr) -> u64 {
    if wide(about) == 0 {
        return fail(ERROR_INVALID_PARAMETER).into();
    }
    create(ptr::bytes(wide(about), SIZE_A), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn DeleteColorSpace(h: SPtr) -> u32 {
    dc(x::DELETE_COLOR_SPACE, &[wide_s(h)]) as u32
}

/// `HCOLORSPACE GetColorSpace(HDC)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetColorSpace(hdc: SPtr) -> u64 {
    dc(d::CURRENT_OBJECT, &[wide_s(hdc), OBJ_COLORSPACE])
}

/// Whether the colours of `h` are the display's.
fn same_as_display(h: u64) -> bool {
    const LCS_SRGB: u32 = 0x7352_4742;
    const LCS_WINDOWS_COLOR_SPACE: u32 = 0x5769_6E20;
    let mut b = [0u8; SIZE_W];
    host(&[x::COLOR_SPACE_DATA, h, ptr::addr_of(&mut b), SIZE_W as u64]) != 0
        && matches!(Fields(&b).u32(12), Some(LCS_SRGB | LCS_WINDOWS_COLOR_SPACE))
        && b[NAME..NAME + 2] == [0, 0]
}

/// Whether `hdc` manages its colours.
fn managed(hdc: u64) -> bool {
    host_ok(&[x::VALUE, hdc, x::VALUE_ICM_MODE, 0, 0]) == Some(ICM_ON as u32)
}

/// `HCOLORSPACE SetColorSpace(HDC, HCOLORSPACE)`: the one before.
#[unsafe(no_mangle)]
pub extern "system" fn SetColorSpace(hdc: SPtr, h: SPtr) -> u64 {
    if managed(wide_s(hdc)) && !same_as_display(wide_s(h)) {
        return fail(ERROR_NOT_SUPPORTED).into();
    }
    dc(x::SELECT_COLOR_SPACE, &[wide_s(hdc), wide_s(h)])
}

/// The LOGCOLORSPACEW of `h` to `to`: a handle that is no colour space is
/// ERROR_INVALID_PARAMETER (run 52106714478, a deleted one).
fn data(h: SPtr, to: u64) -> u32 {
    let ok = dc(x::COLOR_SPACE_DATA, &[wide_s(h), to, SIZE_W as u64]) as u32;
    if ok == 0 && ptr::last_error() == ERROR_INVALID_HANDLE { fail(ERROR_INVALID_PARAMETER) } else { ok }
}

/// `BOOL GetLogColorSpaceW(HCOLORSPACE, LPLOGCOLORSPACEW, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetLogColorSpaceW(h: SPtr, to: Ptr, size: u32) -> u32 {
    if wide(to) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if (size as usize) < SIZE_W {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    data(h, wide(to))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetLogColorSpaceA(h: SPtr, to: Ptr, size: u32) -> u32 {
    if wide(to) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if (size as usize) < SIZE_A {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    let (mut w, mut a) = ([0u8; SIZE_W], [0u8; SIZE_A]);
    if data(h, ptr::addr_of(&mut w)) == 0 {
        return 0;
    }
    let mut head = GuestPtr::<Head>::new(ptr::addr_of(&mut w)).read();
    head[HEAD_SIZE] = SIZE_A as u32;
    GuestPtr::<Head>::new(ptr::addr_of(&mut a)).write(head);
    let name = &w[NAME..];
    let n = name.as_chunks::<2>().0.iter().position(|c| *c == [0, 0]).unwrap_or(MAX_PATH - 1);
    let mut written = 0u32;
    let room = MAX_PATH as u32 - 1;
    let at = a[NAME..].as_mut_ptr() as u64;
    k::RtlUnicodeToMultiByteN(at, room, ptr::addr_of(&mut written), name.as_ptr() as u64, 2 * n as u32);
    ptr::copy(wide(to), a.as_ptr() as u64, SIZE_A as u64);
    1
}

const ICM_OFF: i32 = 1;
const ICM_ON: i32 = 2;

/// `int SetICMMode(HDC, int)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetICMMode(hdc: SPtr, mode: i32) -> i32 {
    const ICM_QUERY: i32 = 3;
    const ICM_DONE_OUTSIDEDC: i32 = 4;
    let h = wide_s(hdc);
    let Some(now) = dc_ok(x::VALUE, &[h, x::VALUE_ICM_MODE, 0, 0]) else { return 0 };
    let to = match mode {
        ICM_QUERY => return now as i32,
        ICM_ON if !same_as_display(host(&[d::CURRENT_OBJECT, h, OBJ_COLORSPACE])) => {
            return fail(ERROR_NOT_SUPPORTED) as i32;
        }
        ICM_ON => ICM_ON,
        ICM_OFF | ICM_DONE_OUTSIDEDC => ICM_OFF,
        _ => return fail(ERROR_INVALID_PARAMETER) as i32,
    };
    dc_ok(x::VALUE, &[h, x::VALUE_ICM_MODE, 1, to as u64]).is_some().into()
}

/// `BOOL CheckColorsInGamut(HDC, LPVOID, LPVOID, DWORD)`: every RGB colour is
/// in the display's gamut, sRGB, which is the DC's colour space as well.
#[unsafe(no_mangle)]
pub extern "system" fn CheckColorsInGamut(hdc: SPtr, triples: Ptr, results: Ptr, count: u32) -> u32 {
    let h = wide_s(hdc);
    if dc_ok(x::VALUE, &[h, x::VALUE_ICM_MODE, 0, 0]).is_none() {
        return 0;
    }
    // Learn: only with colour management on (the error is inferred).
    if !managed(h) || wide(triples) == 0 || wide(results) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    ptr::fill(wide(results), count.into(), 0);
    1
}

/// `BOOL ColorMatchToTarget(HDC, HDC target, DWORD action)`: a preview on the
/// display of the display.
#[unsafe(no_mangle)]
pub extern "system" fn ColorMatchToTarget(hdc: SPtr, target: SPtr, action: u32) -> u32 {
    const CS_ENABLE: u32 = 1;
    const CS_DELETE_TRANSFORM: u32 = 3;
    let known = |h: SPtr| dc_ok(x::VALUE, &[wide_s(h), x::VALUE_ICM_MODE, 0, 0]).is_some();
    if !known(hdc) || action == CS_ENABLE && !known(target) {
        return 0;
    }
    if !(CS_ENABLE..=CS_DELETE_TRANSFORM).contains(&action) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    // Learn: both have it on (the error is inferred).
    if action == CS_ENABLE && !(managed(wide_s(hdc)) && managed(wide_s(target))) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    1
}

// ------------------------------------------------------------ profiles

/// The path of the DC's profile; the caller has the block.
fn profile(hdc: SPtr) -> Option<HeapBlock> {
    let mut n = 0u32;
    crate::dc::GetICMProfileW(hdc, narrow(ptr::addr_of(&mut n)), narrow(0));
    let b = HeapBlock::new_zeroed(2 * u64::from(n.clamp(1, 1 << 15)) + 2)?;
    (crate::dc::GetICMProfileW(hdc, narrow(ptr::addr_of(&mut n)), narrow(b.addr())) != 0).then_some(b)
}

/// `BOOL GetICMProfileA(HDC, LPDWORD, LPSTR)`: as GetICMProfileW, in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn GetICMProfileA(hdc: SPtr, size: Ptr, name: Ptr) -> u32 {
    if wide(size) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let Some(path) = profile(hdc) else { return 0 };
    let mut a = crate::picture::list();
    let units = ptr::bytes(path.addr(), 2 * ptr::wcslen(path.addr()) + 2);
    if !crate::convert::to_ansi(units, &mut a) {
        return fail(ERROR_NOT_ENOUGH_MEMORY);
    }
    let size = GuestPtr::<u32>::new(wide(size));
    let room = size.read() as usize;
    size.write(a.len() as u32);
    if wide(name) == 0 || room < a.len() {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    ptr::copy(wide(name), a.as_ptr() as u64, a.len() as u64);
    1
}

/// `BOOL SetICMProfileW(HDC, LPWSTR)`: the display's own profile, which the DC
/// has already. Another one would have to be read and applied.
#[unsafe(no_mangle)]
pub extern "system" fn SetICMProfileW(hdc: SPtr, name: Ptr) -> u32 {
    if wide(name) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let Some(path) = profile(hdc) else { return fail(ERROR_INVALID_HANDLE) };
    let fold = |c: u16| if (0x41..=0x5A).contains(&c) { c + 0x20 } else { c };
    let of = |at: u64| ptr::units(at, ptr::wcslen(at)).iter().map(move |&c| fold(c));
    if of(wide(name)).eq(of(path.addr())) { 1 } else { fail(ERROR_NOT_SUPPORTED) }
}

#[unsafe(no_mangle)]
pub extern "system" fn SetICMProfileA(hdc: SPtr, name: Ptr) -> u32 {
    crate::ext_font::widen_z(name).map_or(0, |w| SetICMProfileW(hdc, narrow(w.addr())))
}

/// `int EnumICMProfilesW(HDC, ICMENUMPROCW, LPARAM)`: the profiles of the DC's
/// device: the display has the one.
#[unsafe(no_mangle)]
pub extern "system" fn EnumICMProfilesW(hdc: SPtr, proc: Ptr, data: SPtr) -> i32 {
    const NONE: i32 = -1;
    let Some(path) = profile(hdc).filter(|_| wide(proc) != 0) else { return NONE };
    let f = ptr::GuestFn::<extern "system" fn(Ptr, SPtr) -> i32>::new(wide(proc));
    f.call((narrow(path.addr()), data))
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumICMProfilesA(hdc: SPtr, proc: Ptr, data: SPtr) -> i32 {
    const NONE: i32 = -1;
    let Some(path) = profile(hdc).filter(|_| wide(proc) != 0) else { return NONE };
    let mut a = crate::picture::list();
    if !crate::convert::to_ansi(ptr::bytes(path.addr(), 2 * ptr::wcslen(path.addr()) + 2), &mut a) {
        return NONE;
    }
    let f = ptr::GuestFn::<extern "system" fn(Ptr, SPtr) -> i32>::new(wide(proc));
    f.call((narrow(a.as_ptr() as u64), data))
}

/// `BOOL UpdateICMRegKeyW(DWORD, LPWSTR, LPWSTR, UINT)`: no profile can be
/// installed, and none but the display's is. Windows Server 2025 says
/// ERROR_NOT_SUPPORTED of a bad argument and of no profile, too (run
/// 52106714478); ICM_QUERYPROFILE's error is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn UpdateICMRegKeyW(reserved: u32, _cmid: Ptr, name: Ptr, command: u32) -> u32 {
    const ICM_QUERYPROFILE: u32 = 3;
    let asked = reserved == 0 && wide(name) != 0 && command == ICM_QUERYPROFILE;
    fail(if asked { ERROR_PROFILE_NOT_FOUND } else { ERROR_NOT_SUPPORTED })
}

#[unsafe(no_mangle)]
pub extern "system" fn UpdateICMRegKeyA(reserved: u32, cmid: Ptr, name: Ptr, command: u32) -> u32 {
    UpdateICMRegKeyW(reserved, cmid, name, command)
}
