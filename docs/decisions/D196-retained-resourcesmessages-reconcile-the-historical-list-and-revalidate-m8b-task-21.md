# D196. Retained resources/messages: reconcile the historical list and revalidate (M8b Task 21)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** D668, D670
- **Superseded by:** —

Recorded 2026-11-06. Start: master
`93a1441155d9afcaddc3e23aad0b26f0cb75e8ec`, with existing modifications to
api/STATUS.md, api/scope.txt, docs/decisions.md and docs/plan.md preserved.
The supplied retained-rows.tsv is historical: its 153 missing exposure rows
(77 names, 19 DLLs) now resolve to 135 partial and 18 tested exposures.
All 19 requested per-DLL missing queries and the wildcard M8 query exit 0
with no rows. No new implementation/export/forwarder/status/scope change
is needed for that current missing list. Preserve the frozen disposition
class and classification_note, including the pending label choice.

`api-status --list` iterates reference DLLs only: noref kernelbase produces
no rows even without a status filter. Independently resolve every frozen
exposure through the existing API-set host, exports.def forwarders and
api/status.txt; `target/m8b/task21/retained/current-retained-rows.tsv` records
all 153 results and per-function remaining gaps. Do not add a reference list.
The full reference M8 list has 1843 rows: 470 tested, 300 implemented,
1071 partial, 2 stub, 0 missing. Core M8 has 1678 rows: 356 tested,
293 implemented, 1027 partial, 2 stub, 0 missing. These are coverage counts,
not runtime-completion evidence. IMPLEMENTED remains 7; Task 21 is PROGRESS.

Phase 1 already has all 29 functions (57 exposures: 6 tested, 51 partial):
20 kernelbase resource APIs with kernel32 forwarders, five Ldr resource
exports and four Rtl message/string exports. Existing loaded-image lookup
is reused; no parser entry point changes and no new PE fuzz run is required.
No NT-layer handler, syscall, dependency or guest ABI is added.

**Explicit unverified defaults retained, not new Windows observations:**
- Loaded PE32+ resources only; neutral, US English, then first language is
  the bounded fallback. Data-file/MUI/full UI-language fallback and language
  filtering breadth remain partial. LdrFindResourceEx_U rejects nonzero flags
  with STATUS_NOT_SUPPORTED; undocumented argument/error ordering is not
  established. Keep the named fallback choice in its code comment.
- LdrEnumResources uses the existing 40-byte x64 entries/counting contract
  and STATUS_INFO_LENGTH_MISMATCH for insufficient output. Invalid handles,
  malformed-tree error details and callback-stop error 15106 are choices
  requiring native evidence, not inferred Windows facts.
- RtlFindMessage uses resource name 1 and returns 0xC0000109 for absent IDs;
  its NT signature/status/fallback breadth remain unverified. RtlLoadString
  retains only NULL language, flags 0 and absent language-name outputs;
  other paths visibly return STATUS_NOT_IMPLEMENTED. Empty-string status
  and the undocumented interface remain unverified.
- RtlFormatMessage retains D187/D188's existing captured controls and named
  gaps. Ex's unused final argument is a candidate ABI, not proven ignored
  flags: native candidate insert calls previously faulted. Correct that
  misleading code comment without changing behavior or claiming new evidence.

No tests/goldens are added or weakened. Existing k32_resources and
ntdll_rtlmessage21 use recorded Wine 11.21 goldens. Existing
k32_resources_subset, ntdll_resources_subset and ntdll_message_subset are
oracle=no bounded/unverified contracts; ntdll_rtlmessage21_windows is
oracle=no for D49 wrapping/RtlLoadString and existing native replay choices.
Correct only the stale pending-capture comments in the resource subset case
and api-coverage.md: D182 already captured k32_resources.

Validation commands/exits are recorded below after the phase checks finish;
all logs are under target/m8b/task21/retained/, with exact argv/exit/duration
in commands.jsonl. No new native Windows execution or evidence is claimed.

D196 validation (all exit 0; log prefix `target/m8b/task21/retained/`):

- `timeout 600s cargo test -p pe -p rtl --lib` — exit 0; `phase1-host-tests.log`.
- `timeout 900s cargo xtask guest-dlls` — exit 0; `phase1-guest-dlls.log`.
- `timeout 300s cargo xtask check-guest-binaries` — exit 0; `phase1-check-guest-binaries.log`.
- `timeout 300s cargo xtask check-guest-unsafe` — exit 0; `phase1-check-guest-unsafe.log`.
- `timeout 900s cargo xtask guest-progs` — exit 0; `phase1-guest-progs.log`.
- `timeout 1200s cargo xtask conformance k32_resources k32_resources_subset ntdll_resources_subset ntdll_message_subset ntdll_rtlmessage21 ntdll_rtlmessage21_windows` — exit 0; `phase1-conformance.log`.
- `timeout 1200s cargo xtask conformance --repeat 3 k32_resources k32_resources_subset ntdll_resources_subset ntdll_message_subset ntdll_rtlmessage21 ntdll_rtlmessage21_windows` — exit 0; `phase1-conformance-repeat.log`.
- `timeout 300s cargo xtask api-status --write` — exit 0; `phase1-api-write.log`.
- `timeout 300s cargo xtask api-status --check` — exit 0; `phase1-api-check.log`.
- `timeout 300s cargo xtask api-status --strict` — exit 0; `phase1-api-strict.log`.
- `timeout 300s cargo fmt --all -- --check` — exit 0; `phase1-host-fmt.log`.
- `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` — exit 0; `phase1-guest-fmt.log`.
- `timeout 30s git diff --check` — exit 0; `phase1-diff-check.log`.
- `timeout 300s cargo xtask api-status --list * --target M8` — exit 0; `phase1-m8-all.log`.
- `timeout 300s cargo xtask api-status` — exit 0; `phase1-api-summary.log`.
