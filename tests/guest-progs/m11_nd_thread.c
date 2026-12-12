// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D836): the thread start of The Last of Us Part I's
// ndsys::CreateThread (corelib/system/platform/thread-win.cpp), call for
// call, as tlou-i.exe 1.1.5.0 makes it at 0x1404123b0:
//
//   CreateThread(NULL, size, start, arg, CREATE_SUSPENDED, &tid)
//                           (its static CRT's _beginthreadex); the game
//                           asserts "threadHandle != 0" (line 251)
//   SetThreadDescription(h, name)
//                           the game asserts the HRESULT nonzero
//                           ("retval", line 266): on success it is
//                           HRESULT_FROM_NT(STATUS_SUCCESS), 0x10000000
//   SetThreadPriority(h, p) asserted nonzero (line 269)
//   SetThreadAffinityMask(h, mask & process mask)
//                           asserted nonzero (line 288)
//   ResumeThread(h)
//
// Then GetThreadDescription's HRESULT and text, an empty description, and
// both functions on a handle that is not a thread and on one that names
// nothing: HRESULT_FROM_NT of the NTSTATUS each time. Golden output from
// the pinned Wine, which answers the same (D75, D836). Masks and handles
// are compared, never printed.

#include "k32.h"

static volatile LONG named_ok;

static int wide_eq(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static DWORD WINAPI worker(LPVOID p) {
    PWSTR d = 0;
    HRESULT hr = GetThreadDescription(GetCurrentThread(), &d);
    named_ok = hr == (HRESULT)0x10000000 && d && wide_eq(d, L"NdJobWorkerThread 0");
    LocalFree(d);
    return (DWORD)(ULONG_PTR)p;
}

void entry(void) {
    DWORD tid = 0;
    HANDLE h = CreateThread(0, 0x40000, worker, (LPVOID)7, CREATE_SUSPENDED, &tid);
    check("create suspended", h != 0 && tid != 0);

    HRESULT hr = SetThreadDescription(h, L"NdJobWorkerThread 0");
    show("set description hr", (DWORD)hr);
    check("set description retval nonzero", hr != 0);
    check("set description succeeded", SUCCEEDED(hr));

    PWSTR d = 0;
    hr = GetThreadDescription(h, &d);
    show("get description hr", (DWORD)hr);
    check("get description text", d && wide_eq(d, L"NdJobWorkerThread 0"));
    LocalFree(d);

    result("set priority", SetThreadPriority(h, THREAD_PRIORITY_ABOVE_NORMAL));

    DWORD_PTR process = 0, system = 0;
    result("process affinity", GetProcessAffinityMask(GetCurrentProcess(), &process, &system));
    DWORD_PTR lowest = process & (~process + 1);
    DWORD_PTR previous = SetThreadAffinityMask(h, lowest);
    check("set affinity retval nonzero", previous != 0);
    check("previous mask within the process mask", (previous & ~process) == 0);

    DWORD count = ResumeThread(h);
    out("resume previous count ");
    dec(count);
    out("\n");
    check("wait", WaitForSingleObject(h, 10000) == WAIT_OBJECT_0);
    DWORD code = 0;
    GetExitCodeThread(h, &code);
    out("exit code ");
    dec(code);
    out("\n");
    check("thread saw its description", named_ok);

    hr = SetThreadDescription(GetCurrentThread(), L"");
    show("set empty description hr", (DWORD)hr);
    d = 0;
    hr = GetThreadDescription(GetCurrentThread(), &d);
    show("get empty description hr", (DWORD)hr);
    check("empty description text", d && d[0] == 0);
    LocalFree(d);

    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    show("set description on an event hr", (DWORD)SetThreadDescription(ev, L"x"));
    d = (PWSTR)1;
    show("get description on an event hr", (DWORD)GetThreadDescription(ev, &d));
    check("get description on an event clears the pointer", d == 0);
    CloseHandle(ev);

    HANDLE bogus = (HANDLE)(ULONG_PTR)0x7ffc;
    show("set description on a bad handle hr", (DWORD)SetThreadDescription(bogus, L"x"));
    d = (PWSTR)1;
    show("get description on a bad handle hr", (DWORD)GetThreadDescription(bogus, &d));
    check("get description on a bad handle clears the pointer", d == 0);

    CloseHandle(h);
    ExitProcess(0);
}
