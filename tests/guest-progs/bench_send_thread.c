// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
// Common benchmark `send-message-thread`: one SendMessageW from the main
// thread to a message-only window another thread of the process owns, round
// trip. The owner waits in GetMessageW, which runs the sent messages; its
// window procedure checks the sequence number in wParam and its answer is
// checked by the sender. A last send destroys the window and ends the
// owner's loop.

#include "bench_window.h"

#define OPERATIONS 50000
#define WM_STOP (WM_APP + 1)

static HWND window;
static HANDLE ready;
static long long served;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_STOP) {
        DestroyWindow(h);
        PostQuitMessage(0);
        return 1;
    }
    if (m != WM_APP)
        return DefWindowProcW(h, m, w, l);
    if ((long long)w != served || l != (LPARAM)(w ^ 0x5a5a))
        bench_fail("owner sequence");
    served++;
    return (LRESULT)(w * 3 + 1);
}

static DWORD WINAPI owner(LPVOID arg) {
    (void)arg;
    window = bench_window(L"MinwineBenchSendThread", proc);
    SetEvent(ready);
    MSG msg;
    int r;
    while ((r = GetMessageW(&msg, 0, 0, 0)) > 0)
        DispatchMessageW(&msg);
    if (r < 0)
        bench_fail("GetMessageW");
    return 0;
}

void entry(void) {
    ready = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE t = ready ? CreateThread(0, 0, owner, 0, 0, 0) : 0;
    if (!t || WaitForSingleObject(ready, 30000) != WAIT_OBJECT_0)
        bench_fail("setup");
    LONGLONG frequency = bench_frequency();
    long long trips = 0;
    LONGLONG start = bench_now();
    for (long long i = 0; i < OPERATIONS; i++) {
        if (SendMessageW(window, WM_APP, (WPARAM)i, (LPARAM)(i ^ 0x5a5a)) != (LRESULT)(i * 3 + 1))
            bench_fail("SendMessageW");
        trips++;
    }
    LONGLONG end = bench_now();
    if (SendMessageW(window, WM_STOP, 0, 0) != 1 || WaitForSingleObject(t, 30000) != WAIT_OBJECT_0
        || !CloseHandle(t) || served != trips)
        bench_fail("owner count");
    bench_report("send-message-thread", OPERATIONS, frequency, start, end, trips);
}
