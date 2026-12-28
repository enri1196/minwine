# D214. Windows English-US BMP collation and wcsxfrm keys (M8b Task 18)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** D1463, D1448
- **Superseded by:** —

Recorded 2026-11-06 on master at dc8a15c8e90fc682c58045325ca28bd5d43b81a4,
initially clean except the user's supplied tests/windows-observations/collation/.
No commit, push, branch, PR or stash. No new dependency or network fetch.

**Authority and integrity.** Windows Server 2025 build 26100, probe source
`dc8a15c`, unmodified `tests/windows-observations/collation/run-42263530257-probe-stdout.txt`,
SHA-256 `04235c5ac69434f847a5b9f9aa9686d2bc0c4a9662ebad6b17946221afbfcf68`.
All 14 CMP indices/results and 65536 sequential BMP WSX units verify; every
WSX req equals ret and printed key length. The single-unit 0061, 0041 and
0062 anchors match the exact six/seven/six units specified in the task.
All overlapping single-unit rows also match the prior 40-string capture,
`tests/windows-observations/xfrm/run-42259262682-probe-stdout.txt`, source
326310c, SHA-256
`6351b74ced19497f584e2a7bf3039d8e026aa7ebb788947e75b75dbb8dd6a864`.
All 40 sequential inputs/keys/required/ret agree with generated keys.tsv.
The raw BMP sweep, environment and source records are preserved. Wine is
never a runtime data source; no oracle/golden recording was needed.

**Item A — mechanism and correction.** Analysis compiles the unchanged D185
iterator to expose its actual element streams. It fails CMP 3,4,5,6,7 and
passes the other nine. Every sampled discrepancy is retained in
`target/m8b/collation/baseline.log` (20322/165535 discrepancies). The problem
is incompatible tables/tailorings, not a sign error or primary encoding:

| Input relation | DUCET elements (primary, secondary, tertiary) | Windows key evidence |
|---|---|---|
| underscore / exclamation / dollar | 020B / 0269 / 2149 primaries, all secondary 0020 and tertiary 0002 | non-ignorable primary pairs 0007,0044 / 0007,001C / 0007,0021: ! < $ < _ |
| sharp-s / ss | sharp-s has two 25C6 primaries, an extra primary-zero secondary 011E and tertiary 0004; ss has common secondary/tertiary | sharp-s and ss have identical keys, two 000E,0091 primary pairs, no secondary/tertiary distinction |
| AE ligature / AE | ligature adds primary-zero secondary 011E and tertiary 000A versus uppercase 0008 | identical two-element keys, primary 000E,0002 and 000E,0021; tertiary 0012,0012 |
| hiragana A / katakana A | same 47E4 primary, tertiary 000E / 0011: hiragana first | same 0022,0002 primary; kana section FF,02,FF,FF / FF,02,C4,FF,FF: katakana first |

The punctuation characters were not ignored or shifted out of the primary
level by D185: it simply had different assignments. Removing only DUCET's
extra ligature elements would still leave incompatible punctuation and kana
weights. Instead one general correction uses the complete observed Windows
BMP table and a shared compositional key iterator, without input-pair or
observed-string special cases. `cargo xtask collation-table [--check]` verifies
the pinned capture and generates `crates/crt/src/windows_collation_data.rs`
as a deduplicated pool plus inclusive equal-key runs; CI checks freshness.
D185's collation_data.rs and its offline Python generator stay unchanged.
The old DUCET generator was not an xtask command; the new command generates
only the new Windows table, and no generated file is hand-edited.

Kernelbase dispatches English-US (including the existing default LCIDs),
flags 0, to this comparator. Invariant locale and every nonzero flags value
keep the old adapter/DUCET path; unsupported locales still fail as before.
Host checks reproduce every original single-unit key and its required/ret,
then compare all 65535 adjacent ascending BMP pairs plus 100000 xorshift64
pairs (seed 0x21426100). Final result: **14/14 CMP; 0/165535 order/equality
mismatches**, including equal-key pairs. No unexplained exception or rule
hiding a mismatch is needed. This consistency result is against WSX keys;
it is not 65536 native CompareStringW observations. Direct native comparator
evidence is the 14 CMP rows only. Standalone ordering-final.log records each
CMP result and the final zero count; baseline.log retains every old mismatch.

**Item B — rule, implementation and limits.** Host analysis first composes
keys directly from the per-unit WSX observations, independently of runtime
source: **40/40** input keys, required and ret match. The rule is:
- Split each observed key into primary, secondary, tertiary, kana and special
  sections at the final four 0001 delimiters. Some expanded payloads contain
  embedded 0001/0000; preserve them. Rebuilding every single key verifies
  lossless partitioning; it does not establish all contextual semantics.
- Concatenate primary payloads (ordinary primaries are pairs of byte-valued
  units). Expansions are already present: sharp-s has two s elements and
  AE has A and E, including both uppercase tertiary weights.
- Restore missing common secondary/tertiary weights (0002) up to the primary
  pair count before concatenation; emit explicit weights and trim trailing
  commons across the whole string. For the observed combining accent,
  a primary-ignorable secondary adds to the preceding secondary:
  e's 0002 plus combining acute 000C equals precomposed e-acute's 000E.
  Thus cafe + acute and café get the same four-position secondary section.
- Emit kana payloads in their own section, then the fourth delimiter and
  trailing special payloads. The observed isolated hyphen is
  0001,0001,0001,0001,00FF,00FF,0082,0012. Retain the existing later-position-first
  special tie rule by subtracting preceding non-special units from FFFF.
  This positional encoding is an inference from the retained rule and the
  position-zero key; the 40-string capture contains no multi-special string.

`crt::windows_collation` is pure no_std streaming logic with bounded state,
no allocation, host APIs or unsafe. UCRT wcsxfrm uses it only when LC_COLLATE
is English-US (both accepted ANSI and UTF-8 variants); other locales retain
identity, including the existing C short-copy behavior. Selecting only
LC_CTYPE does not enable keys. No locale/flag expansion or wcscoll change.
Both API statuses stay partial. All single-unit keys are exact, including
private-use and lone-surrogate observations. Multi-unit behavior beyond the
40 strings remains unverified: contractions/normalization, contextual kana,
combined lower weights on extended/private-use primaries, mark accumulation,
supplementary pairs and special positions. The old flags=0 Thai/Hangul
DUCET equivalences are not claimed as Windows facts. No STOP condition is
met: the integrity, 14-pair, single-unit consistency and 40-string gates pass.

**Sizing default selected and recorded (D212).** NULL/count=0 returns required
length. Copy at most count units, return required length for exact/short
buffers too, and append NUL only when count > required. Exact/short native
returns and copies, terminator/guard writes, and invalid-parameter behavior
are unverified by these captures; host/guest sizing checks test the selected
default, not new Windows evidence. The observations establish req/ret and
the printed key units for NULL/0 and count=64, not those buffer effects.

**Tests and oracle audit.** Four new CRT tests cover all CMP pairs, every BMP
key (stronger than run-boundary samples), all 40 strings and required/ret,
exact/short/oversize sizing defaults with guards, and other-locale identity.
The generator test compares a fresh rendering and refuses broken indices,
missing sweep data and CMP corruption. New `k32_collation_windows` is
`oracle = no` (D49), cites runs 42263530257/42259262682 and checks all 14
comparisons and all 40 keys in ANSI/UTF-8 LC_COLLATE, locale-category isolation,
selected sizing defaults and preserved nonzero/invariant comparisons.

rg audit finds CompareStringW/wcsxfrm assertions in k32_nls_basics21,
k32_nls_basics21_windows, k32_collation21, k32_collation21_windows,
task21_native_windows and crt_corpus21. All those plus k32_nls21,
crt_corpus21_windows, crt_locale_time, crt_locale_time_windows,
msvcrt_locale_time and all four classification cases pass three times:
**16 cases, 48 successful executions**. No common golden contradicts these
observations or needs regeneration: crt_corpus21's identity calls run in C.
The old oracle=no k32_collation21_windows had two contradicted kana choices:
correct hiragana from CMP 7, and half-width/full-width from WSX FF75/30AA.
Its unobserved Thai/Hangul assumptions are now explicitly legacy nonzero-flag
regression checks (LOCALE_USE_CP_ACP), not manufactured native assertions.
The initial conformance run exited 1 on those four obsolete flags=0
assumptions; after that fixture correction all cases pass. No golden changed.

**Records and closure.** Task 18 is DONE under D209's documented-partial
policy, with no criterion unmet: this closes its outstanding key criterion;
D210 supplies DBCS lead bytes, and D209 retains DBCS conversion,
_wgetcwd exact-size, _TRUNCATE edges and native lconv fields as named partials.
The additional D214 uncertainties above are explicit; no claim of complete
NLS/CRT equivalence or whole-M8b completion. API test references/reasons are
updated without promotion. `cargo xtask api-status --write` ran and leaves
api/STATUS.md byte-identical to HEAD; --check and --strict pass.

**Validation.** All cargo commands use CARGO_NET_OFFLINE=true. Logs/scripts
are under target/m8b/collation/; command records are commands.jsonl. CRT:
151 passed; xtask: 71 passed. Non-math CI passes, including clippy, workspace
tests and the new generated-table freshness check. Known pre-existing full
math-reference CI timeout and Windows-target guest-clippy unused RaiseException
import failure are not fixed or rerun; the passing CI command excludes the
math reference and is not evidence that those commands pass.

| Command | Exit | Log (relative to target/m8b/collation/) |
|---|---:|---|
| `timeout 300s cargo fmt --all` | 0 | `fmt-write.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all` | 0 | `fmt-guest-write.log` |
| `timeout 900s cargo xtask guest-dlls` | 0 | `guest-dlls.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 k32_collation_windows k32_nls21 k32_nls_basics21 k32_nls_basics21_windows k32_collation21 k32_collation21_windows task21_native_windows crt_corpus21 crt_corpus21_windows crt_locale_time crt_locale_time_windows msvcrt_locale_time k32_classification k32_classification_subset k32_classification_dbcs_windows k32_classification_ctype_windows` | 1 | `conformance-initial.log` |
| `timeout 300s cargo xtask collation-table` | 0 | `generate-final.log` |
| `timeout 300s python3 target/m8b/collation/analyze.py` | 0 | `analysis-final.log` |
| `timeout 300s cargo fmt --all` | 0 | `fmt-write-final.log` |
| `timeout 600s cargo test -p crt --lib` | 0 | `crt-tests.log` |
| `timeout 600s cargo test -p xtask` | 0 | `xtask-tests.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs-final.log` |
| `timeout 300s python3 target/m8b/collation/final-analysis.py` | 0 | `ordering-final.log` |
| `timeout 300s cargo xtask check-guest-binaries` | 0 | `guest-binaries.log` |
| `timeout 300s cargo xtask check-guest-unsafe` | 0 | `guest-unsafe.log` |
| `timeout 300s cargo xtask api-status --write` | 0 | `api-write.log` |
| `timeout 300s cargo xtask api-status --check` | 0 | `api-check.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 k32_collation_windows k32_nls21 k32_nls_basics21 k32_nls_basics21_windows k32_collation21 k32_collation21_windows task21_native_windows crt_corpus21 crt_corpus21_windows crt_locale_time crt_locale_time_windows msvcrt_locale_time k32_classification k32_classification_subset k32_classification_dbcs_windows k32_classification_ctype_windows` | 0 | `conformance.log` |
| `timeout 300s cargo xtask collation-table --check` | 0 | `collation-check.log` |
| `timeout 300s cargo fmt --all -- --check` | 0 | `fmt-host.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` | 0 | `fmt-guest.log` |
| `timeout 30s git diff --check` | 0 | `diff-check.log` |
| `timeout 300s cargo xtask api-status --strict` | 0 | `api-strict.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `ci.log` |

Preservation audit: goldens, probes, workflows, math sources/tests,
api/scope.txt, corpus manifest/tags and existing generated reference/API-set,
classification, DUCET and xfrm tables remain unchanged. Branch and HEAD are
unchanged. The supplied observation directory is retained unmodified except
for the added provenance README. Final record/whitespace and preservation
checks are logged in diff-check-final.log and preservation.log below.

Final record checks: `timeout 30s python3 target/m8b/collation/preserve.py`,
exit 0 (`target/m8b/collation/preservation.log`), and
`timeout 30s git diff --check`, exit 0
(`target/m8b/collation/diff-check-final.log`). The preservation check also
checks trailing whitespace in new files, which git diff does not include.
