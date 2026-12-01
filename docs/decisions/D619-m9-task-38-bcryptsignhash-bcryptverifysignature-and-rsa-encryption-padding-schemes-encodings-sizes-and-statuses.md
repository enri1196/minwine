# D619. M9 Task 38: BCryptSignHash, BCryptVerifySignature and RSA encryption: padding schemes, encodings, sizes and statuses

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D624, D625, D626
- **Superseded by:** —

**Decision.** `BCryptSignHash` and `BCryptVerifySignature` implement RSA
PKCS#1 v1.5 and PSS, ECDSA, DSA, ML-DSA and Composite-ML-DSA, and
`BCryptEncrypt`/`BCryptDecrypt` implement RSA raw, PKCS#1 v1.5 and OAEP,
with the padding-information structures, flags, encodings, size queries,
short buffers and failure statuses Windows uses. What Learn states is the
starting rule and is probed; every other point is **to check (probe,
family)**. Recorded in slice 1, before any code.

**Context.** Learn, read 2026-12-01: "BCryptSignHash" (pbInput is "the
input to be signed": a hash for DSA, RSA, ECDSA and HashML-DSA, arbitrary
data for pure ML-DSA; a NULL pbOutput is a size query; flags
`BCRYPT_PAD_PKCS1`, `BCRYPT_PAD_PSS`, `BCRYPT_PAD_PQDSA`; "When dwFlags is
0, this parameter [pPaddingInfo] must be NULL"; statuses
`STATUS_INVALID_PARAMETER`, `STATUS_INVALID_HANDLE`, `STATUS_NO_MEMORY`,
`STATUS_NOT_SUPPORTED`, `STATUS_BUFFER_TOO_SMALL`);
`BCRYPT_PKCS1_PADDING_INFO` (a NULL `pszAlgId` adds no OID to the
DigestInfo; verification "fails unless this member is NULL" when the
signature has no OID); `BCRYPT_PQDSA_PADDING_INFO` (pbCtx/cbCtx, cbCtx
below 256, NULL pbCtx with cbCtx 0; a NULL `pszPrehashAlgId` selects pure
ML-DSA, otherwise an approved SHA-2, SHA-3 or SHAKE identifier; a NULL
pPaddingInfo equals pure with an empty context); "BCryptEncrypt"
(asymmetric flags `BCRYPT_PAD_NONE` — "The size of the plaintext ... must
be a multiple of the algorithm's block size" —, `BCRYPT_PAD_OAEP` with
`BCRYPT_OAEP_PADDING_INFO`, `BCRYPT_PAD_PKCS1` with pPaddingInfo unused;
pbInput and pbOutput may be equal). SDK `bcrypt.h`: `BCRYPT_PAD_NONE` 1,
`PKCS1` 2, `OAEP` 4, `PSS` 8, `PKCS1_OPTIONAL_HASH_OID` 0x10 ("//
BCryptVerifySignature"), `PQDSA` 0x20, `BCRYPT_MLDSA_EXTERNAL_MU` 0x40;
`BCRYPT_PSS_PADDING_INFO` {pszAlgId, cbSalt}, `BCRYPT_OAEP_PADDING_INFO`
{pszAlgId, pbLabel, cbLabel} (16 and 24 bytes on x64).

**1. RSA signatures.**
- PKCS#1 v1.5 (RFC 8017 §8.2, EMSA-PKCS1-v1_5 §9.2): the DigestInfo
  prefix of each hash identifier Windows accepts (MD2, MD4, MD5, SHA1,
  SHA256, SHA384, SHA512, SHA3-*, others **to check (probe, rsasign)**),
  the hash length checked against it, a NULL `pszAlgId` signing the bare
  input up to k − 11 bytes. Deterministic: the run's signatures over the
  fixture keys are expected byte-for-byte.
- PSS (RFC 8017 §8.1, EMSA-PSS §9.1, MGF1 with the same hash): `cbSalt`
  from 0 to emLen − hLen − 2, the hash identifiers accepted, a NULL
  `pszAlgId`, a salt mismatch at verification.
- Flags 0, a NULL padding structure with `BCRYPT_PAD_PKCS1`, combined
  flags, `BCRYPT_PAD_PKCS1_OPTIONAL_HASH_OID` at signing and at
  verification (a DigestInfo-less signature verified with an identifier),
  RSA_SIGN against RSA keys, public-only keys: **to check (probe,
  rsasign)**.

**2. ECDSA.** The output is r ‖ s, each the curve order's byte width
(32, 48, 66 for P-521), big-endian (expected; Learn does not say): **to
check (probe, eccsign)**. Hash lengths 0 to 200 bytes (FIPS 186-5 §6.4:
the leftmost bits of the hash, `ecdsa`'s truncation), whether Windows
signs deterministically (RFC 6979) or with a random nonce (two signatures
compared), whether verification accepts the high-S twin (n − s) and r = 0,
signature lengths ±1, flags and a padding structure: **to check (probe,
eccsign)**. Generic-curve keys (secP256k1, brainpoolP384r1, nistP192)
follow the same rules.

**3. DSA.** FIPS 186-2 for 512 to 1024-bit keys (N = 160, SHA-1-sized
input), FIPS 186-3 above (N from cbGroupSize). Which hash lengths each
accepts (shorter, longer, truncated), the 2·N/8-byte r ‖ s output, a
random or deterministic nonce: **to check (probe, dsasign)**.

**4. ML-DSA** (FIPS 204). Pure signing with and without a context;
HashML-DSA with each `pszPrehashAlgId` (SHA256, SHA384, SHA512, SHA3-256,
SHA3-512, SHAKE128, SHAKE256; SHA1, MD5 refused?) and the hash length
checked against it; `BCRYPT_MLDSA_EXTERNAL_MU` with a 64-byte μ; context
lengths 255 and 256; hedged or deterministic signing (Learn does not say;
two signatures compared); verification of a pure signature as pre-hash and
the reverse; the 2420/3309/4627-byte signature sizes and size queries:
**to check (probe, mldsa)**. The context string and pre-hash structure are
FIPS 204 Algorithms 2 to 5 (`ml-dsa`, D617 item 3).

**5. Composite-ML-DSA.** Signature sizes, contexts, pre-hash and the
draft revision's message representative: **to check (probe,
composite)**.

**6. Verification statuses.** A wrong signature is
`STATUS_INVALID_SIGNATURE` (0xC000A000) for every scheme? A wrong-length
signature, a wrong key kind (an ECDH key, an AES key), a public-only key
signing: **to check (probe, rsasign, eccsign, dsasign, mldsa, keyops)**.

**7. RSA encryption.**
- `BCRYPT_PAD_NONE`: raw RSA (RFC 8017 §5.1.1 RSAEP) on a k-byte input
  below n; inputs shorter or longer than k, ≥ n, and flags 0 (r3 succeeds
  with flags 0): **to check (probe, rsaenc)**. Deterministic outputs.
- `BCRYPT_PAD_PKCS1` (RSAES-PKCS1-v1_5, §7.2): up to k − 11 bytes; a
  decryption that finds no valid block — the status, and whether Windows
  answers as RFC 8017 §7.2.2's note and the implicit-rejection drafts
  advise or with a plain error — **to check (probe, rsaenc)**.
- `BCRYPT_PAD_OAEP` (RSAES-OAEP, §7.1): hash identifiers (SHA1 to SHA512,
  MD5 and SHA3 **to check**), labels (NULL label with a length), the k −
  2hLen − 2 limit, a wrong label at decryption.
- Size queries, short outputs, in-place operation, a stray pbIV (r3
  accepts it), combined flags, public-only keys decrypting: **to check
  (probe, rsaenc)**.

**8. Argument order** of SignHash, VerifySignature, Encrypt and Decrypt on
asymmetric keys against D608's common checks: **to check (probe, prec)**.
Pointer faults (unmapped input, padding structure, `pszAlgId`, output)
raise or answer as Windows does: **to check (probe, hazard)**.

**What this rules out.** DER-encoded ECDSA or DSA signatures; a padding
default Windows does not use; a crate's error text or status mapping in
place of Windows'; accepting a signature Windows rejects (high-S, wrong
length) or the reverse without a recorded difference.
