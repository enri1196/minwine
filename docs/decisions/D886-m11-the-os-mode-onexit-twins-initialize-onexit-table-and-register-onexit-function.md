# D886. M11: the OS-mode on-exit twins `_o__initialize_onexit_table` and `_o__register_onexit_function`

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** D888
- **Superseded by:** —

**Decision.** ucrtbase exports the two OS-mode on-exit twins it lacked.
`_o__initialize_onexit_table` is an `exports.def` alias of
`_initialize_onexit_table`. `_o__register_onexit_function` is its own
export: it and `_register_onexit_function` run one shared core, the plain
name on the application CRT state and the twin on the OS CRT state, chosen
at the adapter (D154). Both rows move from `later` to M11.

**Why.** Cyberpunk 2077 stops at start: one of its modules imports
`ucrtbase.dll!_o__initialize_onexit_table` statically, and the missing
import's thunk answers `STATUS_NOT_IMPLEMENTED`. The user asked for this
work on 2026-12-15 and confirmed the retargeting to M11, as D224 requires.
The slice adds exactly these two names; `_o__execute_onexit_table` exists
already (D678).

**Which twin is which kind (D154).** A twin has the plain function's ABI
and behaviour; only the CRT state it touches differs. A twin that touches no
CRT state may be an alias, as D678 made `_o__execute_onexit_table`.
- `_initialize_onexit_table` reads and writes only the caller's table. It
  sets no `errno` and allocates nothing, so its twin is an alias.
- `_register_onexit_function` grows the table when it is full, through
  ucrtbase's internal allocation. A failed allocation sets `ENOMEM` in the
  application `errno`. Microsoft's UCRT also grows the table through its
  CRT allocator, which sets `ENOMEM` on failure. The twin is therefore an
  adapter: `heap.rs` gains `alloc_in` and `realloc_in`, which take the
  `errno::State` of the failure, and `alloc` and `realloc` delegate to them
  with `State::App`, so the new-handler retry (`_set_new_mode`,
  `_callnewh`) is the same code for both states. The twin's growth sets
  `ENOMEM` in the OS `errno` and leaves the application `errno` alone.
- A NULL table is -1 from both, with no `errno` written, as before. Both
  take the same exit lock.

**What is observed and what is inferred.** No native run observes these
twins. The plain functions' contract is D210's. The OS `errno` slot for a
failed growth follows from D154's contract (only the state differs); it is
inferred, not observed on Windows, and no test drives the allocation
failure, which cannot be made to happen reliably. `api/status.txt` therefore
lists `_o__register_onexit_function` as `partial` and the alias as
`tested`.

**Tests.** The self-checking `crt_closure_tables` case (`oracle = no`) calls
the three twins on the same table format: initialization of an empty and
of a populated table, last-in first-out order including a function
registered while the table runs, a table registered through the twin and
run by the plain `_execute_onexit_table` and the reverse, forty entries that
grow the table past its first 32 slots, and -1 for a NULL table. The
application `errno` (`_errno`) and the OS `errno` (`_o__errno`) are seeded
with sentinels first and are unchanged after the successful calls and after
the NULL-table calls. `m9_crtproc`'s probe is not changed: its case embeds
native run r3's lines verbatim.

**Relation to D674.** D674 item 1 kept both names `later` and outside
Task 42. This entry schedules them in M11, which amends that item;
D674's body still reads as decided.

**Rules out.** Switching a global or per-thread mode around the plain call
to reach the OS state (D154), and an alias for `_o__register_onexit_function`.
