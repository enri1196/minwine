# D613. M9 Task 37: key probe run r1 applied: objects, secrets, properties, block, stream and XTS encryption, padding, blobs, wrap, and what waits for r2 (amends D608, D609, D610, D611, D612)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D614
- **Superseded by:** —

**Decision.** minwine's cipher keys follow native run r1 of
`m9_bcrypt_key_probe` (GitHub run 46594783462, `windows-2025`, Windows
Server 2025 Datacenter 10.0.26100.33828 (24H2), built from c3e61e7; filed
unedited as `docs/m9-evidence/task37-bcrypt-key-r1-windows/`, 1482 lines,
exit 0, last line `m9 bcrypt key probe: done`) wherever r1 observed them;
the items below settle each "to check (probe, family)" point of D608 to
D611 that r1 answers, quoting its `observe` lines in brackets, and name what
minwine does where r1 leaves a point open. Slice 2a implements the block
ciphers in CBC, ECB and CFB, RC4, XTS-AES, the three blobs, duplication,
destruction and the key properties; the authenticated modes (GCM, CCM,
ChaCha20-Poly1305) wait for run r2, because r1's `chain` family never got
past its first chained call (item 12). No value in r1 depends on the
virtual machine (D607): the families observe bcrypt's own answers only.

**1. The probe's vectors against their documents** (each document fetched
on 2026-12-01 with a generic client; the line-by-line table and the values
copied from each document are in Task 37's record and
`target/m9/task-37/s2/vectors-check.md`). Of 133 lines checked, 68 equal the
document's output in full and 7 on the prefix the document gives (SP
800-38A's CFB8 examples stop at 18 bytes, FIPS 81 Table D2 at 10, IEEE 1619
vector 4 at one data unit); 14 have no published output (3DES and DESX with
the FIPS 81 IV, 3DES_112, the pattern-keyed CFB defaults, the empty-message
tags), 40 print statuses or relations only, 2 are refusals of the
document's input and 2 differ:
- *Equal*: SP 800-38A F.1, F.2, F.3.7 to F.3.18 (ECB, CBC, CFB8, CFB128
  with AES-128/192/256); FIPS 81 Tables B1, C1, D2 (its 10 bytes), D3; the
  TDEA example; RFC 2268 vectors 1, 2, 3, 5, 6, 7; RFC 6229 §2's key
  0x0102... at all seven lengths, all 18 printed offsets; RFC 3394 §4.1 to
  §4.6; the GCM specification's test cases 1 to 5, 13 and 14 (ciphertext
  and tag); SP 800-38C C.1 to C.4 (ciphertext and tag; Windows' tag is the
  last Tlen bytes of the document's C, the encrypted MAC); RFC 8439
  §2.8.2's tag and the FNV-1a hash of its ciphertext; IEEE P1619 vectors
  1, 2 and 4.
- *Differs: RFC 2268 vector 8* (33-byte key, 129 effective bits): the RFC
  gives `5b78d3a43dfff1f1`, Windows `159a004fed31eced`
  [`kat-rc2-rfc2268-8-alg-eff ... out=159a004fed31eced`]. Windows' value is
  RC2 over the key's first 16 bytes with 129 effective bits, as
  `kgen-secret-RC2` lines 17 to 80 show independently (`keylen=128`,
  `cbkeydata=16`). minwine follows Windows (item 5).
- *Refused: RFC 2268 vector 4* (a 1-byte key): `gen=0xc000000d`; RC2 keys
  are 2 to 16 bytes [`kgen-lengths-RC2 ok=2-80`].
- *Sources corrected* (amends D612 item 3): the TDEA example is NIST SP
  800-67 **Rev. 1** Appendix B.1; Rev. 2 no longer contains it and points to
  NIST's web site. The probe's plaintext "The qufck brown fox jump" is the
  document's hex (P1 = 5468652071756663, "The qufc"), although its prose
  says "quick"; the key and Windows' ciphertext equal the document. The XTS
  vectors are not in NIST CAVP's `XTSTestVectors.zip` (neither tweak
  format); they are IEEE P1619/D16 (May 2007) Annex B vectors 1, 2 and 4,
  retrieved from the Internet Archive's copy of the IEEE 1619 group's
  public mail archive (IEEE's own URL answers 404; the final IEEE 1619-2007
  text was not retrieved). The GCM specification came from the
  `csrc.nist.rip` mirror of NIST's former CSRC pages (NIST's current URL
  answers 404). FIPS 81 is a scan: its OCR read "1f" as "If" and "1a" as
  "la" in Tables D2 and D3, resolved against the page images.

**2. The shared dispatch's order** (D608 item 4, settled where r1 shows it):
- *Key handles*: NULL, an algorithm handle, a hash handle, a misaligned
  value and a destroyed key are `STATUS_INVALID_HANDLE`; a pseudo-handle
  given as a key faults (`exc:0xc0000005`) in every export, as reading it
  does [`kdup-args pseudo=exc:0xc0000005`, `kdestroy-handles`,
  `kdfkey-other-handles pseudo-encrypt=exc:0xc0000005`, `hazard-misaligned
  destroy=0xc0000008`, `hazard-stale`].
- *`BCryptEncrypt`/`BCryptDecrypt`*: a NULL `pcbResult` comes before the
  key [`prec-encrypt nullkey-nullres=0xc000000d nullkey-badflags=0xc0000008`].
- *`BCryptExportKey`*: `pcbResult`, the key, then `*pcbResult` = 0, the
  flags, the blob type [`prec-export nullkey-nullres=0xc000000d
  short-flags=0xc000000d short-flags-res=0`, `kblob-export-args
  lower=0xc00000bb:0`].
- *`BCryptImportKey`*: the handle, `phKey`, the blob type, the buffer, the
  flags, the input [`prec-import nullalg-badtype=0xc0000008
  badtype-nullout=0xc000000d badmagic-short=0xc0000023
  badmagic-flags=0xc000000d`].
- *`BCryptDuplicateKey`*: the key, `phNewKey`, the buffer, the flags
  [`prec-dup nullkey-nullout=0xc0000008 short-flags=0xc0000023`].
- *`BCryptGenerateSymmetricKey`*: D593 item 2's order for every class
  [`prec-genkey nullalg-nullout=0xc0000008 short-badflags=0xc0000023
  nullout-short-badlen-badflags=0xc000000d`]; a hash, asymmetric, RNG or
  key-encapsulation handle is `STATUS_NOT_SUPPORTED` [`kgen-handles
  sha256=0xc00000bb rsa=0xc00000bb ecdh-p256=0xc00000bb rng=0xc00000bb`],
  so D579's `STATUS_NOT_IMPLEMENTED` for those classes ends.

**3. Key objects** (D610 items 1, 2 and 7):
- Every cipher accepts a buffer of `ObjectLength - 30` bytes past the
  padding to a 16-aligned handle, as KDF keys do (D585 item 4), and refuses
  shorter with `STATUS_BUFFER_TOO_SMALL` [`kgen-min-*-aligned`,
  `-offset1`: AES and RC4 624, 3DES 528, 3DES_112 and DES 512, DESX 544,
  RC2 384, XTS-AES 1152, CHACHA20_POLY1305 136]. NULL with a length is
  `STATUS_INVALID_PARAMETER`, length 0 with a buffer
  `STATUS_BUFFER_TOO_SMALL`; NULL and 0 allocate `ObjectLength` bytes in
  the process heap [`kgen-provider-* heap=process heapsize=`].
- A GCM handle's key takes the same buffers (654 accepted although the
  handle reports 3262 [`kmode-gcm-buffer size=654:0x0`]), and a key made in
  CBC in 654 bytes switches to GCM [`kmode-cbc-key-to-gcm set=0x0
  gcm-enc=0x0`]: placement uses the non-GCM `ObjectLength`.
- `BCryptDestroyKey` leaves every byte from the handle to the end of the
  caller's buffer zero, past `ObjectLength` too [`kgen-buffer-AES-plus64
  size=718 ... zero-after=718`; `offset1 zero-after=639 cc-after=15`].
  minwine records the buffer's extent in the key and wipes all of it
  (amends D610 item 7's "the bytes the key used").
- The bytes Windows writes at creation (`used=459` for AES, 124 for
  CHACHA20_POLY1305) are its own undocumented layout; minwine's key (item
  4) writes its own and the probe's `used=` counts differ, a recorded
  difference no program can rely on.
- A key outlives its algorithm handle [`kdestroy-outlives-alg close-alg=0x0
  encrypt=0x0`] and a destroyed key answers `STATUS_INVALID_HANDLE`
  [`kdestroy-caller-buffer again=0xc0000008 encrypt-after=0xc0000008`].

**4. minwine's cipher key** (as built, `crates/cng/src/cipher.rs`
`layout`): the common header with kind 4 (`EXTRA` the buffer's extent);
the mode, CFB message block, RC2 effective length and XTS data unit words
at 48 to 60; the key's IV (16 bytes) at 64; the key bytes at 80 (at most
64); RC4's 258-byte stream state at 144. The block cipher schedules are
rebuilt from the key bytes at each call (D609's crates; nothing kept but
the bytes), so every key fits the shortest buffer (CHACHA20_POLY1305 uses
112 of 136; RC4 402 of 624).

**5. Secrets and key lengths** (D608 item 1, D610 item 3): a secret of a
listed length makes that key, one at or past the longest is truncated to
it, anything else is `STATUS_INVALID_PARAMETER` [`kgen-lengths-AES
ok=16,24,32-80`, `-XTS-AES ok=32,48,64-80` (so XTS-AES takes 384-bit keys),
`-RC2 ok=2-80`, `-RC4 ok=1-80`, `-DES ok=8-80`]. A `BCRYPT_KEY_DATA_BLOB`
takes listed lengths only, except RC2 and RC4 (8-bit steps), which
truncate as a secret does [`kblob-import-lengths-AES ok=16,24,32`, `-RC2
ok=2-80`]. Weak, semi-weak and wrong-parity DES keys are accepted and parity
is ignored [`kgen-des-key-weak-0101 st=0x0`, `f81-parity-flipped ...
same-as-f81-key=yes`]; a 3DES key of three equal parts is DES
[`kgen-3des-key-k1-k2-k3-equal ... same-as-des=yes`]. `KeyStrength`: AES
and RC4 the key's bits, DES 56, 3DES 168, 3DES_112 112, DESX 184, RC2 its
effective length, XTS-AES half the key's bits, CHACHA20_POLY1305 256
[`kgen-secret-*`, `kmode-effkeylen-rc2-alg-40 strength=40`].

**6. Key properties and modes** (D610 items 3 and 4, D611 item 5):
- `BCryptGetProperty` answers `AlgorithmName`, `ProviderHandle` (the
  algorithm handle; a pseudo-handle key's is the provider object),
  `BlockLength`, `KeyLength`, `KeyStrength`, `ChainingMode`,
  `MessageBlockLength`, `IV` (block length bytes, the key's current IV) and
  `PrimitiveType`, with the algorithm handles' size, exact, short and larger
  answers; everything else, `ObjectLength`, `KeyLengths`, `AuthTagLength`
  in CCM and GCM and `EffectiveKeyLength` included, is
  `STATUS_NOT_SUPPORTED` [`kprops-*`].
- `MessageBlockLength` is the block length in CBC and ECB, 1 in CFB until
  set (although the algorithm handle reports the block length), 1 in CCM,
  GCM, RC4 and CHACHA20_POLY1305, and XTS-AES's data unit (0 until set)
  [`kprops-AES-CFB ... v=1`, `cfb-aes-default default-msgblock=1`,
  `kmode-msgblock-*`]. It can be set to 1 or the block length in CFB and to
  a multiple of 16 of at least 16 on XTS-AES (65536 accepted)
  [`kmode-msgblock-xts`, `xts-unit`], other values and lengths
  `STATUS_INVALID_PARAMETER`; in other modes `STATUS_NOT_SUPPORTED` before
  the length is checked [`kmode-msgblock-aes-cbc size2=0xc00000bb`].
- `ChainingMode` is set on a key as on an algorithm handle (D576 item 3)
  [`kmode-key-mode-*`], also on a key made from a pseudo-handle
  [`kmode-pseudo-key-0x1a1 set-ecb=0x0`]; a key keeps its mode when the
  algorithm handle's changes [`kmode-alg-change-after-key`].
- `EffectiveKeyLength` can be set on an RC2 key (16 to 1024), rebuilding
  its schedule, but not read [`kmode-effkeylen-rc2`,
  `kat-rc2-*-key-eff`]; `IV` can be set with exactly the block length (not
  on RC4) [`kmode-iv-*`]; the read-only names are `STATUS_NOT_SUPPORTED`
  [`kmode-readonly-*`].

**7. `BCryptEncrypt` and `BCryptDecrypt` without authentication** (D611
items 1, 2, 3, 5, 6, 7, 8; the rules of `cipher::plan`):
- `dwFlags` bits 0x1, 0x2 and 0x4 are accepted, 0x40, 0x100 and 0x80000000
  `STATUS_INVALID_PARAMETER` [`enc-args`]; 0x8 is not observed and minwine
  refuses it. A `pPaddingInfo` on these modes is `STATUS_INVALID_PARAMETER`
  [`enc-args padinfo-junk=0xc000000d`, `prec-encrypt padinfo-notmultiple`].
- The size is the input's (a padded encryption: the next block multiple
  above it, a full block on a multiple [`enc-size q64-pad=0x0:80`]); an
  input that is not a multiple of the message block is
  `STATUS_INVALID_BUFFER_SIZE` with the input length in `*pcbResult`
  [`enc-size q63=0xc0000206:63`, `prec-encrypt notmultiple-short-res=15`,
  `cfb-aes-full len=1 st=0xc0000206`]. A NULL output is a size query that
  reads no input [`q16-null-in=0x0:16`]. With an output, `*pcbResult`
  receives the size before the other checks: a NULL input is
  `STATUS_INVALID_PARAMETER` [`null-in-len0=0xc000000d
  null-in-len0-res=0`]; a short output `STATUS_BUFFER_TOO_SMALL` with
  nothing written and the IV unchanged [`enc-enc-out-63 st=0xc0000023
  res=64 wrote=0 iv-changed=no`]; then the IV [`prec-encrypt
  badiv-short=0xc0000023`].
- The IV: CBC and CFB write the next chaining value back to `pbIV` (CBC's
  last ciphertext block, CFB's shift register) [`enc-cbc-iv-*`, `cfb-*`];
  a `cbIV` below the block is `STATUS_INVALID_BUFFER_SIZE`, above it fine
  (one block used and written) [`enc-iv-len-*`]; a NULL `pbIV` uses the
  key's own IV, which every CBC or CFB call, with or without `pbIV`,
  leaves at its final chaining value, and which the `IV` property sets and
  reads [`enc-iv-property ... iv-after=7649abac... iv-after-explicit=3ad77bb4...`;
  `enc-iv-null-len0 ... same-as-zero-iv=no`]. ECB and RC4 refuse an IV with
  `STATUS_INVALID_PARAMETER` [`enc-iv-ecb`, `rc4-args iv16=0xc000000d
  iv-null-len4=0x0`].
- Padding: PKCS #7 to the cipher's block, in CFB too [`pad-*-last-block`,
  `pad-other-modes aes-cfb=0x0:16`]; RC4 ignores the flag, XTS-AES refuses
  it [`rc4=0x0:5 xts=0xc000000d:untouched`]. A padded decryption reports
  the ciphertext length as its size [`dq=`], needs an output of the
  ciphertext less one block [`prec-decrypt short-padding=0xc0000023
  short-padding-res=32`, `dec-out-n`], and with a last byte `p` reports
  `cbInput - p` (wrapping) and writes `(cbInput - p) mod block` bytes of the
  last block; a `p` of 0 or past the block, or unequal padding bytes, is
  `STATUS_DATA_ERROR` (0xC000003E) with that same result and output and the
  IV written back [`pad-aes-last0 st=0xc000003e res=32 wrote=16`,
  `last-block-plus1 res=15 wrote=31`, `last-0xff res=4294967073 wrote=17`,
  `two-inconsistent res=30 wrote=30`, `cbc-iv-changed=yes`]. Not observed,
  minwine's: a padded decryption of 0 bytes is `STATUS_INVALID_BUFFER_SIZE`;
  one whose unpadded result exceeds an output that holds the ciphertext
  less one block is `STATUS_BUFFER_TOO_SMALL` with that result.
- Any overlap of input and output works [`enc-overlap-* same-as-separate=yes`]:
  minwine moves the input into the output first and transforms there.
- CFB with message block 1 is CFB8, with the block length full-block CFB
  [`kat-*-cfb8-*`, `-cfb128-*`]; RC4's stream continues across calls and
  directions, failed calls and size queries do not advance it [`rc4-*`].
- XTS-AES: no data unit set, a `pbIV` that is not 8 bytes (NULL
  included), the padding flag, or a length that is not a positive multiple
  of the data unit are `STATUS_INVALID_PARAMETER` with `*pcbResult`
  untouched [`xts-no-unit`, `xts-v1-iv16`, `xts-lengths-unit32`]; the 8
  bytes are the first data unit's sequence number, little-endian, each
  further unit the next [`xts-v2-iv8`, `xts-units-two-in-one-call
  second-unit-is-seq-plus-1=yes`]; `pbIV` is not written back
  [`iv-after=33333333330000000000000000000000`]; keys of 32, 48 and 64 bytes
  (AES-128, -192, -256 halves, Key1 then Key2), identical halves accepted
  [`xts-keys`].

**8. `BCRYPT_KEY_DATA_BLOB`** (D610 item 5): export writes the documented
header and the key bytes (a truncated secret exports its truncation)
[`kblob-keydata-*`, `kgen-secret-* cbkeydata=`], ignores `hExportKey`
[`with-export-key=0x0`], and follows `cipher`'s size conventions (item 2).
Import: below 12 bytes `STATUS_BUFFER_TOO_SMALL`; a wrong magic or
version, a zero length or one past the input `STATUS_INVALID_PARAMETER`;
trailing bytes accepted; `hImportKey` ignored; the key takes the algorithm
handle's mode [`kblob-import-*`]. A KDF key exports its secret as
`KEY_DATA` and duplicates; its `OPAQUE` export, encryption, decryption and
mode are `STATUS_NOT_SUPPORTED`; `KEY_DATA` imports into PBKDF2,
SP800_108_CTR_HMAC and CAPI_KDF handles and is refused by HKDF's with
`STATUS_INVALID_PARAMETER` [`kdfkey-*`] (amends D608 item 5; the other three
KDFs, unobserved, take it as PBKDF2 does). An asymmetric handle refuses
`KEY_DATA`, and an AES handle `RSAPUBLICBLOB`, with `STATUS_NOT_SUPPORTED`
[`asym-symmetric-side`].

**9. `BCRYPT_OPAQUE_KEY_BLOB`** (D610 item 5): XTS-AES's (32-byte key) and
CHACHA20_POLY1305's blobs are plain and minwine writes them as r1 prints
them: the total length, `KSSM`, 0x00010008 or 0x00010009, a word Windows
ignores on import, the block length, the key strength, the key length,
the key bytes, and for XTS-AES 32 zero bytes [`kblob-opaque-XTS-AES blob=`,
`-CHACHA20_POLY1305 blob=`]; import checks the length, magic, algorithm and
block words [`kblob-opaque-import flip=12:0x0 flip=16:0xc000000d`]. The
other seven algorithms' blobs differ between two keys of the same bytes
[`second-key-same=no`], and r1 prints only their size and a hash, so their
header is unknown: minwine answers `STATUS_NOT_IMPLEMENTED` for those
blobs until r2's `kopaque` family shows it, rather than inventing a header
(amends D610 item 5's fallback).

**10. `BCRYPT_AES_WRAP_KEY_BLOB`** (D610 item 5): RFC 3394 under an AES
key in CBC [`kwrap-export-rfc3394-*`]; an AES key in ECB, GCM or CCM, or an
XTS-AES key, is `STATUS_INVALID_PARAMETER`, another algorithm, a KDF key, an
algorithm handle or NULL `STATUS_INVALID_HANDLE` [`kwrap-keks`]; a key
whose length is not a multiple of 8 is `STATUS_INVALID_HANDLE` with 0 in
`*pcbResult`, an 8-byte key wraps to 16 bytes [`kwrap-keys rc2-7=0xc0000008:0
des-8=0x0:16`]; an unwrap that fails, or an 8-byte blob, is
`STATUS_AUTH_TAG_MISMATCH` with no key [`import-tampered=0xc000a002
tampered-out=untouched import-short8=0xc000a002`]. An AES key in CFB wraps
to other bytes than RFC 3394's [`aes-cfb=0x0:differs`]; r1 does not print
them, so minwine answers `STATUS_NOT_IMPLEMENTED` until r2 does.

**11. `BCryptDuplicateKey`** (D610 item 6): the copy keeps the mode, the
IV, the CFB message block, the XTS data unit, RC2's effective length and
RC4's stream position, and is independent of its source and outlives it
[`kdup-settings-*`, `kdup-rc4-midstream same=yes
dup-after-source-destroyed=0x0`]; buffers as for creation [`kdup-buffer-*`,
`kdup-min min=624`].

**12. The authenticated modes: what r1 settles, and r2.** r1's one-shot
lines settle the structure checks (`cbSize` 88 and up, version 1), the
nonce lengths (GCM 1 to 128 bytes, CCM 7 to 13, ChaCha 12), the tag lengths
(GCM 12 to 16, CCM 4 to 16 even, ChaCha 16) and the sizes [`auth-*`]. On a
tag mismatch GCM writes the unauthenticated plaintext to the output
[`auth-gcm-dec-tag-bit st=0xc000a002 wrote=60 plaintext-visible=yes`], CCM
writes zeros [`auth-ccm-dec-tag-bit zeros=24`] and ChaCha20-Poly1305
writes nothing [`auth-chacha-dec-tag-bit wrote=0`]; by D611 item 4 minwine
never returns unauthenticated plaintext, so its GCM clears the output, a
recorded difference. The `chain` family's every first chained call failed
[`chain-gcm-16-16-32 c1-st=0xc000000d`, `chain-gcm-5-59 c1-st=0xc0000206`,
`chain-gcm-dec-good c1-st=exc:0xc0000005`]: it passed no `pbIV`, which
chained calls appear to need for their counter, so r1 settles nothing about
chaining. Slice 2a appends `chain2` (the same plans with a block-length
`pbIV`, and the MAC context, IV and structure printed after each call),
`kopaque` and `kmore` families to the probe (existing lines unchanged) for
run r2; GCM, CCM and ChaCha20-Poly1305 encryption is slice 2b's, after r2,
and until then answers `STATUS_NOT_IMPLEMENTED` (invariant 5). D609 item 2's
question to the user stays open until r2.

**13. Threads and hazards.** Two threads encrypting with one CBC key give
no torn result [`thread-cbc-two-threads bad=0`]; RC4 shared by two threads
gives a stream other than a serial one's [`thread-rc4-two-threads bad=0
next16-same-as-serial=no`], as interleaving does: minwine's busy word per
keystream chunk (D610 item 7) stands. Unmapped keys, inputs, outputs, IVs,
results, padding structures, nonces, tags, exported outputs, imported
inputs and secrets raise `STATUS_ACCESS_VIOLATION` [`hazard-unmapped`];
minwine reads and writes them through guest memory and faults the same
way.

**Amends** D608 (item 1's open key lengths; item 4's orders, item 2 here;
item 5's KDF answers, item 8 here; the `STATUS_NOT_IMPLEMENTED` of
GenerateSymmetricKey for non-cipher classes), D609 (its crates split
between slice 2a, which adds `cipher`, `des`, `rc2`, `rc4`, `cbc`, `ecb`,
`cfb-mode`, `cfb8`, `xts-mode` and `aes-kw`, and slice 2b, which adds
`ctr`, `cbc-mac`, `chacha20`, `poly1305` and the dev-dependency AEAD
crates; versions unchanged, re-read on crates.io 2026-12-01), D610 (items
1, 2, 5, 6, 7 as above), D611 (items 1 to 3 and 5 to 8 settled as above;
item 4 waits for r2) and D612 (item 3's sources; item 1's r2).

**What this rules out.** Following RFC 2268 vector 8 instead of Windows;
an opaque header or a CFB-KEK wrap invented without a run; chained AEAD
code before r2; returning GCM's unauthenticated plaintext; an IV, padding
or size rule other than r1's where r1 shows it.
