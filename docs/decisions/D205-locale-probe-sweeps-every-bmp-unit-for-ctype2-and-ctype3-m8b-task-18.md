# D205. Locale probe sweeps every BMP unit for CTYPE2 and CTYPE3 (M8b Task 18)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-06. D192's probe added sampled CTYPE2/CTYPE3 masks, but
those 26 sample units cannot establish the classification data. The locale
probe now calls GetStringTypeW for every code unit 0x0000 to 0xFFFF, once for
CTYPE2 (kind 2) and once for CTYPE3 (kind 4). Each call is wrapped in the
existing SEH capture. Consecutive units with the same (ok, exception, mask) print
as one `CTYPE2 RUN from= to= ok= exception= mask=` or `CTYPE3 RUN ...` line.

This is observation only. No runtime behaviour changes: CTYPE2 and CTYPE3 still
return 120 (open, D177/D204). The probe's expected values remain none. Nothing
here is a Windows observation until the `locale-time-probe` workflow runs and its
artifact is read. The earlier CTYPE output lines (D192) are unchanged, and
run-42215027991 remains the record of the sampled masks.

The probe was cross-built with the README's llvm-mingw command (-Werror, exit
0). Its only static import is KERNEL32.dll. The build log is
target/m8b/task18/bmp-sweep/build.log.
