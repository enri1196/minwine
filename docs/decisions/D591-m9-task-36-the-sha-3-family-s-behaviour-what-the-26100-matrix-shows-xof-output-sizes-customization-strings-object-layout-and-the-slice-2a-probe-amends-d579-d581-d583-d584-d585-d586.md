# D591. M9 Task 36: the SHA-3 family's behaviour: what the 26100 matrix shows, XOF output sizes, customization strings, object layout, and the slice 2a probe (amends D579, D581, D583, D584, D585, D586)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D592
- **Superseded by:** —

**Decision.** For the nine SHA-3 family algorithms D590 adds, Task 36
takes their algorithm-handle facts from build 26100's matrix (D589) and
everything about their objects from a native run of
`m9_bcrypt_hash_probe` extended in slice 2a (item 7), which the entry
applying that run freezes before any code. Until then the rules below
are minwine's expected answers, each point Windows does not document
marked **to check (probe, <family>)**. The two documented anchors are
Learn's: a fixed-size hash needs `cbOutput` equal to its length, an XOF
"may support a variable output size" whose default is
`BCRYPT_HASH_LENGTH`, and `BCRYPT_HASH_DONT_RESET_FLAG` extracts XOF
output incrementally ("BCryptFinishHash function", read 2026-11-30).
Recorded in slice 2a, before the run and the code.

**Context.** Run r2 (D584) predates the re-base: its algorithm lists are
D579's nine, so it says nothing about these nine. Task 35's run r7 (the
matrix) covers their algorithm handles only. Learn's property page does
not list `FunctionNameString` or `CustomizationString` (read
2026-11-30); mingw-w64's `bcrypt.h` defines the names, and 26100 refuses
them on algorithm handles (D588 item 2, D589 item 5).

**1. What the matrix already fixes** (`docs/m9-cng-matrix.tsv`; `prop`,
`open`, `pseudo` and `setprop` records):

| Algorithm | ObjectLength (HMAC) | HashDigestLength | HashBlockLength | MultiObjectLength (HMAC) | IsKeyedHash | Opens with | Pseudo (HMAC) |
|---|---|---|---|---|---|---|---|
| SHA3-256 | 438 (982) | 32 | 136 | 198,240 (710,272) | 0 (1) | 0x8, 0x20, 0x28, 0x40 | 0x3B1 (0x3E1) |
| SHA3-384 | 438 (982) | 48 | 104 | as SHA3-256 | 0 (1) | as SHA3-256 | 0x3C1 (0x3F1) |
| SHA3-512 | 438 (982) | 64 | 72 | as SHA3-256 | 0 (1) | as SHA3-256 | 0x3D1 (0x401) |
| SHAKE128 | 438 | 32 | 168 | 198,240 | 0 | 0x20, 0x40 | 0x451 |
| SHAKE256 | 438 | 64 | 136 | 198,240 | 0 | 0x20, 0x40 | 0x461 |
| CSHAKE128 | 838 | 32 | 168 | 598,240 | 0 | 0x20 | 0x411 |
| CSHAKE256 | 838 | 64 | 136 | 598,240 | 0 | 0x20 | 0x421 |
| KMAC128 | 854 | 32 | 168 | 614,240 | 1 | 0x20 | 0x431 |
| KMAC256 | 854 | 64 | 136 | 614,240 | 1 | 0x20 | 0x441 |

SHA3-* and SHAKE* answer two `HashOIDList` entries, CSHAKE* and KMAC*
none. Every other open flag is refused as the `open` records say. On
their algorithm handles `BCryptSetProperty` is `STATUS_INVALID_HANDLE`
for every name, `FunctionNameString` and `CustomizationString` included,
and `BCryptGetProperty` refuses both with `STATUS_NOT_SUPPORTED`.

**2. Output sizes** (D581 item 3's finish rule, extended).
- *SHA3-\* and HMAC-SHA3-\**: as every fixed-size hash, `cbOutput` must
  equal `HashDigestLength`, else `STATUS_INVALID_PARAMETER` with nothing
  written (D584 item 4).
- *SHAKE\* and CSHAKE\**: `cbOutput` is the number of bytes squeezed from
  the XOF, the first `cbOutput` bytes of its output stream (the crates'
  `XofReader::read`), so a shorter output is a prefix of a longer one.
  `HashDigestLength` stays the default (32 or 64, the matrix), never the
  last requested size. Whether 0, a NULL output, sizes below or far above
  the default (up to 1 MiB tried) are accepted, and any limit: **to check
  (probe, x3xof, x3oneshot)**.
- *KMAC\**: SP 800-185 encodes the output length `L` in the input, so
  outputs of different lengths are unrelated. minwine's expectation is
  `L = 8 * cbOutput` (KMAC, not KMACXOF) for a one-call finish, which
  NIST's samples (`L` 256 and 512) fix for the default lengths. Whether
  Windows takes `L` from `cbOutput` or from `HashDigestLength`, and
  whether incremental output (below) is KMACXOF (`L` = 0): **to check
  (probe, x3xof)**, read host-side from the printed values computed both
  ways.
- *`BCRYPT_HASH_DONT_RESET_FLAG`* (Learn: for XOFs; its value is 0x1 in
  Microsoft's SDK and absent from mingw-w64's header, so the probe tries
  every bit): a finish with it writes the next `cbOutput` bytes and
  leaves the object squeezing; a later finish without it writes the next
  bytes and then resets a reusable object or finishes a non-reusable one.
  Which bit, its answer on SHA3-\* (expected `STATUS_INVALID_PARAMETER`
  as any unknown flag), and what `BCryptHashData`, `BCryptDuplicateHash`,
  `BCryptSetProperty` and a zero-length finish do between partial
  outputs: **to check (probe, x3xof, x3custom)**.
- `BCryptProcessMultiOperations`'s finish `cbBuffer` for XOF elements, and
  `BCryptHash`'s `cbOutput`, follow the same rules unless the run differs:
  **to check (probe, x3multi, x3oneshot)**.

**3. N and S** (cSHAKE's function name and customization string).
- Expected: `BCryptSetProperty(hHash, FunctionNameString | CustomizationString, ...)`
  on a CSHAKE object, and `CustomizationString` on a KMAC object (whose N
  SP 800-185 fixes as "KMAC"), set before the first `BCryptHashData`;
  the value is bytes, as SP 800-185's strings are, and the empty value is
  the default. minwine keeps N and S as given and builds the cSHAKE state
  from them at the first data, finish or duplicate.
- **To check (probe, x3custom)**: which algorithms accept which name
  (SHA3-\* and SHAKE\* expected to refuse both); before and after data,
  after a finish and after a partial output; ASCII against UTF-16 and a
  trailing NUL (NIST's sample outputs decide which encoding Windows
  hashes); the largest value accepted (up to 1 MiB tried); empty, NULL
  with a length and nonzero flags; setting twice; `BCryptGetProperty` of
  both names on hash handles; whether S survives a reusable object's
  reset and a duplicate; hashes made from the pseudo-handles.

**4. Secrets.** KMAC's key is `BCryptCreateHash`'s `pbSecret`. SHA3-\*,
SHAKE\* and CSHAKE\* take none, so a secret is expected to be
`STATUS_INVALID_PARAMETER` as for every plain hash (D584 item 3);
HMAC-SHA3 takes any length as HMAC does. KMAC's accepted key lengths
(none, 0, 1 to 4096 bytes tried), a NULL key with a length, and the
create flags: **to check (probe, x3create)**.

**5. Object layout** (amends D581 items 1, 2 and 6, D586 item 5). The
48-byte header of D581 item 1, then:
- SHA3-\* and SHAKE\*: one 208-byte state (D590 item 3): 256 bytes
  against `ObjectLength - 22` = 416.
- HMAC-SHA3-\*: `SimpleHmacReset<Sha3_*>`, at most 480 bytes: 528 against
  960.
- CSHAKE\* and KMAC\*: two cSHAKE states, the initial one (N, S and, for
  KMAC, `bytepad(encode_string(K))` absorbed), kept for a reusable
  object's reset, and the running one, replaced by its reader after a
  partial output (also 208 bytes): 464 against 816 and 832. Because N
  and S may arrive after creation (item 3), the KMAC key, N and S are
  kept until the first use in one process-heap block owned by the object,
  wiped and freed at destroy (D581 item 7's rule for KDF secrets); a
  heap allocation failure is `STATUS_NO_MEMORY`.
- The shortest caller buffer (D584 item 2's `ObjectLength - 22` rule) for
  these nine, and for `BCryptDuplicateHash` and `BCryptCreateMultiHash`
  on them: **to check (probe, x3create, x3reuse, x3multi)**. The host test
  of D584 item 2 extends to them.
- Multi-hash elements live in the object's heap block (D586 item 5), so
  `cbPerElement` (240, 272) bounds nothing in minwine. Which of the nine
  `BCryptCreateMultiHash` accepts (SHAKE\* and SHA3-\* open with 0x40;
  CSHAKE\* and KMAC\* cannot, so only their pseudo-handles can try):
  **to check (probe, x3multi)**.

**6. Key derivation with SHA-3 names** (amends D585 items 2, 3, 5 and 6).
Which of the nine `KDF_HASH_ALGORITHM` accepts for each KDF,
`HkdfHashAlgorithm` accepts, `BCryptDeriveKeyPBKDF2` takes as `hPrf`
(HMAC-SHA3 opens and pseudo-handles; KMAC, which reports `IsKeyedHash`
1), and what `BCryptDeriveKeyCapi` computes on their objects past the
digest length: **to check (probe, x3kdf)**. minwine accepts exactly the
names and handles the run accepts; until then D585's lists stand and the
SHA-3 names are refused as unknown (`STATUS_NOT_SUPPORTED`).

**7. The slice 2a probe** (amends D583 item 1, D584 item 1). Appended to
`tests/guest-progs/m9_bcrypt_hash_probe.c`, every line of runs r1 to r3
keeping its key and meaning:
- `multi-late` and `hazard`'s `multi-ops` case open SHA256 with 0x40
  (D584 item 1's bug).
- Families, before `hazard` (`multi-late` stays last): `x3kat`
  (FIPS 180-4 / RFC 1321 inputs at the default length, FIPS 202's
  `Msg0`/`Msg1600` with 512-byte XOF outputs, one million 'a', a split
  input, SP 800-185's cSHAKE and KMAC samples with S as ASCII and UTF-16,
  NIST's HMAC-SHA3 samples and RFC 4231's inputs), `x3create` (opens and
  object lengths, provider objects, caller buffers exact, short, offset,
  empty and NULL, the shortest at offsets 0, 1 and 15, create flags,
  secrets, pseudo-handles), `x3xof` (output sizes 0 to 1 MiB against an
  8192-byte reference, NULL outputs, each finish flag bit, incremental
  output with data, duplicate, zero length, reusable objects and extra
  flag bits), `x3custom` (item 3), `x3reuse` (reusable by create and open
  flag, finished objects, duplicates and the shortest duplicate buffer),
  `x3oneshot` (`BCryptHash` sizes, secrets, pseudo-handles, reusable and
  HMAC handles), `x3props` (every property of their hash handles, plain,
  HMAC, reusable, with S, a pseudo-handle and a multi-hash, plus N and S),
  `x3multi` (each algorithm and open flag, XOF finish sizes, caller
  buffers, and the pseudo-handles 0x41, 0xB1, 0x101, 0x111, 0x121, 0x131,
  0x3B1, 0x3E1, 0x411, 0x431 and 0x451 that D584 item 9 left open),
  `x3kdf` (item 6), and `gaps` (what D585 left "not observed": AES-GMAC as
  PBKDF2's PRF with a valid password length, `BCryptDeriveKeyCapi` past
  16 bytes on AES-CMAC and past the digest on HMAC objects,
  `KDF_KEYBITLENGTH` of 0, 7, 8, 9, 256, 264 and 0x80000000 bits,
  SP800_56A and PBKDF2 with a generic parameter beside the parts or the
  salt, SP800_56A's hash name in 1 to 8 bytes, and HKDF finalized without
  a hash in four forms).
- The run: `.github/workflows/m9-iocp-windows.yml` with
  `programs=m9_bcrypt_hash_probe` and `runner=windows-2025`, filed
  unedited as r4 in `docs/m9-evidence/task36-bcrypt-hash-r4-windows/`. It
  must end with `m9 bcrypt hash probe: done` and exit 0, show each new
  family's `begin-` line with no `family-exception` line, and agree with
  r2 on every line r2 has, apart from the pointer bytes inside
  `HashOIDList` values; the out-of-range index lines now print from
  `multi-late` rather than `multi`, with r2's values. The entry applying
  r4 lists any other difference, and settles every "to check" above and in
  D584 and D585 that names a slice 2a family.
- Built by `cargo xtask guest-progs` (kernel32 its only import, no
  `__chkstk`); under Wine 11.23 (not evidence, D1) it runs to `done`,
  exit 0, its SHA-3 opens answering `STATUS_NOT_IMPLEMENTED`
  (0xC0000002), since Wine lacks the algorithms.

**Not probed.** XOF outputs above 1 MiB and `cbOutput` near 4 GiB (a
buffer that large is not mapped; minwine squeezes what it is asked for);
two threads on one object (D581 item 8); Windows 11 client builds (D587
item 2).

**What this rules out.** Reporting a requested XOF length as
`HashDigestLength`; truncating a longer KMAC output to make a shorter
one; S or N taken as UTF-16 or with its NUL unless the run shows it;
accepting a name, handle or size for these nine that the run refuses, or
refusing one it accepts; code for them before the run is applied.
