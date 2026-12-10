# D776. M10: shell32's SHCreateDirectoryExW

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D781
- **Superseded by:** —

**Decision.** Launch 13 of The Witcher 3 stops at
`shell32!SHCreateDirectoryExW`, which `witcher3.exe` calls to create its
folder under Documents. shell32 gains it, following Learn's contract.

`witcher3.exe` passes no window and no security attributes. It treats
three results as success: 0, `ERROR_ALREADY_EXISTS` (183) and
`ERROR_CANCELLED` (1223). That is read from its code after the call
(0x142738731).

## The function

`int SHCreateDirectoryExW(HWND hwnd, LPCWSTR pszPath, const
SECURITY_ATTRIBUTES *psa)` returns `ERROR_SUCCESS` or a Win32 error
code.

What Learn documents:
- The path is fully qualified, "of maximum length of 248 characters,
  including the terminating null character".
- Missing intermediate folders "are created as well".
- A relative path is `ERROR_BAD_PATHNAME`, and a longer path is
  `ERROR_FILENAME_EXCED_RANGE`.
- An existing directory is `ERROR_FILE_EXISTS` or `ERROR_ALREADY_EXISTS`
  (Learn lists both).

How minwine creates the directory:
1. It calls `CreateDirectoryW` on the whole path first. Success returns
   0. An existing directory returns `CreateDirectoryW`'s
   `ERROR_ALREADY_EXISTS`, the code `witcher3.exe` relies on. Any error
   other than `ERROR_PATH_NOT_FOUND` is returned as is.
2. On `ERROR_PATH_NOT_FOUND`, it creates each missing parent from the
   root down, skipping those that already exist. Both `\` and `/`
   separate components.
3. It then calls `CreateDirectoryW` on the whole path again.

What is inferred:
- "Relative" is `PathIsRelativeW`'s test: no leading backslash and no
  drive colon. A NULL path counts as relative.
- `psa` is given to every directory created.
- A nonzero result is also the thread's last error.

## What minwine leaves out

Learn says the function also checks that the new folder is visible:
with a window it asks the user, and without one it returns
`ERROR_CANCELLED`. minwine shows no UI and every file is visible, so
`ERROR_CANCELLED` never comes. No shell change notification is sent,
because minwine has no shell to notify.

## Native observation

`m10_witcher_imports` checks Learn's codes for a new nested directory, an
existing one, a relative path and a 300-character path. It prints as
"observe" lines:
- which code an existing directory gives;
- forward slashes;
- the last error after success and after each failure;
- last of all, a NULL path.

## Under minwine (2026-12-10)

The checks pass. The game creates `Documents\The Witcher 3` in the
prefix, and launch 14 stops next at
`kernel32!GetLogicalProcessorInformationEx`.
