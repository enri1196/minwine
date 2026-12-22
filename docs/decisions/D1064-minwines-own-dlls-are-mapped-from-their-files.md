# D1064. minwine's own DLLs are mapped from their files

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The loader maps the DLLs of the `--system32` overlay copy-on-write from
their files instead of reading, laying out and copying them. Every other
image is read straight into its laid-out buffer, once. This amends D831,
which read each image file whole before laying it out. The user asked for
faster start-up and process creation on 2026-12-22.

## Why

A process start took about 8.4 M user cycles and 2,470 page faults. About
half of the cycles and 70% of the faults were `ntdll.dll`, `kernelbase.dll`
and `kernel32.dll`: the file read into one buffer, laid out in a second, and
copied into the guest. kernelbase alone is 2.7 MB, 2.2 MB of it read-only
tables of which a process reads a few pages.

## Rules

- guest-build links every guest DLL and program with `FileAlignment` 0x1000,
  equal to `SectionAlignment`, so that each section starts on a page of the
  file. The set grows from 39.7 to 41.0 MB.
- An image is mapped when all of these hold: its file is one of the overlay's
  (the NT layer says so in `LoaderFile`; a program cannot write those files,
  D928); every part `pe::layout` names is whole pages in the file and in the
  image; it has code; it goes at its preferred base; it is not a redirected
  module (D790, D837). Otherwise it is laid out in a buffer. An app's DLL is
  never mapped: a program may write it later.
- `Vm::map_image_file` lays the pieces over the image's reservation with
  `MAP_PRIVATE`, writes the changed bytes (bound imports, the TLS index) and
  gives each page its final protection. Its bookkeeping is that of a
  committed image, so `VirtualQuery`, the protections (D98), the zero tails
  (D901) and the refusals to free image memory are the same; the test
  `a_mapped_dll_is_the_copied_one` compares both ways byte for byte.
- The pages enter `sys::mm`'s ledger of memory that is not private (D1063).
- The host never reads a file through a mapping. Headers, exports and
  imports are read with `pread` (`pe::FileBytes`, 16 KiB at a time, only
  where a reader looks). A read that fails fails the load
  (`STATUS_IN_PAGE_ERROR`); a file that ends early is no image. Guest code that
  touches a page past the end of a file cut short gets an exception, as for
  any file view (D170).
- A host that does not map the file for execution (a `noexec` mount) answers
  `EPERM` before it replaces anything; the image is then copied as before.
- The loader opens the file through the NT layer as before, with the same
  path rules, sharing and statuses, and then reads the file itself, as an
  image section does (D445). So a byte-range lock in a DLL file no longer
  fails its load. That Windows' loader does not look at byte-range locks is
  inferred from its use of a section; no native run shows it.
- `cargo xtask guest-dlls`, `dxvk-stage` and `vkd3d-stage` replace a System32
  file by renaming a new one over it instead of writing into it, so a running
  process keeps the file it mapped. There is nothing else for that case: no
  lock, no check for changes.

## Effect

Release builds, 60 interleaved samples, medians (interquartile range):

| | before | after |
|---|---|---|
| `minwine run` of `bench_startup` | 7.49 ms (0.35) | 5.88 ms (0.30) |
| `bench_create_process`, per process | 3.31 ms (0.03) | 2.14 ms (0.02) |
| start-up, user cycles | 8.43 M | 5.64 M |
| start-up, page faults | 2,471 | 927 |

## Ruled out

- Mapping any page-aligned DLL, also an app's: the program could change the
  file under a loaded module, where Windows refuses the write.
- Reading the directories through the guest mapping: every read would need a
  guarded copy, and imports are checked before the image is in place.
