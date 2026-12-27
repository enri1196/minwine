# D581. M9 Task 36: hash, multi-hash and KDF key objects: layout in the object buffer, reuse, duplication, zeroization and threads

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D584, D585, D586, D591, D593, D610, D1424
- **Superseded by:** —

**Decision.** A hash object is a minwine header followed by the RustCrypto
state of D580, both inside the object buffer: the caller's buffer, or, when
`pbHashObject` is NULL and `cbHashObject` 0, a process-heap block of
exactly the algorithm's `ObjectLength` (D574 item 7). The handle is the
first 16-aligned address in the buffer (D574 item 7). Every state D580
measured fits inside Windows' `ObjectLength`; the multi-hash elements that
do not fit Windows' per-element size, and every KDF key's secret, live in
one process-heap block owned by the object, zeroed and freed at destroy
(D569 item 5's rule). Objects copy what they need from the algorithm
handle at creation and never read it again (D574 item 7). Recorded in slice
1, before any code; it applies D569 items 2, 5 to 7 and D574 item 7 to
Task 36's objects.

**1. The header** (minwine's layout; Windows' is undocumented, and a
program sees only the handle value, the buffer bytes and the statuses):

| Offset | Size | Field |
|---:|---:|---|
| 0 | 4 | tag: `tag::HASH` for hash and multi-hash objects, `tag::KEY` for KDF keys (`crates/cng`'s `tag` module, D576 item 4) |
| 4 | 4 | kind: single hash, multi-hash, KDF key (Task 37 adds cipher keys, Task 38 asymmetric keys) |
| 8 | 4 | algorithm table index |
| 12 | 4 | flags: HMAC, reusable, provider-allocated, finished, GMAC nonce set, HKDF finalized |
| 16 | 4 | busy word (item 8) |
| 20 | 4 | bytes this object uses from the handle (what destroy wipes) |
| 24 | 8 | the algorithm handle value, for `ProviderHandle` (never dereferenced) |
| 32 | 8 | the object's process-heap block, or 0 |
| 40 | 4 | multi-hash element count, or KDF secret length |
| 44 | 4 | reserved, 0 |
| 48 | — | the crate state, at its alignment (at most 16, D580 item 5) |

`crates/cng` owns the layout constants and the state types; `bcrypt.dll`
reaches the state in guest memory through one new boundary module,
`guest-dlls/bcrypt/src/ptr.rs` (D569 item 1's `ptr.rs`), whose single
typed-view helper checks alignment and bounds and is the only new `unsafe`
(invariant 4).

**2. Fitting Windows' object lengths.** With the 48-byte header, the bytes
used from the handle are: SHA1 144, SHA256 152, SHA384 and SHA512 256, MD5
and MD4 136, MD2 128; reusable HMAC (`HmacReset`, the larger form) SHA1
208, SHA256 232, SHA384 and SHA512 416, MD5 and MD4 184, MD2 256; AES-CMAC
with AES-256 576; AES-GMAC (an encrypt-only AES key schedule, `GHash`,
`E_K(J0)`, the nonce state, a 16-byte partial block and the two lengths)
under 600. Windows' `ObjectLength`s are 326, 422, 310, 374, 582, 806 and
2918 (matrix). r2 showed Windows using 296 bytes of a SHA256 object and
accepting a buffer one byte short (D574 item 7): the shortest buffer
Windows accepts for each algorithm, variant and misalignment, and the
bytes it uses, are **to check (probe, create)**. Rule: minwine accepts
exactly the lengths Windows accepts and refuses the rest with Windows'
status; a host test checks that every footprint above, plus the worst
misalignment (15 bytes), is at most the shortest length Windows accepted.
If a run shows a shorter accepted length than a footprint allows, the
entry that applies the run decides that algorithm's layout.

**3. States and transitions** (each status **to check (probe, data,
finish, dup)**):
- *Create*: the header, then the state from the crate: `D::new()` for a
  plain hash; `Hmac<D>` (non-reusable) or `HmacReset<D>` (reusable) keyed
  with `pbSecret`; `Cmac<Aes128|192|256>` by key length; GMAC's key
  schedule, `H` and `GHash`. A NULL secret with a nonzero length, a secret
  on a handle that is not keyed, an HMAC object with no secret, and CMAC
  or GMAC key lengths other than 16, 24 and 32: **to check (probe,
  create, cmac, gmac)**. Flags other than `BCRYPT_HASH_REUSABLE_FLAG`:
  **to check (probe, create)**.
- *HashData* appends; length 0 changes nothing; a NULL input with a
  nonzero length is **to check (probe, data)** (an access violation or a
  status).
- *FinishHash* writes the value only when `cbOutput` equals the digest
  length (documented: "This size must exactly match", else
  `STATUS_INVALID_PARAMETER`); then a reusable object resets to its
  initial keyed state (`D::new()`, `HmacReset::reset`, `Cmac`'s reset, GMAC
  as the probe shows) and a non-reusable one is marked finished. On a
  finished non-reusable object, HashData, FinishHash, DuplicateHash and
  DeriveKeyCapi answer Windows' statuses, **to check (probe, data, finish,
  dup, capi)**. Whether a failed FinishHash writes anything or changes the
  state: **to check (probe, finish)**.
- *DuplicateHash* copies the header (with its own buffer, size and
  provider flag) and clones the state; whether the copy keeps the
  reusable flag, and buffer rules as for create: **to check (probe,
  dup)**.
- *DestroyHash*: item 5. A destroyed handle answers as a closed one
  (`STATUS_INVALID_HANDLE` while its memory is unchanged, D574 item 7).
- *BCryptHash* runs create, data and finish on a state on `bcrypt.dll`'s
  stack (no object, no allocation) and wipes it before returning.

**4. Reusable objects and the open flags.** A hash is reusable when its
algorithm handle was opened with `BCRYPT_HASH_REUSABLE_FLAG` or
`BCryptCreateHash` gets it (the documented flag); the matrix answers
`IsReusableHash` 1 on a reusable algorithm handle. Whether a reusable
algorithm handle makes reusable hashes without the create flag: **to check
(probe, create)**.

**5. Zeroization** (D569 item 6). Destroy clears the tag first, then
wipes the bytes the object used (header and state, the count in the
header) with volatile writes and a compiler fence, wipes and frees its
heap block, and frees a provider-allocated object. Windows zeroes the
bytes its own object used and nothing else (296 of a SHA256 object, D574
item 7); minwine's wiped range is its own footprint, so a program that
reads a destroyed caller buffer sees zeros over a different number of
bytes: a recorded difference no program relies on. Bytes past the used
range are never written, as on Windows. The one-shot `BCryptHash` state and
every temporary key block in `bcrypt.dll` are wiped the same way; the
crates' internal stack temporaries are D580 item 1's limitation.

**6. Multi-hash objects** ("BCryptCreateMultiHash function", read
2026-11-30: the buffer is `cbPerObject + nHashes * cbPerElement` from
`MultiObjectLength`; NULL and 0 allocate; the same secret for every
element; objects are always reusable).
- Layout: the header (kind multi-hash, `n`) and, for keyed algorithms, a
  keyed template (`Hmac<D>` or `Cmac<Aes>`, never updated) in the
  per-object part; then the `n` element states at a stride of
  `cbPerElement` when the state fits: plain SHA1, SHA256, SHA384, SHA512,
  MD5, MD4 and MD2 (96 to 208 bytes in 112 to 360), HMAC-SHA1, HMAC-SHA256
  and HMAC-MD5 (128, 144 and 112 bytes in 144, 144 and 128). HMAC-SHA384
  and HMAC-SHA512 (288 bytes against 240) and AES-CMAC (400 to 528 against
  64) keep their element states in one process-heap block of `n` states.
  An element starts as a clone of the template (or `D::new()`) and returns
  to it after each finish.
- Which algorithms and open flags `BCryptCreateMultiHash` accepts (Learn:
  the handle "must have been opened with" `BCRYPT_MULTI_FLAG`, or be a
  pseudo-handle; "not supported for HMAC-MD2, HMAC-MD4, and GMAC"),
  `nHashes` 0 and large values, overflow of the size computation, and the
  buffer rules: **to check (probe, multi)**. The size is computed in 64
  bits; a heap allocation failure is `STATUS_NO_MEMORY`.
- `BCryptProcessMultiOperations`: `operationType` 1
  (`BCRYPT_OPERATION_TYPE_HASH`) over an array of 24-byte
  `BCRYPT_MULTI_HASH_OPERATION` (`iHash` u32 at 0, `hashOperation` u32 at
  4, `pbBuffer` at 8, `cbBuffer` u32 at 16, 4 bytes of padding; mingw-w64's
  `bcrypt.h` and Microsoft's structure page); operations run in array
  order (documented as equivalent to in-order per element). Whether the
  whole array is validated before any operation runs, which status a bad
  element gives and whether earlier operations stay applied, `cbOperations`
  not a multiple of 24 or 0, a NULL array, `iHash` out of range, an unknown
  `hashOperation`, a finish with a wrong `cbBuffer`, and `dwFlags`: **to
  check (probe, multi)**. HashData, FinishHash and DuplicateHash on a
  multi-hash handle, and ProcessMultiOperations on a single hash: **to
  check (probe, multi)**.

**7. KDF keys** (D579 item 2). `BCryptGenerateSymmetricKey` on a KDF
algorithm handle builds a header (tag `KEY`, kind KDF, the algorithm, the
secret's length) in the caller's buffer or a provider block of the
algorithm's `ObjectLength` (702 for all seven, matrix), placed as for
hashes. The secret is copied into one process-heap block of its exact
length, since `KeyLengths` allows up to 16384 bits (2048 bytes, more than
702): wiped and freed at `BCryptDestroyKey`. An HKDF key also holds its
hash algorithm and, once finalized, its PRK (at most 64 bytes) in the
object. Accepted secret lengths (0, not a whole byte, above 2048),
`pbKeyObject` rules, flags and the `pbSecret` NULL cases: **to check
(probe, kdfkey)**. The first three header words are the common key
contract Task 37 extends (D579 item 2).

**8. Threads.** Programs may use different objects from different threads
freely. Windows documents nothing about one object used from two threads
at once. Each call that reads or changes an object's state takes the
header's busy word with a compare-and-swap and releases it at the end;
another call on the same object meanwhile waits (spinning with a yield)
rather than reading a torn state, so concurrent use is serialized and
never undefined behaviour in `bcrypt.dll`. DuplicateHash holds the source's
word while it copies. No lock is held across an NT call. Destroying an
object while another thread uses it is the program's error, as for
algorithm handles (D569 item 7).

**What this rules out.** Hash state outside the object buffer when it
fits; reading the algorithm object after creation; minwine's footprint
reported as `ObjectLength`; a lock across an NT call; references into
guest memory outside `ptr.rs`; keeping a KDF secret, HMAC key or digest
anywhere after destroy.
