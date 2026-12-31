//! Colour spaces and image colour management (P11, D1312). The display's
//! profile is sRGB, and colours are drawn as they are: managing them changes
//! nothing for a DC whose colour space is sRGB too, and any other pair would
//! need a colour engine there is none of, so it fails.

use nt_types::SPtr;
use nt_types::window::{gdi_dc as d, gdi_ext as x};

use crate::bridge::{OrLast, Win32, dc, error, fail, host_dc};
use crate::ext::value;
use crate::handle::*;
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice, called, keeping};
use crate::record::current;
use crate::text::{Ansi, AnsiName};

const MAX_PATH: usize = 260;
/// The words of a LOGCOLORSPACE before the file's name: the signature, the
/// version, the size, and what the colour space is.
const HEAD: usize = 17;
/// The size's place among them, and that of what the colour space is.
const SIZE: usize = 2;
const KIND: usize = 3;
/// `LOGCOLORSPACEW` and `LOGCOLORSPACEA`: [`HEAD`], and the name behind it.
pub type LogColorSpaceW = [u32; HEAD + MAX_PATH / 2];
pub type LogColorSpaceA = [u32; HEAD + MAX_PATH / 4];
const SIZE_W: u32 = size_of::<LogColorSpaceW>() as u32;
const SIZE_A: u32 = size_of::<LogColorSpaceA>() as u32;
const OBJ_COLORSPACE: u32 = 14;

/// The name in one of the two.
fn name<T, U>(about: &mut T) -> GuestPtr<U> {
    GuestPtr::of(about).cast::<u32>().add(HEAD).cast()
}

/// Whether the fields before the name are a LOGCOLORSPACE's of `size` bytes: run
/// 52106714478 for a wrong signature; for the others inferred.
fn check(about: &[u32], size: u32) -> Result<(), Win32> {
    const SIGNATURE: u32 = 0x5053_4F43;
    const VERSION: u32 = 0x400;
    if about[..=SIZE] == [SIGNATURE, VERSION, size] { Ok(()) } else { Err(error::INVALID_COLORSPACE) }
}

fn create_w(mut about: LogColorSpaceW) -> Result<HColorSpace, Win32> {
    check(&about, SIZE_W)?;
    let r = dc(x::COLOR_SPACE, (GuestPtr::of(&mut about),));
    if r.failed() { Err(r.error) } else { Ok(r.value()) }
}

fn create_a(mut about: LogColorSpaceA) -> Result<HColorSpace, Win32> {
    check(&about, SIZE_A)?;
    let mut w: LogColorSpaceW = [0; HEAD + MAX_PATH / 2];
    w[..HEAD].copy_from_slice(&about[..HEAD]);
    w[SIZE] = SIZE_W;
    let from = GuestSlice::<u8>::new(name(&mut about), MAX_PATH);
    let n = from.iter().position(|c| c == 0).unwrap_or(MAX_PATH - 1);
    let mut written = 0u32;
    k::RtlMultiByteToUnicodeN(name(&mut w), 2 * MAX_PATH as u32 - 2, GuestPtr::of(&mut written), from.ptr(), n as u32);
    create_w(w)
}

/// The colour space that a record's LOGCOLORSPACE describes; NULL with the error for
/// one that is none.
pub fn create(b: &[u8], unicode: bool) -> HColorSpace {
    fn words<const N: usize>(b: &[u8]) -> Option<[u32; N]> {
        let mut w = [0; N];
        for (to, from) in w.iter_mut().zip(b.get(..4 * N)?.as_chunks::<4>().0) {
            *to = u32::from_le_bytes(*from);
        }
        Some(w)
    }
    let made = if unicode { words(b).map(create_w) } else { words(b).map(create_a) };
    made.unwrap_or(Err(Win32::INVALID_PARAMETER)).or_last()
}

/// `HCOLORSPACE CreateColorSpaceW(LPLOGCOLORSPACEW)`: a LOGCOLORSPACE that is
/// not one is refused.
#[unsafe(no_mangle)]
pub extern "system" fn CreateColorSpaceW(about: GuestPtr<LogColorSpaceW>) -> HColorSpace {
    if about.is_null() { fail(Win32::INVALID_PARAMETER) } else { create_w(about.read()).or_last() }
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateColorSpaceA(about: GuestPtr<LogColorSpaceA>) -> HColorSpace {
    if about.is_null() { fail(Win32::INVALID_PARAMETER) } else { create_a(about.read()).or_last() }
}

#[unsafe(no_mangle)]
pub extern "system" fn DeleteColorSpace(h: HColorSpace) -> u32 {
    dc(x::DELETE_COLOR_SPACE, (h,)).told()
}

/// `HCOLORSPACE GetColorSpace(HDC)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetColorSpace(hdc: HDc) -> HColorSpace {
    dc(d::CURRENT_OBJECT, (hdc, OBJ_COLORSPACE)).told()
}

/// Whether the colours of `h` are the display's.
fn same_as_display(h: HColorSpace) -> bool {
    const LCS_SRGB: u32 = 0x7352_4742;
    const LCS_WINDOWS_COLOR_SPACE: u32 = 0x5769_6E20;
    let mut about: LogColorSpaceW = [0; HEAD + MAX_PATH / 2];
    !host_dc(x::COLOR_SPACE_DATA, (h, GuestPtr::of(&mut about), SIZE_W)).failed()
        && matches!(about[KIND], LCS_SRGB | LCS_WINDOWS_COLOR_SPACE)
        && about[HEAD] as u16 == 0
}

/// Whether `hdc` manages its colours.
fn managed(hdc: HDc) -> bool {
    host_dc(x::VALUE, (hdc, x::VALUE_ICM_MODE, false, 0u32)).marked() == Some(ICM_ON)
}

/// `HCOLORSPACE SetColorSpace(HDC, HCOLORSPACE)`: the one before.
#[unsafe(no_mangle)]
pub extern "system" fn SetColorSpace(hdc: HDc, h: HColorSpace) -> HColorSpace {
    if managed(hdc) && !same_as_display(h) {
        return fail(Win32::NOT_SUPPORTED);
    }
    dc(x::SELECT_COLOR_SPACE, (hdc, h)).told()
}

/// The LOGCOLORSPACEW of `h` to `to`: a handle that is no colour space is
/// ERROR_INVALID_PARAMETER (run 52106714478, a deleted one).
fn data(h: HColorSpace, to: GuestPtr<LogColorSpaceW>) -> Result<(), Win32> {
    let r = dc(x::COLOR_SPACE_DATA, (h, to, SIZE_W));
    match r.error {
        _ if !r.failed() => Ok(()),
        Win32::INVALID_HANDLE => Err(Win32::INVALID_PARAMETER),
        e => Err(e),
    }
}

/// Whether a program's buffer of `size` bytes takes `needed`.
fn room<T>(to: GuestPtr<T>, size: u32, needed: u32) -> Result<(), Win32> {
    if to.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    if size < needed { Err(Win32::INSUFFICIENT_BUFFER) } else { Ok(()) }
}

/// `BOOL GetLogColorSpaceW(HCOLORSPACE, LPLOGCOLORSPACEW, DWORD)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetLogColorSpaceW(h: HColorSpace, to: GuestPtr<LogColorSpaceW>, size: u32) -> u32 {
    room(to, size, SIZE_W).and_then(|()| data(h, to)).or_last()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetLogColorSpaceA(h: HColorSpace, out: GuestPtr<LogColorSpaceA>, size: u32) -> u32 {
    let mut w: LogColorSpaceW = [0; HEAD + MAX_PATH / 2];
    let got = room(out, size, SIZE_A).and_then(|()| data(h, GuestPtr::of(&mut w)));
    if got.is_ok() {
        let mut a: LogColorSpaceA = [0; HEAD + MAX_PATH / 4];
        a[..HEAD].copy_from_slice(&w[..HEAD]);
        a[SIZE] = SIZE_A;
        let from = GuestSlice::<u16>::new(name(&mut w), MAX_PATH);
        let n = from.iter().position(|c| c == 0).unwrap_or(MAX_PATH - 1);
        let to = GuestSlice::<u8>::new(name(&mut a), MAX_PATH - 1);
        crate::text::to_ansi(to, GuestSlice::new(from.ptr(), n));
        out.write(a);
    }
    got.or_last()
}

const ICM_OFF: u32 = 1;
const ICM_ON: u32 = 2;

/// Whether colours are managed on a DC; the error of a handle that is none is told.
fn mode(hdc: HDc) -> Option<u32> {
    value(hdc, x::VALUE_ICM_MODE, None).told_marked()
}

/// `int SetICMMode(HDC, int)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetICMMode(hdc: HDc, to: u32) -> i32 {
    const ICM_QUERY: u32 = 3;
    const ICM_DONE_OUTSIDEDC: u32 = 4;
    let Some(now) = mode(hdc) else { return 0 };
    let to = match to {
        ICM_QUERY => return now as i32,
        ICM_ON if !same_as_display(current(hdc, OBJ_COLORSPACE).into()) => return fail(Win32::NOT_SUPPORTED),
        ICM_ON => ICM_ON,
        ICM_OFF | ICM_DONE_OUTSIDEDC => ICM_OFF,
        _ => return fail(Win32::INVALID_PARAMETER),
    };
    value(hdc, x::VALUE_ICM_MODE, Some(to)).told_marked().is_some().into()
}

/// `BOOL CheckColorsInGamut(HDC, LPVOID, LPVOID, DWORD)`: every RGB colour is
/// in the display's gamut, sRGB, which is the DC's colour space as well.
#[unsafe(no_mangle)]
pub extern "system" fn CheckColorsInGamut(hdc: HDc, triples: GuestPtr<u8>, results: GuestPtr<u8>, count: u32) -> u32 {
    let Some(mode) = mode(hdc) else { return 0 };
    // Learn: only with colour management on (the error is inferred).
    if mode != ICM_ON || triples.is_null() || results.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    GuestSlice::new(results, count as usize).fill(0);
    1
}

/// `BOOL ColorMatchToTarget(HDC, HDC target, DWORD action)`: a preview on the
/// display of the display.
#[unsafe(no_mangle)]
pub extern "system" fn ColorMatchToTarget(hdc: HDc, target: HDc, action: u32) -> u32 {
    const CS_ENABLE: u32 = 1;
    const CS_DELETE_TRANSFORM: u32 = 3;
    if mode(hdc).is_none() || action == CS_ENABLE && mode(target).is_none() {
        return 0;
    }
    if (CS_ENABLE + 1..=CS_DELETE_TRANSFORM).contains(&action) {
        return 1;
    }
    // Learn: both have it on, which is looked at first (run C51).
    if !(managed(hdc) && managed(target)) {
        const ICM_NOT_ENABLED: Win32 = Win32(2018);
        return fail(ICM_NOT_ENABLED);
    }
    if action != CS_ENABLE {
        return fail(Win32::INVALID_PARAMETER);
    }
    1
}

// ------------------------------------------------------------ profiles

/// The path of a DC's profile, its NUL behind it.
struct Profile(HeapBlock);

impl Profile {
    /// `None` sets the error.
    fn of(hdc: HDc) -> Option<Profile> {
        let mut n = 0u32;
        let _ = dc(d::ICM, (hdc, GuestPtr::of(&mut n), GuestPtr::<u16>::null()));
        let block = HeapBlock::new_zeroed(2 * u64::from(n.clamp(1, 1 << 15)) + 2)?;
        let got = dc(d::ICM, (hdc, GuestPtr::of(&mut n), block.start::<u16>()));
        (got.told::<u32>() != 0).then_some(Profile(block))
    }

    fn at(&self) -> GuestPtr<u16> {
        self.0.start()
    }

    /// Its units, the NUL not among them.
    fn units(&self) -> &[u16] {
        ptr::units(self.0.addr(), ptr::wcslen(self.0.addr()))
    }

    /// In the ANSI code page, with the NUL.
    fn ansi(&self) -> Result<Ansi, Win32> {
        Ansi::of(GuestSlice::new(self.at(), self.units().len() + 1))
    }
}

/// `BOOL GetICMProfileA(HDC, LPDWORD, LPSTR)`: as GetICMProfileW, in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn GetICMProfileA(hdc: HDc, size: GuestPtr<u32>, name: GuestPtr<u8>) -> u32 {
    if size.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let Some(path) = Profile::of(hdc) else { return 0 };
    let a = match path.ansi() {
        Ok(a) => a,
        Err(e) => return fail(e),
    };
    drop(path);
    let (_, given) = keeping(a, |a| {
        let room = size.read_once();
        size.write(a.len());
        if name.is_null() || room < a.len() {
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        ptr::copy(name.addr(), a.bytes().ptr().addr(), a.len().into());
        Ok(())
    });
    given.or_last()
}

/// `BOOL SetICMProfileW(HDC, LPWSTR)`: the display's own profile, which the DC
/// has already. Another one would have to be read and applied.
#[unsafe(no_mangle)]
pub extern "system" fn SetICMProfileW(hdc: HDc, name: GuestPtr<u16>) -> u32 {
    if name.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let Some(path) = Profile::of(hdc) else { return fail(Win32::INVALID_HANDLE) };
    let fold = |c: u16| if (0x41..=0x5A).contains(&c) { c + 0x20 } else { c };
    // Up to the NUL, each unit read once.
    let (_, same) = keeping(path, |path| {
        let ours = path.units().iter().copied().chain([0]);
        ours.enumerate().all(|(i, c)| fold(name.add(i).read_once()) == fold(c))
    });
    if same { 1 } else { fail(Win32::NOT_SUPPORTED) }
}

#[unsafe(no_mangle)]
pub extern "system" fn SetICMProfileA(hdc: HDc, name: GuestPtr<u8>) -> u32 {
    match AnsiName::read(name) {
        Ok(name) => SetICMProfileW(hdc, name.at()),
        Err(e) => fail(e),
    }
}

/// `ICMENUMPROCW` and `ICMENUMPROCA`: a profile's path and the program's data.
pub type ProfileProc<T> = FnPtr<extern "system" fn(GuestPtr<T>, SPtr) -> i32>;

/// No profile was found.
const NONE: i32 = -1;

/// `int EnumICMProfilesW(HDC, ICMENUMPROCW, LPARAM)`: the profiles of the DC's
/// device: the display has the one.
#[unsafe(no_mangle)]
pub extern "system" fn EnumICMProfilesW(hdc: HDc, proc: ProfileProc<u16>, data: SPtr) -> i32 {
    let Some(path) = Profile::of(hdc).filter(|_| !proc.is_null()) else { return NONE };
    keeping(path, |path| called(proc).call((path.at(), data))).1
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumICMProfilesA(hdc: HDc, proc: ProfileProc<u8>, data: SPtr) -> i32 {
    let Some(path) = Profile::of(hdc).filter(|_| !proc.is_null()) else { return NONE };
    let Ok(a) = path.ansi() else { return NONE };
    drop(path);
    keeping(a, |a| called(proc).call((a.bytes().ptr(), data))).1
}

/// `BOOL UpdateICMRegKeyW(DWORD, LPWSTR, LPWSTR, UINT)`: no profile can be
/// installed, and none but the display's is. Windows Server 2025 says
/// ERROR_NOT_SUPPORTED of a bad argument and of no profile, too (run
/// 52106714478); ICM_QUERYPROFILE's error is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn UpdateICMRegKeyW(reserved: u32, _cmid: GuestPtr<u16>, name: GuestPtr<u16>, command: u32) -> u32 {
    update(reserved, name.is_null(), command)
}

#[unsafe(no_mangle)]
pub extern "system" fn UpdateICMRegKeyA(reserved: u32, _cmid: GuestPtr<u8>, name: GuestPtr<u8>, command: u32) -> u32 {
    update(reserved, name.is_null(), command)
}

fn update(reserved: u32, nameless: bool, command: u32) -> u32 {
    const ICM_QUERYPROFILE: u32 = 3;
    let asked = reserved == 0 && !nameless && command == ICM_QUERYPROFILE;
    fail(if asked { error::PROFILE_NOT_FOUND } else { Win32::NOT_SUPPORTED })
}
