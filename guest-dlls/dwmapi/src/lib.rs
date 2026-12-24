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

use nt_types::Ptr;
use nt_types::SPtr;
mod imports;

use controls::dwm::{self, Effect, Refusal};
use core::sync::atomic::{AtomicU32, Ordering};
use guest_common::ptr::{self, GuestPtr};
use imports as im;

guest_common::dll_entry!();

const S_OK: u32 = 0;
const E_HANDLE: u32 = 0x8007_0006;
const E_INVALIDARG: u32 = 0x8007_0057;
/// `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)`.
const E_INSUFFICIENT_BUFFER: u32 = 0x8007_007A;
const E_NOTIMPL: u32 = 0x8000_4001;
const E_POINTER: u32 = 0x8000_4003;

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
pub extern "system" fn DwmSetWindowAttribute(hwnd: SPtr, attribute: u32, value: Ptr, size: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let value = nt_types::wide(value);
    if im::IsWindow(hwnd) == 0 {
        return E_HANDLE;
    }
    if value == 0 {
        return E_INVALIDARG;
    }
    let name = dwm::name(attribute).unwrap_or("");
    match dwm::set_attribute(attribute, size, || ptr::read_u32(value)) {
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
pub extern "system" fn DwmExtendFrameIntoClientArea(hwnd: SPtr, margins: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let margins = nt_types::wide(margins);
    if im::IsWindow(hwnd) == 0 {
        return E_HANDLE;
    }
    if margins == 0 {
        return E_INVALIDARG;
    }
    // MARGINS: four ints, left, right, top and bottom.
    let m = GuestPtr::<i32>::new(margins);
    let m = [0, 1, 2, 3].map(|i| m.add(i).read());
    if dwm::extends_frame(m) {
        restriction("dwm-frame-extend", "DwmExtendFrameIntoClientArea");
    }
    S_OK
}

/// `HRESULT DwmGetColorizationColor(DWORD *pcrColorization, BOOL
/// *pfOpaqueBlend)`: 10.0.26100's default theme colour, 0xE3006FC4, with
/// an opaque blend (D606, amending D437's 0xC40078D7); a NULL output is
/// E_POINTER.
#[unsafe(no_mangle)]
pub extern "system" fn DwmGetColorizationColor(color: Ptr, opaque: Ptr) -> u32 {
    let color = nt_types::wide(color);
    let opaque = nt_types::wide(opaque);
    if color == 0 || opaque == 0 {
        return E_POINTER;
    }
    let (c, o) = dwm::COLORIZATION;
    ptr::write_u32(color, c);
    ptr::write_u32(opaque, u32::from(o));
    S_OK
}

// ------------------------------------------------------------ composition timing (D905)

/// `sizeof(DWM_TIMING_INFO)`: dwmapi.h packs it to 1 byte.
const TIMING_INFO_SIZE: usize = 292;

/// The display's refresh: its rate in hertz (the current mode of the
/// primary display, 60 when there is none) and the QPC frequency.
struct Refresh {
    hz: u32,
    frequency: u64,
    now: u64,
}

impl Refresh {
    fn now() -> Refresh {
        let mut dm = nt_types::abi::DevModeW {
            size: size_of::<nt_types::abi::DevModeW>() as u16,
            ..nt_types::abi::DevModeW::default()
        };
        let hz = if im::EnumDisplaySettingsW(0, u32::MAX, ptr::addr_of(&mut dm)) != 0 && dm.display_frequency > 1 {
            dm.display_frequency
        } else {
            60
        };
        let mut frequency = 0i64;
        im::RtlQueryPerformanceFrequency(ptr::addr_of(&mut frequency));
        let mut now = 0i64;
        im::RtlQueryPerformanceCounter(ptr::addr_of(&mut now));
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
pub extern "system" fn DwmIsCompositionEnabled(enabled: Ptr) -> u32 {
    let enabled = nt_types::wide(enabled);
    if enabled == 0 {
        return E_INVALIDARG;
    }
    ptr::write_u32(enabled, 1);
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
        im::NtDelayExecution(0, ptr::addr_of(&mut relative));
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
pub extern "system" fn DwmGetCompositionTimingInfo(hwnd: SPtr, info: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let info = nt_types::wide(info);
    if hwnd != 0 || info == 0 {
        return E_INVALIDARG;
    }
    if ptr::read_u32(info) as usize != TIMING_INFO_SIZE {
        return E_INVALIDARG;
    }
    let r = Refresh::now();
    let (period, count) = (r.period(), r.count());
    let mut b = [0u8; TIMING_INFO_SIZE];
    let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
    put(0, &(TIMING_INFO_SIZE as u32).to_le_bytes());
    // rateRefresh, qpcRefreshPeriod, rateCompose.
    put(4, &r.hz.to_le_bytes());
    put(8, &1u32.to_le_bytes());
    put(12, &period.to_le_bytes());
    put(20, &r.hz.to_le_bytes());
    put(24, &1u32.to_le_bytes());
    // qpcVBlank, cRefresh, then (after cDXRefresh) qpcCompose.
    put(28, &(count * period).to_le_bytes());
    put(36, &count.to_le_bytes());
    put(48, &((count + 1) * period).to_le_bytes());
    ptr::write_bytes(GuestPtr::new(info), &b);
    S_OK
}
