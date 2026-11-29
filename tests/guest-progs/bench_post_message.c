// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
// Common benchmark `post-message`: PostMessageW to the program's own
// message-only window, then GetMessageW and DispatchMessageW to its window
// procedure, which checks the sequence number in wParam. Messages are
// posted 64 at a time and then drained, well under a queue's limit; one
// operation is one message.

#include "bench_window.h"

#define OPERATIONS 200000
#define CHUNK 64

static long long received;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m != WM_APP)
        return DefWindowProcW(h, m, w, l);
    if ((long long)w != received || l != (LPARAM)(w ^ 0x5a5a))
        bench_fail("sequence");
    received++;
    return 0;
}

void entry(void) {
    HWND h = bench_window(L"MinwineBenchPost", proc);
    LONGLONG frequency = bench_frequency();
    MSG msg;
    LONGLONG start = bench_now();
    for (long long i = 0; i < OPERATIONS; i += CHUNK) {
        for (long long j = i; j < i + CHUNK; j++)
            if (!PostMessageW(h, WM_APP, (WPARAM)j, (LPARAM)(j ^ 0x5a5a)))
                bench_fail("PostMessageW");
        while (received < i + CHUNK) {
            if (GetMessageW(&msg, 0, 0, 0) <= 0)
                bench_fail("GetMessageW");
            DispatchMessageW(&msg);
        }
    }
    LONGLONG end = bench_now();
    if (!DestroyWindow(h))
        bench_fail("DestroyWindow");
    bench_report("post-message", OPERATIONS, frequency, start, end, received);
}
