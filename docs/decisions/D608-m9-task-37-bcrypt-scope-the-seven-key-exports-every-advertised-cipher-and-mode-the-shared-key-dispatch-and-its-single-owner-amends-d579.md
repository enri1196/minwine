# D608. M9 Task 37: bcrypt scope: the seven key exports, every advertised cipher and mode, the shared key dispatch and its single owner (amends D579)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D613, D616
- **Superseded by:** —

**Decision.** Task 37 implements, in the guest `bcrypt.dll`, its seven
exports of plan Appendix B (`BCryptGenerateSymmetricKey`,
`BCryptImportKey`, `BCryptExportKey`, `BCryptDuplicateKey`,
`BCryptDestroyKey`, `BCryptEncrypt`, `BCryptDecrypt`) for every cipher and
chaining mode the frozen 26100 matrix advertises (`docs/m9-cng-matrix.tsv`,
D589), with none dropped to fit a library; the key-handle answers of
`BCryptGetProperty` and `BCryptSetProperty` as a named extension of Task
35's rows; and one key-dispatch module that owns every check common to
symmetric and asymmetric keys, which Task 38 extends with rows and never
duplicates. Recorded in slice 1, before any code of the task. Points
Windows does not document are marked **to check (probe, family)** and are
settled by `m9_bcrypt_key_probe` (D612) before the code that depends on
them.

**Context** (slice 0, `master` at 9b4d79e; Task 37's execution record and
`target/m9/task-37/orientation.md`):
- The ledger gives Task 37 seven `bcrypt.dll` rows (rule
  `bcrypt-symmetric`); `BCryptGenerateSymmetricKey` and `BCryptDestroyKey`
  are `partial`: Task 36 implemented them for the seven key derivation
  algorithms only (D579 item 2, D593 item 2), answering
  `STATUS_NOT_IMPLEMENTED` for a cipher.
- D579 item 2 made the KDF key's first header words "the shared key
  contract Task 37 extends to ciphers and Task 38 to asymmetric keys", with
  Task 37 owning that common layout from then on.
- Task 37's instruction 1 asks for "the interface here with one owner for
  common validation"; Task 38's instruction 1 says it "extend[s] ExportKey,
  Encrypt/Decrypt/DestroyKey dispatch for the supported asymmetric
  algorithms".

**1. Algorithms and modes** (the matrix's cipher class, nine algorithms):
- AES in CBC, ECB, CFB (8-bit and full-block, by `MessageBlockLength`),
  CCM and GCM, key lengths 128, 192 and 256 bits;
- DES, 3DES (192-bit key), 3DES_112 (128-bit key), DESX (192-bit key) and
  RC2 (16 to 128-bit keys in 8-bit steps, `EffectiveKeyLength`), each in
  CBC, ECB and CFB;
- RC4 (8 to 512-bit keys, a stream cipher, mode N/A);
- XTS-AES (256 to 512-bit keys in 128-bit steps per `KeyLengths`, mode
  N/A, the data unit size by `MessageBlockLength`);
- CHACHA20_POLY1305 (256-bit key, mode N/A, 16-byte tag).
Whether XTS-AES takes a 384-bit key (the matrix's increment allows it; no
standard XTS-AES-192 is common), which key lengths each algorithm accepts
in `BCryptGenerateSymmetricKey` and `BCryptImportKey`, and what a longer
secret does (Learn, `BCryptGenerateSymmetricKey`: "If the data passed in
exceeds the target key size, the data will be truncated and the excess
will be ignored"): **to check (probe, kgen)**. `ChainingModeKWP` is not a
26100 mode (`setprop mode-AES-ChainingModeKWP st=0xc000000d`) and is not
added.

**2. The seven exports.** Each with Windows' argument checks, statuses,
sizes and buffer effects (D610, D611). `exports.def` gains each name in the
slice that implements it, never earlier (D568 item 3). `api/status.txt`
rows move only as far as their tests show.

**3. Named extension of Task 35's rows** (owner unchanged, noted as a
comment line in `docs/m9-scope-rules.tsv` beside D579's):
`BCryptGetProperty` and `BCryptSetProperty` gain cipher-key answers (D610
item 4). They stay `partial` until Task 38 adds asymmetric keys and
secrets.

**4. The shared key dispatch and its single owner.** One module pair,
`crates/cng/src/key.rs` (rules, host-tested) and
`guest-dlls/bcrypt/src/key.rs` (the exports), written by Task 37, is the
only entry of every export that takes a key or makes one. Task 37 owns, for
all key kinds:
- the classification of `hKey`, `hExportKey`, `hImportKey`, `phKey`,
  `phNewKey` and `hAlgorithm` (NULL, pseudo-handle, misaligned value, a
  live object of another type, a destroyed key) and the order of those
  checks against the other arguments (**to check (probe, prec)**);
- the common key header (D581 item 1's 48 bytes: tag `KEY`, kind,
  algorithm, flags, busy word, used bytes, provider handle, block, count,
  extra) and its kinds: 3 KDF key (Task 36), 4 cipher key (Task 37), 5
  reserved for Task 38's asymmetric keys;
- object-buffer placement, the provider-allocated rule, caller memory
  touched before any allocation (D593 item 5), the tag written last, the
  destroy by compare-and-swap of the tag;
- the blob-type name comparison and its errors, and `BCryptExportKey`'s
  size-query and short-buffer conventions;
- the checks every `BCryptEncrypt`/`BCryptDecrypt` call makes before the
  key's kind is known (`pcbResult`, the pbInput/pbOutput NULL rules, the
  in-place and overlap rule, `dwFlags` bits no kind accepts), once the
  probe shows they precede the per-kind checks (**to check (probe,
  prec)**);
- a per-kind table (`encrypt`, `decrypt`, `export`, `import` by blob type,
  `duplicate`, `destroy`, `get_property`, `set_property`). Task 37 fills
  the KDF-key and cipher-key rows; Task 38 adds the asymmetric rows and
  `BCryptImportKeyPair`'s path, and changes no common step without a new
  entry amending this one.
Until Task 38, an asymmetric algorithm handle given to
`BCryptImportKey`/`BCryptGenerateSymmetricKey`, an asymmetric blob type
given to `BCryptExportKey`/`BCryptImportKey` on a symmetric key, and
`BCryptDuplicateKey` on an asymmetric key answer what Windows answers for
those symmetric cases (**to check (probe, asym)**); where that answer needs
an asymmetric key minwine cannot make yet, `STATUS_NOT_IMPLEMENTED`
(invariant 5), never a success.

**5. KDF keys meet the new exports.** Task 36's KDF keys are keys:
`BCryptExportKey`, `BCryptDuplicateKey`, `BCryptEncrypt` and
`BCryptDecrypt` on a KDF key, and `BCryptImportKey` into a key derivation
algorithm handle, answer as Windows does (**to check (probe, kdfkey)**).
`BCryptDestroyKey` keeps Task 36's KDF path through the table.

**6. Not in Task 37.** Asymmetric keys, `BCryptGenerateKeyPair`,
`BCryptFinalizeKeyPair`, `BCryptImportKeyPair`, signatures, secret
agreement and `BCryptDeriveKey` (Task 38); `GetCipherInterface` and the
provider configuration (Task 39).

**Amends D579** (item 2 and item 6's "A KDF key given to them is Task 37's
to answer"): `BCryptGenerateSymmetricKey` answers ciphers from Task 37's
code on, so its "`STATUS_NOT_IMPLEMENTED` until Task 37" ends there, and
the common key layout's owner is the module of item 4.

**What this rules out.** Dropping an advertised mode or algorithm, a cipher
or KDF key path that bypasses the key-dispatch module, Task 38 re-checking
a common argument in its own code, exporting a name before its slice, and a
success answer for an operation minwine does not implement.
