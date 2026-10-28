// level: kernel32-only
// link: crt_exitwatch msvcrt_state
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 08 (D121): which exit paths flush msvcrt's streams. The program
// writes 8 bytes to a buffered stream on exitflush.txt, then ends by the
// path its argument names; crt_exitwatch.dll, detached after msvcrt.dll,
// checks the file and gives the exit code (see crt_exitwatch.c).
// - "ExitProcess": a process that ends without exit or _cexit still gets
//   its buffered bytes, written by msvcrt's process detach as a fallback
//   (the pinned Wine agrees; case msvcrt_flush_detach).
// - "_exit": "_exit and _Exit terminate the process without ... flushing
//   stream buffers" ("exit, _Exit, _exit, quick_exit", Microsoft Learn),
//   and the detach does not flush them either; the pinned Wine's detach
//   does, so this is a self-check (D49, case msvcrt_noflush_exit).
// - "_amsg_exit": ends as _exit does, with exit code 255 (D118); the same
//   (case msvcrt_noflush_amsg).
// exit and _cexit flush; that is in msvcrt_stdio.

#include "k32.h"

typedef struct {
    char *_ptr;
    int _cnt;
    char *_base;
    int _flag, _file, _charbuf, _bufsiz;
    char *_tmpfname;
} MFILE;
__declspec(dllimport) MFILE *__cdecl fopen(const char *, const char *);
__declspec(dllimport) int __cdecl fputs(const char *, MFILE *);
__declspec(dllimport) void __cdecl _amsg_exit(int);
__declspec(dllimport) void __cdecl exitwatch_expect(int);
// _exit comes from <windows.h>'s <stdlib.h>, without dllimport: it binds
// to libmsvcrt_state.a's import thunk.

void entry(void) {
    const char *mode = GetCommandLineA();
    for (const char *p = mode; *p; p++)
        if (*p == ' ')
            mode = p + 1;
    MFILE *f = fopen("exitflush.txt", "w");
    if (!f || fputs("buffered", f) < 0) {
        out("FAIL fopen and fputs\n");
        ExitProcess(1);
    }
    if (same(mode, "ExitProcess")) {
        exitwatch_expect(8);
        ExitProcess(0);
    } else if (same(mode, "_exit")) {
        exitwatch_expect(0);
        _exit(0);
    } else if (same(mode, "_amsg_exit")) {
        exitwatch_expect(0);
        _amsg_exit(2);
    }
    out("FAIL unknown mode\n");
    ExitProcess(1);
}
