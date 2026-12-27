// The message-only window of the m11_b_p17_async programs and the requests'
// messages at it (D1325).
#include <winsock2.h>
#include <ws2tcpip.h>
#include "m11_b_p17.h"

#define DONE (WM_APP + 25)

static HWND box;
static char room[MAXGETHOSTSTRUCT + 8];
/// Of the last message: its error and the size it tells.
static int got_error, got_size;

/// Wait for the message of request `t`; 0 without a request or a message.
static int answered(HANDLE t) {
    ULONGLONG end = GetTickCount64() + 20000;
    got_error = got_size = -1;
    if (!t) return 0;
    for (;;) {
        MSG m;
        while (PeekMessageW(&m, box, DONE, DONE, PM_REMOVE)) {
            if (m.wParam != (WPARAM)t) continue;
            got_error = WSAGETASYNCERROR(m.lParam);
            got_size = WSAGETASYNCBUFLEN(m.lParam);
            return 1;
        }
        ULONGLONG now = GetTickCount64();
        if (now >= end) return 0;
        MsgWaitForMultipleObjects(0, NULL, FALSE, (DWORD)(end - now), QS_POSTMESSAGE);
    }
}

/// Whether the answer to `t` is the error `want`.
static int refused(HANDLE t, int want) {
    int ok = answered(t) && got_error == want;
    if (!ok) printf("  task %d, error %d, want %d\n", t != NULL, got_error, want);
    return ok;
}

/// Whether `p` lies in the last answer's part of the buffer at `b`.
static __attribute__((unused)) int inside(const void *p, const char *b) {
    return (const char *)p > b && (const char *)p < b + got_size;
}

static void open_box(void) {
    WSADATA d;
    check("startup", !WSAStartup(MAKEWORD(2, 2), &d));
    box = CreateWindowExW(0, L"Static", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
    check("window", box != NULL);
}
