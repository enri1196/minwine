# D208. Task 14 collided-action progress and direct streambuf coverage

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-06. Starting tree: clean master at
0fe29ef22c15457f2bf83f4a7e11c78138ae7a88. Scope: the user's two-item
closeout, leaving Task 14 `[PROGRESS]` and IMPLEMENTED = 7. No download,
new dependency, branch, commit, push, stash or pull request.

**Item A implemented.** Save the unwind entry's `toState` before invoking
its action. The existing x64 `DISPATCHER_CONTEXT.ScopeIndex` is the
language-handler scratch slot: zero means no action has started, otherwise
it stores state + 2 (so terminal state -1 is represented by 1). This is the
chosen implementation default. On `EXCEPTION_COLLIDED_UNWIND`, the saved
state takes precedence over the IP and catch-record states. It prevents
repeating the interrupted action and still runs later actions. Decoding
rejects out-of-range indices. Search-phase catch state is unchanged.

The existing ntdll `collided_unwind_handler` already copies ScopeIndex
from the interrupted dispatcher's context, and rtl's unwind loop preserves
it when it re-enters that handler. No change is needed to chain.rs, the
three-word thread block, the catch callback, any NT entry, syscall, guest
ABI, or ntdll's consolidation frame layout. Both vcruntime DLLs compile
the same eh.rs. This closes D168's "not recorded first" item only.

Host evidence: new `collided_fh3_action_records_state_before_resuming`
(interrupt an action nonlocally, assert the state was saved inside the
action, resume past it and still run the later action; override a stale
catch record), `collided_fh4_final_action_records_minus_one_before_resuming`
(the terminal action must not repeat), and
`collided_unwind_state_encoding_bounds`. The existing FH3/FH4 test bodies
and committed C++ fixtures are unchanged; the shared host mock only gains
the new environment hooks. Existing rtl test
`a_collided_unwind_resumes_the_earlier_unwind` checks dispatcher ScopeIndex
propagation. Host-only by the requested default: the scratch encoding is
our engine's internal bookkeeping, with no documented Windows program
contract for that encoding; no native Windows collision observation was
made, so no new guest assertion about that path is justified. Authority
remains D165/D168's cited Microsoft x64 exception-handling contract, not
Wine or another runtime implementation.

**Item B:** `tests/guest-progs/msvcp140_untested.cpp`, case
`conformance:msvcp140_untested`, `oracle = no`, reuses the existing
msvcp140_cxx and vcruntime140_cxx import definitions. The fixture's own
ABI declarations follow docs/abi.md, as does msvcp140_abi.cpp. No existing
fixture or golden was edited. The following are direct calls of the DLL
exports, with standard section names cited in the fixture and case:

| Function | Self-check in the new case | Standard guarantee / limit |
|---|---|---|
| showmanyc | `areas_and_defaults`: qualified base call returns zero, even with a nonempty get area | [streambuf.virt.get], base implementation returns 0; no prediction about cin's buffering |
| setbuf | `areas_and_defaults`: qualified base call with buffer/count and null/zero returns this and leaves all six pointers unchanged | [streambuf.virt.buffer], base implementation has no effect |
| eback | `areas_and_defaults`: start of the setg array, preserved after advancing | [streambuf.get.area] |
| gptr | `areas_and_defaults`, `bump_and_refill`: current input position after setg and consumption | [streambuf.get.area], [streambuf.pub.get] |
| egptr | `areas_and_defaults`, `bump_and_refill`: end of the input array, unchanged by consumption | [streambuf.get.area] |
| pbase | `areas_and_defaults`: start of the setp array, preserved after advancing | [streambuf.put.area] |
| pptr | `areas_and_defaults`: initial and advanced output position | [streambuf.put.area] |
| epptr | `areas_and_defaults`: end of the output array, unchanged by consumption | [streambuf.put.area] |
| _Gninc | `areas_and_defaults`: returns old get pointer, advances one, preserves bounds | Microsoft extension (D169), no ISO section defines it; cursor effects compared with gbump(1) in [streambuf.get.area] |
| _Pninc | `areas_and_defaults`: returns old put pointer, writes through it, advances one, preserves bounds | Microsoft extension (D169), no ISO section defines it; cursor effects compared with pbump(1) in [streambuf.put.area] |
| _Init | `areas_and_defaults`: resets six pointers to null; setg/setp and input/output work again afterwards | Microsoft extension (D169), no ISO section defines it; resulting areas match [streambuf.cons] constructor postconditions |
| sbumpc | `bump_and_refill`: buffered character, unsigned-char conversion, advance, exhausted base EOF, virtual uflow dispatch and its EOF | [streambuf.pub.get], [streambuf.virt.get], [char.traits.specializations.char] |

The standard does not specify the three Microsoft extension members, so
those checks are explicitly D169 ABI checks, not invented standard or
Windows observations. All twelve exports move implemented -> tested only
after the self-check passed three times; no partial export is promoted.
The cin object and double extractor retain partial status, with the new
case added to their existing tests tags.

**cin: partial closure, integer extraction still open.** The existing
conformance mechanism supports `stdin = stdin.txt` for self-checks:
execute() opens the file regardless of `oracle`. The new case feeds
`  314!\n` to the real standard stream without replacing rdbuf. Its
`entry` checks `cin >> double` produces 314, leaves the stream good and
leaves `!` unread ([narrow.stream.objects],
[istream.formatted.arithmetic], [facet.num.get.virtuals]). This closes the
absence of any cin input test. The exact requested `cin >> int` cannot be
called: the D166/D169 subset implements and exports only `operator>>(double&)`
(AEAN), not `operator>>(int&)` (AEAH); neither exports.def nor the existing
import definition contains the latter. Default taken: preserve this run's
implemented-function test scope, do not add an unrequested integer parser
or disguise double extraction as integer extraction. The integer-specific
requirement remains open, owned by the Task 14 implementer in a separately
scoped extension. The stdin STOP condition did not apply. This limitation
is reported explicitly rather than claiming the exact integer check ran.

**Still open, deliberately no implementation in this run:**

- I/O `catch (...)`: owner **user** for the C++ catch-frame design choice;
  Task 14 implementer afterwards. Rust frames cannot perform that catch;
  the D169 partial statuses remain partial.
- `_Lockit` kinds above 7: owner **user** for approval to download the pinned
  microsoft/STL headers, then Task 14 implementer for the ABI review (D166).
- A converting codecvt imbued into a standard stream: same owners and
  pinned-header prerequisite (D166/D169).
- RTTI locators: same owners and pinned-header prerequisite (D166/D169).
- `_Fiopen` prot other than `_SH_DENYNO`: owner **Task 14 implementer** if
  a Microsoft extension caller is later in scope. The user's documented
  finding is retained: Microsoft's standard basic_filebuf::open path
  always passes `_SH_DENYNO`, so the alternate prot is unreachable through
  that standard public API. No header was fetched or newly inspected to
  claim an independent observation; unsupported prot continues to fail
  visibly as D169 says.
- D165/D168 Windows-only observations: owner **Windows runner/operator**,
  then Task 14 implementer to reconcile evidence. These are throw
  ExceptionAddress/rethrow records, catch-object copy versus unwind order,
  noexcept terminate order, bad_alloc compatibility, _purecall exit status,
  and __std_exception_copy allocation failure. No Windows run here.
- D169 Windows-only observations: same owners. These are float rounding
  options, exact _Syserror_map texts and _Winerror_map table, double
  extraction out-of-range behavior, and observable standard-stream
  buffering differences. Native execution of the existing fixtures is
  still required; these self-checks do not replace that evidence.

Validation results are recorded below, with logs entirely under
`target/m8b/task14/close/`. Full CI's known math-reference timeout and
Windows-target guest clippy's unused ucrtbase RaiseException import remain
pre-existing, out-of-scope failures; neither was fixed or rerun. The
requested CI invocation explicitly excludes math-reference acceptance.

**Validation (final source, debug guest DLLs):**

| Command | Exit | Log under target/m8b/task14/close/ |
|---|---:|---|
| `timeout 600s cargo test -p crt --lib` | 0 | `crt.log` |
| `timeout 600s cargo test -p rtl --lib except` | 0 | `rtl.log` |
| `timeout 900s cargo xtask guest-dlls` | 0 | `guest-dlls.log` |
| `timeout 300s cargo xtask check-guest-binaries` | 0 | `check-guest-binaries.log` |
| `timeout 300s cargo xtask check-guest-unsafe` | 0 | `check-guest-unsafe.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 cxxeh cxxeh_xdll cxxeh_term_unhandled cxxeh_term_noexcept cxxeh_term_dtor cxxeh_term_copy cxxeh_term_rethrow msvcp140_abi msvcp140_untested` | 0 | `conformance.log` |
| `timeout 900s cargo xtask conformance corpus-glslang` | 0 | `glslang.log` |
| `timeout 300s cargo xtask api-status --write` | 0 | `api-write.log` |
| `timeout 300s cargo xtask api-status --check` | 0 | `api-check.log` |
| `timeout 300s cargo xtask api-status --strict` | 0 | `api-strict.log` |
| `timeout 300s cargo fmt --all -- --check` | 0 | `fmt-host.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` | 0 | `fmt-guest.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `ci.log` |
| `timeout 30s git diff --check` | 0 | `diff-check.log` |

CRT: 143 passed. Focused rtl exception suite: 17 passed. All nine selected
C++/msvcp140 cases passed three runs each; the new case has 23 successful
checks and `failures 0`. corpus-glslang passes. The new PE's imported names
include all twelve covered functions (`fixture-imports.log`); its stdout
and the other selected cases' stdout/stderr are also copied here. Running
api-status --write after the twelve status promotions leaves api/STATUS.md
byte-for-byte unchanged (msvcp140 is noref); --check and --strict pass.
CI --without-math-reference exits 0; it does not establish math-reference
acceptance or Windows-target guest clippy success.

Two corrected development attempts are retained: guest-dlls initially
exited 1 for an unconstrained generic bad() call, before using the shared
host-tested encode/decode helpers (`guest-dlls-initial.log`); guest-progs
initially exited 1 because the new fixture omitted vcruntime140_cxx from
its link header (`guest-progs-initial.log`). Both final rebuilds exit 0.
No existing fixture was changed to resolve either failure.

Preservation audit (`preservation.log`): all 17 existing cxxeh host test
bodies and every committed guest fixture are unchanged. No golden, probe,
workflow, math source/test, generated reference/table, api/scope.txt,
corpus manifest/needs tag, or docs/abi.md changed. All edits remain in the
working tree on master at the starting commit; nothing is staged,
committed, pushed, branched, stashed or submitted as a pull request.
