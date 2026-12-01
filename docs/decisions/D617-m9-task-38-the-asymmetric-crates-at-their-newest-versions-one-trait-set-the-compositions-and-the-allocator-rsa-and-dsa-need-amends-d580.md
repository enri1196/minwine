# D617. M9 Task 38: the asymmetric crates at their newest versions, one trait set, the compositions, and the allocator RSA and DSA need (amends D580)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D623, D624, D625, D626
- **Superseded by:** —

**Decision.** Task 38's primitives are RustCrypto crates pinned at their
newest published version, release candidates included even where a stable
version exists (the user's rule, D580, D609): `rsa` 0.10.0, `dsa` 0.7.0,
`elliptic-curve` 0.14.3, `ecdsa` 0.17.0, `p256` 0.14.0, `p384` 0.14.0,
`p521` 0.14.0, `k256` 0.14.0, `bp256` 0.14.0, `bp384` 0.14.0, `p224`
0.14.0-rc.15, `p192` 0.14.0-rc.15, `primeorder` 0.14.0 and `primefield`
0.14.0 (for the named curves no per-curve crate covers), `ml-dsa` 0.1.2,
`ml-kem` 0.3.4, `crypto-bigint` 0.7.11, `crypto-primes` 0.7.2,
`signature` 3.0.0, `rand_core` 0.10.1, and `x25519-dalek` 3.0.0 for
curve25519 (no RustCrypto crate offers X25519; `docs/dependencies.md` §2
already selected it for Task 38). They share one trait set with the crates
already in `crates/cng` (`digest` 0.11.3, `crypto-common` 0.2.2,
`hybrid-array` 0.4.15, `sha3` 0.12.0, `shake` 0.1.0, `hmac` 0.13.0,
`zeroize` 1.9.2): no trait-version conflict. `sha2` moves from 0.11.2,
which crates.io now lists as yanked, to 0.11.3. RSA and DSA need `alloc`
(item 4): **the allocator for `bcrypt.dll` is open for the user**, with a
recommendation. Recorded in slice 1, before any code; no `Cargo.toml` or
`Cargo.lock` change until slice 2.

**Context.**
- crates.io, read 2026-12-01 with a generic client (`curl -s -A
  'minwine-build'`; each crate's `max_version`, `max_stable_version` and
  version list, so a newer release candidate would have shown; replies
  kept in `target/m9/task-38/s1/cratesio/`). Every version above is the
  crate's newest release; `p192` and `p224` have no 0.14 stable (their
  newest stable, 0.13.x, uses the older trait set), so their release
  candidates are taken, as the rule says. `num-bigint-dig` is not needed:
  `rsa` 0.10 moved to `crypto-bigint`'s `BoxedUint`.
- `sha2` 0.11.2 (the repository's pin since D580) is yanked on crates.io
  (no yank message; 0.11.3 published 2026-11-30). The existing lockfiles
  keep resolving it, but a fresh resolution refuses it; the scratch crate
  had to take 0.11.3.
- D238 chose the RustCrypto family; D580 and D609 fixed Task 36's and 37's
  sets and said Task 38 re-checks its rows in its own entry.

**1. The set, features, licences and use** (all `default-features =
false`).

| Crate | Version | Features | Licence | Use |
|---|---|---|---|---|
| `rsa` | 0.10.0 | `pkcs1v15`, `hazmat` | MIT OR Apache-2.0 | RSA keys (`PrivateKey::new_unchecked` for 512-bit keys, `PublicKey::new_with_size_limits` for 512 to 16384), PKCS#1 v1.5 (`Pkcs1v15Sign::new_unprefixed` for a NULL `pszAlgId`), PSS with a salt length, OAEP with a label, raw RSA (`hazmat::rsa_encrypt`/`rsa_decrypt_and_check`) |
| `dsa` | 0.7.0 | `hazmat` | Apache-2.0 OR MIT | DSA sign/verify (`Components::from_components_unchecked` for Windows' 512 to 1024-bit FIPS 186-2 sizes the checked constructor refuses) |
| `crypto-primes` | 0.7.2 | none | Apache-2.0 OR MIT | RSA prime generation; Miller-Rabin and Lucas tests for the FIPS 186 DSA parameter composition (item 3) |
| `crypto-bigint` | 0.7.11 | `zeroize`, `rand_core` | Apache-2.0 OR MIT | `FixedMontyForm` constant-time modular exponentiation for finite-field DH (item 3); `BoxedUint` under `rsa`/`dsa` |
| `elliptic-curve` | 0.14.3 | `arithmetic`, `ecdh`, `sec1` | Apache-2.0 OR MIT | the ECDH primitive (`ecdh::diffie_hellman`, x-coordinate), SEC1 point decoding with on-curve checks |
| `ecdsa` | 0.17.0 | `algorithm`, `digest` | Apache-2.0 OR MIT | ECDSA (`SignPrimitive`/prehash signer; `Signature::to_bytes` is r‖s, fixed width, big-endian: Windows' encoding, not DER) |
| `p256`, `p384`, `p521` | 0.14.0 | `arithmetic`, `ecdsa`, `ecdh` | Apache-2.0 OR MIT | the three named curves |
| `k256` | 0.14.0 | `arithmetic`, `ecdsa`, `ecdh` | Apache-2.0 OR MIT | `secP256k1` |
| `bp256`, `bp384` | 0.14.0 | `arithmetic` | Apache-2.0 OR MIT | `brainpoolP256r1/t1`, `brainpoolP384r1/t1` |
| `p224`, `p192` | 0.14.0-rc.15 | `arithmetic` (`p224`: `ecdsa`, `ecdh`) | Apache-2.0 OR MIT | `nistP224`/`secP224r1`/`wtls12`, `nistP192`/`secP192r1`/`x962P192v1` |
| `primeorder`, `primefield` | 0.14.0 | none | Apache-2.0 OR MIT | the generic short-Weierstrass arithmetic and Montgomery field macros (`monty_field_params!`, `PrimeCurveParams`) the per-curve crates are built from, for the named curves of item 3 |
| `ml-dsa` | 0.1.2 | `zeroize`, `rand_core` | Apache-2.0 OR MIT | ML-DSA-44/65/87 (`SigningKey::from_seed`, `ExpandedSigningKey::from_expanded`, `sign_internal` for HashML-DSA's M′, `sign_mu_*`/`verify_mu` for external mu, `sign_deterministic`/`sign_randomized`) |
| `ml-kem` | 0.3.4 | `zeroize` | Apache-2.0 OR MIT | ML-KEM-512/768/1024 (`DecapsulationKey::from_seed`/`from_expanded`, `EncapsulationKey::new` with FIPS 203's modulus check, implicit rejection) |
| `signature` | 3.0.0 | `digest`, `rand_core` | Apache-2.0 OR MIT | signer/verifier traits |
| `rand_core` | 0.10.1 | none | MIT OR Apache-2.0 | the RNG traits Task 35's `BCryptGenRandom` source implements for key generation |
| `x25519-dalek` | 3.0.0 | `zeroize`, `static_secrets` | BSD-3-Clause | curve25519 ECDH and Composite-ML-KEM `768-X25519` (with `curve25519-dalek` 5.1.0, BSD-3-Clause) |

- Transitive crates (`target/m9/task-38/s1/crates-licences.txt`, 64 in
  the alloc build): MIT OR Apache-2.0 or Apache-2.0 OR MIT, plus
  BSD-3-Clause for `subtle` (already in the tree), `curve25519-dalek` and
  `x25519-dalek`, and `unicode-ident` ((MIT OR Apache-2.0) AND
  Unicode-3.0, a build-time proc-macro dependency of
  `curve25519-dalek-derive`). All permissive.
- Every `rust-version` is at most 1.87; the repository pins 1.97.0.
- `p192` 0.14.0-rc.15 has no digest binding, so its ECDSA signer needs the
  `ecdsa` hazmat path with an explicit nonce; checked by agreement only in
  the scratch build (item 5).
- Not used: `pkcs1`, `pkcs8`, `spki`, `der` features (Windows blobs are
  raw big-endian integers, D618), `getrandom` (entropy comes from Task 35's
  provider, D579), `ed25519-dalek` (no EdDSA in the 26100 matrix).

**2. Why these crates fit Windows' rules.** Windows' raw ECDSA encoding is
r‖s at the curve's byte width (to be confirmed by `eccsign`); `ecdsa`'s
`Signature::to_bytes` is exactly that. RSA PKCS#1 v1.5 with a NULL
`pszAlgId` signs the bare input (no DigestInfo), which `rsa`'s
`new_unprefixed` does. Windows accepts any hash length for ECDSA (probed
by `eccsign`'s lengths list): the `ecdsa` prehash signer truncates per
FIPS 186 the same way. Every length, salt, label, modulus size and
exponent is checked in `crates/cng` before a crate call, so no crate
assertion or panic is reachable from a guest call (invariant 6).

**3. Compositions** (each from its specification and checked against
published vectors, D621 item 4; no primitive arithmetic is hand-written):
- *Finite-field DH*: `y = g^x mod p` and `z = y_peer^x mod p` through
  `crypto-bigint`'s constant-time `FixedMontyForm::pow` at the 4096-bit
  width (`U4096`, 2064-byte state; any odd modulus up to 4096 bits), with
  SP 800-56A Rev. 3 §5.6.2.3 public-key range checks (`1 < y < p - 1`)
  and the full check `y^q = 1` when Windows' parameters carry no `q`
  (**to check (probe, dhblob)** which checks Windows makes). DH has no
  RustCrypto crate; modular exponentiation is the primitive and it is
  crypto-bigint's, so this is a composition, not a blocker. Default
  groups Windows uses without `DHParameters` (**to check (probe,
  slowgen)**) are typed from their documents (RFC 2409, RFC 3526, RFC
  7919) once the run shows which.
- *DSA parameters*: FIPS 186-2 Appendix 2 (SHA-1 seeded generation of
  `p`, `q` with `Seed` and `Count`, as `BCRYPT_DSA_KEY_BLOB` carries them)
  and FIPS 186-3 §A.1.1.2 (SHA-256 for V2) over `sha1`/`sha2` and
  `crypto-primes`' primality tests; whether Windows validates `Seed` and
  `Count` at import is **to check (probe, dsablob)**. Signing and
  verification are `dsa`'s.
- *Named curves without their own crate* (secP160k1/r1/r2, secP192k1,
  secP224k1, brainpoolP160/192/224/320/512 r1 and t1, x962P192v2/v3,
  x962P239v1/v2/v3, wtls7, wtls9, ec192wapi, and the NUMS curves if
  Windows treats them as short Weierstrass): curve constants typed from
  their documents (SEC 2 v2, RFC 5639, ANSI X9.62 Annex J as reproduced in
  RFC 3279/SEC 2, the WTLS specification, the NUMS draft) into
  `primefield`'s field macros and `primeorder::PrimeCurveParams`, as
  `bp256` itself is built. Which of the 45 names Windows makes keys on,
  and each curve's type and parameters, are **to check (probe,
  eccblob)**; a twisted-Edwards curve (curve type 2) would need
  `curve25519-dalek`-style arithmetic RustCrypto does not offer at 0.14
  for those curves: that is reported as a blocker if the run shows one.
- *Composite-ML-DSA and Composite-ML-KEM*: the LAMPS drafts' constructions
  (D616 item 1) over `ml-dsa`/`ml-kem`, `ecdsa` on `p256`/`p384`,
  `elliptic-curve` ECDH, `x25519-dalek`, and `sha2`/`sha3`/`shake` for the
  pre-hash and the KEM combiner, the draft revision taken from the run.
- *HashML-DSA* (FIPS 204 Algorithm 4: M′ = 1 ‖ |ctx| ‖ ctx ‖ OID(PH) ‖
  PH(M)) through `ml-dsa`'s `sign_internal`/`verify_internal`, the OIDs
  from FIPS 204 §5.4 and the CSOR registry.
- *RSA and DSA blob conversion*: big-endian byte strings to and from
  `BoxedUint` (`from_be_slice`), CRT values recomputed or checked per D618.

**4. `alloc`: what RSA and DSA need, and the open question.** `rsa` 0.10.0
depends on `crypto-bigint` with `alloc` (its `BoxedUint` limbs live on the
heap), `signature` with `alloc` and `zeroize` with `alloc`, unconditionally;
`dsa` 0.7.0 likewise (and `der` with `alloc`). No feature removes it. D580
says `bcrypt.dll` "links `no_std` without an allocator" and D609 rules out
"a crate with `alloc` ... enabled in `bcrypt.dll`"; no guest DLL defines a
Rust `#[global_allocator]` today (a search of `guest-dlls/` finds none).
The alternatives:
- (a) **Recommended**: a `#[global_allocator]` in `bcrypt.dll` over
  ntdll's `RtlAllocateHeap`/`RtlFreeHeap` on the process heap, which
  `bcrypt.dll` already imports and uses for its objects (D569 item 1), with
  `dealloc` wiping each block before freeing it (so every big integer of a
  private key is zeroized, the D586 sensitive-data rule), alignment above
  16 refused (`RtlAllocateHeap` is 16-aligned on x64; whether any crate of
  the set asks for more is checked in slice 2, and a refusal fails fast
  rather than misaligning), an allocation failure answered as `STATUS_NO_MEMORY`
  where the API allows (Rust's default `alloc` error handler aborts the
  process, so the crate calls are sized and pre-checked, and allocation
  failure inside a crate is the one remaining process-ending path,
  recorded). It changes D580's and D609's rules and must be recorded as a
  new entry amending them once the user agrees. The scratch build (item 5)
  proves it links: the DLL imports only `RtlAllocateHeap`/`RtlFreeHeap`
  besides the runtime symbols `guest-common` supplies, and needs
  `guest-common`'s `_Unwind_Resume` stub (D11), which `liballoc`
  references because it is precompiled with unwinding.
- (b) RSA and DSA as compositions over fixed-width `crypto-bigint`
  (`Uint<256>` for RSA 16384) without `alloc`: this re-implements RSA
  padding, CRT, blinding and DSA, i.e. hand-written cryptography D580 rules
  out. Not recommended.
- (c) RSA and DSA declared blocked: drops advertised algorithms. Not
  recommended.
`ml-dsa` keeps its keys inline without `alloc` (41 to 105 KB per signing
key, `module_lattice::MaybeBox`), which the guest stack can hold only
briefly; with (a), `ml-dsa`'s `alloc` feature boxes them, so (a) also
serves ML-DSA. **Until the user decides, slice 2 starts with the
allocator-free algorithms** (ECC, DH, ML-DSA with its keys in the key
object, ML-KEM) and leaves RSA and DSA `STATUS_NOT_IMPLEMENTED`.

**5. The build check** (scratch crate outside the repository; its
`Cargo.toml`, `Cargo.lock` and `src/lib.rs` kept as
`target/m9/task-38/s1/scratch-*`; logs beside them):
- Default build (every crate of item 1 but `rsa`, `dsa`, `crypto-primes`):
  `cargo +1.97.0 build --target x86_64-pc-windows-gnu`, debug and
  `--release`, `#![no_std]`, no `extern crate alloc`, `panic = "abort"`,
  as `rlib`, `staticlib` and a `cdylib` linked by `x86_64-w64-mingw32-clang`
  with `-nostdlib` and the empty `libgcc.a`/`libgcc_eh.a` (D16): exit 0
  and 0; 0 allocator symbols in both static libraries and both DLLs
  (`crates-alloc-symbols.txt`); `cargo tree -e features` shows no
  `alloc`, `std`, `getrandom`, `pem`, `pkcs8` or `serde` feature
  (`crates-tree-features.txt`). The release DLL's `.text` is 1.5 MB
  (`crates-cdylib-imports-noalloc.txt`): every curve, ML-DSA and ML-KEM
  linked behind one function; `bcrypt.dll` grows accordingly.
- `alloc-set` build (adds `rsa`, `dsa`, `crypto-primes` and the allocator
  of item 4 (a)): debug and release exit 0; the DLL imports
  `RtlAllocateHeap` and `RtlFreeHeap` from `ntdll.dll` and the memory
  functions `guest-common` defines (`crates-cdylib-imports-alloc.txt`);
  `.text` 2.1 MB.
- `cargo +1.97.0 test --release --lib --features alloc-set` exit 0
  (`crates-host-sizes.log`): ECDSA P-256/P-384/P-521 prehash sign and
  verify with r‖s of 64/96/132 bytes and a SHA-256 hash under a P-521 key;
  ECDSA on secp256k1 and P-224; ECDH agreement on P-256, P-521,
  brainpoolP256r1, P-192 and X25519; ML-DSA-44/65/87 from a seed, with a
  context, the seed and expanded forms signing alike, a wrong context
  refused; ML-KEM-512/768/1024 deterministic encapsulation equal to
  decapsulation; `FixedMontyForm` exponentiation commuting at 4096 bits;
  RSA 512 (unchecked) and 1024 PKCS#1 v1.5 with and without DigestInfo,
  PSS with a 32-byte salt, OAEP with a label, PKCS#1 encryption; DSA
  1024/160. No expected value is typed: every check is a round trip or two
  parties agreeing, with a deterministic test RNG (D579: deterministic keys
  belong to tests).
- State sizes (bytes): `p256::ecdsa::SigningKey` 104, `VerifyingKey` 72;
  P-384 152/104; P-521 224/152; `k256` 120; `x25519` secret 32;
  `ml_dsa::SigningKey` 41120 (44), 65696 (65), 104608 (87),
  `VerifyingKey` 24672 (44) and 73824 (87), `Signature<87>` 9280;
  `ml_kem::DecapsulationKey` 2178/3202/4226, `EncapsulationKey1024` 2112;
  `U4096` 512, `FixedMontyForm<64>` 2064; `rsa::PrivateKey` 264 and
  `dsa::SigningKey` 88 (handles; limbs on the heap). Windows reports no
  `ObjectLength` for any asymmetric algorithm (D616 context), so these
  sizes size minwine's provider-allocated key objects (D618 item 7), not a
  caller contract.

**Amends D580** (its table, "any crate outside this table without a new
entry", and `sha2`'s pin): the crates of item 1 join the set, and `sha2`
moves to 0.11.3 because 0.11.2 is yanked. D580's "without an allocator"
and D609's `alloc` exclusion stay in force until the user decides item 4.

**What this rules out.** Hand-written RSA, DSA, ECC point or lattice
arithmetic; DER/PKCS encodings in place of Windows' raw blobs; a crate's
own RNG (`getrandom`) for keys; an unchecked length reaching a crate; an
allocator in `bcrypt.dll` before the user's decision.
