# D589. M9 Task 35: probe run r7 applied: the 26100 matrix, post-quantum property answers, BCryptSetProperty by provider, and 26100's answers to D577 and D578 (amends D570, D573, D574, D576, D577, D578, D588)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `docs/m9-cng-matrix.tsv` is regenerated from native probe run
r7 (build 26100) with nothing dropped, and `crates/cng`, `bcrypt.dll` and
`m9_bcrypt_object` follow it: 53 algorithms, the key-encapsulation class and
mask 0x80, 75 pseudo-handles, the post-quantum algorithms' own
`BCryptGetProperty` answers, `BCryptSetProperty`'s answer by algorithm where
nothing can be set, and the rules below. D577's rule holds on 26100. D578's
over-read happens on 26100 for the same seven records and no other. The
fixture's tolerance now comes from the matrix's `bigbuf` records, not a typed
list. Recorded at the re-base, before the code it governs.

**Run r7.** GitHub run 46426602169, `windows-2025`, Windows Server 2025
Datacenter 10.0.26100.33828 (24H2), built from 1ac5ff8 (D588's probe), exit
0, last line `m9 bcrypt probe: done`, 1925 lines; filed unedited in b627e88 at
`docs/m9-evidence/task35-bcrypt-r7-windows/m9_bcrypt_probe/`. Line names are
the probe's, as in D588. Every line r1 also has agrees with r1, apart from the
internal lines D574 item 1 leaves out (handle deltas, heap sizes, random-byte
`most`/`all`). The names that D588 appended at the end of the
`props-*-status-*` lines are stripped before the comparison
(`target/m9/task-35/rebase/r7-stripped.txt`). r1's differences from r2 (D588
items 1 to 3) therefore stand as r7's.

**1. The matrix** (amends D574 item 3, D588 item 4). The command
`awk -f docs/m9-cng-matrix.awk <r7 stdout>` is on the file's third line;
`drop` is gone. The file holds 1343 records: 53 `alg`, 15 `enum`, 4
`enum-case`, 53 `provider`, 8 `provider-case`, 53 `open`, 26 `open-case`, 93
`pseudo`, 1 `pseudo-wide`, 555 `prop`, 66 `prop-status`, 100 `prop-case`, 28
`refuse`, 8 `bigbuf` and 280 `setprop`. New in the format:
- a `prop-status` record ends with what the refused size query left in
  `*pcbResult` (`untouched`, or 0 for the four post-quantum algorithms);
- a `prop` record ends with `short=<n>` when a one-byte-short buffer reports
  another size: only ML-DSA's and Composite-ML-DSA's `AlgorithmName`
  (`props-alg-ML-DSA-AlgorithmName ... s=0xc0000023:0:none`, also in r1);
- `refuse`, `bigbuf` and `pseudo-wide` records copy the new families' lines.
`rng2` lines are checked by the fixture's rng family, not tabled.

**2. The new property names** (D588 item 4). `ParameterSetName` is refused
by every algorithm handle (`STATUS_NOT_SUPPORTED`). `KEMSharedSecretLength`
is 32 on ML-KEM and Composite-ML-KEM (`props-alg-ML-KEM-KEMSharedSecretLength`)
and refused elsewhere. `KEMCiphertextLength` is refused everywhere. They are
`Prop` values like the other 38.

**3. Enumeration** (amends D574 item 4). Mask 0xFF lists all 53, 0x81 the
nine ciphers and the two KEM algorithms (`enum-mask0xff`, `enum-mask0x81`),
0x180 is `STATUS_INVALID_PARAMETER`. The known operation bits are 0xFF; bit
`i` lists class `i + 1`, class 8 included.

**4. `BCryptGetProperty` on the post-quantum algorithms** (ML-KEM, ML-DSA,
Composite-ML-KEM, Composite-ML-DSA; `refuse-*`, `props-neg-*-ML-KEM`,
`props-neg-*-ML-DSA`, `refuse-pseudo-*`; amends D574 item 3). After the
handle, a NULL `pcbResult` or name, and the empty name
(`STATUS_INVALID_PARAMETER`, size untouched), they write 0 to `*pcbResult`
before anything else. Then:
- nonzero flags are `STATUS_INVALID_PARAMETER`;
- an output buffer whose NULL-ness differs from a zero length (NULL with
  length 4, a buffer with length 0) is `STATUS_INVALID_PARAMETER`;
- an unknown or refused property is `STATUS_NOT_SUPPORTED`, the size left at
  0, with a NULL output, a 4-byte buffer or any other.
The other algorithms keep D574 item 3's answers (NULL output with length 4
is a size query, a buffer of length 0 `STATUS_BUFFER_TOO_SMALL` with the
size, refusal leaves the size untouched: `props-neg-*-CHACHA20_POLY1305`,
`-SHA3-256`). The pseudo-handles 0x471 to 0x4A1 answer the same
(`refuse-pseudo-*`). The rule is taken for the four algorithms from the
`prop-status` records whose size is 0, not from a list.

**5. `BCryptSetProperty`** (`setprop-mode-other-*`, `setprop-custom-*`,
`setprop-pset*`, `setprop-readonly2-*`, `setprop-mode-CHACHA20_POLY1305-*`;
amends D570 item 6, D576 item 3).
- *Where nothing can be set, the answer depends on the algorithm, not the
  property.* Every hash (SHA256, MD5, the SHA3 family, SHAKE, CSHAKE, KMAC,
  AES-GMAC, AES-CMAC), RSA, RSA_SIGN, ML-DSA, Composite-ML-DSA and the key
  derivation algorithms (PBKDF2, HKDF) answer `STATUS_INVALID_HANDLE`, for
  `ChainingMode`, `FunctionNameString`, `CustomizationString`,
  `ParameterSetName`, the KEM lengths and `ObjectLength` alike. Before that,
  nonzero flags and a NULL input are `STATUS_INVALID_PARAMETER`
  (`setprop-pset-size-ML-DSA`: `null-0`, `flags1`), and so is an input of
  length 0 on the post-quantum algorithms (`zero`); a hash given length 0
  still answers `STATUS_INVALID_HANDLE` (`setprop-custom-* cs-empty`). DH, ECDH_P256, ECDH, ECDSA_P256, DSA, RNG, ML-KEM,
  Composite-ML-KEM and the ciphers answer `STATUS_NOT_SUPPORTED`. minwine takes it by
  class: hashes, asymmetric encryption and key derivation answer
  `STATUS_INVALID_HANDLE`, and so do RSA_SIGN, ML-DSA and
  Composite-ML-DSA in the signature class. The other signature algorithms
  (ECDSA_P384/P521 and the rest), secret agreement, RNG (FIPS186DSARNG,
  DUALECRNG), key encapsulation and ciphers answer `STATUS_NOT_SUPPORTED`.
  The members of each class that r7 did not set (SHA1, SHA384, SHA512, MD4,
  MD2, ECDH_P384, ECDH_P521, ECDSA_P384, ECDSA_P521, ECDSA, FIPS186DSARNG,
  DUALECRNG, SP800_108_CTR_HMAC, SP800_56A_CONCAT, CAPI_KDF, TLS1_1_KDF,
  TLS1_2_KDF) are inferred from it. The length-0 rule is taken for the four
  algorithms whose `prop-status` records write 0 (item 4); RSA, RSA_SIGN
  and the key derivation algorithms follow the hashes. This replaces D576
  item 3's "ChainingMode on anything but a cipher is
  `STATUS_INVALID_HANDLE`".
- *ML-KEM and Composite-ML-KEM refuse `ParameterSetName`* with
  `STATUS_INVALID_PARAMETER` whatever the value, size or flags
  (`setprop-pset-ML-KEM-*`, `setprop-pset-size-ML-KEM`). No algorithm handle
  takes any documented parameter set (`setprop-pset-*-<n> st=`); Microsoft
  documents it for keys (Task 38). A set attempt changes no property
  (`setprop-pset-*` fields equal the `unset` line's).
- *CHACHA20_POLY1305* takes `ChainingModeN/A` only; another known mode is
  `STATUS_NOT_SUPPORTED`, `ChainingModeKWP` and unknown spellings
  `STATUS_INVALID_PARAMETER`, as D576 item 3 inferred for an N/A cipher.
  `MessageBlockLength` on it is `STATUS_NOT_SUPPORTED` (`readonly2`, 4 and 12
  bytes), although it reports one: minwine takes this for the authenticated
  N/A cipher (an N/A default mode with an `AuthTagLength` record). RC4 and
  XTS-AES keep D576 item 3's rule, since nothing was set on them.

**6. Opening** (amends D574 item 5, D576 item 3). `BCRYPT_ALG_HANDLE_HMAC_FLAG`
opens exactly the hashes with `hmac` records (D576's rule, now refusing SHAKE,
CSHAKE and KMAC too). 0x40 is `STATUS_NOT_SUPPORTED` on CSHAKE128/256 and
KMAC128/256 and opens every other cipher and hash (`open-alg-*`, D588 item
3). minwine lists those four by name: no property tells them apart from
SHAKE.

**7. Pseudo-handles** (amends D576 item 1, D574 item 6). 0x1 to 0x4A1 in
steps of 0x10 (75 values) are honoured, mapped as D588 item 3 lists. From
0x511 to 0x2001, all 432 values are `STATUS_INVALID_HANDLE`
(`pseudo-wide-summary`). The map stays code in `crates/cng`, checked against
every `pseudo` record's name and object length.

**8. D577 on 26100** (amends D577). `rng2-null-0x8`, `-0x1`, `-0x80000000`,
`-0x4`, `-0x10` and `-0x40000000`: `STATUS_INVALID_HANDLE`, nothing written.
The rule (NULL handle without `BCRYPT_USE_SYSTEM_PREFERRED_RNG` is
`STATUS_INVALID_HANDLE` whatever else is set) holds; the fixture adds the
three new bits.

**9. D578 on 26100** (amends D578). `bigbuf-summary records=501 clean=494`.
The seven unclean records are exactly `alg-<KDF>-AlgorithmName` for the seven
key derivation algorithms. Buffers 16, 64, 256 and 1024 bytes larger succeed
with the name's size, change 16 of 16, 64 of 64, 254 to 256 of 256 and 1022
to 1024 of 1024 bytes past the value (a byte that happens to equal the fill
reads as unchanged), and change nothing past the buffer's end. So on 26100,
too, Windows copies up to the buffer's end for these seven names, and every
other successful property, the HMAC opens included, writes only its value.
D578 item 3 stands: minwine writes only the value. `m9_bcrypt_object` accepts
either inside the buffer for the records the matrix's `bigbuf` lines name,
and checks status, size and the bytes past the buffer's end for all four
lengths.

**10. The fixture** (amends D573 item 3, D588 item 6).
- The 20348 guards go: CHACHA20_POLY1305 in the enumeration and the 0x3A1
  check are matrix records now, and `RtlGetVersion` is no longer read.
- The `ECCParameters` guard after curve25519, secP256k1 or brainpoolP256r1
  stays. r7 still answers with a size of 221
  (`setprop-curve-ECDH-curve25519 ... params-cb=221`) that minwine does not
  model (D576 item 2).
- The `native-windows` profile claim and `windows-evidence` (r6, a 20348
  run) are removed. `profiles = no-display` until a passing `windows-2025`
  run of the fixture is filed.

**Not observed.** An unknown property name set on a `STATUS_INVALID_HANDLE`
algorithm (minwine answers `STATUS_NOT_SUPPORTED`, as for the others). What
a set on a key-encapsulation handle does with flags or a NULL input besides
`ParameterSetName`. The post-quantum argument checks for a property they
answer (minwine applies item 4's checks to every property). `MessageBlockLength`
on RC4 and XTS-AES. Windows 11 client builds (D587 item 2).

**What this rules out.** A typed list of tolerated over-read records; a
pseudo-handle, algorithm or property 26100 shows left out; `ParameterSetName`
accepted on an algorithm handle; reading a guarded build number in the
fixture.
