# D1264. M11: the Games Explorer's class answers S_OK to every call (amends D1209)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1360
- **Superseded by:** —

**Decision.** The methods of `IGameExplorer` and `IGameExplorer2` answer `S_OK` where D1209 had
errors or `S_FALSE`, as Windows Server 2025 does in run 51756426351 (`m11_gameux` and
`m11_wow64_gameux` with `probe`, `docs/m11-evidence/wow64-games/run-51756426351`). The run also
shows that the class is still registered there and has both interfaces.

| call | D1209 | the run, and now minwine |
|---|---|---|
| `VerifyAccess` of a file without a definition, and of no file | the loader's or the search's error | `S_OK` |
| `AddGame` of the same game again | `S_FALSE` | `S_OK` |
| `AddGame` with another game's instance | `E_INVALIDARG` | `S_OK` |
| `AddGame` in no scope, or without a definition | an error | `S_OK` |
| `UpdateGame`, `RemoveGame` of an unknown instance | `E_INVALIDARG` | `S_OK` |
| `InstallGame` without a file | `E_INVALIDARG` | `S_OK` |
| `UninstallGame` of a game that is not registered | `S_FALSE` | `S_OK` |

The run shows results only, and one output: the program's own file may be played. This is not
a stub that hides a failure: it is what the program gets on Windows, and Learn has the
Games Explorer gone since version 1803.

## What is inferred

- `VerifyAccess` and `CheckAccess` answer yes whenever they answer `S_OK`. A game that finds
  `S_OK` reads the answer, so it must be written.
- What cannot be registered is passed over, and an instance ID given is left as it was.
- `S_OK` for `InstallGame` in no scope or without a definition, as for `AddGame`.
- NULL for the other paths and outputs stays an error.
- A client Windows answers as the server does.

## A known difference

`CoCreateInstance` with an outer object succeeds in the run. minwine still answers
`CLASS_E_NOAGGREGATION`: what the object does with its outer one is not observed, no program
known to minwine aggregates it, and an object that ignored its outer one would break COM's
identity rules without a word.

`probe` now also prints the outputs of each call and what an aggregated object answers.

Cases `m11_gameux` and `m11_wow64_gameux`.
