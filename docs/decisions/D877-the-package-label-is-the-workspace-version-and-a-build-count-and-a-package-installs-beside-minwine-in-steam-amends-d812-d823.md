# D877. The package label is the workspace version and a build count; a package installs beside `minwine` in Steam (amends D812, D823)

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** D899, D980, D1055, D1073
- **Superseded by:** —

**Decision.** A package's label is the workspace version, `0.0.0` today, followed by `-N`, where N counts the packages built at that version: `0.0.0-1`, `0.0.0-2`, and so on. A label built from a tree with uncommitted changes keeps D823's `-dirty` stamp: `0.0.0-1-dirty`. The count is kept outside the repository, in `~/.local/share/minwine/package-count`, as one line `<version> <N>`. `cargo xtask package` raises it by one after a successful build. When the version changes, the count restarts at 1. The count sits outside the repository so that a package can be built from a clean tree, and so that `cargo clean` does not reset it.

The package keeps the name `minwine-<label>-x86_64.tar.xz` and its top folder `minwine/`, as D823 sets out. The new `cargo xtask compat-tool install-package <tarball>` installs a package into Steam's `compatibilitytools.d` as its own folder, `minwine-<label>`. Its `compatibilitytool.vdf` names the tool `minwine-<label>`, shown in Steam as `minwine <label>`. Existing `minwine` tools are left alone, and nothing is ever overwritten unless it carries minwine's marker.

**Context.** The user chose both points on 2026-12-14. They asked for a version that can be told apart from a rebuild of the same version, with `-N` as the count, and for a second Steam tool beside `minwine`. D812 allowed writes to `compatibilitytools.d/minwine` only; this entry extends that to a folder named `minwine-<label>`, on the user's yes for that folder. Each folder is still minwine's own copy, marked as D812 sets out.

**Consequences.**
- The label is not a crate version. The crates stay at `0.0.0` in `Cargo.toml`, and nothing in them changes.
- Packages built before this entry keep their commit-based names (`minwine-<commit>-x86_64.tar.xz`).
- `cargo xtask package-check` with no argument checks the latest label from the count file. It does not raise the count.
- Removing a labelled tool is by hand until a removal command is added. `compat-tool uninstall` still removes only `compatibilitytools.d/minwine`.

**Rules out.**
- Writing any Steam folder other than `minwine` and `minwine-<label>`, under this entry.
- Counting builds in the repository, where it would force commits to package.
- Overwriting a tool folder that lacks minwine's marker.
