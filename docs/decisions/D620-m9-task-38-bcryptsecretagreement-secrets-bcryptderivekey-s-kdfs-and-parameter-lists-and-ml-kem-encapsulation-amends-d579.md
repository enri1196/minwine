# D620. M9 Task 38: BCryptSecretAgreement, secrets, BCryptDeriveKey's KDFs and parameter lists, and ML-KEM encapsulation (amends D579)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D624, D625
- **Superseded by:** —

**Decision.** `BCryptSecretAgreement` computes ECDH (every curve D616
admits, X25519 included) and finite-field DH into a secret object that
owns a copy of the shared value and outlives both keys;
`BCryptDestroySecret` wipes and frees it; `BCryptDeriveKey` applies
Windows' six KDF names through Task 36's constructions (`crates/cng`'s
`kdf` module, D579 item 6, D580 item 3) with Windows' parameter-list
rules. ML-KEM's encapsulation, if the user gives Task 38
`BCryptEncapsulate`/`BCryptDecapsulate` (D616 item 4), follows item 5.
Learn's statements are the starting rule; every point is **to check
(probe, family)**. Recorded in slice 1, before any code.

**Context.** Learn, "BCryptDeriveKey" (read 2026-12-01): `HASH` and
`HMAC` default to SHA1 when `KDF_HASH_ALGORITHM` is absent, concatenate
`KDF_SECRET_PREPEND` and `KDF_SECRET_APPEND` values in array order, copy
at most `cbDerivedKey` bytes and report the bytes copied when the buffer
is larger; `HMAC` takes `KDF_HMAC_KEY` or `KDF_USE_SECRET_AS_HMAC_KEY_FLAG`
(0x1, "should not" be combined); `TLS_PRF` "is always 48 bytes, so the
cbDerivedKey parameter must be 48", needs `KDF_TLS_PRF_LABEL` (ANSI) and a
64-byte `KDF_TLS_PRF_SEED`, takes `KDF_TLS_PRF_PROTOCOL` (0x0002, 0x0300,
0x0301, 0x0302, 0x0303, 0xfeff) and, for TLS 1.2, SHA256 (default) or
SHA384; `SP800_56A_CONCAT` needs `KDF_ALGORITHMID`, `KDF_PARTYUINFO`,
`KDF_PARTYVINFO`, takes `KDF_SUPPPUBINFO`/`KDF_SUPPPRIVINFO`, and "chooses
the hash function internally, matching the security strength" (P-256
SHA256, P-384 SHA384); `TRUNCATE` (`BCRYPT_KDF_RAW_SECRET`) "Returns the
little-endian representation of the raw secret"; `HKDF` needs the secret
handle prepared with `BCryptSetProperty` (`HkdfHashAlgorithm`, then
`HkdfSaltAndFinalize` or `HkdfPrkAndFinalize`) and takes `KDF_HKDF_INFO`
at derivation; a NULL pbDerivedKey is a size query; statuses include
`STATUS_INTERNAL_ERROR`, `STATUS_INVALID_HANDLE`,
`STATUS_INVALID_PARAMETER`. D579 item 6 left `BCryptDeriveKey`'s buffer
rules to Task 38 and built the KDF constructions (P_hash and the TLS 1.0
PRF, SP 800-56A concatenation, HKDF extract and expand, HASH/HMAC as one
digest or HMAC call) in `crates/cng`.

**1. Agreement.** ECDH's shared value is the x-coordinate of d·Q (SP
800-56A §5.7.1.2), at the field's byte width; X25519 (RFC 7748 §5) for
curve25519; DH's is y_peer^x mod p at the modulus width. Which pairs are
compatible (curve, algorithm, ECDSA keys, DH groups), private and public
roles (a public-only key as the private side, a key with itself), peer
validation (an invalid peer cannot be imported, D618 item 3, so agreement
sees only valid points; for DH the full subgroup check), flags and NULL
arguments: **to check (probe, agree)**. The raw values Windows computes
over the fixtures are printed (via `TRUNCATE`) so the host tests compare
the compositions with Windows byte-for-byte.

**2. Secrets.** A new object (D616 item 3) holding the shared value, the
agreement's algorithm (SP800_56A_CONCAT picks its hash from it) and, for
HKDF, the hash and PRK state. It outlives the keys (**to check (probe,
agree)**: both keys destroyed, then derived); `BCryptDestroySecret`
twice, NULL, on a key, on an algorithm handle; `BCryptDestroyKey` on a
secret; the secret handle's properties and its use in other exports:
**to check (probe, agree)**. Destruction wipes the value (D586).

**3. `BCryptDeriveKey`.** For each KDF name (and wrong case, unknown names,
Task 36's `BCryptKeyDerivation` names, NULL, empty): the parameter rules
above, the size query, short and long outputs (`HASH`/`HMAC` truncation,
`TRUNCATE`'s byte order and which bytes a shorter output keeps, a longer
one), parameters a KDF does not take, duplicated parameters, unknown
buffer types, the `BCryptBufferDesc` version, NULL buffers, hash names
without their NUL, flags: **to check (probe, derive)**. The HKDF secret
preparation (its property names, finalization twice, deriving before
finalizing, other KDFs on a finalized secret): **to check (probe,
derive)**; the property names belong to D618 item 5's secret answers.

**4. Composition.** Every KDF output is a Task 36 construction over the
secret's bytes in Windows' byte order (`TRUNCATE` reverses; the others
take the big-endian value: to be confirmed from the run's raw and derived
outputs over the same secret); no new KDF primitive. `SP800_56A_CONCAT`'s
internal hash choice per curve and group (P-521, curve25519, DH) is **to
check (probe, derive)**.

**5. ML-KEM encapsulation** (FIPS 203 Algorithms 20 and 21, through
`ml-kem`): `BCryptEncapsulate` returns a 32-byte secret and the
768/1088/1568-byte ciphertext; `BCryptDecapsulate` returns the secret,
and a ciphertext that does not match yields FIPS 203's implicit-rejection
secret J(z ‖ c) with success (Learn). Size queries (both outputs NULL, one
NULL), short buffers, NULL counters, flags, wrong ciphertext lengths,
public-only keys decapsulating, other key kinds, and the
`KEMSharedSecretLength`/`KEMCiphertextLength` key properties: **to check
(probe, kem)**. Composite-ML-KEM's combiner and ciphertext layout: **to
check (probe, composite)**.

**Amends D579** (item 6's "`BCryptDeriveKey`'s own buffer rules ... are
probed and applied by Task 38"): those rules are this entry's item 3, and
`BCryptDeriveKey` also covers `HKDF` through the secret-handle properties
and `TRUNCATE`, which D579's list did not name.

**What this rules out.** A secret tied to its keys' lifetime; a KDF output
computed over a byte order Windows does not use; a KDF construction other
than Task 36's; ML-KEM decapsulation failing where FIPS 203 and Windows
return the rejection secret.
