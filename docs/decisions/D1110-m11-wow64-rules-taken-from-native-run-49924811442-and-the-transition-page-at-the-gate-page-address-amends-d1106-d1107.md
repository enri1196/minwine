# D1110. M11 WoW64: rules taken from native run 49924811442, and the transition page at the gate page's address (amends D1106, D1107)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1134
- **Superseded by:** —

**Decision.** minwine's i386 processes follow what the native WoW64 probe (`tests/guest-progs/m11_wow64_probe.c`) showed on Windows 11 10.0.26100 in run 49922160311 and in run 49924811442. Both runs are filed unedited under `docs/m11-evidence/wow64/`. The rules are listed below by area. Two of them change earlier entries:
- **D1106.** In an i386 process the **transition page takes the gate page's address**, `0x7FFD_0000`, and no 64-bit gate page is mapped there. D1106 kept the gate page and put the transition page at a second address (for example `0x7FFC_0000`).
- **D1107.** The **exceptions that raw system-call instructions raise** are fixed below. D1107 left them to the probe, and it expected `int 0x2e` to raise an access violation through the fault path. Windows raises `STATUS_ILLEGAL_INSTRUCTION` for it.

The probe ran twice:
- **Run 49922160311** (sha `e23cb41e`): both builds stopped after `seh.fs0_nonzero` with exit code `0xC0000005`. The probe had put its `fs:[0]` frame in `.data`. Windows' dispatcher refuses a frame that is not on the thread's stack, so the access violation went unhandled. That is itself a rule (see "Exceptions").
- **Run 49924811442** (sha `9ba378d3`): the frame moved to the stack, and both builds ran to `probe: done` with exit code 0. The only build difference is `IMAGE_FILE_LARGE_ADDRESS_AWARE`: `m11_wow64_probe` lacks it, and `m11_wow64_probe_laa` has it.

## Rules

**Address space (confirms D1106's limits).**
- The 32-bit limit is `0x7FFE_FFFF` without LAA and `0xFFFE_FFFF` with it. Both `GetSystemInfo` and `SystemBasicInformation.MaximumUserModeAddress` report it. `GetNativeSystemInfo` reports `0xFFFE_FFFF` in both builds.
- **Without LAA:**
  - `0x8000_0000` up to the 4 GiB limit is reported as `MEM_RESERVE`: `VirtualQuery` at `0x8000_0000` and at `0xFFFE_0000` gives state `0x2000`.
  - An allocation at an explicit base there fails with Win32 error 487 (`ERROR_INVALID_ADDRESS`). That is the error `STATUS_CONFLICTING_ADDRESSES` maps to on a reserved range. minwine gives that status.
  - A query at `0x7FFF_0000` fails with error 87 (`STATUS_INVALID_PARAMETER`).
- **With LAA:** `0x7FFF_0000` and `0x8000_0000` up to `0xFFFE_FFFF` are free (`MEM_FREE`), and explicit-base allocations at `0x8000_0000`, `0xC000_0000` and `0xFFFD_0000` succeed.
- **In both builds:**
  - a query at `0xFFFF_0000` fails with error 87;
  - `0x7FFE_F000` is free;
  - an explicit-base allocation at `0x7FFD_0000` succeeds natively, which is why this entry takes only one fixed page there (see "The transition page").
- **Placement:**
  - A top-down allocation lands just below 2 GiB (above `0x7F00_0000`) without LAA, and above 2 GiB with LAA.
  - Filling 64 MiB bottom-up never goes above 2 GiB without LAA.
  - The image, stack, heap, ntdll, kernel32, TEB and a plain reservation are all below 2 GiB in both builds.
- **Zero bits.** `NtAllocateVirtualMemory` with zero bits 2 returns an address below 1 GiB. That is the x64 rule for values below 32: bits are counted down from bit 31. It applies unchanged to 32-bit callers.

**KUSER_SHARED_DATA.**
- It is at `0x7FFE_0000`, as on x64. A query shows a single committed page: `MEM_COMMIT`, `PAGE_READONLY`, `MEM_PRIVATE`.
- `NtMajorVersion` is 10 and `NtMinorVersion` is 0.
- `NativeProcessorArchitecture` is 9 (AMD64), and `ImageNumberLow` and `ImageNumberHigh` are both `0x8664`. A 32-bit process reads the same page as a 64-bit one.

**System information.**
- `IsWow64Process` gives TRUE. `IsWow64Process2` gives process machine `0x014C` and native machine `0x8664`.
- `NtQueryInformationProcess(ProcessWow64Information)`:
  - with a 4-byte buffer, it succeeds, sets a return length of 4, and returns the PEB32's address;
  - with an 8-byte buffer, it fails with `STATUS_INFO_LENGTH_MISMATCH`.
- `GetSystemInfo` reports processor architecture 0 (x86); `GetNativeSystemInfo` reports 9 (AMD64). Both report the same processor count and active mask.
- `SystemBasicInformation` from 32-bit code:
  - it uses the 44-byte x86 layout;
  - `MinimumUserModeAddress` is `0x10000`;
  - `MaximumUserModeAddress` is the process's limit;
  - `ActiveProcessorsAffinityMask` is a 32-bit field.
  - The probe's labels for this line are one field off. Its `granularity=` value is `MinimumUserModeAddress`, `min=` is `MaximumUserModeAddress`, and `max=` is the affinity mask. The run is filed as printed.
- **Directory names:**
  - `GetSystemWow64DirectoryW` ends in `SysWOW64`;
  - `GetSystemDirectoryW` ends in `system32`, in lower case;
  - `GetSystemWow64Directory2W(IMAGE_FILE_MACHINE_I386)` ends in `SysWOW64`;
  - `GetSystemWow64Directory2W(IMAGE_FILE_MACHINE_AMD64)` fails with error 160 (`ERROR_BAD_ARGUMENTS`).

**TEB32 and PEB32.**
- `fs:[0x18]` is the TEB32, `fs:[0x30]` the PEB32, `fs:[0x24]` the thread id, and `fs:[0x20]` the process id.
- **The two halves of a thread's TEB block:**
  - the TEB32's `WowTebOffset` is `-0x2000`;
  - the TEB64 at TEB32 − `0x2000` has its own `NtTib.Self`;
  - the TEB64's `WowTebOffset` is `+0x2000`. This confirms D1106's layout.
- `WOW32Reserved` (TEB32 `+0xC0`) is nonzero and equals the value of ntdll's `Wow64Transition` export. The code there starts with a far jump (`0xEA`) whose selector is `0x33`.
- The PEB32's `Ldr` and `ProcessParameters` are below 2 GiB, and `ProcessHeap` is a heap. Its OS version is 10.0.26100, `BeingDebugged` is 0, and `NumberOfProcessors` matches `GetSystemInfo`.

**Segments.**
- 32-bit code runs with CS `0x23`, with DS, ES, SS and GS `0x2B`, and with FS `0x53`.
- The `0x23` and `0x2B` values are Linux's own 32-bit user selectors, so minwine loads them as they are, and GS is set to `0x2B` on entry to 32-bit code.
- FS is the LDT selector of D1107, so a program that reads FS directly sees a different value from Windows'. This difference is by design (D1107): `CONTEXT`s report `0x53`, and conformance goldens leave out the direct read.

**File-system redirection.**
- `System32` is redirected to `SysWOW64` for 32-bit code. `kernel32.dll` read through either name is the i386 image, and `GetModuleFileNameW` reports kernel32's folder as `System32`, not `SysWOW64`. minwine's 32-bit loader records system DLLs under `System32` in their module paths, while it maps them from SysWOW64.
- `Sysnative` names the real System32, so `kernel32.dll` there is the AMD64 image.
- These are exempt from the redirection: `drivers\etc` (`hosts` exists under `System32` and not under `SysWOW64`), `catroot`, `spool` and `DriverStore`.
- `wow64cpu.dll` exists only in the real System32:
  - it is missing through `System32` and through `SysWOW64`, and `FindFirstFileW` does not find it;
  - after `Wow64DisableWow64FsRedirection` it is found as an AMD64 image, and `System32\kernel32.dll` is AMD64 too;
  - `Wow64RevertWow64FsRedirection` restores the redirection.

**Registry redirection.**
- `HKLM\SOFTWARE` is redirected to `HKLM\SOFTWARE\Wow6432Node`:
  - a key created by a 32-bit caller without flags appears in the kernel's name space as `\REGISTRY\MACHINE\SOFTWARE\Wow6432Node\<name>`;
  - it opens with no flag and with `KEY_WOW64_32KEY`;
  - it fails to open with `KEY_WOW64_64KEY` (error 2);
  - it opens through an explicit `Wow6432Node` path, with or without `KEY_WOW64_64KEY`.
- A key created with `KEY_WOW64_64KEY` lands in the real `SOFTWARE`, and a later open without flags does not find it.
- **Shared, not redirected:**
  - `HKCU\SOFTWARE`: a key there is named `\REGISTRY\USER\<sid>\SOFTWARE\<name>` and opens with `KEY_WOW64_64KEY` too;
  - `HKLM\SOFTWARE\Classes`.
- `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion` resolves to its `Wow6432Node` copy, whose `ProgramFilesDir` ends in `Program Files (x86)`.

**Environment.**
- `PROCESSOR_ARCHITECTURE` is `x86` and `PROCESSOR_ARCHITEW6432` is `AMD64`.
- `ProgramFiles` and `ProgramFiles(x86)` end in `Program Files (x86)`, and `ProgramW6432` ends in `Program Files`.
- `CommonProgramFiles`, `CommonProgramFiles(x86)` and `CommonProgramW6432` all end in `Common Files`, under the matching Program Files folder.

**Alignment.**
- From 32-bit code, these succeed at offsets 0, 2 and 4 of a buffer:
  - `NtQueryInformationProcess(ProcessBasicInformation)`;
  - an `IO_STATUS_BLOCK`;
  - `FilePositionInformation`.
- So the 32-bit decoders (D1107) do not apply the x64 path's alignment checks to output buffers. They apply one only where a native probe shows Windows checking it for 32-bit callers.

**Exceptions.**
- **What a vectored handler sees for an access violation:**
  - code `0xC0000005`, two parameters, the first 1 for a write;
  - `ContextFlags` `0x1007F` (`CONTEXT_i386` with every flag, extended registers included);
  - CS `0x23`, FS `0x53`, DS and SS `0x2B`, and an `Eip` that is a code address.
- **Frame handlers:**
  - `fs:[0]` is nonzero at entry;
  - a frame on the stack is called with the exception code, flags 0, its own frame address and the 32-bit segments;
  - this holds for an image with no SafeSEH table and without `IMAGE_DLLCHARACTERISTICS_NO_SEH`.
- **A frame outside the thread's stack** is not called, and the exception ends the process as unhandled with its own code (run 49922160311). The SEHOP and SafeSEH-table checks were not probed. They are recorded with the first slice that needs them (D1107).
- **Raw system-call instructions from 32-bit code (amends D1107).** In each case, `Eip` points at the instruction, and the child's handler chose its exit code (`0x77`):
  - `int 0x2e` and `syscall` raise `STATUS_ILLEGAL_INSTRUCTION` (`0xC000001D`) with no parameters;
  - `int 0x80` and `sysenter` raise `STATUS_ACCESS_VIOLATION` with two parameters: 0 (read) and `0xFFFFFFFF`.
  - minwine raises the same records. D1107's Syscall User Dispatch path covers `int 0x80`, `sysenter` and `syscall`. `int 0x2e` arrives as a #GP (`SIGSEGV`) whose faulting instruction is `CD 2E`, and it is turned into `STATUS_ILLEGAL_INSTRUCTION`, not into the access violation that D1107's "goes through the fault path" would give.

## The transition page (amends D1106)

In a process whose exe is i386:
- The page at `0x7FFD_0000` (`nt_types::layout::GATE_PAGE`) is the **transition page**. No 64-bit gate page is mapped. D1106 already rules out 64-bit guest code in such a process (no 64-bit ntdll is loaded), so nothing would call the 64-bit gate.
- Using one fixed page instead of two keeps one more page of the 2 GiB free. Windows leaves `0x7FFD_0000` free, so the page takes one 64 KiB slot that a program could otherwise allocate. A program that asks for that exact address gets `STATUS_CONFLICTING_ADDRESSES`, as for any reserved range.
- **Its first 4 bytes** hold the address of the 32-bit entry, as a `u32`. The 32-bit DLLs call through that word with D1107's convention (ECX holds the `RawCall`'s address, EAX returns the status). On x64 the same page's first 8 bytes hold the 64-bit gate's address, so guest-common's `gate_call` reads one word of its own pointer width at the same address.
- **The 32-bit entry** begins with a far jump (`0xEA`) to selector `0x33`, as Windows' transition does. The TEB32's `WOW32Reserved` and the 32-bit ntdll's `Wow64Transition` export both hold the entry's address. Only those first bytes match Windows. Windows' ntdll passes the system-call number in EAX and the arguments on the stack, while minwine passes a `RawCall` in ECX. A program that calls `WOW32Reserved` itself, with Windows' convention, is not supported; no target program is known to do so.
- The rest of the page holds the 64-bit stubs of D1107 (the jump on into `sys`, and the "back to 64" return of a thread's first entry). Their exact offsets are written into `docs/abi.md` with the slice that maps the page.
- The page is mapped read and execute, before 32-bit code runs, as D1106 says. A 64-bit process keeps the gate page, unchanged.

## Rules out

- Two fixed pages near 2 GiB in an i386 process (D1106's gate page plus a separate transition page).
- Keeping Windows' `Wow64Transition` calling convention (system-call number in EAX, arguments on the stack) in minwine's 32-bit ntdll: it would need a second decoder for each call, beside D1107's `RawCall` one.
- Raising an access violation for `int 0x2e`.
- Reporting `SysWOW64` as the folder of system DLLs in module paths.
