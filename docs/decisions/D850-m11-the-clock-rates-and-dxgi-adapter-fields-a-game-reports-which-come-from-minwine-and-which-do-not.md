# D850. M11: the clock rates and DXGI adapter fields a game reports, which come from minwine and which do not

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

TLOU Part I's log shows a CPU "Base/Max/Ref Frequency" of 0 and a DXGI
adapter with `SubSysId` 0, `Revision` 0 and `DedicatedSystemMemory` 0.
None of these is changed: the CPU rates are not an answer of a Windows
API, and the DXGI fields are DXVK's, with no configuration that sets them.
This entry records where each value comes from, so they are not chased
again.

## CPU frequencies

- **Where the game takes them.** The same log block prints the CPUID vendor
  string and feature flags. Base, maximum and reference (bus) frequency are
  the three values of CPUID leaf `0x16` (Intel SDM, AMD APM). minwine does
  not intercept CPUID: the guest executes it on the host CPU.
- **On this host.** The development host's CPU (an AMD Zen 5 desktop part)
  reports a highest basic leaf below `0x16`, so the leaf does not exist and
  the game prints 0. Bare-metal Windows on the same CPU would print 0 too
  (inferred: the instruction's answer does not depend on the OS; not
  observed on Windows).
- **What Windows APIs answer, and minwine with them:**
  - `CallNtPowerInformation(ProcessorInformation)`: host-filled since D778
    (nominal, limit and current MHz from `cpufreq`/CPPC). The guest program
    `m11_gpu_driver.c` now checks it succeeds with a nonzero maximum and a
    current rate within the limit.
  - `QueryPerformanceFrequency`: 10 MHz, the value Windows 10 and later
    report on current hardware, not a host clock rate.
  - `HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\<n>\~MHz`: minwine
    has no `HARDWARE\DESCRIPTION` tree. Its value layout and units are not
    documented by Microsoft; it is left open rather than invented.
- No fixed number is added anywhere: a CPU without leaf `0x16` stays 0, as
  on Windows.

## DXGI adapter fields

DXVK 3.2.1's `DxgiAdapter::GetDesc3` (`src/dxgi/dxgi_adapter.cpp`) sets
`SubSysId`, `Revision` and `DedicatedSystemMemory` to 0 unconditionally.
Its options (`src/dxgi/dxgi_options.cpp`) override only the vendor id, the
device id, the description, the memory limits and the hiding of NVIDIA and
AMD/Intel GPUs. So:

- **`SubSysId` and `Revision` 0** are a known limit of DXVK, not of
  minwine. DXVK is used unmodified (D89), so it is not patched. A program
  that needs them can read them from the display class key (D845) or
  `D3DKMTQueryAdapterInfo(PHYSICALADAPTERDEVICEIDS)` (D849), which carry the
  card's values.
- **`DedicatedSystemMemory` 0** matches what Windows typically reports for a
  discrete AMD or NVIDIA card (inferred from published DXGI and dxdiag
  dumps; not observed on a native run). It is left as it is.
- An integrated GPU's 512 MiB of dedicated video memory is DXVK's own
  answer for a GPU that shares system memory.

## Documented, inferred, not observed

- **Documented:** CPUID leaf `0x16`'s meaning; DXVK 3.2.1's source; the
  `PROCESSOR_POWER_INFORMATION` layout (D778).
- **Inferred:** that Windows on this CPU prints 0 too; that Windows
  reports `DedicatedSystemMemory` 0 for these cards.
- **Not observed:** no native run on this CPU or on AMD/NVIDIA hardware.
