// level: crt
//
// M8b Task 21 phase 4 (D183): ucrtbase's undocumented _seh_filter_dll,
// the filter a DLL's startup code wraps around its entry point. The oracle
// decision: continue the search (0) for every exception code, with the
// signal handlers at their defaults, set or ignored, and call no handler.
// Unverified on Windows.
#include <signal.h>
#include <stdio.h>
#include <windows.h>

int __cdecl _seh_filter_dll(unsigned long code, EXCEPTION_POINTERS *info);

static int hits;
static void on_signal(int s) {
    (void)s;
    hits++;
}

int main(void) {
    EXCEPTION_RECORD record = {0};
    CONTEXT context = {0};
    EXCEPTION_POINTERS info = {&record, &context};
    const unsigned long codes[] = {0xC0000005, 0xE06D7363, 0xC0000094, 0xC000008E, 0xC000001D,
                                   0xC0000096, 0x80000003, 0xC00000FD, 0x40010005};
    const char *modes[] = {"default handlers", "handlers set", "signals ignored"};
    for (int mode = 0; mode < 3; mode++) {
        void (*h)(int) = mode == 0 ? SIG_DFL : mode == 1 ? on_signal : SIG_IGN;
        signal(SIGSEGV, h);
        signal(SIGFPE, h);
        signal(SIGILL, h);
        for (unsigned i = 0; i < sizeof codes / sizeof *codes; i++) {
            record.ExceptionCode = codes[i];
            printf("%s: %08lx -> %d\n", modes[mode], codes[i], _seh_filter_dll(codes[i], &info));
        }
    }
    signal(SIGSEGV, SIG_DFL);
    signal(SIGFPE, SIG_DFL);
    signal(SIGILL, SIG_DFL);
    printf("NULL pointers: %d\n", _seh_filter_dll(0xC0000005, NULL));
    printf("handler calls: %d\n", hits);
    return 0;
}
