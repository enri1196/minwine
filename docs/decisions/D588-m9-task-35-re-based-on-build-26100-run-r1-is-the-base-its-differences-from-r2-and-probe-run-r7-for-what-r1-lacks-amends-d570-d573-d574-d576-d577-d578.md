# D588. M9 Task 35 re-based on build 26100: run r1 is the base, its differences from r2, and probe run r7 for what r1 lacks (amends D570, D573, D574, D576, D577, D578)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D589
- **Superseded by:** —

**Decision.** Task 35 applies D587 item 3: native probe run r1 (GitHub run
46387874448, `windows-2025`, Windows Server 2025 Datacenter 10.0.26100.33828,
D574 "The runs") replaces r2 (`windows-2022`, build 20348) as the evidence
base for `bcrypt.dll`'s algorithm, provider and property matrix, with
nothing dropped. Every way r1 differs from r2 that changes minwine is listed
below, with the probe's line names (`<key>` is the line `observe <key> ...`
of `docs/m9-evidence/task35-bcrypt-r{1,2}-windows/m9_bcrypt_probe/m9_bcrypt_probe-stdout.txt`).
r1 does not answer everything 26100 needs: its probe asked 38 property names
and no setting on the new algorithms. `m9_bcrypt_probe` therefore gains
families and names (item 4), and its run r7 on `windows-2025` becomes the
source `docs/m9-cng-matrix.tsv` is generated from; the decision that applies
r7 records it before `crates/cng`, `bcrypt.dll` and `m9_bcrypt_object`
change. Recorded at the re-base, before any code.

**1. Algorithms and enumeration** (amends D570 items 1 and 2, D574 items 1,
2 and 4).
- r1 enumerates 53 algorithms (`enum-mask0x0-0` to `enum-mask0x0-52`), r2
  40. Against the frozen 39-row matrix, 14 are added: CHACHA20_POLY1305
  (class 1, `enum-mask0x0-8`; r2 had it, D574 item 2 dropped it),
  SHA3-256, SHA3-384, SHA3-512, CSHAKE128, CSHAKE256, KMAC128, KMAC256,
  SHAKE128 and SHAKE256 (class 2, `-12` to `-20`), ML-DSA and
  Composite-ML-DSA (class 5, `-39`, `-40`), ML-KEM and Composite-ML-KEM
  (class 8, `-51`, `-52`). The order interleaves them, so every later
  algorithm's index moves (SHA256 is 9, RNG 41, HKDF 50). D570 item 2's
  filter and D574's `drop` no longer apply: the list is 26100's whole list.
  Each new algorithm's primitive is Task 36's (the hashes), 37's
  (CHACHA20_POLY1305) or 38's (the post-quantum four), as D587 item 3 says;
  none is a reason to leave a name out.
- Class 8 is the key-encapsulation interface. Mask 0x80
  (`enum-mask0x80`, `-0`, `-1`) lists ML-KEM and Composite-ML-KEM (r2:
  `STATUS_INVALID_PARAMETER`); mask 0x7F lists 51 (`enum-mask0x7f`, all but
  class 8); 0x100 and 0xFFFFFFFF stay `STATUS_INVALID_PARAMETER`. So the
  known operation bits are 0xFF. Single-bit counts: 0x1 9, 0x2 18, 0x10 8;
  the others as r2. The union 0xFF and mixes with 0x80 were not probed
  (item 4).

**2. Properties** (amends D574 items 1 and 3, D576 item 1).
- `ChainingMode` reports 32 bytes, not 64, on the eight ciphers and
  CHACHA20_POLY1305 (`props-alg-AES-ChainingMode q=0x0:32` and the same
  line for 3DES, 3DES_112, XTS-AES, DESX, DES, RC2, RC4); the value is
  unchanged. D574 item 1's inference for 19045 is moot.
- The new algorithms' values (`props-alg-<alg>-*`, `props-hmac-SHA3-*`,
  `props-reusable-<alg>-*`) are table data like every other algorithm's:
  for example SHA3-256 `ObjectLength` 438 (HMAC 982), `HashBlockLength`
  136, two `HashOIDList` entries; CHACHA20_POLY1305 `KeyLengths`
  256,256,0, `AuthTagLength` 16,16,0, `ObjectLength` 166; `PrimitiveType`
  8 for the two key-encapsulation algorithms and 5 for the two signature
  ones. CSHAKE and KMAC refuse `FunctionNameString` and
  `CustomizationString` on an algorithm handle (in their
  `props-alg-<alg>-status-0xc00000bb` lines).
- ML-KEM, ML-DSA, Composite-ML-KEM and Composite-ML-DSA answer only
  `AlgorithmName`, `ProviderHandle` and `PrimitiveType` on an algorithm
  handle; `ObjectLength` and every other property is
  `STATUS_NOT_SUPPORTED`. Unlike every other algorithm in either run, that
  refusal writes 0 to `*pcbResult` (`props-alg-ML-KEM-ObjectLength
  q=0xc00000bb:0`, 35 lines per algorithm); elsewhere the size stays
  untouched. `docs/m9-cng-matrix.awk` stops on these lines today (its
  property rule), so the generator gains a record for a refusal that
  writes the size.

**3. Opening and pseudo-handles** (amends D574 items 5 and 6, D576 items
1 and 3).
- `open-alg-*` (the records stay the rule): SHA3-256/384/512 open as
  SHA256 does (8, 0x20, 0x28 and 0x40 succeed, 4 is
  `STATUS_NOT_SUPPORTED`); SHAKE128/256 as AES-GMAC (8 and 0x28
  `STATUS_NOT_SUPPORTED`, 0x20 and 0x40 succeed); CSHAKE128/256 and
  KMAC128/256 refuse 8, 0x28 and 0x40 with `STATUS_NOT_SUPPORTED` and open
  with 0x20; CHACHA20_POLY1305 as the other ciphers (8 and 0x40 open as a
  plain open); the post-quantum four refuse every flag with
  `STATUS_INVALID_PARAMETER`, as the other asymmetric classes. D574 item
  5's "0x40 opens the block ciphers and every hash" and "8 opens every hash
  but AES-GMAC" no longer hold.
- `open-name-SHA3-256` opens on 26100 (r2: `STATUS_NOT_FOUND`): a listed
  name now.
- Pseudo-handles 0x1 to 0x4A1 in steps of 0x10 are honoured (75 values;
  r2 58): 0x3A1 CHACHA20_POLY1305; 0x3B1 to 0x3D1 SHA3-256/384/512; 0x3E1
  to 0x401 their HMAC forms (the hash's name, object length 982); 0x411 and
  0x421 CSHAKE128/256; 0x431 and 0x441 KMAC128/256; 0x451 and 0x461
  SHAKE128/256; 0x471 ML-DSA; 0x481 ML-KEM; 0x491 Composite-ML-DSA; 0x4A1
  Composite-ML-KEM (`pseudo-0x3a1` to `pseudo-0x4a1`; the post-quantum
  four answer `ObjectLength` `STATUS_NOT_SUPPORTED`). 0x4B1 to 0x501 and
  the odd values are `STATUS_INVALID_HANDLE` as before. llvm-mingw
  20261006's `bcrypt.h` names 0x451 `BCRYPT_AES_KWP_ALG_HANDLE` (under
  `NTDDI_WIN11_GA`) and has no handle above it; 26100 answers SHAKE128
  there. So the pseudo-handle map (value to algorithm, HMAC and chaining
  mode) is taken from the runs' `pseudo` records for every value, the
  header's names only cross-checking 0x1 to 0x441 (amends D576 item 1's
  "comes from the handle names in the SDK's `bcrypt.h`").

**4. What r1 lacks, and probe run r7.** `m9_bcrypt_probe` gains, appended
so that every line r1 has keeps its key and meaning:
- *props*: the documented names `ParameterSetName`, `KEMSharedSecretLength`
  and `KEMCiphertextLength` ("Cryptography Primitive Property
  Identifiers", read 2026-11-30; not in llvm-mingw's header), asked of
  every algorithm in every variant, so the matrix holds every advertised
  algorithm's every documented property. `props-neg-*` adds ML-KEM,
  ML-DSA, CHACHA20_POLY1305 and SHA3-256.
- *enum*: masks 0xFF, 0x81 and 0x180.
- *setprop*: `ChainingMode` on CHACHA20_POLY1305 (D576 item 3 infers "N/A
  only" for a cipher whose default is N/A); `ChainingMode` on one
  algorithm of every other class and on each new hash (D576 item 3's
  `STATUS_INVALID_HANDLE` was observed on SHA256 only); `FunctionNameString`
  and `CustomizationString` set on CSHAKE, KMAC, SHA3 and SHAKE algorithm
  handles; `ParameterSetName` on each post-quantum algorithm handle with
  each documented parameter set (ML-KEM 512, 768, 1024; ML-DSA 44, 65, 87;
  the four Composite-ML-DSA and three Composite-ML-KEM names from the
  `BCRYPT_PQDSA_KEY_BLOB` and `BCRYPT_MLKEM_KEY_BLOB` pages), the other
  algorithm's names, a wrong case, an unknown name, no NUL and size 0, each
  followed by every property's answer on that handle; the KEM lengths and
  `ParameterSetName` set on handles that should refuse them. Microsoft
  documents the parameter set for keys; what an algorithm handle answers is
  the point.
- *refuse* (new family): `ObjectLength`, `KeyLength` and an unknown name on
  the post-quantum four and AES, with a NULL buffer, a 4-byte buffer and
  length 0, to tell whether the written 0 of item 2 holds for every refusal.
- *bigbuf* (new family): every successful property of every algorithm
  (plain and HMAC variants) read into buffers 16, 64, 256 and 1024 bytes
  larger than the value inside a 0xCC fill; printed are only counts of
  changed bytes past the value and past the buffer, for every record that
  changes any, plus the seven KDF `AlgorithmName` records always and a
  summary. This records 26100's answer to D578's 20348 over-read; no byte
  value is printed.
- *pseudo-wide* (new family): 0x511 to 0x2001 in steps of 0x10, printing
  each value not `STATUS_INVALID_HANDLE` and a summary, so the 26100 range
  is closed above 0x501.
- *rng2* (new family): `BCryptGenRandom` with a NULL handle and flags 8,
  1 and 0x80000000 alone (D577's rule, seen on 20348 only: r1's
  `rng-flag8` passes 0xA).
The families run before `close` and `hazard`. r7's output goes unedited to
`docs/m9-evidence/task35-bcrypt-r7-windows/m9_bcrypt_probe/` (amends D573
item 1's folder name, which the runs never used). Every line r1 also has
must agree with r1 except the internal ones D574 item 1 already leaves out
(handle deltas, heap sizes, random-byte "most"/"all"); the decision applying
r7 lists any other difference.

**5. Unchanged between r1 and r2.** Every line both runs have among
`providers-*` (each new algorithm has the one provider), `open-*` cases
other than item 3's, `setprop-*` (all 137 records), `props-neg-*`, `types-*`,
`rng-*`, `fips-*`, `freebuf-*`, `cng-*`, `close-*` and `hazard-*` line has
the same values, so D571, D572 and D575 stand for 26100 as written, and so
do D574 items 7 to 9 and D576 items 2, 4 to 6.

**6. Rules carried until r7, and what changes with it.**
- D577's NULL-handle rule for `BCryptGenRandom` stays; *rng2* and the
  fixture's first `windows-2025` run confirm or refute it on 26100.
- D578's tolerance for the seven KDF `AlgorithmName` records stays in
  `m9_bcrypt_object` until *bigbuf* gives 26100's answer; the decision
  applying r7 keeps it, narrows it or removes it.
- D576 item 3's rules for `ChainingMode` on non-ciphers and N/A-only
  ciphers stay as inferences until *setprop* answers.
- The fixture's 20348 guards (CHACHA20_POLY1305 absent, three curves'
  `ECCParameters`) go with the re-base; its `native-windows` claim on r6 (a
  20348 run) is removed when the fixture changes, and moves to a passing
  `windows-2025` run.

**What this rules out.** Keeping r2 or any 20348 observation as the base;
dropping an algorithm, a pseudo-handle or a property 26100 shows; taking
pseudo-handle names from a header where the run disagrees; writing the
26100 matrix, tables or fixture rows before r7 is filed and applied.
