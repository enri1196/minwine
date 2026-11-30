# D583. M9 Task 36: validation and evidence: the hash probe, published vectors and the m9_bcrypt_hash case

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D590, D591, D592
- **Superseded by:** —

**Decision.** Task 36's evidence is a native observation probe,
`m9_bcrypt_hash_probe`, applied by an entry per run before the code it
governs; host tests in `crates/cng` against published known-answer
vectors (each with its provenance below) and against the filed native
outputs; and a self-checking guest case, `m9_bcrypt_hash` (`oracle = no`),
checked against both. Pushes and native runs for Task 36 are authorised by
the user (2026-11-30); the main session pushes and dispatches. Recorded in
slice 1, before any code.

**1. `m9_bcrypt_hash_probe`** (`tests/guest-progs/m9_bcrypt_hash_probe.c`),
in `m9_bcrypt_probe`'s style (D573 item 1): kernel32 is its only import;
`bcrypt.dll` is loaded and its functions resolved at run time, so it runs
where they are missing; each family runs in its own thread of at most 60 s
with its exception caught; every line is `observe <family>-<key>
<values>`, statuses in hex, no address, pid or host path; digests, MACs
and derived keys print in full only for fixed public inputs. Families
(each settles the points D579 to D582 mark with its name): `kat` (the
known-answer inputs of item 3 for every hash and HMAC), `create`, `data`,
`finish`, `dup`, `destroy`, `oneshot`, `hprops`, `gmac`, `cmac`, `multi`,
`pbkdf2`, `capi`, `kdfkey`, `kdf`, `hkdf`, `prec` and `hazard` (last, as
it may end the process). Its last line is `m9 bcrypt hash probe: done`.
It runs through `.github/workflows/m9-iocp-windows.yml` with
`programs=m9_bcrypt_hash_probe` and `runner=windows-2022` (Windows Server
2022, build 20348, the nearer build to 19045, D570 item 2 and D574 item 1);
a `windows-2025` run is a cross-check the main session may add, and where
the two differ D574 item 1's rule applies. Outputs go unedited to
`docs/m9-evidence/task36-bcrypt-hash-r<N>-windows/`. Wine's answers are not
evidence (D1); a smoke run under Wine only checks that the probe runs.

**2. Host tests** (`crates/cng`, slice 2 on):
- every construction of D580 item 3 and every crate path of D580 item 4
  against the published vectors of item 3;
- SP 800-108 against `kbkdf`'s outputs for fixed lengths (D580 item 2);
- the footprints of D581 item 2 against the matrix's `ObjectLength` and
  `MultiObjectLength` and against the shortest buffers the probe run
  shows;
- the parameter-list translation of D582 (each KDF's required, optional,
  duplicate, unknown and malformed parameters) with the statuses the run
  shows;
- the probe run's own outputs for the fixed inputs, read from the filed
  stdout with `include_str!` (as D576 item 1 does for the matrix), so
  Windows' digests, MACs and derived keys are checks too and no expected
  value is typed by hand.

**3. Published vectors and their provenance** (copied into the tests from
the documents named here; the test names the document and the case):
- SHA1, SHA256, SHA384, SHA512: FIPS 180-4's examples as NIST publishes
  them (CSRC "Examples with Intermediate Values": "abc", the 448-bit
  two-block message, the 896-bit message for SHA-384/512), and records of
  NIST CAVP SHAVS `SHA*ShortMsg.rsp` / `SHA*LongMsg.rsp` (byte-oriented).
- MD5, MD4, MD2: the test suites of RFC 1321, RFC 1320 and RFC 1319
  Appendix A.5 ("", "a", "abc", "message digest", the alphabet, the
  alphanumerics, eight times "1234567890").
- HMAC-MD5 and HMAC-SHA1: RFC 2202 test cases 1 to 7. HMAC-SHA256, -384,
  -512: RFC 4231 test cases 1 to 7 (case 5's truncation applied by the
  test). HMAC-MD4 and HMAC-MD2 have no published vectors: they are checked
  against Windows' outputs for RFC 2202's inputs only, recorded as such.
- AES-CMAC: RFC 4493 §4 (AES-128, messages of 0, 16, 40 and 64 bytes) and
  NIST SP 800-38B's examples for AES-192 and AES-256 (the same messages).
- AES-GMAC: NIST CAVP `gcmEncryptExtIV128.rsp`, `...192`, `...256` records
  with `PTlen = 0` (a GMAC over the AAD), and the GCM specification's
  (McGrew and Viega) test case 1.
- PBKDF2: RFC 6070 (HMAC-SHA1, the four cases that run quickly) and RFC
  7914 §11 (PBKDF2-HMAC-SHA256). RFC 8018 itself publishes no vectors.
- HKDF: RFC 5869 Appendix A, cases 1 to 3 (SHA-256) and 4 to 7 (SHA-1).
- SP 800-108 counter mode: NIST CAVP KBKDF `KDFCTR_gen.rsp` (HMAC-SHA1,
  -SHA256, -SHA384, -SHA512, counter before the fixed data, 32-bit
  counter), the fixed input data fed whole.
- SP 800-56A concatenation: NIST ACVP's KDA one-step (SP 800-56C Rev. 2)
  sample vectors for SHA2-256 and SHA2-512 (usnistgov/ACVP-Server,
  `gen-val/json-files`).
- TLS 1.0/1.1 and 1.2 PRFs: NIST CAVP's SP 800-135 component vectors for
  TLS (master secret and key block derivations, with their labels and
  seeds), and for TLS 1.2 with SHA-256 the vector posted to the IETF TLS
  list for the label "test label" (a second source, used only if its text
  is retrieved verbatim).
- CAPI_KDF and `BCryptDeriveKeyCapi`: no published vectors; checked
  against Windows' outputs (probe `capi`, `kdf`) and against the
  construction computed in the test from the hash crates.
A vector the test cannot reproduce from its document is not typed from
memory: the test is left out and the gap listed in the task record.

**4. `m9_bcrypt_hash`** (validation matrix row 36): a guest program and
conformance case, `oracle = no` (no Wine golden, D49), self-checking: the
published vectors through every export (single, split and empty inputs,
reusable and duplicated objects, multi-hash arrays, every KDF), and the
native run's statuses, sizes and buffer effects for the negative cases.
Its header cites D579 to D583 and the run ids; its `case.txt` names the
evidence. Profiles: `no-display`, and `native-windows` once it passes
natively through `m9-inherit-windows` (which writes the observation
manifest, as for `m9_bcrypt_object`, D573 item 3).

**5. Checks per slice** (claude.md, 2026-11-28): targeted only (the touched
crates' tests, clippy, fmt, `check-lints`, the guest DLL and binary checks,
`api-status --check`, `decisions --check`); `cargo xtask ci --release` once
at the close-out.

**What this rules out.** Expected values typed by hand or from memory,
Wine goldens where Wine differs, a native-windows claim without a filed
run, and an algorithm marked `tested` from one vector.
