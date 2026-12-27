# D576. M9 Task 35: the cng crate's tables built from the matrix; curves, handles and random-generation details; the FIPS seed (amends D571, D574)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D577, D588, D589, D624, D1422
- **Superseded by:** —

**Decision.** `crates/cng` builds its algorithm, provider and property
tables from `docs/m9-cng-matrix.tsv` at compile time, and its rules are code
that host tests check record by record against the same file. `bcrypt.dll`
answers the points D569 to D575 leave to this slice as below: the curves it
lets a program set, what a pseudo-handle's `ProviderHandle` is, the order of
argument checks no run fixed, how `BCryptGenRandom` splits a request larger
than the device serves, and the prefix seed that carries the FIPS policy.
Recorded in slice 3, before the code it governs.

**1. Tables from the matrix** (D574 item 3's "the next slice's
`crates/cng` writes its Rust tables from it").
- `crates/cng/build.rs` reads the matrix when the crate is built and writes
  into `OUT_DIR` the 39 algorithms (name, class, flags, in
  `BCryptEnumAlgorithms(0)` order), the provider name, every `prop` record of
  the `alg` and `hmac` variants (property, size and value) and every
  `prop-status` record. No generated file is checked in, so the matrix stays
  the only copy and there is nothing to keep fresh; a malformed record stops
  the build.
- The rules are code: the operation masks, the provider and open checks,
  the pseudo-handle map, the settable properties and the values a setting
  changes, and `BCRYPT_HASH_REUSABLE_FLAG` as a modifier (a reusable open
  answers the plain or HMAC values with `IsReusableHash` 1; the three
  `reusable` records are checked, not tabled). Host tests read the matrix
  with `include_str!` and compare every `alg`, `enum`, `enum-case`,
  `provider`, `provider-case`, `open`, `open-case`, `pseudo`, `prop`,
  `prop-status`, `prop-case` and `setprop` record with the crate's answers;
  each property value is encoded as `bcrypt.dll` writes it and decoded back
  the way `m9_bcrypt_probe` prints it. A further test regenerates the matrix
  from run r2 with `docs/m9-cng-matrix.awk` and requires it unchanged.
- Two inputs are not in the matrix. The pseudo-handle map (value to
  algorithm, HMAC and chaining mode) comes from the handle names in the
  SDK's `bcrypt.h` (`BCRYPT_AES_GCM_ALG_HANDLE` 0x1E1 and so on, the
  header D570 item 2 names); the tests check each against the `pseudo`
  record's name and object length. `ECCParameters` for nistP256, nistP384
  and nistP521 is the FIPS 186-4 curve's prime, a, b, generator and order
  after a `BCRYPT_ECC_PARAMETER_HEADER` (version 1, prime short Weierstrass,
  no generation algorithm, a one-byte cofactor 1, no seed); the three blobs
  have the length and the FNV-1a hash the matrix records (221, 317 and 425
  bytes), which the tests check.
- `HashOIDList` of MD5 has three entries, the third outside the buffer in
  both runs; minwine writes it with length 0 and a NULL pointer.
- r2 honours 58 pseudo-handle values (0x1 to 0x391 in steps of 0x10, the
  matrix's `pseudo` records with `name-st=0x0`); D574 item 6's "57 values"
  miscounts the same list.

**2. Curves** (D570 item 6, `setprop curve-*`). `BCryptSetProperty
(ECCCurveName)` on the generic `ECDH` and `ECDSA` takes a NUL-terminated
name within `cbInput` (else `STATUS_INVALID_PARAMETER`, `curve-no-nul-*`),
compared case-insensitively, and keeps the caller's spelling for reading
back (`NISTP256`). The six curves the run set are accepted with the key
lengths it shows: nistP256, nistP384, nistP521, secP256k1,
brainpoolP256r1, and curve25519 on `ECDH` only (`ECDSA`:
`STATUS_NOT_SUPPORTED`). `ECCParameters` after curve25519, secP256k1 or
brainpoolP256r1 is `STATUS_NOT_IMPLEMENTED`, size query included: the run
gave only its size (221), and the bytes are not invented. The other 39
names of `ECCCurveNameList` are `STATUS_NOT_IMPLEMENTED` until the task that
owns elliptic curves (Task 38) adds them with their parameters; a name
outside the list is `STATUS_INVALID_PARAMETER`; a fixed-curve algorithm
answers every curve `STATUS_NOT_SUPPORTED` first. These are recorded
differences, kept out of the guest fixture.

**3. Rules taken from single observations, and orders no run fixed.**
- `ChainingMode` is compared as a NUL-terminated string read unit by unit
  until no mode can still match, whatever `cbInput` says (the run accepts a
  name without its NUL, with 2 extra bytes, an odd size and a size of 0,
  `setprop size-AES`). The modes are CBC, ECB, CFB, CCM, GCM and N/A; a
  cipher whose default is N/A (RC4, XTS-AES) takes only N/A, the others
  CBC, ECB and CFB, and those with a 16-byte block (AES) also CCM and GCM;
  another known mode is `STATUS_NOT_SUPPORTED`, anything else
  `STATUS_INVALID_PARAMETER`. CCM answers `AuthTagLength` 4 to 16 step 2,
  GCM 12 to 16 step 1 and `ObjectLength` 3262 (`setprop mode-AES-*`).
- `MessageBlockLength` takes exactly 4 bytes holding 1 or the block length
  (observed after CFB; minwine takes it in any mode); `EffectiveKeyLength`
  4 bytes from 16 to 1024 (observed: 16, 40, 56, 128, 129 and 1024 taken, 0
  and 8 refused). `ChainingMode` on an algorithm that is not a cipher is
  `STATUS_INVALID_HANDLE` (observed on SHA256; taken for every other
  class); any other property that cannot be set is `STATUS_NOT_SUPPORTED`.
- Opening with `BCRYPT_ALG_HANDLE_HMAC_FLAG` or 0x40 on a cipher, and 0x40
  on a hash, answers as a plain open; `BCRYPT_ALG_HANDLE_HMAC_FLAG |
  BCRYPT_HASH_REUSABLE_FLAG` answers the HMAC values with `IsReusableHash` 1.
- Where several arguments are wrong at once and no run says which wins:
  open checks the output pointer and the name pointer, the name, the
  provider, then the flags; get and set property check the handle, then the
  flags and NULL pointers, then the name; `BCryptGenRandom` checks the flag
  bits, the handle, then the buffer.

**4. Handles** (D569 items 2 and 3, D574 items 6 and 7).
- The tags are minwine's: algorithm, and for Tasks 36 to 38 hash, key and
  secret, plus a provider tag. An algorithm object is 32 bytes of the process
  heap: the tag, the table index, the open flags, the chaining mode, the
  message block length, the effective key length and the curve, each its own
  aligned word (D569 item 7).
- A pseudo-handle's `ProviderHandle` is the address of one static provider
  object in `bcrypt.dll` (D574 item 6 left the value to this slice): nonzero
  and not the pseudo-handle, as Windows answers; given to a function that
  takes an algorithm handle it is `STATUS_INVALID_HANDLE`, since its tag is
  not an algorithm's. What Windows' provider handle accepts was not probed.
- `BCryptCloseAlgorithmProvider` ignores `dwFlags` (only 1 was observed,
  and succeeds).

**5. Random generation** (amends D571 item 6 and D574 item 8's "one device
request per call"). The device serves at most 64 MiB per request (D575 item
5, `STATUS_INSUFFICIENT_RESOURCES` above), while Windows fills up to 4 GiB
in one call (`rng-edge-0xffffffff`). `BCryptGenRandom` therefore sends one
`IOCTL_KSEC_RNG` request per 64 MiB of the buffer, in order; a buffer of at
most 64 MiB, every buffer python and the targets ask for, stays one request.
The first failing request ends the call: `STATUS_ACCESS_VIOLATION` is raised
with `RtlRaiseStatus` (D574 item 8), any other status is returned. Failing
to open `\Device\CNG` returns the open's status.

**6. The FIPS seed** (D572 item 3, D574 item 9). Seed level 7 adds
`SYSTEM\ControlSet001\Control\Lsa\FipsAlgorithmPolicy` with `Enabled`
REG_DWORD 0 (reached through the `CurrentControlSet` link). A prefix made
before it gains the key the next time it is opened, as every seed level
does (D304 "Seeds": entries newer than the store's level are added where
missing, never overwritten); no new rule is needed. When the value is
nonzero, minwine writes 1 (Windows' nonzero value is D574's open point).

**What this rules out.** A second hand-kept copy of the matrix; curve
parameters, Windows provider objects or byte values the runs did not show;
a guest generator or buffered random bytes for large requests.
