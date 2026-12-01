# D638. M9 Task 39 slice 2a: corrections to D635 from replaying r1: block alignment, the 384 rule, names, registration order and the Schannel list (amends D635)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** D639
- **Superseded by:** —

**Decision.** Slice 2a's host tests replay r1 line by line
(`cng::config_tests`). Where the replay shows D635 misreading r1, minwine
follows r1, and this entry records each correction. Also recorded: the
statuses slice 2a gives its rows, and two points left for the user.

**1. Block layout** (corrects D635 item 5). Only the four lists pack their
strings at 2-byte alignment with no tail. References and registrations
interleave their structures and strings at 8-byte alignment and pad the
size to 8 [`resolve-sha256-alloc cb=224` with the provider name at `@96`
after `SHA256` at `@80`; `registered-ms-hash-size cb=560` with the last
string ending at 554].

**2. The 384 rule** (corrects D635 item 5). A failing allocating query
writes 384 to `*pcbBuffer` for resolution too [`resolve-all-um
st=0xc000000d cb=384`], as well as for the property and registration
queries. The other kinds leave it untouched until r2 shows them
(`r2-fail-cb`).

**3. Names** (corrects D635 items 3 and 6).
- r1's long context name is 315 characters, not 305. minwine rejects a
  context name over 255 units, the registry key-name limit. That limit is
  inferred: r1 shows only the 315-character name.
- `BCryptSetContextFunctionProperty` needs the function's key to exist
  [`child-setup prop=0xc0000225`]; D635 item 4 said "a function not in the
  list", and the key, not the list, is what matters.
- Registering a provider with an alias another registration holds gives
  `STATUS_OBJECT_NAME_COLLISION`. This is inferred from
  [`priv-elevated-write register=0xc0000035`] with [`priv-undo
  prov2=0xc0000225`]; r2 can confirm it.

**4. Registration order** (corrects D635 item 6). 26100 lists a new
registration last in every process, not only in the one that made it
[`child-view registered=…,Windows Client Key Protection Provider,Minwine
Probe Provider`]. minwine answers the registry's order. That is a
recorded difference, and the row stays `partial`.

**5. Interface 0x10002 (Schannel cipher suites).** r1 lists 10 suites for
`Default` and `SSL`, while `Local\Default\00010002\Functions` holds 28
[`enum-ctx-Default-0x10002`]. A newly made context's 0x10002 list is also
filtered [`fn-interfaces 0x10002=…:10:…`]. The filter's source is not in
the trees r1 printed. r2 prints
`HKLM\SOFTWARE\Policies\Microsoft\Cryptography\Configuration`; until then
minwine answers the stored list, and `BCryptEnumContextFunctions` stays
`partial`.

**6. Status of slice 2a's rows.** The 20 configuration exports and
`BCryptSetAuditingInterface` are exported. Their `crates/cng` logic is
host-tested against r1, but their guest paths (the registry calls, the
buffer writes) are checked only by the probe's run under minwine. All 21
rows are therefore `partial`, until the `m9_bcrypt_config` case (D634
item 4) runs them; each note names its limit. The notification pair and
the configuration-following `BCryptEnumProviders` and
`BCryptOpenAlgorithmProvider` are slice 2b's.

**7. For the user.**
- The seed copies r1's two trees whole (D631 item 2, D635 item 2). They
  include "Microsoft Azure Integrated HSM Key Storage Provider"
  (`azihsmksp.dll`), which `Default`'s KEY_STORAGE provider list also
  names. Whether that registration is part of Windows Server 2025 or comes
  from the Azure image is not known from r1. If it comes from the image,
  D607 excludes it. It stays in the seed until the user decides.
- The six `Get*Interface` rows' move to `wontfix` (D635 item 1) is still
  proposed.
