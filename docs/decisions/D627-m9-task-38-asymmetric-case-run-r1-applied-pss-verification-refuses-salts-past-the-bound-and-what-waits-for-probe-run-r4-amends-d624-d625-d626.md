# D627. M9 Task 38: asymmetric case run r1 applied: PSS verification refuses salts past the bound, and what waits for probe run r4 (amends D624, D625, D626)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D628
- **Superseded by:** —

**Decision.** minwine follows native run r1 of the `m9_bcrypt_asym` case
(GitHub run 46692225482, `m9-inherit-windows`, `windows-2025`, Windows
Server 2025 10.0.26100.33828, built from ae266ed; filed unedited as
`docs/m9-evidence/task38-bcrypt-asym-case-r1-windows/m9_bcrypt_asym/`,
exit 3, `m9 bcrypt asym: fail`, 54 families ok and three lines failed).
Item 1 settles the first failure: RSA PSS verification refuses a salt
past emLen - hLen - 2 with `STATUS_INVALID_PARAMETER`, as signing does,
and the case expects Windows' answer on the second pass. Items 2 and 3
trace the other two failures to the ECC blob width of the curves whose
order is a byte longer than the field and to the private x of DH keys on
RFC 7919's groups. Neither can be settled from r1 to r3, so the probe
gains a `case1` family for native probe run r4 (item 4). The run's other
54 families confirm item 5's points. Every observation is bcrypt's own
answer on the case's inputs (D607).

**1. PSS verification and the salt bound** (amends D624 item 6, D625
item 3 and D626 item 6):
- *What Windows read.* `r3keys-rsasign rsasign-verify flags0 got
  0xc000000d want 0xc000a000`: the probe verifies a PKCS#1 v1.5
  signature with flags 0 and its `BCRYPT_PKCS1_PADDING_INFO` (`p1`).
  Windows reads flags 0 with a structure as `BCRYPT_PSS_PADDING_INFO`
  (D625 item 3), so `cbSalt` is the 4 bytes at offset 8, after the
  8-byte `p1`. In the case's image (`llvm-nm` of the run's exe:
  `fam_rsasign.p1` at 0x1400cb960, `fam_rsasign.ps` at 0x1400cb968),
  those bytes are the low half of the probe's PSS structure's `pszAlgId`
  pointer.
  - *First pass and r3:* that structure is still zero, so the salt is 0
    and the result is `STATUS_INVALID_SIGNATURE`.
  - *Second pass:* the structure is left pointing at `L"SHA256"`. The salt
    becomes about 2^30 at the preferred base (a random 32-bit value under
    ASLR, at most 95/2^32 likely to fall inside the bound), and Windows
    answers `STATUS_INVALID_PARAMETER`.
- *Rule.* Verification checks the salt with the input length: a salt past
  emLen - hLen - 2 is `STATUS_INVALID_PARAMETER` before the signature is
  checked (`crates/cng/src/asym/rsa.rs` `verify`, sharing `em_len` with
  `sign_check`).
- *Not yet observed.* Windows' exact verification bound, and its order
  against a signature longer than the modulus. Both are probe r4's
  `case1-pss-verify-*` lines. The bound follows signing until r4
  confirms or corrects it.
- *The case.* The second pass compares `rsasign-verify flags0` with
  Windows' r1 answer `0xc000000d` rather than r3's (table `WANT2` in
  `tests/guest-progs/m9_bcrypt_asym.c`). `rsasign-args flags0-pad` stays
  skipped on the second pass, since Windows' answer there was not printed.
  D626 item 6's account of that skip reads "the low half of the next
  static's string pointer".
- Host test: `asym_case_r1_tests::pss_verification_refuses_a_salt_past_the_bound`.

**2. `m2w-ecdsa mw-ecdsa-secP160r1 public-import got 0xc000000d`** (waits
for r4):
- *minwine's blob.* The generic `ECDP` magic, cbKey 21, and X and Y at 21
  bytes each (50 bytes). The point is on secp160r1, and X, Y < p
  (checked by script).
- *What r1 to r3 showed.* Only a fresh key's export header, `cbkey=21`
  (D624 item 3, the order's width because secp160r1's order has 161
  bits). Neither the length of Windows' export nor its re-import was
  printed.
- *Other curves.* The other seven curves of `m2w-ecdsa` import and verify
  on Windows, including two of slice 2b's (secP256k1, brainpoolP512r1,
  nistP192, ...).
- *What r4 settles.* Which width Windows' import takes for the five SEC
  and WTLS curves with a long order and for secP224k1 (field 28, order 29).
  Probe r4's `case1-ecdsa-<curve>` and `case1-ecdh-<curve>` lines print,
  for secP160k1/r1/r2, wtls7, wtls9 and secP224k1 (controls brainpoolP160r1
  and nistP192):
  - Windows' full public and private exports with their lengths and
    `cbKey`.
  - The re-import of each, then the same blob at the field's width, at the
    order's width, and with mixed widths.
  - Each imported key used for an ECDSA verification or an ECDH agreement.

  minwine's export, import and the case's `MW` rows follow that.

**3. `m2w-agree mw-agree-dh2048 private-import got 0xc000000d`** (waits
for r4):
- *minwine's blob.* A key on RFC 7919's ffdhe2048, the group Windows uses
  at 2048 bits without parameters (D624 item 2). y = g^x and x < p - 1,
  but x is drawn at the modulus' full width (D625 item 7: "x is drawn at
  full width in [2, p - 2], as Windows' fixtures' lengths suggest"). This
  one is 2048 bits and above q = (p - 1)/2.
- *Windows' side.* It imports the same key's public blob (`peer-import`
  passed) and refuses the private one.
- *Why D625's rule may not hold.* The fixtures behind it are 1024-bit keys
  on groups Windows generated, not on a named group. No Windows private
  blob on an RFC 7919 group has been observed.
- *Two readings.* r1 cannot tell apart a refusal of x ≥ q from a short
  private-key width for named safe-prime groups (NIST SP 800-56A Rev. 3
  §5.6.1.1.1 allows [1, min(2^N, q) - 1], N ≥ 2s).
- *What r4 settles.* Probe r4's `case1-dh-default` lines print, for
  2048-bit keys:
  - Each generated x's width and whether it is below q: 8 keys at 2048
    bits, 4 at 3072, 2 at 4096.
  - Import statuses for 17 values of x, from 1 and 2 through 2^224 - 1 to
    q - 1, q, q + 1, p - 2 and p - 1. Each is imported with the generated
    y, without validation, and with y recomputed as g^x through an
    agreement with the public key y = 2. Windows' raw secret is
    little-endian, checked on the generated key as `own-raw-is-y`.

  minwine's generation, its import checks and the case's `MW` row follow
  that.

**4. The probe's `case1` family** (`tests/guest-progs/m9_bcrypt_asym_probe.c`,
after `pq3`, before `hazard`):
- *Under minwine.* Exit 0, 664 lines, `done`, empty stderr. Against r3:
  the same 9 recorded differences as D626 item 7 (392 identical, 237
  random-only), plus `case1`'s 24 lines, which r3 does not have.
- *The case.* It lists its own families, so it does not run `case1`, and
  its replay of r3 is unchanged.
- *The run.* Probe run r4, after the main session's commit and push:
  `gh workflow run m9-iocp-windows.yml --ref master -f
  programs=m9_bcrypt_asym_probe -f runner=windows-2025`, filed unedited as
  `docs/m9-evidence/task38-bcrypt-asym-r4-windows/`. Then items 2 and 3
  are applied, the `MW` rows regenerated
  (`CNG_WRITE_ASYM_CASE=1 cargo test -p cng --lib asym_case_tests`), and
  the case runs natively again.

**5. Settled by the case run** (amends D626 items 2 and 6):
- *minwine's outputs, accepted by Windows:*
  - minwine's Composite-ML-DSA signatures verify on Windows (`m2w-pqdsa:
    ok`, the eight signatures with and without a context), confirming
    D626 item 2's reading of composite-sigs -13 to -19 for verification.
  - minwine's RSA PKCS#1 v1.5 signatures and raw RSA equal Windows' bytes.
    Windows verifies minwine's PSS signatures and decrypts its PKCS#1 and
    OAEP ciphertexts (`m2w-rsa: ok`).
  - Windows verifies minwine's ECDSA signatures on seven curves and its
    DSA 1024 and 2048 signatures.
  - The ECDH and X25519 TRUNCATE values agree.
  - Windows decapsulates minwine's ML-KEM-768 and Composite-ML-KEM
    ciphertexts to minwine's secrets.
  - Windows verifies minwine's ML-DSA-44 signatures (pure, with a context,
    external mu).
- *Windows' outputs, accepted by minwine:* the case's Windows-to-minwine
  part and its replays pass on Windows too (`w2m-*: ok`; all 26 lines of
  part 1 ok, and in part 2 the fixtures line and 18 of the 19 families ok).

**Amends:**
- D624, item 6: the salt length is checked at verification with
  `STATUS_INVALID_PARAMETER`, not only by the signature's decoding.
- D625:
  - Item 3: flags 0 read as PSS meets that check.
  - Item 7: DH x at full width waits for r4 on RFC 7919's groups.
- D626:
  - Item 2: verification confirmed on Windows.
  - Item 6: the second pass's `WANT2` expectation and the reworded skip.
  - Item 7: a further probe run, r4, is needed after all.

**What this rules out.** A `native-windows` claim for the case before a
passing native run. Changing the ECC blob width or the DH private x by
guesswork before r4. Comparing the second pass's flags-0 lines with r3's
values.
