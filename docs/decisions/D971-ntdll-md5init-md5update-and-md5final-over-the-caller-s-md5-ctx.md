# D971. ntdll's MD5Init, MD5Update and MD5Final over the caller's MD5_CTX

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** D976
- **Superseded by:** —

minwine's ntdll exports `MD5Init`, `MD5Update` and `MD5Final`. They work on
the caller's `MD5_CTX` in the layout Microsoft Learn documents: `i` (the
bit count, two `ULONG`s) at 0, `buf` (the state, four `ULONG`s) at 8, `in`
(the pending block, 64 bytes) at 24, and `digest` (16 bytes) at 88, 104
bytes in all. `MD5Final` pads as RFC 1321 does and writes the digest into
the context. The logic is `rtl::md5` (host-tested). Its block function is
RustCrypto's `md-5` crate, `md5::block_api::compress`, the version the
workspace already pins for `cng` (0.11.0). The context code, the count and
the padding are rtl's own, because `MD5_CTX` keeps the state between calls
in the caller's memory, where a `md5::Md5` value cannot live.

## Context

`preloader.dll` (D968) finds ntdll's base by making ntdll fault. Inside
`__try` it calls `MD5Init((MD5_CTX *)4)`. Its filter saves the faulting
`Rip`, and `RtlPcToFileHeader` of that `Rip` gives ntdll's base. minwine had
no `MD5Init`, so the import's logging thunk ended the process (run am8 in
`docs/m11-evidence/pspc-appmgr/appmgr-trace.txt`). Writes through `GuestPtr`
make the fault happen inside ntdll, as on Windows. Under gdb the saved
`Rip` was 0x3ff800004f37, inside minwine's ntdll.

## Why md-5, and what it costs in the guest workspace

The user asked on 2026-12-18 for the pinned RustCrypto crate instead of a
hand-written block function. `digest` 0.11 depends on `zeroize` with
`default-features = false`, so `md-5`'s `zeroize` feature does not itself
bring `alloc`. The guest workspace, however, builds every DLL in one cargo
invocation, and `cng`'s RustCrypto closure (advapi32, bcrypt, crypt32)
enables `hybrid-array/alloc` and `zeroize/alloc`. Feature unification turns
those on for `rtl`'s `md-5` too. Every guest binary that links `rtl` then
links `alloc`. combase, msvcp140, comctl32 and icacls had no global
allocator and stopped linking ("no global memory allocator found").
Each now installs `guest_common::explicit_allocators_only!()`, D682 item 3's
allocator that never allocates. Nothing in them allocates through it.

The alternative that avoids those four lines would keep `md-5` out of
`rtl`: either the block function behind a parameter that only ntdll fills
in, or MD5 in ntdll alone without host tests. Both were judged worse than
four macro lines, but the choice is open to review.

## Tests

`rtl`: the RFC 1321 test suite; pieces and round trips through the
`MD5_CTX` bytes, compared with `md5::Md5::digest`; and the context layout.
