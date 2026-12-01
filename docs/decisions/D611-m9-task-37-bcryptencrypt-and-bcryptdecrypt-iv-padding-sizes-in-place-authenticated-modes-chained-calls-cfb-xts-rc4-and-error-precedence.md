# D611. M9 Task 37: BCryptEncrypt and BCryptDecrypt: IV, padding, sizes, in-place, authenticated modes, chained calls, CFB, XTS, RC4 and error precedence

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D613, D614, D615
- **Superseded by:** —

**Decision.** minwine's `BCryptEncrypt` and `BCryptDecrypt` follow
Microsoft's documented contract where Learn states it and the native run of
`m9_bcrypt_key_probe` (D612) everywhere else; every point below that Learn
does not state is **to check (probe, family)**, and even the documented
ones are probed, since a run settles what the words leave open. No rule is
taken from a library's API (Task 37 instruction 4). Recorded in slice 1,
before any code.

**What Learn states** ("BCryptEncrypt function", "BCryptDecrypt function",
"BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO", read 2026-12-01):
- `pbIV`: "This function will modify the contents of this buffer"; it "can
  be NULL if no IV is used"; its size is the algorithm's block length.
- `pbOutput` NULL: the function "calculates the size needed" into
  `*pcbResult` and returns `STATUS_SUCCESS`; `pPaddingInfo` "is not
  modified". Both `pbOutput` and `pbInput` NULL is an error "unless an
  authenticated encryption algorithm is in use", then "an authenticated
  encryption call with zero length data".
- `BCRYPT_BLOCK_PADDING` (0x1): without it `cbInput` "must be a multiple of
  the algorithm's block size" (else `STATUS_INVALID_BUFFER_SIZE`); it "must
  not be used with the authenticated encryption modes (AES-CCM and
  AES-GCM)".
- `pbInput` and `pbOutput` "can be equal" (in place); otherwise "the two
  buffers may not overlap".
- Statuses listed: `STATUS_SUCCESS`, `STATUS_BUFFER_TOO_SMALL`,
  `STATUS_INVALID_BUFFER_SIZE`, `STATUS_INVALID_HANDLE`,
  `STATUS_INVALID_PARAMETER`, `STATUS_NOT_SUPPORTED`, and for decryption
  `STATUS_AUTH_TAG_MISMATCH` (0xC000A002).
- The authenticated structure: `cbSize` and `dwInfoVersion`
  (`BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION`, 1) set by
  `BCRYPT_INIT_AUTH_MODE_INFO`; AES requires a nonce for CCM and GCM;
  `pbMacContext` "must be at least as large as the maximum length of an
  authentication tag"; `cbAAD` and `cbData` "maintained internally" during
  a chain and zero on the first call; `BCRYPT_AUTH_MODE_CHAIN_CALLS_FLAG`
  (0x1) set on every call but the last; `BCRYPT_AUTH_MODE_IN_PROGRESS_FLAG`
  (0x2) "set and maintained internally". The x64 layout (mingw-w64's and
  Learn's `bcrypt.h`): `cbSize` 0, `dwInfoVersion` 4, `pbNonce` 8,
  `cbNonce` 16, `pbAuthData` 24, `cbAuthData` 32, `pbTag` 40, `cbTag` 48,
  `pbMacContext` 56, `cbMacContext` 64, `cbAAD` 68, `cbData` 72,
  `dwFlags` 80; 88 bytes.

**1. IV** (probe `enc`, `cfb`): what `pbIV` holds after CBC (the last
ciphertext block?), CFB-8 and full-block CFB (the shift register?), ECB
(touched or not), on encryption and decryption, after a failing call
(short output, bad padding), and after a size query; a NULL `pbIV` in CBC
(a zero IV, the key's `IV` property, or an error); `cbIV` other than the
block length (0 with a buffer, 8 on AES, 17, the block length with NULL);
an IV given to ECB, RC4, XTS-AES and CHACHA20_POLY1305; an IV given in
GCM/CCM (where the nonce is in the structure).

**2. Sizes and output buffers** (probe `enc`, `pad`): the size a NULL
`pbOutput` reports with and without padding, on encryption and decryption
(for decryption with padding, the ciphertext length or the plaintext's
after unpadding); a short `cbOutput`: the status, what `*pcbResult` holds
(the size needed, 0, or untouched), whether any output byte is written,
whether `pbIV` changes; a larger buffer: whether bytes past the result are
written; `pcbResult` NULL; `cbOutput` ignored with a NULL output; `pbInput`
NULL with `cbInput` 0 and with a length; flags other than
`BCRYPT_BLOCK_PADDING` (0x2, 0x80000000), and the padding flag on RC4,
XTS-AES and CHACHA20_POLY1305; `pPaddingInfo` non-NULL in a non-
authenticated mode. Guard bytes around every output show over-writes and
unwritten bytes.

**3. Padding** (probe `pad`): encryption with `BCRYPT_BLOCK_PADDING` adds
1 to block-length bytes, each equal to the count, and a full block when
`cbInput` is already a multiple (PKCS #7) — whether Windows does exactly
this is checked by decrypting without the flag. Decryption with the flag:
which malformed paddings it refuses (last byte 0, larger than the block,
inconsistent bytes, a short final block) and with which status, whether
the output is written before the check, what `*pcbResult` reports, and a
`cbOutput` that holds the plaintext but not the padded length. minwine
writes this rule itself (D609 item 1 leaves `block-padding` off).

**4. Authenticated modes** (probe `auth`, `chain`):
- *Structure checks*: `cbSize` 0, 87, 89, 96; `dwInfoVersion` 0 and 2;
  `pPaddingInfo` NULL in GCM/CCM/CHACHA20_POLY1305; nonce lengths (GCM 0
  to 16 and 60, CCM 6 to 14, ChaCha 8, 12, 24); tag lengths (each value
  of `AuthTagLength` and its neighbours; NULL `pbTag`); `pbAuthData` NULL
  with a length; `dwFlags` bits other than 0x1 and 0x2; what the call
  writes back into the structure (`cbAAD`, `cbData`, `dwFlags`).
- *Decryption failure*: a wrong tag, a changed ciphertext byte, changed AAD
  and a truncated tag: the status (Learn: `STATUS_AUTH_TAG_MISMATCH`),
  whether the output buffer is written (with plaintext, zeros, or left
  alone), and `*pcbResult`. minwine never returns unauthenticated plaintext
  as valid (Task 37 instruction 3): the run decides only whether the buffer
  is left untouched or cleared, and if Windows writes plaintext there,
  minwine clears it instead and records the difference.
- *Chained calls*: the first call with `BCRYPT_AUTH_MODE_CHAIN_CALLS_FLAG`
  and a MAC context of 16 bytes (and 15, 32, NULL); chunks that are and
  are not multiples of 16 before the last call; AAD given on the first
  call only, or again later; the tag only on the last call (what `pbTag`
  is on the middle calls); the MAC context bytes after each call; the
  structure fields after each call; changing `cbAAD`, `cbData` or the
  nonce mid-chain; two chains interleaved on one key with two structures
  (does the chain state live in the caller's structure and MAC context, or
  in the key?); a chain continued on a duplicated key; a plain call on a
  key with a chain open; CCM's total length (D609 item 3); whether
  CHACHA20_POLY1305 chains at all. minwine keeps the chain state where
  Windows does: if the run shows it in the caller's MAC context and
  structure, minwine stores GHASH's or CBC-MAC's running value there
  (D609 item 3) and nothing in the key.

**5. CFB** (probe `cfb`, `kmode`): Learn says a key's `MessageBlockLength`
is 1 (8-bit CFB) by default; the matrix shows 16 on an AES and 8 on a DES
algorithm handle. Which CFB a fresh key in CFB uses (by ciphertext against
both constructions on SP 800-38A's inputs), which values a key accepts
(1, the block length, others), whether an input that is not a multiple of
the block length is accepted in full-block CFB, and the IV written back.

**6. XTS-AES** (probe `xts`): Learn says `MessageBlockLength` on an XTS key
sets "the size, in bytes, of the XTS Data Unit (commonly 512 or 4096)". The
default (the matrix reports 0 on the handle), an encryption before it is
set, the values accepted (16, 512, 4096, 15, 0), how `pbIV`/`cbIV` gives the
data unit sequence number (8 bytes little-endian, 16 bytes, refused), how
an input of several data units advances it, an input that is not a multiple
of the data unit or shorter than one block, what `pbIV` holds afterwards,
and the key halves (Key1 then Key2, as IEEE 1619; identical halves refused
or not). `xts-mode` applies the tweak minwine computes; IEEE 1619's vectors
check it.

**7. RC4** (probe `rc4`): the stream continues across calls on one key
(RFC 6229's keystream read in pieces), decryption is the same operation and
advances the same stream (one shared position or two), a duplicated key
continues from the source's position (D610 item 6), and an IV or the
padding flag is refused or ignored.

**8. Error precedence** (probe `prec`): for each export, which of a bad
handle, NULL `pcbResult`, bad flags, a bad IV length, an input not a block
multiple, a short output and a bad authenticated structure wins when
several are wrong at once. Where the run shows one wrong argument at a
time only, minwine's order among them is recorded as minwine's (as D593
item 1 does).

**9. Keys of other kinds** (probe `kdfkey`, `asym`): a KDF key, a hash
handle, an algorithm handle, a pseudo-handle, NULL and a destroyed key
given to `BCryptEncrypt`/`BCryptDecrypt`.

**What this rules out.** A status, buffer effect or IV rule taken from a
library; unauthenticated plaintext returned as valid; padding through the
`block-padding` crate; chain state kept in a place Windows does not keep
it; an unchecked length reaching a crate assertion (D609 item 1).
