# D578. M9 Task 35: native run r4 applied: seven KDF AlgorithmName records write past the value on Windows, an observed-only difference (amends D574, D577)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D588, D589
- **Superseded by:** —

**Decision.** For `BCryptGetProperty(AlgorithmName)` on the seven key
derivation algorithms (SP800_108_CTR_HMAC, SP800_56A_CONCAT, PBKDF2,
CAPI_KDF, TLS1_1_KDF, TLS1_2_KDF, HKDF), Windows fills the caller's buffer
past the value with bytes of its own image; minwine does not reproduce
them. minwine writes only the value and leaves the rest of the buffer
untouched, for every property; the reported size and the status match
Windows. This is a recorded, observed-only difference: the fixture accepts,
for exactly these seven records, either untouched or changed bytes inside
the buffer, and still requires the status, the size, and nothing changed
past the buffer's end. Every other record keeps the strict check. The main
session's decision, 2026-11-30; recorded in slice 5, before the fixture
change.

**Run r4.** GitHub run 46405609977, `windows-2022`, Windows Server 2022
Datacenter 10.0.20348.5870 (21H2), built from 59ce0ba, filed unedited at
`docs/m9-evidence/task35-bcrypt-r4-windows/m9_bcrypt_object/`. Exit 7:
every family `ok` except seven `FAIL props prop-bigger-beyond` lines
(stdout lines 5 to 11).

**1. `BCryptGenRandom`** (D577 item 1 confirmed). `rng: ok` (stdout line
13): flag 8, and the checks `flag1` and `flag80000000` that D577 added to
test its rule, all answer `STATUS_INVALID_HANDLE` with a NULL handle. No
rule changes.

**2. Bytes past a property's value** (settles D577 item 2; adds to D574
item 3's larger-buffer answer).
- Which records: exactly `[prop alg <KDF> AlgorithmName]` for the seven
  algorithms above (stdout lines 5 to 11, in that order). The other 377 of
  the matrix's 384 `prop` records write only the value in a buffer 64 bytes
  larger, as minwine does.
- What a buffer `size + 64` bytes long gets (each line's `size=`,
  `buffer=`, `got 0x40`, `first=+0`, `bytes=`): status 0 and
  `*pcbResult` = the name's size, as D574 item 3 says, and all 64 bytes
  past the value changed. Read as UTF-16 and ASCII, the bytes are the
  neighbouring entries of the provider's own table of algorithm names
  (other KDF names, with NUL padding) and, further on, an ASCII source
  file path from Microsoft's build. Not copied here.
- What a buffer `size + 16` bytes long gets (`buffer16-st=0x0`,
  `buffer16-cb=<size>`, `buffer16-in=16`, `buffer16-past=0` on all seven
  lines): status 0, the same size, all 16 bytes past the value changed and
  nothing past the buffer's end.
- So for these seven Windows copies from its table up to the buffer's end
  (`cbOutput` bytes) rather than the name's size, for the two lengths r4
  tried. What it does with a buffer larger than `size + 64`, with other
  sizes in between, or on another build, no run shows, and no rule is
  claimed for them.

**3. minwine does not reproduce those bytes.**
- They are an over-read of Microsoft's image data: copying them would put
  Microsoft data into minwine, and no program can rely on their content, which depends on the binary's
  layout.
- Their length depends on the caller's buffer, not on the property, so a
  program cannot read anything from them that the reported size does not
  already give.
- minwine keeps D574 item 3's four answers for every property, writing the
  value's `*pcbResult` bytes and nothing else (`BCryptGetProperty` in
  `guest-dlls/bcrypt`, unchanged). No `crates/cng` or `bcrypt.dll` change;
  slice 4's note that the decision applying r4 "then changes crates/cng and
  bcrypt.dll" is not followed.

**4. The fixture** (`tests/guest-progs/m9_bcrypt_object.c`, the guard
`beyond_tolerated`).
- For the seven records (variant `alg`, property `AlgorithmName`, one of
  the seven algorithm names) `prop-bigger-beyond` accepts any bytes inside
  the buffer past the value, and checks instead, for buffers of `size + 64`
  and `size + 16` bytes, status 0, the size, and that nothing past the
  buffer's end changes (16 bytes after the `size + 64` buffer, 48 after the
  `size + 16` one). The `size + 16` part is what r4 showed; the `size + 64`
  part is a check the next native run confirms or refutes.
- Every other record keeps the strict check: nothing changed in the 64
  bytes past the value.
- The exact-buffer value check (`prop-exact` and the record's value) is
  unchanged for all records, the seven included.

**What this rules out.** Copying bytes observed in a Windows binary's data
into minwine; writing past a property's value for any property; a rule for
buffer lengths no run tried; relaxing the check for any record other than
these seven.
