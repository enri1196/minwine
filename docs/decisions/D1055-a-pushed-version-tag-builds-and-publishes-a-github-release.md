# D1055. A pushed version tag builds and publishes a GitHub release (amends D823, D877, D899)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1123
- **Superseded by:** —

**Decision.** Pushing a new version tag runs `.github/workflows/release.yml`,
which builds the tagged commit's package on a hosted `ubuntu-24.04` runner,
runs `cargo xtask package-check` on it, and publishes a GitHub release with
the tarball and `SHA256SUMS`. Nothing else starts it: no branch push, no
pull request, no manual run, and not moving a tag that already exists.

The tag is `X.Y.Z` or `X.Y.Z-PRE`, with or without a leading `v`. The
version, without the `v`, is the package's whole label, through the new
`cargo xtask package --version VERSION`: tag `v0.1.0` gives
`minwine-0.1.0-x86_64.tar.xz`. Like D899's `--label`, it neither reads nor
raises D877's build count. A version with a `-` is published as a
prerelease.

**Context.** The user asked on 2026-12-22 for a CI workflow that creates a
GitHub release with the tagged version, only when a new tag is pushed. D823
ruled out any release or upload; this entry lifts that for this workflow. The
repository has become public since D823, which describes it as private. D877's
count is kept in the builder's home, so on a fresh runner every package
would be `0.0.0-1`.

**On a hosted runner.**
- The glibc floor is at most the image's 2.39, lower than a package built on
  the user's machine (2.44 for `0.0.0-25`).
- `USER` is set to `minwine-release-builder` for the package and its check.
  The runner's own user name, `runner`, is an ordinary word that the privacy
  scan would find in licence texts. The home path is still scanned for.
- Both workspaces' crates are fetched first, because the licences come from
  `cargo metadata --offline`.
- Only the publishing job may write to the repository, and it runs no
  project code.

**Consequences.**
- The label is still not a crate version (D877): `minwine --version` prints
  `Cargo.toml`'s version whatever the tag is.
- The package is unchanged otherwise, D823's testing-only `NOTICE.txt`
  included.
- `cargo xtask ci` is not part of the workflow; it runs before tagging.

**Rules out.** Publishing from any other trigger, and a release whose package
did not pass `package-check`.
