# minwine

A fast, modern runtime for 64-bit Windows programs and games on Linux
x86-64, with the Windows API layer written in Rust. It is not Wine and uses
no Wine code. Programs run through our own loader and real PE DLLs, in a
single process with in-process NT dispatch (from M8a), and graphics and
audio reuse DXVK, vkd3d-proton, FAudio and SDL3.

minwine is **not a sandbox**: a program runs with your user's privileges and
can reach anything you can, as under Wine (D89). If you need isolation, run
minwine inside a container or as a separate user.

"Faster" and "more complete" are measured: every performance claim comes from
benchmarks against pinned Wine and Proton builds, and completeness is the pass
count over a declared target set of programs and games (plan §5.2, §6).

> **Status: M0 to M8a done; M8b (the C runtime) next.** The runtime now runs in one
> process with guarded direct memory, typed startup, full-status reporting and
> no ring transport. Persistent C:/Z: prefixes, RWX memory and W+X images
> (D98), the sampled minwine/Wine/Proton benchmark runner (D99) and API
> targets up to M11 (D100) are implemented. Wine is pinned to 11.20 and
> Proton to GE-Proton11-7, and results go to the `bench-results` branch
> (D101). Programs and games for the
> target set are chosen once minwine can run them (D99). CRT work belongs to
> M8b.

- Plan: [`docs/plan.md`](docs/plan.md)
- Decisions: [`docs/decisions.md`](docs/decisions.md)
- Guest ABI: [`docs/abi.md`](docs/abi.md)
- API coverage: [`docs/api-coverage.md`](docs/api-coverage.md) and [`api/STATUS.md`](api/STATUS.md)

## Requirements

- Linux x86-64, kernel 5.11 or newer.
- Rust via rustup. `rust-toolchain.toml` pins 1.97.0 and the
  `x86_64-pc-windows-gnu` target.
- To build the guest DLLs and test programs: [llvm-mingw](https://github.com/mstorsjo/llvm-mingw)
  (pinned version in `docs/decisions.md`) with its `bin/` on `PATH`.
- To record golden outputs: Wine (oracle only; CI never needs it).
- For benchmarks (from M8): pinned Wine and Proton builds.
- For graphics (from M10): a Vulkan 1.3 driver.

## Quick start

```sh
cargo xtask ci                      # fmt, clippy, tests, lint + unsafe checks, API coverage --strict
cargo xtask api-status              # coverage summary against every known Windows API

cargo xtask guest-dlls              # build our ntdll/kernelbase/kernel32 into target/guest/system32
cargo xtask check-guest-binaries    # imports/exports of the built DLLs
cargo xtask guest-progs             # build tests/guest-progs/*.c
cargo xtask oracle hello            # record golden output under Wine

cargo run -p cli -- inspect target/guest-progs/hello.exe
cargo run -p cli -- run target/guest-progs/hello.exe
```

`cargo xtask help` lists every command.

`minwine run app.exe [args...]` is the sole run path. The retired
`--gateway`, `--unsandboxed` and `__guest` interfaces are rejected. Optional
`--status-fd N` reports the full terminal NTSTATUS on an inherited writable
nonblocking pipe (see the ABI). Normal runs add no stdout/stderr output.
The persistent prefix defaults to `$HOME/.local/share/minwine/prefix`;
select another with `--prefix DIR`. `C:\` maps to its `drive_c`, `Z:\` to
the host root. The executable's real directory is the initial guest current
directory. Host symlinks work normally, including outside the prefix.

Missing built DLLs are copied atomically into `C:\Windows\System32`.
Existing DLL names are retained, so rebuilds do not update installed copies.
Use `--system32 DIR` to select development DLLs explicitly. `--work-dir DIR`
keeps its C:\work mapping and selects that as the initial directory;
`--keep` is a deprecated no-op because prefixes always persist. Guest
environment defaults follow the prefix; `--env K=V` still overrides them.
In-process sharing checks recognize C:/Z:/symlink aliases. Separate minwine
processes do not yet coordinate sharing or byte-range locks (D97).

`cargo xtask bench` samples the common Windows workloads (startup, NT call,
file I/O, heap, locks, events, QPC, SEH) under minwine and the pinned Wine
11.20 and GE-Proton builds (`cargo xtask bench-engines` fetches and verifies
them), and writes raw samples, medians, spread and ratios under
`target/bench/` (D99, D101). `cargo xtask bench-publish` commits a clean run to the `bench-results`
branch. `bench --smoke` is CI's protocol check under minwine; `bench --check`
validates the manifest. See [`tests/bench/README.md`](tests/bench/README.md).

## Layout

```text
crates/        host workspace: nt-types, nt-abi, guest-mem, pe, nt-layer,
               gateway, loader, runtime, sys (unsafe, confined), cli
guest-dlls/    separate workspace for our PE DLLs (x86_64-pc-windows-gnu, no_std)
xtask/         automation: builds, checks, API coverage, Wine oracle
fuzz/          cargo-fuzz targets (separate workspace, pinned nightly)
api/           reference API lists (generated), scope, status, STATUS.md
tests/         guest-progs, conformance (golden), corpus, fixtures; targets from M8
docs/          plan, decisions, ABI, API coverage
```
