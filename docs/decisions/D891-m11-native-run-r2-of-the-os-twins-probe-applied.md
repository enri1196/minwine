# D891. M11: native run r2 of the OS-twins probe applied (amends D104, D178, D210, D888, D889, D890)

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Run r2 of `tests/guest-progs/m11_os_twins_probe2.c` settles
what r1 (D888) left open. Both CRT states read and set one abort behaviour,
so `_o__set_abort_behavior` is an alias of `_set_abort_behavior`.
`_o__endthread` and `_o__endthreadex` end the thread and never close its
handle; the plain `_endthread` and `_endthreadex` close the handle of a
thread `_beginthread` or `_o__beginthread` made. The OS state has its own
`_configthreadlocale` per-thread mode, exported as `_o__configthreadlocale`.
ucrtbase flushes the streams at its process detach whichever path led to
`ExitProcess`, so `_exit`, `_o__exit`, `_Exit` and `quick_exit` no longer
leave buffered bytes behind; they still skip the `atexit` table (D104).
Two defects of the plain functions are fixed: `_endthreadex` closed no
`_beginthread` handle, and the no-cleanup exits suppressed the detach
flush.

**The run.** GitHub run 49664228817, `m9-inherit-windows.yml` with
`programs=m11_os_twins_probe2`, built from 1624604d, on a windows-2025
runner (Windows Server 2025 Datacenter 24H2, 10.0.26100.34034). Exit 0.
Its output is filed unedited in
`docs/m11-evidence/os-twins/run-49664228817/m11_os_twins_probe2/`.

## What r2 shows, and what is inferred

Each item names the r2 lines it rests on; "inferred" marks what the lines
do not show.

**One abort behaviour** (`abort-*`). Both start 0x2 (`abort-app-initial`,
`abort-os-initial`). Clearing `_CALL_REPORTFAULT` through either function
returns 0x2 and leaves both reading 0x0 (`abort-*-after-app-clear`,
`abort-*-after-os-clear`); setting `_WRITE_ABORT_MSG` through either makes
both read 0x3. The children agree: with the application's behaviour set
first and the OS state's second, the last setter decides for `abort` and
`_o_abort` alike (`child-oabort-a0-o2 code=0xc0000409`,
`child-oabort-a2-o0 code=0x3`, `child-abort-a2-o0 code=0x3`,
`child-abort-a0-o2 code=0xc0000409`). `_set_abort_behavior` touches no
errno and no handler, so the twin is an alias. `_o_abort` runs no SIGABRT
handler the application set and `abort` does (`handler=no`/`yes`), as
D888's separate signal tables say. `_o_signal` does not exist (`missing
_o_signal`), so whether `_o_abort` would run an OS-state handler is not
observable.

**Thread ends** (`endthread-*`). A `_beginthread` thread's handle is
closed by the plain `_endthread` (`bt-plain-end handle-closed=yes`), by the
plain `_endthreadex` (`bt-plain-endx handle-closed=yes exit-code=5`) and by
returning (`bt-return`), never by `_o__endthread` or `_o__endthreadex`
(`bt-twin-end`, `bt-twin-endx`: `handle-closed=no handle-names-thread=same`).
A thread `_o__beginthread` made behaves the same (`obt-twin-end`,
`obt-plain-end`, `obt-return`). A `_beginthreadex` or `CreateThread`
thread has nothing closed by any of them (`btx-*`, `ct-*`). Exit codes:
`_endthread` and `_o__endthread` 0, `_endthreadex` and `_o__endthreadex`
their argument, a return its value (`btx-return`, `ct-return` 9;
`_beginthread`'s start routine returns 0). Ours closed nothing from
`_endthreadex` (`bt-plain-endx handle-closed=no` before this entry): a
defect of the plain function, fixed here. Why the twins leave the handle
open is not known; the rule is taken as observed.

**The OS per-thread locale** (`threadlocale-*`). Both modes start 2
(`main-app-query`, `main-os-query`). The application's
`_configthreadlocale(_ENABLE_PER_THREAD_LOCALE)` on a worker leaves the OS
query at 2 (`w-app-worker-os-query 2`), and the OS one leaves the
application's at 2 (`w-os-worker-app-query 2`, `w-os-worker-os-query 1`):
two settings. With only the application's on, the worker's `_o_setlocale`
changes the process-wide OS locale, which the main thread sees while the
worker waits and after it ended (`w-app-main-os-locale de-DE`,
`w-app-main-os-locale-after de-DE`). With the OS setting on, it changes
the worker's OS locale only (`w-both-main-os-locale C`,
`w-os-main-os-locale C`, `w-*-worker-os-locale` the name set). The
application's per-thread mode behaves as before (`w-app-plain-*`).
Ours gives the OS state the same mechanism the application's has: a mode
and a per-thread locale in the thread's block, copied from the state's
global locale when enabled. Inferred, not observed: the OS readers (code
page, ctype, lconv) on that thread follow its per-thread OS locale, as the
application's readers follow the application's; and `_o__configthreadlocale`
with a bad type fails as the plain function does (Learn
"_configthreadlocale"), in the OS errno and handler. As in D889, ours
refuses r2's de-DE and fr-FR (D107, D203); the tests stand en-US and
".1252" in for them.

**`wcrtomb` and `wcsrtombs`** (`wcrtomb-*`). Under ".UTF8" in both states,
a lone high surrogate is refused (-1) by both functions in every pairing,
and `wcsrtombs` with room for one byte takes nothing (`first=0 taken=0`)
and converts the whole pair on the next call. Neither carries a surrogate
from one call to the next, so whether the internal state is shared is not
observable (`wcsrtombs-cross not-observable`). Ours prints the same lines.
D889's per-state internal state for these two stays; it has no observable
effect.

**Exit flush** (`child-fl-*`). A fully buffered stream with unflushed bytes
(`held=yes`) reaches the file, byte for byte, on `exit`, `_exit`,
`_o__exit`, `_Exit`, `quick_exit` and a bare `ExitProcess` (all
`flushed=yes`), and not on `TerminateProcess` (`flushed=no`). The one
mechanism these share and `TerminateProcess` skips is the DLL process
detach, so the flush is ucrtbase's detach (inferred from the control
pair: the lines do not show where the flush happens). Ours suppressed the
detach flush after `_exit`, `_Exit`, `quick_exit`, `_c_exit` and an abort
without the report fault (`child-fl-uexit flushed=no` and its siblings
before this entry): a defect of the plain functions, fixed here by removing
the suppression. Inferred, not observed: `_c_exit` followed by
`ExitProcess`, an `abort` with `_CALL_REPORTFAULT` cleared (code 3) and a
`raise` of a signal at its default end in `ExitProcess` and flush at the
detach too; a fast fail does not reach the detach. `_o__Exit` and
`_o_quick_exit` do not exist (`missing _o__Exit`, `missing _o_quick_exit`)
and stay absent.

## Consequences

- `exports.def` gains a D891 block: `_o__set_abort_behavior =
  _set_abort_behavior`, `_o__endthread`, `_o__endthreadex` (was an alias of
  `_endthreadex`) and `_o__configthreadlocale`.
- D104's exit rule keeps the tables (`_exit`/`_Exit` run neither on-exit
  table; `quick_exit` runs only `at_quick_exit`) but no longer implies the
  buffers are lost: the detach flushes. Its thread rule gains the plain
  `_endthreadex` closing a `_beginthread` handle (D178 likewise).
- D210's "no-cleanup variants leave buffered bytes untouched": the
  `crt_closure__exit`, `crt_closure__Exit`, `crt_closure_quick_exit`
  (observed), `crt_closure_c_exit` and `crt_closure_abort` (inferred) cases
  now expect the 8 bytes at their observer's detach.
- D888's `_o__exit` "runs neither" holds for the `atexit` table; its
  "unsettled" items (`_set_abort_behavior`, `_endthread`) are settled
  here. D889's "the OS locale is process-wide" holds only without the OS
  per-thread mode. D890's "left absent" list is empty now.
- msvcrt is not touched: D121's no-flush-at-detach for msvcrt's `_exit`
  is msvcrt's own rule.

**Tests.** `tests/guest-progs/m11_os_twins.c` (case `m11_os_twins`, oracle =
no) checks the shared abort value both ways by queries only, the four abort
children's exit codes and handler markers, each `endthread-*` case's exit
code and handle, the three per-thread locale workers, the flush of
`_o__exit`, `_exit`, `_Exit`, `quick_exit` and `ExitProcess` children, and
the absence of `_o_signal`, `_o__Exit` and `_o_quick_exit`; each check names
its r2 line or says "inferred", and every setting is restored.
`tests/guest-progs/crt_closure_exit.c` expects the detach flush as above.

**Rules out.** An OS-state copy of the abort behaviour; a twin that closes
a thread handle; an OS locale that ignores the OS per-thread mode or
follows the application's; suppressing ucrtbase's detach flush for any exit
path.
