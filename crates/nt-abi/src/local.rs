//! Decoding of the `Local` calls (plan §2, principle 2): the virtual-memory
//! calls and the loader's `Ldr*` calls. The guest runtime handles them in
//! the guest process; they are compatibility, not a security boundary. They
//! are decoded here anyway, so that guest arguments are copied in exactly
//! once and in one place, and the decoder fuzz target covers them.

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::{Class, Handle, NtStatus, RawCall, Sysno};

use crate::{out_ptr, read_ansi_string, read_unicode_string};

/// A decoded local request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalRequest {
    /// `NtAllocateVirtualMemory(ProcessHandle, *BaseAddress, ZeroBits,
    /// *RegionSize, AllocationType, Protect)`. `base` and `size` are the
    /// values read from the in/out pointers.
    AllocateVirtualMemory {
        process: Handle,
        base_ptr: GuestPtr<u64>,
        base: u64,
        zero_bits: u64,
        size_ptr: GuestPtr<u64>,
        size: u64,
        allocation_type: u32,
        protect: u32,
    },
    /// `NtFreeVirtualMemory(ProcessHandle, *BaseAddress, *RegionSize,
    /// FreeType)`.
    FreeVirtualMemory {
        process: Handle,
        base_ptr: GuestPtr<u64>,
        base: u64,
        size_ptr: GuestPtr<u64>,
        size: u64,
        free_type: u32,
    },
    /// `NtProtectVirtualMemory(ProcessHandle, *BaseAddress, *RegionSize,
    /// NewProtect, *OldProtect)`.
    ProtectVirtualMemory {
        process: Handle,
        base_ptr: GuestPtr<u64>,
        base: u64,
        size_ptr: GuestPtr<u64>,
        size: u64,
        new_protect: u32,
        old_protect: GuestPtr<u32>,
    },
    /// `NtQueryVirtualMemory(ProcessHandle, BaseAddress, Class, Buffer,
    /// Length, *ReturnLength)`.
    QueryVirtualMemory {
        process: Handle,
        address: u64,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u64,
        return_length: Option<GuestPtr<u64>>,
    },
    /// `LdrLoadDll(DllPath, DllCharacteristics, DllName, *DllHandle)`. The
    /// search path and characteristics are ignored: DLLs come from
    /// `C:\Windows\System32` only (D46).
    LoadDll { name: Vec<u16>, handle_out: GuestPtr<u64> },
    /// `LdrGetDllHandle(DllPath, DllCharacteristics, DllName, *DllHandle)`.
    GetDllHandle { name: Vec<u16>, handle_out: GuestPtr<u64> },
    /// `LdrGetProcedureAddress(DllHandle, ProcedureName, ProcedureNumber,
    /// *ProcedureAddress)`. `name` is `None` for a lookup by ordinal.
    GetProcedureAddress { module: u64, name: Option<Vec<u8>>, ordinal: u32, address_out: GuestPtr<u64> },
}

/// Read an in/out `PVOID`/`SIZE_T` pointer: not NULL, 8-byte aligned,
/// readable.
fn in_out(mem: &dyn GuestMemory, addr: u64) -> Result<(GuestPtr<u64>, u64), NtStatus> {
    let p = out_ptr(addr, 8)?;
    Ok((p, mem.read_u64(addr)?))
}

/// Decode a local call. Errors are the status the guest will see, as for
/// [`crate::decode`].
pub fn decode(call: &RawCall, mem: &dyn GuestMemory) -> Result<LocalRequest, NtStatus> {
    let nr = crate::shape(call, Class::Local)?;
    let a = &call.args;
    match nr {
        Sysno::NtAllocateVirtualMemory => {
            let (base_ptr, base) = in_out(mem, a[1])?;
            let (size_ptr, size) = in_out(mem, a[3])?;
            Ok(LocalRequest::AllocateVirtualMemory {
                process: Handle(a[0]),
                base_ptr,
                base,
                zero_bits: a[2],
                size_ptr,
                size,
                allocation_type: a[4] as u32,
                protect: a[5] as u32,
            })
        }
        Sysno::NtFreeVirtualMemory => {
            let (base_ptr, base) = in_out(mem, a[1])?;
            let (size_ptr, size) = in_out(mem, a[2])?;
            Ok(LocalRequest::FreeVirtualMemory {
                process: Handle(a[0]),
                base_ptr,
                base,
                size_ptr,
                size,
                free_type: a[3] as u32,
            })
        }
        Sysno::NtProtectVirtualMemory => {
            let (base_ptr, base) = in_out(mem, a[1])?;
            let (size_ptr, size) = in_out(mem, a[2])?;
            Ok(LocalRequest::ProtectVirtualMemory {
                process: Handle(a[0]),
                base_ptr,
                base,
                size_ptr,
                size,
                new_protect: a[3] as u32,
                old_protect: out_ptr(a[4], 4)?,
            })
        }
        Sysno::NtQueryVirtualMemory => Ok(LocalRequest::QueryVirtualMemory {
            process: Handle(a[0]),
            address: a[1],
            class: a[2] as u32,
            buffer: GuestPtr::new(a[3]),
            length: a[4],
            return_length: crate::opt_out_ptr(a[5], 8)?,
        }),
        Sysno::LdrLoadDll | Sysno::LdrGetDllHandle => {
            if a[2] == 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let name = read_unicode_string(mem, a[2])?;
            let handle_out = out_ptr(a[3], 8)?;
            Ok(if nr == Sysno::LdrLoadDll {
                LocalRequest::LoadDll { name, handle_out }
            } else {
                LocalRequest::GetDllHandle { name, handle_out }
            })
        }
        Sysno::LdrGetProcedureAddress => {
            let name = match a[1] {
                0 => None,
                p => Some(read_ansi_string(mem, p)?),
            };
            Ok(LocalRequest::GetProcedureAddress {
                module: a[0],
                name,
                ordinal: a[2] as u32,
                address_out: out_ptr(a[3], 8)?,
            })
        }
        _ => Err(NtStatus::NOT_IMPLEMENTED),
    }
}
