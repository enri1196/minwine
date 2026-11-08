# D107. M8b scope answers: math, locales, msvcrt.dll, the corpus (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Amended by D193 (ucrtbase names).

Answered by the user on 2026-10-27.

- **Math accuracy.** `core` on stable 1.97 has no `sqrt`, `floor`, `sin` or
  any other libm function, and the windows-gnu `compiler_builtins` exports
  none, so every math function is our own, in `crates/crt`. Results must be
  within 1 ulp, checked on the host against glibc's libm over edge cases
  and many random inputs. Functions IEEE 754 or C specify exactly are exact:
  `sqrt` (the `sqrtsd` instruction), `fma`, `floor`, `ceil`, `trunc`,
  `round`, `nearbyint`, `rint`, `fmod`, `remainder`, `frexp`, `ldexp`,
  `modf`, `fmin`, `fmax`, `fdim`, `copysign` and `nextafter`. A function
  where 1 ulp is impractical (Bessel functions near their zeros) gets a
  documented bound in its own entry. Algorithms come from the literature,
  and polynomial coefficients are derived by our own documented tooling,
  not copied from fdlibm, musl or glibc. The oracle's math is Wine's, not
  Windows', so goldens print math results rounded (`%.15g`).
- **Locales.** `setlocale` accepts `"C"`, `""` (the user default,
  `English_United States.1252`, consistent with the ANSI code page 1252 of
  D48) and the code-page forms `.1252`, `.UTF-8`, `.UTF8` and `.utf8`. Any
  other name returns NULL, which is valid Windows behaviour and visible.
  The "C" locale's multibyte and ctype behaviour above 0x7F is checked
  under the oracle.
- **msvcrt.dll** is part of M8b, after the ucrtbase core: zstd, 7za and
  Lua (4 of the 11 corpus binaries) need it. It is our own DLL with its own
  state (heap, `errno`, the public `_iob` layout of 48-byte `FILE`s, legacy
  printf formats), reusing `crates/crt`, at the preferred base
  `0x3FF8_0500_0000`. Only the functions the corpus imports move to M8 in
  `api/scope.txt`, and `msvcrt.dll` leaves `docs/known-dlls.txt` when ours
  ships. It gets its own entry when work starts.
- **Corpus growth.** Programs are proposed by the agent and approved by the
  user before anything is downloaded, across the CRT flavors. The corpus
  runner, its run descriptions and the oracle goldens are decided with
  that list.
