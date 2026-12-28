//! The structures of dwmapi.h that are read or written whole (D1506).

use guest_common::ptr::Pod;

/// `MARGINS`: how far the frame reaches into the client area.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Margins {
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
}

/// `UNSIGNED_RATIO`: a rate in hertz.
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct Ratio {
    pub numerator: u32,
    pub denominator: u32,
}

/// `DWM_TIMING_INFO`, which dwmapi.h packs to 1 byte.
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct TimingInfo {
    pub size: u32,
    pub rate_refresh: Ratio,
    pub qpc_refresh_period: u64,
    pub rate_compose: Ratio,
    pub qpc_vblank: u64,
    pub refresh: u64,
    pub dx_refresh: u32,
    pub qpc_compose: u64,
    /// `cFrame` to `cBuffersEmpty`: the frames and presents counted.
    pub counters: [u8; 236],
}

const _: () = assert!(size_of::<TimingInfo>() == 292);

// SAFETY: four integers without padding.
unsafe impl Pod for Margins {}
// SAFETY: packed integers without padding.
unsafe impl Pod for TimingInfo {}
