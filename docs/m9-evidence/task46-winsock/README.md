# M9 Task 46 Winsock: the export table, and where each program stops

Runs of 2026-12-07 (UTC), at `9cf77704` (Task 46's Winsock slices 1 and
2; `worktree_dirty: false` in each target's `metadata.json`). ws2_32.dll
is now a guest DLL (D749) instead of D735's absent stand-in.

## The observed export table

`exports-26100.9818.txt` is the export table of ws2_32.dll 10.0.26100.9818
x64 (sha256 `d4dbce9799d1b6260b20c595f212496a0d3067428a0b5a1a9a33d325f6ca1a4b`),
fetched from Microsoft's public symbol server by its PE timestamp and image
size and listed with `llvm-objdump -p`. The DLL itself is not filed. It is
D749's only **observed** source: the ordinals in
`guest-dlls/ws2_32/exports.def`, and the shared addresses of
`htonl`/`ntohl`, `htons`/`ntohs` and `freeaddrinfo`/`FreeAddrInfoW`, come
from it. Ordinal 36 is a forwarder to mswsock and is not exported here.

## Programs

Each target ran once from fresh staging with `cargo xtask targets run
<id> --engine minwine` (D733's owned headless sway, null audio drivers),
after `cargo xtask guest-dlls`. `metadata.json`, `result.json` and the
run's `stdout` and `stderr` are copied unedited from
`target/targets-run/<id>/<run>/` into `targets/<id>/<run>/`. The corpus
programs ran with step 1's runner, `../task46-step1/corpus/corpus_run.sh`,
because `conformance` skips a corpus case with a `needs=` tag even when
named. Its binaries were fetched from the URLs of
`tests/corpus/manifest.txt` and matched its sha256 values. Their
`stdout`, `stderr` and `exit` are in `corpus/corpus-<name>/`.

| Program | Step 1 (D735 stand-in) | Now | Golden |
|---|---|---|---|
| OpenTTD `month` | stack overflow (0xC00000FD) in oleaut32's `GetErrorInfo` import wrapper | the same: `unhandled SIGSEGV at rip=0x3FF80C0013ED, fault address 0x90FD8 (stack overflow); exiting with 0xC00000FD`, after SDL chose Wayland and the app identity line | fail (no end log) |
| Chocolate Doom `timedemo` | `ucrtbase.dll!wctype` | the same | fail |
| bat | pass, exit 0 | pass, exit 0, with our ws2_32 (it imports 17 functions by name) | stdout, stderr and exit equal |
| python | pass, exit 0 | pass, exit 0, with our ws2_32 (python313.dll imports ordinals 7, 19 and 111) | stdout, stderr and exit equal; `cargo xtask conformance corpus-python`: ok |
| busybox64u | `advapi32.dll!CryptAcquireContextA` | not run | — |

Neither target reaches ws2_32 before its stop. With step 1's absent
ws2_32, any ws2_32 call would have trapped first, and both stop at the
same place as then. (The OpenTTD fault addresses differ from step 1's
because the guest DLLs were rebuilt.)

busybox64u was not run: frippery.org answered 403 to curl's default
request, and fetching it another way was not permitted in this session.

No needs tag changed (Task 46 item 4).

## Native run

None yet. `.github/workflows/m9-winsock-windows.yml` (manual dispatch)
builds `m9_winsock.exe` with the pinned llvm-mingw and runs it with
`run.ps1` on `windows-2025`. It is prepared and waits for the user's
approval. Its evidence would go to `../task46-winsock-r1-windows/`.

## Files

- `exports-26100.9818.txt`: the observed export table.
- `run.ps1`: the native-run script of the workflow.
- `targets/<id>/<run>/`: `metadata.json`, `result.json`,
  `runs/<run>/{stdout,stderr}`.
- `corpus/corpus-<name>/{stdout,stderr,exit}`.
