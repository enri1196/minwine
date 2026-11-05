# Task 18 native Windows observation probe (D177)

This probe records uncertain Windows NLS and CRT values. It is not a
conformance golden and its successful build is not native Windows evidence.
No Windows results were available during the implementation session.

Build with the repository's llvm-mingw Windows-target compiler:

```sh
timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -Wall -Wextra -Werror \
  -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions \
  -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry \
  -Wl,--subsystem,console tests/windows-probes/locale_time/probe.c \
  -lkernel32 -o target/m8b/task18/windows-locale-time-probe.exe
```

Run that executable **on Windows**, redirecting stdout/stderr to files and
recording its exit code and the Windows build. It imports only Kernel32;
UCRT/msvcrt are loaded by name and queried dynamically. Keep the original
text bytes and executable/source hashes with any supplied observations.
The probe uses SEH to record invalid-pointer/count exceptions without
losing the remaining results. Its zero exit indicates that it reached END,
not that any observed API values satisfy minwine's chosen contract.

The probe includes explicitly qualified English-US inputs to observe those
fields even when the native machine's user-default locale is different.
These observation inputs do not expand D107's accepted runtime names.

Coverage: CTYPE1 representative Unicode/surrogate masks, any-negative/zero
counts, NULL/identical pointers, info types, supported/DBCS/invalid page
boundaries; both DLLs' accepted-name results, exact narrow/wide `lconv`
values and offsets, caller mutation, installed invalid-category handler,
and bounded live `_time64`. D107's restricted accepted-name list and legacy
UTF8 extension may deliberately differ from native DLLs. Native observations
are needed before promoting the unverified fields/errors in D177. This
probe does not establish whole-UCD equivalence, locale-dependent collation,
local-time/DST behavior, or clock-range failure by changing the machine clock.

Native run: the `locale-time-probe` GitHub Actions workflow (`.github/workflows/locale-time-probe.yml`, manual `workflow_dispatch` only) builds this probe with the runner's MSVC on Windows Server 2025, runs it once, and uploads its stdout, stderr, exit code, map file, environment record and SHA256SUMS as an artifact. Nothing is committed by that run. A non-zero exit means the probe did not reach END.
