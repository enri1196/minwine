# D15. Toolchain pins (rev. 3)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D622, D1108
- **Superseded by:** —

- Rust 1.97.0 (`rust-toolchain.toml`).
- llvm-mingw 20261006 (CI). It provides `x86_64-w64-mingw32-clang`, lld and `x86_64-w64-mingw32-dlltool`. lld is required: D12 relies on lld's handling of `.drectve` forwarders.
- Guest DLL preferred bases are listed in `docs/abi.md`.
