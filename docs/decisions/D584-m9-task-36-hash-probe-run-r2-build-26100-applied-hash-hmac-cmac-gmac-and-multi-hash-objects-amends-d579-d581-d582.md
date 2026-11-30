# D584. M9 Task 36: hash probe run r2 (build 26100) applied: hash, HMAC, CMAC, GMAC and multi-hash objects (amends D579, D581, D582)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D591, D592, D593
- **Superseded by:** —

**Decision.** Task 36 applies native run r2 of `m9_bcrypt_hash_probe`
(D583 item 1; GitHub's `windows-2025`, build 26100) to every hash-side
point D579, D581 and D582 marked "to check (probe, <family>)" (families
`kat`, `create`, `data`, `finish`, `dup`, `destroy`, `oneshot`, `hprops`,
`gmac`, `cmac`, `multi`, `prec`, `hazard`), and freezes the answers below
for the nine hash-interface algorithms of D579 item 3. r2 governs, because
build 26100 is minwine's target (D587 items 1 and 3); runs r1 and r3
(build 20348) are history, cited only where they differ (item 1). The KDF
side (`pbkdf2`, `capi`, `kdfkey`, `kdf`, `hkdf`) is D585's, the crate and
layout changes D586's, and the SHA-3 family 26100 adds (SHA3-*, SHAKE*,
CSHAKE*, KMAC*) D590's and D591's. Recorded in slice 2 and revised in
slice 2a (the D587 re-base) before it was committed, before the code that
applies it.

**The runs** (filed unedited; line names below are r2's, so
`create-min-plain-SHA1-0` is the line `observe create-min-plain-SHA1-0 ...`
of `docs/m9-evidence/task36-bcrypt-hash-r2-windows/m9_bcrypt_hash_probe/m9_bcrypt_hash_probe-stdout.txt`):
- **r1**: GitHub run 46419516885, `windows-2022`, Windows Server 2022
  10.0.20348.5870, built from bfdcae3,
  `docs/m9-evidence/task36-bcrypt-hash-r1-windows/m9_bcrypt_hash_probe/`:
  1375 lines, then the process ended with exit code 0xC0000409 (a
  fail-fast) inside `multi-process-bad-ihash4`; families `pbkdf2` to
  `hazard` never ran. Every line before the kill equals r3's except the
  pointer bytes inside `HashOIDList` values (they are addresses in the
  probe's own buffer).
- **r2** (the base): GitHub run 46419520410, `windows-2025`, Windows
  Server 2025 Datacenter 10.0.26100.33828 (24H2), built from bfdcae3,
  `docs/m9-evidence/task36-bcrypt-hash-r2-windows/m9_bcrypt_hash_probe/`:
  2221 lines, exit 0, `done`.
- **r3**: GitHub run 46420565065, `windows-2022`, 10.0.20348.5870, built
  from e1bde17 (the out-of-range index cases moved to a last family,
  `multi-late`),
  `docs/m9-evidence/task36-bcrypt-hash-r3-windows/m9_bcrypt_hash_probe/`:
  2220 lines, exit 0, `done`.

**1. Where 20348 differed (history), and the probe's own bug.** `diff`
of r2 and r3 shows four differences besides addresses (the pointer bytes
inside `HashOIDList` values, which are the probe's own buffer):
- *An out-of-range multi-hash index* (`multi-process-bad-ihash4`,
  `-ihash-ffffffff`: `iHash` 4 or 0xFFFFFFFF on a 4-element object): 26100
  returns `STATUS_SUCCESS` and applies none of the array's operations
  (elements 0 and 2 then finish as the empty input). minwine does the same.
  20348 ended the process with 0xC0000409 (r1); that is no longer an
  answer minwine considers, and `m9_bcrypt_hash` may test the index now
  that its native runs are on `windows-2025`.
- *r3's `multi-late` printed its begin line and nothing else.*
  `fam_multi_late` opened SHA256 with flags 0, and `BCryptCreateMultiHash`
  on a handle opened without 0x40 is `STATUS_NOT_SUPPORTED`
  (`multi-alg-SHA256-0x0 provider=0xc00000bb`), so the family returned
  before its first line. The same bug dropped the `multi-ops=` field of
  `hazard-unmapped` in r2 and r3 (r1 never reached `hazard`). The probe
  of slice 2a opens both handles with 0x40 (D591 item 7); the next
  `windows-2025` run fills them. r2 ran the out-of-range cases inside
  `multi`, so 26100's answer above stands without `multi-late`.
- `kdf-list-SP800_56A_CONCAT-last-cb0` and `hkdf-order-props`: D585 items
  5 and 6 (26100's answers taken).

**2. Object buffers** (`create-*`, `dup-*-min`, `multi-min4`).
- `ObjectLength` and `MultiObjectLength` are the matrix's (D589); a
  provider-allocated object is a process-heap block of exactly that size
  (`heapsize=`), the handle 16-aligned.
- The handle is the first 16-aligned address of a caller's buffer
  (`offset1` gives `in-buffer:15`). The shortest buffer Windows accepts at
  every alignment is the padding to that address plus `ObjectLength - 22`
  bytes, for every hash algorithm and open variant (`create-min-*-0`,
  `-1`, `-15`: SHA1 and SHA256 304/319/305, HMAC 400/415/401, SHA384 and
  SHA512 400 and 560, MD5 288 and 352, MD4 and MD2 288 for both, AES-GMAC
  2896, AES-CMAC 784); `BCryptDuplicateHash` uses the same rule
  (`dup-*-min`) and so does `BCryptCreateMultiHash` with the object's
  total size (`multi-min4 min=3710` for 3732). minwine accepts exactly
  those buffers: D581 item 2's rule, now with numbers. Every minwine
  footprint (D586 item 3) is at most `ObjectLength - 22`, which a host
  test checks.
- A buffer one byte shorter is `STATUS_BUFFER_TOO_SMALL` with the handle
  untouched; a non-NULL buffer of length 0 too (`len0`); a NULL buffer
  with a length is `STATUS_INVALID_PARAMETER` (`null-with-len`).
- Windows uses 185 to 766 bytes of the buffer and zeroes 280 to 776 at
  destroy (`used=`, `zero-after=`); minwine zeroes its own footprint
  (D581 item 5's recorded difference, unchanged). Nothing past the buffer
  is written (`beyond=none`).

**3. `BCryptCreateHash`** (check order from `prec-create`):
1. The algorithm handle: NULL, an unknown value, a closed or zeroed block,
   a hash or a KDF key handle: `STATUS_INVALID_HANDLE`; an algorithm
   handle that is not a hash (AES, RNG, PBKDF2, their pseudo-handles):
   `STATUS_NOT_SUPPORTED` (`create-handle-*`). Hash pseudo-handles work
   (0x41, 0xB1, 0x101, 0x111, 0x121). 0x3A1 is CHACHA20_POLY1305's
   pseudo-handle on 26100 (D589 item 7) and answers
   `STATUS_NOT_SUPPORTED` as every cipher pseudo-handle does
   (`create-handle-pseudo-unknown`, a name from before the re-base, and
   `-pseudo-aes-cbc`): minwine answers from its pseudo-handle map, a
   non-hash algorithm `STATUS_NOT_SUPPORTED`. The SHA-3 family's
   pseudo-handles (0x3B1 to 0x461) are D591's.
2. `phHash` NULL: `STATUS_INVALID_PARAMETER`.
3. The buffer (item 2), before the flags (`len0-flags1` is
   `STATUS_BUFFER_TOO_SMALL`).
4. `dwFlags`: 0 or `BCRYPT_HASH_REUSABLE_FLAG` (0x20); any other bit
   `STATUS_INVALID_PARAMETER` (`create-flags-*`).
5. The secret (`create-secret-*`, `cmac-key-*`, `gmac-badkey*`): a plain
   hash takes none: any non-NULL `pbSecret` or nonzero `cbSecret` is
   `STATUS_INVALID_PARAMETER` (a non-NULL pointer with length 0 included).
   HMAC takes any length, NULL with 0 being the empty key; NULL with a
   length faults (`STATUS_ACCESS_VIOLATION` raised). AES-CMAC takes 16, 24
   or 32 bytes, anything else `STATUS_INVALID_PARAMETER`, the HMAC flag
   changing nothing; AES-GMAC takes 16, 24 or 32, anything else
   `STATUS_INVALID_BUFFER_SIZE` (0xC0000206). HMAC-MD2 and HMAC-MD4
   compute the standard HMAC (RFC 2104) over MD2 and MD4 (`kat-hmac-MD2-*`
   equal the `hmac` crate's outputs).
- A hash is reusable when the create flag is given, when its algorithm
  handle was opened reusable (`create-reusable-handle-SHA256-flags0`), or
  when it was made from a pseudo-handle (`hprops-pseudo-sha256` answers
  `IsReusableHash` 1). D581 item 4's open point.

**4. `BCryptHashData`, `BCryptFinishHash`, `BCryptDestroyHash`.**
- Handles (`data-handles`, `finish-handles`, `destroy-handles`): NULL is
  `STATUS_INVALID_HANDLE` for data and finish but
  `STATUS_INVALID_PARAMETER` for destroy; an algorithm handle, a KDF key,
  a closed or zeroed block likewise (destroying twice: the second
  `STATUS_INVALID_PARAMETER`); a pseudo-handle value is read as memory and
  faults (`exc:0xc0000005`).
- Data: nonzero `dwFlags` is `STATUS_INVALID_PARAMETER` before the input
  is read (`prec data-nullin-flags`); length 0 does nothing (NULL
  allowed); NULL with a length faults.
- Finish: nonzero flags, a NULL output or `cbOutput` other than the digest
  length are `STATUS_INVALID_PARAMETER` with nothing written and the
  state unchanged (`finish-*-short1`, `-long1`, `-double`, `-zero`,
  `-null-*`, `then-exact`). A finish whose output faults leaves the
  object unfinished (`hazard-unmapped finish-after=0x0`).
- After a successful finish a non-reusable object answers data, finish,
  `BCryptDeriveKeyCapi` (and a second finish) with
  `STATUS_INVALID_HANDLE` (`finish-*-twice`, `data-*-cases`); a reusable
  one restarts from its keyed initial state (`second-is-empty-input`).

**5. `BCryptDuplicateHash`** (`dup-*`): a NULL handle or an algorithm
handle `STATUS_INVALID_HANDLE`; a multi-hash `STATUS_INVALID_PARAMETER`;
NULL `phNewHash`, nonzero flags `STATUS_INVALID_PARAMETER`; buffers as
item 2. The copy keeps the reusable flag, the HMAC key, AES-GMAC's nonce
state (`gmac-dup`) and a finished object's finished state (duplicating a
finished object succeeds; the copy then answers `STATUS_INVALID_HANDLE`).

**6. `BCryptHash`** (`oneshot-*`, `prec-oneshot`): the handle as item 3
(a reusable handle and pseudo-handles work); the secret as item 3; then
the input is hashed (NULL with a length faults before the output is
checked); then a NULL output or a wrong `cbOutput` is
`STATUS_INVALID_PARAMETER`, nothing written. HMAC without a secret uses
the empty key. AES-GMAC always answers `STATUS_REQUEST_OUT_OF_SEQUENCE`
(0xC000042A) after a valid key, since no nonce can be given.

**7. Properties of hash and multi-hash handles** (`hprops-*`, D579 item
4). `BCryptGetProperty` answers `AlgorithmName`, `ProviderHandle` (the
algorithm handle given at creation; for a pseudo-handle the provider
object, D576 item 4's value, `prov=other`), `HashDigestLength`,
`IsKeyedHash` (1 for HMAC, AES-CMAC and AES-GMAC, HMAC-MD2/MD4 included),
`IsReusableHash`, `PrimitiveType` (2) and `HashOIDList` (the algorithm
handle's answer for the same open: two OIDs for a plain hash, none for
HMAC, AES-CMAC and AES-GMAC). Every other property, `ObjectLength`,
`HashBlockLength` and `MultiObjectLength` included, is
`STATUS_NOT_SUPPORTED`. Sizes, short and larger buffers and the
`flags1`/`null-cb`/`null-name`/unknown-name answers are Task 35's (D574
item 3). Windows leaves the padding bytes of `HashOIDList` untouched where
minwine writes zeros, as on algorithm handles. `BCryptSetProperty` on a
hash handle is `STATUS_NOT_SUPPORTED` for every name (`hprops-*-set`)
except `IV` on AES-GMAC (item 8); the SHA-3 family's
`FunctionNameString` and `CustomizationString` are D591's.

**8. AES-GMAC's nonce** (D579 item 5, `gmac-*`):
`BCryptSetProperty(hHash, "IV", ...)` sets it: exactly 12 bytes,
anything else `STATUS_INVALID_BUFFER_SIZE`; a NULL input with 12
`STATUS_REQUEST_OUT_OF_SEQUENCE`; nonzero flags
`STATUS_INVALID_PARAMETER`; `BCryptGetProperty(IV)` stays
`STATUS_NOT_SUPPORTED`. Data and finish without a nonce answer
`STATUS_REQUEST_OUT_OF_SEQUENCE` and change nothing; the nonce may be set
after such a refused call. The tag is GCM's with an empty plaintext over
the data as AAD (`gmac-cavp`, `gmac-spec-tc1`, `gmac-key24`, `-key32`
match NIST CAVP and the GCM specification). A reusable object needs a new
nonce after each finish (`gmac-reusable`). `IV` set on an AES-GMAC
algorithm handle is `STATUS_INVALID_HANDLE` (`gmac-alg-iv`): minwine
answers so for `IV` on any hash algorithm handle.

**9. Multi-hash objects** (D581 item 6, `multi-*`, `prec-multi`).
- `BCryptCreateMultiHash`: `nHashes` 0, or a total size
  (`perObject + nHashes * perElement`, computed in 64 bits) above
  0xFFFFFFFF, is `STATUS_INVALID_PARAMETER` (`multi-count-0x10000000`,
  `-0xffffffff`; 1, 2, 8 and 100 work); flags other than 0 and 0x20
  `STATUS_INVALID_PARAMETER`; NULL `phHash` `STATUS_INVALID_PARAMETER`;
  buffers as item 2; these come before the algorithm checks
  (`nomultiflag-n0-flags1`). Then the algorithm handle must have been
  opened with 0x40 (alone or with the HMAC or reusable flag), else
  `STATUS_NOT_SUPPORTED`; HMAC-MD2, HMAC-MD4 and AES-GMAC are
  `STATUS_NOT_SUPPORTED` in every case. Pseudo-handles were not probed by
  r2: until a run answers (**to check (probe, x3multi)**, D591), minwine
  accepts the hash pseudo-handles but those three, as Microsoft's page on
  the function says. A secret on a plain hash is
  `STATUS_INVALID_PARAMETER`; HMAC and AES-CMAC secrets as item 3.
- `BCryptProcessMultiOperations`: the handle first (NULL, a single hash
  or an algorithm handle `STATUS_INVALID_HANDLE`); then `operationType`
  other than 1, a NULL array (with any `cbOperations`), `cbOperations` 0
  or not a multiple of 24, nonzero flags: `STATUS_INVALID_PARAMETER`.
  The whole array is checked before any operation runs: a `hashOperation`
  other than 1 and 2, or a finish whose `cbBuffer` is not the digest
  length, is `STATUS_INVALID_PARAMETER` with nothing applied; an
  out-of-range `iHash` is item 1's answer. Operations then run in array
  order; a data or finish pointer that faults raises the access violation
  after the earlier operations were applied. Windows also applies a later
  operation on another element after such a fault
  (`multi-process-bad-finish-null e2=abc`, as r3 on 20348); minwine stops
  at the fault, a recorded difference no program can rely on (the call
  raises the exception either way).
- Data, finish and `BCryptDeriveKeyCapi` on a multi-hash handle are
  `STATUS_INVALID_HANDLE`, duplicate `STATUS_INVALID_PARAMETER`;
  `HashDigestLength` is answered (`multi-other-calls`). Each element
  starts as the keyed initial state and returns to it after a finish;
  keyed elements share the one secret (`multi-keyed-*`).

**10. Stale handles and unmapped memory** (`hazard-*`): a destroyed hash
is `STATUS_INVALID_HANDLE` for data and finish; an unmapped handle,
object buffer, input or output faults with `STATUS_ACCESS_VIOLATION`
(raised, not returned), as minwine's guest-memory reads already do.

**What this rules out.** Any 20348 answer where 26100 differs (the
fail-fast for an out-of-range index among them);
accepting buffers Windows refuses because minwine's footprint is smaller;
a nonce from anywhere but `BCryptSetProperty(IV)`; answering any hash
property beyond item 7's list.
