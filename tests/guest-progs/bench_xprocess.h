// Shared by the cross-process window-message benchmarks.

#include "bench_window.h"

// Cross-process sends: the parent makes a message-only window of a class
// named after its process id and starts its own exe as "child <pid>". The
// child finds the window with FindWindowExW(HWND_MESSAGE, ...), checks its
// owner, makes one untimed send (any first-use setup), then times
// OPERATIONS sends. It sends its frequency (WM_FREQUENCY) and its ticks and
// checked count (WM_RESULT) to the window and exits 0. A thread of the
// parent waits for the child to exit and posts WM_CHILD_EXITED, which ends
// the parent's GetMessage loop. The program defines `xp_child_send`, one
// timed operation, and `xp_parent_message`, the parent's answer to it.

#define WM_FREQUENCY (WM_APP + 0x10)
#define WM_RESULT (WM_APP + 0x11)
#define WM_CHILD_EXITED (WM_APP + 0x12)

static int xp_child_send(HWND h, long long i);
static int xp_parent_message(UINT m, WPARAM w, LPARAM l, LRESULT *answer);

static HWND xp_window;
static long long xp_frequency, xp_ticks, xp_checked = -1;

static LRESULT CALLBACK xp_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    LRESULT answer = 0;
    if (m == WM_FREQUENCY) {
        xp_frequency = (long long)w;
        return 1;
    }
    if (m == WM_RESULT) {
        xp_ticks = (long long)w;
        xp_checked = (long long)l;
        return 1;
    }
    if (xp_parent_message(m, w, l, &answer))
        return answer;
    return DefWindowProcW(h, m, w, l);
}

static DWORD WINAPI xp_watch(LPVOID process) {
    WaitForSingleObject(process, INFINITE);
    PostMessageW(xp_window, WM_CHILD_EXITED, 0, 0);
    return 0;
}

__attribute__((noreturn)) static void xp_child(const WCHAR *operand, long long operations) {
    DWORD parent = bench_parse_hex(operand), owner = 0;
    static WCHAR cls[40];
    bench_hex_name(cls, L"MinwineBenchSend", parent);
    HWND h = FindWindowExW(HWND_MESSAGE, 0, cls, 0);
    if (!h)
        bench_fail("FindWindowExW");
    if (!GetWindowThreadProcessId(h, &owner) || owner != parent)
        bench_fail("GetWindowThreadProcessId");
    if (!xp_child_send(h, 0))
        bench_fail("first send");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (long long i = 1; i <= operations; i++) {
        if (!xp_child_send(h, i))
            bench_fail("send");
        checked++;
    }
    LONGLONG end = bench_now();
    if (SendMessageW(h, WM_FREQUENCY, (WPARAM)frequency, 0) != 1
        || SendMessageW(h, WM_RESULT, (WPARAM)(end - start), (LPARAM)checked) != 1)
        bench_fail("result send");
    ExitProcess(0);
}

/// The whole program: the child's role, or the parent's.
__attribute__((noreturn)) static void xp_main(const char *id, long long operations) {
    const WCHAR *rest;
    if (bench_word(bench_args(), L"child", &rest))
        xp_child(rest, operations);
    static WCHAR cls[40];
    bench_hex_name(cls, L"MinwineBenchSend", GetCurrentProcessId());
    xp_window = bench_window(cls, xp_proc);
    bench_child_command(L"child", 1);
    PROCESS_INFORMATION pi;
    bench_spawn(&pi);
    HANDLE watcher = CreateThread(0, 0, xp_watch, pi.hProcess, 0, 0);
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
    if (!DestroyWindow(xp_window))
        bench_fail("DestroyWindow");
    if (xp_frequency != bench_frequency() || xp_checked != operations || xp_ticks <= 0)
        bench_fail("child result");
    bench_report(id, operations, xp_frequency, 0, xp_ticks, xp_checked);
}
