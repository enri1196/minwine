# D212. Full Windows wcsxfrm evidence; STOP on incompatible collation data (M8b Task 18)

- **Status:** superseded
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** D214

Superseded by D214 (run 42263530257): the rule and the comparator fix are implemented.

Recorded 2026-11-06 on master at 074131036e649bd343a0ee2420a7e98094252a07.
The user requires STOP rather than an input-specific implementation if no
single key rule can be derived from the available tables. No runtime change,
status promotion, commit, push, branch, PR or stash is made.

**Authority and integrity.** Windows Server 2025 build 26100, source 326310c;
the locale probe is unchanged since 0fe29ef. Unmodified capture:
`tests/windows-observations/xfrm/run-42259262682-probe-stdout.txt`, SHA-256
`6351b74ced19497f584e2a7bf3039d8e026aa7ebb788947e75b75dbb8dd6a864`.
The successful English-US header declares 40 rows. Host analysis verifies
indices 0..39, every input, key, required and ret against keys.tsv before
using them. All required/ret values equal the printed key length. The earlier
three-string sample is a subset, not independent key evidence.

**Method and results.** `target/m8b/wcsxfrm/analyze.py` compiles an analysis-only
copy of the current collation.rs, adding an accessor to its private Elements
iterator and importing the unchanged generated collation_data.rs. It uses
flags=0, including the existing word-sort handling; no substitute UCA
implementation, downloaded data or Wine data. `analysis.rs` and `analysis.log`
retain all 40 element streams, native keys and candidate comparisons.
Three candidates use nonzero primary/secondary/tertiary weights separated by
0001 and a fourth trailing 0001: direct u16 weights; big-endian primary bytes
with secondary/tertiary units; and that byte encoding with trailing common
secondary 0020/tertiary 0002 weights trimmed. Each reproduces only row 0
(empty), 1/40; all rows 1..39 mismatch. These are tested hypotheses, not a
claim that every possible encoding has been enumerated.

There is stronger evidence against a mere encoding change: the existing
CompareStringW comparator, invoked on all 780 distinct pairs, disagrees with
the observed keys' lexicographic order on these five pairs:

| Rows / inputs | Existing DUCET comparator | Observed Windows keys |
|---|---|---|
| 19/37: underscore / exclamation | less | greater |
| 19/39: underscore / dollar | less | greater |
| 23/24: sharp-s / ss | greater | equal |
| 25/26: AE ligature / AE | greater | equal |
| 33/34: hiragana A / katakana A | less | greater |

A collation-preserving encoding of those weights cannot change three order
relations and two equivalence relations. For example, lowercase a has DUCET
(2380,0020,0002), but native primary bytes 000e,0002; b has DUCET primary
239a and native 000e,0009. Sharp-s additionally has a primary-zero secondary
011e element and tertiary 0004 weights absent from ss; the observed keys
are identical. Neither D185's generator nor another existing repository table
provides native primary-weight assignments or these English-US tailorings.
Deriving arbitrary per-character/weight substitutions from just the observed
strings would fit this sample rather than establish a general table rule.
The data establishes that a different/tailored table is needed; it does not
establish how to generate that table from DUCET. This is the requested STOP:
no rule reproducing all 40 is established from the available tables. Do not
special-case the observed inputs or import a new external table.

**What the capture does establish.** Empty gives four 0001 separators;
ordinary Latin, digits, Greek and Cyrillic show two primary bytes per element.
The apple primary bytes are 000e,0002,000e,007e,000e,007e,000e,0048,000e,0021.
Accents add a secondary section (café and cafe + combining acute agree),
uppercase adds 0012 in the tertiary section, fullwidth uppercase A has 0013,
and circled digit one has 0006. Kana and hyphen have further sections.
These are structural observations, not a complete key rule: four separators
alone do not supply native weights, accent composition or arbitrary positions.

**Scope and sizing disposition.** Intended implementation scope is English-US
LC_COLLATE only; every other locale would retain identity. Because of STOP,
the existing identity path remains for all locales, including English-US;
no native key support is claimed. NULL/count=0 and count=64 return lengths
are observed. The capture prints only ret key units, so the destination NUL
and guard values are not directly observed. Exact-required-size and one-short
destinations are unverified. The user-selected future default is to return the
required key length, never write beyond count, and append NUL only when there
is space (count > required); no short-buffer behavior is implemented here.

**Tests and records.** xfrm-table now defaults to the full capture and
regenerates keys.tsv; its data rows are unchanged from the user's supplied
table. A host parser test reads the capture with include_str!, validates all
40 required/ret lengths, compares its rendering with the generated file, and
checks the sample subset. This tests observation integrity, not wcsxfrm.
No CRT key/sizing tests or k32_wcsxfrm_windows case are added after STOP:
they would knowingly fail the unchanged implementation. Existing goldens
remain unchanged. crt_corpus21's identity assertions execute in the initial
C locale, before restartable() changes locale, so they do not contradict the
English-US capture and stay in the common case. crt_corpus21_windows has no
wcsxfrm assertions to move. Requested D182/D204 implementation cross-references
are replaced with truthful STOP references rather than an implementation claim.

D209's other Task 18 criteria are closed/documented partial (DBCS via D210;
_wgetcwd exact-size, _TRUNCATE return split and lconv via D209), but the key
criterion is unmet. Task 18 remains [PROGRESS]. wcsxfrm remains partial with
its existing test reference; no status changes are justified. The known full
math-reference CI timeout and Windows-target guest clippy unused
RaiseException import failure remain pre-existing, outside this change; neither
is fixed or waived. Full math-reference CI is not rerun.

Validation commands and exit codes follow; logs are under target/m8b/wcsxfrm/.

| Command | Exit | Log (relative to target/m8b/wcsxfrm/) |
|---|---|---|
| `timeout 300s cargo xtask xfrm-table` | 0 | `xfrm-generate.log` |
| `timeout 120s python3 target/m8b/wcsxfrm/analyze.py` | 0 | `analysis.log` |
| `timeout 600s cargo test -p crt --lib` | 0 | `crt-tests.log` |
| `timeout 600s cargo test -p xtask` | 0 | `xtask-tests.log` |
| `timeout 300s cargo xtask xfrm-table --check` | 0 | `xfrm-check.log` |
| `timeout 900s cargo xtask guest-dlls` | 0 | `guest-dlls.log` |
| `timeout 300s cargo xtask check-guest-binaries` | 0 | `guest-binaries.log` |
| `timeout 300s cargo xtask check-guest-unsafe` | 0 | `guest-unsafe.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 crt_corpus21 crt_corpus21_windows crt_locale_time_windows k32_classification k32_classification_subset crt_closure crt_closure_argv crt_closure_exit crt_closure_cexit crt_closure_c_exit crt_closure__exit crt_closure__Exit crt_closure_quick_exit crt_closure_tables crt_closure_abort crt_closure_new_handler crt_closure_putenv_os msvcp140_untested` | 0 | `conformance.log` |
| `timeout 300s cargo xtask api-status --write` | 0 | `api-write.log` |
| `timeout 300s cargo xtask api-status --check` | 0 | `api-check.log` |
| `timeout 300s cargo xtask api-status --strict` | 0 | `api-strict.log` |
| `timeout 300s cargo fmt --all -- --check` | 0 | `fmt-host.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` | 0 | `fmt-guest.log` |
| `timeout 30s git diff --check` | 0 | `diff-check.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `ci.log` |

Results: CRT 147 tests and xtask 70 tests pass; all 18 selected existing
conformance cases pass three runs each. There is no new case after STOP.
Non-math CI exits 0. api-status --write leaves api/STATUS.md byte-identical
to HEAD, and --check/--strict both pass. All validation cargo invocations use
offline mode; no network fetch, dependency, Wine oracle capture or generated
file hand-edit. `preservation.log` confirms master/HEAD and all protected
tracked files are unchanged. The supplied capture remains byte-identical;
the generated table retains all 40 supplied data rows (only provenance
comment changes relative to the user's starting table).
Final post-record check: `timeout 30s git diff --check`, exit 0,
`target/m8b/wcsxfrm/diff-final.log`.
