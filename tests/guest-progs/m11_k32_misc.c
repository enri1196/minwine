// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D1121, D1122): the rest of kernel32's small functions:
// SetTimerQueueTimer, CancelTimerQueueTimer, RegisterWaitForSingleObjectEx,
// GetNamedPipeHandleStateA, Get/SetNamedPipeAttribute, GlobalAddAtomEx,
// SetEnvironmentStringsA, the Toolhelp heap lists and Module32First/Next,
// ReleasePseudoConsole and Beep's argument errors (no sound is played).
// Documented (Learn): the atom, environment, heap-list and Beep lines; the
// rest follows the SDK's prototypes, its errors those of native runs
// 51620172278 (D1158) and 51756426351 (D1261), or inferred. A wait on a bad
// handle ends the program: it is a child.
// Self-checking (D49): Wine lacks most of these.

#include "k32.h"
#include <tlhelp32.h>

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    failures += !ok;
}

static void fails_with(const char *label, int ok, DWORD error) {
    DWORD e = GetLastError();
    verify(label, !ok && e == error);
    if (ok || e != error)
        show("  got", e);
}

static FARPROC get(const char *name) {
    return GetProcAddress(GetModuleHandleW(L"kernel32.dll"), name);
}

static VOID CALLBACK fired(PVOID event, BOOLEAN timeout) {
    if (timeout)
        SetEvent(event);
}

static VOID CALLBACK signalled(PVOID event, BOOLEAN timeout) {
    if (!timeout)
        SetEvent(event);
}

static void timers(void) {
    HANDLE(WINAPI * set)(HANDLE, WAITORTIMERCALLBACK, PVOID, DWORD, DWORD, BOOL) = (void *)get("SetTimerQueueTimer");
    BOOL(WINAPI * cancel)(HANDLE, HANDLE) = (void *)get("CancelTimerQueueTimer");
    HANDLE(WINAPI * wait)(HANDLE, WAITORTIMERCALLBACK, PVOID, ULONG, ULONG) =
        (void *)get("RegisterWaitForSingleObjectEx");
    HANDLE e = CreateEventW(0, 0, 0, 0), q = CreateTimerQueue();
    HANDLE t = set(q, fired, e, 10, 0, FALSE);
    verify("SetTimerQueueTimer", t != 0 && WaitForSingleObject(e, 10000) == WAIT_OBJECT_0);
    HANDLE late = set(q, fired, e, 200000, 0, TRUE);
    verify("CancelTimerQueueTimer", late != 0 && cancel(q, late) && WaitForSingleObject(e, 50) == WAIT_TIMEOUT);
    DeleteTimerQueueEx(q, INVALID_HANDLE_VALUE);

    HANDLE object = CreateEventW(0, 0, 0, 0);
    HANDLE w = wait(object, signalled, e, INFINITE, WT_EXECUTEONLYONCE);
    SetEvent(object);
    verify("RegisterWaitForSingleObjectEx", w != 0 && WaitForSingleObject(e, 10000) == WAIT_OBJECT_0);
    UnregisterWaitEx(w, INVALID_HANDLE_VALUE);
    // No handle and the process's pseudo handle are refused.
    fails_with("  a wait on NULL", wait(0, signalled, e, 10, WT_EXECUTEONLYONCE) != 0, ERROR_INVALID_PARAMETER);
    fails_with("  a wait on this process", wait(GetCurrentProcess(), signalled, e, 10, WT_EXECUTEONLYONCE) != 0,
               ERROR_INVALID_PARAMETER);
}

static VOID CALLBACK ignored(PVOID p, BOOLEAN timeout) {
    (void)p, (void)timeout;
}

/// This program again with a word: it registers a wait on a bad handle.
static void bad_wait(void) {
    static WCHAR line[MAX_PATH + 8];
    static STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    line[0] = L'"';
    DWORD n = 1 + GetModuleFileNameW(0, line + 1, MAX_PATH), code = 0;
    line[n++] = L'"';
    line[n++] = L' ';
    line[n++] = L'w';
    si.cb = sizeof si;
    verify("a wait on a bad handle", CreateProcessW(0, line, 0, 0, FALSE, 0, 0, 0, &si, &pi));
    WaitForSingleObject(pi.hProcess, 20000);
    GetExitCodeProcess(pi.hProcess, &code);
    verify("  ends the program", code == 0xC000070A); // STATUS_THREADPOOL_HANDLE_EXCEPTION
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

static void pipes(void) {
    BOOL(WINAPI * attribute)(HANDLE, int, const char *, void *, SIZE_T *) = (void *)get("GetNamedPipeAttribute");
    BOOL(WINAPI * set)(HANDLE, int, const char *, void *, SIZE_T) = (void *)get("SetNamedPipeAttribute");
    HANDLE s = CreateNamedPipeW(L"\\\\.\\pipe\\m11_k32_misc", PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE, 2, 64, 64, 0, 0);
    HANDLE c = CreateFileW(L"\\\\.\\pipe\\m11_k32_misc", GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0);
    DWORD state = 9, count = 9, pid = 0;
    verify("GetNamedPipeHandleStateA",
           GetNamedPipeHandleStateA(c, &state, &count, 0, 0, 0, 0) && state == 0 && count == 1);
    char user[64] = "unset";
    fails_with("  a client's user name", GetNamedPipeHandleStateA(c, 0, 0, 0, 0, user, 64), ERROR_INVALID_FUNCTION);

    SIZE_T n = sizeof pid;
    verify("GetNamedPipeAttribute", attribute(s, 1, "ClientProcessId", &pid, &n) && n == 4 &&
                                        pid == GetCurrentProcessId());
    fails_with("  no such attribute", attribute(s, 1, "None", &pid, &n), ERROR_NOT_FOUND);
    fails_with("  no such type", attribute(s, 7, "ClientProcessId", &pid, &n), ERROR_INVALID_PARAMETER);
    fails_with("  no pipe", attribute((HANDLE)0x1234, 1, "ClientProcessId", &pid, &n), ERROR_INVALID_HANDLE);
    pid = 0, n = sizeof pid;
    verify("  the server of the pipe", attribute(s, 0, "ServerProcessId", &pid, &n) && n == 4 &&
                                           pid == GetCurrentProcessId());
    verify("SetNamedPipeAttribute", set(s, 0, "Name", "x", 1) && set(s, 1, "Name", "y", 1) && set(s, 2, "Name", "z", 1));
    // That they are read back is inferred.
    char v[3] = {0};
    int back = 1;
    for (int i = 0; i < 3; i++) {
        n = 1;
        back = back && attribute(s, i, "Name", v + i, &n) && n == 1;
    }
    verify("  read back", back && v[0] == 'x' && v[1] == 'y' && v[2] == 'z');
    fails_with("  no such type", set(s, 7, "Name", "x", 1), ERROR_INVALID_PARAMETER);
    CloseHandle(c);
    CloseHandle(s);
}

static void atoms(void) {
    ATOM(WINAPI * addw)(LPCWSTR, DWORD) = (void *)get("GlobalAddAtomExW");
    ATOM(WINAPI * adda)(LPCSTR, DWORD) = (void *)get("GlobalAddAtomExA");
    ATOM a = addw(L"km_atom", 0);
    verify("GlobalAddAtomExW", a >= 0xC000);
    verify("GlobalAddAtomExA", adda("KM_ATOM", 0) == a && GlobalFindAtomW(L"km_atom") == a);
    GlobalDeleteAtom(a);
    GlobalDeleteAtom(a);
    verify("  two references", !GlobalFindAtomW(L"km_atom"));
}

static void environment(void) {
    BOOL(WINAPI * set)(const char *) = (void *)get("SetEnvironmentStringsA");
    char v[16];
    verify("SetEnvironmentStringsA", set("KM_ONE=1\0KM_TWO=\xE9\0"));
    WCHAR w[4] = {0};
    verify("  its variables", GetEnvironmentVariableA("KM_ONE", v, sizeof v) == 1 && v[0] == '1' &&
                                  GetEnvironmentVariableW(L"KM_TWO", w, 4) == 1 && w[0] == 0xE9);
    WCHAR *all = GetEnvironmentStringsW(), *p = all;
    int n = 0;
    for (; *p; n++, p++)
        while (*p)
            p++;
    verify("  and no other", n == 2);
    FreeEnvironmentStringsW(all);
}

static void toolhelp(void) {
    const DWORD me = GetCurrentProcessId();
    HANDLE heap = HeapCreate(0, 0, 0);
    void *a = HeapAlloc(heap, 0, 100), *b = HeapAlloc(heap, 0, 5000);
    HANDLE h = CreateToolhelp32Snapshot(TH32CS_SNAPHEAPLIST | TH32CS_SNAPMODULE, me);
    verify("a heap and module snapshot", h != INVALID_HANDLE_VALUE);
    HEAPLIST32 l = {sizeof l};
    int mine = 0, defaults = 0, heaps = 0;
    for (BOOL ok = Heap32ListFirst(h, &l); ok; ok = Heap32ListNext(h, &l)) {
        heaps++;
        mine += l.th32HeapID == (ULONG_PTR)heap && l.dwFlags == 0 && l.th32ProcessID == me;
        defaults += l.th32HeapID == (ULONG_PTR)GetProcessHeap() && l.dwFlags == HF32_DEFAULT;
    }
    fails_with("  the end", 0, ERROR_NO_MORE_FILES);
    verify("  both heaps once", mine == 1 && defaults == 1 && heaps == (int)GetProcessHeaps(0, 0));
    l.dwSize = 4;
    fails_with("  a wrong dwSize", Heap32ListFirst(h, &l), ERROR_BAD_LENGTH);

    HEAPENTRY32 e = {sizeof e};
    int found_a = 0, found_b = 0, blocks = 0;
    for (BOOL ok = Heap32First(&e, me, (ULONG_PTR)heap); ok && blocks < 10000; ok = Heap32Next(&e)) {
        blocks++;
        found_a += e.dwAddress == (ULONG_PTR)a && e.dwBlockSize == 100 && e.dwFlags == LF32_FIXED;
        found_b += e.dwAddress == (ULONG_PTR)b && e.dwBlockSize == 5000 && e.th32HeapID == (ULONG_PTR)heap;
    }
    fails_with("  the blocks' end", 0, ERROR_NO_MORE_FILES);
    verify("  both blocks once", found_a == 1 && found_b == 1);
    SetLastError(4660);
    fails_with("  no heap, last error kept", Heap32First(&e, me, 0x12340), 4660);
    fails_with("  no process", Heap32First(&e, 0x7FFFFFF0, (ULONG_PTR)heap), ERROR_INVALID_PARAMETER);

    // The walk goes on after the block it stands at is freed.
    int first = Heap32First(&e, me, (ULONG_PTR)heap);
    HeapFree(heap, 0, (void *)e.dwAddress);
    verify("  a freed block", first && (Heap32Next(&e) || GetLastError() == ERROR_NO_MORE_FILES ||
                                        GetLastError() == ERROR_INVALID_DATA));
    HeapDestroy(heap);

#undef MODULEENTRY32
#undef Module32First
#undef Module32Next
    static MODULEENTRY32 m;
    m.dwSize = sizeof m;
    int exe = 0, k32 = 0;
    char path[MAX_PATH];
    GetModuleFileNameA(0, path, MAX_PATH);
    const char *name = path;
    for (const char *p = path; *p; p++)
        if (*p == '\\')
            name = p + 1;
    for (BOOL ok = Module32First(h, &m); ok; ok = Module32Next(h, &m)) {
        exe += lstrcmpiA(m.szModule, name) == 0 && m.hModule == GetModuleHandleW(0);
        k32 += lstrcmpiA(m.szModule, "kernel32.dll") == 0 && m.modBaseAddr == (BYTE *)GetModuleHandleW(L"kernel32.dll");
    }
    fails_with("Module32Next's end", 0, ERROR_NO_MORE_FILES);
    verify("  the program and kernel32", exe == 1 && k32 == 1);
    Module32First(h, &m);
    verify("  the first one's path", lstrcmpiA(m.szExePath, path) == 0);
    m.dwSize = 4;
    fails_with("  a small dwSize", Module32First(h, &m), ERROR_BAD_LENGTH);
    CloseHandle(h);
}

static void consoles(void) {
    HRESULT(WINAPI * release)(HPCON) = (void *)get("ReleasePseudoConsole");
    HANDLE in_r, in_w, out_r, out_w;
    HPCON pc = 0;
    CreatePipe(&in_r, &in_w, 0, 0);
    CreatePipe(&out_r, &out_w, 0, 0);
    verify("a pseudoconsole", CreatePseudoConsole((COORD){80, 25}, in_r, out_w, 0, &pc) == S_OK);
    CloseHandle(in_r);
    CloseHandle(out_w);
    verify("ReleasePseudoConsole", release(pc) == S_OK);
    ClosePseudoConsole(pc);
    verify("  of none", release(0) == E_INVALIDARG);
    CloseHandle(in_w);
    CloseHandle(out_r);
}

void entry(void) {
    const WCHAR *c = GetCommandLineW();
    while (c[0] && c[1])
        c++;
    if (*c == L'w') {
        HANDLE(WINAPI * wait)(HANDLE, WAITORTIMERCALLBACK, PVOID, ULONG, ULONG) =
            (void *)get("RegisterWaitForSingleObjectEx");
        wait((HANDLE)0x1234, ignored, 0, 10, WT_EXECUTEONLYONCE);
        ExitProcess(1);
    }
    timers();
    bad_wait();
    pipes();
    atoms();
    toolhelp();
    consoles();
    fails_with("Beep below 37 Hz", Beep(36, 1), ERROR_INVALID_PARAMETER);
    fails_with("Beep above 32767 Hz", Beep(32768, 1), ERROR_INVALID_PARAMETER);
    environment();
    out(failures ? "done with failures\n" : "done\n");
    ExitProcess(failures);
}
