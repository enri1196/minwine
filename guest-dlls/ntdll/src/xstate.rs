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

use core::ffi::c_void;
use core::mem::{align_of, size_of};

use guest_common::field;
use nt_types::NtStatus;
#[cfg(target_arch = "x86")]
use nt_types::abi::Context32 as Context;
use nt_types::abi::{ContextChunk, ContextEx};
#[cfg(not(target_arch = "x86"))]
use rtl::unwind::Context;

use crate::ptr::GuestPtr;

/// `XSTATE_MASK_LEGACY`: x87 and SSE.
pub const LEGACY_FEATURES: u64 = 3;
/// `CONTEXT_AMD64`, or `CONTEXT_i386` in 32-bit code.
#[cfg(not(target_arch = "x86"))]
const ARCH: u32 = Context::AMD64;
#[cfg(target_arch = "x86")]
const ARCH: u32 = Context::I386;
/// What a context buffer needs besides the `CONTEXT`: the `CONTEXT_EX`
/// as Windows sizes it (0x20, with `KernelCet`), and the slack to align
/// the `CONTEXT` (0x4FF in all on x64, native run A49).
const CONTEXT_EX_SIZE: u32 = size_of::<ContextEx>() as u32;
/// The `CONTEXT` (0x4D0, or 0x2CC).
const CONTEXT_SIZE: u32 = size_of::<Context>() as u32;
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

/// `ULONG64 RtlGetEnabledExtendedFeatures(ULONG64 FeatureMask)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetEnabledExtendedFeatures(mask: u64) -> u64 {
    mask & LEGACY_FEATURES
}

/// `NTSTATUS RtlGetExtendedContextLength2(ULONG ContextFlags, PULONG ContextLength, ULONG64 XStateCompactionMask)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetExtendedContextLength2(flags: u32, length: GuestPtr<u32>, _mask: u64) -> NtStatus {
    if let Err(status) = check(flags) {
        return status;
    }
    length.write(CONTEXT_SIZE + CONTEXT_EX_SIZE + ALIGNMENT_SLACK);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlGetExtendedContextLength(ULONG ContextFlags, PULONG ContextLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetExtendedContextLength(flags: u32, length: GuestPtr<u32>) -> NtStatus {
    RtlGetExtendedContextLength2(flags, length, u64::MAX)
}

/// `NTSTATUS RtlInitializeExtendedContext2(PVOID Context, ULONG ContextFlags, PCONTEXT_EX *ContextEx,
/// ULONG64 XStateCompactionMask)`: the `CONTEXT` at the first 16-byte
/// boundary of the buffer (4-byte on x86), its `CONTEXT_EX` right after it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeExtendedContext2(
    buffer: GuestPtr<c_void>,
    flags: u32,
    context_ex: GuestPtr<GuestPtr<ContextEx>>,
    _mask: u64,
) -> NtStatus {
    if let Err(status) = check(flags) {
        return status;
    }
    let context = GuestPtr::<Context>::new(buffer.addr().next_multiple_of(align_of::<Context>() as u64)); // raw-address: rounded up
    field!(context, Context.context_flags).write(flags);
    let e = context.add(1).cast::<ContextEx>();
    // Chunk by chunk, in this order; `KernelCet` is not written.
    let all = ContextChunk { offset: (CONTEXT_SIZE as i32).wrapping_neg(), length: ALL_LENGTH };
    field!(e, ContextEx.all).write(all);
    field!(e, ContextEx.legacy).write(ContextChunk { length: legacy_length(flags), ..all });
    field!(e, ContextEx.xstate).write(ContextChunk { offset: NO_XSTATE_OFFSET, length: 0 });
    context_ex.write(e);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlInitializeExtendedContext(PVOID Context, ULONG ContextFlags, PCONTEXT_EX *ContextEx)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeExtendedContext(
    buffer: GuestPtr<c_void>,
    flags: u32,
    context_ex: GuestPtr<GuestPtr<ContextEx>>,
) -> NtStatus {
    RtlInitializeExtendedContext2(buffer, flags, context_ex, u64::MAX)
}

/// `PCONTEXT RtlLocateLegacyContext(PCONTEXT_EX ContextEx, PULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLocateLegacyContext(
    context_ex: GuestPtr<ContextEx>,
    length: GuestPtr<u32>,
) -> GuestPtr<Context> {
    let legacy = field!(context_ex, ContextEx.legacy).read();
    if !length.is_null() {
        length.write(legacy.length);
    }
    // The chunk's offset is a signed number of bytes.
    GuestPtr::new(context_ex.addr().wrapping_add_signed(legacy.offset.into())) // raw-address: a signed offset
}

/// `PVOID RtlLocateExtendedFeature2(PCONTEXT_EX ContextEx, ULONG FeatureId,
/// PXSTATE_CONFIGURATION XStateConfig, PULONG Length)`: no feature lives
/// in the XSAVE area here, so there is none to locate. Nothing is read or
/// written, as on Windows for a context without one (native run A49).
#[unsafe(no_mangle)]
pub extern "system" fn RtlLocateExtendedFeature2(
    _context_ex: GuestPtr<ContextEx>,
    _id: u32,
    _config: GuestPtr<c_void>,
    _length: GuestPtr<u32>,
) -> GuestPtr<c_void> {
    GuestPtr::null()
}

/// `PVOID RtlLocateExtendedFeature(PCONTEXT_EX ContextEx, ULONG FeatureId, PULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLocateExtendedFeature(
    context_ex: GuestPtr<ContextEx>,
    id: u32,
    length: GuestPtr<u32>,
) -> GuestPtr<c_void> {
    RtlLocateExtendedFeature2(context_ex, id, GuestPtr::null(), length)
}

/// `ULONG64 RtlGetExtendedFeaturesMask(PCONTEXT_EX ContextEx)`: the
/// XSAVE features present beyond the legacy ones: none. A place that cannot be
/// read raises, as on Windows (native run A49).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetExtendedFeaturesMask(context_ex: GuestPtr<ContextEx>) -> u64 {
    field!(context_ex, ContextEx.xstate).read_once();
    0
}

/// `VOID RtlSetExtendedFeaturesMask(PCONTEXT_EX ContextEx, ULONG64 FeatureMask)`:
/// without an XSAVE area there is nothing to mark. A place that cannot be read
/// raises, as above.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetExtendedFeaturesMask(context_ex: GuestPtr<ContextEx>, _mask: u64) {
    field!(context_ex, ContextEx.xstate).read_once();
}

/// Copy the neighbouring fields of a `CONTEXT` that start with `$field`, as the bytes
/// `$start..$end` of it.
macro_rules! copy_fields {
    ($to:ident <- $from:ident, $field:ident, $start:literal .. $end:literal) => {{
        const { assert!(core::mem::offset_of!(Context, $field) == $start) };
        let place = |c: GuestPtr<Context>| field!(c, Context.$field).cast::<[u8; $end - $start]>();
        place($to).write(place($from).read());
    }};
}

/// Copy the parts that `flags` select and nothing between them: a part that they do not
/// select need not be there (native run A48).
#[cfg(not(target_arch = "x86"))]
fn copy_parts(to: GuestPtr<Context>, from: GuestPtr<Context>, flags: u32) {
    let has = |part: u32| flags & part == part;
    if has(Context::CONTROL) {
        copy_fields!(to <- from, seg_cs, 0x38..0x3A);
        copy_fields!(to <- from, seg_ss, 0x42..0x48);
        copy_fields!(to <- from, rsp, 0x98..0xA0);
        copy_fields!(to <- from, rip, 0xF8..0x100);
    }
    if has(Context::INTEGER) {
        copy_fields!(to <- from, rax, 0x78..0x98);
        copy_fields!(to <- from, rbp, 0xA0..0xF8);
    }
    if has(Context::SEGMENTS) {
        copy_fields!(to <- from, seg_ds, 0x3A..0x42);
    }
    if has(Context::FLOATING_POINT) {
        copy_fields!(to <- from, mx_csr, 0x34..0x38);
        // Up to `Xmm15`.
        copy_fields!(to <- from, flt_save, 0x100..0x2A0);
    }
    if has(Context::DEBUG_REGISTERS) {
        copy_fields!(to <- from, dr0, 0x48..0x78);
        copy_fields!(to <- from, last_branch_to_rip, 0x4B0..0x4D0);
    }
}

#[cfg(target_arch = "x86")]
fn copy_parts(to: GuestPtr<Context>, from: GuestPtr<Context>, flags: u32) {
    let has = |part: u32| flags & part == part;
    if has(Context::CONTROL) {
        copy_fields!(to <- from, ebp, 0xB4..0xCC);
    }
    if has(Context::INTEGER) {
        copy_fields!(to <- from, edi, 0x9C..0xB4);
    }
    if has(Context::SEGMENTS) {
        copy_fields!(to <- from, seg_gs, 0x8C..0x9C);
    }
    if has(Context::FLOATING_POINT) {
        copy_fields!(to <- from, float_save, 0x1C..0x8C);
    }
    if has(Context::EXTENDED_REGISTERS) {
        copy_fields!(to <- from, extended_registers, 0xCC..0x2CC);
    }
    if has(Context::DEBUG_REGISTERS) {
        copy_fields!(to <- from, dr0, 0x04..0x1C);
    }
}

/// `NTSTATUS RtlCopyContext(PCONTEXT Destination, DWORD ContextFlags, PCONTEXT Source)`:
/// the parts both `ContextFlags` and the source's flags select; the
/// destination's flags gain them.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyContext(to: GuestPtr<Context>, flags: u32, from: GuestPtr<Context>) -> NtStatus {
    if flags & ARCH == 0 || flags & !VALID_FLAGS != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    // `CONTEXT_XSTATE` includes `ARCH`, which must stay.
    let take = flags & field!(from, Context.context_flags).read_once() & !(XSTATE & !ARCH);
    let had = field!(to, Context.context_flags);
    had.write(had.read() | take);
    copy_parts(to, from, take);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlCopyExtendedContext(PCONTEXT_EX Destination, ULONG ContextFlags, PCONTEXT_EX Source)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCopyExtendedContext(
    to: GuestPtr<ContextEx>,
    flags: u32,
    from: GuestPtr<ContextEx>,
) -> NtStatus {
    if flags & XSTATE == XSTATE {
        return NtStatus::NOT_SUPPORTED;
    }
    let legacy = |context_ex| RtlLocateLegacyContext(context_ex, GuestPtr::null());
    RtlCopyContext(legacy(to), flags, legacy(from))
}
