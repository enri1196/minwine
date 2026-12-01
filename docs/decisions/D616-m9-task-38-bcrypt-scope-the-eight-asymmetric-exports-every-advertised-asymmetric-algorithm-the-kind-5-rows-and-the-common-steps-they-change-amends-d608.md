# D616. M9 Task 38: bcrypt scope: the eight asymmetric exports, every advertised asymmetric algorithm, the kind-5 rows and the common steps they change (amends D608)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D624, D625, D626
- **Superseded by:** —

**Decision.** Task 38 implements, in the guest `bcrypt.dll`, its eight
exports of plan Appendix B (`BCryptGenerateKeyPair`,
`BCryptFinalizeKeyPair`, `BCryptImportKeyPair`, `BCryptSignHash`,
`BCryptVerifySignature`, `BCryptSecretAgreement`, `BCryptDeriveKey`,
`BCryptDestroySecret`) for every asymmetric algorithm the frozen 26100
matrix advertises (`docs/m9-cng-matrix.tsv`, D589), and the asymmetric rows
of Task 37's shared key dispatch (D608 item 4: `BCryptExportKey`,
`BCryptEncrypt`, `BCryptDecrypt`, `BCryptDestroyKey`,
`BCryptDuplicateKey`, the key answers of `BCryptGetProperty` and
`BCryptSetProperty`). No advertised algorithm is dropped to fit a library;
an algorithm whose primitive has no RustCrypto crate is an explicit blocker
named here, never a reason to mark a row tested. Recorded in slice 1,
before any code of the task. Points Windows does not document, and the
documented ones too, are marked **to check (probe, family)** and are
settled by `m9_bcrypt_asym_probe` (D621) before the code that depends on
them.

**Context** (slice 1, `master` at 4005789; Task 38's execution record and
`target/m9/task-38/orientation.md`):
- The ledger gives Task 38 eight `bcrypt.dll` rows (rule
  `bcrypt-asymmetric`), all `missing`.
- The 26100 matrix advertises sixteen asymmetric algorithms: RSA (class 3,
  `PaddingSchemes` 30 = PKCS1 encryption, PKCS1 signature, OAEP, PSS;
  `KeyLengths` 512 to 16384 in 8-bit steps); DH (class 4, 512 to 4096 in
  64-bit steps, the `KeyLengths` row says 8 — the probe settles which, item
  2); ECDH_P256, ECDH_P384, ECDH_P521 and the generic ECDH (class 4; ECDH's
  `KeyLengths` 112 to 528 in 1-bit steps, a curve chosen by `ECCCurveName`
  from `ECCCurveNameList`'s 45 names or by explicit `ECCParameters`);
  RSA_SIGN (class 5, `PaddingSchemes` 20 = PKCS1 signature and PSS);
  ECDSA_P256, ECDSA_P384, ECDSA_P521 and the generic ECDSA (class 5;
  `curve25519` refused, `setprop curve-ECDSA-curve25519 st=0xc00000bb`);
  DSA (class 5, 512 to 3072 in 64-bit steps); ML-DSA and Composite-ML-DSA
  (class 5); ML-KEM and Composite-ML-KEM (class 8, `KEMSharedSecretLength`
  32). Every one also has a pseudo-handle (`0xe1` RSA to `0x4a1`
  Composite-ML-KEM) and reports `ObjectLength` as `STATUS_NOT_SUPPORTED`.
- Task 37's run r3 already shows, through Task 37's exports: an RSA 512 and
  an ECDH P-256 key generate and finalize; `BCryptDuplicateKey` on both is
  `STATUS_NOT_SUPPORTED`; `KeyDataBlob`/`OpaqueKeyBlob` exports are
  `STATUS_NOT_SUPPORTED`; RSA `BCryptEncrypt` with flags 0 succeeds with a
  stray authenticated-mode structure or IV, ECDH's is
  `STATUS_NOT_SUPPORTED` (r3 `asym-keypair-*`).
- The ML-DSA and ML-KEM key, blob, signing and encapsulation contracts are
  documented on Microsoft Learn ("Using ML-DSA with CNG", "Using ML-KEM
  with CNG", `BCRYPT_PQDSA_KEY_BLOB`, `BCRYPT_MLKEM_KEY_BLOB`,
  `BCRYPT_PQDSA_PADDING_INFO`, read 2026-12-01; marked prerelease, "Windows
  Insiders build 27843"), while 26100 already advertises the algorithms:
  every documented point is probed.

**1. Algorithms and operations in scope.**
- *RSA and RSA_SIGN*: generation (512 to 16384 bits), import/export,
  PKCS#1 v1.5 and PSS signatures, raw, PKCS#1 v1.5 and OAEP encryption
  (RSA only; RSA_SIGN's encryption answer is **to check (probe,
  rsasign)**).
- *ECDSA and ECDH* on P-256, P-384, P-521 and, through the generic
  algorithms, on every curve of `ECCCurveNameList` Windows makes keys on
  (**to check (probe, eccblob)**: the family generates a key on each of
  the 45 names with both algorithms and prints each curve's parameters and
  curve type); explicit `ECCParameters` curves (item 6).
- *DH* (512 to 4096 bits) with `DHParameters`, and whatever Windows
  answers without them (**to check (probe, slowgen)**); *DSA* 512 to 1024
  (FIPS 186-2, `BCRYPT_DSA_KEY_BLOB`) and above 1024 to 3072 (FIPS 186-3,
  `BCRYPT_DSA_KEY_BLOB_V2`).
- *ML-DSA* (FIPS 204; parameter sets `44`, `65`, `87`; pure, context,
  HashML-DSA pre-hash, `BCRYPT_MLDSA_EXTERNAL_MU`) and *ML-KEM* (FIPS 203;
  `512`, `768`, `1024`).
- *Composite-ML-DSA* (`44-ECDSA-P256-SHA256`, `65-ECDSA-P256-SHA512`,
  `65-ECDSA-P384-SHA512`, `87-ECDSA-P384-SHA512`) and *Composite-ML-KEM*
  (`768-P256`, `768-X25519`, `1024-P384`), the parameter-set names of the
  SDK's `bcrypt.h` and of Learn's blob pages. They follow the IETF LAMPS
  drafts `draft-ietf-lamps-pq-composite-sigs` and
  `draft-ietf-lamps-pq-composite-kem` (Learn's `BCRYPT_MLKEM_KEY_BLOB`
  page cites the latter, and draft-irtf-cfrg-hybrid-kems-11 §5.5 for the
  composite seed). Which revision 26100 implements (the drafts changed the
  message representative, the domain separators, the KEM combiner and the
  key encodings between revisions; the newest on datatracker in 2026 are
  -14 and -16) is **to check (probe, composite)**: the family prints a
  composite public key and signature in full, and slice 2 checks them
  against each revision's construction. They are compositions over the
  ML-DSA, ML-KEM, ECDSA, ECDH and X25519 crates (D617 item 3), as the user
  directed on 2026-12-01.
- *Legacy blobs*: the CAPI blobs (`CAPIPUBLICBLOB`, `CAPIPRIVATEBLOB`,
  `CAPIDHPUBLICBLOB`, `CAPIDHPRIVATEBLOB`, `CAPIDSAPUBLICBLOB`,
  `CAPIDSAPRIVATEBLOB`, `V2CAPIDSA*`) are in scope where 26100 answers them
  (**to check (probe, rsablob, dhblob, dsablob)**); PKCS#1/PKCS#8 names
  are probed and expected refused (bcrypt takes raw blobs only).

**2. The eight exports.** Each with Windows' argument checks, statuses,
sizes and buffer effects (D618 to D620). `exports.def` gains each name in
the slice that implements it, never earlier (D568 item 3).
`api/status.txt` rows move only as far as their tests show. The RSA and DH
`KeyLengths` increments (8 in the matrix; "must be a multiple of 64" in
Learn's `BCryptGenerateKeyPair` page, read 2026-12-01, which also says
ML-DSA's and ML-KEM's length "must be 0" and documents
`BCRYPT_NO_KEY_VALIDATION` as a `BCryptGenerateKeyPair` flag for ML-KEM
only) and every length each algorithm takes at `BCryptGenerateKeyPair` and
at `BCryptFinalizeKeyPair`: **to check (probe, gen)** (RSA 520 and 1032,
DH 520 are in its list).

**3. The kind-5 rows and the common steps they change** (amends D608
item 4, which says Task 38 "changes no common step without a new entry
amending this one"):
- *Placement*: asymmetric keys have no caller object buffer
  (`BCryptGenerateKeyPair`/`BCryptImportKeyPair` take none, and every
  asymmetric `ObjectLength` is `STATUS_NOT_SUPPORTED`): a kind-5 key is
  always provider-allocated, from the process heap as D569 item 1 and Task
  37's NULL-buffer path do, and its size depends on the key (an RSA 16384
  private key needs kilobytes). The common step "object-buffer placement"
  gains this variable-size, provider-only path; touch-before-allocate (D593
  item 5) applies to the blob input.
- *A state before finalization*: a kind-5 key exists between
  `BCryptGenerateKeyPair` and `BCryptFinalizeKeyPair`, with settable
  properties and no key material; what each export answers on it is **to
  check (probe, gen)**. The header's flags word records it.
- *Blob names*: the common name comparison (D608 item 4, D613 item 2's
  order) gains the asymmetric names of D618 item 1; Task 37's symmetric
  key answers for those names stay as r1 showed them
  (`STATUS_NOT_SUPPORTED`).
- *Secrets*: a secret agreement result is a new object type with its own
  tag (D569 item 2 foresaw it), not a key kind; `BCryptDestroyKey` on a
  secret and `BCryptDestroySecret` on a key: **to check (probe, agree)**.
- *D608's interim rule ends*: "an asymmetric algorithm handle given to
  `BCryptImportKey`... `STATUS_NOT_IMPLEMENTED`" ends where Task 38's rows
  answer; r1/r3 already gave Windows' answers for the symmetric functions
  (D613 item 2).
- The per-kind rows Task 38 adds: `export` and `import` by asymmetric blob
  type, `encrypt`/`decrypt` (RSA only), `duplicate` (r3:
  `STATUS_NOT_SUPPORTED` for RSA and ECDH; the others **to check (probe,
  keyops)**), `destroy`, `get_property`/`set_property` (D618 item 5).

**4. Exports outside the ledger: `BCryptEncapsulate` and
`BCryptDecapsulate`.** ML-KEM's operations are not in Task 38's eight rows
and not in the ledger at all: `api/reference/exports-x64.tsv` (the
ledger's source, mingw-w64's export lists, D195) lists 64 `bcrypt.dll`
exports without them, and `docs/m9-scope-rules.tsv` has no rule for them,
so no task owns them. Learn documents both, and the SDK `bcrypt.h` declares
them under `NTDDI_WIN11_DT`. Whether 26100's `bcrypt.dll` exports them is
**to check (probe, exports)**. Without them ML-KEM keys can be generated,
imported and exported but not used, so ML-KEM and Composite-ML-KEM cannot
pass Task 38's completion item 1. **Open for the user (not decided):**
the recommendation is that Task 38 owns both (they operate on its key
kinds and reuse its blobs), added to the ledger by a reference row and a
scope rule once the probe shows 26100 exports them; Task 39's "close all
64 exports" count would then become 66. Until the user decides, slice 2
implements ML-KEM keys and blobs only and records the gap.

**5. Not in Task 38.** `GetAsymmetricEncryptionInterface`,
`GetSecretAgreementInterface`, `GetSignatureInterface` and the provider
configuration (Task 39); NCrypt (no M9 owner); SLH-DSA, LMS and XMSS (the
SDK declares them, but the 26100 matrix does not advertise them:
`BCryptEnumAlgorithms` lists no such name).

**6. Blockers named now.** Explicit-parameter curves (`ECCParameters`
describing a curve that is not one of the named curves, or an
`ECCFULL*BLOB` carrying one): RustCrypto has no crate for elliptic-curve
arithmetic over a curve chosen at run time (`primeorder`/`primefield`
define curves at compile time), so honouring them would mean hand-written
point arithmetic, which D580 rules out. Whether Windows accepts such
curves at all is **to check (probe, eccblob)**; if it does, they stay
`STATUS_NOT_IMPLEMENTED` (invariant 5) and are reported as a blocker, not
silently refused. No other advertised primitive lacks a crate (D617).

**Amends D608** (item 4's common steps and the interim
`STATUS_NOT_IMPLEMENTED` rule): the placement, pre-finalization state,
blob names and secret object of item 3 are the changes; every other common
step (handle classification, the tag written last, the CAS destroy,
`BCryptExportKey`'s size conventions, the checks common to
`BCryptEncrypt`/`BCryptDecrypt`) applies to kind 5 unchanged, with its
order against the asymmetric arguments **to check (probe, prec)**.

**What this rules out.** Dropping an advertised algorithm or curve, an
asymmetric path that bypasses the key-dispatch module, a success answer
for an operation minwine does not implement, owning
`BCryptEncapsulate`/`BCryptDecapsulate` without the user's decision, and
marking a row tested from one vector.
