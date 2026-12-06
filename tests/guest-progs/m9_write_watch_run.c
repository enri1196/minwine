// level: kernel32-only
// link: ntdll
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 52 slice 2 (D730): the native write-watch probe
// (m9_write_watch_probe.c, the source of native runs r1 to r3, compiled in
// unchanged) with ReadProcessMemory and WriteProcessMemory resolved at run
// time instead of imported: minwine's kernel32 has neither (post-M9 rows),
// and a missing static import ends the process at its first call. Where
// the function exists (Windows) the lines are the probe's own; where it
// does not, the call fails with ERROR_CALL_NOT_IMPLEMENTED (120) and the
// probe goes on. m9_write_watch.exe runs this program and compares its
// lines with native run r3's.

#include <windows.h>

typedef BOOL(WINAPI *pm_fn)(HANDLE, LPVOID, LPVOID, SIZE_T, SIZE_T *);

static BOOL pm_call(const char *name, HANDLE p, LPVOID a, LPVOID b, SIZE_T n, SIZE_T *done) {
    pm_fn f = (pm_fn)(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), name);
    if (!f) {
        if (done)
            *done = 0;
        SetLastError(ERROR_CALL_NOT_IMPLEMENTED);
        return FALSE;
    }
    return f(p, a, b, n, done);
}

static BOOL WINAPI ww_ReadProcessMemory(HANDLE p, LPCVOID from, LPVOID to, SIZE_T n, SIZE_T *done) {
    return pm_call("ReadProcessMemory", p, (LPVOID)from, to, n, done);
}

static BOOL WINAPI ww_WriteProcessMemory(HANDLE p, LPVOID to, LPCVOID from, SIZE_T n, SIZE_T *done) {
    return pm_call("WriteProcessMemory", p, to, (LPVOID)from, n, done);
}

#define ReadProcessMemory ww_ReadProcessMemory
#define WriteProcessMemory ww_WriteProcessMemory

#include "m9_write_watch_probe.c"
