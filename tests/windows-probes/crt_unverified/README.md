# Unverified UCRT choices: Windows observation probe (D202)

This probe records what the loaded Windows `ucrtbase.dll` returns. It holds
no expected values, asserts no Windows verdict and records no Windows result
in this checkout. A successful build is not native execution evidence.
It informs D177 (conversions), D182 (files and conversions) and D178 (`strftime`).
No API status may change until the native artifact is read and a new decision
records the outcome.

The native run is the `crt-unverified-probe` GitHub Actions workflow,
[manual `workflow_dispatch` only](../../../.github/workflows/crt-unverified-probe.yml).
Commit and push the files, then dispatch that workflow on the new revision.
Read the artifact's `probe-stdout.txt`, `probe-stderr.txt`, `probe-exit.txt`,
environment, imports, build log, map and `SHA256SUMS`. The artifact is named
`crt-unverified-probe-windows-2025-<run_id>`. A non-zero exit means the probe
did not reach `END`; exit zero only means collection reached `END`, even
when calls raised exceptions or setup/cases were skipped. Check those lines.

## Build

From the repository root, with llvm-mingw:

```sh
mkdir -p target/m8b/task18/crt-probe
timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -Wall -Wextra -Werror \
  -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions \
  -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry \
  -Wl,--subsystem,console tests/windows-probes/crt_unverified/probe.c \
  -lkernel32 -o target/m8b/task18/crt-probe/crt-unverified-probe.exe \
  > target/m8b/task18/crt-probe/build.log 2>&1
```

The workflow preserves the locale-time probe's Windows Server 2025 runner,
steps, permissions, evidence capture and SHA256SUMS. It builds C11 with MSVC,
`/GS-`, `/nodefaultlib` and `probe_entry`. As in that workflow (D186), its
only libraries are `kernel32.lib` and the existing Task 21 DEF-derived
`ntdll!__C_specific_handler` import for MSVC SEH. No CRT is linked; all UCRT
calls use `LoadLibraryW(L"ucrtbase.dll")` and `GetProcAddress`. Headers supply
public ABI types only. The llvm-mingw kernel32 import library already provides
the SEH helper; the local command needs no extra library.

## Output and inputs

Every observed call prints `ret`, its 64-bit `ret_bits`, `errno`,
`last_error`, `exception` and `invalid_calls`. Before each call errno is 0,
LastError is 4660 (`0x1234`), and the invalid-parameter callback count is 0.
LastError is supplemental for CRT calls: its presence does not imply that
an undocumented CRT LastError value is meaningful. Snapshots precede output.
An exception leaves `ret=-777` if the call did not return. Pointer results
are numeric addresses, never acceptance criteria. `SETUP`, `CLEANUP`,
`SETLOCALE`, `GROUP`, `GROUP_EXCEPTION`, `MISSING` and `skipped:` lines explain
collection completeness. Each case and each whole group use SEH through
`capture`; later cases/groups can continue. `END` is the last line.

Non-ASCII text is hex bytes or UTF-16 code units. Destination buffers start
as `a5` bytes; full small buffers include unwritten space and guards, so only
the recorded capacity belongs to the destination passed to the call.
Return counts and NUL placement identify actual writes. `state` is the full
8-byte `mbstate_t`, without interpreting its private fields.

- Group A prints `A mkdir` for NULL, an existing directory and a missing
  parent; `A wchmod` for `_S_IWRITE`, 0444, 0777 and -1 (invalid input),
  followed by `A GetFileAttributesW`. Each chmod starts with a read-only
  fixture, making its effect visible independently. `A wgetcwd buffer`
  covers maxlen 1, 0 and exact required units including NUL; `A wgetcwd NULL`
  covers allocation with that size and with 0, freeing returned storage.
  `A wstat64i32 missing` and `A wstat64i32 3GiB` print `st_size` (and the
  large-file stat bytes). The latter marks an empty file sparse with
  `FSCTL_SET_SPARSE`, then seeks and sets EOF to 3 GiB without writing data.
  Failed sparse setup prints `skipped: size (...)`; it never falls back to
  writing 3 GiB and never calls SetFileValidData. The large fixture is deleted
  before moving on. This method uses the documented
  [sparse-file control](https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_set_sparse).
  `A findfirst64i32` prints the name bytes and all three signed time fields
  for `name-U+00E9-U+4E2D.bin`, created through CreateFileW and found using an
  ASCII wildcard. INFO records ACP, OEMCP and ANSI/OEM file-API selection;
  LC_ALL is explicitly C. Two observations use untouched creation times and
  a zero SetFileTime request, each paired with raw `A GetFileTime` values.
  A zero SetFileTime request leaves timestamps unchanged: this cannot force
  absent filesystem timestamps, so a returned -1 for a truly absent time may
  remain unobserved. No absent-time claim follows from this fixture.
  `A dup valid` prints the allocated descriptor and original; `A dup minus_one`
  records the bad-descriptor call. `A fsopen` covers DENYNO, DENYRW, DENYWR,
  DENYRD and SECURE, each with `rb` and `r+b`, plus the unknown `rb?` flag.
  Separate `A fsopen second_CreateFileW` read/write attempts expose sharing
  effects. `A freopen_s NULL_path` records the return, original FILE pointer
  and output FILE pointer for a change from `r+b` to `rb`.
- Group B sets LC_ALL through UCRT to `English_United States.utf8`, recording
  the exact setlocale result and skipping those cases if it fails.
  `B mbtowc` and `B wctomb` cover NULL output and U+1F600. A Windows wchar_t
  cannot hold U+1F600: wctomb is therefore called on its high and low UTF-16
  units in sequence, with separate returns and exact buffer bytes.
  `B mbstowcs_s` and `B wcstombs_s` each print eight cases: NULL/zero sizing,
  NULL/nonzero, destination/zero size, too small, invalid sequence,
  `_TRUNCATE` at supplementary and accented-character boundaries, and full
  capacity. They print `count` (the `*ret` value), capacities and complete
  buffers. Inputs are A, U+00E9, U+1F600, B; invalid inputs are byte ff and
  lone high surrogate d800. `_TRUNCATE` is `(size_t)-1`.
  `B wcrtomb lone_high_surrogate` prints return, state and bytes;
  `B mbrtowc U1F600_split` prints both calls (f0 9f, then 98 80), errno,
  state and output units. `B wcsxfrm` sets `English_United States.1252` and
  prints results for apple, Banana and cafe with U+00E9, using nonzero
  capacity 256, hex code units and exact backing bytes including NUL/guards
  when the returned length fits.
- Group C sets LC_ALL explicitly to C, then `English_United States.1252`.
  Six `C strftime` lines record `%c`, `%x`, `%X` separately, using Tuesday
  1995-03-14 12:41:29 (tm_yday 72, tm_isdst 0). Each includes the exact output
  between brackets and hex bytes including NUL. It never selects the
  machine's default locale. An unavailable explicit locale is recorded as
  a skip rather than silently falling back.

The input and collection defaults above are choices, not Windows observations;
D202 records them. Probe-created fixtures live in a fresh
`target/m8b/task18/crt-probe/run-<pid>/` relative to the launch directory
(`capture/` in the workflow), never in the machine's temporary directory.
Run from the repo root locally when choosing to execute on Windows. There is
no local Windows execution, Wine oracle run or native result in this change.
