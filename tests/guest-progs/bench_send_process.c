// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
// Common benchmark `send-message-process`: one SendMessageW from a child
// process to a message-only window of its parent, round trip: the parent's
// window procedure checks the sequence number in wParam and its answer is
// checked by the child. The child is the program's own exe; it finds the
// window by class with FindWindowExW(HWND_MESSAGE, ...) and times its own
// batch, so process start is outside the timing (bench_xprocess.h).

#include "bench_xprocess.h"

#define OPERATIONS 50000

static long long expected;

static int xp_child_send(HWND h, long long i) {
    return SendMessageW(h, WM_APP, (WPARAM)i, (LPARAM)(i ^ 0x5a5a)) == (LRESULT)(i * 3 + 1);
}

static int xp_parent_message(UINT m, WPARAM w, LPARAM l, LRESULT *answer) {
    if (m != WM_APP)
        return 0;
    if ((long long)w != expected || l != (LPARAM)(w ^ 0x5a5a))
        bench_fail("parent sequence");
    expected++;
    *answer = (LRESULT)(w * 3 + 1);
    return 1;
}

void entry(void) {
    xp_main("send-message-process", OPERATIONS);
}
