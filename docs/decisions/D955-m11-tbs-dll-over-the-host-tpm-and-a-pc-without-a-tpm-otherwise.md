# D955. tbs.dll over the host's TPM 2.0, and a PC without a TPM otherwise

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** D1420
- **Superseded by:** —

minwine has its own tbs.dll (TPM Base Services) over the host's real TPM 2.0. A TBS context is a handle to a new NT device, `\Device\TPM`, which the NT layer opens on the host's in-kernel resource manager `/dev/tpmrm0`. Commands go to the chip as they are, and the firmware's TCG event log comes from securityfs (`/sys/kernel/security/tpm0/binary_bios_measurements`). When the host's TPM cannot be used, because the host has none or because this user may not open the device or its log, the device does not open and tbs.dll answers as Windows does on a PC without a TPM: `TBS_E_TPM_NOT_FOUND`. Nothing is invented. That is the normal state for most users. The runtime writes one informational line per process; `minwine doctor` has an optional `tpm.device` check that no profile needs. Each mentions group membership only as an optional hint. The exports are `Tbsi_Context_Create`, `Tbsi_GetDeviceInfo`, `Tbsi_Get_TCG_Log`, `Tbsip_Context_Close` and `Tbsip_Submit_Command`. The rest of tbs is absent. No dependency is added.

**Context.** God of War Ragnarök (Steam app 2322010) loads the PS PC SDK runtime, `PsPcSdk.dll`. It imports `Tbsi_Context_Create`, `Tbsi_GetDeviceInfo`, `Tbsi_Get_TCG_Log` and `Tbsip_Context_Close` from tbs.dll, and the SPN functions of D956 from ntdsapi.dll. minwine had neither DLL, so the runtime did not load, and the game showed "PlayStation(R) PC SDK Runtime is missing" (run `crypt8`, `target/gowr-work`). Its disassembly shows two things:
- **Its use of the TPM.** At `0x1801a1ae0` it creates a context with `TBS_CONTEXT_PARAMS2 {version 2, includeTpm12 | includeTpm20}`. On failure it sets a flag and goes on: a missing TPM is a case it handles. On success it reads the log into a 256 KiB buffer, then closes the context.
- **That this is not attestation.** Nothing in this path sends commands. No native run observed tbs.dll.

The user made two calls about the host TPM:
- **2026-12-17: "Use the host TPM".** At the time, the user's account could not open `/dev/tpmrm0`, which is root:tss mode 0660.
- **Later the same day.** After adding themself to tss, the user said not every user can be asked to do that. minwine must therefore behave without a TPM. That path is the primary one, and the doctor check and the log line are informational, not errors.

**What is observed and what is inferred.**
- **Learn's documented answers.**
  - `Tbsi_Context_Create`:
    - `TBS_E_TPM_NOT_FOUND` when there is no TPM or its version is not the one asked for.
    - Version 1 parameters ask for a TPM 1.2.
  - `Tbsi_GetDeviceInfo`:
    - The size must hold four `UINT32`s.
    - `TBS_E_BAD_PARAMETER` and `TBS_E_TPM_NOT_FOUND`.
  - `Tbsi_Get_TCG_Log`:
    - A zero length returns the size, and a NULL buffer is allowed only then.
    - On failure the length does not receive a value.
    - `TBS_E_INTERNAL_ERROR` when the platform gives no log.
  - `Tbsip_Submit_Command`:
    - Locality zero only, and the five priorities.
    - `TBS_E_INSUFFICIENT_BUFFER` with `*pcbResult` set to the size needed.
  - `Tbsip_Context_Close`: `TBS_E_INVALID_CONTEXT`, and the context's objects are flushed.
- **Inferred (D955's choices).**
  - Argument checks:
    - The order of the argument checks.
    - A NULL `phContext` gives `TBS_E_INVALID_OUTPUT_POINTER`.
    - An unknown context version gives `TBS_E_INVALID_CONTEXT_PARAM`.
    - A NULL log buffer with a nonzero length gives `TBS_E_BAD_PARAMETER`.
    - A command over 4096 bytes (the kernel's `TPM_BUFSIZE`) gives `TBS_E_BUFFER_TOO_LARGE`.
    - A host error on a command gives `TBS_E_IOERROR`.
  - Limits: 64 contexts at most (`TBS_E_TOO_MANY_TBS_CONTEXTS` past them).
  - `TPM_DEVICE_INFO` fields:
    - `structVersion` is 1. Learn's member text says "TPM_VERSION_20", which reads as a copy error.
    - `tpmInterfaceType` is taken from the Linux driver's name: TIS/CRB gives `TPM_IFTYPE_HW`, SPI/I2C gives `SPB`, the firmware TEE TPM gives `TRUSTZONE`, and vtpm gives `EMULATOR`. Learn calls this member reserved.
    - `tpmImpRevision` is 0.
  - `requestRaw` is ignored: every context sends commands raw.
  - Any user-mode TBS context is allowed, with none of Windows' command blocking (TBS group policy).
  - minwine's device ABI is its own, recorded in `docs/abi.md`:
    - the name `\Device\TPM`;
    - its three IOCTL codes;
    - the 16-byte information record.
- **Observed on this host, under minwine.** The conformance case `m11_tbs_ntdsapi` passes in both states:
  - With the user outside tss: "no TPM".
  - With the tss group (`newgrp tss`; the host has no `sg`): "TPM usable", a `TPM2_GetRandom` round trip and the whole event log.

**How it is built.**
- `crates/sys/src/tpm.rs` holds the host files, as safe std code:
  - the paths;
  - the open of the device and the log;
  - the description from sysfs;
  - one command write and read.
- `crates/nt-types/src/tpm.rs` holds the device name, codes and record layout.
- `crates/nt-layer/src/tpm.rs` handles the open and the three codes, which run on the blocking executor under the file's I/O lock:
  - An open that fails with `EACCES`/`EPERM` gives `STATUS_ACCESS_DENIED`.
  - Any other failure gives `STATUS_OBJECT_NAME_NOT_FOUND`.
  - A TPM handle is not passed to a child process (as a HID handle is not, D942).
- `crates/tbs-core` holds the TBS rules. It is no_std and tested on the host.
- `guest-dlls/tbs` holds the exports over our ntdll. Its base is `0x3FF8_4700_0000`.
- The runtime installs the host's paths in every process.
- `crates/platform` probes the device and the log without sending a command.

**Rules out.**
- Faking a TPM, inventing an event log or values, or softening an error into a success.
- A TPM 1.2 path. Linux's `/dev/tpmrm0` is TPM 2.0 only, so a 1.2 chip reads as no usable TPM.
- Changing host groups, udev rules or permissions. minwine only reports the state: the user decides whether to join the group (`sudo usermod -aG tss $USER`, then log in again).
