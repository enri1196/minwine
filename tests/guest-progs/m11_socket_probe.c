// level: crt
// cflags: -fms-extensions
// link: ws2_32 user32
//
// M11, D1441: what Windows answers where the documentation of ws2_32 leaves it
// open. It only observes: overlapped calls whose socket, thread, event or library
// use ends, calls behind them, and pointers that are bad, in both widths (the
// 32-bit program, m11_wow64_socket_probe.c, includes this file). Loopback only.
// It prints no address, handle, name or time. Each part runs in a process of its
// own.
#define _WIN32_WINNT 0x0A00
#define _WINSOCK_DEPRECATED_NO_WARNINGS
#include <winsock2.h>
#include <windows.h>
#include <ws2tcpip.h>
#include <stdio.h>
#include <string.h>

#include "fault_code.h"

static void *nowhere;

#define SAY(...) (printf(__VA_ARGS__), printf("\n"), fflush(stdout))

// What a call gave: its result, or its error, or the exception it raised.
#define TRY(what, good, call)                                          \
    do {                                                               \
        const char *volatile what_ = what;                             \
        volatile DWORD code_ = 0;                                      \
        volatile int ok_ = 0;                                          \
        WSASetLastError(0);                                            \
        FAULT_CODE(code_, ok_ = (call)good);                           \
        int e_ = WSAGetLastError();                                    \
        if (code_)                                                     \
            SAY("%s: exception 0x%08lX", what_, code_);                \
        else if (ok_)                                                  \
            SAY("%s: ok", what_);                                      \
        else                                                           \
            SAY("%s: error %d", what_, e_);                            \
    } while (0)

static struct sockaddr_in loopback(void) {
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    return a;
}

static SOCKET listener(struct sockaddr_in *a) {
    SOCKET l = socket(AF_INET, SOCK_STREAM, 0);
    int n = sizeof *a;
    *a = loopback();
    if (bind(l, (struct sockaddr *)a, sizeof *a) || listen(l, 64) || getsockname(l, (struct sockaddr *)a, &n))
        SAY("listener: error %d", WSAGetLastError());
    return l;
}

static SOCKET client(const struct sockaddr_in *a) {
    SOCKET c = socket(AF_INET, SOCK_STREAM, 0);
    if (connect(c, (const struct sockaddr *)a, sizeof *a))
        SAY("connect: error %d", WSAGetLastError());
    return c;
}

static void pair(SOCKET *c, SOCKET *s) {
    struct sockaddr_in a;
    SOCKET l = listener(&a);
    *c = client(&a);
    *s = accept(l, NULL, NULL);
    closesocket(l);
}

static SOCKET datagram(struct sockaddr_in *a) {
    SOCKET u = socket(AF_INET, SOCK_DGRAM, 0);
    int n = sizeof *a;
    *a = loopback();
    if (bind(u, (struct sockaddr *)a, sizeof *a) || getsockname(u, (struct sockaddr *)a, &n))
        SAY("datagram: error %d", WSAGetLastError());
    return u;
}

static void limit(SOCKET s, DWORD ms) {
    setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, (const char *)&ms, sizeof ms);
}

static void nonblocking(SOCKET s, u_long on) {
    ioctlsocket(s, FIONBIO, &on);
}

static int routines;
static DWORD routine_error, routine_bytes;

static void CALLBACK routine(DWORD error, DWORD bytes, LPWSAOVERLAPPED ov, DWORD flags) {
    (void)ov, (void)flags;
    routines++;
    routine_error = error;
    routine_bytes = bytes;
}

// A receive: 0 at once, 1 pending, 2 refused.
static int post_with(SOCKET s, char *buf, int len, WSAOVERLAPPED *ov, HANDLE event, LPWSAOVERLAPPED_COMPLETION_ROUTINE f) {
    WSABUF b = {len, buf};
    DWORD n, flags = 0;
    memset(ov, 0, sizeof *ov);
    ov->hEvent = event;
    if (!WSARecv(s, &b, 1, &n, &flags, ov, f))
        return 0;
    return WSAGetLastError() == WSA_IO_PENDING ? 1 : 2;
}

static int post(SOCKET s, char *buf, int len, WSAOVERLAPPED *ov, HANDLE event) {
    return post_with(s, buf, len, ov, event, NULL);
}

static HANDLE new_event(void) {
    return CreateEventW(NULL, TRUE, FALSE, NULL);
}

static const char *is_set(HANDLE event, DWORD ms) {
    return WaitForSingleObject(event, ms) == WAIT_OBJECT_0 ? "set" : "not set";
}

// How the call of `ov` ended.
static void ended(const char *what, SOCKET s, WSAOVERLAPPED *ov, HANDLE event) {
    const char *set = is_set(event, 1500);
    DWORD n = 0, flags = 0;
    WSASetLastError(0);
    int ok = WSAGetOverlappedResult(s, ov, &n, FALSE, &flags);
    int e = WSAGetLastError();
    SAY("%s: event %s, Internal 0x%08lX, InternalHigh %lu, WSAGetOverlappedResult %s %d, %lu bytes", what, set,
        (DWORD)ov->Internal, (DWORD)ov->InternalHigh, ok ? "ok" : "error", ok ? 0 : e, n);
}

// ---------------------------------------------------------------- the event

static void the_event(void) {
    SOCKET c, s;
    char buf[8];
    WSAOVERLAPPED ov;
    pair(&c, &s);
    int r = post(s, buf, sizeof buf, &ov, (HANDLE)(ULONG_PTR)0x7FF0);
    int e = WSAGetLastError();
    SAY("event: a receive with an invalid hEvent: %s, error %d, Internal 0x%08lX", r == 2 ? "refused" : r ? "pending" : "done",
        r ? e : 0, (DWORD)ov.Internal);
    send(c, "x", 1, 0);
    Sleep(50);
    limit(s, 300);
    TRY("event: a plain recv afterwards finds the byte", == 1, recv(s, buf, 1, 0));

    // The event closed while the call waits.
    HANDLE own = new_event(), watch;
    DuplicateHandle(GetCurrentProcess(), own, GetCurrentProcess(), &watch, 0, FALSE, DUPLICATE_SAME_ACCESS);
    post(s, buf, sizeof buf, &ov, own);
    CloseHandle(own);
    send(c, "x", 1, 0);
    SAY("event: closed while the receive waits, its duplicate is %s", is_set(watch, 1000));
    CloseHandle(watch);

    // Set before the call.
    HANDLE early = CreateEventW(NULL, TRUE, TRUE, NULL);
    post(s, buf, sizeof buf, &ov, early);
    SAY("event: set before the call, during it %s", is_set(early, 0));
    send(c, "x", 1, 0);
    ended("event: a receive done", s, &ov, early);

    // With a routine.
    HANDLE unused = new_event();
    routines = 0;
    post_with(s, buf, sizeof buf, &ov, unused, routine);
    send(c, "x", 1, 0);
    SleepEx(1000, TRUE);
    SAY("event: with a routine: %s, %d routines, error %lu, %lu bytes", is_set(unused, 0), routines, routine_error,
        routine_bytes);
    r = post_with(s, buf, sizeof buf, &ov, (HANDLE)(ULONG_PTR)0x7FF0, routine);
    SAY("event: an invalid one with a routine: %s, error %d", r == 2 ? "refused" : "taken", r == 2 ? WSAGetLastError() : 0);
    send(c, "x", 1, 0);
    SleepEx(1000, TRUE);
    closesocket(c);
    closesocket(s);
}

// ---------------------------------------------------------------- how calls end

static void ends(void) {
    SOCKET c, s;
    struct sockaddr_in a;
    char buf[8];
    WSAOVERLAPPED ov;
    HANDLE e = new_event();

    pair(&c, &s);
    post(s, buf, sizeof buf, &ov, e);
    int r = closesocket(s);
    SAY("end: closesocket: %d, after it the event is %s", r, is_set(e, 0));
    ended("end: of closesocket, tcp", s, &ov, e);
    closesocket(c);

    SOCKET u = datagram(&a);
    ResetEvent(e);
    post(u, buf, sizeof buf, &ov, e);
    closesocket(u);
    ended("end: of closesocket, udp", u, &ov, e);

    pair(&c, &s);
    routines = 0;
    post_with(s, buf, sizeof buf, &ov, NULL, routine);
    closesocket(s);
    SleepEx(1000, TRUE);
    SAY("end: of closesocket, with a routine: %d routines, error %lu, %lu bytes, Internal 0x%08lX", routines,
        routine_error, routine_bytes, (DWORD)ov.Internal);
    closesocket(c);

    pair(&c, &s);
    ResetEvent(e);
    post(s, buf, sizeof buf, &ov, e);
    SAY("end: shutdown(SD_RECEIVE): %d", shutdown(s, SD_RECEIVE));
    ended("end: of shutdown(SD_RECEIVE)", s, &ov, e);
    closesocket(s);
    ended("end: and closesocket", s, &ov, e);
    closesocket(c);

    pair(&c, &s);
    ResetEvent(e);
    post(s, buf, sizeof buf, &ov, e);
    closesocket(c);
    ended("end: of the peer's closesocket", s, &ov, e);
    closesocket(s);

    pair(&c, &s);
    struct linger hard = {1, 0};
    setsockopt(c, SOL_SOCKET, SO_LINGER, (const char *)&hard, sizeof hard);
    ResetEvent(e);
    post(s, buf, sizeof buf, &ov, e);
    closesocket(c);
    ended("end: of the peer's reset", s, &ov, e);
    closesocket(s);

    pair(&c, &s);
    ResetEvent(e);
    post(s, buf, sizeof buf, &ov, e);
    TRY("end: CancelIoEx", != 0, CancelIoEx((HANDLE)s, (LPOVERLAPPED)&ov));
    ended("end: of CancelIoEx", s, &ov, e);
    ResetEvent(e);
    post(s, buf, sizeof buf, &ov, e);
    TRY("end: CancelIo", != 0, CancelIo((HANDLE)s));
    ended("end: of CancelIo", s, &ov, e);
    closesocket(s);
    closesocket(c);

    pair(&c, &s);
    ResetEvent(e);
    post(s, buf, sizeof buf, &ov, e);
    CloseHandle((HANDLE)s);
    ended("end: of CloseHandle", s, &ov, e);
    closesocket(c);
}

// ---------------------------------------------------------------- threads

#define BIG (6u << 20)
static char big[BIG];

static struct {
    SOCKET s;
    WSAOVERLAPPED receive, send;
    HANDLE received, sent;
    char buf[8];
    int sends;
} left;

static DWORD WINAPI leaves(void *p) {
    (void)p;
    int r = post(left.s, left.buf, sizeof left.buf, &left.receive, left.received);
    if (left.sends) {
        WSABUF b = {BIG, big};
        DWORD n;
        memset(&left.send, 0, sizeof left.send);
        left.send.hEvent = left.sent;
        WSASend(left.s, &b, 1, &n, 0, &left.send, NULL);
        Sleep(100);
    }
    return r;
}

static DWORD drain(SOCKET s, DWORD ms) {
    static char in[65536];
    DWORD got = 0;
    limit(s, ms);
    for (int n; (n = recv(s, in, sizeof in, 0)) > 0;)
        got += n;
    return got;
}

static const char *part_of(DWORD got) {
    return got == BIG ? "all" : got ? "a part" : "nothing";
}

static void thread_end(void) {
    left.received = new_event();
    left.sent = new_event();
    for (left.sends = 0; left.sends < 2; left.sends++) {
        SOCKET c;
        pair(&c, &left.s);
        ResetEvent(left.received);
        HANDLE t = CreateThread(NULL, 0, leaves, NULL, 0, NULL);
        WaitForSingleObject(t, INFINITE);
        CloseHandle(t);
        ended("thread: its receive", left.s, &left.receive, left.received);
        if (left.sends) {
            SAY("thread: its send that waits: event %s", is_set(left.sent, 500));
            SAY("thread: the peer gets %s of it", part_of(drain(c, 1000)));
            ended("thread: its send", left.s, &left.send, left.sent);
        }
        closesocket(c);
        closesocket(left.s);
    }
}

// ---------------------------------------------------------------- behind a call

static void behind(void) {
    SOCKET c, s;
    char first[4], second[4];
    WSAOVERLAPPED ov, later;
    HANDLE e = new_event(), f = new_event();

    pair(&c, &s);
    post(s, first, 4, &ov, e);
    nonblocking(s, 1);
    TRY("behind: a non-blocking recv", > 0, recv(s, second, 4, 0));
    send(c, "11112222", 8, 0);
    WaitForSingleObject(e, 1000);
    Sleep(50);
    TRY("behind: it again after the receive", == 4, recv(s, second, 4, 0));
    SAY("behind: first %.4s, second %.4s", first, second);
    nonblocking(s, 0);

    ResetEvent(e);
    post(s, first, 4, &ov, e);
    limit(s, 200);
    TRY("behind: a recv with a time limit", > 0, recv(s, second, 4, 0));
    send(c, "1111", 4, 0);
    ended("behind: the receive before it", s, &ov, e);
    limit(s, 0);

    ResetEvent(e);
    post(s, first, 4, &ov, e);
    TRY("behind: recv(MSG_OOB)", > 0, recv(s, second, 4, MSG_OOB));
    nonblocking(s, 1);
    send(c, "33334444", 8, 0);
    Sleep(50);
    memset(second, 0, 4);
    TRY("behind: recv(MSG_PEEK) after data", == 4, recv(s, second, 4, MSG_PEEK));
    SAY("behind: it saw %.4s", second);
    recv(s, second, 4, 0);
    nonblocking(s, 0);

    // A receive for what is there already, behind nothing.
    send(c, "5", 1, 0);
    Sleep(50);
    ResetEvent(e);
    int r = post(s, first, 4, &ov, e);
    SAY("behind: a receive with data there: %s, event %s", r ? "pending" : "done at once", is_set(e, 0));

    // A receive of nothing.
    ResetEvent(e);
    r = post(s, first, 0, &ov, e);
    SAY("behind: a receive of 0 bytes without data: %s", r == 1 ? "pending" : r ? "refused" : "done at once");
    post(s, second, 4, &later, f);
    send(c, "6666", 4, 0);
    ended("behind: the receive of 0 bytes", s, &ov, e);
    ended("behind: the one behind it", s, &later, f);
    closesocket(c);
    closesocket(s);

    // Sends.
    pair(&c, &s);
    WSABUF b = {BIG, big};
    DWORD n;
    memset(&ov, 0, sizeof ov);
    ResetEvent(e);
    ov.hEvent = e;
    r = WSASend(c, &b, 1, &n, 0, &ov, NULL);
    SAY("behind: a send of 6 MiB: %s", !r ? "done at once" : WSAGetLastError() == WSA_IO_PENDING ? "pending" : "refused");
    nonblocking(c, 1);
    TRY("behind: a non-blocking send", > 0, send(c, "x", 1, 0));
    fd_set w;
    FD_ZERO(&w);
    FD_SET(c, &w);
    struct timeval now = {0, 0};
    SAY("behind: select says writable: %d", select(0, NULL, &w, NULL, &now));
    DWORD got = drain(s, 1000);
    SAY("behind: the peer gets 6 MiB and %ld", (long)got - (long)BIG);
    ended("behind: the send of 6 MiB", c, &ov, e);
    closesocket(c);
    closesocket(s);

    // closesocket with a send pending.
    pair(&c, &s);
    memset(&ov, 0, sizeof ov);
    ResetEvent(e);
    ov.hEvent = e;
    WSASend(c, &b, 1, &n, 0, &ov, NULL);
    closesocket(c);
    SAY("behind: a send at closesocket: event %s", is_set(e, 200));
    SAY("behind: the peer gets %s of it", part_of(drain(s, 1000)));
    ended("behind: the send of a closed socket", c, &ov, e);
    closesocket(s);
}

// ---------------------------------------------------------------- bad pointers

static int CALLBACK faults(LPWSABUF caller, LPWSABUF data, LPQOS s, LPQOS g, LPWSABUF callee, LPWSABUF answer,
                           GROUP *group, DWORD_PTR given) {
    (void)caller, (void)data, (void)s, (void)g, (void)callee, (void)answer, (void)group;
    if (given)
        *(volatile int *)given = 1;
    return CF_ACCEPT;
}

static void bad(void) {
    SOCKET c, s;
    struct sockaddr_in a;
    char buf[16];
    DWORD n, flags = 0;
    pair(&c, &s);

    send(c, "12345678", 8, 0);
    Sleep(50);
    TRY("bad: recv into nowhere", > 0, recv(s, nowhere, 4, 0));
    limit(s, 300);
    memset(buf, 0, sizeof buf);
    TRY("bad: a recv after it", > 0, recv(s, buf, 8, 0));
    SAY("bad: it got %s", buf);
    TRY("bad: send from nowhere", > 0, send(c, nowhere, 4, 0));

    HANDLE e = new_event();
    WSAOVERLAPPED ov;
    volatile int r = 3;
    volatile DWORD code = 0;
    FAULT_CODE(code, r = post(s, nowhere, 4, &ov, e));
    int error = WSAGetLastError();
    SAY("bad: a receive into nowhere: %s, error %d, exception 0x%08lX", r == 3 ? "left" : r == 2 ? "refused" : r ? "pending" : "done",
        r == 1 || r == 2 ? error : 0, code);
    if (r == 1) {
        send(c, "1234", 4, 0);
        ended("bad: that receive", s, &ov, e);
    }
    char *page = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    ResetEvent(e);
    post(s, page, 4, &ov, e);
    DWORD was;
    SAY("bad: VirtualProtect of a waiting receive's buffer: %d", VirtualProtect(page, 4096, PAGE_NOACCESS, &was) != 0);
    send(c, "abcd", 4, 0);
    ended("bad: a receive whose buffer cannot be written any more", s, &ov, e);
    memset(buf, 0, sizeof buf);
    TRY("bad: a recv after that one", > 0, recv(s, buf, 8, 0));
    SAY("bad: it got %s", buf);

    WSABUF b = {4, buf};
    TRY("bad: WSARecv with a bad overlapped block", == 0, WSARecv(s, &b, 1, &n, &flags, nowhere, NULL));
    TRY("bad: WSARecv with bad buffers", == 0, WSARecv(s, nowhere, 1, &n, &flags, NULL, NULL));
    send(c, "wxyz", 4, 0);
    Sleep(50);
    TRY("bad: WSARecv with a bad count", == 0, WSARecv(s, &b, 1, nowhere, &flags, NULL, NULL));
    memset(buf, 0, sizeof buf);
    TRY("bad: a recv after the bad count", > 0, recv(s, buf, 8, 0));
    SAY("bad: it got %s", buf);
    closesocket(c);
    closesocket(s);

    // As m11_socket_edges' S-condition does, once.
    SOCKET l = listener(&a);
    c = client(&a);
    TRY("condition: an exception in it", != INVALID_SOCKET, WSAAccept(l, NULL, NULL, faults, (DWORD_PTR)nowhere));
    nonblocking(l, 1);
    TRY("condition: WSAAccept again", != INVALID_SOCKET, (s = WSAAccept(l, NULL, NULL, faults, 0)));
}

static void bad_address(void) {
    struct sockaddr_in a, from;
    char buf[16];
    DWORD n, flags;
    int len;
    WSABUF b = {4, buf};
    SOCKET u = datagram(&a);
    limit(u, 300);
    static const int LENGTHS[] = {0, 4, 15};
    for (int i = 0; i < 3; i++) {
        sendto(u, "abc", 3, 0, (struct sockaddr *)&a, sizeof a);
        len = LENGTHS[i];
        printf("fromlen %d, ", len);
        TRY("recvfrom", == 3, recvfrom(u, buf, 8, 0, (struct sockaddr *)&from, &len));
        printf("fromlen %d is now %d, ", LENGTHS[i], len);
        TRY("a recv after it", == 3, recv(u, buf, 8, 0));
        sendto(u, "abc", 3, 0, (struct sockaddr *)&a, sizeof a);
        len = LENGTHS[i];
        flags = 0;
        printf("fromlen %d, ", len);
        TRY("WSARecvFrom", == 0, WSARecvFrom(u, &b, 1, &n, &flags, (struct sockaddr *)&from, &len, NULL, NULL));
        TRY("a recv after it", == 3, recv(u, buf, 8, 0));
    }
    sendto(u, "abc", 3, 0, (struct sockaddr *)&a, sizeof a);
    len = sizeof from;
    TRY("fromlen: recvfrom to a bad address", == 3, recvfrom(u, buf, 8, 0, nowhere, &len));
    TRY("fromlen: a recv after it", == 3, recv(u, buf, 8, 0));

    WSAPROTOCOL_INFOW info;
    TRY("duplicate: into nowhere", == 0, WSADuplicateSocketW(u, GetCurrentProcessId(), nowhere));
    WSADuplicateSocketW(u, GetCurrentProcessId(), &info);
    SOCKET one = WSASocketW(-1, -1, -1, &info, 0, 0);
    SAY("duplicate: the first socket: %s", one != INVALID_SOCKET ? "ok" : "none");
    TRY("duplicate: the second", != INVALID_SOCKET, WSASocketW(-1, -1, -1, &info, 0, 0));
    if (one != INVALID_SOCKET)
        closesocket(one);
    TRY("duplicate: the second once the first is closed", != INVALID_SOCKET, WSASocketW(-1, -1, -1, &info, 0, 0));
    closesocket(u);

    SOCKET l = listener(&a), c, s;
    for (int ws = 0; ws < 2; ws++) {
        for (int small = 0; small < 2; small++) {
            c = client(&a);
            len = small ? 4 : sizeof from;
            struct sockaddr *to = small ? (struct sockaddr *)&from : nowhere;
            nonblocking(l, 0);
            printf("%s, ", ws ? "WSAAccept" : "accept");
            if (ws)
                TRY(small ? "with room for 4 bytes" : "to a bad address", != INVALID_SOCKET, WSAAccept(l, to, &len, NULL, 0));
            else
                TRY(small ? "with room for 4 bytes" : "to a bad address", != INVALID_SOCKET, accept(l, to, &len));
            nonblocking(l, 1);
            s = INVALID_SOCKET;
            TRY("accept: again", != INVALID_SOCKET, (s = accept(l, NULL, NULL)));
            if (s != INVALID_SOCKET)
                closesocket(s);
            closesocket(c);
        }
    }
    closesocket(l);
}

// ---------------------------------------------------------------- events and names

static void records(void) {
    SOCKET c, s;
    WSANETWORKEVENTS n = {0};
    pair(&c, &s);
    WSAEVENT e = WSACreateEvent();
    WSAEventSelect(s, e, FD_READ);
    send(c, "x", 1, 0);
    WaitForSingleObject(e, 1000);
    TRY("records: WSAEnumNetworkEvents into nowhere", == 0, WSAEnumNetworkEvents(s, e, nowhere));
    SAY("records: the event is %s", is_set(e, 0));
    WSAEnumNetworkEvents(s, NULL, &n);
    SAY("records: the next one says 0x%lX", n.lNetworkEvents);

    TRY("records: WSAEventSelect with an invalid event", == 0, WSAEventSelect(s, (HANDLE)(ULONG_PTR)0x7FF0, FD_READ));
    ResetEvent(e);
    char buf[4];
    recv(s, buf, 1, 0);
    send(c, "x", 1, 0);
    SAY("records: the event of the selection before it is %s", is_set(e, 500));
    closesocket(c);
    closesocket(s);

    // hostname is SVCID_HOSTNAME.
    static GUID hostname = {0x0002A800, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
    static _Alignas(16) char out[2048];
    WSAQUERYSETW q = {0};
    q.dwSize = sizeof q;
    q.lpServiceClassId = &hostname;
    q.dwNameSpace = NS_DNS;
    HANDLE h = NULL;
    TRY("records: WSALookupServiceBegin to nowhere", == 0, WSALookupServiceBeginW(&q, LUP_RETURN_NAME, nowhere));
    TRY("records: WSALookupServiceBegin", == 0, WSALookupServiceBeginW(&q, LUP_RETURN_NAME, &h));
    DWORD len = sizeof out;
    TRY("records: WSALookupServiceNext into nowhere", == 0, WSALookupServiceNextW(h, 0, &len, nowhere));
    len = sizeof out;
    TRY("records: WSALookupServiceNext again", == 0, WSALookupServiceNextW(h, 0, &len, (WSAQUERYSETW *)out));
    WSALookupServiceEnd(h);
}

static void lookup(void) {
    static OVERLAPPED ov;
    static ADDRINFOEXW *r;
    ov.hEvent = new_event();
    volatile int answer = 0;
    volatile DWORD code = 0;
    FAULT_CODE(code, answer = GetAddrInfoExW(L"127.0.0.1", NULL, NS_DNS, NULL, NULL, &r, NULL, &ov, NULL, nowhere));
    SAY("lookup: GetAddrInfoExW with a bad lpHandle: exception 0x%08lX, answer %d", code, answer);
    SAY("lookup: its event is %s", is_set(ov.hEvent, 1000));
}

// ---------------------------------------------------------------- options

static void one_option(const char *what, SOCKET s, int level, int name, int room) {
    BYTE v[8];
    memset(v, 0xEE, sizeof v);
    int len = room;
    WSASetLastError(0);
    int r = getsockopt(s, level, name, (char *)v, &len);
    int e = WSAGetLastError(), written = 0;
    while (written < 8 && v[written] != 0xEE)
        written++;
    SAY("option %s, room %d: %d, error %d, length %d, %d bytes written", what, room, r, e, len, written);
}

static void set_option(const char *what, SOCKET s, int level, int name, int value, int size) {
    int got = -1, len = 4;
    WSASetLastError(0);
    int r = setsockopt(s, level, name, (const char *)&value, size);
    int e = WSAGetLastError();
    getsockopt(s, level, name, (char *)&got, &len);
    SAY("option %s set to %d in %d bytes: %d, error %d, then %d", what, value, size, r, e, got);
}

static void options(void) {
    SOCKET u = socket(AF_INET, SOCK_DGRAM, 0), t = socket(AF_INET, SOCK_STREAM, 0);
    static const struct {
        const char *what;
        int stream, level, name;
    } ASKED[] = {{"SO_ no such", 0, SOL_SOCKET, 0x7777},
                 {"IP_ no such", 0, IPPROTO_IP, 77},
                 {"TCP_ no such", 1, IPPROTO_TCP, 0x777},
                 {"no such level", 0, 99, 1},
                 {"SO_REUSEADDR", 0, SOL_SOCKET, SO_REUSEADDR},
                 {"SO_TYPE", 0, SOL_SOCKET, SO_TYPE},
                 {"SO_LINGER", 1, SOL_SOCKET, SO_LINGER},
                 {"TCP_NODELAY", 1, IPPROTO_TCP, TCP_NODELAY},
                 {"TCP_NODELAY of a datagram socket", 0, IPPROTO_TCP, TCP_NODELAY},
                 {"IPV6_V6ONLY of an IPv4 socket", 0, IPPROTO_IPV6, IPV6_V6ONLY},
                 {"IP_OPTIONS", 0, IPPROTO_IP, IP_OPTIONS},
                 {"IP_HDRINCL", 0, IPPROTO_IP, IP_HDRINCL},
                 {"IP_TOS", 0, IPPROTO_IP, IP_TOS},
                 {"IP_MULTICAST_LOOP", 0, IPPROTO_IP, IP_MULTICAST_LOOP},
                 {"IP_DONTFRAGMENT", 0, IPPROTO_IP, IP_DONTFRAGMENT},
                 {"IP_ADD_MEMBERSHIP", 0, IPPROTO_IP, IP_ADD_MEMBERSHIP}};
    for (size_t i = 0; i < sizeof ASKED / sizeof *ASKED; i++)
        for (int room = -1; room <= 5; room++)
            one_option(ASKED[i].what, ASKED[i].stream ? t : u, ASKED[i].level, ASKED[i].name, room);
    one_option("of no socket", INVALID_SOCKET, SOL_SOCKET, SO_TYPE, 4);
    int len = 4, v;
    TRY("option into nowhere", == 0, getsockopt(u, SOL_SOCKET, SO_TYPE, nowhere, &len));
    SAY("option: its length %d", len);
    TRY("option into NULL", == 0, getsockopt(u, SOL_SOCKET, SO_TYPE, NULL, &len));
    SAY("option: its length %d", len);
    TRY("option with a NULL length", == 0, getsockopt(u, SOL_SOCKET, SO_TYPE, (char *)&v, NULL));
    set_option("SO_REUSEADDR", u, SOL_SOCKET, SO_REUSEADDR, 1, 1);
    set_option("SO_REUSEADDR", u, SOL_SOCKET, SO_REUSEADDR, 0x100, 4);
    set_option("SO_REUSEADDR", u, SOL_SOCKET, SO_REUSEADDR, 1, 0);
    set_option("SO_RCVTIMEO", u, SOL_SOCKET, SO_RCVTIMEO, 700, 2);
    set_option("SO_TYPE", u, SOL_SOCKET, SO_TYPE, 1, 4);
    set_option("IP_TTL", u, IPPROTO_IP, IP_TTL, 9, 1);
    set_option("IP_TTL", u, IPPROTO_IP, IP_TTL, 9, 4);
    set_option("IP_TTL", u, IPPROTO_IP, IP_TTL, 256, 4);
    set_option("IP_DONTFRAGMENT", u, IPPROTO_IP, IP_DONTFRAGMENT, 1, 4);
    set_option("IP_HDRINCL", u, IPPROTO_IP, IP_HDRINCL, 1, 4);
    set_option("TCP_NODELAY", t, IPPROTO_TCP, TCP_NODELAY, 1, 1);
}

// MSG_PARTIAL and flags that are none, in every call that takes flags.
static void flags(void) {
    static const DWORD FLAGS[] = {MSG_PARTIAL, MSG_PUSH_IMMEDIATE, MSG_PEEK, MSG_WAITALL, 0x10000, 0x400};
    struct sockaddr_in a;
    SOCKET u = datagram(&a), c, s;
    char buf[8] = "abcdefg";
    pair(&c, &s);
    limit(u, 300);
    limit(s, 300);
    for (int i = 0; i < 6; i++) {
        WSABUF b = {8, buf};
        DWORD n = 0, f = FLAGS[i];
        char what[64];
        for (int stream = 0; stream < 2; stream++) {
            SOCKET to = stream ? c : u, from = stream ? s : u;
            const char *kind = stream ? "stream" : "datagram";
            sprintf(what, "flags 0x%lX, %s: send", FLAGS[i], kind);
            TRY(what, == 8, stream ? send(to, buf, 8, f) : sendto(to, buf, 8, f, (struct sockaddr *)&a, sizeof a));
            sprintf(what, "flags 0x%lX, %s: WSASend", FLAGS[i], kind);
            TRY(what, == 0,
                stream ? WSASend(to, &b, 1, &n, f, NULL, NULL)
                       : WSASendTo(to, &b, 1, &n, f, (struct sockaddr *)&a, sizeof a, NULL, NULL));
            nonblocking(from, 1);
            char in[64];
            while (recv(from, in, sizeof in, 0) > 0)
                ;
            nonblocking(from, 0);
            for (int k = 0; k < 3; k++)
                stream ? send(to, buf, 8, 0) : sendto(to, buf, 8, 0, (struct sockaddr *)&a, sizeof a);
            Sleep(20);
            sprintf(what, "flags 0x%lX, %s: recv", FLAGS[i], kind);
            TRY(what, == 8, recv(from, buf, 8, f));
            sprintf(what, "flags 0x%lX, %s: WSARecv", FLAGS[i], kind);
            TRY(what, == 0, WSARecv(from, &b, 1, &n, &f, NULL, NULL));
            SAY("%s: %lu bytes, flags then 0x%lX", what, n, f);
            f = FLAGS[i];
            nonblocking(from, 1);
            while (recv(from, in, sizeof in, 0) > 0)
                ;
            nonblocking(from, 0);
        }
    }
}

// ---------------------------------------------------------------- the end of the use

static void cleanup(void) {
    SOCKET c, s;
    char buf[8];
    WSAOVERLAPPED ov;
    WSADATA d;
    HANDLE e = new_event();
    pair(&c, &s);
    post(s, buf, sizeof buf, &ov, e);
    DWORD before, after, flags;
    GetProcessHandleCount(GetCurrentProcess(), &before);
    SAY("cleanup: WSACleanup: %d", WSACleanup());
    GetProcessHandleCount(GetCurrentProcess(), &after);
    SAY("cleanup: %s handles than before it", after < before ? "fewer" : "no fewer");
    SAY("cleanup: the sockets' handles are %s", GetHandleInformation((HANDLE)s, &flags) ? "open" : "closed");
    SAY("cleanup: the receive's event is %s, Internal 0x%08lX", is_set(e, 500), (DWORD)ov.Internal);
    TRY("cleanup: send without WSAStartup", > 0, send(c, "x", 1, 0));
    TRY("cleanup: closesocket without WSAStartup", == 0, closesocket(c));
    TRY("cleanup: socket without WSAStartup", != INVALID_SOCKET, socket(AF_INET, SOCK_STREAM, 0));
    WSAStartup(MAKEWORD(2, 2), &d);
    pair(&c, &s);
    WSACleanup();
    WSAStartup(MAKEWORD(2, 2), &d);
    TRY("cleanup: send on a socket of the use before", > 0, send(c, "x", 1, 0));
    TRY("cleanup: closesocket of it", == 0, closesocket(c));
}

int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
    } PARTS[] = {{"event", the_event}, {"ends", ends},     {"thread", thread_end},      {"behind", behind},
                 {"bad", bad},         {"records", records}, {"lookup", lookup},        {"address", bad_address},
                 {"options", options}, {"flags", flags},          {"cleanup", cleanup}};
    nowhere = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS);
    for (size_t i = 0; i < sizeof PARTS / sizeof *PARTS; i++) {
        if (argc > 1) {
            WSADATA d;
            if (strcmp(argv[1], PARTS[i].name))
                continue;
            SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
            WSAStartup(MAKEWORD(2, 2), &d);
            PARTS[i].run();
            ExitProcess(0);
        }
        char self[MAX_PATH], line[MAX_PATH + 32];
        GetModuleFileNameA(NULL, self, MAX_PATH);
        sprintf(line, "\"%s\" %s", self, PARTS[i].name);
        STARTUPINFOA si = {.cb = sizeof si};
        PROCESS_INFORMATION pi;
        DWORD code = 0;
        if (!CreateProcessA(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi))
            continue;
        if (WaitForSingleObject(pi.hProcess, 20000) != WAIT_OBJECT_0) {
            TerminateProcess(pi.hProcess, 0xDEAD);
            WaitForSingleObject(pi.hProcess, 5000);
        }
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
        SAY("part %s: exit code 0x%lX", PARTS[i].name, code);
    }
    return 0;
}
