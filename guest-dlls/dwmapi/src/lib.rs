//! Original dwmapi (D437): the functions Notepad++ 8.9.9 and SumatraPDF
//! 3.6.1 import, with desktop composition always on, as on Windows 10 and
//! later; the attribute set is 10.0.26100's (D599).
//!
//! The compositor draws minwine's window frames outside the window's
//! surface (D341), so the attributes that change how Windows' DWM draws a
//! frame, a transition or a taskbar preview are accepted as Windows accepts
//! them and have no effect: each kind is written once as a D376
//! restriction line. The attribute table is `controls::dwm`'s.
#![no_std]
#![allow(non_snake_case)]

mod imports;
mod ptr;

use controls::dwm::{self, Effect, Refusal};
use core::sync::atomic::{AtomicU32, Ordering};
use guest_common::field;
use guest_common::hwnd::Hwnd;
use guest_common::ptr::GuestPtr;
use imports as im;
use nt_types::abi::DevModeW;
use ptr::{Margins, Ratio, TimingInfo};

guest_common::dll_entry!();

const S_OK: u32 = 0;
const E_HANDLE: u32 = 0x8007_0006;
const E_INVALIDARG: u32 = 0x8007_0057;
/// `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)`.
const E_INSUFFICIENT_BUFFER: u32 = 0x8007_007A;
const E_NOTIMPL: u32 = 0x8000_4001;
/// WGXERR's code for a structure of another size (native run D39).
const MILERR_MISMATCHED_SIZE: u32 = 0x8898_0090;

use guest_common::log::log;

/// Lines already written, one bit per restriction row or attribute.
static NOTED: AtomicU32 = AtomicU32::new(0);

fn once(bit: u32) -> bool {
    NOTED.fetch_or(bit, Ordering::Relaxed) & bit == 0
}

/// A D376 restriction met, logged once per process and row.
fn restriction(row: &str, what: &str) {
    let bit = match row {
        "dwm-frame-rendering" => 1,
        "dwm-transitions" => 2,
        "dwm-taskbar-preview" => 4,
        "dwm-backdrop" => 64,
        _ => 8,
    };
    if !once(bit) {
        return;
    }
    let detail: &[u8] = match bit {
        1 => b"the compositor draws the window frame; no protocol sets its colours or rendering (D437)",
        2 => b"window transitions are the compositor's; no protocol turns them off (D437)",
        4 => b"no protocol offers taskbar thumbnails or peek (D437)",
        64 => b"no protocol gives a window a backdrop material behind its surface (D599)",
        _ => {
            b"the compositor draws the window frame outside the window's surface; the client area is shown as \
               drawn (D437)"
        }
    };
    log(&[b"restriction ", row.as_bytes(), b" absent (protocol): ", what.as_bytes(), b" asked; ", detail]);
}

/// `HRESULT DwmSetWindowAttribute(HWND, DWORD dwAttribute, LPCVOID
/// pvAttribute, DWORD cbAttribute)`, as 10.0.26100 answers (D437, D599): a
/// window that does not exist is E_HANDLE; a buffer smaller than a RECT
/// for the two bounds attributes (and a DWORD for 40) is
/// `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)`; an attribute that
/// cannot be set (one only DwmGetWindowAttribute takes, an unknown one), a
/// NULL value, a size other than 4 or a value out of range is
/// E_INVALIDARG. The attributes are not kept: none has an effect here and
/// minwine has no DwmGetWindowAttribute.
#[unsafe(no_mangle)]
pub extern "system" fn DwmSetWindowAttribute(hwnd: Hwnd, attribute: u32, value: GuestPtr<u32>, size: u32) -> u32 {
    if im::IsWindow(hwnd) == 0 {
        return E_HANDLE;
    }
    if value.is_null() {
        return E_INVALIDARG;
    }
    let name = dwm::name(attribute).unwrap_or("");
    match dwm::set_attribute(attribute, size, || value.read()) {
        Err(Refusal::InvalidArg) => E_INVALIDARG,
        Err(Refusal::TooSmall) => E_INSUFFICIENT_BUFFER,
        Ok(Effect::None) => S_OK,
        Ok(Effect::Restriction(row)) => {
            restriction(row, name);
            S_OK
        }
        Ok(Effect::NotImplemented) => {
            // DWMWA_CLOAK (13), DWMWA_PASSIVE_UPDATE_MODE (16) or 39.
            let bit = match attribute {
                13 => 16,
                16 => 32,
                _ => 128,
            };
            if once(bit) {
                log(&[b"dwmapi: DwmSetWindowAttribute: ", name.as_bytes(), b" is not implemented (D437, D599)"]);
            }
            E_NOTIMPL
        }
    }
}

/// `HRESULT DwmExtendFrameIntoClientArea(HWND, const MARGINS *)`: S_OK, as
/// with composition on; margins other than zero are a restriction, since
/// the frame is the compositor's (D437). A window that does not exist is
/// E_HANDLE, NULL margins E_INVALIDARG.
#[unsafe(no_mangle)]
pub extern "system" fn DwmExtendFrameIntoClientArea(hwnd: Hwnd, margins: GuestPtr<Margins>) -> u32 {
    if im::IsWindow(hwnd) == 0 {
        return E_HANDLE;
    }
    if margins.is_null() {
        return E_INVALIDARG;
    }
    let Margins { left, right, top, bottom } = margins.read();
    if dwm::extends_frame([left, right, top, bottom]) {
        restriction("dwm-frame-extend", "DwmExtendFrameIntoClientArea");
    }
    S_OK
}

/// `HRESULT DwmGetColorizationColor(DWORD *pcrColorization, BOOL
/// *pfOpaqueBlend)`: 10.0.26100's default theme colour, 0xE3006FC4, with
/// an opaque blend (D606, amending D437's 0xC40078D7); a NULL output is
/// E_INVALIDARG (native run D39 for `opaque`; inferred for `color`).
#[unsafe(no_mangle)]
pub extern "system" fn DwmGetColorizationColor(color: GuestPtr<u32>, opaque: GuestPtr<u32>) -> u32 {
    if color.is_null() || opaque.is_null() {
        return E_INVALIDARG;
    }
    let (c, o) = dwm::COLORIZATION;
    color.write(c);
    opaque.write(o.into());
    S_OK
}

// ------------------------------------------------------------ composition timing (D905)

/// The display's refresh: its rate in hertz (the current mode of the
/// primary display, 60 when there is none) and the QPC frequency.
struct Refresh {
    hz: u32,
    frequency: u64,
    now: u64,
}

impl Refresh {
    fn now() -> Refresh {
        // ENUM_CURRENT_SETTINGS of the primary display.
        let mut dm = DevModeW { size: size_of::<DevModeW>() as u16, ..DevModeW::default() };
        let hz = if im::EnumDisplaySettingsW(GuestPtr::null(), u32::MAX, GuestPtr::of(&mut dm)) != 0
            && dm.display_frequency > 1
        {
            dm.display_frequency
        } else {
            60
        };
        let mut frequency = 0i64;
        im::RtlQueryPerformanceFrequency(GuestPtr::of(&mut frequency));
        let mut now = 0i64;
        im::RtlQueryPerformanceCounter(GuestPtr::of(&mut now));
        Refresh { hz, frequency: (frequency as u64).max(1), now: now as u64 }
    }

    /// One refresh period in QPC units.
    fn period(&self) -> u64 {
        (self.frequency / u64::from(self.hz)).max(1)
    }

    /// The refreshes counted since QPC 0: minwine's vertical blanks are
    /// whole periods of the mode's rate from QPC 0 (D905, inferred; the
    /// host's presentation is not tied to them).
    fn count(&self) -> u64 {
        self.now / self.period()
    }
}

/// `HRESULT DwmIsCompositionEnabled(BOOL *pfEnabled)`: TRUE, S_OK. Learn:
/// since Windows 8 composition is always on and cannot be turned off. A
/// NULL pointer is E_INVALIDARG (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn DwmIsCompositionEnabled(enabled: GuestPtr<u32>) -> u32 {
    if enabled.is_null() {
        return E_INVALIDARG;
    }
    enabled.write(1);
    S_OK
}

/// `HRESULT DwmFlush(void)`: S_OK once the next composition pass has
/// started. minwine has no DWM frame clock: the call waits for the next
/// vertical blank of [`Refresh::count`]'s model, at most one refresh
/// period (D905, inferred: Windows' wait when nothing is outstanding is
/// not observed).
#[unsafe(no_mangle)]
pub extern "system" fn DwmFlush() -> u32 {
    let r = Refresh::now();
    let next = (r.count() + 1) * r.period();
    let ticks = next.saturating_sub(r.now);
    // In 100 ns units, rounded up so the wait never ends before the blank.
    let interval = (u128::from(ticks) * 10_000_000).div_ceil(u128::from(r.frequency)) as i64;
    if interval > 0 {
        let mut relative = -interval;
        im::NtDelayExecution(0, GuestPtr::of(&mut relative));
    }
    S_OK
}

/// `HRESULT DwmGetCompositionTimingInfo(HWND hwnd, DWM_TIMING_INFO
/// *pTimingInfo)`. Learn: since Windows 8.1 `hwnd` must be NULL
/// (E_INVALIDARG otherwise) and the caller sets `cbSize`. A NULL pointer or
/// a `cbSize` other than the structure's 292 bytes is E_INVALIDARG
/// (inferred). minwine fills what its model knows (D905): `rateRefresh`
/// and `rateCompose` (the mode's rate over 1), `qpcRefreshPeriod`,
/// `qpcVBlank` (the last vertical blank), `cRefresh` (the refreshes since
/// QPC 0), and `qpcCompose` (the next blank, when the next pass would
/// start). Every frame and present counter is 0: no DWM frame is counted.
#[unsafe(no_mangle)]
pub extern "system" fn DwmGetCompositionTimingInfo(hwnd: Hwnd, info: GuestPtr<TimingInfo>) -> u32 {
    const SIZE: u32 = size_of::<TimingInfo>() as u32;
    if !hwnd.is_null() || info.is_null() {
        return E_INVALIDARG;
    }
    if field!(info, TimingInfo.size).read() != SIZE {
        return MILERR_MISMATCHED_SIZE;
    }
    let r = Refresh::now();
    let (period, count) = (r.period(), r.count());
    let rate = Ratio { numerator: r.hz, denominator: 1 };
    info.write(TimingInfo {
        size: SIZE,
        rate_refresh: rate,
        qpc_refresh_period: period,
        rate_compose: rate,
        qpc_vblank: count * period,
        refresh: count,
        dx_refresh: 0,
        qpc_compose: (count + 1) * period,
        counters: [0; 236],
    });
    S_OK
}
