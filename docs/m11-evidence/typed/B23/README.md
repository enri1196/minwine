# Native run B23 of the typing work

Run 52188316749 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 5bad3c151 of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.

Asked (`m11_kernel32_edges`, two new parts): what does `BackupWrite` say of a damaged security descriptor, and what
do the atom functions and `LZOpenFileW` do in a process whose code page is UTF-8 (D1443)?

- `A-utf8` holds in both widths. With room for 9 bytes `GlobalGetAtomNameA` answers 0, and the
  buffer holds the two whole characters that fit and a NUL.
- `B-damaged` fails: Windows takes a descriptor whose ACL says it is 0xFFF0 bytes long. An owner far away is error
  998, one at the end 1337, another revision 1305, ten bytes of a descriptor 998, 5000 entries 1336, and one that is
  not self-relative 998. All bytes are counted as written each time. So the part asks too much there.
- The other 11 parts asked hold, in both widths.
