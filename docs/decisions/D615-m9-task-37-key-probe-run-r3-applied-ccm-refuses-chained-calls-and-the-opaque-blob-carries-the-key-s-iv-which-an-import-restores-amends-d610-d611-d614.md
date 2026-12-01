# D615. M9 Task 37: key probe run r3 applied: CCM refuses chained calls, and the opaque blob carries the key's IV, which an import restores (amends D610, D611, D614)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine's CCM chained calls and its opaque blobs' IV follow
native run r3 of `m9_bcrypt_key_probe` (GitHub run 46606353071,
`windows-2025`, Windows Server 2025 10.0.26100, built from 125a376; filed
unedited as `docs/m9-evidence/task37-bcrypt-key-r3-windows/`, 1562 lines,
exit 0, `m9 bcrypt key probe: done`). r3's lines before `chain3` and its
`hazard` lines equal r2's byte for byte (and r2's before `chain2` r1's;
`crates/cng` test `r3_repeats_r2_and_ccm_refuses_chaining`), so the earlier
runs reproduce. No value depends on the virtual machine (D607).

**1. CCM refuses chained calls** (settles D614 item 4): in every form r3
tried, a first chained CCM call of 16 bytes is `STATUS_INVALID_PARAMETER`
with the size in `*pcbResult` and nothing else changed (no MAC context,
`cbAAD`, `cbData` or flag written): with and without a 16-byte `pbIV`,
with `cbData` 0 and preset to the message length, on encryption and
decryption [`chain3-ccm-no-iv c1-st=0xc000000d:16:aad=0:data=0:flags=0x1:mac=cccc...`,
`-iv16`, `-iv16-cbdata32 ... data=32`, `-no-iv-cbdata32`, and the four
`chain3-ccm-dec-*`]. A piece that is not a multiple of 16 is refused first
with `STATUS_INVALID_BUFFER_SIZE` (r2 `chain2-ccm-plain c1-st=0xc0000206:8`).
minwine answers exactly so: the 16-byte rule, then
`STATUS_INVALID_PARAMETER` for any chained or continuing CCM call. Its
`STATUS_NOT_IMPLEMENTED` there ends. Like CHACHA20_POLY1305 (D614 item 3),
CCM is one-shot on 26100; only GCM chains.

**2. The opaque blob's IV** (settles D614 item 6's IV part): the blob of a
block cipher (AES, 3DES, and so by the same layout DES, 3DES_112, DESX and
RC2) ends with the key's current IV, in its last block-length bytes: after
the IV property is set to 0xA0, 0xA1, ..., the AES blob's bytes 544 to 560
and the 3DES blob's 436 to 444 hold it [`kopiv-AES-CBC-set ... blob=...a0000000400100000000000000000000a0a1a2a3a4a5a6a7a8a9aaabacadaeaf`,
`kopiv-3DES-CBC-set ... blob=...a0a1a2a3a4a5a6a7`]; after one block
encrypted with a NULL `pbIV` advances the key's IV, the blob holds the
advanced value [`kopiv-AES-CBC-advanced ... iv-after=a5b8a704... blob=...a5b8a70456a4fdd5e3ea8abcc4ba63f3`],
in CFB too [`kopiv-AES-CFB-*`]. An import restores the IV from the blob:
the imported key's IV property is the blob's, and its next NULL-`pbIV`
block continues from it [`kopiv-AES-CBC-import-set iv=a0a1...af ...
out=a5b8a704...` (the advanced key's output), `kopiv-AES-CBC-import-advanced
iv=a5b8a704... out=f6ac99ed...`, the same for 3DES and AES CFB]. RC4's,
XTS-AES's and CHACHA20_POLY1305's blobs carry no IV (their layouts are full,
D614 item 6; r1 `kblob-opaque-XTS-AES second-key-same=yes` after the IV was
set). minwine writes the key's IV there at export and restores it at
import, so the behaviour difference D614 item 6 recorded is gone; DES,
3DES_112, DESX and RC2 take the same place by their shared layout, an
inference r2's blobs agree with (their last 8 bytes are a fresh key's zero
IV).

**3. What stays recorded.** The rest of the schedule area stays zeros in
minwine's blob (D614 item 6). r3 also shows that Windows' AES blob in CFB
holds process-specific values before the trailing words (`kopiv-AES-CFB-set
... 1900001996c80000e0a73a73b302000040b83a73b3020000 ...`, addresses of its
own memory), which no program can rely on and minwine does not reproduce.

**Amends** D610 (item 5: the opaque blob's IV), D611 (item 4: CCM's
chaining) and D614 (items 4 and 6 as above).

**What this rules out.** A CCM chained-call implementation 26100 does not
have; an opaque blob that drops the key's IV or an import that ignores it.
