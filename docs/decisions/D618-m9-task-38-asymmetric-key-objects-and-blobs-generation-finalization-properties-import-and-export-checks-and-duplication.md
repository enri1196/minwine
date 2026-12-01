# D618. M9 Task 38: asymmetric key objects and blobs: generation, finalization, properties, import and export checks, and duplication

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D624, D625
- **Superseded by:** —

**Decision.** minwine's asymmetric keys take and give exactly the blob
layouts of the Windows SDK's `bcrypt.h` and Microsoft Learn's structure
pages (raw little-endian headers, big-endian integers, no DER), with every
length checked before any byte is read past it, in the order Windows
checks them; the key exists in a pre-finalized state between
`BCryptGenerateKeyPair` and `BCryptFinalizeKeyPair`; and the key
properties answer as Windows does for each kind. What Learn states is
taken as the starting rule and probed anyway; everything else is **to
check (probe, family)**. Recorded in slice 1, before any code.

**Context.** Header values come from the SDK's `bcrypt.h` as
microsoft/win32metadata republishes it
(`generation/WinSDK/RecompiledIdlHeaders/shared/bcrypt.h`, read
2026-12-01; a copy is `target/m9/task-38/s1/sdk-bcrypt-win32metadata.h`,
not durable) and from Learn ("BCryptExportKey", "BCryptGenerateKeyPair",
`BCRYPT_RSAKEY_BLOB`, `BCRYPT_ECCKEY_BLOB`, `BCRYPT_ECCFULLKEY_BLOB`,
`BCRYPT_DH_KEY_BLOB`, `BCRYPT_DSA_KEY_BLOB(_V2)`, `BCRYPT_PQDSA_KEY_BLOB`,
`BCRYPT_MLKEM_KEY_BLOB`, read 2026-12-01). The llvm-mingw header in the
toolchain has the classic names but none of the post-quantum ones.

**1. The blob types.**
- RSA: `RSAPUBLICBLOB` (magic `RSA1` 0x31415352), `RSAPRIVATEBLOB`
  (`RSA2`), `RSAFULLPRIVATEBLOB` (`RSA3`); header `BCRYPT_RSAKEY_BLOB`
  (Magic, BitLength, cbPublicExp, cbModulus, cbPrime1, cbPrime2), then e,
  n [, p, q [, dp, dq, qInv, d]], all big-endian. Legacy
  `CAPIPUBLICBLOB`/`CAPIPRIVATEBLOB` (CryptoAPI `PUBLICKEYBLOB`/
  `PRIVATEKEYBLOB`, little-endian integers).
- ECC: `ECCPUBLICBLOB`/`ECCPRIVATEBLOB` with `BCRYPT_ECCKEY_BLOB`
  (dwMagic, cbKey) then X, Y [, d]; magics ECDH `ECK1`..`ECK6`
  (0x314B4345..0x364B4345 for P-256/384/521 public/private), ECDSA
  `ECS1`..`ECS6`, and generic `ECKP`/`ECKV` (0x504B4345/0x564B4345) and
  `ECDP`/`ECDV` (0x50444345/0x56444345); `ECCFULLPUBLICBLOB`/
  `ECCFULLPRIVATEBLOB` with `BCRYPT_ECCFULLKEY_BLOB` (dwMagic, dwVersion 1,
  dwCurveType, dwCurveGenerationAlgId, cbFieldLength, cbSubgroupOrder,
  cbCofactor, cbSeed; then P, A, B, Gx, Gy, n, h, seed, Qx, Qy [, d]);
  `SSLECCPUBLICBLOB` (`SSL_ECCKEY_BLOB`: dwCurveType, cbKey).
- DH: `DHPUBLICBLOB`/`DHPRIVATEBLOB` (`DHPB`/`DHPV`, `BCRYPT_DH_KEY_BLOB`:
  dwMagic, cbKey; then p, g, y [, x]); `DHParameters` property
  (`BCRYPT_DH_PARAMETER_HEADER`: cbLength, dwMagic `DHPM`, cbKeyLength;
  then p, g); legacy `CAPIDHPUBLICBLOB`/`CAPIDHPRIVATEBLOB`.
- DSA: `DSAPUBLICBLOB`/`DSAPRIVATEBLOB` with `BCRYPT_DSA_KEY_BLOB`
  (`DSPB`/`DSPV`: dwMagic, cbKey, Count[4], Seed[20], q[20]; then p, g, y
  [, x[20]]) up to 1024 bits and `BCRYPT_DSA_KEY_BLOB_V2` (`DPB2`/`DPV2`:
  dwMagic, cbKey, hashAlgorithm, standardVersion, cbSeedLength,
  cbGroupSize, Count[4]; then Seed, q, p, g, y [, x]) above;
  `DSAParameters` (`BCRYPT_DSA_PARAMETER_HEADER` and `_V2`, magics `DSPM`,
  `DPM2`); legacy `CAPIDSAPUBLICBLOB`, `CAPIDSAPRIVATEBLOB`,
  `V2CAPIDSAPUBLICBLOB`, `V2CAPIDSAPRIVATEBLOB`.
- Generic `PUBLICBLOB`/`PRIVATEBLOB` (`BCRYPT_KEY_BLOB`: the magic selects
  the format).
- Post-quantum (`BCRYPT_PARAMETER_SET_KEY_BLOB`: dwMagic, cbParameterSet,
  cbKey; then the parameter-set name in UTF-16 with its NUL, then the
  key): `PQDSAPUBLICBLOB`, `PQDSAPRIVATEBLOB`, `PQDSAPRIVATESEEDBLOB`
  (magics `DSPK` 0x4B505344, `DSSK` 0x4B535344, `DSSS` 0x53535344;
  composite `CMPK` 0x4B504D43, `CMSK` 0x4B534D43); `MLKEMPUBLICBLOB`
  (alias `BCRYPT_MLKEM_ENCAPSULATION_BLOB`), `MLKEMPRIVATEBLOB`
  (`..._DECAPSULATION_BLOB`), `MLKEMPRIVATESEEDBLOB` (magics `MLKP`
  0x504B4C4D, `MLKR` 0x524B4C4D, `MLKS` 0x534B4C4D; the seed is d ‖ z, 64
  bytes); `COMPMLKEMPUBLICBLOB`, `COMPMLKEMPRIVATELAMPSBLOB`,
  `COMPMLKEMPRIVATEIRTFSEEDBLOB` (magics `CMKP`, `CMKR`, `CMKS`; the IRTF
  seed is 32 bytes).
- Symmetric names on asymmetric keys (`KeyDataBlob`, `OpaqueKeyBlob`):
  r3 shows `STATUS_NOT_SUPPORTED` for RSA and ECDH; the rest **to check
  (probe, rsablob, keyops)**. Which of the CAPI and generic names 26100
  answers, for which kind, and PKCS#8/PKCS#1 names: **to check (probe,
  rsablob, eccblob, dhblob, dsablob)**.

**2. Export.** D608's common conventions (NULL output a size query, a
short buffer `STATUS_BUFFER_TOO_SMALL` with the size), with the
asymmetric arguments' order (`hExportKey` non-NULL, flags, a NULL
`pcbResult`, an unknown name) **to check (probe, rsablob, prec)**. The
bytes Windows writes (integer widths, leading zeros, RSA prime sizes for
lengths that are not multiples of 16, the P-521 66-byte coordinates, the
DSA Count/Seed fields, ECCFULL's cofactor width and seed) are taken from
the run's exported fixtures (**to check (probe, gen, rsablob, eccblob,
dhblob, dsablob, pqblob)**), never chosen by minwine. Exporting a private
blob from a public-only key, and a seed blob from a key imported from an
expanded private blob (Learn: "insufficient information to export a
private seed key", `STATUS_NOT_SUPPORTED`): **to check (probe, pqblob)**.

**3. Import** (`BCryptImportKeyPair`): the order of the handle, `phKey`,
the type, the input, the flags (`BCRYPT_NO_KEY_VALIDATION` 0x8 among
them) and the length checks; each header field against the input length;
magics against the type and the algorithm (an ECDSA blob into an ECDH
handle, a generic magic into a named handle, a full blob into a generic
handle without a curve, which then reports the blob's curve); integer
checks (RSA: modulus even, BitLength against cbModulus, exponent size and
parity, leading zeros, p·q ≠ n, swapped p and q, changed CRT values; ECC:
coordinates off the curve, the zero point, coordinates ≥ p, d = 0, d ≥ n,
a public part not matching d; DH: y ∉ (1, p − 1), g = 1, x changed; DSA:
Count/Seed changed, q not dividing p − 1, x = 0 or ≥ q; ML-KEM: FIPS 203's
encapsulation-key modulus check and decapsulation-key hash check; PQ:
parameter-set name, its NUL and its length against cbKey). What Windows
validates, with and without `BCRYPT_NO_KEY_VALIDATION`, and each status:
**to check (probe, rsablob, eccblob, dhblob, dsablob, pqblob)**. The
probe derives every malformed input from a key Windows generated in the
same run, so no input is typed.

**4. Generation and finalization.** `BCryptGenerateKeyPair` makes a key
object with settable properties and no key material; lengths (D616 item
2), flags (`BCRYPT_NO_KEY_VALIDATION` documented for ML-KEM), NULL and
non-asymmetric handles: **to check (probe, gen)**.
`BCryptFinalizeKeyPair` generates the key from Task 35's entropy source
(D579); a second finalize, flags, and every export on an unfinalized key:
**to check (probe, gen)**. Which properties are settable before and after
finalizing (`KeyLength`, `ECCCurveName` on generic ECDH/ECDSA keys and on
named ones, `ECCParameters`, `DHParameters` and `DSAParameters` on the key
and on the algorithm handle, `ParameterSetName` (Learn: on the key, before
finalizing; the 26100 matrix: refused on the algorithm handle with
`STATUS_INVALID_PARAMETER` for ML-KEM and `STATUS_INVALID_HANDLE` for
ML-DSA, `setprop pset-*`)), with which statuses, and what a generic key
finalized without a curve, a PQ key without a parameter set and a DH key
without parameters do: **to check (probe, gen, slowgen)**. RSA's public
exponent (65537 expected) and prime sizes: from the run's `gen-rsa-shape`
lines.

**5. Key properties.** For each kind: `AlgorithmName`, `KeyLength`,
`KeyStrength`, `BlockLength`, `SignatureLength`, `PaddingSchemes`,
`ECCCurveName`, `ECCParameters`, `DHParameters`, `DSAParameters`,
`ParameterSetName`, `KEMSharedSecretLength`, `KEMCiphertextLength`,
`PublicKeyLength`, `PrimitiveType`, `ProviderHandle` and the rest of Task
35's names, with size queries and short buffers; setters on finalized
keys: **to check (probe, props)**. `BCryptGetProperty`/`BCryptSetProperty`
stay `partial` until these answers and secrets' (D620 item 2) are in.

**6. Curves.** A generic key's curve comes from the algorithm handle's or
the key's `ECCCurveName`, or from `ECCParameters`, or from an
`ECCFULL*BLOB`; named-curve parameter blobs are 28-byte headers then P, A,
B, Gx, Gy, n, h (221 bytes for P-256, 317 for P-384, 425 for P-521, the
matrix's `params-cb`). Each listed curve's parameters, curve type and
whether ECDH and ECDSA make keys on it: **to check (probe, eccblob)**;
explicit parameters naming no listed curve are D616 item 6's blocker.

**7. minwine's key object.** The common 48-byte header with kind 5
(D608 item 4), an algorithm sub-kind and state word (pre-finalized,
public-only, full), the settings (curve, parameter set, DH/DSA
parameters), then the key material in the form the crates take (big-endian
integers for RSA/DSA/DH, scalars and points for ECC, seeds and expanded
keys for ML-DSA/ML-KEM), sized per key and provider-allocated (D616 item
3). Its bytes are minwine's own; no program can read them. Destruction
wipes the whole object (D613 item 3's rule).

**8. Duplication.** r3: `BCryptDuplicateKey` on RSA and ECDH keys is
`STATUS_NOT_SUPPORTED`; DSA, DH, ECDSA, ML-DSA and ML-KEM: **to check
(probe, keyops)**. minwine answers as the run shows; it does not
duplicate an asymmetric key Windows refuses to duplicate.

**What this rules out.** DER, PEM or library-native key formats at the
API; a blob byte minwine chooses where Windows' output is observable; an
unchecked header length; accepting a malformed key Windows refuses, or
refusing one it accepts, without a recorded difference.
