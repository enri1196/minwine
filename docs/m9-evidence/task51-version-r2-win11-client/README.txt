Task 51 (D594, D587): the client run of m9_version_probe, made by the user
by hand on 2026-11-30 on a Windows 11 Pro VM (Winboat), not through a
GitHub workflow. It is client-edition data for D594's open questions, not a
native-windows claim (no m9-inherit-windows observation manifest).

Machine, from the files: Windows 11 Pro 25H2, build 26200, UBR 8037
(LCUVer 10.0.26100.8037: 25H2 is 24H2's 26100 code base with an enablement
package; ntdll, kernelbase and kernel32 file version 26100.7920,
apisetschema.dll 26100.7705).

run1/  m9_version_probe.exe sha256
       5fd853e23313e616b59e6c95df8e7b0bfabe658be9b3de835921e89ec642107c
       (the r1 binary, workflow run 46490587453, built from f58dae4), run
       from PowerShell with "> m9_version_probe-stdout.txt" (stderr empty).
       PowerShell wrote the file as UTF-16LE with a BOM and CRLF; the
       received file (307,400 bytes) is no longer available, and this copy
       is its conversion, `iconv -f UTF-16 -t UTF-8 | tr -d '\r'`, with no
       other change. The VM went down during the run; PowerShell's redirect
       lost its buffered tail, so stdout ends inside the syscall family
       (the peb to apiset families are complete).
run2/  m9_version_probe-v2.exe sha256
       58fe0e6edf7c0e1277f49718aa1f0051e3a1ed6f7e66400d9aedf3fb4d6937bb
       (built locally with the pinned toolchain from the commit that adds
       --skip-<family> and per-family flushing), run from cmd.exe with the
       command in cmd.txt: complete, ends with "m9 version probe: done".
       Files as received.

The classes family (zero-length NtQuery* sweeps and NtSetInformationFile
on a temporary file) is the only family run1 reached and run2 skipped, so
it is where the VM went down; it was not rerun on the client. Its values
come from r1 (Server 2025, the same kernel build).
