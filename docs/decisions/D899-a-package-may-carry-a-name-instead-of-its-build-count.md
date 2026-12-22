# D899. A package may carry a name instead of its build count (amends D877)

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** D1055
- **Superseded by:** —

**Decision.** `cargo xtask package --label NAME` builds a package labelled
`<version>-<NAME>`, for example `0.0.0-nvidia`, in place of D877's
`<version>-<N>`. A tree with uncommitted changes still gets D823's `-dirty`
stamp after it: `0.0.0-nvidia-dirty`. A named package neither reads nor
raises the build count in `~/.local/share/minwine/package-count`. Without
`--label`, a package is labelled and counted as D877 sets out.

**Context.** The user asked on 2026-12-15 for a package under the version
`0.0.0-nvidia`, built for testing D3D12 through vkd3d-proton on an NVIDIA
driver after the `vkCreateDevice` chain-length fix (commit `4a74744`).
D877 gave every package a count and no way to name one.

**The name.** Up to 32 characters: lowercase ASCII letters, digits and
single inner hyphens, starting with a letter, and not `dirty`.
- Starting with a letter keeps a named label from reading as a count:
  `0.0.0-7` is always the seventh counted build.
- The characters are within what `compat-tool install-package` accepts in
  a label (D877), so a named package installs as its own Steam tool,
  `minwine-0.0.0-nvidia`, shown as `minwine 0.0.0-nvidia`.
- `dirty` is refused because it is the stamp.

**Consequences.**
- The name says what a build was made for. It does not change what is
  built: a package named `nvidia` holds the same binaries a counted
  package of the same commit would.
- `cargo xtask package-check` with no argument still finds the latest
  counted package. A named one is checked by passing its tarball.
- Two builds with the same name are not told apart by their label. Their
  `minwine-build.txt` still names each one's commit (D823).

**Rules out.** A free-form label: names with upper case, dots,
underscores or a leading digit are refused.
