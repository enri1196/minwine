# D654. M9 Task 40 slice 5: console control events: handlers, groups, the ignore flag, and delivery by a new guest thread

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D662, D1451
- **Superseded by:** —

**Decision.** Slice 5 delivers console control events. It applies r1's
`ctrl` family (`docs/m9-evidence/task40-console-r1-windows/`) and replaces
D57's handler list, which never received an event. Recorded before slice
5's code. "(r1 <key>)" names the evidence line.

**1. The handler chain (r1 `ctrl-term-c`, `-chain-stop`).**
- **The order.** Handlers run newest first.
- **The thread.** Each event runs on a new thread made for it: "h2:0:new".
  The rest of the chain runs on that same thread: "h1:0:prev".
- **Stopping.** A handler that returns TRUE ends the chain (`chain-stop`
  n=1). One that returns FALSE passes it on.
- **The default handler** is last. For `CTRL_C_EVENT`, `CTRL_BREAK_EVENT`
  and `CTRL_CLOSE_EVENT` it ends the process with `STATUS_CONTROL_C_EXIT`
  (`0xC000013A`) (r1 `grand-nohandler-exit`).
- **Removal and errors.** Removing a handler that is not there is 87
  (`remove-again`), as D57 had. The 64-slot list is kept.

**2. The ignore flag (r1 `ctrl-ignore-*`, `-params-*`, `grand-group-params`).**
- **`SetConsoleCtrlHandler(NULL, TRUE)`** sets bit 0 of the process
  parameters' `ConsoleFlags`, and `FALSE` clears it.
- **Its effect.** While it is set, `CTRL_C_EVENT` reaches no handler and
  not the default (`gen-c-ignored-calls` n=0). `CTRL_BREAK_EVENT` still
  runs the chain (`gen-break-ignored-calls` n=2).
- **`CREATE_NEW_PROCESS_GROUP`** starts the child with the bit set
  (`grand-group-params consoleflags=0x1`). A child without that flag starts
  with it clear (`grand-nohandler-params 0x0`). This works in minwine's
  `ConsoleFlags`, which slice 2 writes.
- **Bits other than 0.** r1's pseudoconsole child shows `0x6`. minwine
  writes bit 0 only, so the case compares bit 0.

**3. Sources of events.**
- **Ctrl-C from the terminal.** With `ENABLE_PROCESSED_INPUT` set, a `0x03`
  byte parsed by D652 raises `CTRL_C_EVENT` to every process attached to
  the console (`term-c`). It never enters the input.
  - A line-mode read waiting at that moment returns TRUE with 0 characters
    and `ERROR_OPERATION_ABORTED` (`read-c 1 995 n=0`).
  - With processed input off, `0x03` is a character and no event is raised
    (`proc-off` n=1, calls 0).
- **Before minwine owns the TTY's input side**, termios still has `ISIG`
  (D652 item 1). The kernel then sends `SIGINT` to the terminal's
  foreground process group. A minwine process attached to that console
  catches it and raises `CTRL_C_EVENT` to its console, like the byte. A
  process with no console keeps today's behaviour: `SIGINT` ends it, and
  its parent sees `STATUS_CONTROL_C_EXIT` (D280).
- **`SIGHUP`** (the terminal hung up) raises `CTRL_CLOSE_EVENT`. The process
  ends after its chain returns, or after 5 s, as Windows ends a process
  after its close handler.
- **`GenerateConsoleCtrlEvent(event, group)`.**
  - Group 0 is every process attached to the console, the caller included
    (`gen-c-0`, `gen-break-0`: the caller's chain runs).
  - A nonzero group is the processes on the console whose process group is
    that id. A process group is identified by its leader, a process started
    with `CREATE_NEW_PROCESS_GROUP`; other processes inherit their
    creator's group.
  - A group id that is not a group on the console fails with 87: the
    caller's own id when it is no group leader (`gen-c-self`,
    `gen-break-self`).
  - An undefined event is 87 (`gen-undefined`).
  - `CTRL_BREAK_EVENT` to a group reaches only that group
    (`grand-group-calls-break` n=0 in the caller; the group's process ends
    with `0xC000013A`).
  - Without a console every call is 6 (D651 item 6).

**4. Delivery (minwine's design; Windows has conhost create a remote thread
at `kernel32!CtrlRoutine`).**
- **The console record** holds a slot per attached process: its id, its
  process group id and its pending-event bits. A process raises an event by
  setting the target slots' bits and waking each slot's futex.
- **Each attached process's runtime** has a host thread that waits on its
  slot. kernelbase registers its `CtrlRoutine` entry with the runtime when
  the process attaches to a console.
- **On an event,** the runtime creates a new guest thread at that entry,
  with the event type as its argument, through the same path as
  `NtCreateThreadEx`. No guest thread waits idle for events, as on
  Windows.
- **`CtrlRoutine`** (kernelbase) runs the chain of item 1. It skips
  `CTRL_C_EVENT` when the ignore bit is set. When no handler returns TRUE,
  it calls `ExitProcess(STATUS_CONTROL_C_EXIT)`.
- **A process that exits** clears its slot. Events for a dead slot are
  dropped.
