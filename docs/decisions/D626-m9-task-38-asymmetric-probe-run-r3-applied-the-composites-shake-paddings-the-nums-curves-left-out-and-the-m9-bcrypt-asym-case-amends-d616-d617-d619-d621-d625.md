# D626. M9 Task 38: asymmetric probe run r3 applied: the composites, the SHAKE paddings, the NUMS curves left out, and the m9_bcrypt_asym case (amends D616, D617, D619, D621, D625)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D627, D628, D629
- **Superseded by:** —

**Decision.** minwine follows native run r3 of `m9_bcrypt_asym_probe`
(GitHub run 46679066641, `windows-2025`, Windows Server 2025
10.0.26100.33828, built from fa0c61e; filed unedited as
`docs/m9-evidence/task38-bcrypt-asym-r3-windows/`, 640 lines, exit 0, last
line `m9 bcrypt asym probe: done`, empty stderr) on the points D625 item 10
left to it. Composite-ML-KEM is the LAMPS composite-KEM construction of
draft-ietf-lamps-pq-composite-kem -10 to -23 and Composite-ML-DSA that of
draft-ietf-lamps-pq-composite-sigs -13 to -19 (items 1 and 2); RSA PSS and
OAEP with SHAKE use SHAKE as a fixed-length hash under MGF1 (item 3); the
three NUMS curves are left out, as the user decided (item 4); and the
self-checking case `m9_bcrypt_asym` replays the probe against r3 and checks
interoperability in both directions (item 6). r3's lines observe bcrypt's
own answers and keys generated in the run (D607).

**1. Composite-ML-KEM** (`crates/cng/src/asym/composite.rs`; drafts
fetched into `target/m9/task-38/s3/drafts/` with SHA-256; identification
scripts and their outputs in `target/m9/task-38/s3/scripts/` and
`s3/comp/cmlkem-identify.txt`):
- *Encodings* (all three sets, from r3's full blobs [`pq3-cmlkem-*
  public=... private=... seed=...`]): the public key is ML-KEM's ek, then
  the uncompressed `04 ‖ X ‖ Y` point or X25519's u; the private key is the
  64-byte ML-KEM seed d ‖ z, then an RFC 5915 ECPrivateKey with the
  namedCurve parameter and no public key (51 bytes for P-256, 64 for P-384)
  or X25519's raw scalar, which Windows stores clamped; the ciphertext is
  ML-KEM's, then the ephemeral point or u. Composite-kem -08 and -09 put
  the traditional public key in the private key, which r3's lengths rule
  out.
- *Combiner*: `SHA3-256(mlkemSS ‖ tradSS ‖ tradCT ‖ tradPK ‖ Label)` with
  the labels `MLKEM768-P256`, X-Wing's `\.//^\` for 768-X25519 and
  `MLKEM1024-P384` (identical text in composite-kem -10 to -23). It
  reproduces r3's `secret` and `tampered-secret` exactly for all three sets
  [`pq3-cmlkem-kem-*`]; earlier revisions' labels and orders do not.
- *Seed blob*: draft-irtf-cfrg-hybrid-kems §5.5's `expandDecapsKeyG` with
  draft-irtf-cfrg-concrete-hybrid-kems -02 to -04's groups: SHAKE256 of the
  32-byte seed gives the ML-KEM seed (64 bytes) and then the group seed; a
  NIST curve's scalar is the first big-endian chunk of the scalar's length
  in [1, n - 1]; X25519's is the 32 bytes. r3's seed blobs expand to r3's
  private blobs.
- *API*: generation from a seed of Task 35's source, the three blobs and
  their checks, properties (`KeyLength` `STATUS_NOT_SUPPORTED`, the KEM
  lengths), and `BCryptEncapsulate`/`BCryptDecapsulate` with ML-KEM's
  exact-size rules; a public-only key decapsulating is
  `STATUS_INVALID_PARAMETER` [`public-decaps=0xc000000d`]. Every composite
  line of r1, r2 and r3 matches under minwine.

**2. Composite-ML-DSA.** Keys and blobs as r3 prints them (ML-DSA public
key ‖ the uncompressed point; the 32-byte ML-DSA seed ‖ the ECPrivateKey;
no seed blob, `STATUS_INVALID_PARAMETER`) [`pq3-cmldsa-*`]; `SignatureLength`
is the ML-DSA signature plus the longest DER ECDSA signature (2492, 3381,
3413, 4731). 26100 signs nothing [`composite-* sign=0xc000000d`], so
minwine answers the size query and refuses every signature, as for ML-DSA
(D625 item 5). Verification follows composite-sigs -13 to -19 (the
revisions whose labels name ECDSA as Windows' parameter-set names do):
M′ = `CompositeAlgorithmSignatures2025` ‖ Label ‖ len(ctx) ‖ ctx ‖ PH(M),
PH SHA-256 for set 44 and SHA-512 for the others, ML-DSA's part over M′
with the Label as its context, the ECDSA part over M′ with SHA-256 (P-256)
or SHA-384 (P-384) in DER through the `ecdsa` crate's `der` encoding; the
drafts' published ECDSA vectors verify. No Windows composite signature
exists; the `m9_bcrypt_asym` case gives Windows minwine's composite
signatures to verify (item 6), whose native run confirms or refutes this
item.

**3. SHAKE in PSS and OAEP** (settles D625 item 3's open point): Windows'
SHAKE128 and SHAKE256 PSS signatures and its SHAKE128 OAEP ciphertext
[`rsa2-hashes SHAKE128-pss=0x0 pss-sig=...`, `SHAKE128-oaep=0x0
oaep-ct=...`] decode with SHAKE taken as a fixed-length hash of 32 or 64
bytes and MGF1 over it (not SHAKE as the mask generator, as RFC 8702 does
for PSS). minwine does so through `digest`'s `XofFixedWrapper` over
`shake`; SHAKE256's OAEP needs a modulus of at least 2 · 64 + 2 + the
message's bytes [`SHAKE256-oaep=0xc000000d` on RSA 1024].

**4. The NUMS curves: left out (the user's decision, 2026-12-01: "Leave
them out").** numsP256t1, numsP384t1 and numsP512t1 stay
`STATUS_NOT_IMPLEMENTED` and Task 38 closes without them: a known
difference from Windows, which makes keys on them [`eccblob-curve-params-
nums*`, `gen-curve-on-key-ecdsa-numsP256t1`]. The reason (D625 item 6):
they are twisted Edwards curves; RustCrypto offers no twisted-Edwards
arithmetic over a chosen prime field, and the only crate with a generic
model, arkworks' `ark-ec` 0.6.0, calls itself "NOT ready for production
use"; `ark-ec` is not adopted. Explicit parameters of curves no crate
defines stay `STATUS_NOT_IMPLEMENTED` likewise (D625 item 2).

**5. Other r3 points.** ML-DSA-44 verification and ML-KEM-768
decapsulation of the ACVP vectors work on Windows as on minwine
[`pq3-mldsa44-acvp-*`, `pq3-mlkem768-acvp-*`]; external mu takes no
padding structure (`BCRYPT_MLDSA_EXTERNAL_MU | BCRYPT_PAD_PQDSA` with an
empty one is `STATUS_INVALID_PARAMETER` [`pq3-mldsa44-acvp-mu-pass-tc91
verify-mu-empty-pad=0xc000000d`]; minwine accepted it before this slice);
flags 0 with no structure verifies as pure ML-DSA with an empty context
[`verify-flags0-no-pad=0xc000a000` for a vector with a context]. curve25519
refuses the two order-8 u values as minwine chose [`ecc2-x25519
peer-order8-a-import=0xc000000d`, `-b-`] (D625 item 1).

**6. The `m9_bcrypt_asym` case** (D621 items 5 and 6;
`tests/guest-progs/m9_bcrypt_asym.c`, `tests/conformance/m9_bcrypt_asym/`,
`oracle = no`, profile `no-display` until its native run):
- *Replay*: the program includes the probe, runs every family in r3's
  order and compares each line field by field with r3's line, embedded
  verbatim by its awk line (`crates/cng`'s `the_asym_case_embeds_r3` keeps
  the copy equal to the evidence). Values that depend on the run's own keys
  are compared by shape. Skipped, with these reasons: the NUMS lines (item
  4), `eccblob-params b-changed` (item 4), `rsasign-pss-args
  hash-length-20` (D624 item 6), `rsa2-mod-even` encryption (D625 item 3),
  the CAPI DH/DSA and DSA `RSAPUBLICBLOB` `wrote=` counts (D625 item 7).
- *Replay over r3's keys*: r3's 33 fixtures are imported in place of the
  run's keys and the families that use them run again, so every
  deterministic value (blobs, PKCS#1 v1.5 signatures, raw RSA, secrets,
  every derivation) must equal r3's bytes; randomized outputs keep the
  shape rule. On this second pass `rsasign-args flags0-pad` is skipped: the
  bytes after the probe's PKCS#1 structure, read as PSS's salt (item 3 of
  D625), are the probe's own PSS structure, which the first pass changed.
- *Windows to minwine*: Windows' PSS, SHAKE PSS/OAEP, ECDSA, DSA, PKCS#1 and
  OAEP outputs and r3's composite KEM ciphertexts, verified or decrypted
  under the API with r3's keys (a changed byte must fail).
- *minwine to Windows*: outputs of minwine's own code (`asym_case_tests`'s
  generator, a deterministic test source, written into the program and
  checked by `the_asym_case_embeds_minwine_outputs`): RSA PKCS#1 v1.5 and
  PSS signatures and PKCS#1 and OAEP ciphertexts, ECDSA signatures on eight
  curves (two of slice 2b's), DSA 1024 and 2048 signatures, ECDH, X25519
  and DH key pairs with their TRUNCATE values, ML-KEM-768 and the three
  Composite-ML-KEM ciphertexts, ML-DSA-44 signatures (pure, with a context,
  external mu) and the eight Composite-ML-DSA signatures; the case's native
  run is the interoperability claim, and its pass gives the case its
  `native-windows` profile and `windows-evidence`.
- Under minwine the case passes (`m9 bcrypt asym: pass`, 57 families ok).

**7. The probe under minwine against r3**: 638 lines each; 391 identical,
238 differing only in values of the run's random keys, 9 differing: the
NUMS curves 4, explicit parameters 1 (item 4), PSS over a non-hash length 1
(D624 item 6), even-modulus encryption 1 (D625 item 3), and two one-byte
random outputs (`derive-hash-lengths`, `derive2-truncate-lengths`).
No further native run of the probe is needed; the case's run settles item
2's verification.

**Amends** D616 (items 1 and 6: the composites' revisions; the NUMS curves
out by the user's decision), D617 (item 3: the composite compositions;
`ecdsa` takes its `der` feature explicitly, which `bp256`/`bp384` already
enabled; `digest`'s `XofFixedWrapper` for SHAKE in PSS/OAEP), D619 (items
1, 5 and 7: SHAKE paddings, composite signatures), D621 (items 5 and 6: the
case as built), D625 (items 3, 6 and 10: settled here).

**What this rules out.** Adopting `ark-ec` for the NUMS curves, a composite
encoding or combiner other than r3's, RFC 8702's SHAKE mask generator for
Windows' PSS, and a `native-windows` claim for the case before its native
run.
