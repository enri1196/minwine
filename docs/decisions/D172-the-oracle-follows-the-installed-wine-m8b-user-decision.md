# D172. The oracle follows the installed Wine (M8b, user decision)

- **Status:** active
- **Recorded:** 2026-11-04
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded on 2026-11-04. **Decided by the user on 2026-11-04:** "follow
whatever version the system is using". The user first proposed moving the
pin from wine-11.20 to wine-11.21; that proposal was replaced by this rule
before it was implemented. This decision supersedes the pin in D17 and the
refusal in `xtask oracle` that enforced it. D170 still holds: Wine is an
oracle for conformance goldens, not the reference for Windows behaviour.

- `xtask oracle` no longer requires a particular Wine. It runs the `wine`
  it finds (or `$WINE`) and prints its `wine --version`.
- Every case the command records writes `expected/wine-version`, one line
  holding that version. A golden therefore states the Wine that made it.
- Goldens are re-recorded under the installed Wine. Any golden whose
  stdout, stderr, exit or work files change is listed in the execution
  record and reviewed before it is committed.
- Because the version is no longer fixed, a later Wine upgrade can change
  goldens. The version file in each case's `expected/` shows where a change
  came from.
- The benchmark runner keeps its own pins (D101: wine-11.20 and GE-Proton
  11-7). This decision does not change them. Whether they follow the
  installed Wine too is an open question for the user.
- Cases marked `oracle = no` stay `oracle = no`. Their self-checks test
  the Windows rule, not Wine's output.
