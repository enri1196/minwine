# D621. M9 Task 38: validation and evidence: the asymmetric probe, published vectors, interoperability in both directions, and the m9_bcrypt_asym case

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D624, D625, D626, D629
- **Superseded by:** —

**Decision.** Task 38's evidence is a native observation probe,
`m9_bcrypt_asym_probe`, applied by an entry per run before the code it
governs; host tests in `crates/cng` against published vectors (each typed
from the document or fetched file named below, never from memory) and
against the filed native outputs; interoperability in both directions
(Windows' keys, signatures, ciphertexts and secrets checked by minwine's
code, and minwine's checked by Windows in a native run of the case
program); and a self-checking guest case, `m9_bcrypt_asym` (`oracle = no`,
the name validation matrix row 38 already uses). Recorded in slice 1,
before any code. It follows D612's shape.

**1. `m9_bcrypt_asym_probe`** (`tests/guest-progs/m9_bcrypt_asym_probe.c`),
in `m9_bcrypt_key_probe`'s style (D612 item 1): kernel32 its only import;
`bcrypt.dll` loaded and its functions resolved at run time
(`BCryptEncapsulate`/`BCryptDecapsulate` looked up quietly and reported);
each family in its own thread of at most 60 s with its exception caught;
standard output flushed around each family; `--skip-<family>`; every line
`observe <family>-<key> <values>`, statuses in hex, no address, pid or
host path; output buffers between guard bytes. Families, each settling the
points D616 to D620 mark with its name: `exports`, `gen`, `props`,
`rsablob`, `eccblob`, `dhblob`, `dsablob`, `pqblob`, `kem`, `rsasign`,
`eccsign`, `dsasign`, `mldsa`, `composite`, `rsaenc`, `agree`, `derive`,
`keyops`, `prec`, `slowgen` (DH without parameters and DSA 3072, which may
take seconds; it stops itself after 40 s) and `hazard` (last: stale
handles and unmapped memory; it may end the process). Last line `m9 bcrypt
asym probe: done`. Run through `.github/workflows/m9-iocp-windows.yml`
with `programs=m9_bcrypt_asym_probe` and `runner=windows-2025` (Windows
Server 2025, build 26100); outputs filed unedited in
`docs/m9-evidence/task38-bcrypt-asym-r<N>-windows/`. Wine's answers are
not evidence (D1). Values a virtual machine sets are not taken (D607);
none is expected in these families (bcrypt's own answers and keys
generated from the system RNG).

**2. Runtime budget.** Keys are generated on Windows once, on first use,
as fixtures: RSA 512, 1024 and 2048; ECDSA and ECDH on P-256, P-384, P-521
(two ECDH keys per curve for agreement); ECDH on secP256k1,
brainpoolP256r1, curve25519 and nistP192 (two each); ECDSA on secP256k1,
brainpoolP384r1 and nistP192; DSA 1024 and 2048 (their parameter
generation the slowest step outside `slowgen`, about a second each on
current hardware); two DH keys over the DSA 1024 group (no DH parameter
generation); ML-DSA-44/65/87 and ML-KEM-512/768/1024. Malformed inputs are
derived from these keys in the same run. `eccblob` makes one key per
listed curve and algorithm (90 cheap generations). Estimate: under 10 s
for every family but `slowgen`, whose own guard keeps it under about 60 s;
the whole run well under `run.ps1`'s 300 s.

**3. Fixtures printed for later slices.** Each fixture prints its full
private blob once (`observe fixture-<tag> ... blob=<hex>`; ML-DSA and
ML-KEM print their seed blobs and public keys). They are throwaway test
keys generated for this run. Every deterministic output (PKCS#1 v1.5
signatures, raw RSA, `TRUNCATE` secrets and KDF outputs over them,
ML-KEM's implicit-rejection secret, the parameters Windows exports) is
then reproducible from the printed keys, and every randomized one (PSS,
OAEP, ECDSA, DSA, hedged ML-DSA, ML-KEM ciphertexts, composite outputs) is
verifiable with them. Host tests read the filed stdout with
`include_str!` (as D583 item 2 and D612 item 2), so no expected value is
typed by hand.

**4. Published vectors** (copied into the tests from the documents and
files named here, each with its section or file and record; a vector not
reproduced from its source is left out and the gap listed):
- RSA: NIST CAVP FIPS 186-4 RSA (`186-3rsatestvectors.zip`:
  `SigGen15_186-3.txt`, `SigVer15_186-3.rsp`, `SigGenPSS_186-3.txt`,
  `SigVerPSS_186-3.rsp`); RSAES-OAEP: the RSA Laboratories PKCS #1 v2.1
  test vectors (`oaep-vect.txt`) or Wycheproof's
  `rsa_oaep_*_test.json`; PKCS#1 v1.5 encryption: Wycheproof
  `rsa_pkcs1_*_test.json` for the failure paths.
- ECDSA: NIST CAVP FIPS 186-4 ECDSA (`186-4ecdsatestvectors.zip`:
  `SigGen.txt`, `SigVer.rsp`, `PKV.rsp` for public-key validation);
  Wycheproof `ecdsa_secp256r1_sha256_p1363_test.json` and its P-384/P-521
  and secp256k1/brainpool p1363 siblings (r ‖ s, the encoding Windows
  uses) for malformed and high-S signatures.
- ECDH: NIST CAVP KAS ECC (`KASTestVectorsECC2016.zip` or the ACVP
  `KAS-ECC-SSC-Sp800-56Ar3` prompt/expected files); Wycheproof
  `ecdh_*_ecpoint_test.json` for invalid points; RFC 7748 §5.2 and §6.1 for
  X25519.
- DH: NIST CAVP KAS FFC (`KASTestVectorsFFC2016.zip` or ACVP
  `KAS-FFC-SSC`); the groups of RFC 2409 §6, RFC 3526 §2 to §7 and RFC
  7919 Appendix A if the run shows Windows uses them by default.
- DSA: NIST CAVP FIPS 186-2/186-3 DSA (`186-2dsatestvectors.zip`,
  `186-3dsatestvectors.zip`: `PQGGen`/`PQGVer` for the seeded parameter
  composition, `SigGen`, `SigVer`).
- ML-DSA: NIST ACVP `ML-DSA-keyGen-FIPS204`, `ML-DSA-sigGen-FIPS204`,
  `ML-DSA-sigVer-FIPS204` (the usnistgov/ACVP-Server JSON files),
  covering pure, pre-hash and external-μ; ML-KEM: ACVP
  `ML-KEM-keyGen-FIPS203` and `ML-KEM-encapDecap-FIPS203` (with the
  decapsulation-key and encapsulation-key checks).
- Composite: the test vectors published with the LAMPS drafts (their
  appendices or repositories), for the revision the run identifies.
- KDFs over secrets: Task 36's vectors (D583 item 3) apply to the
  constructions; `BCryptDeriveKey`'s outputs are checked against the run's
  printed raw secrets.
Wycheproof files are fetched from the C2SP/wycheproof repository at a
pinned commit; the commit and each file's hash go in the task record.

**5. Interoperability in both directions.**
- *Windows to minwine* (slice 2 on): the host tests import the run's
  fixtures into minwine's code, reproduce every deterministic output and
  verify every randomized one.
- *minwine to Windows*: `m9_bcrypt_asym` (item 6) embeds minwine-produced
  fixtures (keys, PSS/ECDSA/DSA/ML-DSA signatures, OAEP/PKCS#1
  ciphertexts, ML-KEM ciphertexts, public keys for agreement), generated
  by the host tests from minwine's own code and written into the case
  program by a generator line (as `m9_bcrypt_key.c`'s rows, D614), so the
  case's native run (`m9-inherit-windows`) shows Windows verifying,
  decrypting, decapsulating and agreeing on minwine's outputs; the same
  program under minwine checks the Windows fixtures. A case line that
  passes on both is the interoperability claim.

**6. `m9_bcrypt_asym`** (validation matrix row 38): guest program and
conformance case, `oracle = no` (D49), self-checking against the vectors
of item 4, the native run's statuses and fixtures, and item 5's embedded
minwine outputs. Profiles: `no-display`, and `native-windows` once it
passes natively. Its header cites D616 to D621 and the run ids.

**7. Checks per slice** (claude.md, 2026-11-28): targeted only; `cargo
xtask ci --release` once at the close-out.

**What this rules out.** Expected values typed by hand or from memory;
Wine goldens; an interoperability claim from one direction only; a
`native-windows` claim without a filed run; an algorithm marked `tested`
from one vector.
