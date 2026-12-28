# C28

Run 52270732548 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from commit 2d60f8c63 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_repairs` and `m11_wow64_crt_repairs`: every line holds, those for the answers of C24 to C27 included.
- `m11_crt_state_probe14` and `m11_wow64_crt_state_probe14`: by what `_mbslwr` and its relatives map a single byte's
  case (the page of `_setmbcp`, which is the ANSI one at first, and not the locale; for a `_locale_t` its page), half a
  character in the strings and sets of the multibyte searches, and scans of numbers that end early: for ucrtbase an
  exponent without digits makes the whole no number, and a scan that ends without an assignment at the input's end is
  EOF; msvcrt drops the `e` and its sign. Every part ended with 0.

What follows from it is in the decisions that name this run.
