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
use nt_types::Ptr;
use nt_types::abi::{Plain, RtlUserProcessParameters, UnicodeString};
use rtl::procparams::{self, Inputs, NORMALIZED, Text};

use crate::env::block_units;
use crate::heap::HeapBlock;
use crate::process::{RtlAcquirePebLock, RtlReleasePebLock};
use crate::ptr::{self, GuestPtr, write_ptr};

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
    out: Ptr,
    image_path_name: Ptr,
    dll_path: Ptr,
    current_directory: Ptr,
    command_line: Ptr,
    environment: Ptr,
    window_title: Ptr,
    desktop_info: Ptr,
    shell_info: Ptr,
    runtime_data: Ptr,
    flags: u32,
) -> u32 {
    let out = nt_types::wide(out);
    let image_path_name = GuestPtr::new(nt_types::wide(image_path_name));
    let dll_path = GuestPtr::new(nt_types::wide(dll_path));
    let current_directory = GuestPtr::new(nt_types::wide(current_directory));
    let command_line = GuestPtr::new(nt_types::wide(command_line));
    let environment = nt_types::wide(environment);
    let window_title = GuestPtr::new(nt_types::wide(window_title));
    let desktop_info = GuestPtr::new(nt_types::wide(desktop_info));
    let shell_info = GuestPtr::new(nt_types::wide(shell_info));
    let runtime_data = GuestPtr::new(nt_types::wide(runtime_data));
    let image = text(image_path_name.read());
    RtlAcquirePebLock();
    let own = ptr::process_parameters();
    let own_dir = field!(own, RtlUserProcessParameters.current_directory).read();
    let env = if environment != 0 {
        environment
    } else {
        nt_types::wide(field!(own, RtlUserProcessParameters.environment).read())
    };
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
        current_directory_handle: nt_types::wide_s(own_dir.handle),
        console_handle: nt_types::wide_s(field!(own, RtlUserProcessParameters.console_handle).read()),
        console_flags: field!(own, RtlUserProcessParameters.console_flags).read(),
    };
    let made = build(&inputs, flags & NORMALIZED != 0);
    RtlReleasePebLock();
    match made {
        Ok((block, _)) => {
            // The caller's, for `RtlDestroyProcessParameters`.
            write_ptr(out, block.into_raw());
            NtStatus::SUCCESS.to_raw()
        }
        Err(s) => s.to_raw(),
    }
}

/// A block of `inputs`, and the structure at its start.
fn build(inputs: &Inputs, normalized: bool) -> Result<(HeapBlock, RtlUserProcessParameters), NtStatus> {
    let layout = procparams::layout(inputs).ok_or(NtStatus::NAME_TOO_LONG)?;
    let block = HeapBlock::new_zeroed(layout.total as u64).ok_or(NtStatus::NO_MEMORY)?;
    let base = block.addr();
    let put = |at: usize, b: &[u8]| ptr::write_bytes(GuestPtr::new(base + at as u64), b);
    let params = procparams::write(inputs, base, normalized, put).ok_or(NtStatus::NAME_TOO_LONG)?;
    Ok((block, params))
}

/// `NTSTATUS RtlCreateProcessParametersWithTemplate(PRTL_USER_PROCESS_PARAMETERS
/// *ProcessParameters, PRTL_USER_PROCESS_PARAMETERS Template, ULONG Flags)`: a
/// block with the template's strings, environment, handles and settings,
/// normalized or not as `Flags` says, whichever the template is.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateProcessParametersWithTemplate(out: Ptr, template: Ptr, flags: u32) -> u32 {
    let template = nt_types::wide(template);
    let mut t = GuestPtr::<RtlUserProcessParameters>::new(template).read();
    if t.flags & NORMALIZED == 0 {
        procparams::normalize(&mut t, template);
    }
    let environment = nt_types::wide(t.environment);
    let inputs = Inputs {
        current_directory: text(t.current_directory.dos_path).bytes,
        dll_path: text(t.dll_path),
        image_path_name: text(t.image_path_name),
        command_line: text(t.command_line),
        window_title: text(t.window_title),
        desktop_info: text(t.desktop_info),
        shell_info: text(t.shell_info),
        runtime_data: (t.runtime_data.length != 0).then(|| text(t.runtime_data)),
        environment: if environment == 0 { &[] } else { ptr::bytes(environment, 2 * block_units(environment)) },
        current_directory_handle: nt_types::wide_s(t.current_directory.handle),
        console_handle: nt_types::wide_s(t.console_handle),
        console_flags: t.console_flags,
    };
    match build(&inputs, flags & NORMALIZED != 0) {
        Ok((block, made)) => {
            store(GuestPtr::new(block.addr()), &procparams::with_settings(made, &t));
            write_ptr(nt_types::wide(out), block.into_raw());
            NtStatus::SUCCESS.to_raw()
        }
        Err(s) => s.to_raw(),
    }
}

/// Write the structure `params` at `at`.
fn store(at: GuestPtr<RtlUserProcessParameters>, params: &RtlUserProcessParameters) {
    let mut head = [0u8; RtlUserProcessParameters::SIZE];
    params.write_to(&mut head);
    ptr::write_bytes(at.cast(), &head);
}

/// `NTSTATUS RtlCreateProcessParameters(PRTL_USER_PROCESS_PARAMETERS *pProcessParameters,
/// PUNICODE_STRING ImagePathName, PUNICODE_STRING DllPath, PUNICODE_STRING CurrentDirectory,
/// PUNICODE_STRING CommandLine, PVOID Environment, PUNICODE_STRING WindowTitle,
/// PUNICODE_STRING DesktopInfo, PUNICODE_STRING ShellInfo, PUNICODE_STRING RuntimeData)`:
/// the `Ex` form without flags, so the block comes back with offsets.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlCreateProcessParameters(
    out: Ptr,
    image_path_name: Ptr,
    dll_path: Ptr,
    current_directory: Ptr,
    command_line: Ptr,
    environment: Ptr,
    window_title: Ptr,
    desktop_info: Ptr,
    shell_info: Ptr,
    runtime_data: Ptr,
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
pub extern "system" fn RtlDestroyProcessParameters(params: Ptr) -> u32 {
    let params = nt_types::wide(params);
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
    store(at, &params);
    p
}

/// `PRTL_USER_PROCESS_PARAMETERS RtlNormalizeProcessParams(PRTL_USER_PROCESS_PARAMETERS
/// ProcessParameters)`: string offsets become addresses.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNormalizeProcessParams(params: Ptr) -> u64 {
    let params = nt_types::wide(params);
    convert(params, procparams::normalize)
}

/// `PRTL_USER_PROCESS_PARAMETERS RtlDeNormalizeProcessParams(PRTL_USER_PROCESS_PARAMETERS
/// ProcessParameters)`: string addresses become offsets.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeNormalizeProcessParams(params: Ptr) -> u64 {
    let params = nt_types::wide(params);
    convert(params, procparams::denormalize)
}
