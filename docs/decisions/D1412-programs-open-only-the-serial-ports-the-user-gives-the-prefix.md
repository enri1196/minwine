# D1412. Programs open only the serial ports the user gives the prefix (amends D1305)

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1415
- **Superseded by:** —

A program gets a real serial port of the host only if the user named it for the
prefix. D1305 gave one to any program that opened its path
(`Z:\dev\ttyUSB0`), and even the look at what a path is opened the device.
Opening a port raises its lines, which resets or starts what hangs on some, so
a program that only searches drive Z must not do it. Decided by the reviewer of
package P07 (second half) on the coordinator's rule that no real port opens
unless the user has configured one; flagged for the user in the pull request.

- **Who names one.** The values of `HKLM\SOFTWARE\minwine\SerialPorts` in the
  prefix, as D846's overrides are kept: the value's name is the port's, `COM1`
  to any number, its text (`REG_SZ`) the absolute host path,
  `/dev/ttyUSB0` or a link such as `/dev/serial/by-id/…`.
- **What it does.** `\\.\COM1` opens that device, and so does its path on
  drive Z. The rest of D1305 stays: a terminal somebody uses and a virtual
  console are refused even when they are named here.
- **Every other device is refused unopened**, with `STATUS_ACCESS_DENIED` as
  before: what a name in the host's `/dev` (or on its file system elsewhere), or
  behind a symlink, stands for is looked at by a stat first. A pseudoterminal
  needs no permission: its other end is a program.
- **`DefineDosDevice`** can give a port another name, but not the permission.
- Any program of the prefix may write the key. It is a guard against accidents,
  not a security boundary (D89).

Limits: `serial-names`: no port has a name of its own, `QueryDosDevice` and
`HARDWARE\DEVICEMAP\SERIALCOMM` do not list the named ones, and only an open
knows the `COM` name (`GetFileAttributes` does not). `serial-node`: a device node
somebody made outside `/dev` is still opened, but never used.

Also corrected here, against D1305:

- A wait for events that are not input ends when the device goes; it stayed
  until the close.
- `STATUS_DEVICE_NOT_CONNECTED` is `ERROR_DEVICE_NOT_CONNECTED` for programs, as
  D1305 says; it was `ERROR_MR_MID_NOT_FOUND`, for want of its row in ntdll's table.
- A port is minwine's alone by an advisory lock, and closed to every other program
  (`TIOCEXCL`) only if it is a real device. On a pseudoterminal that flag
  outlived a program ended by another one's `TerminateProcess`, and nobody could
  open the port again until its other end closed. Its settings still stay as the
  program left them then (`serial-lifetime`).
