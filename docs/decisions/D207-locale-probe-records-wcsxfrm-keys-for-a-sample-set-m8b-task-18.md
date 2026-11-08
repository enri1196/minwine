# D207. Locale probe records wcsxfrm keys for a sample set (M8b Task 18)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-06. The earlier native run (D204, run 42213276670) recorded
wcsxfrm keys for three English-US strings only, which cannot establish the
collation keys. The locale probe now calls ucrtbase's wcsxfrm under the explicit
English_United States.1252 collation locale for 40 strings: the empty string,
ASCII letters and digits, case pairs, accented and German sharp-s and AE forms,
Greek, Cyrillic, CJK, fullwidth and circled forms, punctuation and currency.
Each line prints the input code units, the required length (NULL destination),
the returned length and the key code units.

Observation only. wcsxfrm stays an identity transform until the observed keys
are read and an implementation decision is recorded. The probe holds no expected
values. Nothing here is a Windows observation until the `locale-time-probe`
workflow runs and its artifact is read.

The probe was cross-built with the README's llvm-mingw command (-Werror, exit 0);
its only static import is KERNEL32.dll. The build log is
target/m8b/task18/bmp-sweep/build-xfrm.log.
