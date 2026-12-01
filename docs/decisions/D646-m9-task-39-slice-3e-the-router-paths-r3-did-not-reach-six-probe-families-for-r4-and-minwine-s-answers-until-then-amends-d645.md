# D646. M9 Task 39 slice 3e: the router paths r3 did not reach: six probe families for r4, and minwine's answers until then (amends D645)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D647
- **Superseded by:** —

**Decision.** D645 left six router paths as inferences, because router
probe run r3 never reached them. Slice 3e adds six probe families and six
test provider variants so native run r4 observes them. Until r4 is
applied, minwine answers as below, each point "to check (probe,
<family>)". Recorded before slice 3e's code.

**1. Keeping r3 comparable.**
- The new families run as children after `noprops` and before `cleanup`:
  `multi`, `pbkdf2`, `asymsign`, `enumalg`, `objlen`, `provorder`.
- Each family registers its own provider variant and unregisters it
  before it ends. Setup, cleanup and the r3 families print exactly r3's
  lines: the sweeps also remove the new names, but do not count them.
- The `m9_bcrypt_router` case replays only r3's families. It starts the
  probe with `--skip-<family>` for the six new ones and drops the six
  `family-skipped` lines that this prints. It moves to r4 in the slice
  that applies r4.

**2. The test provider's new variants**, keyed on the provider name as
before:
- `… Multi` answers `MultiObjectLength` {32, 24}.
- `… Keyed` answers `IsKeyedHash`: 1 on an HMAC algorithm handle, else 0.
- `… Strength` answers `KeyStrength` 128.
- `… Sizes` reports hash and key `ObjectLength` 200 and 40.
- `… Odd` reports 99 and 33.
- `… Enum` registers `MinwineEnumHash` and `MinwineEnumCipher`.
- `… Order C`, `… Order A`, `… Order B` are registered in that order.

**3. What minwine answers until r4.**
- **Multi-hash (probe, multi).** With a NULL buffer, the provider gets the
  router's block of `cbPerObject + n × cbPerElement` plus the hash extra
  of 22. With a caller's buffer, it gets the buffer past the hash header.
  `ProcessMultiOperations` goes to the entry. This is D645 item 5,
  unchanged.
- **PBKDF2 past `IsKeyedHash` (probe, pbkdf2).** RFC 8018's PBKDF2 over
  the provider's keyed hash. Each PRF call is a router-made hash keyed
  with the password, in the router's own block. The block length is
  `HashDigestLength`. A zero `IsKeyedHash` answers
  `STATUS_INVALID_HANDLE`.
- **Asymmetric `BCryptSignHash` past `KeyStrength` (probe, asymsign).** A
  size query answers `KeyStrength`'s bits rounded up to whole bytes. A
  signature is the key's private operation, the `Decrypt` entry over the
  hash, with the caller's padding information and flags. Verify is D645
  item 5's `Encrypt` comparison. This replaces D645's
  `STATUS_NOT_SUPPORTED` past an answered `KeyStrength`.
- **`BCryptEnumAlgorithms` (probe, enumalg).** Registered algorithms are
  appended after Task 35's list, with flags 0, as D645 item 8 says. r4
  prints both full lists with classes and flags, before, during and after
  a registration.
- **Object buffers (probe, objlen).** The per-interface figures of D645
  item 2. r4 shows whether they hold for other provider lengths.
- **`BCryptEnumProviders`' order (probe, provorder).** Sorted names
  remain a recorded difference. r4 dumps every value of the ten
  registrations' keys, the values directly under `Providers` and
  `Configuration`, and each key's last-write time as a rank (never an
  absolute time). That shows where 26100 keeps registration order. If the
  place is readable, minwine follows it in the slice that applies r4, and
  the case's set comparison goes.

**What this rules out.**
- Changing an r3 family's lines before r3 is replaced.
- Registering the new variants in setup.
- Printing absolute times.
