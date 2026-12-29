//! ntdll's MD4 and SHA-1 functions, checksums (D1275) and random numbers
//! (D1400) over [`rtl::md4`], [`rtl::sha1`], [`rtl::crc`] and [`rtl::random`].
//! `MD5*` are in `misc.rs`.

use core::sync::atomic::{AtomicU64, Ordering};

use core::ffi::c_void;

use rtl::md4::{self, Md4};
use rtl::sha1::{self, Sha1};

use crate::ptr::{GuestPtr, GuestSlice, write_bytes};

/// `MD4_CTX`: the state, then the digest.
type Md4Context = [u8; md4::STATE_LEN + 16];
/// `A_SHA_CTX`.
type ShaContext = [u8; sha1::STATE_LEN];

/// The state at the start of a context.
fn state<T, const N: usize>(ctx: GuestPtr<T>) -> [u8; N] {
    ctx.cast().read_once()
}

/// Call `f` with a copy of each piece of the program's bytes: other threads may
/// change them meanwhile.
fn pieces(input: GuestPtr<c_void>, len: usize, mut f: impl FnMut(&[u8])) {
    let mut room = [0; 1024];
    let mut done = 0;
    while done < len {
        let piece = &mut room[..(len - done).min(1024)];
        GuestSlice::new(input.cast::<u8>().add(done), piece.len()).read_into(piece);
        f(piece);
        done += piece.len();
    }
}

/// `VOID MD4Init(MD4_CTX *Context)`: `buf` and `i` are written.
#[unsafe(no_mangle)]
pub extern "system" fn MD4Init(ctx: GuestPtr<Md4Context>) {
    write_bytes(ctx.cast(), &Md4::default().to_bytes()[..24]);
}

/// `VOID MD4Update(MD4_CTX *Context, const unsigned char *Input, unsigned int InputLen)`
#[unsafe(no_mangle)]
pub extern "system" fn MD4Update(ctx: GuestPtr<Md4Context>, input: GuestPtr<c_void>, len: u32) {
    let mut m = Md4::from_bytes(&state(ctx));
    pieces(input, len as usize, |piece| m.update(piece));
    write_bytes(ctx.cast(), &m.to_bytes());
}

/// `VOID MD4Final(MD4_CTX *Context)`: the digest in `Context->digest`.
#[unsafe(no_mangle)]
pub extern "system" fn MD4Final(ctx: GuestPtr<Md4Context>) {
    let mut m = Md4::from_bytes(&state(ctx));
    let digest = m.finish();
    write_bytes(ctx.cast(), &m.to_bytes());
    write_bytes(ctx.cast::<u8>().add(md4::STATE_LEN), &digest);
}

/// `VOID A_SHAInit(A_SHA_CTX *Context)`: the block is zeroed too (native run
/// 52106714478, D1416).
#[unsafe(no_mangle)]
pub extern "system" fn A_SHAInit(ctx: GuestPtr<ShaContext>) {
    ctx.write(Sha1::default().to_bytes());
}

/// `VOID A_SHAUpdate(A_SHA_CTX *Context, const unsigned char *Buffer, UINT BufferSize)`
#[unsafe(no_mangle)]
pub extern "system" fn A_SHAUpdate(ctx: GuestPtr<ShaContext>, input: GuestPtr<c_void>, len: u32) {
    let mut h = Sha1::from_bytes(&ctx.read_once());
    pieces(input, len as usize, |piece| h.update(piece));
    ctx.write(h.to_bytes());
}

/// `VOID A_SHAFinal(A_SHA_CTX *Context, UCHAR Result[20])`
#[unsafe(no_mangle)]
pub extern "system" fn A_SHAFinal(ctx: GuestPtr<ShaContext>, result: GuestPtr<[u8; 20]>) {
    let mut h = Sha1::from_bytes(&ctx.read_once());
    let digest = h.finish();
    ctx.write(h.to_bytes());
    result.write(digest);
}

/// `ULONG32 RtlComputeCrc32(ULONG32 PartialCrc, PVOID Buffer, ULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlComputeCrc32(partial: u32, buffer: GuestPtr<c_void>, len: u32) -> u32 {
    let mut crc = partial;
    pieces(buffer, len as usize, |piece| crc = rtl::crc::crc32(crc, piece));
    crc
}

/// `DWORD RtlCrc32(const void *Buffer, size_t Size, DWORD InitialCrc)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCrc32(buffer: GuestPtr<c_void>, size: usize, initial: u32) -> u32 {
    let mut crc = initial;
    pieces(buffer, size, |piece| crc = rtl::crc::crc32c(crc, piece));
    crc
}

/// `ULONGLONG RtlCrc64(const void *Buffer, size_t Size, ULONGLONG InitialCrc)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCrc64(buffer: GuestPtr<c_void>, size: usize, initial: u64) -> u64 {
    let mut crc = initial;
    pieces(buffer, size, |piece| crc = rtl::crc::crc64(crc, piece));
    crc
}

/// `ULONG RtlUniform(PULONG Seed)`: the next seed is the answer (run r1).
#[unsafe(no_mangle)]
pub extern "system" fn RtlUniform(seed: GuestPtr<u32>) -> u32 {
    let next = rtl::random::uniform(seed.read_once());
    seed.write(next);
    next
}

/// How many numbers this process has been given, from a place of its own.
static RANDOM: AtomicU64 = AtomicU64::new(0);

/// `ULONG RtlRandomEx(PULONG Seed)`: `*Seed` moves on as `RtlUniform`'s. The
/// answer has all 32 bits and is another one for the same seed the next time,
/// in run r1. How Windows makes it was not observed: ours mixes the seed with
/// the process cookie and a count.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRandomEx(seed: GuestPtr<u32>) -> u32 {
    let next = RtlUniform(seed);
    let count = RANDOM.fetch_add(1, Ordering::Relaxed);
    let place = u64::from(crate::process::cookie()) << 32 | u64::from(next);
    rtl::random::mix(place.wrapping_add(rtl::random::mix(count ^ RANDOM.as_ptr() as u64))) as u32
}

/// `ULONG RtlRandom(PULONG Seed)`: `RtlRandomEx`, whose implementation it
/// shares on Windows (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlRandom(seed: GuestPtr<u32>) -> u32 {
    RtlRandomEx(seed)
}
