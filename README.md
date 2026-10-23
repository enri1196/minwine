# minwine

A sandboxed runtime for 64-bit Windows console programs on Linux x86-64,
with the Windows API layer written in Rust. It is not Wine and uses no Wine
code. The security boundary is a narrow NT-level gateway to a broker
process, enforced by the kernel. The Win32 DLLs are compatibility code
only.

> **Status: M0 to M5 done (PE loader, runtime, gateway and ntdll, kernelbase and kernel32, and the process split: the guest runs in a child process behind the ring gateway), M6 next.** Nothing
> here is a sandbox yet. `minwine run` refuses to start without `--unsandboxed` until M9.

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

## Quick start

```sh
cargo xtask ci                      # fmt, clippy, tests, lint + unsafe checks, API coverage --strict
cargo xtask api-status              # coverage summary against every known Windows API

cargo xtask guest-dlls              # build our ntdll/kernelbase/kernel32 into target/guest/system32
cargo xtask check-guest-binaries    # imports/exports of the built DLLs
cargo xtask guest-progs             # build tests/guest-progs/*.c
cargo xtask oracle hello            # record golden output under Wine

cargo run -p cli -- inspect target/guest-progs/hello.exe
```

`cargo xtask help` lists every command.

## Layout

```text
crates/        host workspace: nt-types, nt-abi, guest-mem, pe, broker, gateway,
               loader, runtime, sys (the only unsafe host crate), cli
guest-dlls/    separate workspace for our PE DLLs (x86_64-pc-windows-gnu, no_std)
xtask/         automation: builds, checks, API coverage, Wine oracle
fuzz/          cargo-fuzz targets (separate workspace, pinned nightly)
api/           reference API lists (generated), scope, status, STATUS.md
tests/         guest-progs, conformance (golden), corpus, escape, fixtures
docs/          plan, decisions, ABI, API coverage
```
