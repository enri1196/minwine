# D991. NtCreateUserProcess launches through the CreateProcess path, and a DLL may be the main image

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine's ntdll exports `NtCreateUserProcess` and `ZwCreateUserProcess`.
The call is syscall 194, a `Local` call.

- **Decoding.** `nt_abi::local::decode_create_user_process` turns its
  eleven arguments into the same launch request that `MinwineCreateProcess`
  carries (D278).
- **Launching.** The runtime starts the child with `launch_image`, the
  body of `Runtime::launch`, with one difference: the image may be a DLL.
- **The DLL case.** The child loads a DLL main image the way it loads an
  exe: its imports, without a `DLL_PROCESS_ATTACH` for itself. Its initial
  thread starts at the image's entry point as `RtlUserThreadStart(entry,
  PEB)`. The DLL's entry therefore runs with the PEB as its first argument,
  and its return value is the thread's exit code.
- **The bootstrap.** It carries this as `thread_flags` bit 1
  (`THREAD_DLL_IMAGE`), and `Modules::allow_dll_main_image` lets
  `load_exe` accept a DLL. `CreateProcessW` (`MinwineCreateProcess`) still
  refuses a DLL with `STATUS_INVALID_IMAGE_FORMAT`, as Windows'
  `CreateProcess` does.

## The checks, in order

1. The two handle outputs.
2. **`PS_CREATE_INFO`:**
   - NULL is `STATUS_ACCESS_VIOLATION`;
   - a `Size` other than 0x58 is `STATUS_INVALID_PARAMETER`.
3. **The `PS_ATTRIBUTE_LIST`** (more than 64 attributes is
   `STATUS_INVALID_PARAMETER`). These attributes are read:
   - the image name (0x20005);
   - the client id (0x10003);
   - the handle list (0x2000B);
   - the parent process, when it is the current process (0x60000);
   - the priority class (0x20008) and the error mode (0x20009), which
     have no effect here.

   Any other attribute is `STATUS_NOT_SUPPORTED`.
4. **The image name:**
   - none is `STATUS_INVALID_PARAMETER`;
   - a name without the `\??\` prefix is `STATUS_NOT_SUPPORTED`;
   - `\??\` alone is `STATUS_OBJECT_NAME_INVALID`.
5. **The process parameters:**
   - NULL, or a block without `RTL_USER_PROC_PARAMS_NORMALIZED`, is
     `STATUS_INVALID_PARAMETER`.
6. **The flags:**
   - undefined `ProcessFlags` or `ThreadFlags` bits are
     `STATUS_INVALID_PARAMETER`;
   - defined bits minwine does not do are `STATUS_NOT_SUPPORTED`.
   - Accepted are breakaway (1), no-debug-inherit (2) and inherit-handles
     (4) for the process, and suspended (1) and hide-from-debugger (4)
     for the thread.
7. **The object attributes.** A name in either is
   `STATUS_OBJECT_NAME_INVALID`. `OBJ_INHERIT` makes that handle
   inheritable.
8. **Taken from the parameters.** The command line, the current
   directory (it must not be empty) and the environment are copied in.
   - A NULL environment is an empty block.
   - A block without its double NUL is `STATUS_INVALID_PARAMETER`.
   - `RuntimeData` becomes the C runtime's data (D674 item 7).
   - `WindowFlags` and the three standard handles are passed on.
   - `ConsoleHandle`'s markers become `DETACHED_PROCESS`,
     `CREATE_NEW_CONSOLE` and `CREATE_NO_WINDOW`.

**On success:**

- both handles are written, with all access;
- `PS_CREATE_INFO.State` is `PsCreateSuccess` (6), and the rest of the
  union is zero: `OutputFlags` 0, and no file or section handle;
- the client id, when asked for, gets the child's process and thread ids.

**On failure**, nothing is written: `State` stays 0.

## Why

The PS PC SDK packer calls `NtCreateUserProcess` through a raw `syscall` on
`runtime.dll` itself, a DLL (runs am95 to am97 under minwine, D986). It
passes:

- `ProcessFlags` 4 and `ThreadFlags` 0;
- both accesses 0x2000000;
- no object attributes;
- normalized parameters;
- a 0x58-byte `PS_CREATE_INFO` in its initial state;
- one attribute, the image name.

## Observed on Windows 26100

Native run 50495258775 of `m11_pspc_ntcalls_probe`
(`docs/m11-evidence/pspc-ntcalls/run-50495258775/`) showed these results.

**With the packer's arguments, on System32 `version.dll`, on
`m11_mapdll_lib.dll` and on an exe:**

- status 0, `State` 6, `OutputFlags` 0, and both handles set.
- **The exe child** exits with its own code (0x42).
- **The DLL children's initial thread** exits with 0x1.
- **The `m11_mapdll_lib.dll` child** exits 0x1.
- **The `version.dll` child** was still running after 5 s.

**Bad arguments:**

- a NULL `PS_CREATE_INFO` is `STATUS_ACCESS_VIOLATION`;
- `Size` 0x50 is `STATUS_INVALID_PARAMETER`, with `State` 0;
- an empty attribute list is `STATUS_INVALID_PARAMETER`, with `State` 0;
- parameters without the normalized flag are `STATUS_INVALID_PARAMETER`,
  with `State` 0, for a DLL and an exe;
- no handle is written on any failure.

## Inferred, not observed

- **How a DLL's initial thread runs.** It runs the entry point as an exe's
  would, with the PEB as its first argument, so `DllMain` returns TRUE
  (1). The probe saw only the exit code 0x1.
- **Why the `version.dll` process outlived its initial thread.** Likely the
  loader's parallel-load worker threads, which `version.dll`'s imports would
  start; the sibling DLL imports less.
  - minwine has no such workers. The process ends with its last thread,
    and the `version.dll` child exits 0x1.
  - The conformance case accepts either line. This is a recorded
    difference.
- **The flag and attribute numbers** are phnt's.
- **The refusals not in the probe** are minwine's choice for what it does
  not implement: another parent process, unknown attributes, a non-`\??\`
  image name, and named object attributes.
- **Handle access.** Windows grants the access asked for (0x2000000,
  `MAXIMUM_ALLOWED`, is all access). minwine grants all access whatever is
  asked.
- **The success union.** Windows fills more of it (the image's file and
  section handles when asked, the parameters' address and the PEB's).
  minwine leaves it zeroed. The probe observed only `OutputFlags` 0.

## Consequences

- D278 is amended: a child's bootstrap may carry `THREAD_DLL_IMAGE`, and a
  DLL may be the child's main image when `NtCreateUserProcess` asks for it.
- The launch shares everything else with `CreateProcess`: handle
  inheritance, consoles, the standard handles and the bootstrap.
