# D1118. The working set, mapped file names and the rest of the process status functions

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1154, D1159, D1326
- **Superseded by:** —

**Decision.** kernelbase has the 17 K32 functions it lacked, and kernel32
`Toolhelp32ReadProcessMemory`. What the host knows is reported; what minwine does not have
fails with an error. As for the others of the family (D771), another process's memory is
`ERROR_NOT_SUPPORTED`. The user agreed the scope on 2026-12-24.

## Over the host

| function | how |
|---|---|
| `K32QueryWorkingSet`, `K32QueryWorkingSetEx` | `NtQueryVirtualMemory` classes 1 and 4: the committed, accessible pages that `/proc/self/pagemap` has as present, with Learn's bit fields |
| `K32GetMappedFileNameA/W` | class 2: the loader's path of a module, or the file behind a view, in the device form the namespace has (`\Device\HarddiskVolume1` for `C:`, `2` for `Z:`) |
| `K32GetProcessImageFileNameA/W` | `NtQueryInformationProcess(ProcessImageFileName)`, class 27: the path of class 43 (D543) in device form, of this process or a child |
| `Toolhelp32ReadProcessMemory` | `OpenProcess` and `ReadProcessMemory`; id 0 is this process (Learn) |

- `Shared` is the kernel's "file page or shared memory" bit, so it is clear for a page of an
  image that the process wrote to.
- **Limit.** Only minwine's own DLLs are mapped from their files (D1064). The pages of the
  program and its DLLs are private copies from the start, and read as not shared even when
  nothing changed them, where Windows shares them. A program that takes a page that is not
  shared for a modified one sees all of its own code as modified.
- `ShareCount` is 0 for a page that is not shared (**inferred**), 1 for one that this process
  alone maps, and 2 for one that others map too. The number of mappings needs a privilege
  on Linux, so 2 is a lower bound.
- `Locked` is set for the pages `VirtualLock` holds (D1111). `Node` and `LargePage` are
  always 0.
- A page with `PAGE_NOACCESS` is not in the working set (**inferred**).
- A view of a `SEC_IMAGE` section has no name (`ERROR_NOT_SUPPORTED`): the section keeps a
  laid-out copy and not its file. Images that the loader mapped have one.

## Without a counterpart

| function | answer |
|---|---|
| `K32EmptyWorkingSet` | checks the handle's rights (Learn) and succeeds with no page removed. Learn's text is "as many pages as possible", and what stays in memory is the host kernel's choice. |
| `K32EnumDeviceDrivers` | `ERROR_NOT_SUPPORTED`; no list is invented |
| `K32GetDeviceDriverBaseNameA/W`, `K32GetDeviceDriverFileNameA/W` | `ERROR_INVALID_HANDLE`: no driver has the address |
| `K32EnumPageFilesA/W` | succeeds without a call: `GlobalMemoryStatusEx` reports no page file either. The host's swap is not shown. |
| `K32InitializeProcessForWsWatch`, `K32GetWsChanges`, `K32GetWsChangesEx` | `ERROR_NOT_SUPPORTED`: no page faults are recorded |

## Inferred

The class numbers 1, 2 and 4 are phnt's. The errors for memory without a file (59 for
private memory, from `STATUS_INVALID_ADDRESS`; 1006 for a pagefile section), for a bad `Ex`
length (24), and all of the second table's are not observed. Learn has the rights each
function needs, `ERROR_BAD_LENGTH` with the count for a short `QueryWorkingSet` buffer, the
cut mapped name with `nSize` returned, and the image name's `ERROR_INSUFFICIENT_BUFFER`.
