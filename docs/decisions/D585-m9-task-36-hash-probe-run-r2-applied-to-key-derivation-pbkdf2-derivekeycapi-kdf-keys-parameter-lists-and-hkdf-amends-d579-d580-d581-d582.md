# D585. M9 Task 36: hash probe run r2 applied to key derivation: PBKDF2, DeriveKeyCapi, KDF keys, parameter lists and HKDF (amends D579, D580, D581, D582)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D591, D592, D593
- **Superseded by:** —

**Decision.** Task 36 freezes the key derivation answers from native run
r2 of `m9_bcrypt_hash_probe` (build 26100; families `pbkdf2`, `capi`,
`kdfkey`, `kdf`, `hkdf`, `prec`; the runs, and r2 as the base with r1 and
r3 as history, are D584's) for every point D579 item 4, D580 item 3, D581
item 7 and D582 marked "to check". r3 (build 20348) differs from r2 on two
key derivation lines, `kdf-list-SP800_56A_CONCAT-last-cb0` and
`hkdf-order-props`; items 5 and 6 take 26100's answer for the first and
record minwine's answer for the second. Each composition below reproduces
the filed outputs bit for bit (a scratch check before any code, then the
host tests of D583 item 2, which parse r2's stdout). The SHA-3 family's
names in these calls are D591's. Recorded in slice 2 and revised in slice
2a (the D587 re-base) before it was committed, before the code.

**1. The compositions as Windows computes them** (D580 item 3's open
points, all reproduced from r2's outputs, which equal r3's on every line
used):
- *SP800_108_CTR_HMAC*: `K(i) = PRF(K_IN, [i]_32 || Label || 0x00 ||
  Context || [L]_32)`, `i` from 1, both integers big-endian, `L` the
  output length in bits; `KDF_GENERIC_PARAMETER` replaces
  `Label || 0x00 || Context` (`kdf-sp800-108-generic` equals the parts,
  `-generic-no-nul` differs). The PRF is HMAC over the named hash or
  AES-CMAC keyed with the secret (`kdf-hashname-SP800_108_CTR_HMAC-AES-CMAC`).
- *SP800_56A_CONCAT*: `H([i]_32 || Z || AlgorithmID || PartyUInfo ||
  PartyVInfo || SuppPubInfo || SuppPrivInfo)`, the parts in that order
  whatever the array order (`supp-reversed`), no length prefixes;
  `KDF_GENERIC_PARAMETER` replaces the whole OtherInfo. Outputs are
  prefixes of longer ones (`kdf-out-*-cb1 same=yes`).
- *TLS1_1_KDF*: RFC 2246's PRF, `P_MD5(S1) XOR P_SHA1(S2)` over
  `label || seed`, halves sharing the middle byte of an odd secret
  (`kdf-tls11-secret47`). *TLS1_2_KDF*: `P_<PRF>(secret, label || seed)`,
  the PRF HMAC over the named hash or AES-CMAC.
- *CAPI_KDF and `BCryptDeriveKeyCapi`*: with `H` the `k`-byte hash value
  and `n` the output length, the key is the first `n` bytes of `H`,
  unless `n > k`, or the AES rule applies (below); then it is the first
  `n` bytes of `Hash(B1) || Hash(B2)`, `B1` and `B2` 64 bytes of 0x36 and
  0x5C with their first `k` bytes XORed with `H`, 64 bytes for SHA-384
  and SHA-512 too (`kdf-capi-SHA512-128`). The AES rule: the hash is not
  SHA-256, SHA-384 or SHA-512, `n` is 16, 24 or 32, and either
  `BCRYPT_CAPI_AES_FLAG` was given (`BCryptKeyDerivation`) or
  `hTargetAlg` is an AES algorithm handle or pseudo-handle
  (`BCryptDeriveKeyCapi`; `capi-target-SHA1-AES-16` expands,
  `-AES-8` and `-3DES-16` do not, `kdf-capi-aesflag-SHA1-20` does not).
  No DES parity is applied for DES targets. HMAC objects give the prefix
  of the HMAC value (`capi-keyed-hmac-sha1`); an AES-CMAC object its MAC.
- *HKDF*: RFC 5869, Extract `PRK = PRF(salt, IKM)` (an empty salt is
  `HashLen` zero bytes) and Expand over the same PRF; the PRF is HMAC over
  SHA-1/256/384/512 or AES-CMAC. A PRK shorter than `HashLen` is accepted
  (`hkdf-prk16`), so Expand is a composition over the PRF (D580 item 3's
  condition is met); D586 moves the `hkdf` crate to a test cross-check.

**2. `BCryptDeriveKeyPBKDF2`** (`pbkdf2-*`, `prec-pbkdf2`). The arguments
come before the handle, even a NULL one: nonzero `dwFlags`,
`cIterations` 0, a NULL `pbDerivedKey` or `cbDerivedKey` 0, a NULL salt
or password with a length are `STATUS_INVALID_PARAMETER`; NULL with
length 0 is the empty salt or password. Then `hPrf`: NULL, a cipher or
KDF algorithm handle, a plain (non-HMAC) hash handle or pseudo-handle
`STATUS_INVALID_HANDLE`; HMAC handles (reusable and pseudo included)
work; AES-CMAC keys the PRF with the password, which must be 16, 24 or
32 bytes (else `STATUS_INVALID_PARAMETER`); AES-GMAC refuses a password
of another length with `STATUS_INVALID_BUFFER_SIZE`, and minwine answers
`STATUS_REQUEST_OUT_OF_SEQUENCE` for one of a valid length (not observed;
it has no nonce; **to check (probe, gaps)**, `gaps-pbkdf2-gmac`). RFC 6070 and RFC 7914 outputs match; output lengths 1
to 1000 work. Counts above `u32::MAX` stay D582 item 5's
`STATUS_NOT_SUPPORTED`.

**3. `BCryptDeriveKeyCapi`** (`capi-*`): `hHash` NULL or an algorithm
handle `STATUS_INVALID_HANDLE`; then nonzero flags (0x10 included), a
NULL output, `cbDerivedKey` 0 or above twice the digest length
`STATUS_INVALID_PARAMETER`, all before the object's state (the size check
answers the same on a finished object); then a multi-hash or finished
non-reusable object `STATUS_INVALID_HANDLE`, AES-GMAC without a nonce
`STATUS_REQUEST_OUT_OF_SEQUENCE`. The call takes the current value as a
finish does: a non-reusable object is then finished, a reusable one
restarts (`capi-state reusable-finished`, `fresh`); a refused call
changes nothing. `hTargetAlg` may be NULL or any algorithm handle; only
AES matters (item 1). An AES-CMAC object asked for more than 16 bytes
has no hash to expand with: `STATUS_NOT_SUPPORTED` (not observed). An
HMAC object's expansion uses the plain hash (not observed). Both are
**to check (probe, gaps)** (`gaps-capi-*`).

**4. KDF keys** (D581 item 7, `kdfkey-*`; the D579 extension).
- `BCryptGenerateSymmetricKey` on a KDF algorithm handle or pseudo-handle
  (0x321 to 0x371, 0x391): the handle as for hashes (NULL
  `STATUS_INVALID_HANDLE`); a hash algorithm `STATUS_NOT_SUPPORTED`
  (`kdfkey-handles sha256`); ciphers and the other classes stay
  `STATUS_NOT_IMPLEMENTED` until Tasks 37 and 38 (D579 item 2). NULL
  `phKey`, a NULL buffer with a length, nonzero flags
  `STATUS_INVALID_PARAMETER`; the shortest buffer is the padding to the
  16-aligned handle plus 672 bytes (`ObjectLength` 702 minus 30,
  `kdfkey-min-*`), shorter `STATUS_BUFFER_TOO_SMALL`; a NULL `pbSecret`
  (with length 0 too) or `cbSecret` above 2048 `STATUS_INVALID_PARAMETER`;
  a non-NULL secret of length 0 works.
- Properties: `AlgorithmName`, `ProviderHandle` (the algorithm handle, or
  the provider object for a pseudo-handle), `KeyLength` and `KeyStrength`
  (both the secret's length in bits), `PrimitiveType` (7); every other
  property, `ObjectLength` and the three HKDF names included,
  `STATUS_NOT_SUPPORTED`. Windows writes past `AlgorithmName`'s value on
  KDF keys as on KDF algorithm handles (`b-past=all`); D578's
  observed-only difference covers both.
- `BCryptDestroyKey`: NULL, a hash or an algorithm handle, a destroyed key
  `STATUS_INVALID_HANDLE`. A key outlives its algorithm handle.

**5. `BCryptKeyDerivation`** (D582 items 1 to 4, `kdf-*`, `prec-kdf`).
- Order: the key handle (NULL, an algorithm or a hash handle
  `STATUS_INVALID_HANDLE`; a pseudo-handle value faults), then `dwFlags`
  (0, or 0x10 for CAPI_KDF only; anything else
  `STATUS_INVALID_PARAMETER`), a NULL `pcbResult`, a NULL `pbDerivedKey`
  or `cbDerivedKey` 0 (`STATUS_INVALID_PARAMETER`). SP800_108_CTR_HMAC,
  PBKDF2 and CAPI_KDF then store 0 in `*pcbResult` before reading the list
  (`res=0` on their later failures); the others leave it untouched until
  success, when it receives the length written.
- The list: `ulVersion` is ignored; a NULL list or `cBuffers` 0 is an
  empty list; a NULL `pBuffers` with buffers, or a NULL `pvBuffer` that is
  read, faults; unknown types and other KDFs' types are ignored; array
  order does not matter; of two buffers of one type the first counts
  (`hkdf-tc1-info-split` equals HKDF with the first half of the info);
  a buffer of length 0 is present and empty.
- `KDF_HASH_ALGORITHM` names are compared exactly (`sha256`, `SHA256 `,
  the empty name unknown, `STATUS_NOT_SUPPORTED`), each KDF reading the
  value its own way:
  - SP800_108_CTR_HMAC, PBKDF2 and CAPI_KDF: `cbBuffer` must be even and
    nonzero (else `STATUS_INVALID_PARAMETER`); the name is the units
    before the first NUL within it (a value without its NUL works);
  - SP800_56A_CONCAT: the name is the units before the first NUL within
    `cbBuffer`, which may be odd and need not hold the NUL
    (`kdf-hashsize-SP800_56A_CONCAT-minus2`, `-minus1`, `-plus1`,
    `-plus2` all derive with SHA256); `cbBuffer` 0 is the empty name,
    `STATUS_NOT_SUPPORTED` (`kdf-list-SP800_56A_CONCAT-last-cb0`; 20348,
    r3, read past `cbBuffer` to the NUL and derived); a NULL `pvBuffer`
    is `STATUS_INVALID_PARAMETER` (`-last-pv-null`). Which units a
    1-byte `cbBuffer` holds: **to check (probe, gaps)**
    (`gaps-56a-hash-cb-*`); until then a trailing odd byte is ignored;
  - TLS1_2_KDF: the NUL must lie within `cbBuffer` (else
    `STATUS_INVALID_PARAMETER`, odd lengths allowed); the empty name means
    SHA256.
  Accepted hashes: SP800_108 and PBKDF2 SHA1/256/384/512, MD5, MD4, MD2,
  AES-CMAC; SP800_56A and CAPI_KDF the same but AES-CMAC, which is
  `STATUS_INVALID_PARAMETER`; TLS1_2 SHA256/384/512 and AES-CMAC (SHA1,
  MD5 `STATUS_NOT_SUPPORTED`). An AES-CMAC PRF needs a 16, 24 or 32-byte
  secret, else `STATUS_INVALID_PARAMETER` (PBKDF2's "password" is).
- Per KDF (missing required parameters `STATUS_INVALID_PARAMETER`):
  - SP800_108_CTR_HMAC: nothing required; the hash defaults to SHA256,
    label and context to empty (a NULL list derives with all three
    defaults); a generic parameter with a label or context
    `STATUS_INVALID_PARAMETER`; `KDF_KEYBITLENGTH` must be 4 bytes (8 is
    `STATUS_INVALID_PARAMETER`) and sets `L`; the output is then `L / 8`
    bytes (`keybitlength4`: 32 bytes written for a 64-byte request). An
    `L / 8` of 0 or above `cbDerivedKey` is `STATUS_INVALID_PARAMETER`
    (not observed; with an `L` that is not a whole number of bytes,
    **to check (probe, gaps)**, `gaps-keybitlength-*`).
  - SP800_56A_CONCAT: AlgorithmID, PartyUInfo, PartyVInfo and the hash
    required, unless a generic parameter replaces the first three; both
    a generic parameter and parts `STATUS_INVALID_PARAMETER` (not
    observed; **to check (probe, gaps)**, `gaps-56a-generic-*`); the
    supplementary parts optional.
  - PBKDF2: the hash required; the salt optional (empty), the generic
    parameter the salt (both given `STATUS_INVALID_PARAMETER`, not
    observed; **to check (probe, gaps)**,
    `gaps-pbkdf2-generic-and-salt`); `KDF_ITERATION_COUNT` exactly 8 bytes (4 is
    `STATUS_INVALID_PARAMETER`), 0 `STATUS_INVALID_PARAMETER`, default
    10000.
  - CAPI_KDF: the hash required; `cbDerivedKey` above twice its length
    `STATUS_INVALID_PARAMETER`.
  - TLS1_1_KDF: label and seed required, the seed any length (0, 16, 63,
    65 work: Microsoft's "must be 64 bytes" is not enforced), the label's
    bytes as given (a NUL counted), a hash ignored. TLS1_2_KDF: label,
    seed and hash required.
  - HKDF: only `KDF_HKDF_INFO` is read (optional); `KDF_HKDF_SALT`, a hash
    and a generic parameter are ignored. Deriving before finalizing is
    `STATUS_INVALID_PARAMETER`; more than 255 x `HashLen` bytes
    `STATUS_UNSUCCESSFUL` (0xC0000001; 8160 works for SHA-256, 8161 not).
- No other KDF has an output limit within 8192 bytes (`kdf-out-*-cb8192`).

**6. HKDF's properties** (`hkdf-*`). `BCryptSetProperty` on a KDF key, in
this order: `HkdfHashAlgorithm` (a NUL-terminated name within an even
`cbInput`, else `STATUS_INVALID_PARAMETER`; SHA1, SHA256, SHA384, SHA512
and AES-CMAC exactly, others `STATUS_NOT_SUPPORTED`; it may be set again
until finalized), then `HkdfSaltAndFinalize` (any salt, NULL with 0 the
empty salt) or `HkdfPrkAndFinalize` (input NULL with 0 only, else
`STATUS_INVALID_PARAMETER`; the secret is the PRK). Any of the three
after finalizing is `STATUS_INVALID_PARAMETER`.
- *Finalizing without a hash.* 26100 raises an access violation for
  `HkdfSaltAndFinalize` with a 13-byte salt before any hash was set (r2
  `hkdf-order-props salt-no-hash=exc:0xc0000005`); the key stays usable
  and unfinalized (`hkdf-order-derive-after-salt-no-hash` is
  `STATUS_INVALID_PARAMETER`, as before). The key and the salt are valid
  memory, so the fault comes from inside 26100's `bcrypt.dll`, not from
  an argument check. minwine answers `STATUS_INVALID_PARAMETER` and changes
  nothing: the answer every other out-of-order HKDF call gets on 26100
  and the one 20348 gave for this call (r3). It is a recorded difference
  from the target build; a program that works on 26100 cannot reach the
  call without an exception handler. `HkdfPrkAndFinalize` without a hash,
  an empty salt, and a salt after a refused hash name are **to check
  (probe, gaps)** (`gaps-hkdf-no-hash-*`); if 26100 faults on all of
  them, the entry applying that run decides whether minwine raises the
  fault instead.
- The names are accepted on every KDF key (`hkdf-on-pbkdf2-key`) and
  change   `BCryptGetProperty` answers none of them. On a KDF algorithm handle
  they are `STATUS_INVALID_HANDLE` (`hkdf-on-alg`).

**What this rules out.** Any 20348 answer where 26100 differs (the HKDF
fault above is a recorded difference, not a 20348 rule); Microsoft's
documented 64-byte TLS seed rule and required SP800_108 parameters where
Windows accepts otherwise; the `hkdf`
crate's PRK length rule; a KDF default taken from a crate; a CMAC or
HKDF output nobody observed presented as observed.
