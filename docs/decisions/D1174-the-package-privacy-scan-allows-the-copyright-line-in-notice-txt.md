# D1174. The package's privacy scan allows the copyright line in NOTICE.txt (amends D823, D1123)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The privacy scan of `cargo xtask package` and `package-check`
(D823) lets the git user name stand in one place: inside the copyright line of
the repository's `LICENSE`, as a whole line of the `NOTICE.txt` at the package's
root. The user decided this on 2026-12-24.

**Context.** Since D1123 a package's `NOTICE.txt` is `LICENSE` itself, whose
copyright line names the holder. That name is also the `user.name` of the git
configuration that builds the package, which D823's scan looks for. So the
scan stopped every package built there. The line is public in the repository.

**The rule.**
- The line is read from `LICENSE` when xtask is built, not written again. A
  line of `NOTICE.txt` must equal it byte for byte.
- Only `user.name` passes there. The name on another line of `NOTICE.txt`, in
  another file or in UTF-16 stops the package, and so does the line itself in
  another file.
- The email address, host paths, the build user's name and every other private
  value stop the package everywhere, `NOTICE.txt` and that line included. This
  holds for a value of another kind that reads like the git name.
- Both commands use one function, `scan_tree`. The scan now names the git user
  name and the git email address apart.

**Rules out.** Taking the git name out of the scan, a list of files the scan
skips, and a `NOTICE.txt` without the licence's copyright line.
