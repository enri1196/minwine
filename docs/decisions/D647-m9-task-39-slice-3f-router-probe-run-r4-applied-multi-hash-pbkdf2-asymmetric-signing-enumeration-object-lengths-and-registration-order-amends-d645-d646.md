# D647. M9 Task 39 slice 3f: router probe run r4 applied: multi-hash, PBKDF2, asymmetric signing, enumeration, object lengths and registration order (amends D645, D646)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D648
- **Superseded by:** —

**Decision.** Router probe run r4 observed the six paths D646 left to
check. This entry applies it, before slice 3f's code.

The run: `docs/m9-evidence/task39-bcrypt-router-r4-windows/m9_bcrypt_router_probe/`,
GitHub run 46761946949, windows-2025, 10.0.26100, built from 413b8dc.
- 968 lines, exit 0, `done`, empty stderr.
- Every child exited 0.
- `cleanup-digest cfg-restored=yes prov-restored=yes copy-removed=yes`.

Line references are r4's.

**1. Multi-hash (probe, multi).**
- `BCryptGetProperty` `MultiObjectLength` on a routed hash algorithm
  answers `cbPerObject` plus the hash overhead of 70, and `cbPerElement`
  unchanged [`multi-prop-multilen per-object=102 per-element=24` over the
  provider's 32 and 24].
- `BCryptCreateMultiHash` with a NULL buffer first asks
  `MultiObjectLength` (8 bytes). The provider then gets the router's block
  of `cbPerObject + n × cbPerElement + 22` [`multi-create-null`, `obj=ext/102`].
- With a caller's buffer it asks nothing, and the provider gets the
  buffer past the 48-byte hash header [`multi-create-objlen …
  obj=base+48/122`, `multi-create-multilen … obj=base+8240/102`]. The
  handle is the buffer [`at-buffer=yes`].
- `ProcessMultiOperations` goes to the entry, and its outputs are the toy
  provider's [`multi-*-process`].
- minwine asked `MultiObjectLength` before every create and did not
  adjust the property. Both are corrected.

**2. PBKDF2 (probe, pbkdf2).** With `IsKeyedHash` answering 1, each call
does the following:
1. It asks `IsKeyedHash`, then `HashDigestLength`, then `ObjectLength`,
   each once.
2. For every PRF of RFC 8018's PBKDF2, it creates a hash keyed with the
   password, hashes the parts, finishes and destroys it.
3. Every one of those hashes gets one block of the provider's
   `ObjectLength` plus 14 [`pbkdf2-tp CreateHash … obj=ext/114` over 100;
   `BCryptHash`'s blocks get plus 22].

The outputs are the toy PBKDF2 [`pbkdf2-hmac-2-16 out=ec61ef3b08e642e6ec61ef3b08e642e2`,
`pbkdf2-hmac-1-8 out=d742c93df8a23ea3`].

`IsKeyedHash` answering 0 gives `STATUS_INVALID_HANDLE` after that one
question [`pbkdf2-plain-2-16 st=0xc0000008`].

minwine now asks `ObjectLength` once per call and reuses one block of
that length plus 14 (`cng::router::PBKDF2_EXTRA`). Why 14 rather than 22
is not observable, so it stays an inference.

**3. Asymmetric signing (probe, asymsign).** This replaces D646 item 3's
inference.

*With `KeyStrength` answered:*
- `BCryptSignHash` with no output (a size query) asks `KeyStrength`, then
  calls the table's `SignHash` with a NULL output, and answers its size
  [`asymsign-sign8 size=0x0 size-res=8`, `-tp SignHash … out=null/0 ->
  0x0 res=8`].
- A signature into a buffer asks `KeyStrength` and answers
  `STATUS_INVALID_PARAMETER` without calling the provider. That holds for
  an 8-byte and a 16-byte hash, with no padding information and flags 0
  [`asymsign-sign8 st=0xc000000d`, `-sign16`].

*`BCryptVerifySignature`:* encrypts the signature through the table's
`Encrypt` and answers `STATUS_INVALID_PARAMETER`, even when the result
equals the hash [`asymsign-verify8-computed st=0xc000000d`,
`-verify16-computed`, `-verify8-wrong`]. So 26100 decodes a padding there.
With no padding information and flags 0, no toy signature passes.

*minwine* answers exactly so. Other padding information and flags, which
the test provider cannot exercise, stay to check.

**4. `BCryptEnumAlgorithms` (probe, enumalg).**
- Each registered algorithm follows the last built-in algorithm of its
  class, in registration order, with flags 0
  [`enumalg-registered-all … CHACHA20_POLY1305:0x1:0x0,MinwineToyCipher:0x1:0x0,MinwineEnumCipher:0x1:0x0,SHA256:0x2:0x0…`].
- Counts go 60, then 62, then 60 again, and the hash-only list goes 19, 20,
  19 [`enumalg-*`].
- minwine places them so (`cng::open::enum_order`). Before, it appended
  them at the end.

**5. Object lengths (probe, objlen).** D645 item 2's figures hold for other
provider lengths: they depend on the interface, not on the length.
- Hash 200 gives 270, a provider buffer of `base+48/222` and `ext/222`.
- Hash 99 gives 169, `base+48/121` and `ext/121`.
- Key 40 gives 102, `base+8224/70` and `ext/70`.
- Key 33 gives 95, `base+8224/63` and `ext/63`.

[`objlen-*`; minwine matched before this slice.]

**6. Registration order (probe, provorder).** This settles D645 item 8 and
D646's open point.
- A registration's keys hold only `Image`, `Flags` and `Functions`
  [`provorder-value …`]. Neither `Providers` nor `Configuration` holds a
  value [`provorder-key providers (root)`, `configuration (root)`].
- The order 26100 lists is its keys' last-write time. Every key one
  registration writes carries one time, and the ranks follow registration
  order: the seven of setup, then `Order C`, `A`, `B`
  [`provorder-key … time-rank=2` to `11`, `provorder-enum`].
- minwine orders the registrations by their provider key's last-write
  time, oldest first. Its `NtQueryKey` `KEY_BASIC_INFORMATION.LastWriteTime`
  gives the time (`Registry::written`, `cng::config::ops::registrations_by_time`).
  This holds wherever a resolution lists registrations
  (`BCryptResolveProviders`, `BCryptEnumProviders`, the unnamed open) and
  for `BCryptEnumAlgorithms`' registered algorithms.
- `BCryptEnumRegisteredProviders` keeps the registry's order for now.
  D638 item 4's recorded difference, a new registration listed last in
  every process, is most likely this same order, and D635 item 3's for
  contexts is likely the same too. The `m9_bcrypt_config` case masks both
  lists. Following the keys' times there would change the order of the
  seeded registrations, which no run has compared with a time order, so
  it stays for a slice with that evidence.
- Every `providers=` line under minwine now equals 26100's.
- Recorded difference: minwine's registry gives each key its own write
  time, so the ranks within one registration differ [`provorder-key …
  time-rank=`]. The registrations' order is the same.

**7. The case moves to r4.**
- `m9_bcrypt_router` replays every family against r4's lines, embedded
  verbatim. Its host test `the_router_case_embeds_r4` keeps the copy equal
  to the evidence.
- The `providers=` set comparison goes. The one field not compared is
  `time-rank=` of the provorder-key lines (item 6).
- Its profile and evidence lines stay until the main session files a
  native run of this source.

**What this rules out.**
- Asking `MultiObjectLength` when the caller gives a buffer.
- A per-PRF `ObjectLength` question.
- Signing an asymmetric encryption key through its `Decrypt` entry.
- Appending registered algorithms at the end of the list.
- Ordering registrations by name.
