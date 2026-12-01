# D628. M9 Task 38: asymmetric probe run r4 applied: the PSS salt bound, the key blobs of the long-order curves, and DH keys on RFC 7919 groups (amends D624, D625, D626, D627)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D629
- **Superseded by:** —

**Decision.** minwine follows native run r4 of `m9_bcrypt_asym_probe`
(GitHub run 46696666660, `windows-2025`, Windows Server 2025
10.0.26100, built from 2e72946; filed unedited as
`docs/m9-evidence/task38-bcrypt-asym-r4-windows/`, 664 lines, exit 0, last
line `m9 bcrypt asym probe: done`, empty stderr). r4 settles the three
points D627 left to its `case1` family. PSS verification takes a salt up
to the modulus' length (item 1). On the curves whose order is a byte
longer than the field, the key blob puts each coordinate at the field's
width at the start of its cbKey slot (item 2). DH keys on RFC 7919's
groups have a short x below q, and their private blobs are checked
against q and y = g^x (item 3). Both failures left over from the case's
native run r1 follow from items 2 and 3, and the case now replays `case1`
against r4 (item 4). r4's lines observe bcrypt's own answers and keys
generated in the run (D607).

**1. PSS verification's salt bound** (amends D627 item 1). The verification
statuses are the same on all four lines [`case1-pss-verify-rsa1024-sha256`,
`-rsa1024-sha512`, `-rsa2048-sha256`, `-rsa512-sha256`]:
- *A salt up to k bytes* (the modulus' length) that is not the
  signature's is `STATUS_INVALID_SIGNATURE`, past emLen - hLen - 2 too
  [`salt-95` to `salt-128=0xc000a000` at 1024 bits, `salt-256` at 2048,
  `salt-64` at 512]. The hash does not change the bound: SHA-512 gives
  `salt-128=0xc000a000` and `salt-129=0xc000000d`.
- *A salt of k + 1 bytes or more* is `STATUS_INVALID_PARAMETER`
  [`salt-129`, `-257`, `-65`, up to `salt-4294967295`]. The salt is checked
  before the signature's length [`sig-long-salt-1073741824=0xc000000d`,
  where a long signature alone is `STATUS_INVALID_SIGNATURE`, D624 item
  6]. A PKCS#1 v1.5 signature read as PSS follows the same rule
  [`pkcs1-sig-salt-1073741824=0xc000000d`, `pkcs1-sig-salt-95=0xc000a000`].
- *Flags 0 with a PSS structure* verifies exactly as `BCRYPT_PAD_PSS`
  [`flags0=0x0`, `flags0-salt-1073741824=0xc000000d`].
- *Signing is unchanged*: a salt past emLen - hLen - 2 is
  `STATUS_INVALID_PARAMETER` (r1 to r3 `rsasign-pss salt=95`).

minwine's `rsa::verify` checks `salt <= k` with the input length
(`crates/cng/src/asym/rsa.rs`). Host tests: `asym_r4_tests::
pss_verification_statuses_are_r4s` recomputes every field of the four
lines over r4's fixtures, and `asym_case_r1_tests::
pss_verification_refuses_a_salt_of_about_2e30` covers case r1's line.

**2. ECC key blobs on the long-order curves** (amends D624 item 3, D625
item 8 and D627 item 2). Applies to secP160k1/r1/r2, wtls7, wtls9 and
secP224k1, which have cbKey = the order's length, 21 or 29:
- *Windows' layout.* `BCRYPT_ECCKEY_BLOB` gives each value a cbKey slot.
  X and Y are big-endian at the field's width at the start of their slot,
  followed by one zero byte. d is big-endian across its whole slot (d < n,
  so it begins with 0x00 on these curves).
  - Example [`case1-ecdsa-secP160r1 public=4543445015000000 4b7c...a06f
    00 42d2...c806 00`]: X and Y read so are on the curve, and d·G is that
    point (checked by script and by the host test).
  - Windows re-imports its own blobs [`own-public=0x0`, `own-private=0x0`,
    `-verify=0x0`, `-agree=0x0`] and signs with r ‖ s at the order's width
    [`sig-len=42`, `58`].
- *Why case r1 failed.* minwine wrote each coordinate right-aligned in its
  slot, a leading zero byte first. Windows reads the first 20 bytes as X,
  which is not on the curve [case r1 `mw-ecdsa-secP160r1 public-import
  got 0xc000000d`].
- *r4's re-encoded variants.* The probe's field-width and mixed-width
  variants dropped a nonzero byte, so they were not imported
  [`public-field=nonzero-dropped`].
- *The controls* (brainpoolP160r1, nistP192, where cbKey is the field's
  length) import as before.
- *minwine.*
  - `ecc::export` writes Windows' layout.
  - `ecc::import` reads each coordinate from the start of its slot, and d
    across its slot. The byte after a coordinate is not read: Windows
    writes 0 there, and no other value has been observed.
  - Internal key material keeps the right-aligned values, and the full
    blobs (`ECCFULL*`, packed at the field's and order's widths) are
    unchanged.
- *Host tests.* `asym_r4_tests::ecc_key_blobs_are_r4s` covers all 16 of
  r4's blobs:
  - each imports;
  - each re-exports to Windows' bytes;
  - on the long-order curves, the right-aligned form is refused, as
    Windows refused it.

  `asym_curve_tests::blobs_round_trip_on_each_new_name` flips Y's last
  field byte.

**3. DH keys on RFC 7919's groups** (amends D625 item 7 and D627 item 3).
The groups are ffdhe2048/3072/4096 with g = 2, which Windows uses without
`DHParameters` (D624 item 2).
- *Generation.* x is short and below q = (p - 1)/2. At 2048 and 3072 bits
  every x is at most 256 bits, and 254 to 256 over 12 keys
  [`case1-dh-default bits=2048 xbits-0=255 ... x-below-q-*=yes`, `bits=3072`].
  At 4096 bits r4's two keys have 382 and 383 bits. This is SP 800-56A
  Rev. 3 §5.6.1.1.4's [1, 2^N - 1], with N = 2 × the security strength
  rounded up to 128 or 192 bits: 256 for 112 and 128, 384 for 152.
  - minwine draws x the same way (`dh::named_bits`, `dh::generate`).
  - Groups other than these keep D625's full-width x in [2, p - 2] (r1's
    1024-bit fixtures).
  - *Open point.* N = 384 at 4096 bits rests on r4's two keys. The probe
    gains a `case1-dh-default-more` line (16 keys at 4096 bits) for a later
    probe run to confirm. The case skips that line, and the case's native
    run does not depend on it.
- *Private-blob import on these groups, with validation*
  [`case1-dh-default bits=2048`, 17 values of x, each with the generated
  y, without validation (`-nv`), and with y = g^x (`-pair`)]:
  - x ≥ q is `STATUS_INVALID_PARAMETER`, checked before y [`x-q=0xc000000d`,
    `x-q-plus-1`, `x-p-minus-2`, `x-p-minus-1`, with any y].
  - Otherwise y ≠ g^x is `STATUS_UNSUCCESSFUL` [`x-changed=0xc0000001`,
    `x1` to `x-q-minus-1` with the generated y].
  - Any x from 1 to q - 1 with y = g^x imports [`x1-pair` to
    `x-q-minus-1-pair=0x0`, `x-2e2046-pair=0x0`], so the generation width
    is not enforced.
  - The existing y range check still applies first [`x-q-pair=0xc000000d`,
    y = 1].
  - Windows' raw secret is little-endian [`own-raw-is-y=yes`, D624 item 8].
- *Without validation* every x imports [`*-nv=0x0`].
- *Other groups* keep r1's rules: y is not compared with g^x (r1
  `dhblob-malformed x-changed=0x0`).
- *minwine:* `dh::import` follows these rules.
- *Host test:* `asym_r4_tests::dh_named_group_private_keys_are_r4s` checks
  the widths, and every status for all 17 x values in their three forms.
- *Case r1's failure* [`mw-agree-dh2048 private-import got 0xc000000d`] was
  minwine's full-width x, which lay above q.

**4. The case** (amends D626 item 6 and D627 item 4):
- *minwine→Windows rows* regenerated: the secP160r1 public blob is now
  Windows' layout, and the DH 2048 key has a short x (with its new y and
  TRUNCATE value).
- *Replay against r4.* After part 1 the case replays the probe's `case1`
  family against r4's lines. These are embedded verbatim as `R4C`, and
  `asym_case_tests::the_asym_case_embeds_r4_case1` checks them (and writes
  them with `CNG_WRITE_ASYM_CASE=1`).
  - Not compared: the widths of the run's random x (`xbits-*`), and the
    4096-bit line added after r4.
  - Randomly keyed values are compared by shape, as in part 1.
- *Under minwine* the case passes (`m9 bcrypt asym: pass`, 58 lines ok,
  `case1: ok`).
- *Next.* The case is ready for its second native run.

**5. The probe under minwine against r4**: 662 lines in r4, 663 under
minwine.
- 396 identical, and 254 differ only in values of the run's random keys.
- 12 differ:
  - the 9 recorded in D626 item 7 (NUMS 4, explicit parameters 1, PSS over
    a non-hash length 1, even-modulus encryption 1, one-byte random outputs
    2);
  - three `case1-dh-default` lines, whose only differing fields are the
    random x widths.
- One line exists only under minwine: `case1-dh-default-more`, added after
  r4.
- Every `case1` status equals r4's.

**Amends:**
- D624:
  - Item 3: the long-order curves' key-blob layout.
  - Item 6: the verification salt bound.
- D625:
  - Item 7: x on RFC 7919's groups.
  - Item 8: cbKey slots as Windows fills them.
- D626, item 6: the case's `case1` replay.
- D627, items 1 to 4: settled here.

**What this rules out.** Right-aligned coordinates in the long-order
curves' key blobs. A full-width x on RFC 7919's groups. Enforcing the
generation width at import. Validating y against g^x on groups that are
not RFC 7919's. Refusing a PSS salt between emLen - hLen - 2 and k at
verification with anything but `STATUS_INVALID_SIGNATURE`.
