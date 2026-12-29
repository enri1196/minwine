# D89. Pivot: a fast runtime, not a sandbox; the new trust model (plan rev. 4, after M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D1620
- **Superseded by:** —

Decided by the user after M7.
- **Direction.** minwine becomes a fast, modern 64-bit Windows runtime for real programs and games. Compatibility, performance and breadth come first, in that order. Security isolation is no longer a project goal.
- **Trust model.** A guest program runs with the privileges of the user who started it and can reach anything that user can, as under Wine. minwine contains no security boundary and promises none: not the NT layer, not the DLLs, not the namespace. Anyone who wants isolation wraps the whole process from outside (container, separate user, Flatpak). Argument validation stays, because Windows returns defined errors that programs depend on; it is a correctness property now.
- **Architecture.** One process. NT calls are dispatched in-process on the calling thread, and the NT layer reads guest memory directly through a fault-recovering copy (a bad pointer is still `STATUS_ACCESS_VIOLATION`, never a host crash). The broker crate survives as that internal NT layer and is renamed; `RawCall` decode stays the default path but is no longer mandatory for hot calls. The ring gateway, the guest child, `minwine __guest`, `ProcessVmMemory`, `--gateway`, `--unsandboxed` and dual-gateway testing are removed in M8a. No feature may be held back, or shaped, to keep a process split or an isolation mode possible; an optional external isolation wrapper is "later" and would wrap the whole process.
- **Constraints relaxed.**
  - W^X: RWX memory, W+X image sections and JIT are allowed (M8a).
  - GPU and device access, windows, input and audio are in scope (M9, M10).
  - Application child processes (`CreateProcess`), overlapped I/O, completion ports and APCs are in scope (M9).
  - "Fail closed" becomes "fail visibly": defaults stay `STATUS_NOT_IMPLEMENTED`, logging thunks and NULL from `GetProcAddress`, but a success stub is allowed when a target needs it, recorded as `stub` with a reason in `api/status.txt`. Silent fake success stays forbidden.
  - The virtual FS confinement (`openat2` beneath fixed roots, minimal fixed namespace) becomes a per-user prefix with `C:` in the prefix and `Z:` on the host root.
  - Raw Windows `syscall` instructions become a compatibility feature (Syscall User Dispatch, later), not something to terminate.
- **Kept.** The loader and real PE DLLs, our CRT, SEH and C++ exceptions, threads and the sync engine, API accounting with `api-status --check`/`--strict`, golden tests against the Wine oracle, `unsafe` confined to named modules with `// SAFETY:` comments (host: `sys` plus the direct guest-memory module, named in the M8a entry), and the no-Wine-code rule (D1).
- **Reuse.** Graphics and audio are not reimplemented: DXVK (zlib) and vkd3d-proton (LGPL-2.1, shipped as unmodified upstream DLLs) for Direct3D, FAudio (zlib) for XAudio2, SDL3 (zlib) for windows, input and audio. Each is pinned and gets its own D entry when brought in. Our `vulkan-1.dll` is written from the Vulkan spec, not from `winevulkan`. Adding these is the exception the "host depends only on goblin" rule now allows, still one D entry per dependency.
- **Roadmap.** M9 (sandbox hardening), the escape suite, `docs/seccomp.md` and the security invariants are dropped. New ladder: M8 single-process runtime (M8a) and CRT (M8b); M9 windowing, input, audio and the Win32 breadth around them; M10 graphics; M11 game compatibility.
- **Measuring "faster".** Wine and Proton benchmarks start in M8a: the same guest benchmark programs under minwine, a pinned Wine and a pinned Proton on the same host, medians and spread per commit, microbenchmarks first, then startup, then frame times. A "faster" claim needs a report.
- **Measuring "more complete".** Completeness is the pass count over a declared, versioned target set (`tests/targets/manifest.txt`, plan §5.2), in tiers (`console`, `win32`, `d3d11`, `d3d12`, `vulkan`), each entry with a scripted run and the Proton result as the bar. The first list is chosen with the user before M8a ends.
- **Superseded.** The boundary parts of D1 (NT as a security boundary, W^X), D2's `ptrace_scope` requirement, D62 to D68 (the split, the ring, the benchmark of the ring) and D70 (ring spinning) describe M5 as built and stay as history; M8a removes what they describe. D69's sync engine and D71 to D88 stay, with their ring-slot details replaced in M8a.
- **Rules out.** Reintroducing a broker process or any in-process trust boundary as a default or hidden mode; refusing a compatibility feature because it would weaken isolation.
