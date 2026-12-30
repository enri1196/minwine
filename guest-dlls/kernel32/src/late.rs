//! Functions that Windows' kernel32 has as code of its own, whose code is in
//! winmm.dll or advapi32.dll here (D1644): each loads that DLL at its first
//! call, as Windows' delay-loaded imports do, so a program that calls none
//! starts without them.

use core::sync::atomic::AtomicU64;

use nt_types::abi::{MmTime, ProcessInformation, SecurityAttributes, StartupInfoW, TimeCaps};

use crate::handle::{HModule, Handle};
use crate::imports;
use crate::ptr::{GuestFn, GuestPtr};

/// Call the function `$name` of `$dll`, whose address is looked for once.
macro_rules! call {
    ($dll:literal, $name:literal, $f:ty, $args:expr) => {{
        static AT: AtomicU64 = AtomicU64::new(0);
        let at = find(&AT, $dll, concat!($name, "\0"));
        GuestFn::<$f>::new(at).call($args) // raw-address: what `find` keeps in an atomic
    }};
}

// Numbers, because guest-common's `late` has them for the names and the module.
fn load(name: u64, _file: u64, flags: u32) -> u64 {
    imports::LoadLibraryExW(GuestPtr::new(name), Handle::NULL, flags).wide() // raw-address: `late`'s number
}

fn procedure(module: u64, name: u64) -> u64 {
    let module = HModule::from_wide(module);
    imports::GetProcAddress(module, GuestPtr::new(name)).addr() // raw-address: `late`'s number
}

/// The address of `function` of `dll`; without it the process ends, for both
/// names are minwine's.
fn find(slot: &AtomicU64, dll: &str, function: &str) -> u64 {
    guest_common::late::find(slot, dll, function, load, procedure)
}

/// `DWORD timeGetTime(void)`
#[unsafe(no_mangle)]
pub extern "system" fn timeGetTime() -> u32 {
    call!("winmm.dll", "timeGetTime", extern "system" fn() -> u32, ())
}

/// `MMRESULT timeGetSystemTime(LPMMTIME pmmt, UINT cbmmt)`
#[unsafe(no_mangle)]
pub extern "system" fn timeGetSystemTime(time: GuestPtr<MmTime>, size: u32) -> u32 {
    call!("winmm.dll", "timeGetSystemTime", extern "system" fn(GuestPtr<MmTime>, u32) -> u32, (time, size))
}

/// `MMRESULT timeGetDevCaps(LPTIMECAPS ptc, UINT cbtc)`
#[unsafe(no_mangle)]
pub extern "system" fn timeGetDevCaps(caps: GuestPtr<TimeCaps>, size: u32) -> u32 {
    call!("winmm.dll", "timeGetDevCaps", extern "system" fn(GuestPtr<TimeCaps>, u32) -> u32, (caps, size))
}

/// `MMRESULT timeBeginPeriod(UINT uPeriod)`
#[unsafe(no_mangle)]
pub extern "system" fn timeBeginPeriod(period: u32) -> u32 {
    call!("winmm.dll", "timeBeginPeriod", extern "system" fn(u32) -> u32, (period,))
}

/// `MMRESULT timeEndPeriod(UINT uPeriod)`
#[unsafe(no_mangle)]
pub extern "system" fn timeEndPeriod(period: u32) -> u32 {
    call!("winmm.dll", "timeEndPeriod", extern "system" fn(u32) -> u32, (period,))
}

/// `CreateProcessAsUserA` (`u8`) or `CreateProcessAsUserW` (`u16`).
type AsUser<C> = extern "system" fn(
    Handle,
    GuestPtr<C>,
    GuestPtr<C>,
    GuestPtr<SecurityAttributes>,
    GuestPtr<SecurityAttributes>,
    u32,
    u32,
    GuestPtr<u8>,
    GuestPtr<C>,
    GuestPtr<StartupInfoW>,
    GuestPtr<ProcessInformation>,
) -> u32;

macro_rules! as_user {
    ($(#[$doc:meta])* $name:ident, $text:literal, $c:ty) => {
        $(#[$doc])*
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub extern "system" fn $name(
            token: Handle,
            app: GuestPtr<$c>,
            command: GuestPtr<$c>,
            process: GuestPtr<SecurityAttributes>,
            thread: GuestPtr<SecurityAttributes>,
            inherit: u32,
            flags: u32,
            environment: GuestPtr<u8>,
            directory: GuestPtr<$c>,
            startup: GuestPtr<StartupInfoW>,
            out: GuestPtr<ProcessInformation>,
        ) -> u32 {
            let args =
                (token, app, command, process, thread, inherit, flags, environment, directory, startup, out);
            call!("advapi32.dll", $text, AsUser<$c>, args)
        }
    };
}

as_user! {
    /// `BOOL CreateProcessAsUserA(HANDLE hToken, LPCSTR lpApplicationName, ...)`:
    /// `CreateProcessA` for a token.
    CreateProcessAsUserA, "CreateProcessAsUserA", u8
}
as_user! {
    /// `BOOL CreateProcessAsUserW(HANDLE hToken, LPCWSTR lpApplicationName, ...)`:
    /// `CreateProcessW` for a token.
    CreateProcessAsUserW, "CreateProcessAsUserW", u16
}
