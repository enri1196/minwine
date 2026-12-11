# D821. A profile marker for the guest DLL set: release runs, the bench and compat-tool install refuse a debug or changed set (amends D99, D741, D812)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `cargo xtask guest-dlls` marks the set it writes as debug
or release, with its commit and a hash of its files. Everything that
must not take a debug set checks that marker first.

- **The marker:** `target/guest/system32.profile`, beside the System32
  folder, never inside it.
- **Refused:**
  - `cargo xtask targets run <id> --engine minwine` with the release
    engine (the default, or `--release`) on a debug, unmarked or
    changed set;
  - `cargo xtask compat-tool install` on anything but a release set
    that still matches its marker.
- **Allowed:** a `--debug` run on any set; Proton brings its own DLLs.
- **Checked:** `cargo xtask bench`, which builds the release set
  itself, checks the marker it just wrote.
- **Recorded:** the marker's profile, commit and hash, in `targets run`'s
  `metadata.json` and bench's `metadata.txt`. `compat-tool status`
  names the installed set's profile and commit.

Every refusal names the fix: `cargo xtask guest-dlls --release`.

D820 found that D819's benchmark ran on debug guest DLLs, left in
`target/guest/system32` by an earlier `guest-dlls` or `steam-check`.
The same folder is what `compat-tool install` (D812) copies into
Steam's `compatibilitytools.d`, so a debug set could reach the games
the user plays. D820's "What remains" left the choice between building
the guest DLLs before each run and refusing a debug set. This decision
refuses: a run stays a run of the set the user built, and the user
builds it once.

## The marker

```
# The guest DLL set `cargo xtask guest-dlls` wrote into the folder beside this file (D821).
# set-sha256 is the SHA-256 of `sha256sum <files>` run in that folder.
profile = release
commit = 3b471dc4abcd+changes
set-sha256 = <64 hex digits>
files = advapi32.dll avrt.dll ... xinput1_4.dll
```

- **`profile`:** `debug` or `release`, the cargo profile of the build.
- **`commit`:** the checkout's commit, as `compat-tool`'s own marker
  writes it (D812): 12 hex digits, with `+changes` when the working
  tree differed from it, `unknown` without git.
- **`files`:** what `guest-dlls` wrote, sorted: every built DLL under
  its System32 name (`vulkan-1.dll`, `winspool.drv`) and D735's absent
  DLLs.
  - DXVK's and vkd3d-proton's staged DLLs are not listed. They are
    pinned by hash (D762, D765), have no profile, and no guest DLL
    shares their names (`dxvk.rs`'s and `vkd3d.rs`'s tests).
- **`set-sha256`:** the SHA-256 of `sha256sum -- <files>`'s output in
  that order. By hand:
  `cd target/guest/system32 && sha256sum -- <files> | sha256sum`.
- **Lines:** `key = value`. Lines starting with `#` and unknown keys are
  ignored; a repeated or missing key, another profile, a hash that is
  not 64 hex digits or a file name with a path separator is refused.

**The check** reads the marker and hashes the listed files again:

| State | When | Release use |
|---|---|---|
| matches | every listed file hashes as written | release set: taken; debug set: refused |
| unmarked | no marker | refused |
| unreadable | the marker does not parse | refused |
| changed | a listed file was replaced, changed or removed | refused (a stale or mixed set) |

**`guest-dlls` removes the old marker before it copies anything.** A
build that fails part way leaves an unmarked folder, which no release
use takes. The marker is written last.

## Why beside the folder, not in it

The runtime maps the `--system32` folder as the guest's
`C:\Windows\System32` (`crates/nt-layer/src/vfs.rs`, `Vfs::open` and
the directory walk). A file inside it would be listed by
`FindFirstFile` on System32 and opened by name, like any DLL.

- **Windows has no such file** in System32. A file the guest can see
  must be one Windows ships.
- **Beside the folder, nothing reads it** but xtask. The checks that
  read System32 are not affected:
  - the guest loader and the runtime see only the folder;
  - `check-guest-binaries` reads each DLL by name from the
    `exports.def` files;
  - `faudio-check` lists the folder, but only XAudio2 names count;
  - the absent-DLL writer writes `docs/absent-dlls.txt`'s names;
  - `targets run`'s `system32.sha256sums` hashes the folder's files,
    as before, with no marker among them.
- **It follows the folder.** The marker is `<folder>.profile`, so the
  installed tool's `guest/system32` has `guest/system32.profile` beside
  it, the same layout as the checkout.

## The refusals

`<dir>` is the System32 folder, `<marker>` its marker.

- **Debug:** "targets run: `<dir>` holds a debug guest DLL set
  (`<marker>`: commit C); a release run takes only release guest DLLs
  (D821, D820). Run `cargo xtask guest-dlls --release` first"
- **Unmarked:** "targets run: `<dir>` has no profile marker (`<marker>`
  is missing), so its guest DLLs may be a debug or an older build
  (D821). Run `cargo xtask guest-dlls --release` first"
- **Changed:** "targets run: `<dir>` no longer matches its marker
  (`<marker>`: a release set of commit C; ntdll.dll is missing | its
  files now hash to H), so it is a stale or mixed set (D821). Run
  `cargo xtask guest-dlls --release` first"
- **Unreadable:** "targets run: `<marker>` cannot be read (why), so
  `<dir>`'s profile is unknown (D821). Run `cargo xtask guest-dlls
  --release` first"

`compat-tool install` and `bench` give the same messages, starting
with "compat-tool install:" and "bench:".

## targets run (amends D741)

D741 left the guest DLLs to the user: "whatever `target/guest/system32`
holds". That stands for `--debug`. A release engine run now checks the
set first, before anything is fetched, staged or started
(`target_run.rs`, `check_guest_set`, called at the top of `run`).

- `metadata.json`'s `engine` object gains `guest_set`:
  `profile` (`debug`, `release`, `unmarked` or `unreadable`),
  `commit`, `set_sha256` and `matches` (`yes` or `no`), null where the
  marker does not say.
- A `--debug` run records the same, so a debug run on a release set,
  or on a changed one, says so.

## compat-tool (amends D812)

- **install** checks the set before it writes anything under the
  Steam root. It copies the marker as `guest/system32.profile` beside
  `guest/system32`.
- **status** reads that marker:
  "installed at P from commit C, with a release guest DLL set from
  commit C2; it is the checkout's current build". A tool installed
  before this decision has no marker: "a guest DLL set of unknown
  profile (no marker: installed before D821)". A reinstall fixes it.
- `same_build` compares the marker too, so status calls a reinstall
  for after a rebuild in the other profile.
- The install's message for missing files names
  `cargo xtask guest-dlls --release`.

## bench (amends D99)

`cargo xtask bench` builds the release guest DLLs itself (D99), so its
set is always marked release. It checks the marker after that build,
which fails only if the build wrote something the marker does not
match.

- `metadata.txt` gains `guest-set-profile`, `guest-set-commit`,
  `guest-set-set-sha256` and `guest-set-matches`, `-` where the marker
  does not say.
- `bench --smoke` (CI) takes the set as it finds it, as before, and
  records it the same way.

## Ruled out

- **The marker inside System32** (`minwine-guest-profile.txt`): the
  guest would list a file Windows does not have. Hiding it in the
  runtime would add a name filter to the guest's file system for a
  build-tool file.
- **Building the guest DLLs in the engine's profile before every
  run.** A full guest build is minutes, and it would silently replace
  a set the user built on purpose, such as D820's put-back debug DLLs
  for a reproduction (that is now a `--debug` run, or an explicit
  debug build).
- **Hashing the whole folder.** DXVK's and vkd3d-proton's staging
  after `guest-dlls` would make every set "changed".

## Files

- `xtask/src/guest.rs`: the marker (`Marker`, `marker_path`,
  `set_sha256`, `write_marker`, `inspect`, `require_release`,
  `record`), written by `build_dlls`.
- `xtask/src/target_run.rs`: `check_guest_set` and the `guest_set`
  metadata.
- `xtask/src/compattool.rs`: install's check, the copied marker,
  `status`.
- `xtask/src/bench.rs`: the check after the build and the metadata
  lines.
- `xtask/src/main.rs`: the help lines of `guest-dlls`, `targets run`
  and `compat-tool`.
- `docs/m9-target-runs.md`: the runner's guest DLL paragraph.
