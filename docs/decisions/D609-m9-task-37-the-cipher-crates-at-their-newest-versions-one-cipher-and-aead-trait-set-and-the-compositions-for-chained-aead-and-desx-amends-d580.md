# D609. M9 Task 37: the cipher crates at their newest versions, one cipher and aead trait set, and the compositions for chained AEAD and DESX (amends D580)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D613, D614, D623
- **Superseded by:** —

**Decision.** Task 37's primitives are RustCrypto crates pinned at their
newest published version, release candidates included even where a stable
version exists (the user's rule, D580): `des` 0.9.0, `rc2` 0.9.0, `rc4`
0.2.0, `cbc` 0.2.1, `ecb` 0.2.1, `cfb-mode` 0.9.1, `cfb8` 0.9.1, `ctr`
0.10.1, `cbc-mac` 0.2.0, `chacha20` 0.10.2, `poly1305` 0.9.1, `xts-mode`
0.6.0 and `aes-kw` 0.3.1, with `cipher` 0.5.2 and `aead` 0.6.1 as the trait
crates, all over the `aes` 0.9.4 already in `crates/cng` (D580), each with
`default-features = false` and its `zeroize` feature where it has one
(D586). Every one of them requires `cipher` 0.5 (or `aead` 0.6 over
`crypto-common` 0.2), the versions `crates/cng` already resolves: there is
no trait-version conflict. GCM, CCM and ChaCha20-Poly1305 are short
compositions over `aes`/`chacha20`, `ctr`, `ghash`/`cbc-mac`/`poly1305`,
because Windows' chained calls stream the data in pieces, which the
one-shot `aes-gcm` 0.11.1, `ccm` 0.6.1 and `chacha20poly1305` 0.11.0 cannot
take; those three become host-test dev-dependencies that cross-check the
compositions, as `kbkdf` and `hkdf` do (D580 item 2, D586 item 2). DESX has
no RustCrypto crate and is a composition over `des`. Recorded in slice 1,
before any code; no `Cargo.toml` or `Cargo.lock` change until slice 2.

**Context.**
- crates.io, read 2026-12-01 with a generic client (each crate's
  `max_version`, `max_stable_version` and version list, so a newer release
  candidate would have shown): every version above is the crate's newest
  release and also its newest stable one; none has a newer release
  candidate. Replies in the slice's scratchpad (not durable; the versions
  are recorded here and in `docs/dependencies.md` §2).
- Dependency requirements of those releases: `des`, `rc2`, `rc4`, `ecb`
  `cipher ^0.5`; `cbc`, `cfb-mode`, `cfb8`, `ctr` `^0.5.2`; `xts-mode`
  `^0.5.1`; `chacha20` `cipher ^0.5` (optional), `poly1305`
  `universal-hash ^0.6`; `aes-kw` `aes ^0.9`; `ccm`, `aes-gcm`,
  `chacha20poly1305` `aead ^0.6` and `cipher ^0.5`; `cbc-mac` `cipher` and
  `digest` 0.11. The scratch lockfile resolves `cipher` 0.5.2, `inout`
  0.2.6, `crypto-common` 0.2.2, `hybrid-array` 0.4.15, `polyval` 0.7.3,
  `universal-hash` 0.6.1, `ghash` 0.6.0, `aes` 0.9.4, `zeroize` 1.9.2 and
  `digest` 0.11.3, the same versions as the repository's `Cargo.lock`.
- `docs/dependencies.md` §2 listed `cipher`, `cbc`, `ctr` and `aes-gcm`
  for Task 37 and said Task 37 re-checks its rows when it locks them.

**1. The set, features, licences and use.**

| Crate | Version | Features (all `default-features = false`) | Licence | Use |
|---|---|---|---|---|
| `cipher` | 0.5.2 | `zeroize` | MIT OR Apache-2.0 | block/stream cipher and mode traits |
| `des` | 0.9.0 | `zeroize` | MIT OR Apache-2.0 | DES, 3DES (`TdesEde3`), 3DES_112 (`TdesEde2`), DESX's core |
| `rc2` | 0.9.0 | `zeroize` | MIT OR Apache-2.0 | RC2 (`Rc2::new_with_eff_key_len`, the effective key length in bits) |
| `rc4` | 0.2.0 | `zeroize` | MIT OR Apache-2.0 | RC4 (`KeyInit::new_from_slice`, 1 to 256-byte keys; the state is the 258-byte struct) |
| `cbc` | 0.2.1 | `zeroize` | MIT OR Apache-2.0 | CBC (`InnerIvInit` from a cloned cipher, `IvState` for the IV written back) |
| `ecb` | 0.2.1 | `zeroize` | MIT OR Apache-2.0 | ECB |
| `cfb-mode` | 0.9.1 | `zeroize` | MIT OR Apache-2.0 | full-block CFB |
| `cfb8` | 0.9.1 | `zeroize` | MIT OR Apache-2.0 | 8-bit CFB |
| `ctr` | 0.10.1 | `zeroize` | MIT OR Apache-2.0 | GCM's `Ctr32BE`, CCM's `Ctr128BE` (item 3) |
| `cbc-mac` | 0.2.0 | `zeroize` | MIT OR Apache-2.0 | CCM's CBC-MAC (item 3) |
| `chacha20` | 0.10.2 | `cipher`, `zeroize` | MIT OR Apache-2.0 | ChaCha20 (RFC 8439 96-bit nonce) |
| `poly1305` | 0.9.1 | `zeroize` | Apache-2.0 OR MIT | Poly1305 |
| `xts-mode` | 0.6.0 | none (it has no `zeroize`; `benchmarks`, `openssl_tests` off) | MIT | XTS-AES (`Xts128<Aes128/Aes256>`) |
| `aes-kw` | 0.3.1 | `zeroize` (not the default `oid`) | MIT OR Apache-2.0 | BCRYPT_AES_WRAP_KEY_BLOB, RFC 3394 (`KwAes128/192/256::wrap_key`/`unwrap_key` into caller buffers) |
| `aead` | 0.6.1 | none | MIT OR Apache-2.0 | dev-dependency only, with the three below |
| `aes-gcm` | 0.11.1 | `aes`, `zeroize` | Apache-2.0 OR MIT | dev-dependency only: cross-checks the GCM composition |
| `ccm` | 0.6.1 | none | Apache-2.0 OR MIT | dev-dependency only: cross-checks the CCM composition |
| `chacha20poly1305` | 0.11.0 | `zeroize` | Apache-2.0 OR MIT | dev-dependency only: cross-checks the ChaCha20-Poly1305 composition |

- The AEAD crates' defaults enable `alloc` and `getrandom`, and `cbc`'s and
  `ecb`'s `block-padding`: all off. `cargo tree -e features` of the scratch
  crate shows no `alloc`, `getrandom`, `rand_core` or `std` feature
  (`target/m9/task-37/s1/crates-tree-features.txt`). Windows' padding is
  minwine's own code from the probe's answers (D611 item 3), not the
  `block-padding` crate's.
- Transitive crates, all MIT OR Apache-2.0 (or Apache-2.0 OR MIT):
  `block-buffer`, `cfg-if`, `cmov`, `cpubits`, `cpufeatures`,
  `crypto-common`, `ctutils`, `digest`, `hybrid-array`, `inout`, `polyval`,
  `typenum`, `universal-hash`, `zeroize`
  (`target/m9/task-37/s1/crates-licences.txt`, 34 crates). `xts-mode` is MIT
  only, compatible with the repository's licence.
- Every `rust-version` is at most 1.89 (`aes`); the repository pins 1.97.0.
- `xts-mode` asserts (panics) on a data unit shorter than one block, and
  `rc4`/`rc2`/`des` refuse lengths through `Result`s: `crates/cng` checks
  every length before calling a crate, so no crate assertion is reachable
  from a guest call (a panic would end the process, invariant 6).
- `des`'s weak-key test is a separate call that `KeyInit` does not make;
  whether Windows refuses weak or semi-weak DES keys, or keys with wrong
  parity, is **to check (probe, kgen)**.

**2. Why the AEAD crates do not serve the exports.** `aes-gcm`, `ccm` and
`chacha20poly1305` implement `AeadInOut::encrypt_inout_detached`, which
takes the whole message and AAD in one call. Windows'
`BCRYPT_AUTH_MODE_CHAIN_CALLS_FLAG` splits one message across calls
("If the input to encryption or decryption is scattered across multiple
buffers, then you must chain calls", Learn,
`BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO`), keeping a partial MAC in the
caller's `pbMacContext` between them. So, by the user's rule (a
composition only where no compatible crate exists), the three modes are
compositions (item 3) and the crates check them in host tests. One code
path serves both chained and unchained calls: an unchained call is a chain
of one. If the probe shows that CHACHA20_POLY1305 refuses chained calls
(**to check (probe, chain)**), `chacha20poly1305` can serve it directly;
the entry that applies the run decides, and this question is flagged for
the user, as D580 item 2 flagged `kbkdf`.

**3. Compositions** (each from its specification, checked by D612's
vectors and by the dev-dependency crates; no block cipher, GHASH
multiplication, Poly1305 or CBC-MAC step is hand-written):
- *GCM* (NIST SP 800-38D §7.1, §7.2): `H = E_K(0^128)` through `aes`;
  `J0` from the nonce (`IV || 0^31 || 1` for 96 bits, else
  `GHASH_H(IV || 0^s || [0]_64 || [len(IV)]_64)` through `ghash`); the
  keystream through `ctr::Ctr32BE` from `inc32(J0)`; the tag `GHASH_H(A ||
  C || lengths) XOR E_K(J0)`. GHASH's running value continues across calls
  by feeding the next block XORed with the stored value to a fresh `GHash`
  (GHASH is `Y_i = (Y_{i-1} XOR X_i) * H`), so a 16-byte value is all the
  state a chained call needs besides the counter position, which follows
  from the bytes processed.
- *CCM* (NIST SP 800-38C §6.1, §6.2): `B0` (flags, nonce, message length),
  the encoded AAD and the message through `cbc-mac`'s `CbcMac<Aes*>` (or
  `cbc`'s encryptor with the running value as IV, to continue a chain),
  the counter blocks `A_i` through `ctr::Ctr128BE`, the tag `MSB_Tlen(T)
  XOR S_0`. CCM needs the whole message length in `B0` before the first
  byte: how Windows learns it in a chain (`cbData`, the first call's
  `cbInput`, or a refusal) is **to check (probe, chain)**.
- *ChaCha20-Poly1305* (RFC 8439 §2.8): the one-time key from block 0 of
  `chacha20::ChaCha20`, the data from block 1, `poly1305::Poly1305` over
  `AAD || pad16 || C || pad16 || le64(len(AAD)) || le64(len(C))`.
- *DESX* (Rivest's DES-X as analysed by Kilian and Rogaway, "How to protect
  DES against exhaustive key search", J. Cryptology 14 (2001)): `C = K2
  XOR DES_K(P XOR K1)` through `des::Des`. Which 8 bytes of Windows'
  24-byte key are `K`, `K1` and `K2`, and whether `K2` is the key's own
  bytes or derived from `K` and `K1` (RSA's original DESX derives it), are
  **to check (probe, desx)**; no DESX output is published, so the probe's
  outputs and the composition computed from `des` in the test are the
  check (as CAPI_KDF's, D583 item 3).
- *CFB* by `MessageBlockLength`: 1 selects `cfb8`, the block length
  selects `cfb-mode` (D611 item 5).
- *XTS-AES* through `xts-mode`'s `encrypt_sector`/`decrypt_sector` per data
  unit with the tweak minwine computes from Windows' IV (D611 item 6).

**4. The build check** (scratch crate outside the repository; its
`Cargo.toml`, `Cargo.lock` and `src/lib.rs` kept as
`target/m9/task-37/s1/scratch-*`; logs in `target/m9/task-37/s1/`):
- `cargo +1.97.0 build --target x86_64-pc-windows-gnu`, debug and
  `--release`, `#![no_std]`, no `extern crate alloc`, `panic = "abort"`,
  every crate of item 1 used behind one exported function, as `rlib`,
  `staticlib` and a `cdylib` linked by `x86_64-w64-mingw32-clang` with
  `-nostdlib` and the empty `libgcc.a`/`libgcc_eh.a` `guest-build` supplies
  (D16): exit 0 and 0 (`crates-windows-gnu-debug.log`,
  `crates-windows-gnu-release.log`); the DLL exports
  `DllMainCRTStartup`, `rust_eh_personality` (a stand-in for
  `guest-common`'s, D11) and the test function (`crates-cdylib-imports.txt`).
- No allocator symbol (`__rust_alloc`, `__rust_dealloc`,
  `__rust_realloc`, `__rdl_alloc`, `__rust_alloc_error_handler`) in either
  static library or DLL (`crates-alloc-symbols.txt`: 0 in all four).
- `cargo +1.97.0 test --release --lib` exit 0 (`crates-host-sizes.log`):
  CBC (AES-128/192/256, DES, 3DES, 3DES_112, RC2) round trips with the
  written-back IV equal to the last ciphertext block; ECB, full-block CFB
  and CFB8 round trips; RC2 with a 40-bit effective length; RC4 split
  across two calls equal to one call; XTS-AES-128 over two data units; an
  RFC 3394 wrap and unwrap of a 32-byte key (40 bytes out); DESX's
  composition round trip; and the three compositions of item 3 streamed in
  5-, 7- and whole-message pieces equal to `aes-gcm`, `ccm` and
  `chacha20poly1305` on the same inputs (ciphertext and tag), and a
  tampered GCM tag refused. No expected value was typed: each check
  compares two crate paths or a round trip.
- State sizes (bytes, all alignments at most 16): `Aes128` 352, `Aes192`
  416, `Aes256` 480, `Des` 128, `TdesEde2` 256, `TdesEde3` 384, `Rc2` 128,
  `Rc4` 258, `Xts128<Aes128>` 704, `Xts128<Aes256>` 960, `GHash` 144,
  `Poly1305` 576, `ChaCha20` 128, `Ctr32BE<Aes256>` 528, `CbcMac<Aes256>`
  512, `cbc::Encryptor<Aes256>` 496. D610 item 2 lays them out against
  Windows' `ObjectLength`s (AES 654, GCM 3262, 3DES 558, DES and 3DES_112
  542, DESX 574, RC2 414, RC4 654, XTS-AES 1182, CHACHA20_POLY1305 166).

**Amends D580** (its table and "any crate outside this table without a new
entry"): the crates of item 1 join the set; D580's rules (newest version,
compositions only where no crate fits, nothing hand-written) apply
unchanged, and D586's `zeroize` rule covers the new crates.

**What this rules out.** A hand-written block cipher, mode, GHASH,
Poly1305 or key wrap; a crate with `alloc`, `getrandom` or
`block-padding` enabled in `bcrypt.dll`; an AEAD crate linked into
`bcrypt.dll` while chained calls need the compositions; an unchecked
length reaching a crate assertion; any crate outside D580's and this table
without a new entry.
