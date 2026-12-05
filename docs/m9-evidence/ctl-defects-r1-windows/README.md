# Control defects probe, run 1 (Windows Server 2025)

`tests/guest-progs/m9_ctl_defects_probe.c` at 13e8d5cb, built and run by
`.github/workflows/m9-inherit-windows.yml` (run 47535653112, windows-2025,
`programs=m9_ctl_defects_probe`). The files are the workflow's artifact as
downloaded; `m9_ctl_defects_probe-stdout.txt` is the observation. It records
what Windows does for the four behaviours the step 7 audit read from the SDK
or Learn: TCN_KEYDOWN's NMTCKEYDOWN bytes, RBN_DELETINGBAND/RBN_DELETEDBAND's
NMREBAR fields, the EM_SETWORDBREAKPROC calls, and EM_SETHANDLE's old buffer.
