# D614. M9 Task 37: key probe run r2 applied: GCM chaining in the caller's state, ChaCha20-Poly1305 through its crate, opaque blobs and the CFB KEK (amends D609, D610, D611, D612, D613)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D615
- **Superseded by:** —

**Decision.** minwine's authenticated modes, opaque blobs, CFB key-encryption
keys and the points D613 left open follow native run r2 of
`m9_bcrypt_key_probe` (GitHub run 46601572178, `windows-2025`, Windows
Server 2025 Datacenter 10.0.26100.33828 (24H2), built from 26876d8; filed
unedited as `docs/m9-evidence/task37-bcrypt-key-r2-windows/`, 1539 lines,
exit 0, `m9 bcrypt key probe: done`). r2's 1482 lines before `chain2` equal
r1's byte for byte, so r1 reproduces. The items settle `chain2`, `kopaque`
and `kmore` and what D613 item 12 and items 7, 9 and 10 left open,
quoting r2's lines (r1's where marked). CCM's chained calls stay
unobserved (item 4); the probe gains a `chain3` family for run r3. No value
depends on the virtual machine (D607).

**1. GCM chained calls** (D611 item 4; settles D609 item 3's open
question):
- A chained call needs `BCRYPT_AUTH_MODE_CHAIN_CALLS_FLAG`, a MAC context of
  at least 16 bytes and, for an encryption, a `pbIV` of at least 12 bytes
  (r1's chain family passed none and failed); every chained call but the
  last takes a multiple of 16 bytes [`chain2-gcm-16-16-32 c1-st=0x0:16`,
  `chain2-gcm-5-59 c1-st=0xc0000206:5`, `chain2-gcm-mac15-16-48
  c1-st=0xc000000d`, `-mac0-`, `-iv12-16-48 c1-st=0x0`].
- The chain's state lives in the caller's memory, not in the key: after each
  chained call the MAC context holds GHASH's running value, byte-reversed
  (`51caa351...` is SP 800-38D's Y reversed), `cbAAD` the AAD bytes
  absorbed, `cbData` the data bytes done, `dwFlags` gains
  `BCRYPT_AUTH_MODE_IN_PROGRESS_FLAG`, and `pbIV` receives the next data
  block's counter block (its first `cbIV` bytes, at most 16:
  `cafebabefacedbaddecaf88800000003` after one block)
  [`chain2-gcm-16-16-32 c1-st=0x0:16:aad=20:data=16:flags=0x3:mac=51caa351...:iv=...00000003`].
  Two chains interleave on one key, and a chain continues on a duplicate
  [`chain2-gcm-interleaved a-same=yes b-same=yes`, `chain2-gcm-dup same=yes`].
- The last call (no chain flag, `IN_PROGRESS` set) writes the tag and
  clears the state: MAC context (16 bytes) and `pbIV` zeroed, `cbAAD`,
  `cbData` and `IN_PROGRESS` cleared [`c3-st=0x0:32:aad=0:data=0:flags=0x0:mac=000...:iv=000...`];
  a decryption whose tag does not check leaves the state as it was
  [`chain2-gcm-dec-bad-tag c2-st=0xc000a002:32:aad=20:data=32:flags=0x2`].
- The AAD is absorbed when `cbData` is still 0, also on a continuing call,
  and the length block counts every absorption: a first chained call of 0
  bytes followed by the last call absorbs the AAD twice and gives another
  tag than the one-shot's [`chain2-gcm-0-64 ... tag-same=no
  tag=b3ee3f51...`], which minwine reproduces (GHASH over A, A, C and a
  length of 40 bytes of AAD; `crates/cng` test `gcm_chains_against_r2`).
- A decryption does not check `pbIV`: it decrypts, writes the MAC context,
  then writes the counter to `pbIV` and faults on a NULL one, with
  `*pcbResult` untouched [r1 `chain-gcm-dec-good
  c1-st=exc:0xc0000005:untouched ... mac=935fc4d6... c1-plain=yes`].
  minwine writes `*pcbResult` when an authenticated call returns, and at
  least 12 bytes of `pbIV` on a decryption, so it faults the same way.

**2. The authenticated calls' order** (r1 `auth-*`, `prec-encrypt gcm-*`,
`pad-other-modes`): flags; the size (GCM and CCM round a padded size up to
16, ChaCha20-Poly1305 does not [`aes-gcm=0xc000000d:16 chacha=0xc000000d:5`]);
a NULL output with input is a size query, while NULL input, length 0 and
NULL output is an empty message whose tag is computed [`auth-gcm-size
empty-all-null=0x0 empty-tag=7e12e30e...`]; then `*pcbResult`, a short output
`STATUS_BUFFER_TOO_SMALL` before the structure [`gcm-badstruct-short=0xc0000023`],
the padding flag `STATUS_INVALID_PARAMETER`, the structure (present, `cbSize`
of 88 or more, version 1, `dwFlags` within 0x3), the nonce (GCM 1 byte or
more, CCM 7 to 13, ChaCha 12), the tag length (GCM 12 to 16, CCM 4 to 16
even, ChaCha 16), ChaCha's refusal of `pbIV`, then chaining (item 1). A
NULL `pbAuthData` is no AAD [`auth-gcm-args null-aad-20=0x0`]; a NULL `pbTag`
faults [`null-tag-16=exc:0xc0000005`]; a NULL input of length 0 with an
output is an empty message (r1 `kat-gcm-spec-tc1`).

**3. ChaCha20-Poly1305 refuses chained calls** [`chain2-chacha-no-iv
c1-st=0xc000000d:64`, `chain2-chacha-iv16 c1-st=0xc000000d:64`, r1
`chain-chacha-16`, `-32` with MAC contexts of 16 and 32 bytes]: in every form
tried, with and without `pbIV`, with 16 and 32 MAC bytes, on 64-byte pieces,
Windows answers `STATUS_INVALID_PARAMETER` where GCM's same calls succeed.
So, settling D609 item 2 as it provided, CHACHA20_POLY1305 is served by the
`chacha20poly1305` crate directly (0.11.0, its newest version on
crates.io, no newer release candidate, read 2026-12-01; `default-features
= false`, `zeroize`), one-shot only, and its chained calls answer
`STATUS_INVALID_PARAMETER`. A form r1 and r2 did not try (a MAC context
larger than 32 bytes) stays possible in principle; a run that shows one
working is a new entry. The `chacha20` and `poly1305` crates D609 listed
for a composition are not used. GCM keeps its streaming composition over
`aes`, `ctr` (0.10.1) and `ghash` (D609 item 3), because Windows chains it.

**4. CCM: one-shot now, chaining unobserved.** r2's `chain2-ccm-*` passed
8-byte pieces, which a chained call refuses before anything else
[`chain2-ccm-plain c1-st=0xc0000206:8`], so CCM's chaining (how Windows
learns the message length B0 needs) is still not observed. CCM one-shot is
a composition over `aes`, `cbc` (CBC-MAC as CBC with a zero IV) and `ctr`
(SP 800-38C §6); the `ccm` crate, generic over tag and nonce sizes (49
types per key size), checks it in host tests only. A chained or continuing
CCM call that passes item 2's checks answers `STATUS_NOT_IMPLEMENTED`
(invariant 5). The probe gains `chain3` (16-byte pieces, with and without
`pbIV` and a preset `cbData`) for run r3; it runs before `hazard` and
changes no earlier line.

**5. Authentication failures.** GCM writes the unauthenticated plaintext
and returns `STATUS_AUTH_TAG_MISMATCH` [r1 `auth-gcm-dec-tag-bit wrote=60
plaintext-visible=yes`, `auth-gcm-inplace left=plaintext`, `chain2-gcm-dec-bad-tag
plaintext-visible=yes`]; CCM writes zeros [r1 `auth-ccm-dec-tag-bit
zeros=24`]; ChaCha20-Poly1305 leaves the output untouched [r1
`auth-chacha-dec-tag-bit wrote=0`]. minwine returns the same status and
`*pcbResult`, never the plaintext (D611 item 4): GCM authenticates before
decrypting and clears the output, as Windows' own CCM does, the recorded
difference; CCM clears it as Windows does; ChaCha20-Poly1305 decrypts into
a process-heap copy, so the output stays untouched. Earlier calls of a
chain return their plaintext before any tag exists, as on Windows.

**6. Opaque blobs** (D610 item 5, D613 item 9): every algorithm's blob is
the same for two keys of the same bytes [`kopaque-* second-key-differs=none
again-differs=none`]: a header of length, `KSSM`, `0x0001_00nn` (RC4 1, AES
2, DES 3, DESX 4, 3DES 5, 3DES_112 6, RC2 7, XTS-AES 8, CHACHA20_POLY1305
9), the chaining mode (XTS-AES: its data unit), block length, key strength,
key length (RC2 adds its effective length); the key bytes at 28 (RC2 32);
then Windows' expanded key schedule (DESX first repeats its whitening bytes;
AES ends with two words, 16 and 32 times its round count; RC4 holds its
stream state and a 1 at 352); sizes AES 560, 3DES 444, 3DES_112 436, DES
172, DESX 204, RC2 312, RC4 360, XTS-AES 92 for every key length,
CHACHA20_POLY1305 60. minwine writes the header, the key bytes, DESX's
repeat, AES's words and RC4's 1, and zeros where Windows keeps the schedule
(computing SymCrypt's schedule layout would hand-write key expansions D609
rules out); it imports Windows' blobs and its own from the header and the
key bytes, takes XTS-AES's data unit [`kopaque-XTS-AES-unit512
import-msgblock=512`] and RC2's effective length from the blob, and ignores
the mode word as r1 shows [`kblob-opaque-import flip=12:0x0`]. Windows' blob
also carries the key's IV property (r1 `kblob-opaque-AES ... second-key-same=no`
after the IV was set); minwine's does not. Both are recorded differences:
a program sees other bytes from `BCryptExportKey`, and minwine's blobs
import into minwine.

**7. The CFB key-encryption key** (D613 item 10): Windows wraps with the
KEK's mode, RFC 3394's block function becoming one encryption of the
16-byte block in that mode from a zero IV: CBC's is AES itself (RFC 3394),
full-block CFB's makes every step an XOR with E_K(0), so the semiblocks come
back unchanged and A is `A6A6A6A6A6A6A6AA` [`kmore-wrap-cfb-kek-seg16
blob=a6a6a6a6a6a6a6aa00112233...`], CFB8's another mixing
[`-seg1 blob=a6a66422b464f8e9...`]. minwine passes such a block function
to `aes-kw` (`aead::KekBlock`, over `cfb8`/`cfb-mode`) and reproduces both
blobs; ECB, GCM and CCM KEKs keep r1's `STATUS_INVALID_PARAMETER`.

**8. What D613 left open.** A key takes the CFB message block of its
algorithm handle when a program set it, else 1 [`kmore-msgblock-inherit-aes-alg-16
key=16 out=3b3fd92e...`, SP 800-38A F.3.13's first block] (minwine marks
a set `MessageBlockLength` in the handle's flag word with a bit of its
own); a padded decryption of 0 bytes succeeds with 0 [`kmore-unpad-empty
st=0x0 res=0`]; one whose result exceeds an output that holds the
ciphertext less one block is `STATUS_BUFFER_TOO_SMALL` with that result
and the first blocks written [`kmore-unpad-short st=0xc0000023 res=17
wrote=16`], as D613 chose; flags 0x8, 0x10 and 0x20 are
`STATUS_INVALID_PARAMETER` with `*pcbResult` untouched [`kmore-flags`], as
D613 chose; a GCM handle's shortest key buffer is 624 [`kmore-gcm-min
size=623:0xc0000023 size=624:0x0`], as D613 item 3 inferred.

**9. Validation** (D612 items 2 and 4): host tests copy the GCM
specification's test cases 1 to 5, 13 and 14, SP 800-38C's C.1 to C.4 and
RFC 8439 §2.8.2 from the documents, check tampered tags, ciphertexts and
AAD, cross-check the GCM composition against `aes-gcm` (0.11.1) over every
whole-block split of lengths 0 to 99 and the CCM composition against `ccm`
(0.6.1), and check r1's and r2's values (nonce lengths 1 to 128, chain
states, the 0-64 tag, the opaque blobs byte by byte where minwine writes
them, the CFB-KEK blobs). `m9_bcrypt_key` (`oracle = no`) replays every
probe family under minwine against r2's lines (r1's before `chain2`),
fields and lines of the recorded differences masked, profile `no-display`
until a native run of it gives `native-windows` (D612 item 4).

**Amends** D609 (item 2 settled: CHACHA20_POLY1305 through
`chacha20poly1305`; `chacha20`, `poly1305` and `cbc-mac` not used; `ctr`
added; `aes-gcm` and `ccm` stay dev-dependencies), D610 (item 5: every
opaque blob), D611 (item 4 settled for GCM and ChaCha20-Poly1305), D612
(item 4: the case's form; item 1: r3's `chain3`) and D613 (items 7, 9, 10
and 12 as above).

**What this rules out.** Returning unauthenticated GCM plaintext; chain
state kept in the key; a composition for ChaCha20-Poly1305 while Windows
refuses its chaining; CCM chaining code before a run shows it; an opaque
schedule computed by hand-written key expansion.
