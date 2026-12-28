# Native run C17 of the typing work

Run 52185622372 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit d572714e3 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_state_probe6` and `m11_wow64_crt_state_probe6`: characters of more bytes than one in `scanf` and
  `printf`, sets with a size before them, buffers that are too small when a character ends `printf` early,
  surrogates on wide streams, the multibyte fills by every count, months out of range in the last years, characters
  that the text cuts. Part 2 ends in ucrtbase with a fault in `<%.1hs>` of a character that the precision cuts; what
  follows it is asked again in C18.
- `m11_crt_repairs` and `m11_wow64_crt_repairs`: the self-checking case of D1463's repairs. Every line holds.
- `m11_os_twins_native`: the lines of `m11_os_twins` that Windows can answer, after C16's corrections. The lines it
  refuses are those in which Windows ends with a fault or calls the handler twice, and the first use of the twins'
  wide environment, which that program has behind it.
- `m11_b_p01_ucrt_learn` and `m11_b_p01_wow64_ucrt_learn`: three lines that came from Learn are wrong about Windows
  (`text.blank`, `temp.both_bad`, `temp.both_bad_wide`), and in 64 bits the two about forwarders, which are ours.

What follows from it is in the decisions that name this run.
