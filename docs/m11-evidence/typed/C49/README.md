# C49

Run 52382549826 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included.

shlwapi's self-checking cases as they are after runs C46 to C48. `m11_b_p17_assoc_learn` and `m11_b_p17_ui_learn` in both
widths, `m11_b_p17_strings_learn`, `m11_b_p17_paths_learn`, `m11_shlwapi_closed_key` in both widths and
`m11_shlwapi_races` pass. `m11_shlwapi_utf8` fails in the texts 3 to 6, as in C46: minwine keeps the letters after a
broken character on purpose. `app-name-file without COM` is 0x80070490: the name of a program without a description
needs COM on Windows.
