# D19. Initial corpus (M0)

- **Status:** active
- **Recorded:** —
- **Milestone:** M0
- **Amended by:** —
- **Superseded by:** —

There are ten programs, chosen by the user and listed in `tests/corpus/manifest.txt`. Between them they cover every CRT flavor:

| flavor | programs |
|---|---|
| dynamic UCRT | hexyl, jq 1.7.1, xz |
| `msvcrt.dll` | zstd, 7za, Lua 5.4.8 (with its own `lua54.dll`) |
| static CRT | ripgrep, fd, sqlite3 |
| no CRT | gojq (Go) |

All are x64 console images with no delay imports. The manifest gains a `static` flavor and a `member` column (the path inside the downloaded archive), so every file can be re-fetched and checked with `sha256sum -c`.

rg, fd and sqlite3 statically import `CreateProcessW`, which only opt-in features reach. Corpus runs must not use those features (plan §1: no child processes). 7za imports user32 and oleaut32.
