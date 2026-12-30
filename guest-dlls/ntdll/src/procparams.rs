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
use rtl::procparams::{self, Inputs, NORMALIZED, Text as Part};

use crate::heap::{self, HeapBlock};
use crate::process::hold_peb;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::{self, Text, copied, counted, gathered};
use crate::{env, path};

type ParamsPtr = GuestPtr<RtlUserProcessParameters>;

/// `units` where they are: [`build`] reads each once.
fn in_place<'a>(units: GuestSlice<u16>) -> &'a [u8] {
    ptr::bytes(units.ptr().addr(), units.byte_len()) // raw-address: `ptr::bytes` has numbers
}

/// A string of the program's: its `Length` bytes (an odd last byte left out) and
/// its `MaximumLength`.
fn part<'a>(s: UnicodeString) -> Part<'a> {
    Part { bytes: in_place(counted(s)), maximum_length: s.maximum_length }
}

/// The string at `at`; the empty one for a NULL title, desktop or shell.
fn part_at<'a>(at: GuestPtr<UnicodeString>) -> Part<'a> {
    if at.is_null() { Part::default() } else { part(at.read()) }
}

/// The process's own `DllPath`, copied, and its `MaximumLength`.
fn own_dll_path() -> Result<(Text, u16), NtStatus> {
    let mut maximum_length = 0;
    let text = gathered(|room| {
        let _peb = hold_peb();
        let s = field!(ptr::process_parameters(), RtlUserProcessParameters.dll_path).read();
        maximum_length = s.maximum_length;
        text::fit(counted(s), room)
    })?;
    Ok((text, maximum_length))
}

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
    out: GuestPtr<ParamsPtr>,
    image_path_name: GuestPtr<UnicodeString>,
    dll_path: GuestPtr<UnicodeString>,
    current_directory: GuestPtr<UnicodeString>,
    command_line: GuestPtr<UnicodeString>,
    environment: GuestPtr<u16>,
    window_title: GuestPtr<UnicodeString>,
    desktop_info: GuestPtr<UnicodeString>,
    shell_info: GuestPtr<UnicodeString>,
    runtime_data: GuestPtr<UnicodeString>,
    flags: u32,
) -> NtStatus {
    let image = part(image_path_name.read());
    let own = ptr::process_parameters();
    let inputs = Inputs {
        dll_path: part_at(dll_path),
        image_path_name: image,
        command_line: if command_line.is_null() { image } else { part_at(command_line) },
        window_title: part_at(window_title),
        desktop_info: part_at(desktop_info),
        shell_info: part_at(shell_info),
        runtime_data: (!runtime_data.is_null()).then(|| part_at(runtime_data)),
        environment: if environment.is_null() { &[] } else { in_place(env::whole(environment)) },
        console_handle: nt_types::wide_s(field!(own, RtlUserProcessParameters.console_handle).read()), // raw-address: `rtl` has numbers
        console_flags: field!(own, RtlUserProcessParameters.console_flags).read(),
        ..Inputs::default()
    };
    let directory = (!current_directory.is_null()).then(|| counted(current_directory.read()));
    let normalized = flags & NORMALIZED != 0;
    let made = Copies::new(directory, dll_path.is_null(), environment.is_null())
        .and_then(|copies| copies.build(&inputs, |inputs| build(inputs, normalized)));
    match made {
        Ok((block, _)) => {
            // For `RtlDestroyProcessParameters`.
            heap::give(out, block);
            NtStatus::SUCCESS
        }
        Err(s) => s,
    }
}

/// What a block has that is not copied straight from the program's strings.
struct Copies {
    /// The program's directory, which is looked at twice, or the process's.
    directory: Text,
    directory_handle: u64,
    /// The process's, for a NULL argument.
    dll_path: Option<(Text, u16)>,
    environment: Option<Text>,
}

impl Copies {
    fn new(directory: Option<GuestSlice<u16>>, dll_path: bool, environment: bool) -> Result<Copies, NtStatus> {
        // The program's memory first: a fault leaves nothing then.
        let given = directory.map(copied).transpose()?;
        let (own, handle) = path::directory()?;
        Ok(Copies {
            directory: given.unwrap_or(own),
            directory_handle: handle.wide(), // raw-address: `rtl` has numbers
            dll_path: dll_path.then(own_dll_path).transpose()?,
            environment: environment.then(env::of_process).transpose()?,
        })
    }

    /// What `build` makes of `inputs` with these in their places.
    fn build<R>(self, inputs: &Inputs, build: impl FnOnce(&Inputs) -> R) -> R {
        let build = |copies: &mut Copies| {
            let dll_path = copies.dll_path.as_ref();
            build(&Inputs {
                current_directory: text::bytes(&copies.directory),
                current_directory_handle: copies.directory_handle,
                dll_path: dll_path.map_or(inputs.dll_path, |(text, maximum_length)| Part {
                    bytes: text::bytes(text),
                    maximum_length: *maximum_length,
                }),
                environment: copies.environment.as_deref().map_or(inputs.environment, text::bytes),
                ..*inputs
            })
        };
        ptr::keeping(self, build).1
    }
}

/// A block of `inputs`, and the structure at its start.
fn build(inputs: &Inputs, normalized: bool) -> Result<(HeapBlock, RtlUserProcessParameters), NtStatus> {
    let layout = procparams::layout(inputs).ok_or(NtStatus::NAME_TOO_LONG)?;
    let block = HeapBlock::new_zeroed(layout.total as u64).ok_or(NtStatus::NO_MEMORY)?;
    let write = |block: &mut HeapBlock| {
        let at = block.start::<u8>();
        let start = block.addr(); // raw-address: `rtl` has numbers
        let params = procparams::write(inputs, start, normalized, |to, bytes| {
            ptr::write_bytes(at.add(to), bytes);
        });
        if !inputs.environment.is_empty() {
            // Its two NULs, whatever became of the source meanwhile.
            at.add(layout.total - 4).cast::<u32>().write(0);
        }
        params
    };
    let (block, params) = ptr::keeping(block, write);
    Ok((block, params.ok_or(NtStatus::NAME_TOO_LONG)?))
}

/// `NTSTATUS RtlCreateProcessParametersWithTemplate(PRTL_USER_PROCESS_PARAMETERS
/// *ProcessParameters, PRTL_USER_PROCESS_PARAMETERS Template, ULONG Flags)`: a
/// block with the template's strings, environment, handles and settings,
/// normalized or not as `Flags` says, whichever the template is.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateProcessParametersWithTemplate(
    out: GuestPtr<ParamsPtr>,
    template: ParamsPtr,
    flags: u32,
) -> NtStatus {
    let mut t = template.read_once();
    if t.flags & NORMALIZED == 0 {
        procparams::normalize(&mut t, template.addr()); // raw-address: `rtl` has numbers
    }
    let environment = GuestPtr::<u16>::new(nt_types::wide(t.environment)); // raw-address: the structure has numbers
    let made = copied(counted(t.current_directory.dos_path)).and_then(|directory| {
        let make = |directory: &mut Text| {
            let inputs = Inputs {
                current_directory: text::bytes(directory),
                dll_path: part(t.dll_path),
                image_path_name: part(t.image_path_name),
                command_line: part(t.command_line),
                window_title: part(t.window_title),
                desktop_info: part(t.desktop_info),
                shell_info: part(t.shell_info),
                runtime_data: (t.runtime_data.length != 0).then(|| part(t.runtime_data)),
                environment: if environment.is_null() { &[] } else { in_place(env::whole(environment)) },
                current_directory_handle: nt_types::wide_s(t.current_directory.handle), // raw-address: `rtl` has numbers
                console_handle: nt_types::wide_s(t.console_handle), // raw-address: `rtl` has numbers
                console_flags: t.console_flags,
            };
            build(&inputs, flags & NORMALIZED != 0)
        };
        ptr::keeping(directory, make).1
    });
    match made {
        Ok((block, params)) => {
            store(block.start(), &procparams::with_settings(params, &t));
            // For `RtlDestroyProcessParameters`.
            heap::give(out, block);
            NtStatus::SUCCESS
        }
        Err(s) => s,
    }
}

/// Write the structure `params` at `at`.
fn store(at: ParamsPtr, params: &RtlUserProcessParameters) {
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
    out: GuestPtr<ParamsPtr>,
    image_path_name: GuestPtr<UnicodeString>,
    dll_path: GuestPtr<UnicodeString>,
    current_directory: GuestPtr<UnicodeString>,
    command_line: GuestPtr<UnicodeString>,
    environment: GuestPtr<u16>,
    window_title: GuestPtr<UnicodeString>,
    desktop_info: GuestPtr<UnicodeString>,
    shell_info: GuestPtr<UnicodeString>,
    runtime_data: GuestPtr<UnicodeString>,
) -> NtStatus {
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
pub extern "system" fn RtlDestroyProcessParameters(params: ParamsPtr) -> NtStatus {
    drop(HeapBlock::from_raw(params.addr())); // raw-address: `HeapBlock` has numbers
    NtStatus::SUCCESS
}

/// Read the block at `at`, change it with `f` and store it back; the
/// block, or NULL for NULL.
fn convert(at: ParamsPtr, f: fn(&mut RtlUserProcessParameters, u64)) -> ParamsPtr {
    if !at.is_null() {
        let mut params = at.read_once();
        f(&mut params, at.addr()); // raw-address: `rtl` has numbers
        store(at, &params);
    }
    at
}

/// `PRTL_USER_PROCESS_PARAMETERS RtlNormalizeProcessParams(PRTL_USER_PROCESS_PARAMETERS
/// ProcessParameters)`: string offsets become addresses.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNormalizeProcessParams(params: ParamsPtr) -> ParamsPtr {
    convert(params, procparams::normalize)
}

/// `PRTL_USER_PROCESS_PARAMETERS RtlDeNormalizeProcessParams(PRTL_USER_PROCESS_PARAMETERS
/// ProcessParameters)`: string addresses become offsets.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeNormalizeProcessParams(params: ParamsPtr) -> ParamsPtr {
    convert(params, procparams::denormalize)
}
