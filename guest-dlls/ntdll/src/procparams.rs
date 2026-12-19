//! Process parameter blocks (D986): `RtlCreateProcessParametersEx`,
//! `RtlCreateProcessParameters`, `RtlDestroyProcessParameters`,
//! `RtlNormalizeProcessParams` and `RtlDeNormalizeProcessParams`, over
//! `rtl::procparams`.
//!
//! The PS PC SDK's packed `runtime.dll` (God of War Ragnarök's helpers)
//! finds `RtlCreateProcessParametersEx` by walking ntdll's exports and calls
//! it; without the export it called NULL (D986, "Observed"). The defaults
//! and the layout are inferred, not observed on Windows (D986, "Inferred").

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{Plain, RtlUserProcessParameters, UnicodeString};
use rtl::procparams::{self, Inputs, NORMALIZED, Text};

use crate::env::block_units;
use crate::heap::HeapBlock;
use crate::process::{RtlAcquirePebLock, RtlReleasePebLock};
use crate::ptr::{self, GuestPtr, write_u64};

/// A caller's `UNICODE_STRING`: its `Length` bytes (an odd last byte left
/// out) and `MaximumLength`.
fn text<'a>(s: UnicodeString) -> Text<'a> {
    Text { bytes: ptr::bytes(s.buffer.addr(), (s.length & !1) as usize), maximum_length: s.maximum_length }
}

/// The string at `p`, or `default` for NULL.
fn or<'a>(p: GuestPtr<UnicodeString>, default: Text<'a>) -> Text<'a> {
    if p.is_null() { default } else { text(p.read()) }
}

/// The empty string the NULL title, desktop and shell arguments stand for.
const EMPTY: Text<'static> = Text { bytes: &[], maximum_length: 0 };

/// `NTSTATUS RtlCreateProcessParametersEx(PRTL_USER_PROCESS_PARAMETERS *pProcessParameters,
/// PUNICODE_STRING ImagePathName, PUNICODE_STRING DllPath, PUNICODE_STRING CurrentDirectory,
/// PUNICODE_STRING CommandLine, PVOID Environment, PUNICODE_STRING WindowTitle,
/// PUNICODE_STRING DesktopInfo, PUNICODE_STRING ShellInfo, PUNICODE_STRING RuntimeData,
/// ULONG Flags)`: one process-heap block with a copy of every string and of
/// the environment. A NULL `DllPath`, `CurrentDirectory` or `Environment` is
/// the calling process's; a NULL `CommandLine` is `ImagePathName`. With
/// `RTL_USER_PROC_PARAMS_NORMALIZED` in `Flags` the block comes back
/// normalized, otherwise with offsets.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlCreateProcessParametersEx(
    out: u64,
    image_path_name: GuestPtr<UnicodeString>,
    dll_path: GuestPtr<UnicodeString>,
    current_directory: GuestPtr<UnicodeString>,
    command_line: GuestPtr<UnicodeString>,
    environment: u64,
    window_title: GuestPtr<UnicodeString>,
    desktop_info: GuestPtr<UnicodeString>,
    shell_info: GuestPtr<UnicodeString>,
    runtime_data: GuestPtr<UnicodeString>,
    flags: u32,
) -> u32 {
    let image = text(image_path_name.read());
    RtlAcquirePebLock();
    let own = ptr::process_parameters();
    let own_dir = field!(own, RtlUserProcessParameters.current_directory).read();
    let env = if environment != 0 { environment } else { field!(own, RtlUserProcessParameters.environment).read() };
    let inputs = Inputs {
        current_directory: or(current_directory, text(own_dir.dos_path)).bytes,
        dll_path: or(dll_path, text(field!(own, RtlUserProcessParameters.dll_path).read())),
        image_path_name: image,
        command_line: or(command_line, image),
        window_title: or(window_title, EMPTY),
        desktop_info: or(desktop_info, EMPTY),
        shell_info: or(shell_info, EMPTY),
        runtime_data: (!runtime_data.is_null()).then(|| text(runtime_data.read())),
        environment: if env == 0 { &[] } else { ptr::bytes(env, 2 * block_units(env)) },
        current_directory_handle: own_dir.handle,
        console_handle: field!(own, RtlUserProcessParameters.console_handle).read(),
        console_flags: field!(own, RtlUserProcessParameters.console_flags).read(),
    };
    let status = (|| -> Result<(), NtStatus> {
        let layout = procparams::layout(&inputs).ok_or(NtStatus::NAME_TOO_LONG)?;
        let block = HeapBlock::new_zeroed(layout.total as u64).ok_or(NtStatus::NO_MEMORY)?;
        let base = block.addr();
        let put = |at: usize, b: &[u8]| ptr::write_bytes(GuestPtr::new(base + at as u64), b);
        procparams::write(&inputs, base, flags & NORMALIZED != 0, put).ok_or(NtStatus::NAME_TOO_LONG)?;
        // The caller's, for `RtlDestroyProcessParameters`.
        write_u64(out, block.into_raw());
        Ok(())
    })();
    RtlReleasePebLock();
    match status {
        Ok(()) => NtStatus::SUCCESS.to_raw(),
        Err(s) => s.to_raw(),
    }
}

/// `NTSTATUS RtlCreateProcessParameters(PRTL_USER_PROCESS_PARAMETERS *pProcessParameters,
/// PUNICODE_STRING ImagePathName, PUNICODE_STRING DllPath, PUNICODE_STRING CurrentDirectory,
/// PUNICODE_STRING CommandLine, PVOID Environment, PUNICODE_STRING WindowTitle,
/// PUNICODE_STRING DesktopInfo, PUNICODE_STRING ShellInfo, PUNICODE_STRING RuntimeData)`:
/// the `Ex` form without flags, so the block comes back with offsets.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlCreateProcessParameters(
    out: u64,
    image_path_name: GuestPtr<UnicodeString>,
    dll_path: GuestPtr<UnicodeString>,
    current_directory: GuestPtr<UnicodeString>,
    command_line: GuestPtr<UnicodeString>,
    environment: u64,
    window_title: GuestPtr<UnicodeString>,
    desktop_info: GuestPtr<UnicodeString>,
    shell_info: GuestPtr<UnicodeString>,
    runtime_data: GuestPtr<UnicodeString>,
) -> u32 {
    RtlCreateProcessParametersEx(
        out,
        image_path_name,
        dll_path,
        current_directory,
        command_line,
        environment,
        window_title,
        desktop_info,
        shell_info,
        runtime_data,
        0,
    )
}

/// `NTSTATUS RtlDestroyProcessParameters(PRTL_USER_PROCESS_PARAMETERS ProcessParameters)`:
/// frees a block of `RtlCreateProcessParametersEx`'s to the process heap.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyProcessParameters(params: u64) -> u32 {
    drop(HeapBlock::from_raw(params));
    NtStatus::SUCCESS.to_raw()
}

/// Read the block at `p`, change it with `f` and store it back; the
/// block, or NULL for NULL.
fn convert(p: u64, f: fn(&mut RtlUserProcessParameters, u64)) -> u64 {
    if p == 0 {
        return 0;
    }
    let at = GuestPtr::<RtlUserProcessParameters>::new(p);
    let mut params = at.read();
    f(&mut params, p);
    let mut head = [0u8; RtlUserProcessParameters::SIZE];
    params.write_to(&mut head);
    ptr::write_bytes(at.cast(), &head);
    p
}

/// `PRTL_USER_PROCESS_PARAMETERS RtlNormalizeProcessParams(PRTL_USER_PROCESS_PARAMETERS
/// ProcessParameters)`: string offsets become addresses.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNormalizeProcessParams(params: u64) -> u64 {
    convert(params, procparams::normalize)
}

/// `PRTL_USER_PROCESS_PARAMETERS RtlDeNormalizeProcessParams(PRTL_USER_PROCESS_PARAMETERS
/// ProcessParameters)`: string addresses become offsets.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeNormalizeProcessParams(params: u64) -> u64 {
    convert(params, procparams::denormalize)
}
