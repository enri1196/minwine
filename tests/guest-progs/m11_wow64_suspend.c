// arch: x86
// level: crt
// link: ws2_32
//
// M11 (D1106, D1154): SuspendThread and TerminateThread on the threads of a
// 32-bit program: ones that run 32-bit code, wait, or hold a lock, and the
// exits after them. The 32-bit form of m11_k32_suspend.c. Self-checking
// (oracle = no); it checks the documented contract, except the lines marked
// "(rule)", which D1106 infers or decides for minwine. No addresses or ids.
// 32-bit programs have no GetThreadContext and SetThreadContext yet (D1143).
// The arguments are the children of the exit cases.
#include <winsock2.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

#define MARK 0x5AFEC0DEu
#define LIMIT 20000

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    fails += !ok;
}

static int ended(HANDLE t, DWORD code) {
    DWORD got = 0;
    return WaitForSingleObject(t, LIMIT) == WAIT_OBJECT_0 && GetExitCodeThread(t, &got) && got == code;
}

static HANDLE start(LPTHREAD_START_ROUTINE f, void *arg) {
    HANDLE t = CreateThread(NULL, 0, f, arg, 0, NULL);
    if (!t)
        check("a thread starts", 0);
    return t;
}

typedef struct {
    volatile LONG count;
    volatile LONG stop, ready;
    HANDLE object;
} work;

// Count until told to stop, with the mark in EBX only; 0 if a stop changed
// it, the flags' direction bit or the x87 stack.
static DWORD WINAPI spin(void *arg) {
    work *w = arg;
    DWORD mark = MARK;
    double kept;
    w->ready = 1;
    __asm__ volatile("fldpi\n1: incl (%2)\n\tcmpl $0, (%3)\n\tje 1b\n\tfstpl %1"
                     : "+b"(mark), "=m"(kept)
                     : "r"(&w->count), "r"(&w->stop)
                     : "memory", "cc");
    return mark == MARK && kept > 3.14 && kept < 3.15 ? 3 : 0;
}

// Wait for the object, with the mark on the stack only.
static DWORD WINAPI wait_object(void *arg) {
    work *w = arg;
    volatile DWORD mark = MARK;
    w->ready = 1;
    DWORD r = WaitForSingleObject(w->object, INFINITE);
    return mark == MARK ? 100 + r : 0;
}

static void wait_ready(work *w) {
    for (int i = 0; !w->ready && i < LIMIT; i++)
        Sleep(1);
}

static void running(void) {
    printf("-- a thread that runs\n");
    work w = {0};
    HANDLE t = start(spin, &w);
    wait_ready(&w);
    while (!w.count)
        Sleep(0);
    check("suspends", SuspendThread(t) == 0);
    LONG n = w.count;
    Sleep(30);
    check("does not run", w.count == n);
    check("counts", SuspendThread(t) == 1 && ResumeThread(t) == 2 && ResumeThread(t) == 1);
    for (int i = 0; w.count == n && i < LIMIT; i++)
        Sleep(1);
    check("runs again", w.count != n);
    int ok = 1;
    for (int i = 0; i < 2000; i++)
        ok &= SuspendThread(t) == 0 && ResumeThread(t) == 1;
    check("stops many times", ok);
    w.stop = 1;
    check("and keeps its registers", ended(t, 3));
    SetLastError(0);
    check("an ended thread does not suspend", SuspendThread(t) == (DWORD)-1 && GetLastError() == ERROR_ACCESS_DENIED);
    CloseHandle(t);
}

static void waiting(void) {
    printf("-- a thread that waits\n");
    work w = {0};
    w.object = CreateEventA(NULL, FALSE, FALSE, NULL);
    HANDLE t = start(wait_object, &w);
    wait_ready(&w);
    Sleep(30);
    check("suspends", SuspendThread(t) == 0);
    SetEvent(w.object);
    Sleep(30);
    check("takes no signal while suspended (rule)", WaitForSingleObject(w.object, 0) == WAIT_OBJECT_0);
    ResumeThread(t);
    check("still waits", WaitForSingleObject(t, 30) == WAIT_TIMEOUT);
    SetEvent(w.object);
    check("and gets the next one", ended(t, 100));
    CloseHandle(t);
    CloseHandle(w.object);
}

static DWORD WINAPI suspend_self(void *arg) {
    (void)arg;
    return 10 + SuspendThread(GetCurrentThread());
}

static volatile LONG mutual_done;
static HANDLE pair[2];

static DWORD WINAPI suspend_other(void *arg) {
    int me = (int)(INT_PTR)arg;
    for (int i = 0; i < 500; i++) {
        SuspendThread(pair[!me]);
        ResumeThread(pair[!me]);
    }
    InterlockedIncrement(&mutual_done);
    return 0;
}

static void counts(void) {
    printf("-- counts\n");
    HANDLE t = start(suspend_self, NULL);
    DWORD n = 0;
    for (int i = 0; !n && i < LIMIT; i++) {
        Sleep(1);
        n = ResumeThread(t);
    }
    check("a thread suspends itself", n == 1 && ended(t, 10));
    CloseHandle(t);

    for (int i = 0; i < 2; i++)
        pair[i] = CreateThread(NULL, 0, suspend_other, (void *)(INT_PTR)i, CREATE_SUSPENDED, NULL);
    // Each may stop the other; this thread keeps both going.
    for (int i = 0; mutual_done < 2 && i < LIMIT; i++) {
        ResumeThread(pair[0]);
        ResumeThread(pair[1]);
        Sleep(i > 100);
    }
    ResumeThread(pair[0]);
    ResumeThread(pair[1]);
    check("two threads suspend each other", WaitForMultipleObjects(2, pair, TRUE, LIMIT) == WAIT_OBJECT_0);

    work w = {0};
    t = start(spin, &w);
    int ok = 1;
    for (DWORD i = 0; i < 127; i++)
        ok &= SuspendThread(t) == i;
    check("127 levels", ok);
    SetLastError(0);
    check("and no more", SuspendThread(t) == (DWORD)-1 && GetLastError() == ERROR_SIGNAL_REFUSED);
    w.stop = 1;
    while (ResumeThread(t) > 1)
        ;
    check("are undone", ended(t, 3));
    CloseHandle(t);
}

static DWORD WINAPI hold_mutex(void *arg) {
    work *w = arg;
    WaitForSingleObject(w->object, INFINITE);
    w->ready = 1;
    Sleep(INFINITE);
    return 0;
}

static CRITICAL_SECTION section;
static volatile LONG entered;

static DWORD WINAPI enter(void *arg) {
    InterlockedIncrement((volatile LONG *)arg);
    EnterCriticalSection(&section);
    entered++;
    LeaveCriticalSection(&section);
    return 5;
}

static void killed(void) {
    printf("-- a thread that is ended\n");
    work w = {0};
    HANDLE t = start(spin, &w);
    wait_ready(&w);
    check("while it runs", TerminateThread(t, 21) && ended(t, 21));
    CloseHandle(t);
    int all = 1;
    for (DWORD i = 0; i < 200; i++) {
        memset(&w, 0, sizeof w);
        t = start(spin, &w);
        if (i & 1)
            wait_ready(&w);
        all &= TerminateThread(t, 1000 + i) && ended(t, 1000 + i);
        CloseHandle(t);
    }
    check("again and again, also as it starts", all);

    memset(&w, 0, sizeof w);
    t = start(spin, &w);
    wait_ready(&w);
    SuspendThread(t);
    LONG n = w.count;
    check("while it is suspended", TerminateThread(t, 22) && ended(t, 22) && w.count == n);
    CloseHandle(t);

    memset(&w, 0, sizeof w);
    w.object = CreateMutexA(NULL, FALSE, NULL);
    t = start(hold_mutex, &w);
    wait_ready(&w);
    Sleep(10);
    check("while it sleeps", TerminateThread(t, 23) && ended(t, 23));
    check("abandons its mutex", WaitForSingleObject(w.object, LIMIT) == WAIT_ABANDONED);
    CloseHandle(t);
    w.ready = 0;
    t = start(wait_object, &w);
    wait_ready(&w);
    Sleep(10);
    check("while it waits", TerminateThread(t, 24) && ended(t, 24));
    ReleaseMutex(w.object);
    check("and takes nothing afterwards", WaitForSingleObject(w.object, 0) == WAIT_OBJECT_0);
    CloseHandle(t);
    CloseHandle(w.object);

    // Waiters of one critical section: the others get it.
    HANDLE many[6];
    volatile LONG arrived = 0;
    InitializeCriticalSection(&section);
    EnterCriticalSection(&section);
    for (int i = 0; i < 6; i++)
        many[i] = start(enter, (void *)&arrived);
    while (arrived < 6)
        Sleep(1);
    Sleep(50);
    int ok = 1;
    for (int i = 0; i < 6; i += 2)
        ok &= TerminateThread(many[i], 25) && ended(many[i], 25);
    LeaveCriticalSection(&section);
    for (int i = 1; i < 6; i += 2)
        ok &= ended(many[i], 5);
    check("while it waits for a critical section", ok && entered == 3);
    check("which stays usable", TryEnterCriticalSection(&section));
    LeaveCriticalSection(&section);
    for (int i = 0; i < 6; i++)
        CloseHandle(many[i]);
}

static DWORD WINAPI call_accept(void *arg) {
    accept((SOCKET)arg, NULL, NULL);
    return 0;
}

static DWORD WINAPI call_recv(void *arg) {
    char b[16];
    recv((SOCKET)arg, b, sizeof b, 0);
    return 0;
}

static void sockets(void) {
    printf("-- a thread in a socket call\n");
    WSADATA d;
    WSAStartup(MAKEWORD(2, 2), &d);
    struct sockaddr_in a = {0};
    int len = sizeof a;
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    SOCKET l = socket(AF_INET, SOCK_STREAM, 0), c = socket(AF_INET, SOCK_STREAM, 0);
    bind(l, (struct sockaddr *)&a, sizeof a);
    listen(l, 1);
    getsockname(l, (struct sockaddr *)&a, &len);
    HANDLE t = start(call_accept, (void *)l);
    Sleep(50);
    check("ends in accept", TerminateThread(t, 31) && ended(t, 31));
    CloseHandle(t);
    connect(c, (struct sockaddr *)&a, sizeof a);
    SOCKET s = accept(l, NULL, NULL);
    check("the listener still accepts", s != INVALID_SOCKET);
    t = start(call_recv, (void *)s);
    Sleep(50);
    check("ends in recv", TerminateThread(t, 32) && ended(t, 32));
    CloseHandle(t);
    char b[4] = {0};
    send(c, "abc", 3, 0);
    check("the socket still receives", recv(s, b, 3, 0) == 3 && !memcmp(b, "abc", 3));
    closesocket(s);
    closesocket(c);
    closesocket(l);
}

// Threads that allocate, take locks and wait, while this one stops them.
static SRWLOCK shared = SRWLOCK_INIT;
static volatile LONG stress_stop;

static DWORD WINAPI churn(void *arg) {
    unsigned seed = (unsigned)(UINT_PTR)arg;
    void *kept[16] = {0};
    HANDLE event = CreateEventA(NULL, FALSE, FALSE, NULL);
    while (!stress_stop) {
        seed = seed * 1103515245 + 12345;
        void **slot = &kept[seed >> 16 & 15];
        HeapFree(GetProcessHeap(), 0, *slot);
        *slot = HeapAlloc(GetProcessHeap(), 0, seed >> 20 & 1023);
        EnterCriticalSection(&section);
        entered++;
        LeaveCriticalSection(&section);
        AcquireSRWLockExclusive(&shared);
        entered--;
        ReleaseSRWLockExclusive(&shared);
        SetEvent(event);
        WaitForSingleObject(event, INFINITE);
        if (!(seed >> 16 & 255))
            WaitForSingleObject(event, 1);
    }
    CloseHandle(event);
    for (int i = 0; i < 16; i++)
        HeapFree(GetProcessHeap(), 0, kept[i]);
    return 6;
}

static void stress(int rounds) {
    HANDLE t[4];
    int ok = 1;
    for (int i = 0; i < 4; i++)
        t[i] = start(churn, (void *)(UINT_PTR)(i + 1));
    for (int i = 0; i < rounds; i++) {
        HANDLE h = t[i & 3];
        ok &= SuspendThread(h) == 0;
        ok &= ResumeThread(h) == 1;
    }
    stress_stop = 1;
    for (int i = 0; i < 4; i++) {
        ok &= ended(t[i], 6);
        CloseHandle(t[i]);
    }
    check("stopped and resumed while they allocate", ok);
}

static DWORD WINAPI lock_heap(void *arg) {
    HeapLock(GetProcessHeap());
    *(volatile LONG *)arg = 1;
    Sleep(INFINITE);
    return 0;
}

static DWORD WINAPI lock_loader(void *arg) {
    typedef LONG(NTAPI * lock_t)(ULONG, ULONG *, ULONG_PTR *);
    ULONG_PTR cookie;
    ((lock_t)(void *)GetProcAddress(GetModuleHandleA("ntdll"), "LdrLockLoaderLock"))(0, NULL, &cookie);
    *(volatile LONG *)arg = 1;
    Sleep(INFINITE);
    return 0;
}

static DWORD WINAPI end_main(void *arg) {
    TerminateThread((HANDLE)arg, 50);
    WaitForSingleObject((HANDLE)arg, INFINITE);
    ExitThread(64);
}

// A child: the exit code tells the parent that the exit happened.
static int child(const char *how) {
    volatile LONG held = 0;
    HANDLE t, me;
    if (!strcmp(how, "main")) {
        DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &me, 0, FALSE,
                        DUPLICATE_SAME_ACCESS);
        CreateThread(NULL, 0, end_main, me, 0, NULL);
        Sleep(INFINITE);
    }
    t = CreateThread(NULL, 0, strcmp(how, "loader") ? lock_heap : lock_loader, (void *)&held, 0, NULL);
    while (!held)
        Sleep(1);
    if (!strcmp(how, "suspended")) {
        SuspendThread(t);
        ExitProcess(63);
    }
    TerminateThread(t, 0);
    WaitForSingleObject(t, INFINITE);
    if (!strcmp(how, "loader"))
        ExitProcess(LoadLibraryA("version.dll") ? 62 : 1);
    ExitProcess(61);
}

static void exits(void) {
    printf("-- exits\n");
    static const struct {
        const char *how, *what;
        DWORD code;
    } cases[] = {
        {"heap", "after a thread ended with the heap's lock (rule)", 61},
        {"loader", "after one ended with the loader's lock, and a load (rule)", 62},
        {"suspended", "while a suspended thread has the heap's lock (rule)", 63},
        {"main", "by the last thread, after the first was ended", 64},
    };
    char self[MAX_PATH], line[MAX_PATH + 32];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    for (int i = 0; i < 4; i++) {
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi;
        DWORD code = 0;
        snprintf(line, sizeof line, "\"%s\" %s", self, cases[i].how);
        if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
            check("a child starts", 0);
            return;
        }
        if (WaitForSingleObject(pi.hProcess, LIMIT) != WAIT_OBJECT_0)
            TerminateProcess(pi.hProcess, 99);
        WaitForSingleObject(pi.hProcess, LIMIT);
        GetExitCodeProcess(pi.hProcess, &code);
        if (code != cases[i].code)
            printf("  exit code %lu\n", (unsigned long)code);
        check(cases[i].what, code == cases[i].code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
}

int main(int argc, char **argv) {
    if (argc == 2)
        return child(argv[1]);
    running();
    waiting();
    counts();
    killed();
    sockets();
    printf("-- threads that allocate\n");
    stress(2000);
    exits();
    printf("done: %s\n", fails ? "FAIL" : "ok");
    return fails != 0;
}
