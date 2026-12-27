# D1209. The Games Explorer's class answers what a game asks of it

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1264, D1360
- **Superseded by:** —

minwine gets a `gameux.dll` in both widths with `CLSID_GameExplorer`: the
interfaces `IGameExplorer` and `IGameExplorer2` of `gameux.h`. BioShock (2007)
creates it at every start to ask whether the user may play it
(`VerifyAccess`), and ends with the box "Failed to create the GameExplorer
object." without it.

What the calls do:

- **`VerifyAccess`, `CheckAccess`:** a file that holds a game definition
  (resource `__GDF_XML` of type `DATA`) may be played, `S_OK` and `TRUE`.
  Without one the call is an error and the answer is not written, as Learn
  asks a game to be stopped only by success with `FALSE`. minwine has no
  parental controls, so nothing answers `FALSE`: that is the truth here, not a
  success stub.
- **`AddGame`, `InstallGame`:** the file must hold a definition. The game is
  written to the registry with its instance ID, the file's path and its folder,
  for the machine (`GIS_ALL_USERS`) or the user (`GIS_CURRENT_USER`), in the
  64-bit view, so that a setup of either width finds it. The same game in the
  same folder is `S_FALSE` with the ID it has. Another game's instance ID is
  `E_INVALIDARG`. `InstallGame` of a registered file is an update.
- **`UpdateGame`, `RemoveGame`, `UninstallGame`:** work on what was
  registered. An unknown instance is an error; `UninstallGame` answers
  `S_FALSE`.
- **No window shows the games,** and no entry is made in the Start menu. Learn
  says of Windows itself that the Games Explorer is not available since Windows
  10, version 1803.

## What is documented and what is inferred

From Microsoft's documentation: the class and interface identifiers and the
methods' order (`gameux.h`), the arguments, the results named above for
`AddGame`, `InstallGame` and `UninstallGame` ("Windows Games Explorer for Game
Developers" and the reference pages of each method), and the end of the Games
Explorer. One page gives `E_FAIL` for a game registered twice, where
`AddGame`'s own page gives `S_FALSE`: the method's page is followed.

Inferred, as no Windows run has shown it and the documentation is silent:

- that the class is still registered in Windows 11 and what its calls answer
  there;
- the registry layout, the class's name and its threading model;
- `E_INVALIDARG` for an unknown instance, and the loader's or the resource
  search's own error for a file without a definition;
- that a definition of the first version is taken by `InstallGame`, which Learn
  says refuses it: minwine does not read the definition's text.

The program `m11_gameux` prints every answer with the argument `probe`, for
the next native run.

## Consequences

- The registry's seed level is 23.
- The base of `gameux.dll` is `0x3FF8_5B00_0000` (x64) and `0x68C0_0000` (x86).
- A game that reads its rating through this class gets no age check.
