# D981. An image view mapped during process start-up is found by the function lookup, a view mapped away from its base with MEM_DIFFERENT_IMAGE_BASE_OK returns STATUS_IMAGE_AT_DIFFERENT_BASE, and an exception in a DLL_THREAD_ATTACH TLS callback ends the callback (amends D974, D978)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D982
- **Superseded by:** —

minwine follows three rules that native runs 50464881772 and 50465955894 of
`m11_mapdll_probe` (Windows 26100, `docs/m11-evidence/mapdll/`) show:

1. `NtMapViewOfSection` of an image section asked with
   `MEM_DIFFERENT_IMAGE_BASE_OK` (0x800000) that places the view away from
   the image's preferred base succeeds with `STATUS_IMAGE_AT_DIFFERENT_BASE`
   (0x40000036), not `STATUS_IMAGE_NOT_AT_BASE`. At the preferred base it is
   `STATUS_SUCCESS`, and without the flag the D445 statuses stay.
2. While the process starts, `RtlLookupFunctionEntry` (with the dispatcher's
   lookup, which uses it) and `RtlPcToFileHeader` find an image view that
   `NtMapViewOfSection` mapped and the loader never loaded. The view itself
   is the image base, and its own exception directory gives the entries. A
   language-specific handler named there runs. After start-up the same view
   finds nothing.
3. An exception that a `DLL_THREAD_ATTACH` TLS callback does not handle
   ends that callback. The thread and the process go on.

## What the runs show (observed)

- `map.preloader.tls`: a view mapped in the exe's TLS callback at
  `DLL_PROCESS_ATTACH` (ViewUnmap, `MEM_DIFFERENT_IMAGE_BASE_OK`,
  `PAGE_EXECUTE_WRITECOPY`, a base 4 GiB below ntdll) and called there:
  - the map gives 0x40000036;
  - the lookup gives "found, the view";
  - `RtlPcToFileHeader` gives the view;
  - the handler ran, exit 0.
- `map.preloader` and `map.plain` (from `main`): null, null, the exception
  unhandled.
- `map.preloader.nobase`: no requested base, so the view lands at the
  preferred base and the map gives 0. It is null and unhandled too: it was
  made from `main`.
- Run 50465955894 told the conditions apart:
  - `tls.map.main.call`: mapped in the TLS callback, called from `main`,
    finds nothing;
  - `tls.map.thread.call`: mapped there, called on a thread `main` starts,
    finds nothing;
  - `main.map.threadattach.call`: mapped from `main`, called in a new
    thread's `DLL_THREAD_ATTACH` TLS callback under the loader lock, finds
    nothing. The handler never runs and no unhandled line is printed. The
    child exits 0.
- So what matters is when the lookup happens (during process start-up),
  not where the view was made or whether the loader lock is held.

## What is inferred

- **The mechanism.** How Windows finds the view, and exactly where its
  start-up ends, are not observed and not documented. minwine implements
  the observed rule, not a guessed mechanism.
- **Precedence.** That the machine-type mismatch status wins over the flag
  is inferred.
- **The thread-attach case.** That the loader then calls the next
  callbacks, and that every exception code is taken, are inferred. Only an
  access violation was observed.

## The start-up boundary (minwine's choice)

The boundary is the first entry into `RtlUserThreadStart`. ntdll keeps a
`PROCESS_STARTING` flag, set at load, that `RtlUserThreadStart` clears
before it calls the start routine. The flag covers every lookup that
minwine's loader makes on the main thread before the exe's entry point:
- ntdll's own `DllMain`;
- each module's TLS callbacks and `DllMain` at process attach;
- last, the exe's TLS callbacks (`Runtime::start_process`).

A thread created during start-up waits for the loader lock in
`thread_attach` before it runs guest code, and it enters
`RtlUserThreadStart` only after the main thread has. A thread started from
a set context (D792) skips `RtlUserThreadStart`, but it too waits for the
loader lock first.

## How minwine does it

- **Rule 1.** `nt_layer::sections::image_view_status` picks the status.
  `ViewGrant` carries `different_base_ok`, and the runtime's
  `map_image_view` uses the function. This amends D974, which accepted the
  flag and ignored it.
- **Rule 2.** After the inverted function table and before the dynamic
  tables, ntdll's `start_up_view` runs while the flag is set. It trusts
  nothing in guest memory:
  - `NtQueryVirtualMemory(MemoryBasicInformation)` at the PC must give a
    committed `MEM_IMAGE` region;
  - its `AllocationBase` is the image base, and the committed `MEM_IMAGE`
    regions of that allocation give the view's extent;
  - the headers are read only inside their readable region;
  - `rtl::stackwalk::image_entry` checks a PE32+ image whose exception
    directory lies inside `SizeOfImage`;
  - `SizeOfImage` must fit inside the view;
  - a table outside a readable region is dropped.

  The same entry serves `RtlLookupFunctionEntry`, `RtlLookupFunctionTable`,
  `RtlPcToFileHeader` and the walk's readable-memory check. This amends
  D978's "SEH observation (no change)", which found nothing for the exe's
  own view mapped from `main`. That observation still holds: it was made
  after start-up.
- **Rule 3.** The runtime calls each `DLL_THREAD_ATTACH` TLS callback
  through `ntdll!minwine_call_tls_callback`, a private export like
  `minwine_call_init_routine` (D687). Its frame's handler unwinds to the
  instruction after the call, and the walk goes on to the next callback.
  One `MinwineLog` line names the code. Before this, the thread went on
  inside guest code and the process exited 0xC0000005.

## Why

The PS PC SDK's packer runs `preloader.dll`. In a TLS callback at process
start-up, `preloader.dll` maps `runtime.dll` exactly this way. It then
relies on `runtime.dll`'s handler for a fault in a leaf (D978's trace). In
minwine that fault went unhandled, so the packer never got past start-up.

## Rejected

- **`PEB.ProcessInitializing` (CrossProcessFlags) as the boundary.**
  minwine does not keep that flag, and a guest could clear it.
- **A flag the host writes into ntdll's data.** It adds a host-to-guest
  write for something ntdll can tell for itself.
- **Finding every unlisted `MEM_IMAGE` view at any time.** The runs show it
  is not found after start-up.
- **Registering the view in the inverted table when it is mapped.**
  `tls.map.main.call` shows the view made during start-up is not found
  later.
