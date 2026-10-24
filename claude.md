# CLAUDE.md: working on minwine

minwine runs untrusted 64-bit Windows **console** programs on Linux x86-64
inside a sandbox, with the Windows API layer written in Rust.

**The security boundary is the gateway to the broker, enforced by the
kernel.** It is not the Win32 DLLs. Everything in the guest process is
compatibility code.

Read these before a non-trivial task:

| file | read it for |
|---|---|
| `docs/plan.md` | milestones M0 to M9, exit criteria, security invariants (§8) |
| `docs/decisions.md` | why things are the way they are (D1 onwards) |
| `docs/abi.md` | syscall numbers, gate ABI, fixed addresses, DLL bases |
| `docs/api-coverage.md` | how API work is planned and tracked |
| `api/STATUS.md` | what exists right now |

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
3. **Check the plan's constraints** for the area: §4 (gateway), §4.4
   (policy, virtual FS, environment) and §8 (invariants).
4. **When the plan doesn't answer something, stop and ask.** If the plan is
   ambiguous or wrong for the task, ask the user before inventing an
   architecture. Record each decision taken as a new `Dn` entry in
   `docs/decisions.md`, and update `docs/plan.md` if it changes.

## Where code goes

| You are adding... | Put it in | Notes |
|---|---|---|
| a new NT call | `crates/nt-types` (number, class, argc) → `crates/nt-abi` (decode/copy-out; `local.rs` for `Local` calls) → `crates/broker` (handler) → `guest-dlls/ntdll` (`stubs.rs`, plus a `Zw* = Nt*` alias line in `exports.def`) | `Broker` class unless it must change the guest address space or threads (`Local`, handled in `crates/runtime`: `local.rs`, `modules.rs`). |
| an `Rtl*` function | the logic in `crates/rtl` (no_std, host-tested), the export in `guest-dlls/ntdll` | Raw guest memory only through ntdll's `ptr.rs`. Read UTF-16 through iterators: guest buffers may be unaligned. |
| a Win32 function | `guest-dlls/kernelbase` (the implementation) + a forwarder line in `guest-dlls/kernel32/exports.def` | Implement over our ntdll exports; never call the host. |
| a CRT function | `guest-dlls/ucrtbase` / `vcruntime140` (M8) | Reached via `api-ms-win-crt-*` (see `api/apiset.txt`). |
| PE parsing/validation | `crates/pe` | Every malformed input gets an explicit `PeError`. |
| loader logic | `crates/loader` | Runs in the guest process. Gets image bytes only through broker file requests. Reads no files; the API set schema is compiled in (D21). |
| fuzz targets | `fuzz/` | Separate workspace on a pinned nightly (D23). Run from inside `fuzz/`. |
| raw syscalls, mmap, asm, signals | `crates/sys` | The **only** host crate allowed `unsafe`. |
| automation or checks | `xtask/` | Plain line-based data formats, no new deps (D10). |

## Invariants: never break these

1. **The broker trusts nothing from the guest.** It validates lengths,
   alignment, handle types and granted access. `CallCtx` comes from the
   channel, never from guest data.
2. **Only `RawCall` crosses the gateway.** Decode (copy-in) happens once,
   in `nt-abi`. Handlers see owned data plus `GuestPtr` output addresses,
   never re-read guest memory and never hold guest pointers across calls.
3. **No W+X memory, ever.** Images with W+X sections are rejected, and so
   are `PAGE_EXECUTE_READWRITE` requests.
4. **Handles are opaque integers**, never host fds.
5. **Everything is bounded:** request sizes, handles, threads, files.
6. **`unsafe` placement:**
   - host side: only in `crates/sys`, every block with `// SAFETY:` and one
     unsafe op per block;
   - guest DLLs: only in `ptr.rs` / `imports.rs` (and `rt.rs` /
     `intrinsics.rs` in guest-common). `#[unsafe(no_mangle)]` is allowed
     anywhere.
7. **Fail closed.** An unknown syscall returns `STATUS_NOT_IMPLEMENTED`. A
   missing static import gets a terminating thunk. `GetProcAddress`
   returns NULL. Never return fake success.
8. **The broker parses nothing guest-supplied** beyond `RawCall` decoding.
   In particular it never parses PE images.
9. **Host files are opened only via `openat2(root_fd, ..., RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS)`.**
   Never build host paths by string concatenation. Policy checks run on the
   normalized request, never on raw guest strings.
10. **A broker panic terminates the guest.** Guest code never resumes after
    a panic, and unwinding never crosses into guest frames.

## Hard rules

- **No Wine code, DLLs, `.spec` files or Wine-derived data (D1).** Wine is
  only the test oracle. Wine and ReactOS sources may be *read* for behaviour,
  never copied.
- **Don't renumber or reuse syscall numbers** in `nt-types`. Append new
  ones. Changes to the guest ABI go in `docs/abi.md`.
- **Don't add dependencies** without a `docs/decisions.md` entry. The host
  deliberately depends only on `goblin`.
- **Never hand-edit generated files:** `api/reference/*.tsv` and
  `api/apiset.txt` (use `cargo xtask api-ref`), `api/STATUS.md` (use
  `cargo xtask api-status --write`), and `crates/loader/src/apiset_table.rs`
  (use `cargo xtask apiset-table`).
- **Keep to the requested scope:** no unrelated refactors, renames or
  reformatting of untouched code.
- **No GUI, installers, child processes, 32-bit, overlapped I/O or APCs**
  (plan §1 non-goals). Return `STATUS_NOT_IMPLEMENTED` or
  `STATUS_NOT_SUPPORTED` instead.
- **Don't commit or push** unless the user asks.

## Definition of done for a change

- Tests are added:
  - every broker handler gets unit tests against `guest_mem::VecMemory`,
    including **malicious-argument** cases: null, huge length, buffer past
    the mapping, wrapping address, bad/stale/pseudo handle, wrong object
    type, and wrong argc;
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
  the lint, unsafe and broker-dependency checks, `api-status --strict`
  (every core-tier function needs a target), and the STATUS.md and API set
  table freshness checks.
- Changes to `crates/pe` also survive the fuzzer: `cd fuzz && cargo fuzz
  run --debug-assertions pe_parse -- -max_total_time=600`.
- Guest DLL changes also pass: `cargo xtask guest-dlls && cargo xtask
  check-guest-binaries`. These require llvm-mingw.
- New decisions are logged in `docs/decisions.md`.

## Commands

```sh
cargo xtask ci                         # everything CI runs for the host workspace
cargo test -p <crate>                  # one crate
cargo xtask api-status [--check|--write|--strict]
cargo xtask apiset-table [--check]     # api/apiset.txt -> crates/loader/src/apiset_table.rs
cargo xtask guest-dlls [--release]     # needs llvm-mingw on PATH (x86_64-w64-mingw32-clang, -dlltool)
cargo xtask check-guest-binaries       # ntdll imports nothing; exports == exports.def
cargo xtask check-guest-unsafe
cargo xtask guest-progs                # tests/guest-progs/*.c, *.cpp (and *.def import libs); headers `// level:`, `// output: dll`, `// link:`, `// cflags:`
cargo xtask oracle <case>              # record golden output under Wine (through the launcher, D41)
cargo xtask conformance [--gateway inproc|ring|both] [case...]   # run cases (`since` <= done milestone), diff with goldens; both gateways by default
cargo xtask bench                      # ns per broker call under each gateway (needs guest-dlls, guest-progs)
cargo run -p cli -- run --unsandboxed [--gateway=inproc] <exe>   # DLLs from the exe's directory, then target/guest/system32; ring by default
cd fuzz && cargo fuzz run --debug-assertions nt_decode -- -max_total_time=600   # the RawCall decoders
cargo run -p cli -- inspect <image>
```

## Known pitfalls

- **rustc exports every `#[no_mangle]` item of every crate in a cdylib.**
  Runtime symbols that must not be exported (`memcpy`, personality, entry
  point) live in `global_asm!` in `guest-common/src/intrinsics.rs` (D11).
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
- **API set lookup is not a glob.** `api/apiset.txt` is a real 10.0.19045
  schema dump. Match names the Windows way: drop the last `-N` and compare
  the rest. Honour the `importer=host` exceptions (`docs/abi.md`, D18).
- **The Windows-gnu target always links `-lgcc_eh -lgcc`.** llvm-mingw has
  no libgcc, so `guest-build` supplies empty archives (D16). An undefined
  symbol from them means a real libgcc dependency crept in: fix the code
  rather than linking a real libgcc.
- **Wine is not Windows.** When the oracle and documented Windows
  behaviour disagree, follow Windows and record the difference in
  `docs/decisions.md`. Keep such cases out of goldens; functions Wine
  lacks go in an `oracle = no` self-checking case (D49).
- **The runtime has no stderr under the ring gateway (M5).** It runs in
  the guest child, whose fds 0 to 2 are `/dev/null`. Report through
  `Runtime::log` (`MinwineLog`, printed as `minwine[guest]: ...`), or the
  ring's exit record for fatal errors; never `eprintln!` in `runtime`
  (D66, D67).
- **Guest programs print, they don't compute addresses.** Goldens must not
  contain addresses, pids, host paths or Wine's own environment variables
  (`SystemRoot` differs, D41). Print comparisons ("matches: yes") instead.