# D281. M9 Task 14: the status of a file named `.exe` that is not an image

- **Status:** active
- **Recorded:** 2026-11-13
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `CreateProcessW` on a file that is not an image gives the Windows error that native Windows Server 2025 gives, which the probe measured (run `43392278080`, evidence `docs/m9-evidence/task14-probe-r1-windows/`):

| File | Windows error |
|---|---|
| empty (0 bytes) | 193 (`ERROR_BAD_EXE_FORMAT`) |
| non-empty, with no `PE\0\0` signature at the offset its DOS header names (`e_lfanew`, at 0x3C): `MZ` alone, text of 12, 14 or 200 bytes, `MZ` with `e_lfanew` 0 or huge, `MZ` with no signature | 216 |
| a PE signature is present (x64 with no sections, ARM64, i386, a DLL) | 193 |

minwine's image check follows that order. An empty file gives `STATUS_INVALID_IMAGE_FORMAT` (193). A non-empty file without a PE signature at `e_lfanew` gives the new `STATUS_INVALID_IMAGE_NOT_MZ` (`0xC000012F`), which the error table maps to 216. Any other image that fails to parse keeps `STATUS_INVALID_IMAGE_FORMAT` (193), as before.

**Context.** Microsoft's documentation does not name the error for a file that is not an image, so the expectation in `m9_createprocess`'s `errors-not-an-image` check had been a guess (193). The native run that failed (`43391205740`, evidence `docs/m9-evidence/task14-r1-windows/`) returned 216. The probe then separated the cases above. The name of 216, `ERROR_EXE_MACHINE_TYPE_MISMATCH`, does not describe the behaviour: ARM64 and i386 headers give 193, so the code is not a machine-type check. The code is Windows's own and minwine reproduces it as observed.

**Consequences.**
- `m9_createprocess` checks two cases: `errors-empty-image` expects 193 and `errors-not-an-image` expects 216.
- The `NtStatus` value `0xC000012F` is minwine's choice of the NT status for this case. The observation fixes the Win32 error, not the NT status, and the mapping is in `rtl`'s table with a test.
- The probe covers twelve files. The boundary cases the table does not show (for example a valid signature followed by a truncated optional header, or a `.dll` extension) are not measured here. Any future change to this rule needs a native run first.

**Rules out.** Asserting 193 for every non-image file, and treating the name of 216 as a statement about machine type.
