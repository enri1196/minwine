# D1204. M11 WoW64: SHGetDesktopFolder and a minimal IShellFolder (amends D348)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1241
- **Superseded by:** —

**Decision.** shell32 exports `SHGetDesktopFolder`, in both widths. Its `IShellFolder` covers three kinds of folder: the desktop, This PC, and the directories of the file system. They use the ID lists that D348 already has. Neither BioShock nor Batman: Arkham City imports the function; the import graph of the 32-bit installers does. The rules come from Microsoft's documentation, and no Windows run was made for this entry.

## What works

- `ParseDisplayName`: an absolute path or This PC's CLSID on the desktop, a drive path in This PC, and a relative name of one or more components in a directory. The file must exist. The list is relative to the folder, `pchEaten` counts the whole name, and the attributes are the requested ones that the item has.
- `EnumObjects` with `SHCONTF_FOLDERS`, `SHCONTF_NONFOLDERS` and `SHCONTF_INCLUDEHIDDEN`. The desktop gives This PC and then the entries of the desktop directory, and This PC gives the drives.
- `IEnumIDList`: `Next`, `Skip` and `Reset`. `Next` accepts a NULL count only for one item.
- `BindToObject` to a folder below, for `IShellFolder` and `IUnknown`.
- `CompareIDs`, `GetAttributesOf`, and `GetDisplayNameOf` in the three `SHGDN` forms that D348's names have. The `STRRET` is always `STRRET_WSTR`.

## What is refused

- `CreateViewObject` and `GetUIObjectOf` give E_NOINTERFACE. minwine has no folder view, context menu, icon handler or drag source.
- `SetNameOf`, `BindToStorage` and the enumerator's `Clone` give E_NOTIMPL.
- The first call of `CreateViewObject`, `GetUIObjectOf` and `SetNameOf` is logged.

## Inferred

- A file in the desktop directory has its full list, through This PC and the drive, and not the one-item list that Windows makes for it. So the items of the desktop are not single items, but every list from the desktop still works with `SHGetPathFromIDList` and `BindToObject`.
- `CompareIDs` orders by parsing name without regard to case, whatever column is asked for.
- `BindToObject` on a file is E_FAIL. A NULL `ppshf` is E_INVALIDARG.

## Known limit

The NT layer keeps no hidden attribute, so without `SHCONTF_INCLUDEHIDDEN` a file that a program marked hidden is listed all the same. The filter itself is there.
