# Mouse controls, run 3 (Windows Server 2025)

`m9_mouse_controls.exe` (tests/guest-progs/m9_mouse_raw.c) at 0ba9d2bf, built
and run by `.github/workflows/m9-inherit-windows.yml` (run 47557822114,
windows-2025, `programs=m9_mouse_controls`): the artifact as downloaded.
Every line passes but `dd-querygetdata-registered-format`: DoDragDrop's first
QueryGetData asks for a format below 0xC000 on Windows. That check was added
with the byte-offset batch B1 (c70da631) and is dropped after this run; the
FORMATETC's device, aspect, lindex and medium lines pass.
