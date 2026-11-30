# D582. M9 Task 36: KDF parameter translation: BCryptBufferDesc, each KDF's parameters and order, PBKDF2 and CAPI sizing

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D584, D585
- **Superseded by:** —

**Decision.** `bcrypt.dll` reads `BCryptKeyDerivation`'s parameter list
itself, as Windows' structures and Microsoft's per-KDF table define it,
into a plain parameter set that `crates/cng` validates and hands to D580's
constructions; no length, iteration count, hash or default comes from a
crate's defaults, and no crate error reaches the caller except as a status
chosen here. `BCryptDeriveKeyPBKDF2` and `BCryptDeriveKeyCapi` follow
their documentation. Every point below that Microsoft does not document is
**to check (probe, family)** and is settled by D583's probe before the
code. Recorded in slice 1, before any code.

**Context.** Microsoft's pages, read 2026-11-30: "BCryptKeyDerivation
function" (the per-KDF table of required and optional parameters, the
`KDF_GENERIC_PARAMETER` mappings, `BCRYPT_CAPI_AES_FLAG`, the HKDF flow),
"BCryptDeriveKeyCapi function" (`cbDerivedKey` above twice the hash
output is `STATUS_INVALID_PARAMETER`; hashes over 512 bits are refused;
`dwFlags` "must be set to zero"), "BCryptDeriveKeyPBKDF2 function"
(`hPrf`: "any hashing algorithm opened by using the
BCRYPT_ALG_HANDLE_HMAC_FLAG flag", only algorithms with
`BCRYPT_IS_KEYED_HASH`; `dwFlags` reserved, zero), "BCryptBuffer
structure" (each `KDF_*` type: `KDF_HASH_ALGORITHM` a NUL-terminated
UTF-16 name whose `cbBuffer` "must include the terminating NULL
character"; `KDF_TLS_PRF_SEED` "must be 64 bytes long";
`KDF_ITERATION_COUNT` a `ULONGLONG`; `KDF_KEYBITLENGTH` and
`KDF_HKDF_SALT` not described), "CryptDeriveKey function". The constants are mingw-w64's `bcrypt.h` (llvm-mingw 20261006),
the header D570 names: `BCRYPTBUFFER_VERSION` 0, `KDF_HASH_ALGORITHM` 0x0
to `KDF_HKDF_INFO` 0x14, `BCRYPT_CAPI_AES_FLAG` 0x10.

**1. Structures.** `BCryptBufferDesc`: `ulVersion` u32 at 0, `cBuffers` u32
at 4, `pBuffers` at 8 (16 bytes). `BCryptBuffer`: `cbBuffer` u32 at 0,
`BufferType` u32 at 4, `pvBuffer` at 8 (16 bytes). Guest memory is read
through `ptr.rs`; an unreadable descriptor, array or buffer raises the
access violation Windows raises or returns its status, **to check (probe,
kdf, hazard)**. Rules **to check (probe, kdf)**: `ulVersion` other than 0;
`cBuffers` 0 with or without a NULL list; a NULL `pParameterList` (the
documentation calls it optional) for each KDF; `pBuffers` NULL with
`cBuffers` > 0; `pvBuffer` NULL with `cbBuffer` > 0 and with 0; an unknown
`BufferType`; a type another KDF uses; the same type twice (rejected, the
first or the last kept, or concatenated); whether array order matters
between different types.

**2. Per KDF** (the documentation's table; "required" missing is
**to check (probe, kdf)**, expected `STATUS_INVALID_PARAMETER`):
- *SP800_108_CTR_HMAC*: `KDF_LABEL`, `KDF_CONTEXT`, `KDF_HASH_ALGORITHM`
  required; `KDF_GENERIC_PARAMETER` = Label || 0x00 || Context. The PRF's
  input is D580 item 3's; whether Windows appends `[L]_32` with `L` the
  output length in bits, big-endian, also after a generic parameter, and
  whether `KDF_KEYBITLENGTH` changes `L`: **to check (probe, kdf)**, read
  from outputs for fixed inputs compared host-side with the candidate
  layouts.
- *SP800_56A_CONCAT*: `KDF_ALGORITHMID`, `KDF_PARTYUINFO`,
  `KDF_PARTYVINFO`, `KDF_HASH_ALGORITHM` required, `KDF_SUPPPUBINFO` and
  `KDF_SUPPPRIVINFO` optional (default empty); `OtherInfo` =
  AlgorithmID || PartyUInfo || PartyVInfo {|| SuppPubInfo} {||
  SuppPrivInfo}, each the caller's bytes as given (no length prefix
  added: **to check (probe, kdf)**); the generic parameter replaces the
  whole `OtherInfo`.
- *PBKDF2*: `KDF_HASH_ALGORITHM` and `KDF_SALT` required,
  `KDF_ITERATION_COUNT` optional with default 10000 (documented); the
  generic parameter is the salt. The iteration count is a `ULONGLONG`
  (documented); another size and the value 0: **to check (probe, kdf)**.
- *CAPI_KDF*: `KDF_HASH_ALGORITHM` required; the key secret is hashed
  with it and D580 item 3's CryptDeriveKey construction applied;
  `BCRYPT_CAPI_AES_FLAG` ("the key therefore must be double expanded",
  only valid with CAPI_KDF) forces the 0x36/0x5C expansion. When the
  expansion applies without the flag (output length against the hash
  length) and the flag on another KDF: **to check (probe, kdf)**.
- *TLS1_1_KDF*: `KDF_TLS_PRF_LABEL` and `KDF_TLS_PRF_SEED` required; the
  TLS 1.0/1.1 PRF of D580 item 3 over label || seed. The seed "must be 64
  bytes long" (documented): what other lengths answer, for both TLS KDFs,
  **to check (probe, kdf)**. Whether a
  `KDF_HASH_ALGORITHM` given anyway is refused or ignored: **to check
  (probe, kdf)**.
- *TLS1_2_KDF*: `KDF_TLS_PRF_LABEL`, `KDF_TLS_PRF_SEED` and
  `KDF_HASH_ALGORITHM` required; P_hash over label || seed.
- *HKDF*: `KDF_HKDF_INFO` optional (default empty); the key must first get
  `BCRYPT_HKDF_HASH_ALGORITHM`, then `BCRYPT_HKDF_SALT_AND_FINALIZE` (PRK
  = HMAC(salt, secret), RFC 5869 §2.2: an empty salt is `HashLen` zero
  bytes) or `BCRYPT_HKDF_PRK_AND_FINALIZE` (the secret is the PRK), both
  through `BCryptSetProperty` on the key handle (documented flow).
  Derivation before finalizing, finalizing twice, setting the hash after
  finalizing, a salt property with a NULL or empty input, a PRK shorter
  than the hash length, `KDF_HKDF_SALT` in the parameter list, and the
  hash names accepted: **to check (probe, hkdf)**.

**3. `KDF_HASH_ALGORITHM`'s value** is a NUL-terminated UTF-16 algorithm
name whose size includes the NUL (documented). Which names each KDF
accepts (SHA1, SHA256, SHA384, SHA512, MD5, MD4, MD2, AES-CMAC), what a
size without the NUL or an odd size answers, whether the name is compared
case-insensitively, and the status for an unknown or non-hash name:
**to check (probe, kdf)**. The name is compared as Windows compares it,
never by a crate.

**4. Output sizing.** `*pcbResult` is the number of bytes written
(documented); `cbDerivedKey` 0, a NULL `pbDerivedKey`, a NULL `pcbResult`,
and each KDF's maximum (HKDF's 255 x `HashLen` from RFC 5869; SP 800-108's
counter limit; CAPI_KDF's 2 x hash length; PBKDF2's) are **to check
(probe, kdf, hkdf)**. A request beyond a construction's limit answers
Windows' status, never a crate panic or a truncated output.

**5. `BCryptDeriveKeyPBKDF2`.** `hPrf` is a hash algorithm handle opened
with `BCRYPT_ALG_HANDLE_HMAC_FLAG` (or an HMAC pseudo-handle); the password
is the HMAC key, the salt, iteration count and output as given. A plain
(non-HMAC) handle, a reusable HMAC handle, AES-CMAC, a cipher or KDF
handle, `cIterations` 0, a NULL salt or password with and without a
length, `cbDerivedKey` 0 and `dwFlags`: **to check (probe, pbkdf2)**.
`cIterations` above `u32::MAX`, which `pbkdf2` cannot run and which would
take hours on Windows, returns `STATUS_NOT_SUPPORTED`: a recorded
difference, not observed.

**6. `BCryptDeriveKeyCapi`.** `hHash` is a hash object; its current value
is taken (whether the call finishes or consumes the object, as
CryptDeriveKey does, and what a finished or reusable object gives: **to
check (probe, capi)**); `cbDerivedKey` above twice the digest length is
`STATUS_INVALID_PARAMETER` (documented); `dwFlags` other than 0 (documented
as reserved; its status **to check (probe, capi)**). `hTargetAlg` is
optional: NULL, or an algorithm handle whose algorithm decides the
expansion (D580 item 3) and possibly DES parity: **to check (probe,
capi)**. HMAC objects, AES-CMAC and AES-GMAC objects, and output lengths 0,
1, the digest length, one more, twice it and one more than twice:
**to check (probe, capi)**.

**7. Error precedence.** Where two arguments are wrong at once, the order
of checks for each export (handle, flags, pointers, sizes, parameter
list) is **to check (probe, prec)** for the pairs the probe tries; for
pairs no run fixes, `crates/cng` checks the handle, then the flags, then
NULL pointers, then sizes, then the parameter list (D576 item 3's order
for Task 35's exports), and the entry that applies the run records any
pair it changes.

**What this rules out.** A crate's default salt, iteration count, output
length or hash; parsing a parameter the documentation does not list for
that KDF as if it did; mapping a crate error to a status nobody observed
without saying so; a panic on any guest-controlled length.
