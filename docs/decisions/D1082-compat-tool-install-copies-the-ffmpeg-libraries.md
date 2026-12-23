# D1082. `compat-tool install` copies the FFmpeg libraries (amends D812, D1008)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `cargo xtask compat-tool install` copies the five FFmpeg
libraries (D1004) from `target/deps/ffmpeg-9.1-install/lib` into the tool
folder's `lib/`, each as a file named by its SONAME, as `cargo xtask package`
does (D1008). The user asked for this on 2026-12-23.

`minwine` links these libraries, so a tool installed without them did not
start: outside the checkout, only the RUNPATH entry `$ORIGIN/../lib` can find
them. D1008 had left this open.

- The libraries are part of the layout that `install` and `package` share
  (`compattool::stage`), so the two cannot differ again.
- `install` refuses a checkout without exactly one built version of each
  library, names `cargo xtask ffmpeg-build`, and leaves an installed tool as
  it was.
- `status` compares the libraries too.

The installed copy is a developer's own build and gets no `licenses/ffmpeg/`;
the package, which is what is given to others, has it (D1008).
