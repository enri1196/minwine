//! The extended context, legacy state only (M7, D83).
//!
//! The enabled features are x87 and SSE, both in the `CONTEXT` itself, so
//! a context buffer is a 16-byte aligned `CONTEXT` followed by a
//! `CONTEXT_EX` whose `All` and `Legacy` chunks cover the `CONTEXT` and
//! whose `XState` chunk is empty. `CONTEXT_XSTATE` (AVX) is
//! `STATUS_NOT_SUPPORTED`: it moves to later.
//!
//! In 32-bit code the `CONTEXT` is the x86 one (0x2CC bytes, 4-byte aligned)
//! and its flags have `CONTEXT_i386`; the x87 and SSE state are its
//! `FloatSave` and `ExtendedRegisters` (D1192). `Legacy` covers
//! `ExtendedRegisters` only when the flags select them (native run
//! 51756426351, D1253). That run also initialized an x64 context for 32-bit
//! code, with `CONTEXT_AMD64`, which is refused here.

use core::mem::{align_of, size_of};

use guest_common::field;
use nt_types::NtStatus;
#[cfg(target_arch = "x86")]
use nt_types::abi::Context32 as Context;
use nt_types::abi::{ContextChunk, ContextEx};
#[cfg(not(target_arch = "x86"))]
use rtl::unwind::Context;

use crate::ptr::{GuestPtr, write_ptr, write_u32};
use nt_types::Ptr;

/// `XSTATE_MASK_LEGACY`: x87 and SSE.
pub const LEGACY_FEATURES: u64 = 3;
/// `CONTEXT_AMD64`, or `CONTEXT_i386` in 32-bit code.
#[cfg(not(target_arch = "x86"))]
const ARCH: u32 = Context::AMD64;
#[cfg(target_arch = "x86")]
const ARCH: u32 = Context::I386;
/// What a context buffer needs besides the `CONTEXT`: the `CONTEXT_EX`
/// as Windows sizes it (0x20, with `KernelCet`), and the slack to align
/// the `CONTEXT`.
const CONTEXT_EX_SIZE: u32 = size_of::<ContextEx>() as u32;
/// The `CONTEXT` (0x4D0, or 0x2CC).
const CONTEXT_SIZE: u32 = size_of::<Context>() as u32;
#[cfg(not(target_arch = "x86"))]
const ALIGNMENT_SLACK: u32 = 7;
#[cfg(target_arch = "x86")]
const ALIGNMENT_SLACK: u32 = align_of::<Context>() as u32 - 1;
/// `CONTEXT_XSTATE`.
const XSTATE: u32 = ARCH | 0x40;
/// `CONTEXT_EX.XState.Offset` without `CONTEXT_XSTATE`, as Windows sets it.
#[cfg(not(target_arch = "x86"))]
const NO_XSTATE_OFFSET: i32 = 25;
#[cfg(target_arch = "x86")]
const NO_XSTATE_OFFSET: i32 = 33;
/// The `ContextFlags` bits a context may have.
const VALID_FLAGS: u32 = 0xD800_0000 | Context::ALL | XSTATE;

/// Check `flags` for a context of this code's kind without AVX state.
fn check(flags: u32) -> Result<(), NtStatus> {
    if flags & ARCH == 0 || flags & !VALID_FLAGS != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if flags & XSTATE == XSTATE {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    Ok(())
}

/// What `CONTEXT_EX.All` covers: in 32-bit code the `CONTEXT_EX` as well
/// (native run 51756426351, D1253).
const ALL_LENGTH: u32 = if cfg!(target_arch = "x86") { CONTEXT_SIZE + CONTEXT_EX_SIZE } else { CONTEXT_SIZE };

/// What `CONTEXT_EX.Legacy` covers of a context with `flags`.
#[cfg(not(target_arch = "x86"))]
fn legacy_length(_flags: u32) -> u32 {
    CONTEXT_SIZE
}

#[cfg(target_arch = "x86")]
fn legacy_length(flags: u32) -> u32 {
    let extended = flags & Context::EXTENDED_REGISTERS == Context::EXTENDED_REGISTERS;
    if extended { CONTEXT_SIZE } else { Context::LEGACY_SIZE as u32 }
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
    RtlGetExtendedContextLength2(flags, length, u64::MAX)
}

/// `NTSTATUS RtlInitializeExtendedContext2(PVOID Context, ULONG ContextFlags, PCONTEXT_EX *ContextEx,
/// ULONG64 XStateCompactionMask)`: the `CONTEXT` at the first 16-byte
/// boundary of the buffer (4-byte on x86), its `CONTEXT_EX` right after it.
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
    let all = ContextChunk { offset: (CONTEXT_SIZE as i32).wrapping_neg(), length: ALL_LENGTH };
    field!(e, ContextEx.all).write(all);
    field!(e, ContextEx.legacy).write(ContextChunk { length: legacy_length(flags), ..all });
    field!(e, ContextEx.xstate).write(ContextChunk { offset: NO_XSTATE_OFFSET, length: 0 });
    write_ptr(context_ex, e.addr());
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlInitializeExtendedContext(PVOID Context, ULONG ContextFlags, PCONTEXT_EX *ContextEx)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeExtendedContext(buffer: Ptr, flags: u32, context_ex: Ptr) -> u32 {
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
pub extern "system" fn RtlLocateExtendedFeature2(_context_ex: Ptr, _id: u32, _config: Ptr, _length: Ptr) -> u64 {
    0
}

/// `PVOID RtlLocateExtendedFeature(PCONTEXT_EX ContextEx, ULONG FeatureId, PULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLocateExtendedFeature(context_ex: Ptr, id: u32, length: Ptr) -> u64 {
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
    if flags & ARCH == 0 || flags & !VALID_FLAGS != 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let s = GuestPtr::<Context>::new(src).read();
    let mut d = GuestPtr::<Context>::new(dst).read();
    // `CONTEXT_XSTATE` includes `ARCH`, which must stay.
    let take = flags & s.context_flags & !(XSTATE & !ARCH);
    d.copy_parts(&s, take);
    d.context_flags |= take;
    GuestPtr::<Context>::new(dst).write(d);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlCopyExtendedContext(PCONTEXT_EX Destination, ULONG ContextFlags, PCONTEXT_EX Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyExtendedContext(dst: Ptr, flags: u32, src: Ptr) -> u32 {
    if flags & XSTATE == XSTATE {
        return NtStatus::NOT_SUPPORTED.to_raw();
    }
    RtlCopyContext(
        nt_types::narrow(RtlLocateLegacyContext(dst, 0)),
        flags,
        nt_types::narrow(RtlLocateLegacyContext(src, 0)),
    )
}
