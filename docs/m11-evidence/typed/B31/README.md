# Native run B31 of the typing work

Run 52341529546 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel` (db2f8b89d). The files are as the run made them,
`SHA256SUMS` included.

Asked for the registry area of kernelbase (D1447): `m11_kernelbase_registry` with its new parts, what the areas before
left open (`m11_kernelbase_questions2`: names of devices, odd names of files, sockets after `WSACleanup`; and
`m11_kernelbase_resources` again), shlwapi's inferred rules (`m11_b_p17_registry`, `m11_b_p17_registry_learn`), and the
test of the sockets (`m11_socket_edges`, D1441). The first two kernelbase programs in both widths.

- `m11_b_p17_registry`, `m11_b_p17_registry_learn` and `m11_socket_edges` hold: exit 0.
- `RegQueryValueEx` and `RegGetValue` do not look at the program's room before there is a value for it: a missing
  value is error 2, a value that does not fit 234, also when the room is nowhere. The type becomes `REG_NONE`
  for a missing value and stays for a missing key.
- `RegGetValue` of an expanded text whose room is too small says one more than the text needs in the A form when the
  room is not larger than the text, and leaves the text without its NUL (W) or an empty one (A).
- `RegEnumValueA` cuts a name whose NUL does not fit and gives the data too; `RegEnumValueW` gives nothing.
- `GetFileAttributes` of a device is 0x20, `FindFirstFile` finds it, and `FindNextFile` is then error 18.
  `GetFileAttributesEx` and `DeleteFile` of `nul` are error 87.
- After `WSACleanup` the sockets are closed: their handles are none (error 6) and `closesocket` is 10093.
- `RegOpenKeyExW` of a key above a link that is broken fails. The test had left such a link behind, and the
  parts of the registry's test after it failed for that; they were asked again in run B32.
- `LoadStringA` with room for −1 characters writes to the end of the memory. The buffer was on the stack, so the part
  `R-strings` lost its own frame: the 32-bit program repeated one line 11,000 times.
