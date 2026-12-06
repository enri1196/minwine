# D730. M9 Task 52: write watches as built: userfaultfd WP_ASYNC and PAGEMAP_SCAN, pages actually written (amends D729)

- **Status:** active
- **Recorded:** 2026-12-06
- **Milestone:** M9
- **Amended by:** D731
- **Superseded by:** —

**Decision.** D729's mechanism is confirmed. Each process opens one
userfaultfd with `UFFD_USER_MODE_ONLY | O_CLOEXEC` and features
`UFFD_FEATURE_WP_ASYNC | UFFD_FEATURE_WP_UNPOPULATED`; a watched region is
registered in write-protect mode and read, or read and reset, with the
`PAGEMAP_SCAN` ioctl (`PAGE_IS_WRITTEN`, `PM_SCAN_WP_MATCHING`). A watched
region reports the pages **actually written** since its allocation or last
reset: by guest code, by the kernel on the guest's behalf, or by the runtime.
It does not report pages Windows reports without a write (below). The Windows
behaviour to follow is the evidence of Task 52's slice 1: three native runs
on Windows Server 2025 24H2 (10.0.26100.33828), runs 47693931395,
47694833061 and 47695812491, written up with a host probe in
`docs/m9-evidence/task52-README.md`. Its "Draft for the follow-up D entry"
(allocation, what is recorded, `NtGetWriteWatch`, `NtResetWriteWatch`,
kernel32/kernelbase, queries) is adopted as the behaviour to implement, each
point keeping its label there (observed with run and line, documented with
its Learn page, or inferred), with the two differences and the scope limits
below.

**The user's calls (2026-12-06).**
- *First-touch reads are not reported.* Windows reports a page that a read
  faults in while it is committed writable (r1 `gw-after-reads`, r2
  `touch-*`). On Linux such a read maps the shared zero page and is not a
  write; minwine reports nothing for it.
- *A request's whole buffer is not reported.* Windows reports every page of
  a read request's buffer whatever was transferred, a buffer at end of file,
  a pending read's buffer at submission, and the output buffer of a call
  failing for its length (r3 `kio2-*`); that this is the system service
  probing or locking the buffer for write is inferred. minwine reports the
  pages its copies and the kernel's I/O actually write.
Why: neither is documented behaviour a program can rely on; a write-watch
user (a garbage collector) needs every changed page, which minwine reports,
and extra pages only cost it rescans. Reproducing the second would add a
marking step to every NT call with an output buffer. Both are recorded as
differences from Windows, not as Windows behaviour.

**Host facts the implementation relies on** (`docs/m9-evidence/task52-host-probe/`,
Linux 7.3.6, unprivileged, `vm.unprivileged_userfaultfd = 0`):
1. The user-mode-only userfaultfd records kernel writes in async mode: `read`,
   `pread`, `O_DIRECT`, io_uring (inline, `IOSQE_ASYNC`, `O_DIRECT`, pipe),
   `process_vm_writev`, `recv`, `getrandom`.
2. Guest private memory (anonymous `MAP_PRIVATE`, reserved `PROT_NONE`,
   committed by `mprotect`) registers and write-protects while still
   `PROT_NONE`; until it is write-protected every page reads as written, so a
   region is write-protected whole at `MEM_RESERVE | MEM_WRITE_WATCH`.
3. Decommit's `MADV_DONTNEED` drops the markers; the decommitted range is
   write-protected again right after, or it would report as written.
4. A scan returning more than 512 regions may report `walk_end` before the
   end of its last region; a scan resumes at the larger of the two.
5. A short address array maps to `max_pages`, which also limits what
   `PM_SCAN_WP_MATCHING` resets: Windows' rule that only the pages returned
   are reset.
6. A write racing a scan-and-reset is never lost; a page may be reported by
   two consecutive scans, as on Windows (r3 `threads-more`).

**What changes beyond the new calls.**
- `MEM_RESET` on watched pages clears their bits (r1 `after-mem-reset-5`):
  minwine's `MEM_RESET`, a no-op today, resets the watch of the range.
- Decommit clears a page's bit (r1 `after-decommit-3`).

**Out of this task, recorded:**
- `MEM_RESERVE | MEM_PHYSICAL | MEM_WRITE_WATCH` (accepted on Windows, r2
  `va-physical-ww`) stays refused with `MEM_PHYSICAL` itself.
- Region information class 7 (`QueryVirtualMemoryInformation`) and its flag
  bit 10 (`0x400`) for a watched region: added only if minwine already
  answers class 7; otherwise its owner adds the bit with the class.
- `VirtualAlloc2`'s placeholder case follows minwine's placeholder support.

**Rules out:** a SIGSEGV write-protection fallback (a kernel write into a
protected page fails with `EFAULT` instead of being recorded); a privileged
userfaultfd; claiming the inferred "probe for write" as Windows' mechanism.
