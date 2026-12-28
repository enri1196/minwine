# D1305. Computer names, error reports, old program functions and serial ports of kernel32

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** D1412, D1416, D1447
- **Superseded by:** —

A program may name the computer, for its prefix only and from the prefix's
next start on. What it registers for error reports and recovery is kept and
told back, and nothing else, because minwine makes no error reports. Decided
by the agent of package P07 (second half), not by the user, and flagged for
review in the pull request.

Which DLL has a function's code is as in native run 49606840429. No native
output for these functions exists yet. The contracts are Learn's, DevNotes'
and the SDK headers'. What they leave open is listed as inferred, and the
programs print those values as `observe` lines for a native run.

## The computer's names

- `SetComputerName(Ex)` writes the names of the next start where Windows
  documents them: `Control\ComputerName\ComputerName`, and `NV Hostname` and
  `NV Domain` of `Services\Tcpip\Parameters`. Nothing is done to the host's
  name. The default stays `MINWINE` (D37).
- "This computer is restarted" is the prefix's next start. The first change
  keeps the names in use in the volatile key `ActiveComputerName`, which goes
  with the registry's session. Its values `Hostname` and `Domain` are
  minwine's own.
- `GetComputerNameEx` now fails with `ERROR_MORE_DATA` for a short buffer, as
  Learn says; it was `ERROR_BUFFER_OVERFLOW`, which stays
  `GetComputerName`'s.
- The alternate names are kept in `Services\Dnscache\Parameters`, value
  `AlternateComputerNames`. Nothing answers to them on a network.
- A named pipe's client is always on this computer:
  `GetNamedPipeClientComputerName` is `ERROR_PIPE_LOCAL`.

Inferred: a NetBIOS name is kept in upper case; `SetComputerName` leaves the
DNS host name; NULL is `ERROR_INVALID_PARAMETER`; `SCEX2_ALT_NETBIOS_NAME` is
`ERROR_NOT_SUPPORTED`; `ERROR_INVALID_COMPUTERNAME` and `ERROR_PIPE_LOCAL`;
where the alternates are kept; and the contract of every function for them
but `AddLocalAlternateComputerName`, which alone has a page.

## Error reports and recovery

- `WerRegister*` and `WerUnregister*` keep Learn's limits (512 entries in all,
  8 of them metadata, 4 processes, 64 KiB a block, 64 and 128 characters of a
  key and a value) and its codes. A program without a package gets
  `WER_E_INVALID_STATE` from `WerRegisterAppLocalDump`.
- The recovery callback is kept and told. `ApplicationRecoveryInProgress` is
  `E_FAIL`, as outside of the callback, which minwine never calls.
  `GetApplicationRecoveryCallback` tells the interval in 100-nanosecond units,
  as Learn says, although it is given in milliseconds.
- kernel32 registers through kernelbase's private export
  `minwine_application_recovery`, because on Windows the registering
  functions are kernel32's code and the telling one kernelbase's.

Inferred: an entry registered twice counts once; the code for a block that is
NULL, empty or too large, for an unknown file type or flag, and for an
excluded block that is not registered; that paths are compared without case;
`S_OK` for unregistering nothing.

## Programs and callbacks

- `GetBinaryType` reads the file's headers. A DLL is `ERROR_BAD_EXE_FORMAT`
  (Learn), and so is any other file that is no program (inferred). A file
  without a header is a DOS program by the extension `.com`, a PIF file by
  `.pif` (inferred).
- `LoadModule` finds the program as `SearchPath` does and gives `WinExec`'s
  results. The command line is the name as given, a space and the block's
  text (inferred).
- `CreateProcessInternalA` is `CreateProcessA`; a token is
  `ERROR_NOT_SUPPORTED`, as in `CreateProcessInternalW`.
- `InitAtomTable` succeeds and changes nothing, Learn's answer once a table
  exists.
- The secured-memory callbacks are ntdll's (D1277). A bad-memory callback gets
  a handle and is not called.
- `DelayLoadFailureHook` gives NULL (inferred): minwine has no replacement
  functions, and the program's own failure handling goes on.

## Serial ports

- A host terminal opened as a file (`\\.\Z:\dev\ttyUSB0`, or a DOS device
  name for that path) is a serial port. It is opened without becoming the
  controlling terminal and without waiting, checked on the opened descriptor,
  and gets its settings back when its last handle closes. A port is exclusive.
- **Refused as before**, with `ERROR_ACCESS_DENIED`: every device that is no
  terminal, `/dev/tty`, `/dev/console`, the virtual consoles, and a terminal
  that somebody's session has, minwine's own first of all.
- **No automatic COM names, for the user to review.** `COM1` exists only if
  `DefineDosDevice` points it at a path; without that, opening `\\.\COM1` is
  `ERROR_FILE_NOT_FOUND`, as for `COM10` and later, which were
  `ERROR_PATH_NOT_FOUND`. Automatic names would need a rule for which host
  device is COM1, and opening a port can reset what hangs on it.
- Overlapped requests are pending requests of the io_uring reactor (D257):
  they hold no thread. `SetCommMask`, `PurgeComm`, `CancelIo(Ex)` and closing
  the handle end them. A second `WaitCommEvent` is
  `ERROR_INVALID_PARAMETER` (Learn). Without the ring
  (`MINWINE_IO_URING=off`) they are `ERROR_NOT_SUPPORTED`.
- What a device does not have (modem lines and a break on a pseudoterminal)
  is `ERROR_INVALID_FUNCTION`, never a value.
- `CommConfigDialog` and the default configurations need the configuration
  DLL of the device's vendor. No device has one here: `ERROR_NOT_SUPPORTED`.
- The conformance runner has a new key, `serial = loopback`: a
  pseudoterminal that sends back what it gets, and a check that its settings
  came back. No test opens a port of the host.

Inferred: `DCBlength` and `fBinary` are not looked at; the error for a short
`wPacketLength` and for a short `COMMCONFIG`; `idsr` is off unless named; a
stop bit named with 110 baud wins; `BuildCommDCB` does not check that the
device it names exists; an unplugged port is `ERROR_DEVICE_NOT_CONNECTED`.

## Limits

| Limit | What is missing |
|---|---|
| `computer-name-readers` | `COMPUTERNAME`, `USERDOMAIN` and Winsock's `gethostname` do not follow a changed name |
| `wer-service` | no error report is made, no recovery callback called |
| `bad-memory-events` | bad memory pages are not told |
| `serial-handshake` | CTS and RTS handshakes only together; flow control by DSR, DTR or DCD, DSR sensitivity, RTS toggle, replacement characters and `fAbortOnError` are `ERROR_NOT_SUPPORTED`; the XON and XOFF limits and `fTXContinueOnXoff` have no effect; an XOFF from the other end is not told |
| `serial-events` | modem lines and errors are looked at every 20 ms |
| `serial-size` | a write longer than one request's staging is refused, a longer read ends early |
| `serial-lifetime` | children do not inherit a port; a killed minwine leaves the port's settings as they are |
| `serial-hardware` | only pseudoterminals were tried: modem lines, breaks, line errors and handshakes are untested |

`CalloutOnFiberStack` is left out: only its declaration in `winbase.h` is
published, and what it does to the fiber's data and exception state while the
routine runs is not known. `GetProcAddress` gives NULL for it.

No Wine or ReactOS file was opened for this work.
