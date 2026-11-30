// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
//
// D580: message waits keep no processor busy, checked by the program
// itself. Each family prints "<name>: ok" or "FAIL <name> ..." and the
// program exits with the number of failures. A thread that waits for a
// message on Windows sleeps, so the program passes there too; minwine polls
// before it sleeps (D579), and these are the bounds of that poll (D424,
// D580).
//
// - steady: the main thread works 100 µs between SendMessageW calls to a
//   window another thread owns. The owner's partner is slower than any long
//   poll, so the owner must sleep between messages: the process's CPU time
//   over the exchange is at most 1.5 times its wall time, not the 2 times of
//   a thread that polls through every wait.
// - thread-idle: after 20,000 quick sends to that window, half a second in
//   which nobody sends costs the process at most 50 ms of CPU.
// - process-idle: a child sends 20,000 quick messages to a message-only
//   window of this process, then both processes idle for half a second:
//   each spends at most 50 ms of CPU (their inbox threads included, D539).

#include "bench_window.h"

#define WM_STOP (WM_APP + 1)
#define WM_IDLE_BEGIN (WM_APP + 2)
#define WM_IDLE_END (WM_APP + 3)
#define WM_CHILD_EXITED (WM_APP + 4)

#define QUICK 20000
#define STEADY 2000
#define STEADY_WORK_US 100
#define IDLE_MS 500
// 50 ms in GetProcessTimes' 100 ns units.
#define IDLE_BUDGET 500000ULL

static int failures;

static void fail(const char *what, long long detail) {
    out("FAIL ");
    out(what);
    out(" ");
    dec(detail);
    out("\n");
    failures++;
}

static void ok(const char *what) {
    out(what);
    out(": ok\n");
}

/// The process's user and kernel time, in 100 ns units.
static ULONGLONG cpu_time(void) {
    FILETIME c, e, k, u;
    if (!GetProcessTimes(GetCurrentProcess(), &c, &e, &k, &u))
        bench_fail("GetProcessTimes");
    return ((ULONGLONG)k.dwHighDateTime << 32 | k.dwLowDateTime) + ((ULONGLONG)u.dwHighDateTime << 32 | u.dwLowDateTime);
}

/// `n` sends, each answered with its wParam plus one.
static void quick_sends(HWND h, long long n) {
    for (long long i = 0; i < n; i++)
        if (SendMessageW(h, WM_APP, (WPARAM)i, 0) != (LRESULT)(i + 1))
            bench_fail("SendMessageW");
}

// ---- a window of another thread ----

static HWND owner_window;
static HANDLE owner_ready;

static LRESULT CALLBACK owner_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_STOP) {
        DestroyWindow(h);
        PostQuitMessage(0);
        return 1;
    }
    if (m == WM_APP)
        return (LRESULT)(w + 1);
    return DefWindowProcW(h, m, w, l);
}

static DWORD WINAPI owner(LPVOID arg) {
    (void)arg;
    owner_window = bench_window(L"MinwineMessageCpuOwner", owner_proc);
    SetEvent(owner_ready);
    MSG msg;
    while (GetMessageW(&msg, 0, 0, 0) > 0)
        DispatchMessageW(&msg);
    return 0;
}

static void thread_families(void) {
    owner_ready = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE t = owner_ready ? CreateThread(0, 0, owner, 0, 0, 0) : 0;
    if (!t || WaitForSingleObject(owner_ready, 30000) != WAIT_OBJECT_0)
        bench_fail("owner thread");
    // steady
    LONGLONG f = bench_frequency(), work = f * STEADY_WORK_US / 1000000;
    ULONGLONG c0 = cpu_time();
    LONGLONG s0 = bench_now();
    for (long long i = 0; i < STEADY; i++) {
        LONGLONG until = bench_now() + work;
        while (bench_now() < until) {
        }
        if (SendMessageW(owner_window, WM_APP, (WPARAM)i, 0) != (LRESULT)(i + 1))
            bench_fail("SendMessageW");
    }
    LONGLONG s1 = bench_now();
    ULONGLONG used = cpu_time() - c0;
    ULONGLONG wall = (ULONGLONG)((s1 - s0) * 10000000 / f);
    if (2 * used > 3 * wall)
        fail("steady: CPU time per 100 units of wall time", (long long)(used * 100 / wall));
    else
        ok("steady");
    // thread-idle
    quick_sends(owner_window, QUICK);
    ULONGLONG c1 = cpu_time();
    Sleep(IDLE_MS);
    used = cpu_time() - c1;
    if (used > IDLE_BUDGET)
        fail("thread-idle: CPU time while idle, ms", (long long)(used / 10000));
    else
        ok("thread-idle");
    if (SendMessageW(owner_window, WM_STOP, 0, 0) != 1 || WaitForSingleObject(t, 30000) != WAIT_OBJECT_0
        || !CloseHandle(t))
        bench_fail("owner end");
    CloseHandle(owner_ready);
}

// ---- a window of another process ----

static HWND parent_window;
static ULONGLONG parent_idle_start;
static long long parent_idle = -1, child_idle = -1;

static LRESULT CALLBACK parent_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_APP)
        return (LRESULT)(w + 1);
    if (m == WM_IDLE_BEGIN) {
        parent_idle_start = cpu_time();
        return 1;
    }
    if (m == WM_IDLE_END) {
        parent_idle = (long long)(cpu_time() - parent_idle_start);
        child_idle = (long long)w;
        return 1;
    }
    return DefWindowProcW(h, m, w, l);
}

static DWORD WINAPI watch(LPVOID process) {
    WaitForSingleObject(process, INFINITE);
    PostMessageW(parent_window, WM_CHILD_EXITED, 0, 0);
    return 0;
}

/// The child: quick sends to the parent's window, then an idle half second
/// whose CPU time goes back with the end of the parent's.
__attribute__((noreturn)) static void child(const WCHAR *operand) {
    static WCHAR cls[48];
    bench_hex_name(cls, L"MinwineMessageCpu", bench_parse_hex(operand));
    HWND h = FindWindowExW(HWND_MESSAGE, 0, cls, 0);
    if (!h)
        bench_fail("FindWindowExW");
    quick_sends(h, QUICK);
    if (SendMessageW(h, WM_IDLE_BEGIN, 0, 0) != 1)
        bench_fail("idle begin");
    ULONGLONG c = cpu_time();
    Sleep(IDLE_MS);
    ULONGLONG used = cpu_time() - c;
    if (SendMessageW(h, WM_IDLE_END, (WPARAM)used, 0) != 1)
        bench_fail("idle end");
    ExitProcess(0);
}

static void process_family(void) {
    static WCHAR cls[48];
    bench_hex_name(cls, L"MinwineMessageCpu", GetCurrentProcessId());
    parent_window = bench_window(cls, parent_proc);
    bench_child_command(L"child", 1);
    PROCESS_INFORMATION pi;
    bench_spawn(&pi);
    HANDLE watcher = CreateThread(0, 0, watch, pi.hProcess, 0, 0);
    if (!watcher)
        bench_fail("CreateThread");
    MSG msg;
    for (;;) {
        if (GetMessageW(&msg, 0, 0, 0) <= 0)
            bench_fail("GetMessageW");
        if (msg.message == WM_CHILD_EXITED)
            break;
        DispatchMessageW(&msg);
    }
    if (WaitForSingleObject(watcher, 30000) != WAIT_OBJECT_0 || !CloseHandle(watcher))
        bench_fail("watcher");
    bench_reap(&pi, 0);
    if (!DestroyWindow(parent_window))
        bench_fail("DestroyWindow");
    if (parent_idle < 0)
        fail("process-idle: no report from the child", 0);
    else if ((ULONGLONG)parent_idle > IDLE_BUDGET)
        fail("process-idle: the receiver's CPU time while idle, ms", parent_idle / 10000);
    else if ((ULONGLONG)child_idle > IDLE_BUDGET)
        fail("process-idle: the sender's CPU time while idle, ms", child_idle / 10000);
    else
        ok("process-idle");
}

void entry(void) {
    const WCHAR *rest;
    if (bench_word(bench_args(), L"child", &rest))
        child(rest);
    thread_families();
    process_family();
    ExitProcess(failures);
}
