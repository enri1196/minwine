// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M11 (D841): a run lasts until its last guest process ends, and ends with
// the first process's exit code. The first process starts a second one
// (itself, with the argument `child`), does not wait for it, and exits with
// 3; the second waits a second, prints, and exits with 9. `minwine run`
// returns once the second has ended, with 3.
//
// No conformance case: the rule is the host command's, not one a program
// sees, and neither Windows nor Wine waits (Wine's golden ends with `root
// exits`). D841 times `minwine run` of it, its stdout to a file.

#include "k32.h"

static int is_child(const WCHAR *cmd) {
    // The last argument is `child`.
    unsigned n = 0;
    while (cmd[n])
        n++;
    while (n && cmd[n - 1] == ' ')
        n--;
    static const WCHAR tail[] = L" child";
    unsigned t = sizeof tail / sizeof tail[0] - 1;
    if (n < t)
        return 0;
    for (unsigned i = 0; i < t; i++)
        if (cmd[n - t + i] != tail[i])
            return 0;
    return 1;
}

void entry(void) {
    if (is_child(GetCommandLineW())) {
        Sleep(1000);
        out("child done\n");
        ExitProcess(9);
    }
    WCHAR self[MAX_PATH];
    DWORD n = GetModuleFileNameW(0, self, MAX_PATH);
    WCHAR cmd[] = L"m11_run_waits.exe child";
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    si.cb = sizeof si;
    int started = n && n < MAX_PATH && CreateProcessW(self, cmd, 0, 0, FALSE, 0, 0, 0, &si, &pi);
    check("child started", started);
    if (started) {
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    out("root exits\n");
    ExitProcess(3);
}
