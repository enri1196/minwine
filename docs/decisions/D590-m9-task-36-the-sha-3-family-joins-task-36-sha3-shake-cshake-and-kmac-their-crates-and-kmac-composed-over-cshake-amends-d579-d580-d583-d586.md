# D590. M9 Task 36: the SHA-3 family joins Task 36: SHA3, SHAKE, CSHAKE and KMAC, their crates, and KMAC composed over cSHAKE (amends D579, D580, D583, D586)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Task 36's hash-interface algorithms grow from D579 item 3's
nine to the eighteen of build 26100's matrix (D587 item 3, D588 item 1,
D589): SHA3-256, SHA3-384 and SHA3-512 (with their HMAC opens), the XOFs
SHAKE128 and SHAKE256, CSHAKE128 and CSHAKE256, and KMAC128 and KMAC256.
Each gets the eleven exports (D579 item 1), the hash-handle property
answers (D579 item 4) and its pseudo-handles (0x3B1 to 0x461, D589 item
7). Their primitives are RustCrypto crates at their newest versions
(D580's rule): `sha3` 0.12.0 for SHA3-*, `shake` 0.1.0 for SHAKE*,
`cshake` 0.2.1 for CSHAKE*, and `hmac` 0.13.0's `SimpleHmacReset` for
HMAC-SHA3. No RustCrypto crate offers KMAC, so KMAC (NIST SP 800-185
§4.3) is a composition over `cshake`: only SP 800-185's encodings are
written, never Keccak, the sponge or cSHAKE's own encoding of N and S.
Recorded in slice 2a (the D587 re-base), before any code for them;
their behaviour, which build 26100's matrix only partly shows, is D591's
and settled by the probe run it describes.

**Context.**
- D587 item 3: an algorithm 26100 advertises is not dropped for want of a
  primitive; a missing one is an explicit blocker of its task. None is
  missing.
- crates.io, read 2026-11-30 with a generic client (each crate's
  `max_version` and its version list, so a newer release candidate would
  show; replies in `target/m9/task-36/s2a/crates-io/`, not durable):
  `sha3` 0.12.0 (2026-05-15; newest and newest stable, no later
  pre-release), `shake` 0.1.0 and `cshake` 0.2.1 (the same day, from
  RustCrypto/XOFs; `sha3` 0.12 no longer carries SHAKE or cSHAKE),
  `keccak` 0.2.2, `sponge-cursor` 0.1.0. No crate named `kmac` exists. The
  KMAC crates the search finds (`tc_kmac`, `sha3-kmac`, `libcrux-kmac`,
  `oxicrypt-xof` and others) are outside RustCrypto and do not share
  `digest` 0.11's traits with the set; D580's rule (a composition over the
  chosen crates where no compatible crate exists) applies.
- `cshake`'s `CShake::new_with_function_name(N, S)` takes any N and S as
  bytes and encodes them as SP 800-185 §3.3 says (`bytepad(encode_string(N)
  || encode_string(S), rate)`); with both empty it is SHAKE (FIPS 202
  §6.2), as SP 800-185 defines.

**1. The crates** (all `default-features = false, features = ["zeroize"]`,
D586's rule; dependencies of `crates/cng`, linked `no_std` without an
allocator by `bcrypt.dll`):

| Crate | Version | Licence | Use (Task 36) |
|---|---|---|---|
| `sha3` | 0.12.0 | MIT OR Apache-2.0 | SHA3-256, SHA3-384, SHA3-512 (`Sha3_256`, `Sha3_384`, `Sha3_512`) |
| `shake` | 0.1.0 | MIT OR Apache-2.0 | SHAKE128, SHAKE256 (`Shake128`, `Shake256` and their readers) |
| `cshake` | 0.2.1 | MIT OR Apache-2.0 | CSHAKE128, CSHAKE256, and the cSHAKE under KMAC128 and KMAC256 |

- Transitive crates new to the set: `keccak` 0.2.2 (Apache-2.0 OR MIT;
  Keccak-f[1600]; its `cpufeatures` dependency is for aarch64 only, none
  on x86-64) and `sponge-cursor` 0.1.0 (MIT OR Apache-2.0). The others
  (`digest`, `crypto-common`, `hybrid-array`, `block-buffer`, `typenum`,
  `ctutils`, `cmov`, `cfg-if`, `zeroize`) are D580's and D586's. Every
  `rust-version` is at most 1.87; the repository pins 1.97.0.
- The defaults enable `alloc` (and `oid` for `sha3`), hence
  `default-features = false`; the `zeroize` features wipe the sponge state
  and cursor on drop.
- *HMAC-SHA3.* `sha3` 0.12's hashers are not block-level cores, so
  `hmac::Hmac` and `HmacReset` (which need `EagerHash`) do not apply;
  `hmac::SimpleHmacReset<Sha3_*>` (any `Digest + BlockSizeUser`) does,
  and it is the `hmac` crate's own construction. D586 item 3's "one HMAC
  state type" therefore reads: `HmacReset<D>` for the seven earlier
  hashes, `SimpleHmacReset<D>` for SHA3-*.
- They join `crates/cng`'s manifest and both lockfiles in the slice that
  first uses them, after the run D591 describes is applied; this entry
  changes no manifest.

**2. KMAC** (NIST SP 800-185 §4.3; the composition):
`KMAC[128|256](K, X, L, S) = cSHAKE[128|256](bytepad(encode_string(K),
rate) || X || right_encode(L), L, "KMAC", S)`, with rate 168 or 136 bytes;
KMACXOF uses `right_encode(0)`. The code writes `left_encode`,
`right_encode`, `encode_string` and `bytepad` (§2.3) and feeds the
`CShake` hasher created with N = "KMAC"; everything else is the crate's.
How Windows chooses `L` for a given `cbOutput`, and when it uses KMACXOF,
is D591 item 2's.

**3. The build check** (scratch crate outside the repository's
workspace, `target/m9/task-36/s2a/scratch/`; its `Cargo.toml`,
`Cargo.lock` and `src/lib.rs` copied as `scratch-*`; logs in
`target/m9/task-36/s2a/`):
- `cargo +1.97.0 build --target x86_64-pc-windows-gnu`, debug and
  `--release`, `#![no_std]`, no `extern crate alloc`, `panic = "abort"`,
  each crate used behind an exported function, as `rlib` and `staticlib`:
  exit 0, no warning (`scratch-windows-gnu-debug.log`,
  `-release.log`). As a `cdylib` linked by the default linker, the only
  undefined symbol is `rust_eh_personality` (`scratch-windows-gnu-cdylib.log`),
  which `guest-common` supplies (D11), as in D580 item 5.
- No allocator symbol in either static library
  (`scratch-alloc-symbols.txt`: 0 and 0); no `alloc` feature in the
  resolved tree (`scratch-alloc-features.txt` empty, `scratch-tree.txt`);
  licences and `rust-version`s in `scratch-licences.txt`.
- Host tests (`cargo +1.97.0 test --release --lib`, exit 0,
  `scratch-host-test.log`): the KMAC composition reproduces NIST's
  `KMAC_samples.pdf` samples 1 to 6, `cshake` reproduces
  `cSHAKE_samples.pdf` samples 1 to 4, and `SimpleHmacReset<Sha3_256>`
  reproduces `HMAC_SHA3-256.pdf` sample 1; the expected values are read
  from the documents' text (NIST CSRC "Examples with Intermediate
  Values", retrieved 2026-11-30; `target/m9/task-36/s2a/nist/`, not
  durable), never typed.
- State sizes on x86-64 (`scratch-host-test.log`): `Sha3_256`, `Sha3_384`,
  `Sha3_512`, `Shake128`, `Shake256`, `CShake128`, `CShake256` and every
  reader 208 bytes; `SimpleHmacReset` over SHA3-256 480, SHA3-384 416,
  SHA3-512 352. D591 item 5 lays them out.

**4. Vectors** (amends D583 item 3; copied into the host tests from the
documents named, each test naming its document and case):
- SHA3-256/384/512: FIPS 202's examples as NIST publishes them
  (`SHA3-*_Msg0`, `SHA3-*_Msg1600`: the empty message and 200 bytes of
  0xA3) and records of NIST CAVP's SHA-3 byte-oriented
  `SHA3_*ShortMsg.rsp` / `LongMsg.rsp`.
- SHAKE128/256: `SHAKE*_Msg0` and `SHAKE*_Msg1600` (4096-bit outputs) and
  CAVP's `SHAKE*ShortMsg.rsp` / `VariableOut.rsp`.
- CSHAKE128/256: `cSHAKE_samples.pdf` samples 1 to 4 (N empty, S "Email
  Signature").
- KMAC128/256: `KMAC_samples.pdf` samples 1 to 6 (key 0x40 to 0x5F, S
  empty or "My Tagged Application").
- HMAC-SHA3-*: NIST's `HMAC_SHA3-224/256/384/512.pdf` examples (keys of
  the digest length, the block length and both; sample 4's truncated
  tag).
- Windows' outputs for the same inputs (D591's probe families) are checks
  too, read from the filed stdout (D583 item 2).

**What this rules out.** Dropping any of the nine (D587 item 3); a
hand-written Keccak permutation, sponge or cSHAKE encoding; a KMAC crate
outside RustCrypto; `sha3` 0.10 or 0.11 (older than the newest); a crate
taken with `alloc` or without `zeroize`; adding the crates to a manifest
before the code that uses them.
