//! ntdll's MD4 and SHA-1 functions, CRC and the older random numbers
//! (D1165) over [`rtl::md4`], [`rtl::sha1`] and [`rtl::crc`]. `MD5*` and `RtlRandomEx` are in `misc.rs`.

use nt_types::{Ptr, wide};
use rtl::md4::{self, Md4};
use rtl::sha1::{self, Sha1};

use crate::ptr::{GuestPtr, GuestSlice, bytes, write_bytes};

/// The state of a context: `N` bytes at `at`.
fn state<const N: usize>(at: u64) -> [u8; N] {
    let mut b = [0; N];
    GuestSlice::new(GuestPtr::new(at), N).read_into(&mut b);
    b
}

/// `VOID MD4Init(MD4_CTX *Context)`: `buf` and `i` are written.
#[unsafe(no_mangle)]
pub extern "system" fn MD4Init(ctx: Ptr) {
    write_bytes(GuestPtr::new(wide(ctx)), &Md4::default().to_bytes()[..24]);
}

/// `VOID MD4Update(MD4_CTX *Context, const unsigned char *Input, unsigned int InputLen)`
#[unsafe(no_mangle)]
pub extern "system" fn MD4Update(ctx: Ptr, input: Ptr, len: u32) {
    let ctx = wide(ctx);
    let mut m = Md4::from_bytes(&state(ctx));
    m.update(bytes(wide(input), len as usize));
    write_bytes(GuestPtr::new(ctx), &m.to_bytes());
}

/// `VOID MD4Final(MD4_CTX *Context)`: the digest in `Context->digest`.
#[unsafe(no_mangle)]
pub extern "system" fn MD4Final(ctx: Ptr) {
    let ctx = wide(ctx);
    let mut m = Md4::from_bytes(&state(ctx));
    let digest = m.finish();
    write_bytes(GuestPtr::new(ctx), &m.to_bytes());
    write_bytes(GuestPtr::new(ctx + md4::STATE_LEN as u64), &digest);
}

/// `VOID A_SHAInit(A_SHA_CTX *Context)`: the state and the count are written.
#[unsafe(no_mangle)]
pub extern "system" fn A_SHAInit(ctx: Ptr) {
    write_bytes(GuestPtr::new(wide(ctx) + sha1::STATE_AT), &Sha1::default().to_bytes()[..28]);
}

/// `VOID A_SHAUpdate(A_SHA_CTX *Context, const unsigned char *Buffer, UINT BufferSize)`
#[unsafe(no_mangle)]
pub extern "system" fn A_SHAUpdate(ctx: Ptr, input: Ptr, len: u32) {
    let at = wide(ctx) + sha1::STATE_AT;
    let mut h = Sha1::from_bytes(&state(at));
    h.update(bytes(wide(input), len as usize));
    write_bytes(GuestPtr::new(at), &h.to_bytes());
}

/// `VOID A_SHAFinal(A_SHA_CTX *Context, UCHAR Result[20])`
#[unsafe(no_mangle)]
pub extern "system" fn A_SHAFinal(ctx: Ptr, result: Ptr) {
    let at = wide(ctx) + sha1::STATE_AT;
    let mut h = Sha1::from_bytes(&state(at));
    let digest = h.finish();
    write_bytes(GuestPtr::new(at), &h.to_bytes());
    write_bytes(GuestPtr::new(wide(result)), &digest);
}

/// `ULONG32 RtlComputeCrc32(ULONG32 PartialCrc, PVOID Buffer, ULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlComputeCrc32(partial: u32, buffer: Ptr, len: u32) -> u32 {
    rtl::crc::crc32(partial, bytes(wide(buffer), len as usize))
}

/// `ULONG RtlRandom(PULONG Seed)`: `RtlRandomEx`'s sequence, whose
/// implementation it shares on Windows (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlRandom(seed: Ptr) -> u32 {
    crate::misc::RtlRandomEx(seed)
}

/// `ULONG RtlUniform(PULONG Seed)`: "D. H. Lehmer's 1948 algorithm" says
/// Learn, which `RtlRandomEx` here is too. The constants of Windows, and so
/// its sequence, are not documented.
#[unsafe(no_mangle)]
pub extern "system" fn RtlUniform(seed: Ptr) -> u32 {
    crate::misc::RtlRandomEx(seed)
}
