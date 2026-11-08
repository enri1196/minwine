# D61. M4 test programs (M4)

- **Status:** active
- **Recorded:** —
- **Milestone:** M4
- **Amended by:** —
- **Superseded by:** —

- `cargo xtask guest-progs` builds `// output: dll` programs first, with an import library `lib<name>.a`, and `// link: <libs>` links them (and the toolchain's libraries, such as `mingwex` for the delay-load helper). A program without the CRT gets a TLS directory from `K32_TLS_DIRECTORY` in `tests/guest-progs/k32.h`, as the CRT's `tlssup.c` would provide.
- A case's `files = a.dll b.dll` puts more programs next to the exe in `C:\app` under the oracle; minwine's `C:\app` is the exe's directory, so they are already there.
- `cargo xtask conformance` sends minwine's stdout and stderr to files, as the oracle's are, so `GetFileType` and the console calls see the same kind of handle under both.
- The M4 cases: `hello` (since M4), `k32_basics` and `k32_more` (kernelbase, compared with the oracle), `k32_dllmain` (a DLL with `DllMain` and a TLS callback, static and dynamic loads), `k32_delay` (a delay-loaded DLL), `k32_user32` (an unused user32 import), `ntdll_m4` (the ntdll functions kernelbase needs), and the self-checks `k32_selfcheck` and the extended `ntdll_selfcheck` (D49). The CLI test `missing_imports_bind_to_thunks_that_fail_closed` runs `tests/fixtures/thunk.exe`, which calls a thunk.
- Lines whose result differs between the oracle and Windows were taken out of the golden programs and checked in the self-checks, or compared in a way both satisfy (case-insensitive paths).
