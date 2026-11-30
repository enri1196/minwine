# D592. M9 Task 36: hash probe run r4 applied: the SHA-3 family's objects, XOF output, N and S, multi-hash pseudo-handles, the key derivation gaps, and the HKDF fault (amends D583, D584, D585, D591)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Task 36 applies native run r4 of `m9_bcrypt_hash_probe`
(GitHub run 46443287214, `windows-2025`, Windows Server 2025 10.0.26100,
built from 2b1c170,
`docs/m9-evidence/task36-bcrypt-hash-r4-windows/m9_bcrypt_hash_probe/`,
3673 lines, exit 0, `done`) to every point D584, D585, D590 and D591
marked "to check (probe, x3*, gaps)", and freezes the answers below for
the eighteen hash-interface algorithms and for what slice 2c needs of key
derivation. r4 is now the base, a superset of r2 (D584), which becomes
history. Where r4 shows HKDF finalized without a hash raising an access
violation, minwine raises it too: the user's decision of 2026-11-30, which
replaces D585 item 6's recorded difference (item 9). Recorded in slice 2b,
before its code. Line names below are r4's (`x3xof-size-SHAKE128-0` is the
line `observe x3xof-size-SHAKE128-0 ...`).

**1. r4 against r2.** On every line r2 has, r4 prints the same values,
apart from the pointer bytes inside `HashOIDList` values (addresses in the
probe's own buffer, eleven lines) and two expected moves: the
out-of-range index lines `multi-process-bad-ihash4` and
`-ihash-ffffffff` now print from `multi-late` (D591 item 7) with r2's
values, and `hazard-unmapped` gains its `multi-ops=exc:0xc0000005` field
(D584 item 1's probe bug, fixed). Nothing else differs (`diff` of the two
stdouts without the slice 2a families). Every D584 and D585 answer taken
from r2 therefore stands on r4.

**2. No generated data file.** The frozen answers are rules with few
numbers (the `ObjectLength - 22` buffer rule, two flag values, a handful
of statuses), so they live in `crates/cng`'s code and this entry; every
value Windows computed (digests, MACs, XOF streams, derived keys) is
checked by host tests that parse r4's stdout itself with `include_str!`,
as D583 item 2 already required, and recompute each line from its inputs.
No table is copied out of the evidence, so there is nothing to keep
equal to it (D583 item 2, amended only in naming r4 as the file read).

**3. Objects of the nine SHA-3 family algorithms** (D591 items 4 and 5;
`x3create-*`, `x3reuse-*`).
- Opens, `ObjectLength`s and provider objects are the matrix's (D591
  item 1); a provider object is a process-heap block of exactly
  `ObjectLength` bytes, the handle 16-aligned (`x3create-provider-*`).
- The shortest caller buffer is the padding to the 16-aligned handle plus
  `ObjectLength - 22`, for create and duplicate, for every one of the
  nine and for HMAC-SHA3 (`x3create-min-*`: 416/431/417, 816/831/817,
  832/847/833, HMAC 960/975/961; `x3reuse-dup-min-*`); one byte less is
  `STATUS_BUFFER_TOO_SMALL`, a non-NULL buffer of length 0 too, a NULL
  buffer with a length `STATUS_INVALID_PARAMETER`: D584 item 2's rule,
  unchanged.
- Create flags: 0 or 0x20, every other bit `STATUS_INVALID_PARAMETER`
  (`x3create-flags-*`).
- Secrets: SHA3-\*, SHAKE\* and CSHAKE\* take none: a NULL secret with a
  length, a non-NULL one of length 0 and every length to 4096 are
  `STATUS_INVALID_PARAMETER` (`x3create-secret-*`). KMAC takes any key
  length, 0 to 4096 tried, NULL with 0 being the empty key; a NULL key
  with a length is `STATUS_INVALID_PARAMETER` (`-null16`), not the
  access violation HMAC and AES-CMAC raise. HMAC-SHA3 takes HMAC's rules
  (D584 item 3; r4 keys it with 16 bytes only).
- Reusable: by the create flag, by an open with 0x20 or 0x40, or from a
  pseudo-handle (`x3create-provider-*-multi hash-reusable=1`,
  `x3create-pseudo-*`, `x3reuse-*`; the 0x40 case is inferred for the
  earlier nine, whose single hashes r4 made only from 0x0, 0x8, 0x20 and
  0x28 opens). An algorithm handle opened with 0x40 answers
  `IsReusableHash` 1, as one opened with 0x20 does
  (`x3create-open-*-multi reusable=1`; Task 35's answer, which the
  matrix did not record, corrected in `crates/cng`'s `State::reusable`); a
  reusable object restarts from its initial keyed state after a final
  output; a finished non-reusable one answers data and finish with
  `STATUS_INVALID_HANDLE` and duplicates into a finished copy
  (`x3reuse-finished-*`); a duplicate is not reusable unless its source
  is (`x3reuse-dup-mid-* dup-reusable=0`). Duplicate flags other than 0
  are `STATUS_INVALID_PARAMETER`.

**4. Output sizes** (D591 item 2; `x3xof-*`, `x3oneshot-*`).
- SHA3-\* and HMAC-SHA3-\*: `cbOutput` must be the digest length; any
  other, 0 and 1 MiB included, is `STATUS_INVALID_PARAMETER` with
  nothing written (`x3xof-size-SHA3-*`, `x3oneshot-sizes-SHA3-*`).
- SHAKE\*, CSHAKE\* and KMAC\*: any `cbOutput` from 0 to 1 MiB works,
  `BCryptFinishHash` and `BCryptHash` alike; nothing past it is written.
  A NULL output is `STATUS_INVALID_PARAMETER` whatever the length, 0
  included (`x3xof-null-out-*`, `x3oneshot-sizes-* null-out=`).
  `HashDigestLength` stays the matrix's default (`x3props-*`).
- SHAKE and cSHAKE outputs are prefixes of the XOF stream
  (`prefix-of-ref=yes`). KMAC encodes `L = 8 * cbOutput` (SP 800-185
  KMAC, not KMACXOF): outputs of different lengths are unrelated
  (`prefix-of-ref=no`), and `x3xof-size-KMAC128-32` equals the KMAC
  composition of D590 item 2 over "abc" (a scratch check before this
  entry; the host tests repeat it for every line).
- `BCRYPT_HASH_DONT_RESET_FLAG` is 0x1. `BCryptFinishHash` takes 0, or
  0x1 on the three XOF families; 0x1 on any other hash and every other
  bit are `STATUS_INVALID_PARAMETER` (`x3xof-flags-*`, `-incr-flags-*`;
  `finish-*-flags-0x1` for the earlier nine).
- With 0x1 a finish writes the next `cbOutput` bytes (0 allowed, NULL
  refused) and the object keeps squeezing; a later finish without it
  writes the next bytes and then resets a reusable object or finishes a
  non-reusable one (`x3xof-incr-*`, `-incr-zero-*`, `-incr-reusable-*
  fresh=yes`). KMAC's partial output is KMACXOF (`L` = 0): the 64 bytes
  of `x3xof-incr-KMAC128` are KMACXOF128's first 64 (scratch check).
  Once a partial output was taken (even of 0 bytes), every later output
  until the reset continues that stream; for KMAC this continuation
  after a zero-length partial output is inferred, r4 printing no value
  that tells KMAC from KMACXOF there.
- `BCryptHashData` after a partial output succeeds and restarts the
  object from its initial keyed state, with N and S, before absorbing
  the new data: `x3xof-incr-data-SHAKE128` is SHAKE128("def"),
  `-KMAC128` is KMAC128(K, "def", 256) (scratch check). A duplicate of a
  squeezing object continues the same stream independently of its source
  (`x3xof-incr-dup-* dup-continues=yes orig-continues=yes`).
- `BCryptProcessMultiOperations` (slice 2c): a finish's `cbBuffer` must
  be the digest length for XOF elements too (`x3multi-alg-* fin-dl+1`,
  `fin-1`, `fin-0`, `fin-2dl` all `STATUS_INVALID_PARAMETER`).

**5. N and S** (D591 item 3; `x3custom-*`, `x3props-*-sp800-185`).
- `CustomizationString` is accepted on CSHAKE\* and KMAC\* objects,
  `FunctionNameString` on CSHAKE\* only (KMAC's N is fixed: every value,
  empty included, is `STATUS_INVALID_PARAMETER`). On SHA3-\* and SHAKE\*
  objects both are `STATUS_INVALID_PARAMETER` (`x3custom-*-SHA3-256`,
  `-SHAKE128`). On the earlier nine and HMAC-SHA3, which r4 did not
  try, minwine answers the same `STATUS_INVALID_PARAMETER` (inferred
  from SHA3-256 and SHAKE128, which share the hash object code with
  them); every other name stays D584 item 7's `STATUS_NOT_SUPPORTED`
  (`x3props-*-set`). On algorithm handles both stay
  `STATUS_INVALID_HANDLE` (D591 item 1, `x3custom-alg-*`).
- The value is the bytes given: ASCII "Email Signature" reproduces
  NIST's cSHAKE sample 1 (`x3custom-before-CSHAKE128`), the same text as
  UTF-16 or with its NUL gives other values (`-forms-*`); the empty value
  (NULL or non-NULL with length 0) is the default; a NULL value with a
  length and nonzero flags are `STATUS_INVALID_PARAMETER`; 1 to 1 MiB
  bytes are accepted (`-size-*`), and no limit is applied.
- Setting either string, at any time, rebuilds the object's initial
  state from the current N, S and (KMAC) key and restarts the running
  state from it, discarding data already hashed or a partial output:
  `x3custom-after-data-CSHAKE128` is cSHAKE128("", N "", S "Email
  Signature"), `-KMAC128` is KMAC128(K, "", 256, "My Tagged
  Application") (scratch check). Setting twice keeps the second value;
  setting the empty value returns to the default (`-twice-`,
  `-reset-to-empty-`). A set after a non-reusable object's finish
  succeeds (`-after-finish- cs-set=0x0`); minwine keeps such an object
  finished (not observed beyond the status).
- S survives a reusable object's reset (`-after-finish- fin2-same=yes`)
  and a duplicate (`-dup-`); objects made from pseudo-handles take it
  (`-pseudo-`). `BCryptGetProperty` of both names on any hash handle is
  `STATUS_NOT_SUPPORTED`, nothing written.
- *Layout* (amends D591 item 5): the KMAC key, N and S live in one
  process-heap block owned by the object for its whole life (not only
  until the first use, since a later set rebuilds the state), allocated
  at creation for KMAC and at the first set for cSHAKE, replaced at each
  set, copied by a duplicate, wiped and freed at destroy; its allocation
  failing is `STATUS_NO_MEMORY`. The object holds the initial state and
  the running state (absorbing or squeezing) at offset 48, inside
  `ObjectLength - 22` (a host test asserts each footprint).

**6. Properties of the nine** (`x3props-*`): as D584 item 7 for every
hash handle: `AlgorithmName`, `ProviderHandle` (the provider object for a
pseudo-handle, `x3props-pseudo-shake256`), `HashDigestLength`,
`IsKeyedHash` (1 for KMAC and HMAC-SHA3), `IsReusableHash`,
`PrimitiveType` 2 and `HashOIDList` (two OIDs for SHA3-\* and SHAKE\*,
none for HMAC-SHA3, CSHAKE\* and KMAC\*: the algorithm handle's answer);
every other property, `HashBlockLength` and `ObjectLength` included,
`STATUS_NOT_SUPPORTED`; `BCryptSetProperty` `STATUS_NOT_SUPPORTED` for
every name but item 5's.

**7. Multi-hash** (slice 2c; D584 item 9's pseudo-handle point and D591
item 5; `x3multi-*`). SHA3-\* and SHAKE\* opened with 0x40 (also 0x60,
and HMAC-SHA3 with 0x48) make multi-hash objects, `MultiObjectLength`
the matrix's, the shortest buffer `perObject + n * perElement - 22`
(`min4=1136` for SHA3-256); CSHAKE\* and KMAC\* cannot be opened with
0x40, and a handle opened without it is `STATUS_NOT_SUPPORTED`. Of the
pseudo-handles only the plain fixed-length hashes work: 0x41 (SHA256) and
0x3B1 (SHA3-256) were accepted; 0xB1, 0x101, 0x111, 0x121, 0x131, 0x3E1,
0x411, 0x431 and 0x451 (HMAC, AES-CMAC, AES-GMAC, HMAC-MD2/MD4,
HMAC-SHA3, CSHAKE, KMAC, SHAKE) are `STATUS_NOT_SUPPORTED`. minwine
accepts 0x1 to 0x61 and 0x3B1 to 0x3D1 and refuses every other
pseudo-handle (the untried plain ones inferred from 0x41 and 0x3B1). This
replaces D584 item 9's interim rule.

**8. Key derivation with the SHA-3 names and the gaps** (slice 2c; D591
item 6, D585's "not observed" points; `x3kdf-*`, `gaps-*`). Statuses
frozen here; the compositions are slice 2c's to reproduce from these
lines in its host tests, and a line they cannot reproduce goes to the
entry of that slice.
- `KDF_HASH_ALGORITHM`: SP800_108_CTR_HMAC and PBKDF2 accept SHA3-256,
  -384 and -512, the six XOF names `STATUS_NOT_SUPPORTED` (`res=0`);
  SP800_56A_CONCAT and CAPI_KDF accept all nine (SHAKE and CSHAKE equal,
  as N and S are empty); TLS1_2_KDF refuses all nine
  (`STATUS_NOT_SUPPORTED`, `*pcbResult` untouched).
- `HkdfHashAlgorithm` accepts SHA3-256/384/512; the XOF names are
  `STATUS_NOT_SUPPORTED`, after which a salt finalize faults (item 9).
- `BCryptDeriveKeyPBKDF2`'s `hPrf`: HMAC-SHA3 opens and pseudo-handles,
  and KMAC128/256 (opens and pseudo-handles) work; SHA3-\*, SHAKE\* and
  CSHAKE\* handles are `STATUS_INVALID_HANDLE`.
- `BCryptDeriveKeyCapi` on SHA3, SHAKE, KMAC and HMAC-SHA3 objects:
  up to twice the digest length (`x3kdf-capi-*`). On AES-CMAC more than
  16 bytes is `STATUS_INVALID_PARAMETER`, not D585 item 3's
  `STATUS_NOT_SUPPORTED` (`gaps-capi-cmac`); HMAC objects expand past
  the digest up to twice it (`gaps-capi-hmac-*`, the next byte
  `STATUS_INVALID_PARAMETER`).
- PBKDF2 over AES-GMAC with a 16, 24 or 32-byte password is
  `STATUS_REQUEST_OUT_OF_SEQUENCE`, as D585 item 2 chose
  (`gaps-pbkdf2-gmac`); with a generic parameter and a salt
  `STATUS_INVALID_PARAMETER` (`gaps-pbkdf2-generic-and-salt`).
- SP800_108's `KDF_KEYBITLENGTH`: 0 is `STATUS_INVALID_PARAMETER`; the
  output is `ceil(L / 8)` bytes (7 and 8 bits give 1 byte, 9 give 2);
  more bytes than `cbDerivedKey` is `STATUS_BUFFER_TOO_SMALL` (264 bits
  and 0x80000000 bits into 32 bytes), `*pcbResult` 0 (amends D585 item
  5's "above `cbDerivedKey` `STATUS_INVALID_PARAMETER`"). A generic
  parameter with only the hash works.
- SP800_56A_CONCAT: a generic parameter with the parts is
  `STATUS_INVALID_PARAMETER`; alone it works; a hash name of 1 to 8
  bytes of "SHA256" is unknown, `STATUS_NOT_SUPPORTED` (D585 item 5's
  trailing-odd-byte rule gives the same answers).

**9. HKDF finalized without a hash** (amends D585 item 6; the user's
decision of 2026-11-30). 26100 raises `STATUS_ACCESS_VIOLATION` inside
`bcrypt.dll` for `HkdfSaltAndFinalize` before any accepted hash name in
every form r4 tried: an empty salt (NULL, 0), a 13-byte salt, a salt
after a refused name (`gaps-hkdf-no-hash-salt-null0`, `-salt13`,
`-salt13-after-bad-hash`, r2's `hkdf-order-props salt-no-hash`, and
`x3kdf-hkdf-SHAKE*-setup` after an XOF name was refused). minwine raises
the same exception (`RtlRaiseStatus(STATUS_ACCESS_VIOLATION)`) for
exactly those forms, leaving the key unfinalized, so a later accepted
hash name still works (`hash-after=0x0`). `HkdfPrkAndFinalize` without a
hash is `STATUS_INVALID_PARAMETER` in both forms (`-prk-null0`,
`-prk32`). Implemented with the KDF keys in slice 2c.

**10. The state after a faulting `BCryptHashData`** (a recorded
difference). When the input is NULL with a length, Windows raises the
access violation after its object has taken the length in: the next
value is no message's digest (`data-plain-cases v=`, and
`data-reusable-cases same-as-abc=no` after the reset). minwine raises the
same exception before touching the object, whose state stays as it was.
A program cannot rely on a value computed after an access violation it
caught, so minwine keeps the object consistent; `m9_bcrypt_hash` does not
compare those two fields.

**What this rules out.** A generated copy of r4's values; a limit on N,
S or XOF output sizes below 1 MiB; S taken as UTF-16 or NUL-terminated;
`DONT_RESET` on a fixed-length hash; KMAC output of one length truncated
from another; a KMAC partial output that is not KMACXOF; accepting a
multi-hash pseudo-handle r4 refuses; `STATUS_INVALID_PARAMETER` instead
of the access violation for the HKDF salt forms.
