# D580. M9 Task 36: the RustCrypto crates at their newest versions, and the compositions over digest and hmac (amends D569)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D585, D586, D590, D609, D617, D623
- **Superseded by:** —

**Decision.** Task 36's primitives are RustCrypto crates pinned at their
newest published version, release candidates included even where a stable
version exists (the user's rule of 2026-11-30, which replaces
`docs/dependencies.md` §2's "highest stable version" wording): `digest`
0.11.3, `sha1` 0.11.0, `sha2` 0.11.2, `md-5` 0.11.0, `md2` 0.11.0, `md4`
0.11.0, `hmac` 0.13.0, `cmac` 0.8.0, `ghash` 0.6.0, `aes` 0.9.4, `pbkdf2`
0.13.0 and `hkdf` 0.13.0, as dependencies of `crates/cng`, which
`bcrypt.dll` links `no_std` without an allocator. Where no compatible crate
exists, the construction is a short composition over these crates, written
from its specification and checked against published vectors; no primitive
(compression function, block cipher, GHASH multiplication, HMAC) is
hand-written. `kbkdf` 0.1.0-rc.1, which the user selected for SP 800-108,
cannot serve the export (item 2): it becomes a host-test dev-dependency
that cross-checks the composition. Recorded in slice 1, before any code;
no `Cargo.toml` or `Cargo.lock` changes until slice 2.

**Context.**
- D238 chose the RustCrypto family; `docs/dependencies.md` §2 listed the
  set without MD2, MD4, CMAC, GHASH or an SP 800-108 crate, and said the
  crates join `Cargo.lock` in Tasks 36 to 38.
- crates.io, read 2026-11-30 with a generic client (each crate's
  `max_version`, so a newer release candidate would have shown): the
  versions above are each crate's newest, and its newest stable, except
  `kbkdf`, whose newest is 0.1.0-rc.1 (stable 0.0.1). `concat-kdf` 0.1.0
  (2022) needs `digest` 0.10 and cannot share traits with `sha2` 0.11: not
  used. Raw replies in `target/m9/task-36/s1/` (not durable; the versions
  are recorded here and in `docs/dependencies.md`).
- D569 item 1 said `crates/cng` depends on no crypto crate; that was Task
  35's scope. This entry amends it.

**1. The set, features and licences.**

| Crate | Version | Features | Licence | Use (Task 36) |
|---|---|---|---|---|
| `digest` | 0.11.3 | `default-features = false` | MIT OR Apache-2.0 | the shared traits (`Digest`, `Mac`, `KeyInit`) |
| `sha1` | 0.11.0 | `default-features = false` | MIT OR Apache-2.0 | SHA1 |
| `sha2` | 0.11.2 | `default-features = false` | MIT OR Apache-2.0 | SHA256, SHA384, SHA512 |
| `md-5` | 0.11.0 | `default-features = false` | MIT OR Apache-2.0 | MD5 |
| `md2` | 0.11.0 | `default-features = false` | MIT OR Apache-2.0 | MD2 |
| `md4` | 0.11.0 | `default-features = false` | MIT OR Apache-2.0 | MD4 |
| `hmac` | 0.13.0 | `default-features = false` | MIT OR Apache-2.0 | every HMAC (`Hmac`, `HmacReset`) |
| `cmac` | 0.8.0 | `default-features = false` | MIT OR Apache-2.0 | AES-CMAC |
| `ghash` | 0.6.0 | `default-features = false` | Apache-2.0 OR MIT | AES-GMAC's GHASH |
| `aes` | 0.9.4 | `default-features = false` | MIT OR Apache-2.0 | AES-CMAC's and AES-GMAC's block cipher |
| `pbkdf2` | 0.13.0 | `default-features = false, features = ["hmac"]` | MIT OR Apache-2.0 | PBKDF2 |
| `hkdf` | 0.13.0 | `default-features = false` | MIT OR Apache-2.0 | HKDF |
| `kbkdf` | 0.1.0-rc.1 | `default-features = false`; dev-dependency only | MIT OR Apache-2.0 | cross-check of the SP 800-108 composition (item 2) |

- The hash crates' defaults enable `alloc` (and `oid`), so every crate is
  taken with `default-features = false`; no `alloc` feature is enabled
  anywhere in the tree (`cargo tree -e features` in the scratch check).
- Transitive crates, all MIT OR Apache-2.0 (or Apache-2.0 OR MIT):
  `block-buffer` 0.12.1, `cfg-if` 1.0.5, `cipher` 0.5.2, `cmov` 0.5.4,
  `cpubits` 0.1.1, `cpufeatures` 0.3.1, `crypto-common` 0.2.2, `ctutils`
  0.4.8, `dbl` 0.5.0, `hybrid-array` 0.4.15, `inout` 0.2.6, `polyval`
  0.7.3, `typenum` 1.20.1, `universal-hash` 0.6.1
  (`target/m9/task-36/s1/crates-licences.txt`).
- Every crate's `rust-version` is at most 1.89; the repository pins 1.97.0.
- `zeroize` features are not enabled and the `zeroize` crate is not added:
  `bcrypt.dll` wipes its object memory itself (D569 item 6, D581 item 5).
  The crates' own stack temporaries (an HMAC key block, a PBKDF2 block)
  are not wiped; this is a recorded limitation, listed as an open question
  for the user.
- `aes` selects AES-NI or its constant-time software backend at run time
  through `cpufeatures` (CPUID only; no system call). That is an internal
  choice, not a guest-visible algorithm (Task 37 instruction 4's rule).

**2. `kbkdf` does not fit `BCryptKeyDerivation`.** `kbkdf`'s
`Kbkdf::derive` returns `Array<u8, K::KeySize>`: the output length, and the
`L` it hashes, are a type parameter fixed at compile time
(`kbkdf-0.1.0-rc.1/src/lib.rs`, lines 155 to 245). `BCryptKeyDerivation`'s
`cbDerivedKey` is a run-time `ULONG`. No set of instantiations covers every
length, so, by the user's own rule (a composition only where no compatible
crate exists), SP800_108_CTR_HMAC is a composition over `hmac` (item 3),
and `kbkdf` is a dev-dependency of `crates/cng` whose outputs for fixed
lengths (16, 20, 32, 48, 64 and 100 bytes, HMAC-SHA1/256/384/512) the host
tests compare with the composition's. The user picked `kbkdf` as a runtime
dependency; the slice 1 report flags this change for the user's
confirmation.

**3. Compositions** (each from its specification, checked by D583's
vectors; every hash and HMAC call goes through the crates of item 1):
- *SP 800-108 KDF in counter mode with HMAC* (NIST SP 800-108r1 §4.1):
  `K(i) = HMAC(K_IN, [i]_32 || Label || 0x00 || Context || [L]_32)` for
  `i = 1..n`, truncated to `L` bits; Windows' exact fixed-data layout
  (whether `L` is appended, its width and units, and what
  `KDF_GENERIC_PARAMETER` replaces) is D582's, **to check (probe, kdf)**.
- *SP 800-56A concatenation KDF* (NIST SP 800-56A Rev. 3 §5.8.2.1 one-step
  KDF with a hash, the same as SP 800-56C Rev. 2 §4.1 option 1):
  `H([counter]_32 || Z || OtherInfo)` for `counter = 1..reps`.
- *TLS 1.0/1.1 PRF* (RFC 2246 §5 and RFC 4346 §5): `P_MD5(S1, label ||
  seed) XOR P_SHA-1(S2, label || seed)`, `S1` and `S2` the secret's halves
  sharing the middle byte when its length is odd, `P_hash` the HMAC chain
  `A(i) = HMAC(secret, A(i-1))`, output `HMAC(secret, A(i) || seed)`.
- *TLS 1.2 PRF* (RFC 5246 §5): `P_<hash>(secret, label || seed)` with the
  hash of `KDF_HASH_ALGORITHM`.
- *CAPI_KDF and `BCryptDeriveKeyCapi`* (Microsoft's "CryptDeriveKey
  function", Remarks, read 2026-11-30): with `H` the `k`-byte hash value,
  the key is the first `n` bytes of `H`, except that, "if the hash is not
  a member of the SHA-2 family and the required key is for either 3DES or
  AES", it is the first `n` bytes of `Hash(B1) || Hash(B2)`, where `B1` is
  64 bytes of 0x36 and `B2` 64 bytes of 0x5C, each with its first `k`
  bytes XORed with `H`. What CNG does instead (the documentation's rule,
  or the expansion whenever `n` exceeds `k`, as `BCryptDeriveKeyCapi`'s
  2 x hash-length limit suggests; the effect of `hTargetAlg` and of
  `BCRYPT_CAPI_AES_FLAG`, "the key therefore must be double expanded") is
  D582's, **to check (probe, capi, kdf)**.
- *AES-GMAC* (NIST SP 800-38D §6.4 and §7.1 with an empty plaintext):
  `H = E_K(0^128)`; `J0 = IV || 0^31 || 1` for a 96-bit IV, otherwise
  `GHASH_H(IV || 0^s || [0]_64 || [len(IV)]_64)`; the tag is
  `GHASH_H(A || 0^v || [len(A)]_64 || [0]_64) XOR E_K(J0)`, through `aes`
  and `ghash`'s `UniversalHash` (`update_padded`, `finalize`), with the
  partial 16-byte block of a streamed input buffered in the hash object.
  `aes-gcm` is not used: it takes the associated data in one call, while
  `BCryptHashData` streams it.
- *HKDF-Expand over `hmac`* (RFC 5869 §2.3), only if Windows accepts a PRK
  shorter than the hash length, which `hkdf::Hkdf::from_prk` refuses
  (**to check (probe, hkdf)**); otherwise HKDF is `hkdf`'s.
- *`BCRYPT_KDF_HASH` and `BCRYPT_KDF_HMAC`* for Task 38 (D579 item 6): one
  digest or one HMAC call over the concatenated inputs.

**4. Crate interfaces used.** `Digest` for the seven hashes; `hmac::Hmac<D>`
for non-reusable and `hmac::HmacReset<D>` for reusable HMAC objects (both
need `D: EagerHash`; MD2 and MD4 satisfy it, scratch build); `cmac::Cmac<
aes::Aes128 | Aes192 | Aes256>` chosen by the key length; `pbkdf2::
pbkdf2_hmac::<D>` (its iteration count is a `u32`: `BCryptDeriveKeyPBKDF2`'s
`ULONGLONG` counts above `u32::MAX` are D582's); `hkdf::Hkdf::<D>`
(`new`, `from_prk`, `expand`). The hash algorithm is chosen at run time by
an enum over the instantiations, never by a generic the guest can name.

**5. The build check** (scratch crate outside the repository, its
`Cargo.toml`, `Cargo.lock` and `src/lib.rs` kept as
`target/m9/task-36/s1/scratch-*`; logs in `target/m9/task-36/s1/`):
- `cargo +1.97.0 build --target x86_64-pc-windows-gnu`, debug and
  `--release`, `#![no_std]`, no `extern crate alloc`, `panic = "abort"`,
  every crate of item 1 (and `kbkdf`) used once behind an exported
  function, as `rlib`, `staticlib` and a `cdylib` linked by
  `x86_64-w64-mingw32-clang` with `-nostdlib`: exit 0
  (`crates-windows-gnu-debug.log`, `crates-windows-gnu-release.log`,
  `crates-windows-gnu-cdylib.log`). The only missing symbol was
  `rust_eh_personality`, which `guest-common` already supplies in
  `global_asm!` (D11).
- No allocator symbol (`__rust_alloc`, `__rust_dealloc`, `__rdl_alloc`,
  `__rust_alloc_error_handler`) in either static library
  (`crates-alloc-symbols.txt`: 0 and 0).
- The host test of the same crate (`cargo +1.97.0 test --release`) passed
  SHA-256("abc") and the GCM specification's test case 1 tag through the
  GMAC composition, and printed the state sizes
  (`crates-host-sizes.log`); the Windows build asserts the same sizes at
  compile time. The sizes, which D581 lays out inside Windows' object
  lengths: SHA1 96, SHA256 104, SHA384 and SHA512 208, MD5 and MD4 88, MD2
  80; `Hmac` over SHA1 128, SHA256 144, SHA384 and SHA512 288, MD5 and MD4
  112, MD2 144; `HmacReset` 160, 184, 368, 368, 136, 136, 208; `Cmac` over
  AES-128 400, AES-192 464, AES-256 528; `aes::Aes256` 480; `GHash` 144;
  every alignment at most 16.

**What this rules out.** A hand-written hash, cipher, GHASH or HMAC; a
crate with its `alloc` feature in `bcrypt.dll`; `concat-kdf` (wrong
`digest` major version); `kbkdf` at run time; `aes-gcm` for GMAC; and any
crate outside this table without a new entry.
