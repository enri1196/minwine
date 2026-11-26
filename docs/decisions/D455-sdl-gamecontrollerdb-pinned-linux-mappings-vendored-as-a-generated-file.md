# D455. SDL_GameControllerDB: pinned Linux mappings vendored as a generated file

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine pins the community SDL_GameControllerDB
(`https://github.com/mdqinc/SDL_GameControllerDB`, Zlib licence) at commit
`01af257a606ebec9b932f274129c383873bbda67` (2026-11-26), whose
`gamecontrollerdb.txt` is 616,066 bytes with SHA-256
`70215ee73f266b91e863fe42bd798bd5a1cee471932748c6660d9c9b97b96c7c` (its
`LICENSE`: 884 bytes, SHA-256
`97f35b302b361680ec1e891e95d2d52097bb95abff361434916d99dc1305f127`). A new
`cargo xtask gamepad-db [--check] [--commit <sha> --sha256 <hash>]` fetches
the file at the pinned commit, refuses it unless the hash matches, keeps
only the mapping lines whose `platform:` field is `Linux` (753 lines at this
pin) in their upstream order, and writes them to the generated file
`crates/sys/data/gamecontrollerdb-linux.txt` with a header naming the
source URL, commit, upstream hash, licence and the command. The licence is
copied beside it as `crates/sys/data/gamecontrollerdb-LICENSE.txt`. `sys`
embeds the generated file and adds its lines with `SDL_AddGamepadMapping`
when the gamepad part starts (D454). `--check` regenerates from the pinned
download and compares; updating the pin is the command with a new commit
and hash plus an amending decision. The user chose the pin (D452 item 4) and
the vendored Linux subset on 2026-11-26, and approved the download.

**Why vendored and filtered.** The data must be present for every build,
offline, and reproducible from a pinned source. A generated text file in the
repository does that without a build-time download; the Linux subset is the
only part SDL on Linux uses (SDL drops mappings for other platforms) and is a
third of the file (207,324 bytes). It is data, not a binary, and it is never
hand-edited (`claude.md` "Hard rules": the command regenerates it).

**Precedence.** SDL 3.4.20's built-in table is added at its default
priority, these lines at API priority, and `SDL_GAMECONTROLLERCONFIG` at
user priority (`SDL_gamepad.c` 94 to 96), so the pin overrides SDL's table
for the same GUID and the user's variable overrides both.

**What this rules out.** Fetching mappings at run time or at an unpinned
URL, committing the full multi-platform file, and hand edits of the
generated file.
