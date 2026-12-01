# D593. M9 Task 36: slice 2c as built: multi-hash element blocks and operation order, the KDF key layout, the compositions r4 settles, and caller memory touched before allocation (amends D581, D584, D585, D586)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D610
- **Superseded by:** —

**Decision.** Slice 2c implements `BCryptCreateMultiHash`,
`BCryptProcessMultiOperations`, `BCryptDeriveKeyPBKDF2`,
`BCryptDeriveKeyCapi`, `BCryptKeyDerivation` and the KDF-key extension
(`BCryptGenerateSymmetricKey` and `BCryptDestroyKey` for the seven key
derivation algorithms, D579 item 2) on the rules D584, D585 and D592
froze, and settles the points they left to the code: four compositions
that native run r4 shows and no entry stated (item 3), the order of checks
where a run shows one argument wrong at a time (items 1 and 2), the object
layouts as built (items 1 and 2), the answers no run observed (item 4),
and how `bcrypt.dll` keeps a fault in caller memory from leaking a heap
block (item 5, which fixes the leak slice 2b reported). Recorded in slice
2c, before its code was committed; every value item 3 names was checked
against r4's lines in a scratch host test before this entry, and the host
tests (`crates/cng/src/kdf_tests.rs`) replay them.

**1. Multi-hash objects** (amends D581 item 6, D584 item 9; D586 item 5's
element block).
- *Layout.* The caller's buffer or the provider block (`MultiObjectLength`'s
  total, the shortest buffer the total less 22, D592 item 7) holds only the
  48-byte header: kind `MULTI`, `COUNT` the element count, `USED` 48,
  `BLOCK` one process-heap block of `n` element states at a stride of the
  state type's size (a multiple of its alignment), each built from the
  secret like a single hash's state. The object is always reusable
  (`IsReusableHash` 1, r4's `x3props-multi-*`); `ProviderHandle` is the
  algorithm handle, or the provider object for a pseudo-handle.
  `BCryptDestroyHash` wipes and frees the `n` states, then wipes the header.
- *`BCryptCreateMultiHash`'s order:* the handle (`STATUS_INVALID_HANDLE`);
  `nHashes` and the 64-bit total (D584 item 9); the flags; `phHash`; the
  buffer; then the algorithm (D592 item 7) and the secret (D584 item 3's
  rules; HMAC's NULL secret with a length raises the access violation).
  D584 item 9 put the first group before the algorithm; their order among
  themselves is minwine's (r4 shows one wrong at a time).
- *`BCryptProcessMultiOperations`.* After the handle and the arguments
  (D584 item 9), the array is read once to check it, in order: the first
  operation that names an index past the elements (a success with nothing
  applied, D584 item 1) or is refused (`STATUS_INVALID_PARAMETER`) decides
  the call. r4 shows each case alone; an array with both answers as its
  first such operation does. Then the operations run in order, each read
  and checked again before it touches an element (the array is the
  program's memory and may change). Data is copied to a 1 KiB stack buffer
  outside the busy word; a finish takes a clone's value, writes it, then
  resets the element (D586 item 6). A NULL buffer with a length raises the
  access violation at its operation, the earlier ones applied; Windows'
  application of a later operation after a fault stays D584 item 9's
  recorded difference (`m9_bcrypt_hash` masks `e2=` of the two lines).

**2. KDF keys** (amends D581 item 7, D586 item 5).
- *Layout.* The 48-byte header (tag `KEY`, kind `KDF_KEY`, the algorithm,
  flags `PROVIDER_ALLOCATED`, `HKDF_FINAL`, `HKDF_PRK_IS_SECRET`, the busy
  word, `USED` 128, the provider, `BLOCK` the secret's process-heap block of
  its exact length or 0 for an empty secret, `COUNT` its length, `EXTRA` the
  HKDF PRF's code), then at offset 48 the PRK's length and at 64 the PRK
  (at most 64 bytes) `HkdfSaltAndFinalize` computes; 128 bytes, inside the
  shortest buffer of 672 (D585 item 4).
- *`BCryptGenerateSymmetricKey`'s order:* the handle; the class (a hash
  algorithm `STATUS_NOT_SUPPORTED`, D585 item 4; ciphers and every other
  class `STATUS_NOT_IMPLEMENTED` until Tasks 37 and 38, D579 item 2);
  `phKey`; the buffer; the flags; the secret. `BCryptDestroyKey` answers
  `STATUS_INVALID_HANDLE` for anything that is not a live key.
- *HKDF's names on the other KDF keys* are accepted and stored, as r4's
  `hkdf-on-pbkdf2-key` shows, and change nothing those keys derive (not
  observed beyond the statuses).
- *`BCryptKeyDerivation`* copies the key's secret (or HKDF's PRK) under
  the busy word and derives without it (D586 item 6). `BCryptSetProperty`
  computes HKDF's PRK from the salt outside the word and commits it under
  the word.

**3. Compositions r4 settles** (each reproduces r4's lines; amends D585
items 1 and 3, D586 item 4):
- *`BCryptDeriveKeyCapi`'s expansion on a keyed object* hashes `B1` and
  `B2` with a fresh object of the same algorithm and open keyed with
  nothing: HMAC with an empty key (`gaps-capi-hmac-sha1`, `-sha256`,
  `-md5`, `x3kdf-capi-hmac-SHA3-256`), KMAC with an empty key and `L` the
  digest length (`x3kdf-capi-KMAC128`). This replaces D585 item 3's "an
  HMAC object's expansion uses the plain hash (not observed)", which r4's
  values refute; the plain hash and the HMAC keyed with the object's
  secret give other bytes. The SHA-3 hashes and SHAKE expand with
  themselves (`x3kdf-capi-SHA3-*`, `-SHAKE128`).
- *SP800_56A_CONCAT and CAPI_KDF with an XOF name* hash with the XOF at
  its default length (`HashDigestLength`), KMAC keyed with nothing
  (`x3kdf-hashname-SP800_56A_CONCAT-KMAC128`, `-CAPI_KDF-KMAC128`);
  SHAKE and CSHAKE agree as D592 item 8 says.
- *KMAC as PBKDF2's PRF* (D592 item 8 accepts it) is `KMAC(K = password,
  X = salt || INT(i), L = 8 x HashDigestLength, S = "")`
  (`x3kdf-pbkdf2-kmac128`, `-kmac256`, `-pseudo-kmac128`). PBKDF2 still runs
  through `pbkdf2::pbkdf2` (D586 item 4), over a small adapter type that
  gives `crates/cng`'s KMAC the crate's `KeyInit`, `Update` and
  `FixedOutput` traits; it is not a second PBKDF2.
- *SP800_108's `KDF_KEYBITLENGTH` not a whole number of bytes* (D592 item
  8: `ceil(L / 8)` bytes): `[L]_32` encodes `L` itself and the bits of the
  last byte past `L` are cleared (`gaps-keybitlength-7` and `-9`).

**4. Answers no run observed** (minwine's, each the nearest observed
rule; none is a success where Windows might fail):
- HKDF over AES-CMAC: `HkdfSaltAndFinalize` takes an empty salt (16 zero
  bytes, RFC 5869's `HashLen` rule) or one of 16, 24 or 32 bytes, else
  `STATUS_INVALID_PARAMETER`; with `HkdfPrkAndFinalize` the secret must be
  such a key at derivation (`STATUS_INVALID_PARAMETER`), D585 item 5's
  AES-CMAC key rule.
- `BCryptSetProperty` on a KDF key: nonzero flags `STATUS_INVALID_PARAMETER`,
  any name but the three HKDF ones `STATUS_NOT_SUPPORTED`, a NULL salt
  with a length raises the access violation (the salt is read).
- `BCryptDeriveKeyCapi` on AES-GMAC: at most 16 bytes, as AES-CMAC (D592
  item 8); neither MAC expands, an AES target included (there is no hash to
  expand with). SHA3-256/384/512 count as "not SHA-2" in the AES rule.
- `hTargetAlg` that is not a live algorithm handle or pseudo-handle is "not
  AES", never an error (D585 item 3 lets any algorithm handle through).
- SP800_56A_CONCAT: a NULL hash-name buffer is `STATUS_INVALID_PARAMETER`
  whatever its length (`kdf-list-SP800_56A_CONCAT-last-pv-null`); its
  supplementary parts count as parts for the generic-parameter rule.
  Every other NULL buffer with a length raises the access violation when
  read: an integer or a hash name during the checks, any other buffer
  after them.
- SP800_108's default `L` is `8 x cbDerivedKey` in 32 bits (it wraps above
  512 MiB, which no run tried).

**5. Caller memory is touched before anything is allocated.** A fault in
caller memory unwinds through `bcrypt.dll` to the program's handler
(D586 item 6), so a heap block allocated before it would leak, with key
material in it. Every export that allocates first reads one byte of each
page of the caller's input ranges, and reads and writes back one byte of
each page of the caller's output and object ranges, so the fault comes
before the allocation: `BCryptCreateHash` (the KMAC key and the caller's
buffer), `BCryptSetProperty` on CSHAKE and KMAC objects (the new N or S),
`BCryptDuplicateHash` (the new buffer), `BCryptCreateMultiHash`,
`BCryptGenerateSymmetricKey`, `BCryptKeyDerivation` and
`BCryptDeriveKeyPBKDF2` (inputs and output). This fixes slice 2b's
reported leak. The derivations copy their inputs into one process-heap
block, wiped and freed after, so the caller's output never aliases an
input the composition reads. What remains is another thread unmapping a
range between the touch and the copy: a leaked block, never undefined
behaviour, and the program's own race.

**What this rules out.** The plain hash in `BCryptDeriveKeyCapi`'s
expansion of a keyed object; a second PBKDF2 for KMAC; a heap block
allocated before the caller's ranges were touched; an element state in the
caller's buffer; a success stub for cipher keys.
