# Native run C16 of the typing work

Run 52183073280 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit fb89d1556 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_state_probe5` and `m11_wow64_crt_state_probe5`: the texts of both runtimes. What the conversions between
  characters and bytes do with a character that the locale has not, with half a character and with too little room;
  what `printf` and `scanf` make of the same; what `_strerror`, `_strerror_s` and their wide forms write in a small
  buffer; `getenv_s` and `_dupenv_s` with missing arguments; the multibyte fills with a character that is none.
  Each part is a process of its own. Part 9 ends with a fast fail (0xC0000409) in ucrtbase's `_strerror_s` with a
  message and three units of room.
- `m11_crt_repairs` and `m11_wow64_crt_repairs`: the self-checking case of D1463's repairs. The 64-bit form passes.
  In the 32-bit form "exit beside a thread in a DllMain" was wrong: the test called ntdll's loader functions as
  `cdecl`, and they are `stdcall`. That is corrected after this run and asked again in C17.
- `msvcrt_locale_time` and its 32-bit form: the four lines about msvcrt's own `localeconv` are wrong about Windows.
- `m11_os_twins_native`: the lines of `m11_os_twins` that Windows can answer. What it says against an expectation
  is applied to `m11_os_twins`; the lines where Windows ends with a fault stay as our documented errors.

What follows from it is in the decisions that name this run.
