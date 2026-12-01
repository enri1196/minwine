# D624. M9 Task 38: asymmetric probe run r1 applied: the KEM exports, curves, RSA and ECC keys, signatures, encryption, agreement and BCryptDeriveKey, and what waits for r2 (amends D576, D616, D617, D618, D619, D620, D621)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D625, D627, D628
- **Superseded by:** —

**Decision.** minwine's asymmetric keys follow native run r1 of
`m9_bcrypt_asym_probe` (GitHub run 46631743169, `windows-2025`, Windows
Server 2025 10.0.26100, built from d3d7226; filed unedited as
`docs/m9-evidence/task38-bcrypt-asym-r1-windows/`, 570 lines, exit 0, last
line `m9 bcrypt asym probe: done`, empty stderr) wherever r1 observed them.
The items below settle each "to check (probe, family)" point of D616 to
D620 that r1 answers, quoting its `observe` lines in brackets, record the
user's decisions of 2026-12-01 where they settle D616 item 4 and D617, and
name what minwine does where r1 leaves a point open. Slice 2a implements
RSA, RSA_SIGN, and ECDH/ECDSA on every curve a RustCrypto crate implements,
secrets and `BCryptDeriveKey`; DH, DSA, ML-DSA, ML-KEM, the composites, the
CAPI blobs and the other curves follow in slice 2b (item 9). No value taken
from r1 depends on the virtual machine (D607): the families observe
bcrypt's own answers and keys the run generated.

**1. The run and the user's decisions.**
- *`BCryptEncapsulate` and `BCryptDecapsulate` (settles D616 item 4).*
  26100 exports both [`exports-present ... BCryptEncapsulate=yes
  BCryptDecapsulate=yes`]. The user decided on 2026-12-01 that Task 38 owns
  them. They enter the reference list through two `ref bcrypt.dll` lines in
  `api/scope.txt` (D120's mechanism for real exports mingw-w64's import
  library lacks; mingw-w64's `bcrypt.def` lacks them at the pinned commit
  and at its current master, read 2026-12-01), and the `bcrypt-asymmetric`
  rule of `docs/m9-scope-rules.tsv` names them, so the ledger gives T38 ten
  rows and bcrypt.dll 66; Task 39's "64 exports" become 66 (its heading and
  items 4 and the completion item say so). `exports.def` gains them in the
  slice that implements ML-KEM (2b, D616 item 2's rule).
- *The allocator (settles D617 item 4).* The user decided on 2026-12-01 for
  Rust 1.100's stable allocator API and a custom allocator: D622 and D623.
  `rsa` now allocates through bcrypt.dll's `ptr::Heap` inside a guest
  process (the probe's RSA families under minwine, item 11). The crates ask
  for alignments of at most 8 bytes (D623's open question; a scratch crate
  running `cng::asym`'s RSA and ECC operations under a recording global
  allocator: 50036 allocations, largest alignment 8,
  `target/m9/task-38/s2/align-scratch.log`), so D623 item 1's over-aligned
  path is unused but kept.
- *ML-DSA, ML-KEM and the composites.* The user decided on 2026-12-01 that
  ML-DSA and ML-KEM use RustCrypto's `ml-dsa` and `ml-kem` crates and that
  Composite-ML-DSA and Composite-ML-KEM are compositions over them and the
  RustCrypto RSA, ECDSA and ECDH crates, as D617 items 1 and 3 already say.

**2. Published values checked against their documents** (fetched on
2026-12-01 with a generic client into `target/m9/task-38/s2/vectors/`,
SHA-256 in its `SHA256SUMS`; the scripts that compare and copy are in
`target/m9/task-38/s2/`):
- *DH default groups* (D617 item 3): Windows' parameters for a key
  finalized without `DHParameters` are RFC 7919 Appendix A's ffdhe2048,
  ffdhe3072 and ffdhe4096 (p byte for byte, g = 2) at 2048, 3072 and 4096
  bits [`slowgen-dh-default bits=2048 ... params=len:524:...`], and fresh
  parameters below 2048 bits (512 to 1536 differ from every RFC group)
  (`ffdhe-check.txt`). RFC 2409 and RFC 3526 are not needed.
- *Curve parameters* (D617 item 3, D618 item 6): secp192r1, secp224r1 and
  secp256k1 from SEC 2 v2 (§2.2.2, §2.3.2, §2.4.1), brainpoolP256r1/t1 and
  brainpoolP384r1/t1 from RFC 5639 §3.4 and §3.6 (the twisted curves' p
  from their r1 curves), and curve25519 from RFC 7748 §4.1 (p, A = 486662,
  U(P) = 9, V(P), the order) give, in `BCRYPT_ECC_PARAMETER_HEADER` layout,
  exactly r1's `ECCParameters` bytes for those names
  (`curves-from-documents.log`); Windows writes curve25519's B as 0, its
  type 3 (Montgomery) and cofactor 8 [`eccblob-curve-params-curve25519
  ECCParameters=len:221:0100000003000000...`]. The NIST curves' FIPS 186-4
  values (D576) equal r1's bytes too. `crates/cng`'s tables are generated
  from these documents and the host test compares all 19 modelled names
  with r1 and with the crates' generators.
- *PKCS#1 v1.5 DigestInfo prefixes* (D619 item 1): r1's signatures, opened
  with the fixture's public key, carry RFC 8017 §9.2 note 1's prefixes for
  MD2, MD5, SHA-1, SHA-256, SHA-384 and SHA-512, and the same shape (OID,
  NULL parameters) with RFC 1320's MD4 OID and the NIST CSOR OIDs of
  SHA3-256/384/512 (2.16.840.1.101.3.4.2.8 to .10) and SHAKE128 (.11) with
  a 32-byte hash [`rsasign-pkcs1-SHAKE128 len=32 st=0x0`]; minwine signs
  byte for byte as Windows (item 6).
- *Vector files used by the host tests* (D621 item 4): CAVP
  `186-3rsatestvectors.zip` (`SigVer15_186-3.rsp`, `SigVerPSS_186-3.rsp`,
  SHA-256 records of the 1024 and 2048-bit sections: every record's result
  reproduced), `186-4ecdsatestvectors.zip` (`SigVer.rsp` [P-224,SHA-224]
  to [P-521,SHA-512]: every result), `ecccdhtestvectors.zip`
  (`KAS_ECC_CDH_PrimitiveTest.txt`, COUNT 0 to 4 of P-192 to P-521: public
  keys and Z), RFC 7748 §5.2 and §6.1, and C2SP/wycheproof at commit
  c0cfeee0654850a5f407628a00381e6e685227cd (`ecdsa_secp256r1_sha256`,
  `secp384r1_sha384`, `secp521r1_sha512` and `secp256k1_sha256` `_p1363`,
  60 tests each; `x25519_test`, 40; `rsa_oaep_2048_sha256_mgf1sha256`;
  `rsa_pkcs1_2048`). The arrays in `crates/cng/src/asym_vectors.rs` are
  generated from these files by `target/m9/task-38/s2/vectors-to-rust.py`.
  `SigGen15_186-3.txt` gives d but no primes, so it is used for
  verification only (D621 item 4 named it for signing). Not fetched, as
  slice 2a does not use them: FIPS 203/204 and the ACVP ML-DSA/ML-KEM
  files, the CAVP DSA and KAS FFC files, the LAMPS drafts' vectors (slice
  2b fetches them).

**3. Curves** (settles D616 items 1 and 6, D617 item 3, D618 item 6;
[`eccblob-curve-params-*`], [`gen-curve-on-key-*`]):
- Windows makes ECDH and ECDSA keys on all 45 names of `ECCCurveNameList`
  but curve25519 on ECDSA (`STATUS_NOT_SUPPORTED`). 41 are prime
  short-Weierstrass curves (type 1), curve25519 is Montgomery (type 3,
  cofactor 8), and numsP256t1, numsP384t1 and numsP512t1 are twisted
  Edwards (type 2, cofactor 4). Aliases share parameters: nistP192 =
  secP192r1 = x962P192v1, nistP224 = secP224r1 = wtls12, nistP256 =
  secP256r1 = x962P256v1, nistP384 = secP384r1, nistP521 = secP521r1,
  secP160r2 = wtls7. The P-256, P-384 and P-521 parameters export the named
  magics under any name and algorithm handle (`ECK1`, `ECS1`, ...), every
  other curve the generic ones.
- `cbKey` is the field's length for every curve but the five whose order
  is a byte longer (secP160k1/r1/r2, wtls7, wtls9 `cbkey=21`, secP224k1
  `cbkey=29`), where it is the order's. A key's `KeyLength` and
  `KeyStrength` are the order's bit length (curve25519 253, numsP256t1
  254), `PublicKeyLength` the field's (curve25519 255), `SignatureLength`
  twice the order's bytes.
- minwine (slice 2a) models the 19 names whose curve a crate implements:
  nistP192/secP192r1/x962P192v1 (`p192`), nistP224/secP224r1/wtls12
  (`p224`), nistP256/secP256r1/x962P256v1 (`p256`), nistP384/secP384r1
  (`p384`), nistP521/secP521r1 (`p521`), secP256k1 (`k256`),
  brainpoolP256r1/t1 (`bp256`), brainpoolP384r1/t1 (`bp384`), curve25519
  (`x25519-dalek`). On the algorithm handle they answer `KeyLengths` and
  `ECCParameters` as r1 (D576 item 2's model grows by these names).
- The 23 other short-Weierstrass names (secP160k1, secP160r1, secP160r2,
  wtls7, wtls9, secP192k1, secP224k1, brainpoolP160/192/224/320/512 r1 and
  t1, x962P192v2/v3, x962P239v1/v2/v3, ec192wapi) are compositions over
  `primefield`/`primeorder` with constants typed from their documents
  (slice 2b); until then setting them is `STATUS_NOT_IMPLEMENTED`.
- *Blocker (D616 item 6):* the three NUMS curves are twisted Edwards; no
  RustCrypto crate computes on them (`curve25519-dalek` is edwards25519
  only), so they stay `STATUS_NOT_IMPLEMENTED` and are reported as Task
  38's blocker. *Explicit parameters:* Windows accepts `ECCParameters` on
  the generic handles, even for a curve that is no listed one
  [`eccblob-params set-p256-params=0x0 ... b-changed=0x0`], and a key made
  so answers no curve name [`key-curve=st:0xc000000d`] but the named magic
  when the parameters are P-256's [`key-magic=0x314b4345`]. Parameters equal
  to a modelled curve's are slice 2b; any other curve is D616 item 6's
  blocker, `STATUS_NOT_IMPLEMENTED`.

**4. Key objects, generation, finalization, properties and export**
(settles D616 items 2 and 3, D618 items 2, 4, 5 and 8):
- *Lengths* [`gen-lengths-*`]: RSA and RSA_SIGN 512 to 16384 in steps of
  8; DH 512 to 4096 in steps of 8 and 0; DSA 512 to 3072 in steps of 64 and
  0; ECDH_P256/ECDSA_P384/ECDH_P521 0 or the curve's bits; the generic
  algorithms 0, or the handle's curve's bits; the post-quantum four 0 only.
  Anything else, and RSA 0, is `STATUS_INVALID_PARAMETER`.
- *Arguments* [`gen-args`, `prec-genkeypair`]: the handle (NULL
  `STATUS_INVALID_HANDLE`; pseudo-handles work [`exports-pseudo-*`]), a
  NULL `phKey` `STATUS_INVALID_PARAMETER`, a handle of another class
  `STATUS_NOT_SUPPORTED`, flags 0 (ML-KEM also takes
  `BCRYPT_NO_KEY_VALIDATION`), then the length.
- *The pending key* [`gen-unfinalized-RSA`, `gen-destroy-unfinalized-RSA`]:
  export, signing and encryption are `STATUS_INVALID_HANDLE` (export leaves
  `*pcbResult` untouched); `KeyLength` and `AlgorithmName` answer; RSA's
  `KeyLength` and a generic key's `ECCCurveName` are settable;
  `BCryptFinalizeKeyPair` with flags is `STATUS_INVALID_PARAMETER`, a
  second finalize, NULL and an algorithm handle `STATUS_INVALID_HANDLE`, a
  generic key without a curve `STATUS_INVALID_PARAMETER`
  [`gen-curve-on-key-* fin-before-curve=0xc000000d`]; destroying a pending
  key succeeds. A generic key without a curve answers `KeyLength`
  `STATUS_INVALID_PARAMETER`.
- *Properties* [`props-rsa1024`, `-ecdsa-p256`, `-ecdh-p384`,
  `-ecdh-secP256k1`, `-ecdh-curve25519`, `-ecdsa-nistP192`]: RSA answers
  `AlgorithmName`, `KeyLength`, `KeyStrength`, `BlockLength` and
  `SignatureLength` (the modulus' bytes), `PublicKeyLength`,
  `PrimitiveType` (the class), `IsIfxTpmWeakKey` 0 and `ProviderHandle`;
  ECC the curve's `ECCCurveName` and `ECCParameters`, `SignatureLength` on
  ECDSA (ECDH: `STATUS_INVALID_HANDLE`), and the lengths of item 3; every
  other name `STATUS_NOT_SUPPORTED`; size queries and short buffers as on
  algorithm handles [`props-*-sizes`]. Setters on finalized keys: RSA's
  `KeyLength` succeeds (its effect is r2's `rsa2-keylength-after-finalize`;
  minwine keeps the key's own), everything else `STATUS_NOT_SUPPORTED`
  [`props-*-set`]; a named key refuses `ECCCurveName` even pending
  [`gen-named-curve-on-key`]. DSA and ML-DSA keys answer
  `STATUS_INVALID_HANDLE` to every setter (slice 2b).
- *Duplication*: `STATUS_NOT_SUPPORTED` for every family [`keyops-*
  duplicate=0xc00000bb`] (D618 item 8).
- *Export* [`rsablob-*-export`, `eccblob-*-export`, `rsablob-export-args`,
  `keyops-*`, `prec-export`]: D608's size conventions, but a kind-5 key
  leaves `*pcbResult` untouched until the size is known (amends D618 item
  2's starting rule); flags `STATUS_INVALID_PARAMETER`; a non-NULL
  `hExportKey` `STATUS_INVALID_HANDLE`, or `STATUS_NOT_SUPPORTED` when it is
  a cipher key; names a family does not export (the symmetric names, the
  other families', another case, PKCS#8/PKCS#1) `STATUS_NOT_SUPPORTED`.
  A private blob of a public-only key is not observed; minwine answers
  `STATUS_INVALID_PARAMETER`.
- *Import arguments* [`rsablob-import-args`, `prec-importkeypair`]: the
  handle; a NULL `phKey` or type `STATUS_INVALID_PARAMETER`; the type's
  name; a non-NULL `hImportKey` `STATUS_INVALID_HANDLE`; flags other than
  `BCRYPT_NO_KEY_VALIDATION` `STATUS_INVALID_PARAMETER`; a handle of
  another class `STATUS_NOT_SUPPORTED`; an empty input `NTE_BAD_DATA`
  (0x80090005); a NULL input with a length faults.

**5. RSA blobs** (settles D618 items 1 to 3 for RSA;
[`rsablob-malformed-public`, `-malformed-private`, `-malformed-full`,
`-import-lengths`, `gen-rsa-shape`]):
- The magic must match the type (`RSAPUBLICBLOB` and `PUBLICBLOB` `RSA1`,
  `RSAPRIVATEBLOB` `RSA2`, `RSAFULLPRIVATEBLOB` `RSA3`; minwine's
  `PRIVATEBLOB` takes either private magic) and the input must be exactly
  the header's length; otherwise, and for a zero `cbPublicExp` or
  `cbModulus`, primes declared in a public blob, or an input shorter than
  the header, `NTE_BAD_DATA`. `BitLength` 0 is `NTE_NOT_SUPPORTED`
  (0x80090029); an exponent over 8 bytes `STATUS_UNSUCCESSFUL`; a modulus
  longer than `BitLength` `STATUS_INVALID_PARAMETER`. Public keys are not
  checked further: an even modulus, an even exponent, e = 1, a 384-bit key
  all import.
- Private blobs need both primes, whose product is the modulus unless
  `BCRYPT_NO_KEY_VALIDATION`; p and q keep their order; a full blob's CRT
  values and d are recomputed from p and q (a changed dp still signs
  validly, a changed d re-exports differently).
- Export widths: e in its own bytes, n in ceil(bits / 8), p and q in
  ceil(cbModulus / 2), dp, dq, qInv in the primes' widths, d in the
  modulus'; d = e^-1 mod (p - 1)(q - 1) (Euler's totient, not Carmichael's,
  checked on all three fixtures), qInv = q^-1 mod p; generated keys use
  65537 and primes of half the bits. minwine's RSA material is that blob;
  re-exports equal r1's fixtures byte for byte.
- Not observed, minwine's behaviour in the meantime (r2 `rsa2-*`): a
  `BitLength` above the modulus is kept as `KeyLength` and exported; a
  modulus with leading zeros is stored trimmed; an even modulus imports
  but its operations are `STATUS_INVALID_PARAMETER`; a private key imported
  unvalidated and inconsistent keeps its blob and its private operations
  are `STATUS_INVALID_PARAMETER`.
- The CAPI blobs (`CAPIPUBLICBLOB`, `CAPIPRIVATEBLOB`, and DH's and DSA's)
  are answered by 26100 (`NTE_BUFFER_TOO_SMALL`, 0x80090028, for a short
  buffer) [`rsablob-rsa1024-CAPIPUBLICBLOB-export`]; slice 2b implements
  them; until then `STATUS_NOT_IMPLEMENTED`.

**6. RSA signatures and encryption** (settles D619 items 1, 6, 7 and 8 for
RSA; [`rsasign-*`, `rsaenc-*`, `prec-sign`, `prec-verify`, `prec-encrypt`]):
- *Signing order*: a NULL `pcbResult` `STATUS_INVALID_PARAMETER`; the key
  (a cipher key or an agreement key `STATUS_NOT_SUPPORTED`); `*pcbResult`
  = the modulus' bytes; the flags (`BCRYPT_PAD_PKCS1` or `_PSS` with a
  structure; both set: PKCS#1; any other flag, or a missing structure,
  `STATUS_INVALID_PARAMETER`); a public key `STATUS_INVALID_PARAMETER`; a
  NULL output a size query; a short one `STATUS_BUFFER_TOO_SMALL`; a NULL
  input `STATUS_INVALID_PARAMETER`; the hash name (exact names among the
  fixed-length hashes and SHAKE128; others `STATUS_NOT_SUPPORTED`); its
  length (`STATUS_INVALID_PARAMETER`); without `pszAlgId` 1 to k - 11
  bytes; a PSS salt of at most emLen - hLen - 2; a PSS structure without
  `pszAlgId` `STATUS_INVALID_PARAMETER`.
- PKCS#1 v1.5 is deterministic and minwine's signatures equal r1's for
  every hash; PSS verifies Windows' signatures and minwine's verify on
  Windows' keys; salt 0 reproduces Windows' bytes; the salt length is
  enforced at verification.
- *Verification*: the key; the flags and structure
  (`BCRYPT_PAD_PKCS1_OPTIONAL_HASH_OID` with PKCS#1 accepts a signature with
  or without DigestInfo); a NULL hash or signature
  `STATUS_INVALID_PARAMETER`; a hash of the wrong length
  `STATUS_INVALID_PARAMETER`; a signature shorter than the modulus
  `STATUS_INVALID_PARAMETER`, longer or wrong `STATUS_INVALID_SIGNATURE`.
- *Recorded differences.* (a) Flags 0 with a structure: Windows signs
  [`rsasign-args flags0-pad=0x0`] and a PKCS#1 signature does not verify
  with flags 0 [`rsasign-verify flags0=0xc000a000`], but r1 does not show
  what it computes; minwine answers `STATUS_NOT_IMPLEMENTED` until r2's
  `rsa2-flags0-*` lines show it. (b) Windows signs PSS over an input of any
  length [`rsasign-pss-args hash-length-20=0x0`]; `rsa`'s PSS takes only a
  hash of the PSS hash's length, so minwine answers
  `STATUS_INVALID_PARAMETER` there (no crate composition is admitted for
  EMSA-PSS).
- *Encryption* (RSA only: RSA_SIGN, ECC, DH, DSA and the post-quantum
  algorithms are `STATUS_NOT_SUPPORTED` [`rsasign-rsa-sign-alg
  encrypt=0xc00000bb`, `keyops-*`]): flags among `BCRYPT_PAD_NONE`,
  `_PKCS1`, `_OAEP` (PKCS#1 over OAEP; 0 is raw [`rsaenc-flags0`]); OAEP's
  label is read first (a NULL label with a length faults before
  `*pcbResult` is written); an encryption then answers k in `*pcbResult`
  and checks the output size (`STATUS_BUFFER_TOO_SMALL`) before the
  structure; a decryption answers 0 until it has a plaintext, whose length
  a size query computes by decrypting [`rsaenc-pkcs1-sizes
  dec-query-res=16`]. Raw: at least k bytes whose value is below n (129
  bytes with a leading zero work). PKCS#1: at most k - 11. OAEP: at most k
  - 2hLen - 2, with MD5, SHA-1, SHA-2 and SHA3-256 observed; a NULL
  `pszAlgId` `STATUS_INVALID_PARAMETER`; another label fails to decrypt.
  A ciphertext of another length than k, a public key decrypting, and a
  block that does not decode are `STATUS_INVALID_PARAMETER`; `pbIV` is
  ignored; in-place works.
- *Compositions* (amends D617 item 3): Windows rejects a bad PKCS#1 v1.5
  block explicitly [`dec-bad-block=0xc000000d`], while `rsa` 0.10.0
  decrypts PKCS#1 v1.5 only with implicit rejection (a synthetic plaintext,
  no error); minwine decodes RFC 8017 §7.2.2 step 3 itself over the crate's
  raw decryption (`hazmat::rsa_decrypt_and_check`), branch-free over the
  whole block. `rsa` 0.10.0's OAEP decoding does not check the leading byte
  Y = 0 (RFC 8017 §7.1.2 step 3g; Wycheproof `rsa_oaep_2048_sha256_mgf1sha256`
  tcId 23 "First byte is 1" decrypts); minwine checks the raw block's first
  byte as well, after the crate's decoding has run either way. Both are
  encodings around the crate's primitive, not hand-written arithmetic.

**7. ECC blobs and ECDSA** (settles D618 item 3 for ECC, D619 items 2 and
6; [`eccblob-cross`, `-malformed-public`, `-malformed-private`,
`eccsign-*`]):
- *Import*: a header shorter than 8 bytes, an input shorter than the blob
  (longer is fine), `cbKey` other than the curve's, a magic of the other
  family, kind or named curve, a full blob of another curve, a point off the
  curve, the zero point or coordinates of 0xFF, d = 0 and a point that is
  not d's are `STATUS_INVALID_PARAMETER`; `BCRYPT_NO_KEY_VALIDATION` lets
  an off-curve point or a mismatched point through (d is always checked);
  a private blob with a zero point imports (minwine computes the point from
  d). A named magic gives a generic handle without a curve its curve (its
  name: r2 `ecc2-named-into-generic`, minwine answers the NIST name); a
  generic magic imports into the named algorithm; a full blob into a
  generic handle without a curve makes a key with `KeyLength` but no
  `ECCCurveName` (`STATUS_INVALID_PARAMETER`).
- *ECDSA*: the signature is r ‖ s at the order's width, big-endian; the
  nonce is random [`again-same=no`] (minwine: RFC 6979 with fresh added
  entropy from Task 35's source); any hash length from 1 to 200 bytes signs,
  0 is `STATUS_INVALID_PARAMETER`; flags 0 or `BCRYPT_PAD_PKCS1` (ignored)
  with no structure, a structure `STATUS_INVALID_PARAMETER`; a public key
  signing `STATUS_INVALID_PARAMETER`, an ECDH key signing or verifying
  `STATUS_NOT_SUPPORTED`; a signature of another length
  `STATUS_INVALID_PARAMETER`, r = 0 or a mismatch
  `STATUS_INVALID_SIGNATURE`. Windows' signatures on all six fixture curves
  verify under minwine and Wycheproof's and CAVP's results are reproduced;
  the high-S twin was not observed (the probe's `order_of` read the wrong
  header fields; fixed for r2), minwine accepts either s.

**8. Agreement, secrets and `BCryptDeriveKey`** (settles D620 items 1 to 4;
[`agree-*`, `derive-*`, `prec-agree`, `prec-derive`]):
- *Z*: the x-coordinate of d·Q big-endian at the field's width (SP 800-56A
  §5.7.1.2), curve25519's RFC 7748 string; `TRUNCATE` answers Z reversed
  [`agree-p256 raw=...`, reproduced from the fixtures on all seven pairs],
  a shorter output keeping its last bytes [`derive-dh truncate16`]; every
  other KDF hashes Z itself (all of r1's `derive-*` outputs reproduced).
- *Agreement*: both keys (`STATUS_INVALID_HANDLE`; a cipher private key
  `STATUS_NOT_SUPPORTED`); a NULL `phAgreedSecret` or flags
  `STATUS_INVALID_PARAMETER`; an ECDSA, RSA or other non-agreement private
  key `STATUS_NOT_SUPPORTED`; keys of other curves or families
  `STATUS_INVALID_PARAMETER`; a key with itself, and a private key as the
  peer, work; a public-only private key raises an access violation on
  Windows [`agree-mismatch public-priv=exc:0xc0000005`], and minwine raises
  it too.
- *Secrets*: a secret owns Z and outlives both keys [`agree-lifetime`]; its
  handle answers `ProviderHandle` and `STATUS_INVALID_HANDLE` to every other
  property, to `BCryptSetProperty`, and to every key export
  [`agree-secret-handle`]; `BCryptDestroySecret` on a key, an algorithm
  handle, NULL or a destroyed secret is `STATUS_INVALID_HANDLE`, and
  `BCryptDestroyKey` on a secret too.
- *`BCryptDeriveKey`*: the secret; a NULL `pcbResult`, flags other than
  `KDF_USE_SECRET_AS_HMAC_KEY_FLAG` (accepted and ignored by HASH) and a
  NULL name `STATUS_INVALID_PARAMETER`, in that order; names exact
  (`STATUS_NOT_SUPPORTED`). A NULL output or a zero length is a size query
  (HASH and HMAC the digest length, TLS_PRF 48, TRUNCATE Z's length;
  SP800_56A_CONCAT and HKDF `STATUS_INVALID_PARAMETER`); a longer buffer
  gets the natural length, a shorter one its first bytes. HASH and HMAC
  default to SHA-1 and take the fixed-length hashes; prepends and appends
  concatenate in array order around Z; HMAC needs `KDF_HMAC_KEY` or the
  flag, not both (keyed with Z it computes HMAC(Z, prepends ‖ Z ‖
  appends)). TLS_PRF needs a label and a seed (32 bytes work), exactly 48
  output bytes; protocols 0x0002, 0x0300, 0x0301, 0x0302, 0xfeff (and none)
  run the TLS 1.0 PRF, 0x0303 and 0xfefd TLS 1.2's with SHA-256 (default)
  or SHA-384. SP800_56A_CONCAT needs AlgorithmID, PartyUInfo and
  PartyVInfo and takes SuppPubInfo and SuppPrivInfo.
- *HKDF* (amends D620 items 2 and 3): Learn's preparation of a secret
  through `HkdfHashAlgorithm` and `HkdfSaltAndFinalize` does not exist on
  26100 (the properties are `STATUS_INVALID_HANDLE`), and every HKDF
  derivation is `STATUS_INVALID_PARAMETER` [`derive-hkdf-secret-*`];
  minwine answers so.
- *Inferences r2 checks* (`derive2-*`): after a successful
  SP800_56A_CONCAT every derivation on the same secret was
  `STATUS_INVALID_PARAMETER` in r1 [`derive-concat-extra` onward], so the
  concatenation spends Z (SP 800-56A Rev. 3 §5.8 has Z destroyed after
  use); minwine marks the secret spent and wipes Z. The hash a list names
  is used, as r1's one output shows for P-256; without one minwine takes
  SHA-256, SHA-384 or SHA-512 by Z's length (Learn's "matching the security
  strength"). r1's `derive-truncate-*`, `-hkdf-sha256` to `-md5` and
  `-list` lines ran on that spent secret and settle nothing.

**9. Slice 2a and slice 2b.** Slice 2a implements items 3 to 8 for RSA,
RSA_SIGN and the 19 modelled ECC names, and the eight exports; generation,
import and signing on DH, DSA, ML-DSA, ML-KEM and the composites, DH
agreement, the CAPI blobs, the 23 other Weierstrass curves and parameters
equal to a modelled curve's answer `STATUS_NOT_IMPLEMENTED` (invariant 5).
Slice 2b implements them and `BCryptEncapsulate`/`BCryptDecapsulate`, with
these r1 facts already in hand: DH's lengths and default groups (item 2);
DSA's lengths, `DSAParameters` not gettable [`gen-dsa-from-params
get-params=0xc00000bb`], the V1/V2 blob checks [`dsablob-malformed-*`]; the
post-quantum blob layouts and checks [`pqblob-*`]; ML-KEM's buffers must be
exactly the secret's and ciphertext's sizes (`STATUS_INVALID_BUFFER_SIZE`
for larger ones) [`kem-mlkem768 ... encaps=0xc0000206`]; every ML-DSA
signature with a padding structure was `STATUS_INVALID_PARAMETER`
[`mldsa-*`], which r2's `pq2` family maps.

**10. What remains open, and run r2.** The probe gains, before `hazard`,
the families `rsa2` (flags 0 with a structure, the hashes r1 did not try
with PSS, OAEP and PKCS#1, `KeyLength` on finalized and pending keys,
`BitLength` above the modulus, a leading-zero and an even modulus, an
unvalidated private key), `ecc2` (ECDSA flags, a named magic into a generic
handle, the zero-point private blob, a nameless full private key,
curve25519's Y and small-order peers, the secret's `ProviderHandle`),
`derive2` (each `BCryptDeriveKey` case of item 8 on a fresh secret,
SP800_56A_CONCAT's hash choice on P-256, P-384 and P-521, TLS_PRF lengths
and protocols) and `pq2` (ML-DSA flags and structures, ML-KEM with exact
sizes), and `order_of` reads `cbFieldLength` and `cbSubgroupOrder` at
their offsets (so `eccsign-*-verify high-s` and `eccblob-malformed-private
d-equals-n` print). Run r2 (`m9-iocp-windows`, `programs=m9_bcrypt_asym_probe`,
`runner=windows-2025`) settles them; until it is applied minwine keeps the
behaviours stated above.

**Amends** D576 (item 2: the 19 modelled names of item 3, each with its `ECCParameters`), D616 (item 4: decided; item 1's curve list and item 6's
blocker: item 3), D617 (items 1 and 3: `bp256`/`bp384` take their `ecdsa`
feature, which enables `ecdsa`'s `der`; the PKCS#1 v1.5 decoding and the
OAEP leading-byte check are compositions; `sha2` moved; item 4 settled by
D623 as item 1 says), D618 (items 1 to 6: items 3 to 5 and 7), D619 (items
1, 2, 6, 7, 8: items 6 and 7), D620 (items 1 to 4 and HKDF: item 8), D621
(item 1: the four families; item 4: `SigGen15` for verification only, RFC
2409/3526 not needed, the files and commit of item 2).

**What this rules out.** A success answer for an operation r1 shows but
does not explain (flags 0 RSA signatures), implicit rejection where Windows
rejects explicitly, a curve minwine cannot compute on reported as
supported, HKDF on secrets, and a KEM export before the slice that
implements ML-KEM.
