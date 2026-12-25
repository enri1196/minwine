// level: kernel32-only
// link: user32 ws2_32
// cflags: -ffreestanding -fno-builtin -D_WINSOCK_DEPRECATED_NO_WARNINGS
//
// M11 (D1203): the window-message calls of Windows Sockets 1.1, which
// BioShock imports from wsock32 by ordinal, and WSASendDisconnect: loopback
// connections whose events arrive at a message-only window.
// m11_wow64_async_sockets builds it for x86.
//
// Self-checking against Learn and native run 51756426351 (D1255). Where both
// leave the answer open the line starts with "observe"; a native run can settle
// those.

#define WIN32_LEAN_AND_MEAN
#include <stddef.h>
#include <winsock2.h>
#include <windows.h>

// memcpy and memset, in both widths.
#include "nocrt32.h"

#define WM_SOCKET (WM_USER + 1)
#define WM_HOST (WM_USER + 2)

static HANDLE out;
static int fails;
static HWND window;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

static void observe(const char *name, DWORD v) {
    char s[16];
    int i = sizeof s;

    s[--i] = 0;
    do {
        s[--i] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    put("observe ");
    put(name);
    put(" ");
    put(s + i);
    put("\r\n");
}

// Messages of ours taken from the queue and not asked for yet.
static MSG kept[32];
static int extra;

static BOOL fits(const MSG *g, UINT m, WPARAM w, int event) {
    return g->message == m && g->wParam == w && (event == 0 || WSAGETSELECTEVENT(g->lParam) == event);
}

// The lParam of the next message `m` with wParam `w` (and `event`, unless 0)
// within `ms`; -1 without one.
static LONG wait_for(UINT m, WPARAM w, int event, DWORD ms) {
    DWORD end = GetTickCount() + ms;
    MSG msg;
    int i;

    for (;;) {
        for (i = 0; i < extra; i++) {
            if (fits(&kept[i], m, w, event)) {
                LONG l = (LONG)kept[i].lParam;
                for (extra--; i < extra; i++)
                    kept[i] = kept[i + 1];
                return l;
            }
        }
        while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE)) {
            if ((msg.message == WM_SOCKET || msg.message == WM_HOST) && extra < 32)
                kept[extra++] = msg;
            else
                DispatchMessageA(&msg);
        }
        for (i = 0; i < extra && !fits(&kept[i], m, w, event); i++)
            ;
        if (i < extra)
            continue;
        if ((LONG)(end - GetTickCount()) <= 0)
            return -1;
        MsgWaitForMultipleObjects(0, NULL, FALSE, end - GetTickCount(), QS_ALLINPUT);
    }
}

static BOOL got(SOCKET s, int event) {
    return wait_for(WM_SOCKET, (WPARAM)s, event, 5000) == event;
}

// Run 51756426351 did not answer WSASendDisconnect with data by
// WSAENOPROTOOPT, and did not say what it answered.
static void disconnect_data(void) {
    SOCKET l = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP), c = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP), a;
    struct sockaddr_in at = {0};
    int n = sizeof at;
    DWORD wait = 5000;
    char b[8] = "d";
    WSABUF data = {1, b};

    at.sin_family = AF_INET;
    at.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    bind(l, (struct sockaddr *)&at, sizeof at);
    listen(l, 1);
    getsockname(l, (struct sockaddr *)&at, &n);
    check("another connection", !connect(c, (struct sockaddr *)&at, sizeof at));
    a = accept(l, NULL, NULL);
    setsockopt(a, SOL_SOCKET, SO_RCVTIMEO, (char *)&wait, sizeof wait);
    WSASetLastError(0);
    n = WSASendDisconnect(c, &data);
    observe("disconnect data, result", (DWORD)n);
    observe("its error", WSAGetLastError());
    WSASetLastError(0);
    n = send(c, "z", 1, 0);
    observe("send after disconnect data, result", (DWORD)n);
    observe("its error", WSAGetLastError());
    WSASetLastError(0);
    n = recv(a, b, sizeof b, 0);
    observe("received at the other end, result", (DWORD)n);
    observe("its error", WSAGetLastError());
    closesocket(a);
    closesocket(c);
    closesocket(l);
}

static void sockets(void) {
    SOCKET l, c, a, d;
    struct sockaddr_in at = {0};
    int n = sizeof at;
    char b[64];
    LONG r;
    u_long mode = 0;
    WSAEVENT e;

    l = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    c = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    at.sin_family = AF_INET;
    at.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    check("listen", !bind(l, (struct sockaddr *)&at, sizeof at) && !listen(l, 5));
    getsockname(l, (struct sockaddr *)&at, &n);

    check("no window: WSAEINVAL", WSAAsyncSelect(l, (HWND)(ULONG_PTR)0x7FFE, WM_SOCKET, FD_ACCEPT) == SOCKET_ERROR &&
                                      WSAGetLastError() == WSAEINVAL);
    check("not a socket: WSAENOTSOCK", WSAAsyncSelect((SOCKET)0x7FFC, window, WM_SOCKET, FD_ACCEPT) == SOCKET_ERROR &&
                                           WSAGetLastError() == WSAENOTSOCK);
    check("select the listener", !WSAAsyncSelect(l, window, WM_SOCKET, FD_ACCEPT | FD_READ | FD_WRITE | FD_CLOSE));
    check("the listener does not block", accept(l, NULL, NULL) == INVALID_SOCKET && WSAGetLastError() == WSAEWOULDBLOCK);
    check("select the client", !WSAAsyncSelect(c, window, WM_SOCKET, FD_CONNECT | FD_READ | FD_WRITE | FD_CLOSE));
    check("connect goes on", connect(c, (struct sockaddr *)&at, sizeof at) == SOCKET_ERROR && WSAGetLastError() == WSAEWOULDBLOCK);
    check("FD_CONNECT", got(c, FD_CONNECT));
    check("FD_WRITE after it", got(c, FD_WRITE));
    check("FD_ACCEPT", got(l, FD_ACCEPT));
    n = sizeof at;
    a = accept(l, (struct sockaddr *)&at, &n);
    check("accept", a != INVALID_SOCKET);
    check("the accepted socket has the selection", got(a, FD_WRITE));

    // One FD_READ until recv, and another while data is left after it.
    check("send", send(c, "hello", 5, 0) == 5);
    check("FD_READ", got(a, FD_READ));
    check("send more", send(c, "again", 5, 0) == 5);
    check("no second FD_READ before recv", wait_for(WM_SOCKET, (WPARAM)a, FD_READ, 200) == -1);
    check("recv a part", recv(a, b, 3, 0) == 3);
    check("FD_READ for the rest", got(a, FD_READ));
    check("recv the rest", recv(a, b, sizeof b, 0) == 7);
    check("no message was left over", extra == 0);

    // The window's messages end with lEvent 0; the socket stays as it is.
    check("cancel", !WSAAsyncSelect(a, window, 0, 0));
    send(c, "x", 1, 0);
    check("no message after it", wait_for(WM_SOCKET, (WPARAM)a, 0, 200) == -1);
    check("the data is there", recv(a, b, sizeof b, 0) == 1);
    check("still not blocking", recv(a, b, sizeof b, 0) == SOCKET_ERROR && WSAGetLastError() == WSAEWOULDBLOCK);

    // WSAEventSelect takes the socket over.
    e = WSACreateEvent();
    check("select again", !WSAAsyncSelect(a, window, WM_SOCKET, FD_READ | FD_CLOSE));
    check("WSAEventSelect", !WSAEventSelect(a, e, FD_READ));
    send(c, "y", 1, 0);
    check("the event is set", WSAWaitForMultipleEvents(1, &e, FALSE, 5000, FALSE) == WSA_WAIT_EVENT_0);
    check("and no message comes", wait_for(WM_SOCKET, (WPARAM)a, 0, 200) == -1);
    recv(a, b, sizeof b, 0);
    check("back to messages", !WSAAsyncSelect(a, window, WM_SOCKET, FD_READ | FD_CLOSE));

    // The graceful close, one side at a time.
    check("WSASendDisconnect", !WSASendDisconnect(c, NULL));
    n = send(c, "z", 1, 0);
    observe("send after it", n == SOCKET_ERROR ? WSAGetLastError() : 0);
    check("no send after it", n == SOCKET_ERROR && WSAGetLastError() == WSAESHUTDOWN);
    r = wait_for(WM_SOCKET, (WPARAM)a, FD_CLOSE, 5000);
    check("FD_CLOSE", r == FD_CLOSE);
    check("the other way is open", send(a, "end", 3, 0) == 3);
    check("FD_READ at the client", got(c, FD_READ) && recv(c, b, sizeof b, 0) == 3);
    check("closesocket", !closesocket(a));
    check("FD_CLOSE at the client", got(c, FD_CLOSE));
    closesocket(c);

    // Refused: the error is in the high word.
    closesocket(l);
    d = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    check("select", !WSAAsyncSelect(d, window, WM_SOCKET, FD_CONNECT));
    n = sizeof at;
    at.sin_port = htons(1);
    connect(d, (struct sockaddr *)&at, sizeof at);
    r = wait_for(WM_SOCKET, (WPARAM)d, FD_CONNECT, 5000);
    check("a refused FD_CONNECT", WSAGETSELECTERROR(r) == WSAECONNREFUSED);
    WSASetLastError(0);
    n = WSAAsyncSelect(d, NULL, 0, 0);
    observe("lEvent 0 without a window, result", (DWORD)n);
    observe("its error", WSAGetLastError());
    check("not connected: WSAENOTCONN", WSASendDisconnect(d, NULL) == SOCKET_ERROR && WSAGetLastError() == WSAENOTCONN);
    ioctlsocket(d, FIONBIO, &mode);
    closesocket(d);
    WSACloseEvent(e);
    disconnect_data();
}

static void names(void) {
    static char b[MAXGETHOSTSTRUCT + 1];
    struct hostent *h;
    HANDLE t;
    LONG r;
    DWORD need;

    // An address that is not aligned is the program's right: buf is a char *.
    h = (struct hostent *)(b + 1);
    t = WSAAsyncGetHostByName(window, WM_HOST, "localhost", b + 1, MAXGETHOSTSTRUCT);
    check("WSAAsyncGetHostByName", t != NULL);
    r = wait_for(WM_HOST, (WPARAM)t, 0, 10000);
    check("its message", r != -1 && WSAGETASYNCERROR(r) == 0);
    need = WSAGETASYNCBUFLEN(r);
    check("its hostent", h->h_addrtype == AF_INET && h->h_length == 4 && *(DWORD *)h->h_addr_list[0] == htonl(INADDR_LOOPBACK));
    check("inside the buffer", h->h_name > b && h->h_name < b + 1 + need && need <= MAXGETHOSTSTRUCT);
    // Learn: WSAEALREADY. Run 51756426351 answered otherwise.
    WSASetLastError(0);
    r = WSACancelAsyncRequest(t);
    observe("cancelled too late, result", (DWORD)r);
    observe("its error", WSAGetLastError());

    t = WSAAsyncGetHostByName(window, WM_HOST, "localhost", b, 8);
    r = wait_for(WM_HOST, (WPARAM)t, 0, 10000);
    check("a small buffer: WSAENOBUFS and the size", WSAGETASYNCERROR(r) == WSAENOBUFS && WSAGETASYNCBUFLEN(r) == need);

    check("never given out: WSAEINVAL", WSACancelAsyncRequest((HANDLE)(ULONG_PTR)0x7FFFFFF0) == SOCKET_ERROR && WSAGetLastError() == WSAEINVAL);
    t = WSAAsyncGetHostByName(window, WM_HOST, "localhost", b, MAXGETHOSTSTRUCT);
    // The lookup may already be over: both answers are documented.
    if (WSACancelAsyncRequest(t) == 0)
        check("no message after the cancel", wait_for(WM_HOST, (WPARAM)t, 0, 200) == -1);
    else
        check("no message after the cancel", wait_for(WM_HOST, (WPARAM)t, 0, 5000) != -1);
    t = WSAAsyncGetHostByName(NULL, WM_HOST, "localhost", b, MAXGETHOSTSTRUCT);
    check("a name request without a window", t != NULL);
    t = WSAAsyncGetHostByName(window, WM_HOST, "localhost", NULL, 0);
    check("a name request without a buffer", t != NULL);
    r = wait_for(WM_HOST, (WPARAM)t, 0, 5000);
    observe("its message", r != -1);
    observe("the message's error", WSAGETASYNCERROR(r));
    t = WSAAsyncGetHostByName(window, WM_HOST, "localhost", NULL, MAXGETHOSTSTRUCT);
    observe("one that says it has room, a task", t != NULL);
    r = t ? wait_for(WM_HOST, (WPARAM)t, 0, 5000) : -1;
    observe("its message", r != -1);
    observe("the message's error", WSAGETASYNCERROR(r));
    WSASetLastError(0);
    t = WSAAsyncGetHostByName((HWND)(ULONG_PTR)0x7FFE, WM_HOST, "localhost", b, MAXGETHOSTSTRUCT);
    observe("a window that does not exist, a task", t != NULL);
    observe("its error", t ? 0 : WSAGetLastError());
}

static void ordinals(void) {
    static const struct {
        WORD n;
        const char *name;
    } of[] = {{101, "WSAAsyncSelect"}, {103, "WSAAsyncGetHostByName"}, {108, "WSACancelAsyncRequest"}};
    HMODULE w = LoadLibraryA("wsock32.dll"), w2 = GetModuleHandleA("ws2_32.dll");
    int i;

    for (i = 0; i < 3; i++) {
        FARPROC p = GetProcAddress(w, (LPCSTR)(ULONG_PTR)of[i].n);
        check(of[i].name, p && p == GetProcAddress(w, of[i].name) && p == GetProcAddress(w2, of[i].name) &&
                              p == GetProcAddress(w2, (LPCSTR)(ULONG_PTR)of[i].n));
    }
}

void entry(void) {
    WNDCLASSA wc = {0};
    WSADATA wd;

    out = GetStdHandle(STD_OUTPUT_HANDLE);
    wc.lpfnWndProc = DefWindowProcA;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = "m11as";
    RegisterClassA(&wc);
    window = CreateWindowExA(0, "m11as", "", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, wc.hInstance, NULL);
    check("window", window != NULL);
    check("before WSAStartup: WSANOTINITIALISED", WSAAsyncSelect(1, window, WM_SOCKET, 0) == SOCKET_ERROR && WSAGetLastError() == WSANOTINITIALISED);
    check("WSAStartup", !WSAStartup(MAKEWORD(1, 1), &wd));
    sockets();
    names();
    ordinals();
    WSACleanup();
    DestroyWindow(window);
    ExitProcess(fails ? 1 : 0);
}
