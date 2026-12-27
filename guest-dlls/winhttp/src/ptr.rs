//! winhttp.dll's `unsafe`: that its handles and structures can be copied to
//! and from guest memory (D1351).

pub(crate) use guest_common::ptr::*;

use crate::handle::Context;

// SAFETY: a `#[repr(transparent)]` pointer-sized integer: no padding, and any
// bits are a value.
unsafe impl Pod for Context {}

/// `WINHTTP_ASYNC_RESULT`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct AsyncResult {
    /// `dwResult`: an `API_*` value.
    pub api: nt_types::Ptr,
    pub error: u32,
}

/// `WINHTTP_PROXY_INFO`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ProxyInfo {
    pub access_type: u32,
    pub proxy: GuestPtr<u16>,
    pub bypass: GuestPtr<u16>,
}

// SAFETY: an integer and pointer-sized integers: any bits are a value.
unsafe impl Pod for ProxyInfo {}

/// `WINHTTP_CURRENT_USER_IE_PROXY_CONFIG`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct IeProxyConfig {
    pub auto_detect: u32,
    pub auto_config_url: GuestPtr<u16>,
    pub proxy: GuestPtr<u16>,
    pub bypass: GuestPtr<u16>,
}

// SAFETY: as above.
unsafe impl Pod for IeProxyConfig {}

const WORD: usize = size_of::<nt_types::Ptr>();
const _: () = assert!(size_of::<AsyncResult>() == 2 * WORD);
const _: () = assert!(size_of::<ProxyInfo>() == 3 * WORD);
const _: () = assert!(size_of::<IeProxyConfig>() == 4 * WORD);
