# D1123. minwine is under the MIT licence (amends D823, D1055)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1174
- **Superseded by:** —

**Decision.** minwine's own code is under the MIT licence. The text is the
repository's `LICENSE`, with the copyright line "Copyright (c) 2026 enri1196
and the minwine contributors". The user decided this on 2026-12-24.

**Context.** The repository had no licence. D823 gave its packages a notice
of their own instead: all rights reserved, for testing only, not for
redistribution. The repository has become public since (D1055), and that
notice contradicts the MIT licence.

**Consequences.**
- A package's `NOTICE.txt` is now `LICENSE` itself, compiled in from the
  repository's file, and a paragraph on the third-party parts. Its
  `README.txt` and `licenses/THIRD-PARTY.txt` name the MIT licence. Anyone
  may pass a package on, under the licences it holds.
- Third-party components, and tables generated from third-party data, keep
  their own licences: `docs/dependencies.md`, `docs/third-party/` and a
  package's `licenses/` and `guest/licenses/`. The MIT licence does not cover
  them. This includes components under the LGPL, which stay unmodified.
- Release v0.0.1 was published with D823's notice and is not changed.
- Pull requests 29, 30 and 33 are another author's, made while there was no
  licence. No statement from that author about the licence is on file.

**Rules out.** A package notice that forbids redistribution, and code under
terms that do not allow it to be part of an MIT-licensed work.
