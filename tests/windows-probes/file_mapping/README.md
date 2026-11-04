# File-mapping Windows probe

Run the GitHub Actions workflow **file-mapping-probe** after committing and
pushing the probe changes. It has one manual-only job pinned to
`windows-2025` (Windows Server 2025). The uploaded artifact is named
`file-mapping-probe-windows-2025-<run ID>`.

The workflow builds `probe.c` with the runner's MSVC and Windows SDK, runs
it against Microsoft's system DLLs, and uploads raw stdout/stderr, exit
status, source hash, environment, imports, executable and output hashes.
The program does not run minwine. It records observations without expected
Windows status values. The corrected free-memory case and new groups
validate their fixture preconditions; crashes and timeouts fail visibly.
API refusals in the observed access/protection matrices are recorded as
measurements, not treated as fixture failures.

The corrected version identifies itself with:

```text
INFO probe=file_mapping format=2 groups=33
```

The old 25 group indices remain intact. Eight new groups follow them:

| Index | Group | New observations |
|---:|---|---|
| 25 | Y.file_access | File handles with seven access combinations versus seven section protections; NT and Win32 results and actual granted file rights |
| 26 | Y.file_extension | NT/Win32 extension attempts, file size and position, extended bytes through a read-only view |
| 27 | Y.nt_open | Direct NtOpenSection access/name errors, existing name size/file arguments, name lifetime with live views, event-name mismatch |
| 28 | Y.map_handles | NULL, bogus, process/thread pseudo, file, event and stale section handles |
| 29 | Y.noaccess_rights | NOACCESS/read/COW/write views with six section handle access masks, for file and pagefile sections |
| 30 | Y.occupied_base | NT/Win32 requested bases occupied by private memory; original allocation state and byte afterward |
| 31 | Y.flush_adjacent | Flush ranges crossing two deliberately adjacent, separate views; same-file and different-file backing, plus size-zero calls |
| 32 | Y.file_effects | Writes seen through an independent section/view and ReadFile, COW isolation, flush outputs, unchanged file position, views surviving handle closure, file bytes after all views close |

The `9.other_params` group (index 21) now selects the `p2_free` target
**after** creating the live view. It verifies MEM_FREE and that the target
is outside the view immediately before NtUnmapViewOfSection. Its output
includes `pre.state=0x10000 outside_view=1`, followed by the returned status
and a query of the original view. A bad fixture exits `0xFD`; it cannot
silently substitute an unmap of the probe's own view.

Each group runs in its own child process with a 60-second limit. A
complete successful harness run ends with `END groups=33 nonzero=0`.
This means all groups completed, not that any Windows status agrees with
minwine. Review the individual CHECK lines and the artifact's source hash.

Historical format-1 runs under `results/` remain unchanged, including the
Server 2022 data. Their `p2_free` observations remain invalid. The first
format-2 Windows capture is [run 41902627214](results/run-41902627214/README.md):
all 33 groups completed on Server 2025. Local Wine runs are only harness
smoke checks and are not Windows evidence or golden recordings.

File readback measures file-visible data, which can be served by the OS
cache. It does not establish disk durability or exactly which pages a
size-zero flush sends to storage. Disk-full, direct NtProtectVirtualMemory
statuses and image unmap are still outside this expansion. Windows 10
build 19045 evidence remains deferred; D173, including format-2 amendments 24-28, was approved on 2026-11-04.

For a manual build in an x64 MSVC Developer Command Prompt:

```bat
cl /nologo /c /W4 /O1 /GS- /Fo:probe.obj probe.c
link /nologo /nodefaultlib /entry:probe_entry /subsystem:console /map:probe.map /out:probe.exe probe.obj kernel32.lib
probe.exe > probe-stdout.txt 2> probe-stderr.txt
```

For local compilation with llvm-mingw (no Windows observation implied):

```sh
timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -Wall -Wextra -Werror -ffreestanding -fno-builtin -fno-stack-protector -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/file_mapping/probe.c -lkernel32 -o /tmp/file-mapping-probe.exe
```
