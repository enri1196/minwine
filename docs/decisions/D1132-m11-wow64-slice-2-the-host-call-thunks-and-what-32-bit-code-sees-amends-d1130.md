# D1132. M11 WoW64 slice 2: the host call thunks, and what 32-bit code sees (amends D1130)

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** D1134, D1135, D1143, D1151, D1152, D1222, D1645
- **Superseded by:** —

**Decision.** A system call from 32-bit code reaches the ordinary x64 handler through a thunk in nt-abi's `wow64` module, as Windows' wow64.dll does:
- the thunk widens each argument structure into a per-thread thunk area;
- it points the call there;
- once the handler returns, it narrows the outputs back into the caller's memory.

Slice 2 converts the calls and information classes the 32-bit ntdll, kernelbase and kernel32 make, and applies the remaining D1128 rules:
- System32 redirection;
- the registry's 32-bit view;
- the environment;
- the system information;
- no alignment faults.

It also lays out static TLS and the loader lists for 32-bit code, and starts 32-bit child processes. It replaces D1130's per-call IOSB scratch (`TebBlock.wow64_io_status`) and its rule that every other call fails. The self-checking case `m11_wow64_kernel32` covers it against native runs 49922160311 and 49924811442 (`docs/m11-evidence/wow64/`).

This was decided autonomously while the user was away, under their instruction of 2026-12-17 to carry WoW64 through to real 32-bit installers. It is flagged for review in the pull request.

## The thunk area

- **Placement.** Each thread's TEB allocation grows to `TEB_BLOCK_SIZE`. Its thunk area starts at TEB64 + `0x4000` (after the TEB64 and the TEB32 at `+0x2000`) and is `0x4_0000` bytes, 16-aligned.
- **Use.** Only the thunks write it, from its start on every call. Nested calls cannot happen: a thread is in one system call at a time.
- **Full area.** A conversion that does not fit fails with `STATUS_INSUFFICIENT_RESOURCES`. Nothing is truncated.

## Arguments

Each call has a shape per argument in nt-abi (`A`):
- **Plain value:** it passes as it is.
- **Handle out:** it is written as 8 bytes in the area and narrowed back.
- **Pointer-sized in/out (`SIZE_T`, `PVOID`):** it is widened and narrowed.
- **`OBJECT_ATTRIBUTES32` and its `UNICODE_STRING32`:** widened, with the root handle sign-extended.
- **`IO_STATUS_BLOCK32`:** the handler writes an x64 block in the area, which is copied back truncated.

A pointer the thunk cannot read (NULL, misaligned, unmapped) passes on as it is, so the handler answers with Windows' status.

Information classes whose layout differs are converted one by one, using `Wow64Struct::convert`, which `abi_struct!` generates for every dual-layout structure:
- process: basic (with the PEB32), `ProcessWow64Information` (the PEB32 for this process), image names, debug port and object;
- thread: basic (with the TEB32), name, start address, impersonation token, affinity;
- system: basic, emulation basic, logical processors, range start;
- memory: basic, mapped file name;
- object: name and type;
- section basic;
- token: user, integrity level, groups, restricted SIDs, logon SID, owner, primary group, default DACL, linked token;
- file: the rename and link classes (a root handle) and the completion classes (a port and a key) on set;
- mutant owner (a `CLIENT_ID`).

A class that would need a conversion not written yet fails with `STATUS_NOT_IMPLEMENTED`, as do process lists, module lists and handle lists. A class whose layout is the same passes through. When such a buffer is not 8-aligned, the thunk moves it into the area and copies it back ("bounce"): 32-bit callers get no alignment faults, as `align.*` in run 49924811442 shows.

## Paths and the registry

- **File names.** `NtCreateFile`, `NtOpenFile`, `NtQueryAttributesFile`, `NtQueryFullAttributesFile` and `NtDeleteFile` rewrite an absolute name under `\??\C:\Windows\System32` or `\SystemRoot\System32` to SysWOW64. The exempt folders are left alone: `catroot`, `catroot2`, `driverstore`, `drivers\etc`, `logfiles` and `spool`. `Sysnative` becomes System32 (D1128).
- **Turning it off.** Redirection is off while the thread's `TlsSlots[8]` (`WOW64_TLS_FILESYSREDIR`, TEB64 `+0x14C0`) is nonzero. The thunk reads that slot on each call. `RtlWow64EnableFsRedirection(Ex)` sets it, and so do kernelbase's `Wow64DisableWow64FsRedirection`, `Wow64RevertWow64FsRedirection` and `Wow64EnableWow64FsRedirection`. A name relative to a root handle is not rewritten.
- **Registry view.** `NtCreateKey`, `NtOpenKey`, `NtOpenKeyEx` and `NtCreateKeyTransacted` from 32-bit code get `KEY_WOW64_32KEY` when they name no view. So 32-bit code sees D305's 32-bit view by default.
- **`KEY_WOW64_64KEY`.** In the nt-layer, a relative open that names `KEY_WOW64_64KEY` now leaves its root's 32-bit view. That is how a 32-bit `RegGetValueW(RRF_SUBKEY_WOW6464KEY)` reads the 64-bit `ProgramFilesDir`, and run 49924811442's `reg.hklm_create_64key` key is invisible to a default open.
- **Seed level 17.** It gives the 32-bit view its own keys:
  - `Wow6432Node\Microsoft\Windows\CurrentVersion`, with `ProgramFilesDir` `C:\Program Files (x86)`, the `(x86)` and `W6432` values, and the `Common Files` ones;
  - `Wow6432Node\Microsoft\Windows NT\CurrentVersion`, a copy of the 64-bit key's version values.

## The process

- **Environment.** A 32-bit process's environment block has `PROCESSOR_ARCHITECTURE=x86` and `PROCESSOR_ARCHITEW6432=AMD64`, and `ProgramFiles` and `CommonProgramFiles` name the `(x86)` folders (D1128 `env.*`).
- **System information.** `GetSystemInfo` reports architecture 0 and processor type 586, and `GetNativeSystemInfo` reports 9. `IsWow64Process` asks `ProcessWow64Information`. `IsWow64Process2` gives `0x14C` and `0x8664`. `GetSystemWow64Directory(2)` names SysWOW64; a machine other than i386 fails with error 160.
- **Loader lists.** The PEB32 gets `Ldr`. The loader data and entries are written in the i686 layout, with 4-byte `LIST_ENTRY`s and `UNICODE_STRING32` names, because only 32-bit code reads them in such a process. A DLL mapped from SysWOW64 is recorded under its System32 name, as Windows records it (`fs.kernel32_loaded_from`).
- **Static TLS.** A 32-bit image's TLS directory is laid out as on x64. The pointer array goes in the TEB32's `ThreadLocalStoragePointer` too, with 4-byte elements. This replaces D1130's refusal.
- **Children.** `CreateProcess` of a PE32 i386 exe starts a 32-bit child, which runs as a WoW64 process of its own. `IsWow64Process` on another process's handle still answers FALSE: the nt-layer keeps no machine per process yet.

## What stays unconverted

These fail with `STATUS_NOT_IMPLEMENTED` and a log line naming the call and this decision:
- APCs, `NtQueueApcThread`, and I/O with an APC routine;
- x86 `CONTEXT` calls;
- timer APCs;
- start contexts of 32-bit threads.

A file or pipe read or write that returns `STATUS_PENDING` from 32-bit code is logged: its status block is written when the I/O completes, to the area that held the x64 block, not to the caller's block. Overlapped I/O from 32-bit code therefore needs a later conversion. Synchronous I/O, which is what the installers in D874 do, is complete.

## What this rules out

- A second, 32-bit decoder per call where a widening thunk works.
- Silently passing a 32-bit structure to an x64 handler.
- Silent success for a call or class that is not converted.
- Redirection or view rules applied anywhere but at the 32-bit call boundary.
