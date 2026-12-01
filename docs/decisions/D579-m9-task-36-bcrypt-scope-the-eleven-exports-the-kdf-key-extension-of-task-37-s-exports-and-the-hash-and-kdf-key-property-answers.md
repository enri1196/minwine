# D579. M9 Task 36: bcrypt scope: the eleven exports, the KDF-key extension of Task 37's exports, and the hash and KDF-key property answers

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D584, D585, D590, D591, D608, D620
- **Superseded by:** —

**Decision.** Task 36 implements, in the guest `bcrypt.dll`, its eleven
exports of plan Appendix B (D568 item 1) for every hash-interface and
key-derivation algorithm of the frozen matrix (`docs/m9-cng-matrix.tsv`,
D574), and three named extensions of exports other tasks own:
`BCryptGenerateSymmetricKey` and `BCryptDestroyKey` for the seven key
derivation algorithms only (Task 37 stays their owner), and the hash-handle
and KDF-key-handle answers of `BCryptGetProperty` and `BCryptSetProperty`
(Task 35 stays their owner). The user decided the KDF-key extension on
2026-11-30, so that `BCryptKeyDerivation` is guest-tested in this task.
Recorded in slice 1, before any code of the task. Points Windows does not
document are marked **to check (probe, family)** and are settled by
`m9_bcrypt_hash_probe` (D583) before the code that depends on them.

**Context** (slice 0, `master` at 6781691; Task 36's execution record and
`target/m9/task-36/orientation.md`):
- The ledger gives Task 36 eleven `bcrypt.dll` rows: BCryptCreateHash,
  BCryptCreateMultiHash, BCryptDeriveKeyCapi, BCryptDeriveKeyPBKDF2,
  BCryptDestroyHash, BCryptDuplicateHash, BCryptFinishHash, BCryptHash,
  BCryptHashData, BCryptKeyDerivation and BCryptProcessMultiOperations,
  the same names as Appendix B.
- `BCryptKeyDerivation` takes a key handle made by
  `BCryptGenerateSymmetricKey` on a key derivation algorithm handle
  ("BCryptKeyDerivation function", Remarks, read 2026-11-30). Both
  `BCryptGenerateSymmetricKey` and `BCryptDestroyKey` are Task 37's
  (Appendix B). Appendix B says shared exports have one owner and clearly
  named extensions.
- Task 35 left `BCryptGetProperty` and `BCryptSetProperty` `partial`:
  hash, key and secret handles are Tasks 36 to 38's (D576's "What this
  rules out", Task 35's close-out limitations).
- Native run r2 already showed, on a SHA256 hash handle,
  `ObjectLength` `STATUS_NOT_SUPPORTED`, `AlgorithmName` `SHA256`,
  `HashDigestLength` 32 and `ProviderHandle` equal to the algorithm handle
  (`types-hash-props`), and that a hash outlives its algorithm handle
  (`hazard-hash-outlives-alg`, D574 item 7).

**1. The eleven exports.** All of them, for the algorithms of item 3, with
Windows' argument checks, statuses and sizes (D581, D582). `exports.def`
gains each name in the slice that implements it, never earlier (D568
item 3). Each `api/status.txt` row moves only as far as its tests show.

**2. Named extensions** (owners unchanged; noted in
`docs/m9-scope-rules.tsv` as comment lines, so the ledger's owner column
does not change):
- `BCryptGenerateSymmetricKey` on one of the seven key derivation
  algorithm handles (or their pseudo-handles 0x321 to 0x371 and 0x391;
  0x381 is XTS-AES, a cipher) makes
  a KDF key (D581 item 7). On any other algorithm it returns
  `STATUS_NOT_IMPLEMENTED` until Task 37 extends it: no success stub
  (invariant 5), and no cipher key is invented. `BCryptDestroyKey`
  destroys a KDF key; a handle that is not a KDF key answers as a wrong
  handle (`STATUS_INVALID_HANDLE`, D574 item 7) until Task 37 adds cipher
  keys. Their `api/status.txt` rows are `partial`, with the reason "KDF
  algorithms only (Task 36 extension, D579); ciphers Task 37".
- The KDF key object's first words (tag, kind, algorithm) are the shared
  key contract Task 37 extends to ciphers and Task 38 to asymmetric keys
  (D581 item 7); Task 37 owns that common layout from then on.
- `BCryptGetProperty` and `BCryptSetProperty` gain hash-handle answers
  (single and multi-hash objects) and KDF-key answers (item 4). They stay
  `partial` until cipher keys and secrets exist (Tasks 37 and 38).

**3. Algorithms.** The nine hash-interface algorithms of the matrix
(SHA256, SHA384, SHA512, SHA1, MD5, MD4, MD2, AES-GMAC, AES-CMAC) and its
seven key derivation algorithms (SP800_108_CTR_HMAC, SP800_56A_CONCAT,
PBKDF2, CAPI_KDF, TLS1_1_KDF, TLS1_2_KDF, HKDF). An open with
`BCRYPT_ALG_HANDLE_HMAC_FLAG` gives the HMAC variant where the matrix's
`open` records accept it (every hash but AES-GMAC; AES-CMAC opened so
answers the same values as a plain open in the matrix's `hmac` records,
and what its objects compute is **to check (probe, cmac)**); `BCRYPT_HASH_REUSABLE_FLAG` (0x20) on the
handle or at `BCryptCreateHash` makes a reusable object (D581 item 3);
0x40 (`BCRYPT_MULTI_FLAG` in Microsoft's SDK, `BCRYPT_BUFFERS_LOCKED_FLAG`
in mingw-w64's) is what `BCryptCreateMultiHash` asks of its handle (D581
item 6). Every advertised algorithm gets its operations here; none is
dropped or left without a primitive (D580). HMAC-MD2 and HMAC-MD4 report
`IsKeyedHash` 1 with the plain object length 310 in the matrix; what they
compute is **to check (probe, kat)**.

**4. Property answers this task adds.**
- *Hash handles.* For every property name the Task 35 probe lists, on
  plain, HMAC, reusable, duplicated and multi-hash objects, and on hashes
  made from a pseudo-handle: the value, the size query, the exact, short
  and larger buffers (as D574 item 3's four answers), and the status of
  each property a hash handle refuses (`ObjectLength` refused, as r2
  shows) are **to check (probe, hprops)**. Expected from r2 and the
  documentation: `AlgorithmName`, `HashDigestLength`, `HashBlockLength`,
  `ProviderHandle` (the algorithm handle the hash was made from, stored at
  creation and never dereferenced; for a pseudo-handle, **to check
  (probe, hprops)**), `IsKeyedHash`, `IsReusableHash`.
  `BCryptSetProperty` on a hash handle: `ChainingMode` and the read-only
  names (**to check (probe, hprops)**), and the AES-GMAC nonce (item 5).
- *KDF keys.* `KeyLength`, `AlgorithmName`, `ProviderHandle`,
  `ObjectLength`, `BlockLength`, `KeyStrength` and the rest of the list:
  **to check (probe, kdfkey)**. `BCryptSetProperty` with
  `HkdfHashAlgorithm`, `HkdfSaltAndFinalize` and `HkdfPrkAndFinalize` on
  an HKDF key (documented, "BCryptKeyDerivation function", HKDF), their
  order, sizes and statuses on other KDF keys: **to check (probe, hkdf)**.

**5. AES-GMAC's nonce.** Microsoft documents `BCRYPT_INITIALIZATION_VECTOR`
("IV") as applying only to keys ("Cryptography Primitive Property
Identifiers", read 2026-11-30) and documents no other way to give AES-GMAC
its IV. Whether a GMAC hash takes it through `BCryptSetProperty(IV)` on
the hash handle, which lengths it accepts, what finishing without one
computes, whether a reusable GMAC needs it again after a finish, and what
`BCryptHash` (which cannot set it) answers for AES-GMAC: **to check
(probe, gmac)**.

**6. Not in Task 36.**
- `BCryptDeriveKey`, `BCryptSecretAgreement` and secret handles are Task
  38's (Appendix B). Task 36's instruction 3 asks for "the KDF dispatch
  needed by secret agreement": the KDF constructions of D580 item 3 live
  in `crates/cng` behind one interface (a KDF name, a parsed parameter set
  and a secret as bytes), host-tested here, and include the shared pieces
  `BCryptDeriveKey`'s KDF names need (`TLS_PRF`'s P_hash and the TLS 1.0
  PRF, `SP800_56A_CONCAT`, `HKDF`, and `HASH`/`HMAC` as one digest or HMAC
  call). `BCryptDeriveKey`'s own buffer rules (`KDF_SECRET_PREPEND`,
  `KDF_SECRET_APPEND`, `KDF_HMAC_KEY`, `KDF_TLS_PRF_PROTOCOL`,
  `KDF_USE_SECRET_AS_HMAC_KEY_FLAG`, `TRUNCATE`) are probed and applied by
  Task 38.
- `BCryptDuplicateKey`, `BCryptImportKey`, `BCryptExportKey`,
  `BCryptEncrypt`, `BCryptDecrypt` and cipher keys: Task 37. A KDF key
  given to them is Task 37's to answer.
- `GetHashInterface` and the provider configuration: Task 39.

**What this rules out.** Exporting a name before its slice, a success stub
for cipher keys in `BCryptGenerateSymmetricKey`, changing an owner in the
ledger for an extension, Task 36 parsing `BCryptDeriveKey`'s parameters,
and dropping an advertised hash or KDF.
