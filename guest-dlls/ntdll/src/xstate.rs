//! The extended context, legacy state only (M7, D83).
//!
//! The enabled features are x87 and SSE, both in the `CONTEXT` itself, so
//! a context buffer is a 16-byte aligned `CONTEXT` followed by a
//! `CONTEXT_EX` whose `All` and `Legacy` chunks cover the `CONTEXT` and
//! whose `XState` chunk is empty. `CONTEXT_XSTATE` (AVX) is
//! `STATUS_NOT_SUPPORTED`: it moves to later.

use core::mem::{align_of, size_of};

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{ContextChunk, ContextEx};
use rtl::unwind::Context;

use crate::ptr::{self, GuestPtr, write_u32, write_u64};
use nt_types::Ptr;

/// `XSTATE_MASK_LEGACY`: x87 and SSE.
pub const LEGACY_FEATURES: u64 = 3;
/// What a context buffer needs besides the `CONTEXT`: the `CONTEXT_EX`
/// as Windows sizes it (0x20, with `KernelCet`), and the slack to align
/// the `CONTEXT`.
const CONTEXT_EX_SIZE: u32 = size_of::<ContextEx>() as u32;
/// The `CONTEXT` (0x4D0).
const CONTEXT_SIZE: u32 = size_of::<Context>() as u32;
const ALIGNMENT_SLACK: u32 = 7;
/// `CONTEXT_EX.XState.Offset` without `CONTEXT_XSTATE`, as Windows sets it.
const NO_XSTATE_OFFSET: i32 = 25;
/// The `ContextFlags` bits an x64 context may have.
const VALID_FLAGS: u32 = 0xD800_0000 | Context::ALL | Context::XSTATE;

/// Check `flags` for an x64 context without AVX state.
fn check(flags: u32) -> Result<(), NtStatus> {
    if flags & Context::AMD64 == 0 || flags & !VALID_FLAGS != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if flags & Context::XSTATE == Context::XSTATE {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    Ok(())
}

fn status(r: Result<(), NtStatus>) -> u32 {
    match r {
        Ok(()) => NtStatus::SUCCESS.to_raw(),
        Err(s) => s.to_raw(),
    }
}

/// `ULONG64 RtlGetEnabledExtendedFeatures(ULONG64 FeatureMask)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetEnabledExtendedFeatures(mask: u64) -> u64 {
    mask & LEGACY_FEATURES
}

/// `NTSTATUS RtlGetExtendedContextLength2(ULONG ContextFlags, PULONG ContextLength, ULONG64 XStateCompactionMask)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetExtendedContextLength2(flags: u32, length: Ptr, _mask: u64) -> u32 {
    let length = nt_types::wide(length);
    status(check(flags).map(|()| write_u32(length, CONTEXT_SIZE + CONTEXT_EX_SIZE + ALIGNMENT_SLACK)))
}

/// `NTSTATUS RtlGetExtendedContextLength(ULONG ContextFlags, PULONG ContextLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetExtendedContextLength(flags: u32, length: Ptr) -> u32 {
    let length = nt_types::wide(length);
    RtlGetExtendedContextLength2(flags, length, u64::MAX)
}

/// `NTSTATUS RtlInitializeExtendedContext2(PVOID Context, ULONG ContextFlags, PCONTEXT_EX *ContextEx,
/// ULONG64 XStateCompactionMask)`: the `CONTEXT` at the first 16-byte
/// boundary of the buffer, its `CONTEXT_EX` right after it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeExtendedContext2(buffer: Ptr, flags: u32, context_ex: Ptr, _mask: u64) -> u32 {
    let buffer = nt_types::wide(buffer);
    let context_ex = nt_types::wide(context_ex);
    if let Err(s) = check(flags) {
        return s.to_raw();
    }
    let context = GuestPtr::<Context>::new(buffer.next_multiple_of(align_of::<Context>() as u64));
    field!(context, Context.context_flags).write(flags);
    let e = context.add(1).cast::<ContextEx>();
    // Chunk by chunk, in this order; `KernelCet` is not written.
    let legacy = ContextChunk { offset: (CONTEXT_SIZE as i32).wrapping_neg(), length: CONTEXT_SIZE };
    field!(e, ContextEx.all).write(legacy);
    field!(e, ContextEx.legacy).write(legacy);
    field!(e, ContextEx.xstate).write(ContextChunk { offset: NO_XSTATE_OFFSET, length: 0 });
    write_u64(context_ex, e.addr());
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlInitializeExtendedContext(PVOID Context, ULONG ContextFlags, PCONTEXT_EX *ContextEx)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeExtendedContext(buffer: Ptr, flags: u32, context_ex: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    let context_ex = nt_types::wide(context_ex);
    RtlInitializeExtendedContext2(buffer, flags, context_ex, u64::MAX)
}

/// `PCONTEXT RtlLocateLegacyContext(PCONTEXT_EX ContextEx, PULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLocateLegacyContext(context_ex: Ptr, length: Ptr) -> u64 {
    let context_ex = nt_types::wide(context_ex);
    let length = nt_types::wide(length);
    let legacy = field!(GuestPtr::<ContextEx>::new(context_ex), ContextEx.legacy);
    if length != 0 {
        write_u32(length, field!(legacy, ContextChunk.length).read());
    }
    context_ex.wrapping_add(field!(legacy, ContextChunk.offset).read() as i64 as u64)
}

/// `PVOID RtlLocateExtendedFeature2(PCONTEXT_EX ContextEx, ULONG FeatureId,
/// PXSTATE_CONFIGURATION XStateConfig, PULONG Length)`: no feature lives
/// in the XSAVE area here, so there is none to locate.
#[unsafe(no_mangle)]
pub extern "system" fn RtlLocateExtendedFeature2(_context_ex: u64, _id: u32, _config: u64, _length: u64) -> u64 {
    0
}

/// `PVOID RtlLocateExtendedFeature(PCONTEXT_EX ContextEx, ULONG FeatureId, PULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLocateExtendedFeature(context_ex: Ptr, id: u32, length: Ptr) -> u64 {
    let context_ex = nt_types::wide(context_ex);
    let length = nt_types::wide(length);
    RtlLocateExtendedFeature2(context_ex, id, 0, length)
}

/// `ULONG64 RtlGetExtendedFeaturesMask(PCONTEXT_EX ContextEx)`: the
/// XSAVE features present beyond the legacy ones: none.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetExtendedFeaturesMask(_context_ex: Ptr) -> u64 {
    let _context_ex = nt_types::wide(_context_ex);
    0
}

/// `VOID RtlSetExtendedFeaturesMask(PCONTEXT_EX ContextEx, ULONG64 FeatureMask)`:
/// without an XSAVE area there is nothing to mark.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetExtendedFeaturesMask(_context_ex: Ptr, _mask: u64) {
    let _context_ex = nt_types::wide(_context_ex);
}

/// `NTSTATUS RtlCopyContext(PCONTEXT Destination, DWORD ContextFlags, PCONTEXT Source)`:
/// the parts both `ContextFlags` and the source's flags select; the
/// destination's flags gain them.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyContext(dst: Ptr, flags: u32, src: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    if flags & Context::AMD64 == 0 || flags & !VALID_FLAGS != 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let s = ptr::read_context(src);
    let mut d: Context = ptr::read_context(dst);
    // `CONTEXT_XSTATE` includes `CONTEXT_AMD64`, which must stay.
    let take = flags & s.context_flags & !(Context::XSTATE & !Context::AMD64);
    crate::except::copy_parts(&mut d, &s, take);
    d.context_flags |= take;
    ptr::write_context(dst, &d);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlCopyExtendedContext(PCONTEXT_EX Destination, ULONG ContextFlags, PCONTEXT_EX Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyExtendedContext(dst: Ptr, flags: u32, src: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    if flags & Context::XSTATE == Context::XSTATE {
        return NtStatus::NOT_SUPPORTED.to_raw();
    }
    RtlCopyContext(RtlLocateLegacyContext(dst, 0), flags, RtlLocateLegacyContext(src, 0))
}
