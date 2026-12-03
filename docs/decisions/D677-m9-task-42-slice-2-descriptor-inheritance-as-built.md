# D677. M9 Task 42 slice 2: descriptor inheritance as built

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** D678
- **Superseded by:** —

**Decision.** Slice 2 builds D674 item 7, with D675 item 8's native table,
as `docs/abi.md` now documents it:
- **The request block.** It is 144 bytes, with flag 32 and the runtime
  data at 0x80 and 0x88.
- **The bootstrap.** Section 11 `RUNTIME_DATA`, version 6.
- **The child.** It gets `RuntimeData` in its process parameters.
  `GetStartupInfoA/W` report it, and ucrtbase's `lowio::init` installs the
  descriptors it holds.

D674 left the edges below open. No native run observes them, so this entry
records the choices made.

**1. Kernelbase passes the pair only when both halves are set.**
`STARTUPINFO` documents `cbReserved2` as "must be zero" and `lpReserved2`
as "must be NULL", and names no error. Kernelbase's `CreateProcessW`
(and `CreateProcessA` through it) passes runtime data only when
`cbReserved2` is not 0 and `lpReserved2` is not NULL. Otherwise it passes
none, and the creation goes on.

**2. The request block's edges.**
- **The reserved `u32` at 0x8C** must be 0 whether or not flag 32 is
  set.
- **Flag 32 with length 0 or over 65,535** is `STATUS_INVALID_PARAMETER`.
  Kernelbase never sends it.
- **A NULL or unmapped buffer** is `STATUS_ACCESS_VIOLATION`, so
  `CreateProcess` fails with `ERROR_NOACCESS` (998).

**3. The bootstrap section.** Its payload is a `u32` byte count (1 to
65,535) followed by exactly that many bytes, like the other sections'
lengths. A repeated section, a missing critical flag and a count that does
not match are refused.

**4. The child's table rules** (`crt::fdinherit`, host-tested with r2's
580-byte table).
- **A table that is not one is ignored whole.** That means fewer than 4
  bytes, or a count whose 4 + 9 × count bytes do not fit `cbReserved2`.
  Bytes past what the count needs are accepted.
- **Indices are capped at lowio's 8,192.** A 65,535-byte table holds at
  most 7,281 descriptors, so the cap never binds.
- **Which entries are installed.** An entry is installed only when its
  flags have `FOPEN` and its handle is neither NULL nor -1.
- **Descriptors 0 to 2.** Any of them the table leaves closed take the
  standard handles, as before.

**5. Flag bits.** The child keeps the bits lowio defines: `FOPEN`,
`FEOFLAG`, `FPIPE`, `FAPPEND`, `FDEV` and `FTEXT` (mask 0xEB). It drops
`FCRLF` (0x04) and `FNOINHERIT` (0x10), which lowio does not define. No
native r2 entry carried either bit.

**6. The encoder.** `crt::fdinherit::encode` writes the table for slice 3's
spawn. A closed descriptor, one without `FOPEN`, and one the caller marks
not inheritable go as flag 0 with handle -1.

**7. The case.** `m9_runtimedata` (`oracle = no`, self-checking) has four
families:
- **`self` and `none`:** a top-level process and a child created without
  runtime data see 0 and NULL.
- **`raw`:** 37 arbitrary bytes arrive unchanged through `CreateProcessW`
  and `CreateProcessA`, as both `GetStartupInfoW` and `GetStartupInfoA`
  report them.
- **`fds`:** a hand-built 64-entry table passes a file, and a pipe's write
  and read ends. The child checks them with `_get_osfhandle`, `_write`,
  `_read` and `_setmode`, and checks that the others are closed. The
  parent then checks the bytes the child wrote.

Disabling the install in `lowio::init` makes the `fds` family fail. The
case has not been run natively.
