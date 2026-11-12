// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 13 (D271, D272, D273): a native-Windows-only fixture of handle
// inheritance. minwine has no CreateProcessW before Task 14, so it never
// runs under minwine (its case lists only the native-windows profile).
//
// The parent creates, as inheritable: a file (it writes "parent;"), an
// auto-reset event, a semaphore, a mutex it owns, a pagefile mapping (it
// writes "parent-section" at 0x200), a waitable timer and a completion port
// (made inheritable with DuplicateHandle); and one event that is not
// inheritable. It starts itself as the child with bInheritHandles and passes
// the handle values on the command line.
//
// Asserted (Microsoft Learn, "Handle Inheritance": an inherited handle has
// the same value and access and refers to the same object; the file pointer
// is the file object's): the child finds the file at the parent's position
// and its write moves the parent's position; the mapping's pages are shared
// both ways; the child's SetEvent wakes the parent; the child's wait-all on
// the semaphore and mutex completes after the parent releases both; when the
// child exits holding the mutex, the parent's wait returns WAIT_ABANDONED;
// the handle flags read HANDLE_FLAG_INHERIT in the child.
//
// Observed (printed as "observe <name> <value>", never a failure), the cells
// D271 leaves to evidence:
// - port-*: whether the inherited port value is a usable completion port in
//   the child (GetQueuedCompletionStatus with a zero timeout: 258 is
//   WAIT_TIMEOUT on a valid port; another value is the error) and its handle
//   flags;
// - timer-*: the same for the waitable timer (CancelWaitableTimer, a zero
//   wait);
// - private-*: what the value of the parent's non-inheritable event is in
//   the child.
// - D277's cells: a timer the parent set before creating the child fires in
//   the child; a packet the child posts is removed by the parent after the
//   child exited; a timer the child set fires after the child exited.
// The program prints "m9 inherit native: pass" (or "fail") and exits with the
// number of failures.

#include "k32.h"

static int failures;

static void fail(const char *what, long long detail) {
    out("FAIL ");
    out(what);
    out(" ");
    dec(detail);
    out("\n");
    failures++;
}

static void expect(const char *what, int ok, long long detail) {
    if (ok) {
        out(what);
        out(": ok\n");
    } else {
        fail(what, detail);
    }
}

static void observe(const char *what, long long v) {
    out("observe ");
    out(what);
    out(" ");
    dec(v);
    out("\n");
}

static int same_bytes(const char *a, const char *b, int n) {
    for (int i = 0; i < n; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

static void put(char *dst, const char *src, int n) {
    for (int i = 0; i < n; i++)
        dst[i] = src[i];
}

enum { H_FILE, H_EVENT, H_SEM, H_MUTEX, H_MAP, H_TIMER, H_PORT, H_PRIVATE, H_COUNT };

static DWORD position(HANDLE f) {
    return SetFilePointer(f, 0, 0, FILE_CURRENT);
}

static void child(HANDLE *h) {
    // The parent set the timer for 200 ms before it started this child.
    DWORD tw0 = WaitForSingleObject(h[H_TIMER], 5000);
    observe("timer-parent-set-fires-in-child", tw0 == WAIT_FAILED ? -(long long)GetLastError() : (long long)tw0);
    DWORD flags = 0;
    for (int i = 0; i < H_PRIVATE; i++) {
        if (i == H_TIMER || i == H_PORT)
            continue;
        BOOL got = GetHandleInformation(h[i], &flags);
        expect("child-flags", got && (flags & HANDLE_FLAG_INHERIT), got ? (long long)flags : -(long long)GetLastError());
    }
    expect("child-position", position(h[H_FILE]) == 7, position(h[H_FILE]));
    DWORD n = 0;
    expect("child-write", WriteFile(h[H_FILE], "child;", 6, &n, 0) && n == 6, GetLastError());
    char *view = (char *)MapViewOfFile(h[H_MAP], FILE_MAP_ALL_ACCESS, 0, 0, 0x1000);
    expect("child-view", view != 0, GetLastError());
    if (view) {
        expect("child-sees-parent-section", same_bytes(view + 0x200, "parent-section", 14), view[0x200]);
        put(view + 0x100, "child-section", 13);
    }
    expect("child-set", SetEvent(h[H_EVENT]), GetLastError());
    HANDLE both[2] = {h[H_SEM], h[H_MUTEX]};
    DWORD w = WaitForMultipleObjects(2, both, TRUE, 10000);
    expect("child-wait-all", w == WAIT_OBJECT_0, w);

    // The cells D271 leaves to evidence.
    BOOL got = GetHandleInformation(h[H_PORT], &flags);
    observe("port-handle-information", got ? (long long)flags : -(long long)GetLastError());
    DWORD bytes;
    ULONG_PTR key;
    OVERLAPPED *ov;
    BOOL q = GetQueuedCompletionStatus(h[H_PORT], &bytes, &key, &ov, 0);
    observe("port-dequeue-error", q ? 0 : (long long)GetLastError());
    got = GetHandleInformation(h[H_TIMER], &flags);
    observe("timer-handle-information", got ? (long long)flags : -(long long)GetLastError());
    BOOL c = CancelWaitableTimer(h[H_TIMER]);
    observe("timer-cancel-error", c ? 0 : (long long)GetLastError());
    DWORD tw = WaitForSingleObject(h[H_TIMER], 0);
    observe("timer-wait", tw == WAIT_FAILED ? -(long long)GetLastError() : (long long)tw);
    got = GetHandleInformation(h[H_PRIVATE], &flags);
    observe("private-handle-information", got ? (long long)flags : -(long long)GetLastError());

    // D277: a packet this child posts, which the parent removes after this
    // child has exited; and the timer set here, which fires after it exited.
    BOOL posted = PostQueuedCompletionStatus(h[H_PORT], 7, 0x77, (OVERLAPPED *)0x1234);
    observe("port-child-post", posted ? 1 : -(long long)GetLastError());
    LARGE_INTEGER due;
    due.QuadPart = -1000000; // 100 ms
    BOOL set = SetWaitableTimer(h[H_TIMER], &due, 0, 0, 0, FALSE);
    observe("timer-child-set", set ? 1 : -(long long)GetLastError());

    expect("child-set-again", SetEvent(h[H_EVENT]), GetLastError());
    // Exit holding the mutex: the parent's wait gets it abandoned.
    ExitProcess(failures);
}

static ULONG_PTR parse(const WCHAR **p) {
    while (**p == L' ')
        (*p)++;
    ULONG_PTR v = 0;
    while (**p >= L'0' && **p <= L'9')
        v = v * 10 + (ULONG_PTR)(*(*p)++ - L'0');
    return v;
}

static int append(WCHAR *dst, int at, ULONG_PTR v) {
    WCHAR d[24];
    int k = 0;
    do {
        d[k++] = (WCHAR)(L'0' + v % 10);
        v /= 10;
    } while (v);
    dst[at++] = L' ';
    while (k)
        dst[at++] = d[--k];
    return at;
}

void entry(void) {
    // The child: "<exe>" child <values...>
    const WCHAR *cl = GetCommandLineW();
    const WCHAR *p = cl;
    if (*p == L'"') {
        p++;
        while (*p && *p != L'"')
            p++;
        if (*p)
            p++;
    } else {
        while (*p && *p != L' ')
            p++;
    }
    while (*p == L' ')
        p++;
    if (p[0] == L'c' && p[1] == L'h' && p[2] == L'i' && p[3] == L'l' && p[4] == L'd') {
        p += 5;
        HANDLE h[H_COUNT];
        for (int i = 0; i < H_COUNT; i++)
            h[i] = (HANDLE)parse(&p);
        child(h);
    }

    SECURITY_ATTRIBUTES inherit = {sizeof inherit, 0, TRUE};
    HANDLE h[H_COUNT];
    h[H_FILE] = CreateFileW(L"inherit.txt", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &inherit,
                            CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    h[H_EVENT] = CreateEventW(&inherit, FALSE, FALSE, 0);
    h[H_SEM] = CreateSemaphoreW(&inherit, 0, 4, 0);
    h[H_MUTEX] = CreateMutexW(&inherit, TRUE, 0);
    h[H_MAP] = CreateFileMappingW(INVALID_HANDLE_VALUE, &inherit, PAGE_READWRITE, 0, 0x2000, 0);
    h[H_TIMER] = CreateWaitableTimerW(&inherit, TRUE, 0);
    if (h[H_TIMER]) {
        LARGE_INTEGER due;
        due.QuadPart = -2000000; // 200 ms, fired while the child waits
        expect("parent-set-timer", SetWaitableTimer(h[H_TIMER], &due, 0, 0, 0, FALSE), GetLastError());
    }
    HANDLE port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, 0, 0, 1);
    h[H_PORT] = 0;
    BOOL dup = port && DuplicateHandle(GetCurrentProcess(), port, GetCurrentProcess(), &h[H_PORT], 0, TRUE,
                                       DUPLICATE_SAME_ACCESS);
    observe("port-duplicated-inheritable", dup ? 1 : -(long long)GetLastError());
    h[H_PRIVATE] = CreateEventW(0, TRUE, FALSE, 0);
    for (int i = 0; i < H_COUNT; i++)
        if (h[i] == 0 || h[i] == INVALID_HANDLE_VALUE)
            fail("create", i);
    DWORD n = 0;
    expect("parent-write", WriteFile(h[H_FILE], "parent;", 7, &n, 0) && n == 7, GetLastError());
    char *view = (char *)MapViewOfFile(h[H_MAP], FILE_MAP_ALL_ACCESS, 0, 0, 0x1000);
    expect("parent-view", view != 0, GetLastError());
    if (view)
        put(view + 0x200, "parent-section", 14);

    static WCHAR cmd[512];
    int at = 0;
    WCHAR exe[260];
    DWORD len = GetModuleFileNameW(0, exe, 260);
    cmd[at++] = L'"';
    for (DWORD i = 0; i < len; i++)
        cmd[at++] = exe[i];
    cmd[at++] = L'"';
    const WCHAR *word = L" child";
    for (int i = 0; word[i]; i++)
        cmd[at++] = word[i];
    for (int i = 0; i < H_COUNT; i++)
        at = append(cmd, at, (ULONG_PTR)h[i]);
    cmd[at] = 0;
    STARTUPINFOW si;
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    si.cb = sizeof si;
    PROCESS_INFORMATION pi;
    BOOL started = CreateProcessW(exe, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi);
    expect("create-process", started, GetLastError());
    if (!started) {
        out("m9 inherit native: fail\n");
        ExitProcess(failures);
    }

    DWORD w = WaitForSingleObject(h[H_EVENT], 10000);
    expect("parent-woken-by-child", w == WAIT_OBJECT_0, w);
    expect("parent-position-moved", position(h[H_FILE]) == 13, position(h[H_FILE]));
    char buf[32];
    SetFilePointer(h[H_FILE], 0, 0, FILE_BEGIN);
    n = 0;
    BOOL r = ReadFile(h[H_FILE], buf, sizeof buf, &n, 0);
    expect("parent-reads-both", r && n == 13 && same_bytes(buf, "parent;child;", 13), n);
    if (view)
        expect("parent-sees-child-section", same_bytes(view + 0x100, "child-section", 13), view[0x100]);
    expect("release-semaphore", ReleaseSemaphore(h[H_SEM], 1, 0), GetLastError());
    expect("release-mutex", ReleaseMutex(h[H_MUTEX]), GetLastError());
    w = WaitForSingleObject(h[H_EVENT], 10000);
    expect("parent-woken-again", w == WAIT_OBJECT_0, w);
    w = WaitForSingleObject(h[H_MUTEX], 10000);
    expect("mutex-abandoned-by-child-exit", w == WAIT_ABANDONED, w);
    w = WaitForSingleObject(pi.hProcess, 10000);
    DWORD code = 0xFFFF;
    GetExitCodeProcess(pi.hProcess, &code);
    expect("child-passed", w == WAIT_OBJECT_0 && code == 0, code);
    // D277 cells: the child's packet and the child's timer, after its exit.
    DWORD bytes = 0;
    ULONG_PTR key = 0;
    OVERLAPPED *ov = 0;
    BOOL q = GetQueuedCompletionStatus(h[H_PORT], &bytes, &key, &ov, 2000);
    observe("port-child-packet-after-child-exit",
            q ? (bytes == 7 && key == 0x77 && ov == (OVERLAPPED *)0x1234) : -(long long)GetLastError());
    DWORD tw = WaitForSingleObject(h[H_TIMER], 2000);
    observe("timer-child-set-fires-after-child-exit", tw == WAIT_FAILED ? -(long long)GetLastError() : (long long)tw);
    out(failures ? "m9 inherit native: fail\n" : "m9 inherit native: pass\n");
    ExitProcess(failures);
}
