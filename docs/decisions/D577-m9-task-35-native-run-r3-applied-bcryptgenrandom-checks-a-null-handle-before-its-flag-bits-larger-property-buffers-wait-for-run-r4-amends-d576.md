# D577. M9 Task 35: native run r3 applied: BCryptGenRandom checks a NULL handle before its flag bits; larger property buffers wait for run r4 (amends D576)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D578, D588, D589
- **Superseded by:** —

**Decision.** `BCryptGenRandom` with a NULL handle and no
`BCRYPT_USE_SYSTEM_PREFERRED_RNG` returns `STATUS_INVALID_HANDLE` whatever
other flag bits are set; only with that bit present are unknown bits
`STATUS_INVALID_PARAMETER`. This replaces D576 item 3's order ("the flag
bits, the handle, then the buffer") for the NULL handle, as native run r3
of `m9_bcrypt_object` shows. r3's other difference, bytes written past a
property's value in a larger buffer, is not settled by any run: minwine's
rule does not change, and the fixture now names every failing record so
that run r4 can settle it. Recorded in slice 4, before the code.

**Run r3.** GitHub run 46402791796, `windows-2022`, Windows Server 2022
Datacenter 10.0.20348.5870 (21H2), built from 3a0621e, filed unedited at
`docs/m9-evidence/task35-bcrypt-r3-windows/m9_bcrypt_object/`. Exit 8: 11
families `ok`, seven `FAIL props prop-bigger-beyond got 0x40 want 0x0`
lines and one `FAIL rng flag8 got 0xc0000008 want 0xc000000d`. The probe
runs r1 and r2 (D574) are the evidence the fixture was built from.

**1. `BCryptGenRandom`'s NULL handle** (amends D576 item 3).
- r3: `BCryptGenRandom(NULL, buffer, 32, 8)` is `STATUS_INVALID_HANDLE`
  (0xC0000008). minwine answered `STATUS_INVALID_PARAMETER` because it
  checked unknown bits first.
- The probe's line `rng-flag8 st=0xc000000d` (r1 and r2) did not observe
  that call: `m9_bcrypt_probe.c` passes `8 | 2` under that name. Slice 3's
  fixture and `crates/cng`'s host test copied the line's name, not its
  arguments, and expected `STATUS_INVALID_PARAMETER` for flag 8 alone. The
  fixture's `flagA` check is the probe's `rng-flag8` call, and r3 passes it.
- The rule, consistent with every observation: NULL handle without bit 2
  is `STATUS_INVALID_HANDLE` (r2 `rng-null-noflag`, flags 0; r3, flags 8);
  NULL handle with bit 2 and any bit other than 1 and 2 is
  `STATUS_INVALID_PARAMETER` (r1/r2 `rng-flag6`, `rng-flag8` with 0xA,
  `rng-flag80000002`); flags 2 and 3 succeed (D574 item 8).
- Flags 1 and 0x80000000 with a NULL handle follow from the rule but were
  not observed; the fixture checks them (`flag1`, `flag80000000`), so r4
  confirms or refutes the rule.
- With a non-NULL handle D576's order stands (flag bits, then the handle,
  then the buffer): no run combined a bad handle with bad flags.

**2. Bytes past a property's value** (no rule change; D574 item 3's four
answers stand).
- r3: for seven of the 384 `prop` records, `BCryptGetProperty` with a
  buffer 64 bytes larger than the value's size changed all 64 bytes past
  the value (0xCC fill). minwine writes only the value.
- Which seven records, and what Windows writes there, no run says: the
  fixture's FAIL lines did not name the record, and the probe never looked
  past the value in its larger-buffer case (its `b=` field records only
  the status and size). The counts of the candidate properties
  (`ChainingMode` 8 records, `ECCCurveName` 6, `ECCParameters` 6) do not
  pick one, so no property is guessed.
- The fixture now prints, for each such record, its key (variant,
  algorithm, property), the size and buffer lengths, the count, the first
  changed offset, the 64 bytes past the value, and how many bytes a buffer
  only 16 bytes larger gets past the value and past its own end. Run r4 of
  the fixture on the same runner gives the rule, and the decision that
  applies r4 records it.

**3. Fixture failure lines.** Every FAIL line of `m9_bcrypt_object` names
its record: a matrix record's key fields in brackets after the check's
name; outside the matrix, the call's arguments (handle kind, buffer, length
and flags for `BCryptGenRandom`; code and lengths for
`NtDeviceIoControlFile`); a check that found bytes written prints the first
changed offset and the bytes from there. A pass prints what it printed
before.

**What this rules out.** Guessing which properties write past the value or
what they write; changing an argument-check order no run fixed; reading a
probe line's name as its arguments without checking the probe source.
