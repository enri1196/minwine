# CLAUDE.md: working on minwine

minwine is a fast, modern runtime for 64-bit Windows programs and games on
Linux x86-64, with the Windows API layer written in Rust. Compatibility,
performance and breadth come first, in that order.

**minwine is not a sandbox (D89).** Programs run with the user's
privileges, as under Wine. There is no security boundary anywhere: the
nt-layer crate owns NT semantics; M8a removed the ring/child-process split. Never keep, add or shape code to preserve isolation.

## MANDATORY: codegraph for all code, every agent, every task

This rule is not optional and applies to the main session, every subagent
and every other session working in this repository. The user enforces it.

1. **Use the whole codegraph toolset, not only `codegraph_explore`.** Each
   question has its tool (table in "Exploring code" below):
   `codegraph_search` to find a symbol, `codegraph_node` for one symbol,
   `codegraph_callers` / `codegraph_callees` for call relationships,
   `codegraph_impact` before every edit, `codegraph_files` to list code,
   `codegraph_status` to check the index, `codegraph_explore` to survey an
   area or read several symbols at once. Using `codegraph_explore` for a
   job a narrower tool does is a violation.
2. **If a codegraph tool is deferred, load it first** with ToolSearch:
   `select:mcp__codegraph__codegraph_search,mcp__codegraph__codegraph_node,mcp__codegraph__codegraph_callers,mcp__codegraph__codegraph_callees,mcp__codegraph__codegraph_impact,mcp__codegraph__codegraph_files,mcp__codegraph__codegraph_status`.
3. **`grep`, `rg`, `find`, `cat`, `head`, `tail`, `sed`, `awk` and the Read
   tool are forbidden on code files** (`.rs`, `.c`, `.h`, `.cpp`, `.S`,
   `.asm`, `build.rs`), with exactly three exceptions, each named in your
   report:
   - the exact lines you are about to Edit, after codegraph located them;
   - files listed in codegraph's staleness banner;
   - calls through struct fields that codegraph does not resolve.
   Shell tools stay allowed on non-code files: docs, `.txt`, `.tsv`, `.def`,
   `.toml`, YAML, logs, perf and bench output.
4. **`codegraph_impact` before every edit** of a function, type or constant,
   with the callers it found listed in the report or commit message.
5. **Every report lists the codegraph tools used and for what.** A report
   without that list is incomplete.
6. **Every brief to a subagent or another session copies this section**
   (or points at it by name and requires it).

Read these before a non-trivial task:

| file | read it for |
|---|---|
| `docs/plan.md` | milestones M0 to M11, the target set (§5.2), benchmarks (§6), invariants (§8) |
| `docs/m9-implementation-tasks.md` | the M9 execution plan: task register, claims and status, while M9 is open |
| `docs/m9-api-scope.tsv` | M9 ownership ledger: every tracked export's owner task (regenerate with `docs/m9-ledger.awk`) |
| `docs/decisions/README.md` | the decision index: why things are the way they are, and which decisions still apply ("Decisions" below) |
| `docs/abi.md` | syscall numbers, gate ABI, fixed addresses, DLL bases |
| `docs/api-coverage.md` | how API work is planned and tracked |
| `api/STATUS.md` | what exists right now |
| `tests/bench/README.md` | benchmark runs, their layout, publishing to `bench-results` |

## Starting a task

1. **Place it in a milestone.** Find the milestone in `docs/plan.md` §5
   and check its exit criterion. Prefer finishing the current milestone over
   starting later ones. If the task belongs to a later milestone, say so
   before doing it.
2. **For API work, start from the coverage data, not from memory:**
   ```sh
   cargo xtask api-status --list kernel32.dll --target M6 --status missing
   cargo xtask api-status --corpus tests/corpus/bin      # what real programs need first
   ```
3. **Check the plan's constraints** for the area: §4 (NT dispatch), §4.4
   (namespace, environment) and §8 (invariants). Text in M0 to M7 or in
   D1 to D88 that assumes the sandbox is superseded by D89.
4. **Measure performance work.** An optimization needs a before/after
   number from `cargo xtask bench`; a "faster than Wine" claim needs the
   Wine/Proton comparison (§6).
5. **When the plan doesn't answer something, stop and ask.** If the plan is
   ambiguous or wrong for the task, ask the user before inventing an
   architecture. Record each decision taken as a new entry in
   `docs/decisions/` (see "Decisions"), and update `docs/plan.md` if it changes.

## Observing Windows and native runs

When Windows' behaviour is not documented exactly, observe it rather than
guess.

- **Probe first.** Write an observation-only guest program in
  `tests/guest-progs/` that prints named result lines. It prints no addresses,
  pids or host paths ("Known pitfalls"). Implement what it shows, and record
  each rule taken from it in a decision.
- **Native runs** go through the manual (`workflow_dispatch`) workflows in
  `.github/workflows/`.
  - Each workflow's header comment says what it builds, which inputs it takes
    and what it returns.
  - They build the pushed ref, so the commits must be pushed first.
  - Each run needs the user's yes.
  - Use `gh workflow run`, `gh run watch` and `gh run download`.
- **Filing evidence.** Commit a run's output unedited under
  `docs/<area>-evidence/`, named after the run. A failed run keeps its number.
- **Conformance cases.** A case that checks itself against native evidence
  (`oracle = no`) names that evidence in its `case.txt`, and its header comment
  cites the decisions and the run ids. Copy the layout of the newest similar
  case rather than inventing one.
- **After a change visible to programs,** update the user-facing docs too:
  - a `docs/abi.md` section for any guest ABI change (a new NT call, a
    bootstrap field, a fixed address, a new DLL and its base);
  - the "Implemented" list in `docs/status.md`: every feature, game fix
    and decision reference goes here;
  - the root `README.md` only for a new user-facing command or option (one
    sentence, or a row in its options table). The README stays lean: never
    add per-feature, per-game or per-decision paragraphs to it; it links to
    `docs/status.md` for what works.

## Performance work

- **Benchmarks.** Runs land in `target/bench/<commit>[-dirty]/<host>/<run>/`
  (`tests/bench/README.md`). To publish a clean run, run
  `cargo xtask bench-publish <run dir>` and then `git push origin bench-results`,
  only when the user asks.
- **Measure before and after with `cargo xtask bench --engines minwine --samples 25 <workload>`.**
  Interleave the old and new builds rather than running all of one and then
  all of the other.
  - `critical-section-contention` and other lock workloads move by up to ±10%
    with any change to ntdll, through code layout alone (D324). Compare them
    only in interleaved runs.
  - Record rejected experiments, with their numbers, in the decision.
- **Profiling:**
  - `perf record -e cycles:u` gives a flat profile. It needs perf event access,
    which a sandboxed shell may lack.
  - For call stacks, build with frame pointers and record with
    `--call-graph fp --user-callchain`:
    `RUSTFLAGS="-C force-frame-pointers=yes" cargo build --release -p cli --target-dir target/prof-fp`.
  - Guest DLLs sit at the bases listed in `docs/abi.md` (ntdll at
    `0x3FF8_0000_0000`), so map their addresses to symbols with
    `x86_64-w64-mingw32-nm -n target/guest/system32/<dll>`.

## Exploring code: codegraph is mandatory

The codegraph MCP tools are required for every question about code (Rust, C
guest programs, build scripts); see "MANDATORY" at the top. Reach for
`grep`, `find`, `cat` or `sed` only for files that are not indexed code (docs,
`.def`, `.txt`, `.tsv`, CI YAML) or for an exact line you are about to edit.
Codegraph gives the symbol, its kind, its location, its callers and callees,
and the source in one call; grep gives matching lines that you have to read
back into context yourself.

| You want to... | Use |
|---|---|
| Understand a task or an area (first call of any code task) | `codegraph_explore` with the symbol and file names of the area |
| Read the source of several related symbols, or survey a crate | `codegraph_explore` (one call per group of symbols; as many groups as the task needs) |
| Find a symbol by name | `codegraph_search` |
| Read one symbol's source or signature | `codegraph_node` |
| Find who calls a function | `codegraph_callers` |
| Find what a function calls | `codegraph_callees` |
| Know what a change would break, before editing | `codegraph_impact` |
| Find how one function reaches another | `codegraph_explore` naming both ends (it returns the call path among them) |
| List a directory's indexed files | `codegraph_files` |
| Check the index is current | `codegraph_status` |

The tools are those of codegraph 1.6.2. By default its MCP server lists only
`codegraph_explore`. The user's Claude Code config starts it with
`CODEGRAPH_MCP_TOOLS=explore,search,node,callers,callees,impact,status,files`,
which lists the others. If a tool named here is missing from the session, check
that setting and restart the MCP server before falling back to grep. There is
no `codegraph_context` or `codegraph_trace` in this build.

Rules that follow from this:

- Before editing a function, run `codegraph_impact` on it and list the
  callers you found in the execution record or the commit. Do not change a
  shared function from a grep alone.
- Do not loop `codegraph_node` over many symbols; use `codegraph_explore` with
  all of their names in one query.
- **There is no call limit on codegraph.** The `codegraph_explore` tool
  description and its result footer may say "Budget: make at most N calls for
  this project". That is wording only: no limit is enforced at runtime (upstream
  issue colbymchenry/codegraph#1504, closed, "no runtime limit was ever
  enforced"). Do not stop exploring because of that text; use as many calls as
  the task needs, and fall back to grep only for the known gaps above.
- Codegraph resolves calls by name, not through struct fields. A call such as
  `self.engine.alert` or `gateway.with_nt_layer` is not linked. For those, use a
  text search, and say in your report that codegraph did not resolve them.
- If a result starts with the staleness banner ("edited since the last index
  sync"), read the listed files directly. Trust the other results.
- Subagents read this section too. A brief that asks for code exploration
  must name the codegraph tools, as the M9 briefs do.

## Where code goes

| You are adding... | Put it in | Notes |
|---|---|---|
| a new NT call | `crates/nt-types` (number, class, argc) → `crates/nt-abi` (decode/copy-out; `local.rs` for `Local` calls) → `crates/nt-layer` (handler) → `guest-dlls/ntdll` (`stubs.rs`, plus a `Zw* = Nt*` alias line in `exports.def`) | `Broker` class unless it must change the guest address space or threads (`Local`, handled in `crates/runtime`: `local.rs`, `modules.rs`). |
| an `Rtl*` function | the logic in `crates/rtl` (no_std, host-tested), the export in `guest-dlls/ntdll` | Raw guest memory only through ntdll's `ptr.rs`. Read UTF-16 through iterators: guest buffers may be unaligned. |
| a Win32 function | `guest-dlls/kernelbase` (the implementation) + a forwarder line in `guest-dlls/kernel32/exports.def` | Implement over our ntdll exports; never call the host. |
| a CRT function | `guest-dlls/ucrtbase` / `vcruntime140` (M8) | Reached via `api-ms-win-crt-*` (see `api/apiset.txt`). |
| registry storage (hive files, journal, commits, seeds) | `crates/registry` | Safe Rust over `sys` locks and the shared map; no NT semantics (D304, `docs/registry.md`). NT key objects go in `crates/nt-layer` (Task 19). |
| PE parsing/validation | `crates/pe` | Every malformed input gets an explicit `PeError`. |
| loader logic | `crates/loader` | Gets image bytes through NT file requests. Reads no files itself; the API set schema is compiled in (D21). |
| fuzz targets | `fuzz/` | Separate workspace on a pinned nightly (D23). Run from inside `fuzz/`. |
| raw syscalls, mmap, asm, signals | `crates/sys` | Host `unsafe` lives here; `guest-mem::DirectMemory` delegates safely (D92). |
| host capability classification, doctor report | `crates/platform` | Safe Rust only; calls `sys` probes, no runtime, NT or guest crates (`cargo xtask check-platform-deps`). Probes never change the host (D226). |
| automation or checks | `xtask/` | Plain line-based data formats, no new deps (D10); only the pins in `xtask/deps.toml` are TOML (D1083). |

## Invariants: never break these

1. **Windows semantics for bad arguments.** Handlers validate lengths,
   alignment, handle types and access masks and return the NTSTATUS Windows
   returns. This is correctness, not containment.
2. **A bad guest pointer is an exception or an error status, never a host
   crash.** Handlers go through `GuestMemory`.
3. **Handles are integers into the handle table**, never host fds.
4. **`unsafe` placement:**
   - host side: only in `crates/sys` (D92 needs no lint exception), every
     block with `// SAFETY:` and one unsafe op per block;
   - guest DLLs: only in `ptr.rs` / `imports.rs` (and `rt.rs` /
     `intrinsics.rs` in `guest-dlls/guest-common`). `#[unsafe(no_mangle)]` is allowed
     anywhere.
5. **Fail visibly.** An unknown syscall returns `STATUS_NOT_IMPLEMENTED`. A
   missing static import gets a logging thunk. `GetProcAddress` returns
   NULL. A success stub is allowed only when a target program needs it,
   recorded as `stub` with a reason in `api/status.txt`. Never silent fake
   success.
6. **A host panic terminates the process.** Guest code never resumes after
   a panic, and unwinding never crosses into guest frames.

## Hard rules

- **No Wine code, DLLs, `.spec` files or Wine-derived data (D1).** Wine is
  only the test oracle. Wine and ReactOS sources may be *read* for behaviour,
  never copied.
- **Don't renumber or reuse syscall numbers** in `nt-types`. Append new
  ones. Changes to the guest ABI go in `docs/abi.md`.
- **Don't add dependencies** without a `docs/decisions/` entry. Reused
  components (DXVK, vkd3d-proton, FAudio, SDL3) are pinned, permissively
  licensed or LGPL used unmodified, and get one entry each (D89).
- **Never hand-edit generated files:** `api/reference/*.tsv` and
  `api/apiset.txt` (use `cargo xtask api-ref`), `api/STATUS.md` (use
  `cargo xtask api-status --write`), `crates/loader/src/apiset_table.rs`
  (use `cargo xtask apiset-table`), `crates/keyboard/src/tables.rs` (use
  `cargo xtask keyboard-tables`, D407) and
  `crates/sys/data/gamecontrollerdb-linux.txt` (use `cargo xtask gamepad-db`,
  D455), `crates/win32-messages/src/table.rs` (use `cargo xtask message-table`,
  D1115), `crates/rtl/src/unicode_data.rs` (use `cargo xtask unicode-tables`,
  D1116), `docs/m9-cng-matrix.tsv` (use the command on its line 3, D574) and
  the `MATRIX` rows of `tests/guest-progs/m9_bcrypt_object.c` (use the awk
  line above them, D576; `cargo test -p cng` checks both), and the `R4` rows
  of `tests/guest-progs/m9_bcrypt_hash.c` (use the awk line above them, D592;
  `cargo test -p cng` checks them against the filed run).
- **Keep to the requested scope:** no unrelated refactors, renames or
  reformatting of untouched code.
- **Non-goals are plan §1's:** 32-bit guests, .NET, kernel anti-cheat,
  and security isolation. GUI, GPU, child processes, overlapped I/O, APCs
  and RWX memory are in scope, scheduled in §5.
- **Don't commit or push** unless the user asks.

## Definition of done for a change

- Tests are added:
  - every NT layer handler gets unit tests against `guest_mem::VecMemory`,
    including bad-argument cases (null, huge length, buffer past the
    mapping, bad/stale/pseudo handle, wrong object type) with the status
    Windows returns;
  - behaviour visible to programs gets a guest program in
    `tests/guest-progs/` plus a conformance case in `tests/conformance/`,
    with golden output from `cargo xtask oracle` (never hand-written).
- API bookkeeping is updated:
  - each new export is listed in its DLL's `exports.def`;
  - each has a line in `api/status.txt`. Use `tested` only with `tests=`,
    and never claim a status higher than the tests show;
  - `api/scope.txt` is adjusted if the target milestone is wrong;
  - `cargo xtask api-status --write` has been run.
- `cargo xtask ci` passes. It runs fmt, clippy `-D warnings`, the tests,
  the lint and unsafe checks, `api-status --strict`
  (every core-tier function needs a target), and the STATUS.md and API set
  table freshness checks.
  - **Run it once per task, at the end, before the task is closed.** Never
    run it during a task's slices. A slice runs only the targeted checks
    for what it touched: clippy, fmt, `check-lints`, the affected crates'
    tests, the guest DLL and binary checks, `api-status --check`,
    `decisions --check` and the relevant `m9-check` profile. The user asked
    for this on 2026-11-28.
- Changes to `crates/pe` also survive the fuzzer: `cd fuzz && cargo fuzz
  run --debug-assertions pe_parse -- -max_total_time=600`.
- Guest DLL changes also pass: `cargo xtask guest-dlls && cargo xtask
  check-guest-binaries`. These require llvm-mingw.
- New decisions are logged in `docs/decisions/` and `cargo xtask decisions --check` passes ("Decisions").

## Decisions

Decisions live in `docs/decisions/`, one file per decision. The index in
`docs/decisions/README.md` is generated: never edit it by hand. Run
`cargo xtask decisions --index` to regenerate it and `cargo xtask decisions
--check` to validate every header and the index.

### When to record one

Record a choice that changes how code is built or behaves, a dependency, a
scope or milestone boundary, a host requirement, or a difference between Windows
and Wine. Record it before implementing when you can. Do not record routine fixes,
test additions, formatting, or facts that the code already shows.

### Adding a decision

1. Take the next number: the highest `D` in the index, plus one. Never reuse or
   renumber a number.
2. Create `docs/decisions/D<n>-<short-title>.md`: lowercase words joined with
   hyphens, no punctuation. The file name starts with `D<n>-`.
3. The first line is `# D<n>. <Title>`. Then these header fields, in this order,
   with these exact names:

   ```
   - **Status:** active
   - **Recorded:** 2026-11-08
   - **Milestone:** M9
   - **Amended by:** —
   - **Superseded by:** —
   ```

   Use `—` (an em dash) for an empty value. `Milestone` is `M0` to `M11`, with
   the letter if there is one (`M8b`), or `—`.
4. The body states the decision in its first paragraph. Then give the context,
   the consequences, and what the decision rules out, in whatever order reads
   best. If the user made the call, say so with the date. Put raw evidence
   (commands, exit codes, log paths, hashes) in the matching
   `docs/<area>-evidence/` folder or the task record, and link to it from the
   entry rather than pasting output.
5. Run `cargo xtask decisions --index`, then `cargo xtask decisions --check`.

### Changing or overriding a decision

- **Never edit the body** of an existing entry, even to correct it. The file
  must read as it was decided, and a change of mind is a new entry.
- Write the new entry, with its own number, and say which decision it replaces
  and why.
- Then change only the header of each older entry it touches:
  - **Partly replaced:** add the new number to `Amended by`, separated by
    commas. The entry stays `active`, and its body still describes what was
    decided at the time.
  - **Fully replaced:** set `Status:` to `superseded`, set `Superseded by:` to
    the new number, and move the file to `docs/decisions/archive/` with
    `git mv`.
- Every number named in `Amended by` or `Superseded by` must exist. `--check`
  enforces it.
- A fact in a task record is not a decision. It does not change any status:
  cite the decision number instead.

### Reporting decisions

- In a task record or in a final message, cite each decision as `D<n>` with its
  file path once: "recorded as D233 (`docs/decisions/D233-….md`)".
- List every decision you recorded in the report, with its number.
- A decision you only proposed is not recorded. Say "proposed, not recorded"
  until it is in the folder. Say "decided" only for entries that exist.

### Relying on a decision

Read the index first, then the entry. Check `Status` and `Amended by` before
you rely on an entry. If it is amended, read the amending entries too. A
superseded entry is history: use it to understand why, not as the current rule.

## Commands

```sh
cargo xtask ci                         # everything CI runs for the host workspace; once per task, at close-out only
cargo test -p <crate>                  # one crate
cargo xtask api-status [--check|--write|--strict]
cargo xtask apiset-table [--check]     # api/apiset.txt -> crates/loader/src/apiset_table.rs
cargo xtask keyboard-tables [--check]  # native run r2 of m9_keyboard_probe -> crates/keyboard/src/tables.rs (D407)
cargo xtask gamepad-db [--check]       # pinned SDL_GameControllerDB -> crates/sys/data/gamecontrollerdb-linux.txt (D455)
cargo xtask message-table [--check]    # pinned Microsoft documentation pages -> crates/win32-messages/src/table.rs (D1115)
cargo xtask unicode-tables [--check]   # unicode-normalization and RFC 3454 -> crates/rtl/src/unicode_data.rs (D1116)
cargo xtask guest-dlls [--release]     # needs llvm-mingw on PATH (x86_64-w64-mingw32-clang, -dlltool)
cargo xtask check-guest-binaries       # ntdll imports nothing; exports == exports.def; 32-bit imports push what their exports pop (D1143)
cargo xtask check-guest-unsafe
cargo xtask guest-progs                # tests/guest-progs/*.c, *.cpp (and *.def import libs); headers `// level:`, `// output: dll`, `// link:`, `// cflags:`
cargo xtask oracle <case>              # record golden output under Wine (through the launcher, D41)
cargo xtask conformance [--repeat N] [case...]   # default runtime; compare cases with goldens
cargo xtask window-cases [--windows own|sdl] [case...]   # every case that needs a window, under minwine's own windows and SDL's, on a headless sway of its own
cargo xtask bench [--engines minwine,wine,proton] [--proton PATH] [--samples N] [workload...]   # sampled comparison and report (D99)
cargo xtask bench --check              # validate the M8a common-workload manifest
cargo xtask bench --smoke              # common Windows protocol smoke under minwine, not a comparison
cargo xtask idle-window [--seconds N] [--samples N]   # wakeups and CPU time of an idle program, on a headless sway of its own
cargo xtask input-delay [--samples N]  # from a key, button or mouse motion to the program's message, on a headless sway of its own
cargo xtask scripted-desktop [--repeat N]   # types, clicks, opens menus and copies in a guest window, and checks what the program got
cargo xtask wayland-globals [--socket PATH]   # the protocols a compositor offers, and those minwine misses
cargo xtask bench-engines              # download and verify the pinned GE-Proton (D101)
cargo xtask bench-publish [RUN_DIR]    # commit a clean run to the bench-results branch (no push)
cargo run -p cli -- run <exe>           # sole in-process path; persistent prefix, DLLs from app directory, then the DLL set beside the binary, then prefix System32 (D1084)
cd fuzz && cargo fuzz run --debug-assertions nt_decode -- -max_total_time=600   # the RawCall decoders
cargo run -p cli -- inspect <image>
cargo run -p cli -- doctor [--json] [--probe-display] [--probe-audio]   # host capability report (D226)
cargo xtask fetch-tools                # download and hash-verify the pins of xtask/deps.toml, Mesa included (docs/dependencies.md)
cargo xtask mesa-stage                 # Mesa's opengl32.dll and libgallium_wgl.dll, hash-checked, into target/guest/system32 (D1087)
cargo xtask m9-host-check [--probe-display] [--probe-audio]   # doctor JSON into target/m9/task-02/
cargo xtask m9-check --profile <name> [case...]   # one M9 host profile; results.json/environment.json in target/m9/task-05/check/ (D241)
cargo xtask targets [--check]          # validate/list tests/targets/manifest.txt (plan §5.2)
cargo xtask check-platform-deps        # platform reaches no runtime, NT or guest crate
cargo xtask check-lints                # only sys may omit the forbid(unsafe_code) lint
cargo xtask check-nt-layer-deps        # nt-layer's dependency closure must not reach loader, pe or goblin
cargo xtask sdl-build                  # build the pinned SDL3 3.4.20 (docs/dependencies.md §5)
cargo xtask faudio-check               # the FAudio in xaudio2_9.dll is the pinned one, unmodified (D1601); guest-dlls builds it
cargo xtask decisions [--check|--index] # validate docs/decisions/ and regenerate its index ("Decisions")
```

## Known pitfalls

- **rustc exports every `#[no_mangle]` item of every crate in a cdylib.**
  Runtime symbols that must not be exported (`memcpy`, personality, entry
  point) live in `global_asm!` in `guest-dlls/guest-common/src/intrinsics.rs` (D11).
  `check-guest-binaries` fails if a DLL's exports differ from its
  `exports.def`.
- **Forwarders** are `Name = dll.Func` lines in `exports.def`. guest-build
  turns them into `.drectve` directives (D12). Don't pass extra `.def`
  files to the linker.
- **Guest crates are `no_std` with their own panic handler**, so they set
  `test = false`. Put testable logic in host crates (or `guest-build`).
  Type-check them on the host with `cargo clippy --manifest-path
  guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu`.
- **Win64 ABI:** RDI, RSI and XMM6 to XMM15 are callee-saved, and `ULONG`
  arguments arrive in 64-bit registers with undefined upper halves
  (truncate them). `NTSTATUS` is 32 bits.
- **`.def` directives are case-sensitive** (`HeapSize` is an export,
  `HEAPSIZE` a directive). `a == b` means the DLL exports `b`.
- **API set lookup is not a glob.** `api/apiset.txt` is a real 10.0.26100
  schema dump (a Windows 11 client's in-memory schema, D603). Match names the Windows way: drop the last `-N` and compare
  the rest. Honour the `importer=host` exceptions (`docs/abi.md`, D18).
- **The Windows-gnu target always links `-lgcc_eh -lgcc`.** llvm-mingw has
  no libgcc, so `guest-build` supplies empty archives (D16). An undefined
  symbol from them means a real libgcc dependency crept in: fix the code
  rather than linking a real libgcc.
- **Wine is not Windows.** When the oracle and documented Windows
  behaviour disagree, follow Windows and record the difference in
  `docs/decisions/`. Keep such cases out of goldens; functions Wine
  lacks go in an `oracle = no` self-checking case (D49).
- **Use the runtime diagnostic path.** Report through `Runtime::log`
  (`MinwineLog`); never `eprintln!` in `runtime` (D66, D95).
- **Guest programs print, they don't compute addresses.** Goldens must not
  contain addresses, pids, host paths or Wine's own environment variables
  (`SystemRoot` differs, D41). Print comparisons ("matches: yes") instead.
