// level: crt
//
// Observation only: Wow64GetThreadContext, Wow64SetThreadContext and
// GetThreadContext of 64-bit code on a 64-bit thread and on the threads of a
// 32-bit process (D1191). Needs m11_wow64_context_probe.exe beside it, which it
// starts suspended and then lets run. Then what D1190, D1218 and D1219 infer
// of any thread. No addresses.
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <tlhelp32.h>
#include "m11_context_wait.h"

#define ALL32 (WOW64_CONTEXT_FULL | WOW64_CONTEXT_FLOATING_POINT | WOW64_CONTEXT_EXTENDED_REGISTERS | WOW64_CONTEXT_SEGMENTS)

static DWORD WINAPI idle(void *arg) {
    (void)arg;
    Sleep(INFINITE);
    return 0;
}

static void both(const char *what, HANDLE t) {
    WOW64_CONTEXT w = {.ContextFlags = ALL32};
    SetLastError(0);
    int ok = Wow64GetThreadContext(t, &w);
    printf("%s: Wow64GetThreadContext %d error %lu flags %#lx cs %#lx ss %#lx fs %#lx eflags %#lx eip!=0 %d esp!=0 %d\n", what, ok,
           GetLastError(), w.ContextFlags, w.SegCs, w.SegSs, w.SegFs, w.EFlags, w.Eip != 0, w.Esp != 0);
    printf("  ebp %s ecx!=0 %d edx!=0 %d esi!=0 %d edi!=0 %d cw %#lx mxcsr %#lx\n", w.Ebp ? "not 0" : "0", w.Ecx != 0, w.Edx != 0, w.Esi != 0,
           w.Edi != 0, w.FloatSave.ControlWord, *(DWORD *)&w.ExtendedRegisters[24]);
    CONTEXT c = {.ContextFlags = CONTEXT_FULL | CONTEXT_SEGMENTS};
    SetLastError(0);
    ok = GetThreadContext(t, &c);
    printf("  GetThreadContext %d error %lu cs %#x rip above 4 GB %d, rip is eip %d\n", ok, GetLastError(), c.SegCs, c.Rip >> 32 != 0,
           (DWORD)c.Rip == w.Eip);
    SetLastError(0);
    ok = Wow64SetThreadContext(t, &w);
    printf("  Wow64SetThreadContext %d error %lu\n", ok, GetLastError());
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    HANDLE t = CreateThread(NULL, 0, idle, NULL, CREATE_SUSPENDED, NULL);
    both("a 64-bit thread, not started", t);
    ResumeThread(t);
    Sleep(50);
    SuspendThread(t);
    both("a 64-bit thread in a call", t);
    WOW64_CONTEXT w = {.ContextFlags = ALL32};
    SetLastError(0);
    int ok = Wow64GetThreadContext((HANDLE)0x9998, &w);
    printf("a bad handle: %d error %lu\n", ok, GetLastError());

    char path[MAX_PATH], line[MAX_PATH + 16];
    GetModuleFileNameA(NULL, path, sizeof path);
    strcpy(strrchr(path, '\\') + 1, "m11_wow64_context_probe.exe");
    snprintf(line, sizeof line, "\"%s\" idle", path);
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(path, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &si, &pi)) {
        printf("no 32-bit process: error %lu\n", GetLastError());
        return 0;
    }
    both("the main thread of a 32-bit process, not started", pi.hThread);
    ResumeThread(pi.hThread);
    Sleep(1000);
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    THREADENTRY32 e = {.dwSize = sizeof e};
    for (int more = Thread32First(snap, &e); more; more = Thread32Next(snap, &e)) {
        if (e.th32OwnerProcessID != pi.dwProcessId)
            continue;
        t = OpenThread(THREAD_ALL_ACCESS, FALSE, e.th32ThreadID);
        SuspendThread(t);
        both(e.th32ThreadID == pi.dwThreadId ? "its main thread, asleep" : "another of its threads", t);
        ResumeThread(t);
        CloseHandle(t);
    }
    TerminateProcess(pi.hProcess, 0);
    printf("-- wait\n");
    context_wait();
    printf("-- odd\n");
    context_odd();
    printf("-- flags\n");
    context_flags();
    return 0;
}
