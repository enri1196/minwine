# D645. M9 Task 39 slice 3d: router probe run r3 applied: object headers, wrappers in the caller's buffer, deferred close, compositions, the unnamed choice, and the m9_bcrypt_router case (amends D641, D642, D643, D644)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D646, D647
- **Superseded by:** —

**Decision.** Router probe run r3 drove the test provider through every
family on 26100. This entry applies it before slice 3d's code, and fixes
the conformance case `m9_bcrypt_router`.

The run: `docs/m9-evidence/task39-bcrypt-router-r3-windows/m9_bcrypt_router_probe/`,
GitHub run 46753451967, windows-2025, 10.0.26100, built from b762484.
- 637 lines, exit 0, `done`, empty stderr.
- Every child exited 0.
- `cleanup-digest cfg-restored=yes prov-restored=yes copy-removed=yes`.

Line references are r3's.

**1. The open** (settles D644 item 2). An answered open-time property is
the last thing an open asks. A hash open makes three calls in all, and an
asymmetric encryption open the same three with `PaddingSchemes`
[`hash-tp GetHashInterface`, `OpenAlgorithmProvider`, `GetProperty
HashBlockLength`, then nothing until the program's next call;
`asym-tp … PaddingSchemes`].

**2. Object buffers** (amends D644 item 5).

*Hash objects:*
- 26100 keeps 48 bytes of a caller's buffer, not 32 [`hash-tp CreateHash …
  obj=base+48/122`].
- `ObjectLength` on the hash algorithm handle is the provider's plus 70
  [`hash-prop-objlen value=170` over the toy's 100].
- With a NULL buffer, the router's block gives the provider its length
  plus 22 [`obj=ext/122`].

*Keys and secrets* keep r2's figures: a 32-byte header, an overhead of 62,
and the provider's length plus 30 [`cipher-tp GenerateKey …
obj=base+32/94`, `cipher-prop-objlen value=126`,
`agree-secret-prop-objlen value=126`].

*What minwine does:* hash objects use (48, 70, 22); everything else uses
(32, 62, 30). `ObjectLength` read on a routed handle gains its interface's
overhead.

*Open points:*
- Whether these differences come from the object kind or from the
  provider's length. Each kind has only one provider length on record, so
  this stays an inference.
- A buffer shorter than its header answers `STATUS_BUFFER_TOO_SMALL`, and
  the provider is not called [`hash-create-small st=0xc0000023`,
  `cipher-key-small st=0xc0000023`]. This confirms D644's inference.

**3. Handles live in the caller's buffer** (amends D641 item 3). When the
caller gives an object buffer, the handle 26100 returns is that buffer's
address [`hash-create-base … at-buffer=yes`, `hash-duplicate`, `cipher-key`,
`cipher-duplicate`]. With no buffer, the handle is elsewhere [`at-buffer=no`].

minwine keeps its 64-byte process-heap wrapper. In the header of a
caller's 8-aligned buffer, it writes a forwarder: minwine's tag `cRTF`,
then the wrapper's address. The handle is the buffer. Every export
resolves a forwarder to its wrapper, and destroying clears the forwarder.

**4. The algorithm handle outlives its close** (amends D641 items 3 and
6).
- Closing an algorithm handle while a hash made from it lives answers
  success, but the provider's `CloseAlgorithmProvider` is called only
  after that hash is destroyed [`lifetime-close-alg st=0x0` with no
  record, then `DestroyHash h=#2` followed by `CloseAlgorithmProvider
  h=#1`].
- The hash works in between [`lifetime-data-after-close`,
  `lifetime-finish-after-close`].
- minwine counts, in each algorithm wrapper, the objects made from it.
  The program's close takes the handle away at once: the tag is cleared,
  so a second close answers `STATUS_INVALID_HANDLE`. The provider is
  closed when the count reaches zero.
- Keys and secrets count like hashes. r3 closes every key's algorithm
  last, so this is an inference for them.

**5. Entries and compositions** (settles D641 item 3's "to check").

*Matching D641:*
- The hash, cipher, secret agreement, signature, RNG and key derivation
  entries receive the provider's handles and the caller's arguments.
- Every output matches the toy transforms [`hash-finish`,
  `cipher-encrypt`, `agree-derive`, `sign-sign`, `rng-gen`,
  `kdf-derive`].

*`BCryptHash`* asks `ObjectLength` (out=4). It then creates the hash in
the router's own block (`ext/122`), and runs `HashData`, `FinishHash` and
`DestroyHash` [`hash-oneshot`].

*`BCryptCreateMultiHash`:*
- It first asks the algorithm handle's `MultiObjectLength` with an 8-byte
  buffer (`BCRYPT_MULTI_OBJECT_LENGTH_STRUCT`). A refusal is the call's
  status, and `CreateMultiHash` is not called [`hash-multi-*-create
  st=0xc00000bb`, `-tp GetProperty … MultiObjectLength out=8`].
- This also holds on a version-1 table [`hash-v1-multi`].
- When it is answered: minwine gives the provider a block of `cbPerObject
  + n × cbPerElement` plus the hash header. This is to check.

*`BCryptDeriveKeyPBKDF2`* with a routed handle first asks `IsKeyedHash`
(out=4). A refusal or a zero answers `STATUS_INVALID_HANDLE`
[`hash-pbkdf2 st=0xc0000008`]. Past it, minwine keeps D641's composition,
with the router's own blocks. This is to check.

*`BCryptDeriveKeyCapi`* on a routed hash succeeds [`hash-capi st=0x0
out=e0b3…`]. It runs:
1. `GetProperty` `HashDigestLength` on the hash (out=4).
2. `FinishHash`.
3. When CryptDeriveKey's expansion applies (D585 item 1; a provider's
   hash is not SHA-2), two hashes of the 64-byte pads on the hash's
   algorithm handle, each in the router's own block.
4. The two are destroyed after both are finished.

This replaces D641's `STATUS_NOT_SUPPORTED`.

*Asymmetric encryption keys.* An asymmetric encryption table's
`SignHash` and `VerifySignature` entries are not called.
- `BCryptSignHash` asks the key's `KeyStrength` (out=4), and a refusal
  is its status [`asym-sign st=0xc00000bb`, one `KeyStrength` record per
  call]. When it is answered, minwine answers `STATUS_NOT_SUPPORTED`;
  this is to check.
- `BCryptVerifySignature` encrypts the signature with the key's
  `Encrypt` entry (no padding, output of the signature's length). It
  answers `STATUS_INVALID_PARAMETER` when the result is not the hash
  [`asym-verify st=0xc000000d`, `Encrypt k=#2 in=8 … out=8`]. minwine
  answers success when the result equals the hash, which is to check.

*`BCryptDuplicateKey` with a NULL buffer* asks the algorithm handle's
`ObjectLength` before it finds the table has no `DuplicateKey`
[`asym-duplicate st=0xc00000bb`, `GetProperty h=#1 prop=ObjectLength`].
- So the object buffer is prepared before the entry is looked up, for
  every entry that makes an object.
- A copy with no buffer asks the original's algorithm handle. Key
  wrappers therefore keep it too. This corrects D644 item 5's "ask the
  object they copy".

*A primitive AES key exported with a routed export key* asks the routed
key's `BlockLength` (out=4), then answers `STATUS_INVALID_HANDLE` with
`*pcbResult` 0 [`mix-aes-export-toy`]. minwine now asks it too.

**6. Images on a failed open** (amends D644 item 4).
- A first load that fails at `Get*Interface` or at the table's version
  is unloaded again [`unnamed-v0top-tp DllMain detach` after `v=0.0`,
  `unnamed-notabletop-tp DllMain detach` after `-> 0xc000000e`].
- Once the provider's own open has been called, the image is kept, even
  when that open fails [`unnamed-failtop`: no detach between `Fail` and
  `Minwine Router Provider`].
- A further load of a kept image only drops its extra reference, as
  before.

**7. The open with no provider name** (settles D644 item 7; amends D641
item 7).
- 26100 follows `Default`'s order [`unnamed-v0top`, `unnamed-notabletop`,
  `unnamed-failtop`: the variant first].
- It passes over failures of the load, `Get*Interface`, the version and
  the provider's own open.
- It also tries registrations that `Default` does not list
  [`unnamed-failonly`: `Fail`, then `Minwine Router Provider`]. This is
  minwine's resolution order of D639 item 5.
- A refused open-time property ends the open with its status, and no
  further provider is tried [`unnamed-nopropstop-open st=0xc00000bb`].
- Once an unnamed open of an algorithm succeeds, the process opens that
  provider for every later unnamed open of the algorithm, whatever
  `Default` then says [`unnamed-cache-open-2`, `-open-3`: only `prov=Minwine
  Router Provider`]. minwine keeps this choice per process, keyed by the
  algorithm's name in any case.

**8. Enumeration.**
- `BCryptEnumAlgorithms` adds the algorithms that registered providers
  list for the requested operations [`setup-enum algorithms=0x0:19
  toy=yes`]. minwine appends each such name that is not already in Task
  35's list, once, with class and flags. Where 26100 puts them and with
  which flags is not printed, so this is to check.
- `BCryptEnumProviders` lists the seven registrations in registration
  order. That order is kept nowhere minwine can read: the registry
  enumerates keys sorted, and both Windows' and minwine's key lists are
  sorted. It stays a recorded difference, so the case compares that line
  as a set.

**9. The case `m9_bcrypt_router`** (amends D642).
- **Program.** `tests/guest-progs/m9_bcrypt_router.c` includes the
  probe's source. It runs the probe as a child process, `--probe`, and
  reads its stdout. Each line is compared with r3's line, embedded
  verbatim (`crates/cng`'s host test keeps the copy equal to the
  evidence).
- **Lines not compared exactly.** Only `BCryptEnumProviders`' order,
  compared as a set and printed with its reason (item 8). Every other
  line is compared exactly, the provider's `DllMain` records included:
  minwine's probe output equals r3's but for that order.
- **Result.** The program prints `m9 bcrypt router: pass` or the first
  mismatch.
- **Native run.** It runs through `m9-inherit-windows` with
  `dlls=m9_bcrypt_testprov`. That workflow already places DLL programs
  next to the exes, so it does not change. Its profiles are `no-display`
  now, and `native-windows` once the main session files its run.

**What this rules out.**
- A separate handle when the caller gives a buffer.
- Closing the provider's algorithm object under a live hash.
- Unloading an image whose provider open was called.
- Retrying providers after a refused open-time property.
- Re-resolving an algorithm the process already opened unnamed.
