//! The `HRESULT`s of the cache (`winerror.h`, `corerror.h`).

pub const E_NOTIMPL: u32 = 0x8000_4001;
pub const E_INVALIDARG: u32 = 0x8007_0057;
pub const E_OUTOFMEMORY: u32 = 0x8007_000E;
pub const FILE_NOT_FOUND: u32 = 0x8007_0002;
pub const INSUFFICIENT_BUFFER: u32 = 0x8007_007A;
/// `COR_E_ASSEMBLYEXPECTED`: the file holds no assembly.
pub const ASSEMBLY_EXPECTED: u32 = 0x8013_1018;
/// `COR_E_NEWER_RUNTIME`: made for .NET Framework 4, whose cache is another.
pub const NEWER_RUNTIME: u32 = 0x8013_101B;
/// `FUSION_E_PRIVATE_ASM_DISALLOWED`: without a strong name.
pub const NO_STRONG_NAME: u32 = 0x8013_1044;
/// `FUSION_E_INVALID_NAME`.
pub const INVALID_NAME: u32 = 0x8013_1047;

pub type R<T> = Result<T, u32>;

/// The last error, which another function just left.
pub fn last() -> u32 {
    match guest_common::ptr::last_error() {
        0 => 0x8000_4005,
        e => 0x8007_0000 | e & 0xFFFF,
    }
}

/// `Ok` for a function's `BOOL`, or the error it left.
pub fn done(answer: u32) -> R<()> {
    if answer != 0 { Ok(()) } else { Err(last()) }
}
