// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `create-process`: one CreateProcessW of the program's own
// exe with the role "exit", whose entry point exits at once with code 42,
// then WaitForSingleObject on the process, GetExitCodeProcess (checked)
// and CloseHandle of its process and thread handles. The command line is
// built before timing.

#include "bench_child.h"

#define OPERATIONS 200
#define EXIT_CODE 42

void entry(void) {
    const WCHAR *rest;
    if (bench_word(bench_args(), L"exit", &rest))
        ExitProcess(EXIT_CODE);
    bench_child_command(L"exit", 0);
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        PROCESS_INFORMATION pi;
        bench_spawn(&pi);
        bench_reap(&pi, EXIT_CODE);
        checked++;
    }
    LONGLONG end = bench_now();
    bench_report("create-process", OPERATIONS, frequency, start, end, checked);
}
