# Control defects probe, run 2 (Windows Server 2025)

`tests/guest-progs/m9_ctl_defects_probe.c` at b3b62c39, built and run by
`.github/workflows/m9-inherit-windows.yml` (run 47625263939, windows-2025,
`programs="m9_mouse_controls m9_ctl_defects_probe"`). The files are the
artifact's `m9_ctl_defects_probe` folder as downloaded;
`m9_ctl_defects_probe-stdout.txt` is the observation. Its families 1 to 4
print the same lines as run 1. Family 5, `sz`, is new: the Edit buffer's
LocalSize at create, SetWindowTextW, one-character growth to 200, shrinking,
EM_SETHANDLE with a program's handle and one insert after it, a single-line
Edit and a CreateWindowExA Edit, for user32's Edit and comctl32 6's. The two
print the same `sz` lines except `sz.ansi.*`: user32's ANSI Edit holds one
byte a character, comctl32 6's two.
