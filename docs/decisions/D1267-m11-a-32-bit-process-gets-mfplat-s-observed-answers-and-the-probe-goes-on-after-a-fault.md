# D1267. M11: a 32-bit process gets mfplat's observed answers, and the probe goes on after a fault

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The first 394 lines of `m11_mfplat_probe`, the ones `m11_mfplat` checks, are the same in a 32-bit
process on Windows as in a 64-bit one. That was inferred in D1186, and is now observed: native run
51756426351 (`m11_wow64_mfplat_probe`, Windows Server 2025,
`docs/m11-evidence/wow64-games/run-51756426351/`) prints exactly the lines of the 64-bit run
50537807182. minwine prints them in both widths. This amends D1006 and D1186.

## The end of the run

The 32-bit probe ends with 0xC0000005 where the 64-bit one did, after `compressed.nv12_full`: at
`IMFMediaType::IsCompressedFormat` with a NULL result pointer. minwine's `E_POINTER` there stays,
as D1006 decided.

The probe now guards that call and the others with a NULL argument after it. One that faults
prints `access violation`, and a section that faults elsewhere prints `<section>.stopped`. The
probe then goes on, so that the next run reaches what no run has shown: `isequal.*`, `compare.*`
and `dm.*`. minwine's rules for those stay D1002's inferred ones until then.
