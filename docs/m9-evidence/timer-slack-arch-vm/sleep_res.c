// scratch: Sleep(1) (or a 1 ms wait timeout) with or without NtSetTimerResolution(1 ms)
#include "bench.h"
#define OPERATIONS 500
typedef LONG(WINAPI *SetRes)(ULONG, BOOLEAN, PULONG);
void entry(void) {
    if (REQ) {
        SetRes set = (SetRes)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtSetTimerResolution");
        ULONG cur = 0;
        if (!set || set(10000, TRUE, &cur) != 0) bench_fail("NtSetTimerResolution");
    }
    HANDLE ev = CreateEventA(0, FALSE, FALSE, 0);
    LONGLONG f = bench_frequency(), s = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        if (WAIT) { if (WaitForSingleObject(ev, 1) != WAIT_TIMEOUT) bench_fail("wait"); }
        else Sleep(1);
    }
    bench_report("sleep-res", OPERATIONS, f, s, bench_now(), OPERATIONS);
}
