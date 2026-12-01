# D612. M9 Task 37: validation and evidence: the key probe, published cipher vectors and the m9_bcrypt_key case

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D613, D614
- **Superseded by:** —

**Decision.** Task 37's evidence is a native observation probe,
`m9_bcrypt_key_probe`, applied by an entry per run before the code it
governs; host tests in `crates/cng` against published vectors (each typed
from the document and section named below, never from memory) and against
the filed native outputs; and a self-checking guest case, `m9_bcrypt_key`
(`oracle = no`), checked against both. Pushes and native runs for Task 37
are authorised by the user (2026-11-30); the main session pushes and
dispatches. Recorded in slice 1, before any code. It follows D583's shape.

**1. `m9_bcrypt_key_probe`** (`tests/guest-progs/m9_bcrypt_key_probe.c`), in
`m9_bcrypt_hash_probe`'s style (D583 item 1) with `m9_version_probe`'s
switches: kernel32 is its only import; `bcrypt.dll` is loaded and its
functions resolved at run time; each family runs in its own thread of at
most 60 s with its exception caught, and standard output is flushed with
`FlushFileBuffers` before and after each family; `--skip-<family>` leaves a
family out; every line is `observe <family>-<key> <values>`, statuses in
hex, no address, pid or host path; output buffers sit between guard bytes,
so over-writes and unwritten bytes print as counts. Ciphertexts, IVs, tags,
MAC contexts and blobs print in hex only for fixed public inputs (the
published vectors' inputs of item 3, or patterns the program builds).
Families (each settles the points D608 to D611 mark with its name): `kgen`,
`kprops`, `kmode`, `kblob`, `kwrap`, `kdup`, `kdestroy`, `kat`, `desx`,
`enc`, `pad`, `cfb`, `rc4`, `auth`, `chain`, `xts`, `kdfkey`, `asym`,
`prec`, `thread` and `hazard` (last: stale handles and unmapped memory; it
may end the process). Its last line is `m9 bcrypt key probe: done`. It runs
through `.github/workflows/m9-iocp-windows.yml` with
`programs=m9_bcrypt_key_probe` and `runner=windows-2025` (Windows Server
2025, build 26100, the target build, D587); outputs go unedited to
`docs/m9-evidence/task37-bcrypt-key-r<N>-windows/`. Wine's answers are not
evidence (D1); a smoke run under Wine only checks that the probe runs.
Values a virtual machine sets are not taken (D607); none is expected in
these families.

**2. Host tests** (`crates/cng`, slice 2 on):
- every algorithm, mode and key length of D608 item 1 against the
  published vectors of item 3, encryption and decryption, in one piece and
  split across calls where the mode allows it (chained AEAD, CFB, RC4);
- the compositions of D609 item 3 against `aes-gcm`, `ccm` and
  `chacha20poly1305` on generated inputs (lengths 0 to 100, every split);
- tampered tags, ciphertexts and AAD refused; padding failures refused;
- the key footprints of D610 item 1 against the matrix's `ObjectLength`
  and the shortest buffers the run shows;
- the run's own outputs for the fixed inputs, read from the filed stdout
  with `include_str!` (as D583 item 2), so Windows' ciphertexts, tags,
  blobs and statuses are checks too and no expected value is typed by
  hand.

**3. Published vectors and where they come from** (copied into the tests
from the documents named here; the test names the document and the case;
the probe uses their inputs so the native run cross-checks them):
- AES ECB, CBC, CFB8 and CFB128 with 128, 192 and 256-bit keys: NIST SP
  800-38A Appendix F (F.1 ECB, F.2 CBC, F.3 CFB: F.3.7 to F.3.12 CFB8 and
  F.3.13 to F.3.18 CFB128), and FIPS 197 Appendix C (one block per key
  length).
- AES-GCM: NIST CAVP `gcmtestvectors.zip` (`gcmEncryptExtIV128/192/256.rsp`
  with nonzero `PTlen`, and `gcmDecrypt*.rsp` including the `FAIL`
  records), and the GCM specification's (McGrew and Viega) test cases 2 to
  6 if its text is retrieved verbatim (D583 item 3's gap for case 1).
- AES-CCM: NIST SP 800-38C Appendix C (examples C.1 to C.4) and NIST CAVP
  `ccmtestvectors.zip` (`VADT`, `VNT`, `VPT`, `VTT` and the `DVPT`
  decryption-verification records with failures).
- DES: FIPS 81 Appendix B (ECB, CBC, 8-bit CFB and 64-bit CFB examples on
  "Now is the time for all ") and NIST SP 800-17 (the DES known-answer
  tables). 3DES and 3DES_112: NIST SP 800-67 Rev. 2 Appendix B (the TDEA
  example) and NIST CAVP `tdesmmt.zip`/`tdesmct` records for ECB, CBC and
  CFB with keying options 1 and 2 (NIST SP 800-20 for the known-answer
  structure).
- DESX: no published vectors; the definition (D609 item 3) composed from
  `des` in the test and the run's outputs, recorded as such.
- RC2: RFC 2268 §5 (its eight vectors, including effective key lengths 63,
  64, 128 and 129 bits; the ones whose key lengths Windows refuses are
  checked for the refusal).
- RC4: RFC 6229 §2 (keystream at offsets 0 to 4096 for 40, 56, 64, 80,
  128, 192 and 256-bit keys).
- XTS-AES: IEEE Std 1619-2007 Annex B as reproduced by NIST CAVP
  `XTSTestVectors.zip` (`XTSGenAES128.rsp`, `XTSGenAES256.rsp`, data unit
  lengths that are and are not multiples of 128 bits); IEEE's own document
  is not freely published, so the CAVP files are the source.
- ChaCha20-Poly1305: RFC 8439 §2.8.2 and Appendix A.5.
- AES key wrap (`BCRYPT_AES_WRAP_KEY_BLOB`): RFC 3394 §4.1 to §4.6 and NIST
  CAVP `kwtestvectors.zip` (`KW_AE_*`, `KW_AD_*` with failures).
A vector the test cannot reproduce from its document is not typed from
memory: the test is left out and the gap listed in the task record. The
probe's inputs were typed from the documents' well-known values; slice 2
checks each against its document before relying on the run's line, and a
line whose input differs from the document is evidence of Windows' output
for that input only.

**4. `m9_bcrypt_key`** (validation matrix row 37, replacing the planned
`m9_bcrypt_sym` name): a guest program and conformance case, `oracle = no`
(no Wine golden, D49), self-checking: the published vectors through every
export and mode (one-shot, chained, in place, with padding, duplicated,
exported and imported keys, the wrap blob), and the native run's statuses,
sizes and buffer effects for the negative cases. Its header cites D608 to
D612 and the run ids; its `case.txt` names the evidence. Profiles:
`no-display`, and `native-windows` once it passes natively through
`m9-inherit-windows`.

**5. Checks per slice** (claude.md, 2026-11-28): targeted only (the touched
crates' tests, clippy, fmt, `check-lints`, the guest DLL and binary checks,
`api-status --check`, `decisions --check`); `cargo xtask ci --release` once
at the close-out.

**What this rules out.** Expected values typed by hand or from memory, Wine
goldens, a native-windows claim without a filed run, and an algorithm or
mode marked `tested` from one vector.
