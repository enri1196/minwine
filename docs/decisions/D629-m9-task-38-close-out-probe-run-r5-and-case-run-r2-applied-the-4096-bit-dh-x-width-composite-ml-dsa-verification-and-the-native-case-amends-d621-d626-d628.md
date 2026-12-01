# D629. M9 Task 38 close-out: probe run r5 and case run r2 applied: the 4096-bit DH x width, Composite-ML-DSA verification, and the native case (amends D621, D626, D628)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Task 38 closes on two native runs, both built from b351755
(slice 3c) and filed unedited as b7e5b0d:
- *Probe run r5* of `m9_bcrypt_asym_probe`: GitHub run 46700590471,
  `m9-iocp-windows`, `windows-2025`, Windows Server 2025 10.0.26100.33828.
  Filed at `docs/m9-evidence/task38-bcrypt-asym-r5-windows/`; 665 lines,
  exit 0, `done`, empty stderr.
- *Case run r2* of `m9_bcrypt_asym`: GitHub run 46700583479,
  `m9-inherit-windows`, `windows-2025`, 10.0.26100. Filed at
  `docs/m9-evidence/task38-bcrypt-asym-case-r2-windows/m9_bcrypt_asym/`;
  every family ok, `m9 bcrypt asym: pass`, exit 0, no FAIL line, empty
  stderr.

They confirm the last value D628 took from too few observations (item 1)
and Composite-ML-DSA verification (item 2), and make the case
`native-windows` (item 3). The points still unobserved are recorded
choices, not blockers (item 4). As before, the observations are bcrypt's
own answers and keys generated in the runs (D607).

**1. The x width on ffdhe4096 is 384 bits** (amends D628 item 3):
- *What r5 shows.* `case1-dh-default-more`'s 16 keys have x of 379 to 384
  bits, ten of them exactly 384, every x below q. Together with r5's two
  `case1-dh-default bits=4096` keys (384 and 381) and r4's two (382, 383),
  that is 20 keys with none above 384 and the bound reached eleven times.
  This confirms N = 384, the value minwine already draws (`dh::named_bits`).
- *2048 and 3072 bits.* r5's 12 keys repeat r4's widths, 254 to 256.
- *r5 against r4.* Every `case1` status is the same as r4's. Apart from
  the random x widths, r4 and r5 differ only in the two one-byte random
  derivation outputs (`target/m9/task-38/closeout/probe-diff-r4-r5.txt`).
- *minwine against r5.* 396 identical lines, 254 differing only in values
  of the run's random keys, and 13 differing
  (`target/m9/task-38/closeout/probe-diff-r5-minwine.txt`, from slice 3c's
  probe run under minwine):
  - D626 item 7's nine recorded differences;
  - four `case1-dh-default` lines, whose only differing fields are the
    random x widths.

**2. Composite-ML-DSA verification is settled in both directions**
(amends D626 item 2):
- *Windows accepts minwine's signatures.* Windows verifies minwine's eight
  Composite-ML-DSA signatures, with and without a context, in both case
  runs (`m2w-pqdsa: ok`).
- *minwine verifies Windows' keys and blobs.* The case replays r3's
  `composite` and `pq3` families, imports and verifies over r3's keys, and
  r3's own negative lines pass natively in r2 (`composite: ok`, `pq3: ok`).
- *Signing.* 26100 signs nothing with Composite-ML-DSA (size query only,
  D626 item 2), so no Windows signature exists to verify. minwine's reading
  of composite-sigs -13 to -19 is therefore confirmed by Windows accepting
  its signatures, and minwine refuses signing as Windows does.

**3. The case is `native-windows`** (amends D621 items 5 and 6, and D626
item 6):
- *Profiles.* `tests/conformance/m9_bcrypt_asym/case.txt` gains
  `native-windows` in `profiles` and `release-profiles`, with
  `windows-evidence = docs/m9-evidence/task38-bcrypt-asym-case-r2-windows/m9_bcrypt_asym`.
- *Recorded check.* `cargo xtask m9-check --profile native-windows
  m9_bcrypt_asym` passes (`pass (recorded)`;
  `target/m9/task-05/check/native-windows/results.json`, exit 0, empty
  stderr).
- *What r2 checks on Windows* (a pass on every one):
  - the replay of r3's families;
  - the `case1` replay against r4;
  - the replay over r3's own fixtures;
  - Windows' randomized outputs verified and decrypted;
  - minwine's keys, signatures, ciphertexts and secrets accepted:
    - RSA PKCS#1 v1.5 (byte for byte), PSS, PKCS#1 and OAEP ciphertexts;
    - ECDSA on eight curves, including secP160r1 in Windows' blob layout;
    - DSA 1024 and 2048;
    - ECDH, X25519 and DH 2048 TRUNCATE values;
    - ML-KEM-768 and the three Composite-ML-KEM sets;
    - ML-DSA-44 and Composite-ML-DSA.
- *Case run r1's three failures*, settled by D627 and D628, all pass in r2.

**4. What stays unobserved: recorded choices, not blockers:**
- *Long-order curves.* A nonzero byte after a coordinate in a key blob
  (secP160k1/r1/r2, wtls7, wtls9, secP224k1) is not read (D628 item 2).
  Windows writes 0 there; another value is not observed.
- *The ECCFULL blobs* of those five curves: coordinates at the field's
  width, d at the order's, as Learn gives (D625 item 8).
- *Generic DH groups.* The `DHParameters` route to an RFC 7919 group is
  treated as that group, since minwine recognizes the group by p and g. x
  of 0 without validation on those groups is refused as on other groups
  (D628 item 3).
- *DSA.* Seed and Count are checked at Count only (D625 item 7).
- *Keys.* A pseudo-handle key's `ProviderHandle` (D624). A key without a
  length or parameters, and an even p, at DH generation or import (D624,
  D625).
- *Recorded differences with Windows* (D624 item 6, D625 items 3 and 7,
  D626 item 7):
  - PSS over an input that is not the hash's length;
  - RSA encryption with an even modulus;
  - the CAPI DH and DSA exports' writes past the reported size;
  - the DSA keys' partial `RSAPUBLICBLOB` writes.
- *Left out by the user's decision* (D626 item 4): the three NUMS
  twisted-Edwards curves (numsP256t1, numsP384t1, numsP512t1), and explicit
  parameters of curves no crate defines. Both answer
  `STATUS_NOT_IMPLEMENTED`; Task 38 closes without them and does not adopt
  `ark-ec`.

**Amends:**
- D621, items 5 and 6: the case's native run is recorded and the case is
  `native-windows`.
- D626:
  - Item 2: verification confirmed in both directions.
  - Item 6: the case's profiles.
- D628, item 3: N = 384 at 4096 bits confirmed.

**What this rules out.** Another native run before Task 38 closes. A
different x width on ffdhe4096. Treating item 4's recorded choices as open
blockers.
