// level: crt
// link: psapi advapi32 synchronization
// cflags: -fms-extensions
//
// M11, D1445, observes only: what was open about kernelbase's functions for memory,
// waits, threads and processes after run B27, and after the review of the three areas. Both widths (the 32-bit program,
// m11_wow64_kernelbase_questions.c, includes this file).
#include "edges.h"

#include <processsnapshot.h>
#include <psapi.h>

#define me GetCurrentProcess()

static void q_names(void) {
    WCHAR out[300], big[300];
    SetCurrentDirectoryW(L"C:\\Windows");
    static const WCHAR *const paths[] = {L"C:", L"c:", L"C:.", L"C:x", L"C:\\", L"C: ", L"C:..", L"\\\\?\\C:", L"D:"};
    for (int i = 0; i < 9; i++) {
        wcscpy(out, L"-");
        DWORD n = GetFullPathNameW(paths[i], 300, out, NULL);
        printf("observe Q-names: GetFullPathNameW(%ls): %lu \"%ls\"\n", paths[i], n, out);
    }
    SetCurrentDirectoryW(L"C:\\");
    GetFullPathNameW(L"C:", 300, out, NULL);
    printf("observe Q-names: in C:\\, C: is \"%ls\"\n", out);
    SetCurrentDirectoryW(directory);
    SAY("OpenMutexW(\"\")", OpenMutexW(MUTEX_ALL_ACCESS, FALSE, L"") != NULL);
    SAY("OpenMutexW(NULL)", OpenMutexW(MUTEX_ALL_ACCESS, FALSE, NULL) != NULL);
    SAY("OpenMutexA(\"\")", OpenMutexA(MUTEX_ALL_ACCESS, FALSE, "") != NULL);
    SAY("OpenSemaphoreW(\"\")", OpenSemaphoreW(SEMAPHORE_ALL_ACCESS, FALSE, L"") != NULL);
    SAY("OpenSemaphoreW(NULL)", OpenSemaphoreW(SEMAPHORE_ALL_ACCESS, FALSE, NULL) != NULL);
    SAY("OpenWaitableTimerW(\"\")", OpenWaitableTimerW(TIMER_ALL_ACCESS, FALSE, L"") != NULL);
    SAY("OpenWaitableTimerW(NULL)", OpenWaitableTimerW(TIMER_ALL_ACCESS, FALSE, NULL) != NULL);
    SAY("OpenFileMappingW(\"\")", OpenFileMappingW(FILE_MAP_READ, FALSE, L"") != NULL);
    SAY("OpenFileMappingW(NULL)", OpenFileMappingW(FILE_MAP_READ, FALSE, NULL) != NULL);
    SAY("CreateMutexW(\"\")", CreateMutexW(NULL, FALSE, L"") != NULL);
    SAY("CreateEventW(\"\\\\\")", CreateEventW(NULL, FALSE, FALSE, L"\\") != NULL);
    SAY("CreateEventW(\"a\\\\b\")", CreateEventW(NULL, FALSE, FALSE, L"a\\b") != NULL);
    static const WCHAR *const aliases[] = {L"", L"a\\b", L"\\", L"a\\", L" "};
    for (int i = 0; i < 5; i++) {
        WCHAR name[30];
        swprintf(name, 30, L"questions-%d", i);
        HANDLE b = CreateBoundaryDescriptorW(name, 0);
        BYTE sid[SECURITY_MAX_SID_SIZE];
        DWORD n = sizeof sid;
        CreateWellKnownSid(WinWorldSid, NULL, sid, &n);
        AddSIDToBoundaryDescriptor(&b, sid);
        printf("observe Q-names: a namespace called \"%ls\"\n", aliases[i]);
        SAY("CreatePrivateNamespaceW", CreatePrivateNamespaceW(NULL, b, aliases[i]) != NULL);
        SAY("OpenPrivateNamespaceW", OpenPrivateNamespaceW(b, aliases[i]) != NULL);
        DeleteBoundaryDescriptor(b);
    }
    for (int i = 0; i < 299; i++)
        big[i] = L'n';
    big[299] = 0;
    SAY("CreateEventW(299 characters)", CreateEventW(NULL, FALSE, FALSE, big) != NULL);
    big[260] = 0;
    SAY("CreateEventW(260 characters)", CreateEventW(NULL, FALSE, FALSE, big) != NULL);
    big[259] = 0;
    SAY("CreateEventW(259 characters)", CreateEventW(NULL, FALSE, FALSE, big) != NULL);
}

static void class_of(DWORD c) {
    SetPriorityClass(me, NORMAL_PRIORITY_CLASS);
    SetLastError(777);
    BOOL well = SetPriorityClass(me, c);
    DWORD e = GetLastError();
    printf("observe Q-class: SetPriorityClass(0x%lX): %d, error %lu, class 0x%lX\n", c, well, e, GetPriorityClass(me));
    SetPriorityClass(me, NORMAL_PRIORITY_CLASS);
}
static void q_class(void) {
    static const DWORD classes[] = {0x20, 0x40, 0x80, 0x4000, 0x8000, 0x10000};
    for (int i = 0; i < 6; i++)
        for (int j = i + 1; j < 6; j++)
            class_of(classes[i] | classes[j]);
    class_of(0x40000000), class_of(0x40000020), class_of(0x100020), class_of(0x300000), class_of(0x2000000);
}

static void child(void) { ExitProcess(33); }

static void start_flags(DWORD flags) {
    char line[MAX_PATH + 30], self[MAX_PATH];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    sprintf(line, "\"%s\" Q-child", self);
    STARTUPINFOA s = {.cb = sizeof s};
    PROCESS_INFORMATION p = {0};
    SetLastError(777);
    BOOL well = CreateProcessA(NULL, line, NULL, NULL, FALSE, flags, NULL, NULL, &s, &p);
    DWORD e = GetLastError(), code = 0;
    if (well) {
        ResumeThread(p.hThread);
        if (flags & 3)
            DebugActiveProcessStop(p.dwProcessId);
        if (WaitForSingleObject(p.hProcess, 2000))
            TerminateProcess(p.hProcess, 34), WaitForSingleObject(p.hProcess, 5000);
        GetExitCodeProcess(p.hProcess, &code);
        CloseHandle(p.hThread), CloseHandle(p.hProcess);
    }
    printf("observe Q-start: flags 0x%lX: %d, error %lu, the child ends with %lu\n", flags, well, well ? 0 : e, code);
    fflush(stdout);
}
static void q_start(void) {
    for (int bit = 0; bit < 32; bit++)
        // Not a console of its own, nor a protected process.
        if (bit != 4 && bit != 18)
            start_flags(1u << bit);
    start_flags(0x18), start_flags(0x08000008), start_flags(0x60), start_flags(0x1800);
    static const char *const names[] = {"the answer", "the settings", "the name", "the line"};
    char self[MAX_PATH], line[MAX_PATH + 30];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    for (int i = 0; i < 4; i++) {
        sprintf(line, "\"%s\" Q-child", self);
        STARTUPINFOA s = {.cb = sizeof s};
        PROCESS_INFORMATION p;
        DWORD before = handles();
        SAY(names[i], CreateProcessA(i == 2 ? (char *)nowhere : NULL, i == 3 ? (char *)nowhere : line, NULL, NULL,
                                     FALSE, 0, NULL, NULL, i == 1 ? (STARTUPINFOA *)nowhere : &s,
                                     i == 0 ? (PROCESS_INFORMATION *)nowhere : &p));
        printf("observe Q-start: %ld handles stay\n", (long)(handles() - before));
    }
}

static void q_modules(void) {
    WCHAR text[300];
    HMODULE k = GetModuleHandleW(L"kernel32.dll");
    static const DWORD rooms[] = {0, 1, 2, 5};
    for (int i = 0; i < 4; i++) {
        memset(text, 0x2D, sizeof text);
        SAY_NUMBER("GetModuleFileNameExW(NULL, room)", GetModuleFileNameExW(me, NULL, text, rooms[i]));
        printf("observe Q-modules: room %lu: units %d %d %d %d %d\n", rooms[i], text[0] != 0x2D2D, text[1] != 0x2D2D,
               text[2] != 0x2D2D, text[4] != 0x2D2D, text[5] != 0x2D2D);
        SAY_NUMBER("GetModuleBaseNameW(room)", GetModuleBaseNameW(me, k, text, rooms[i]));
        SAY_NUMBER("GetProcessImageFileNameW(room)", GetProcessImageFileNameW(me, text, rooms[i]));
        SAY_NUMBER("GetMappedFileNameW(room)", GetMappedFileNameW(me, k, text, rooms[i]));
    }
    SAY_NUMBER("GetMappedFileNameW(nowhere)", GetMappedFileNameW(me, k, (WCHAR *)nowhere, 300));
    SAY_NUMBER("GetMappedFileNameA(nowhere)", GetMappedFileNameA(me, k, (char *)nowhere, 300));
    SAY_NUMBER("GetMappedFileNameW(NULL)", GetMappedFileNameW(me, k, NULL, 300));
    SAY_NUMBER("GetProcessImageFileNameW(nowhere)", GetProcessImageFileNameW(me, (WCHAR *)nowhere, 300));
    SAY_NUMBER("GetProcessImageFileNameA(nowhere)", GetProcessImageFileNameA(me, (char *)nowhere, 300));
    SAY_NUMBER("GetModuleFileNameExW(NULL, nowhere)", GetModuleFileNameExW(me, NULL, (WCHAR *)nowhere, 300));
    SAY_NUMBER("GetModuleBaseNameW(nowhere)", GetModuleBaseNameW(me, k, (WCHAR *)nowhere, 300));
    SAY_NUMBER("GetModuleFileNameW(nowhere)", GetModuleFileNameW(k, (WCHAR *)nowhere, 300));
    SAY_NUMBER("GetModuleFileNameA(nowhere)", GetModuleFileNameA(k, (char *)nowhere, 300));

    typedef HRESULT(WINAPI * Register)(const WCHAR *, DWORD);
    typedef HRESULT(WINAPI * Settings)(HANDLE, WCHAR *, DWORD *, DWORD *);
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    Register set = (Register)(void *)GetProcAddress(k32, "RegisterApplicationRestart");
    Settings get = (Settings)(void *)GetProcAddress(k32, "GetApplicationRestartSettings");
    DWORD size = 0, flags = 9;
    HRESULT r = get(me, NULL, &size, &flags);
    printf("observe Q-restart: none set, no buffer, size 0: 0x%lX, size %lu, flags %lu\n", r, size, flags);
    r = set(L"line", 1);
    size = 0, flags = 9;
    printf("observe Q-restart: set: 0x%lX", r);
    r = get(me, NULL, &size, &flags);
    printf(", no buffer, size 0: 0x%lX, size %lu, flags %lu\n", r, size, flags);
    for (DWORD room = 3; room < 7; room++) {
        size = room, flags = 9;
        memset(text, 0x2D, sizeof text);
        r = get(me, text, &size, &flags);
        printf("observe Q-restart: size %lu: 0x%lX, size %lu, flags %lu, written %d\n", room, r, size, flags, text[0] != 0x2D2D);
    }
    size = 5;
    r = get(me, NULL, &size, &flags);
    printf("observe Q-restart: no buffer, size 5: 0x%lX, size %lu\n", r, size);
}

static VOID CALLBACK ticks(void *p, BOOLEAN fired) { (void)p, (void)fired; }
static VOID CALLBACK works(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)i, (void)p, (void)w; }
static DWORD WINAPI converts(void *p) {
    (void)p;
    ConvertThreadToFiber(NULL);
    return 0;
}
static DWORD WINAPI nothing(void *p) { return !p; }
static void q_pool(void) {
    HANDLE q = CreateTimerQueue(), t = NULL, u = NULL;
    SAY("CreateTimerQueueTimer(default)", CreateTimerQueueTimer(&u, NULL, ticks, NULL, 100000, 0, 0));
    SAY("CreateTimerQueueTimer(own)", CreateTimerQueueTimer(&t, q, ticks, NULL, 100000, 0, 0));
    SAY("DeleteTimerQueueTimer(NULL, the own queue's)", DeleteTimerQueueTimer(NULL, t, INVALID_HANDLE_VALUE));
    CreateTimerQueueTimer(&t, q, ticks, NULL, 100000, 0, 0);
    SAY("DeleteTimerQueueTimer(own, the default queue's)", DeleteTimerQueueTimer(q, u, INVALID_HANDLE_VALUE));
    SAY("DeleteTimerQueueEx(own)", DeleteTimerQueueEx(q, INVALID_HANDLE_VALUE));
    SAY("CreateTimerQueueTimer(no routine)", CreateTimerQueueTimer(&t, NULL, NULL, NULL, 100000, 0, 0));
    SAY("CreateThreadpoolWork(no routine)", CreateThreadpoolWork(NULL, NULL, NULL) != NULL);
    SAY("CreateThreadpoolTimer(no routine)", CreateThreadpoolTimer(NULL, NULL, NULL) != NULL);
    SAY("CreateThreadpoolWait(no routine)", CreateThreadpoolWait(NULL, NULL, NULL) != NULL);
    PTP_WORK w = CreateThreadpoolWork(works, NULL, NULL);
    SAY("SubmitThreadpoolWork", (SubmitThreadpoolWork(w), WaitForThreadpoolWorkCallbacks(w, FALSE), 1));
    CloseThreadpoolWork(w);
    LPTHREAD_START_ROUTINE both[] = {nothing, converts};
    for (int i = 0; i < 2; i++) {
        for (int j = 0; j < 20; j++)
            join(run(both[i], NULL));
        SIZE_T before = heap_blocks();
        for (int j = 0; j < 200; j++)
            join(run(both[i], NULL));
        printf("observe Q-pool: 200 threads that %s: %ld blocks stay\n", i ? "convert to a fiber" : "do nothing",
               (long)(heap_blocks() - before));
    }
}

static void q_waits(void) {
    HANDLE e = CreateEventW(NULL, TRUE, TRUE, NULL), s = CreateSemaphoreW(NULL, 1, 5, NULL);
    HANDLE all[70];
    for (int i = 0; i < 70; i++)
        all[i] = e;
    SAY_NUMBER("WaitForMultipleObjects(0)", WaitForMultipleObjects(0, all, FALSE, 0));
    SAY_NUMBER("WaitForMultipleObjects(65)", WaitForMultipleObjects(65, all, FALSE, 0));
    SAY_NUMBER("WaitForMultipleObjects(all, one twice)", WaitForMultipleObjects(2, all, TRUE, 0));
    SAY_NUMBER("WaitForMultipleObjects(nowhere)", WaitForMultipleObjects(2, (HANDLE *)nowhere, FALSE, 0));
    SAY_NUMBER("WaitForSingleObject(NULL)", WaitForSingleObject(NULL, 0));
    SAY("ReleaseSemaphore(0)", ReleaseSemaphore(s, 0, NULL));
    SAY("ReleaseSemaphore(-1)", ReleaseSemaphore(s, -1, NULL));
    SAY("ReleaseSemaphore(nowhere)", ReleaseSemaphore(s, 1, (LONG *)nowhere));
    LONG before = -1;
    ReleaseSemaphore(s, 1, &before);
    printf("observe Q-waits: the semaphore then had %ld\n", before);
    SAY("CreateSemaphoreW(6 of 5)", CreateSemaphoreW(NULL, 6, 5, NULL) != NULL);
    SAY("CreateSemaphoreW(0 of 0)", CreateSemaphoreW(NULL, 0, 0, NULL) != NULL);
    HANDLE timer = CreateWaitableTimerW(NULL, TRUE, NULL);
    SAY("SetWaitableTimer(nowhere)", SetWaitableTimer(timer, (LARGE_INTEGER *)nowhere, 0, NULL, NULL, FALSE));
    LARGE_INTEGER due = {.QuadPart = -10000};
    SAY("SetWaitableTimer(period -1)", SetWaitableTimer(timer, &due, -1, NULL, NULL, FALSE));
    SAY("SetWaitableTimer(resume)", SetWaitableTimer(timer, &due, 0, NULL, NULL, TRUE));
    SAY("SetEvent(a semaphore)", SetEvent(s));
    SAY("SignalObjectAndWait(a file)", SignalObjectAndWait(GetStdHandle(STD_OUTPUT_HANDLE), e, 0, FALSE) != WAIT_FAILED);
    int word = 1, other = 2;
    SAY("WaitOnAddress(size 3)", WaitOnAddress(&word, &other, 3, 0));
    SAY("WaitOnAddress(changed)", WaitOnAddress(&word, &other, 4, 0));
    SAY("WaitOnAddress(same)", WaitOnAddress(&word, &word, 4, 1));
}

// ------------------------------------------------------------ after the lead's review

#pragma clang diagnostic ignored "-Wdeprecated-declarations"
static DWORD WINAPI deletes_no_fiber(void *p) {
    (void)p;
    DWORD code = 0;
    FAULT_CODE(code, DeleteFiber(NULL));
    return code ? code : 77;
}
static void no_place(const char *what, DWORD n, DWORD code) {
    printf("Q-places: %s: %s%lu, exception 0x%lX\n", what, n > 1000 ? "about " : "", n > 1000 ? 1000 : n, code);
}
// NULL for a buffer that is said to have `size` characters.
static void places(DWORD size) {
    DWORD code = 0, n = 0;
    WCHAR me_w[MAX_PATH];
    GetModuleFileNameW(NULL, me_w, MAX_PATH);
    SetDllDirectoryW(L"C:\\Windows");
    SetEnvironmentVariableW(L"m11-q", L"a value");
    printf("Q-places: said to have %lu characters\n", size);
#define PLACE(f, call) do { n = 0; code = 0; FAULT_CODE(code, n = (call)); no_place(f, n, code); } while (0)
    PLACE("GetTempPathW", !!GetTempPathW(size, NULL));
    PLACE("GetTempPathA", !!GetTempPathA(size, NULL));
    PLACE("GetSystemDirectoryW", GetSystemDirectoryW(NULL, size));
    PLACE("GetSystemDirectoryA", GetSystemDirectoryA(NULL, size));
    PLACE("GetWindowsDirectoryW", GetWindowsDirectoryW(NULL, size));
    PLACE("GetCurrentDirectoryW", !!GetCurrentDirectoryW(size, NULL));
    PLACE("GetCurrentDirectoryA", !!GetCurrentDirectoryA(size, NULL));
    PLACE("GetFullPathNameW", GetFullPathNameW(L"C:\\Windows\\x", size, NULL, NULL));
    PLACE("GetFullPathNameA", GetFullPathNameA("C:\\Windows\\x", size, NULL, NULL));
    PLACE("GetLongPathNameW", GetLongPathNameW(L"C:\\Windows\\System32", NULL, size));
    PLACE("GetShortPathNameW", !!GetShortPathNameW(L"C:\\Windows\\System32", NULL, size));
    PLACE("SearchPathW", SearchPathW(NULL, L"kernel32.dll", NULL, size, NULL, NULL));
    PLACE("SearchPathA", SearchPathA(NULL, "kernel32.dll", NULL, size, NULL, NULL));
    PLACE("GetModuleFileNameW", !!GetModuleFileNameW(NULL, NULL, size));
    PLACE("GetModuleFileNameA", !!GetModuleFileNameA(NULL, NULL, size));
    PLACE("GetEnvironmentVariableW", GetEnvironmentVariableW(L"m11-q", NULL, size));
    PLACE("GetEnvironmentVariableA", GetEnvironmentVariableA("m11-q", NULL, size));
    PLACE("ExpandEnvironmentStringsW", ExpandEnvironmentStringsW(L"%m11-q%", NULL, size));
    PLACE("ExpandEnvironmentStringsA", ExpandEnvironmentStringsA("%m11-q%", NULL, size) != 0);
    PLACE("GetDllDirectoryA", GetDllDirectoryA(size, NULL));
    PLACE("GetProcessImageFileNameW", !!GetProcessImageFileNameW(me, NULL, size));
    PLACE("GetMappedFileNameW", !!GetMappedFileNameW(me, GetModuleHandleW(NULL), NULL, size));
    HANDLE f = CreateFileW(me_w, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    PLACE("GetFinalPathNameByHandleW", !!GetFinalPathNameByHandleW(f, NULL, size, 0));
    CloseHandle(f);
    PLACE("GetVolumePathNameW", GetVolumePathNameW(L"C:\\Windows", NULL, size));
    PLACE("GetVolumeNameForVolumeMountPointW", GetVolumeNameForVolumeMountPointW(L"C:\\", NULL, size));
    PLACE("QueryDosDeviceW", !!QueryDosDeviceW(L"C:", NULL, size));
    PLACE("GetComputerNameExW", (n = size, GetComputerNameExW(ComputerNameNetBIOS, NULL, &n)));
    SetDllDirectoryW(NULL);
}
static int temp_files(void) {
    WIN32_FIND_DATAW d;
    int n = 0;
    HANDLE h = FindFirstFileW(L"zzq*.tmp", &d);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    do
        n++, DeleteFileW(d.cFileName);
    while (FindNextFileW(h, &d));
    FindClose(h);
    return n;
}
static void q_places(void) {
    places(2);
    places(300);
    DWORD code = 0;
    UINT unique = 0;
    FAULT_CODE(code, unique = GetTempFileNameW(L".", L"zzq", 0, NULL));
    printf("Q-places: GetTempFileNameW: %s, exception 0x%lX, %d files are left\n", unique ? "a number" : "0", code, temp_files());
    SAY("FindFirstStreamW(no place)", FindFirstStreamW(L"C:\\Windows\\win.ini", FindStreamInfoStandard, NULL, 0) != INVALID_HANDLE_VALUE);
    HPSS s = NULL;
    SAY_NUMBER("PssCaptureSnapshot(no place)", PssCaptureSnapshot(me, PSS_CAPTURE_NONE, 0, NULL));
    SAY_NUMBER("PssCaptureSnapshot(no process, no place)", PssCaptureSnapshot(NULL, PSS_CAPTURE_NONE, 0, NULL));
    SAY_NUMBER("PssCaptureSnapshot(no process)", PssCaptureSnapshot(NULL, PSS_CAPTURE_NONE, 0, &s));
    SAY("WaitForDebugEvent(no place)", WaitForDebugEvent(NULL, 0));
}
static void q_review(void) {
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, 16), f = GlobalAlloc(GMEM_FIXED, 16);
    void *at = GlobalLock(h);
    printf("Q-review: GlobalLock: %u locks\n", GlobalFlags(h) & GMEM_LOCKCOUNT);
    void *wired = GlobalWire(h);
    printf("Q-review: GlobalWire: %s address, %u locks\n", wired == at ? "the same" : wired ? "another" : "no", GlobalFlags(h) & GMEM_LOCKCOUNT);
    SAY("Q-review: GlobalUnWire", GlobalUnWire(h));
    printf("Q-review: then %u locks\n", GlobalFlags(h) & GMEM_LOCKCOUNT);
    SAY("Q-review: GlobalUnWire again", GlobalUnWire(h));
    SAY("Q-review: GlobalUnWire once more", GlobalUnWire(h));
    GlobalFix(h);
    printf("Q-review: GlobalFix: %u locks\n", GlobalFlags(h) & GMEM_LOCKCOUNT);
    GlobalUnfix(h);
    printf("Q-review: GlobalUnfix: %u locks\n", GlobalFlags(h) & GMEM_LOCKCOUNT);
    LocalCompact(0);
    printf("Q-review: GlobalWire of fixed memory: %s\n", GlobalWire(f) == (void *)f ? "its address" : "another");
    SAY("Q-review: GlobalUnWire of fixed memory", GlobalUnWire(f));
    SAY("Q-review: GlobalWire of NULL", GlobalWire(NULL));
    GlobalFree(h);
    SAY("Q-review: GlobalWire of freed memory", GlobalWire(h));
    DWORD end = 1;
    HANDLE t = run(deletes_no_fiber, NULL);
    WaitForSingleObject(t, 5000);
    GetExitCodeThread(t, &end);
    printf("Q-review: DeleteFiber(NULL) in a thread that is no fiber: the thread ends with 0x%lX\n", end);
    static const WCHAR *const dots[] = {L".", L"..", L". .", L" .", L"no-such.", L"version", L"version.", L"version ", L"version. "};
    for (int i = 0; i < 9; i++) {
        SetLastError(0);
        HMODULE m = LoadLibraryW(dots[i]);
        printf("Q-review: LoadLibraryW(\"%ls\"): %s, error %lu\n", dots[i], m ? "loaded" : "not loaded", GetLastError());
        SetLastError(0);
        m = LoadLibraryExW(dots[i], NULL, LOAD_LIBRARY_AS_DATAFILE);
        printf("Q-review: the same as data: %s, error %lu\n", m ? "loaded" : "not loaded", GetLastError());
    }
    printf("Q-review: GetCurrentFiber of such a thread is %s\n", !GetCurrentFiber() ? "NULL" : (ULONG_PTR)GetCurrentFiber() < 0x10000 ? "a small number" : "an address");
}

static const struct part parts[] = {
    {"Q-names", q_names, ASKED}, {"Q-class", q_class, ASKED},     {"Q-start", q_start, ASKED}, {"Q-child", child, INNER},
    {"Q-modules", q_modules, ASKED}, {"Q-pool", q_pool, ASKED}, {"Q-waits", q_waits, ASKED}, {"Q-places", q_places, ASKED}, {"Q-review", q_review, ASKED},
};
EDGES("m11_kernelbase_questions", parts)
