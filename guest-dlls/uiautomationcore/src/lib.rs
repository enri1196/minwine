//! Our uiautomationcore.dll (M11, D858): the UI Automation provider
//! functions a target program (Unreal Engine's accessibility layer)
//! imports, answering as Windows does when no UI Automation client, such as
//! a screen reader, is running.
//!
//! minwine has no UI Automation clients and no cross-process UI Automation
//! core: no client subscribes to events, so `UiaClientsAreListening` is
//! FALSE and a raised event reaches nobody (`S_OK`, Learn). Learn's
//! `UiaRaiseAutomationEvent` takes a reference on the provider that UI
//! Automation drops when the handlers are done; with no handler the count
//! is unchanged, so the provider is not touched at all.
//!
//! Two answers are limits of minwine's, logged once each:
//! - `UiaHostProviderFromHwnd` for a window: Windows makes a host provider
//!   object for it. minwine has no provider objects, so the call fails
//!   with `E_NOTIMPL` and a NULL provider. A program asks for one from
//!   `IRawElementProviderSimple::get_HostRawElementProvider`, which only a
//!   client calls.
//! - `UiaReturnRawElementProvider` with a provider: Windows returns the key
//!   a client connects through. With no client to connect, minwine returns
//!   0, which a window procedure returns for `WM_GETOBJECT` as "not
//!   handled". Learn's own case, `(hwnd, 0, 0, NULL)` after the window is
//!   destroyed, is 0 as documented.
//!
//! A NULL provider, `hwnd` or `ppProvider` is `E_INVALIDARG`, and a `hwnd` that is no
//! window `UIA_E_ELEMENTNOTAVAILABLE` (native run D39, D1506).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::com::IUnknown;
use guest_common::hwnd::Hwnd;
use guest_common::log::Once;
use guest_common::message::{LParam, LResult, WParam};
use guest_common::ptr::GuestPtr;
use imports as im;
use nt_types::abi::Variant;

/// `IRawElementProviderSimple`, of which no method is called.
pub type Provider = IUnknown;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const S_OK: u32 = 0;
const E_NOTIMPL: u32 = 0x8000_4001;
const E_INVALIDARG: u32 = 0x8007_0057;
const UIA_E_ELEMENTNOTAVAILABLE: u32 = 0x8004_0201;

/// The limits already logged, one bit each.
static LOGGED: Once = Once::new();

/// Log a limit of minwine's, the first time it is met.
fn once(bit: u64, line: &[u8]) {
    LOGGED.log(bit, &[b"uiautomationcore: ", line, b" (D858)"]);
}

/// `BOOL UiaClientsAreListening(void)`: no client has subscribed to
/// events (D858).
#[unsafe(no_mangle)]
pub extern "system" fn UiaClientsAreListening() -> u32 {
    0
}

/// `HRESULT UiaHostProviderFromHwnd(HWND hwnd, IRawElementProviderSimple
/// **ppProvider)`: `E_INVALIDARG` for a NULL `ppProvider` or `hwnd`,
/// `UIA_E_ELEMENTNOTAVAILABLE` for a `hwnd` that is not a window; else `E_NOTIMPL`, a limit (no host provider object).
/// `*ppProvider` is NULL on every failure.
#[unsafe(no_mangle)]
pub extern "system" fn UiaHostProviderFromHwnd(hwnd: Hwnd, provider: GuestPtr<GuestPtr<Provider>>) -> u32 {
    if provider.is_null() {
        return E_INVALIDARG;
    }
    provider.write(GuestPtr::null());
    if hwnd.is_null() {
        return E_INVALIDARG;
    }
    if im::IsWindow(hwnd) == 0 {
        return UIA_E_ELEMENTNOTAVAILABLE;
    }
    once(1, b"UiaHostProviderFromHwnd: no host provider objects: E_NOTIMPL");
    E_NOTIMPL
}

/// `HRESULT UiaRaiseAutomationEvent(IRawElementProviderSimple *pProvider,
/// EVENTID id)`: no client listens, so `S_OK` with nothing raised;
/// `E_INVALIDARG` for a NULL provider.
#[unsafe(no_mangle)]
pub extern "system" fn UiaRaiseAutomationEvent(provider: GuestPtr<Provider>, _id: i32) -> u32 {
    if provider.is_null() { E_INVALIDARG } else { S_OK }
}

/// `HRESULT UiaRaiseAutomationPropertyChangedEvent(IRawElementProviderSimple
/// *pProvider, PROPERTYID id, VARIANT oldValue, VARIANT newValue)`: as
/// [`UiaRaiseAutomationEvent`]. The two VARIANTs (24 bytes) arrive as
/// pointers to the caller's copies (Win64 ABI) and are not read.
#[unsafe(no_mangle)]
pub extern "system" fn UiaRaiseAutomationPropertyChangedEvent(
    provider: GuestPtr<Provider>,
    _id: i32,
    _old: GuestPtr<Variant>,
    _new: GuestPtr<Variant>,
) -> u32 {
    if provider.is_null() { E_INVALIDARG } else { S_OK }
}

/// `LRESULT UiaReturnRawElementProvider(HWND hwnd, WPARAM wParam, LPARAM
/// lParam, IRawElementProviderSimple *el)`: 0. For a NULL `el` that is
/// Learn's answer (nothing to map, no event map to clear); for a provider
/// it is a limit, since no client can connect to it (D858).
#[unsafe(no_mangle)]
pub extern "system" fn UiaReturnRawElementProvider(
    _hwnd: Hwnd,
    _wparam: WParam,
    _lparam: LParam,
    el: GuestPtr<Provider>,
) -> LResult {
    if !el.is_null() {
        once(2, b"UiaReturnRawElementProvider: no UI Automation client can connect to the provider: 0");
    }
    LResult::ZERO
}
