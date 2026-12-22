# D1043. M11: Steam's file paths converted both ways, over a generic path map of the host extension call (amends D787, D788, D817, D837, D915, D1036, D1039, D1040)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1047, D1057
- **Superseded by:** —

The Steam bridge converts file names. A name a game gives (`path-in`) reaches
the client as the host path it names. A path the client writes
(`path-out:<n>`) or returns (`host-path`) reaches the game as the DOS path the
process has for it. The core gives every host extension a generic `PathMap`
for this and knows nothing of Steam. This is slice S5 of
`docs/steam-bridge-plan.md` (its conversions C2 and C3).

## The core hook

- `runtime::extension::Call` has a field `paths: &dyn PathMap`, with
  `host_path` (absolute DOS name to host path) and `dos_path` (absolute host
  path to DOS name). `docs/abi.md` lists their statuses.
- **The NT layer already had both conversions** (D833). Its only change is an
  accessor, `NtLayer::vfs()`.
- **No lock is held while the client is called.** Each call of the map takes
  the NT-layer lock only to clone the `Arc<Vfs>`, does its host work without
  it, and returns. The Steam engine converts before and after the client's
  call, never during it, and holds no lock of its own meanwhile.

## C: or Z:, and one form

A game compares paths from Steam with its own module's path, so both must have
the same text. `dos_path` gives the form `minwine run` gives the program's
module path:

- links are resolved first, as far as the path exists; what does not exist
  keeps its name;
- `C:` inside the prefix, `Z:` outside, also for a library linked into the
  prefix;
- the host's own case, backslashes, no separator at the end but a drive's root.

## The rules

- **`path-in`.** The guest makes the name absolute with
  `RtlGetFullPathName_U` on the calling thread, so its own current directory
  counts. The buffers are on the heap: a name can have 32766 units.
  - The host finds existing components without regard to case and keeps the
    others, so a file that is not there yet has a path.
  - NULL stays NULL and an empty name empty.
  - A drive that is not mapped, a UNC name, a device or a name that is too
    long is logged once, without the name, and the method returns 0 uncalled.
  - Invalid UTF-8 becomes U+FFFD, as `RtlUTF8ToUnicodeN` makes it.
- **`path-out:<n>`.** The client writes a host buffer of 4096 bytes. The guest's
  buffer gets the DOS path in UTF-8. The semantics are the client's own
  (observed, below), over the converted text: a short buffer is cut and
  terminated, a `u32` counts the whole path and its NUL, a failed call writes
  nothing.
- **`host-path`.** One string per client string, at most 4096, at an address
  that never moves and is never freed, because a game keeps the pointer. A
  game reads it in place (D89). Past the limit the method returns NULL and logs
  once.
- **`GetLocalFileChange`** (`local-file-change`) gives an absolute name as
  `host-path` does. An API name stays as it is. D915 returned NULL.

## The slots

| interface | methods |
|---|---|
| SteamInput005, 006, 007 | `SetInputActionManifestFilePath` (in); the four glyph functions (string) |
| SteamController006, 008 | `GetGlyphForActionOrigin` (both), `GetGlyphForXboxOrigin` (008) |
| SteamUser017, 019, 021, 023 | `GetUserDataFolder` (out, `bool`) |
| SteamApps006, 008, 009 | `GetAppInstallDir` (out, `u32`); 008 and 009 `GetFileDetails` (in) |
| SteamRemoteStorage014, 016 | `UGCDownloadToLocation` (in); 016 `GetLocalFileChange` |
| SteamUtils007, 009, 010, 011 | `CheckFileSignature` (in) |

No line uses the tags `needs-c2` or `needs-c3` any more. The kind `path`
(D788) is gone. `path-in-array` waits for the slices that need it (S11, S16).

## Sources

- **Valve's reference** gives the prototypes. It calls `GetFileDetails`' name
  "the absolute path and name to the file", wants an absolute path for the
  action manifest, says `GetAppInstallDir` returns the bytes copied, and shows a
  `C:\` path for a glyph. It says nothing of how `CheckFileSignature` reads its
  name, or of short buffers.
- **Proton 11.0's lsteamclient** was read for behaviour only. It converts the
  same methods, but for `GetLocalFileChange`, whose name it returns unconverted.
  It passes relative names on with their separators changed.
- **The Linux client, observed 2026-12-22** by a native read-only program as
  Spacewar:
  - `GetAppInstallDir` returns the path's length plus one whatever the buffer
    holds, also for NULL or a size of 0. An unknown app gives 0 and leaves the
    buffer. An app that is not installed still has a folder name.
  - `GetUserDataFolder` is false for a size of 0. A short buffer is cut,
    terminated and true.
  - Glyph pointers stay the same from call to call.
  - `CheckFileSignature` and `GetFileDetails` gave the same answer for every
    form of name as Spacewar, which has no signatures and no files here. So how
    the client reads a relative name is **not known**.
- **Chosen, not observed:** an absolute host path for every form of name. A
  relative name means the game's current directory on Windows, and the client's
  own process directory is not that. This replaces D788's rule that only a
  bare name passes.

## Runs

- **`steam-check` and `steam-check --bridge`, 2026-12-22:** pass, all 46
  versions and 21 checks. The two new ones:
  - `apps.install-dir`: the folder of an installed app is a DOS path with the
    right count, a short buffer is cut as the client cuts it, and the folder
    opens and `GetFinalPathNameByHandle` gives the same text.
  - `input.glyph`: a PNG glyph and an Xbox glyph are DOS paths, the same
    pointer twice, and the files open. In the native run the Xbox glyph's file
    was missing, because the client was loaded through the `~/.steam/sdk64`
    link and derives the folder from that name. minwine loads it by its
    resolved path (inferred as the reason).
- **The module path** (one run, by hand): a small program placed by a private
  bind mount in an installed game's library folder found its own
  `GetModuleFileName` and its current directory below `GetAppInstallDir`'s
  answer, same text.
- **Clair Obscur and The Witcher 3** (75 seconds each, headless): the title
  screen and the intro, as before, with no unbridged or refused call. The log
  does not say whether they ask for a path.
- **No live run exercises** `SetInputActionManifestFilePath`,
  `UGCDownloadToLocation`, `GetUserDataFolder`, an absolute
  `GetLocalFileChange` name, or a glyph through SteamController. Unit tests
  cover them.

**Amends.** D837's call, which gains `paths`. D787's and D788's argument rules
(D788's bare name). D817's, D1036's and D1039's lists of what stays unbridged:
the manifest path and the glyphs no longer do. D915's `UGCDownloadToLocation`
and `GetLocalFileChange`. D1040's `GetUserDataFolder` and `GetAppInstallDir`.

**Rules out.**
- A Steam word, or a Steam path rule, in the runtime or the NT layer.
- Giving a game a host path, or the client a DOS path, unconverted.
- Logging a file name: a home folder has the user's name.
