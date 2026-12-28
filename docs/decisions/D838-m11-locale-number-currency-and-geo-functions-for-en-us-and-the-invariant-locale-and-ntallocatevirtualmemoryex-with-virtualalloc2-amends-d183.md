# D838. M11: locale number, currency and geo functions for en-US and the invariant locale, and NtAllocateVirtualMemoryEx with VirtualAlloc2 (amends D183)

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** D1279, D1418, D1448
- **Superseded by:** —

minwine implements the locale functions The Last of Us Part I imports and
had no export for (`CompareStringEx`, `GetNumberFormatEx`), with their
family, and the memory call `EOSSDK-Win64-Shipping.dll` imports
(`VirtualAlloc2`, `VirtualAlloc2FromApp`), as native run 48995863837 of
m11-three-games-windows shows them
(`docs/m11-evidence/three-games/run-48995863837/`, `m11_nls_probe` and
the `valloc2-*`, `fromapp-*` and `ntex-*` lines of `m11_filemem_probe`).

**Locales.** The model stays D107/D183's: two locales.
- en-US is NULL, `LOCALE_NAME_USER_DEFAULT`, `!x-sys-default-locale`,
  `en-US`, and now `en` and `en_US` for the `*Ex` functions. The invariant
  locale is `""` or LCID 0x7F. Any other name or LCID is
  `ERROR_INVALID_PARAMETER`: a minwine limit, since Windows formats every
  installed locale and gives unknown names invariant-like data.
- New functions in kernelbase, forwarded by kernel32: `GetNumberFormatW`,
  `GetNumberFormatEx`, `GetCurrencyFormatW`, `GetCurrencyFormatEx`,
  `GetDateFormatEx`, `GetTimeFormatEx`, `EnumSystemLocalesEx`,
  `CompareStringEx`, `ResolveLocaleName`, `GetUserGeoID`,
  `GetUserDefaultGeoName`, `GetGeoInfoW`, `GetGeoInfoEx`. The formatting
  logic lives in `crates/crt/src/nls.rs` (host-tested).
- **Amends D183:** the invariant locale's date and time pictures are now
  retained, from the run: short date `MM/dd/yyyy`, long date
  `dddd, dd MMMM yyyy`, year-month `yyyy MMMM`, time `HH:mm:ss`, currency
  symbol U+00A4. `GetDateFormatW`/`GetTimeFormatW` of `LOCALE_INVARIANT`
  format with them instead of failing with 120. `GetLocaleInfo*` of the
  invariant locale still fails as D183 says.

Observed in the run (each a probe line): numbers round decimal half-up and
a value that rounds to zero loses its sign; `Grouping` digits are group
sizes, a trailing 0 means no repetition, otherwise the last size repeats;
the NUMBERFMTW/CURRENCYFMTW checks (orders, separators, digits) and their
errors; the 5 negative number and 4 + 16 currency orders; the en-US and
invariant data; `EnumSystemLocalesEx`'s flag filtering and 1004 for unknown
flags; `CompareStringEx`'s flag and argument errors; `ResolveLocaleName`'s
lengths and 122; `GetUserGeoID` (244 nation, 39070 region), the default
geo name `US`, and the `GetGeoInfoW`/`Ex` rows the probe asked for (US, DE,
JP, World: ISO codes, M.49 codes, parents, LCIDs, names); `GEO_NATION` and
`GEO_LCID` to `GetGeoInfoEx` 1004; types 10 and 11 return 0 with the last
error untouched.

Inferred, not observed: a `CompareStringEx` version size below 12 is 122;
a currency symbol over 64 units (`SYMBOL_MAX`) and a number string over 400
digits are refused; a `GetGeoInfoW` language whose primary id is above
0x9F is 87; the World rows the run did not ask for are 120; `ResolveLocaleName`
resolves any `en` language subtag to `en-US` and every other name to `""`.

**NtAllocateVirtualMemoryEx** is syscall 173, `Local` (it changes the
address space), argc 7 (`docs/abi.md`). `VirtualAlloc2` (a NULL process is
the current one) and `VirtualAlloc2FromApp` (any `PAGE_EXECUTE*` is 87) are
kernelbase exports only: the run shows kernel32 has neither.
- Observed: with no parameters it is `NtAllocateVirtualMemory`;
  `MemExtendedParameterAddressRequirements` (lowest a 64 KiB multiple,
  highest a 64 KiB granule's last byte, alignment 0 or a power of two from
  64 KiB, the window at least the size, no base, one of them), and every
  error the run shows: 87/`STATUS_INVALID_PARAMETER` for a NULL array with a
  count, type 0, 7 or 200, reserved bits, a second requirements entry, a
  missing NUMA node; 998/`STATUS_ACCESS_VIOLATION` for a NULL requirements
  pointer; `MemExtendedParameterNumaNode` of an existing node; attribute
  flags 0; an unaligned base rounded down.
- A NUMA node exists when the processor topology (D777) has a processor in
  it; the check is in the runtime's dispatcher, which sees the topology.
- Not implemented, `STATUS_NOT_SUPPORTED` (`ERROR_NOT_SUPPORTED`): the
  placeholder flags (`MEM_RESERVE_PLACEHOLDER`, `MEM_REPLACE_PLACEHOLDER`,
  which Windows supports: the run's split, replace and coalesce rows),
  partitions, user-physical and image-machine parameters, nonzero
  attribute flags, write watches, physical and large pages through this
  call. Their misuse that the run shows as 87 stays 87.
- Inferred: at most 16 parameters; a highest address past
  0x7FFF_FFFE_FFFF is 87.
- `VirtualAllocFromApp` (the run's `fromapp-virtual-alloc-*` rows) is not
  part of this decision.

**Tests.** `crt::nls::tests` (`numbers`, `currency`, `invariant_pictures`);
`runtime::local::tests` (`allocate_ex_*`); conformance `m11_nls` and
`m11_virtualalloc2` (self-checking, against run 48995863837), and
`k32_nls_basics21_windows` now checks the invariant pictures.

**Rules out.** Locale data beyond en-US and the invariant locale (a later
locale-data decision), and placeholders without a native check of the
rows the run filed.
