# D63. The guest child: fork, then exec (decided before M5)

- **Status:** superseded
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** D89

A forked child inherits a copy of the broker's memory: the VFS roots' host paths, the host environment, argv and the broker's heap. Guest code runs in the child and can read all of it, which would break plan §4.4 (the guest never sees host paths or the host environment). So:

- `minwine run` forks, and the child **execs `minwine` again** in a hidden mode (`minwine __guest`), through a descriptor of its own binary opened at startup (`execveat`), so the file cannot be swapped in between. The new image gets an empty environment and a fixed argv.
- The ring memfd is the only inherited descriptor, as fd 3; everything else is close-on-exec. The child refuses to start if fd 3 is not a ring with the right magic and version.
- Between fork and exec the child sets `PR_SET_PDEATHSIG(SIGKILL)` and then checks that `getppid()` is still the broker, which closes the race of a broker that dies before the prctl.
- The broker forks while it has exactly one thread (asserted). The clock thread lives in the child; the broker's workers and supervisor start after the fork.
- The VFS root descriptors and the std streams stay in the broker. The child reads the exe and DLLs through ordinary broker requests (D46).
