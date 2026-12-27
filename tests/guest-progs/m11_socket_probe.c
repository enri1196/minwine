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
#include <stdlib.h>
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

static void behind_receives(void) {
    SOCKET c, s;
    char first[5] = "", second[5] = "";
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
    SAY("behind: first %s, second %s", first, second);

    pair(&c, &s);
    ResetEvent(e);
    post(s, first, 4, &ov, e);
    limit(s, 200);
    TRY("behind: a recv with a time limit", > 0, recv(s, second, 4, 0));
    SAY("behind: after it the event of the receive before is %s, Internal 0x%08lX", is_set(e, 0), (DWORD)ov.Internal);

    pair(&c, &s);
    limit(s, 200);
    TRY("behind: recv(MSG_OOB) with a time limit and no data", > 0, recv(s, second, 4, MSG_OOB));
    nonblocking(s, 1);
    TRY("behind: recv(MSG_OOB), non-blocking", > 0, recv(s, second, 4, MSG_OOB));

    pair(&c, &s);
    ResetEvent(e);
    post(s, first, 4, &ov, e);
    nonblocking(s, 1);
    send(c, "33334444", 8, 0);
    Sleep(50);
    TRY("behind: recv(MSG_PEEK) after data", == 4, recv(s, second, 4, MSG_PEEK));
    SAY("behind: first %s, it saw %s", first, second);

    // For what is there already, behind nothing.
    pair(&c, &s);
    send(c, "5", 1, 0);
    Sleep(50);
    ResetEvent(e);
    int r = post(s, first, 4, &ov, e);
    SAY("behind: a receive with data there: %s, event %s", r ? "pending" : "done at once", is_set(e, 0));

    // Of nothing.
    pair(&c, &s);
    ResetEvent(e);
    r = post(s, first, 0, &ov, e);
    SAY("behind: a receive of 0 bytes without data: %s", r == 1 ? "pending" : r ? "refused" : "done at once");
    post(s, second, 4, &later, f);
    send(c, "6666", 4, 0);
    ended("behind: the receive of 0 bytes", s, &ov, e);
    ended("behind: the one behind it", s, &later, f);
}

static void behind_sends(void) {
    SOCKET c, s;
    WSAOVERLAPPED ov[4];
    HANDLE e = new_event();
    WSABUF b = {BIG, big};
    DWORD n;
    pair(&c, &s);
    memset(ov, 0, sizeof ov);
    int r = 1, posted = 0;
    for (int i = 0; i < 4; i++) {
        ov[i].hEvent = new_event();
        r = WSASend(c, &b, 1, &n, 0, &ov[i], NULL);
        posted++;
        SAY("behind: send %d of 6 MiB: %s", i, !r ? "done at once" : WSAGetLastError() == WSA_IO_PENDING ? "pending" : "refused");
    }
    nonblocking(c, 1);
    TRY("behind: a non-blocking send", > 0, send(c, "x", 1, 0));
    fd_set w;
    FD_ZERO(&w);
    FD_SET(c, &w);
    struct timeval now = {0, 0};
    SAY("behind: select says writable: %d", select(0, NULL, &w, NULL, &now));
    DWORD got = drain(s, 1000);
    SAY("behind: the peer gets them and %ld", (long)got - (long)BIG * posted);
    ended("behind: the last of them", c, &ov[3], ov[3].hEvent);

    // closesocket with a send pending.
    pair(&c, &s);
    memset(ov, 0, sizeof ov);
    ov[0].hEvent = e;
    ov[1].hEvent = new_event();
    WSASend(c, &b, 1, &n, 0, &ov[0], NULL);
    WSASend(c, &b, 1, &n, 0, &ov[1], NULL);
    closesocket(c);
    SAY("behind: two sends at closesocket: events %s, %s", is_set(e, 200), is_set(ov[1].hEvent, 200));
    got = drain(s, 1000);
    SAY("behind: the peer gets %s", got == 2 * BIG ? "both" : got >= BIG ? "the first" : part_of(got));
    ended("behind: the second send of a closed socket", c, &ov[1], ov[1].hEvent);
}

// ---------------------------------------------------------------- bad pointers

static struct {
    SOCKET s;
    char buf[16];
    DWORD n, flags;
    WSABUF b, into;
    WSAOVERLAPPED ov;
    struct sockaddr_in to;
} bad;

static int bad_call(int which) {
    SOCKET s = bad.s;
    int size = sizeof bad.to;
    switch (which) {
    case 0: return send(s, nowhere, 4, 0) == 4;
    case 1: return sendto(s, "abcd", 4, 0, nowhere, size) == 4;
    case 2: return !WSASend(s, &bad.into, 1, &bad.n, 0, NULL, NULL);
    case 3: return !WSASend(s, nowhere, 1, &bad.n, 0, NULL, NULL);
    case 4: return !WSASend(s, &bad.b, 1, nowhere, 0, NULL, NULL);
    case 5: return !WSASend(s, &bad.b, 1, NULL, 0, NULL, NULL);
    case 6: return !WSASend(s, &bad.b, 1, &bad.n, 0, nowhere, NULL);
    case 7: return !WSASend(s, &bad.into, 1, &bad.n, 0, &bad.ov, NULL);
    case 8: return recv(s, nowhere, 4, 0) == 4;
    case 9: return !WSARecv(s, &bad.into, 1, &bad.n, &bad.flags, NULL, NULL);
    case 10: return !WSARecv(s, nowhere, 1, &bad.n, &bad.flags, NULL, NULL);
    case 11: return !WSARecv(s, &bad.b, 1, nowhere, &bad.flags, NULL, NULL);
    case 12: return !WSARecv(s, &bad.b, 1, NULL, &bad.flags, NULL, NULL);
    case 13: return !WSARecv(s, &bad.b, 1, &bad.n, nowhere, NULL, NULL);
    case 14: return !WSARecv(s, &bad.b, 1, &bad.n, NULL, NULL, NULL);
    case 15: return !WSARecv(s, &bad.b, 1, &bad.n, &bad.flags, nowhere, NULL);
    case 16: return !WSARecv(s, &bad.into, 1, &bad.n, &bad.flags, &bad.ov, NULL);
    default: return !WSARecv(s, nowhere, 1, &bad.n, &bad.flags, &bad.ov, NULL);
    }
}

static const char *const BAD[] = {"send from nowhere", "sendto to a bad address", "WSASend from nowhere", "WSASend of bad buffers",
                                  "WSASend with a bad count", "WSASend with a NULL count", "WSASend with a bad overlapped block",
                                  "overlapped WSASend from nowhere", "recv into nowhere", "WSARecv into nowhere",
                                  "WSARecv of bad buffers", "WSARecv with a bad count", "WSARecv with a NULL count",
                                  "WSARecv with bad flags", "WSARecv with NULL flags", "WSARecv with a bad overlapped block",
                                  "overlapped WSARecv into nowhere", "overlapped WSARecv of bad buffers"};

static void bad_pointers(void) {
    for (int stream = 1; stream >= 0; stream--) {
        for (int i = 0; i < 18; i++) {
            SOCKET other;
            char what[96], got[16] = "";
            struct sockaddr_in a;
            if (stream) {
                pair(&other, &bad.s);
            } else {
                bad.s = other = datagram(&bad.to);
                connect(other, (struct sockaddr *)&bad.to, sizeof bad.to);
            }
            (void)a;
            limit(bad.s, 200);
            limit(other, 200);
            if (i >= 8)
                send(other, "12345678", 8, 0);
            Sleep(10);
            bad.b.len = bad.into.len = 4;
            bad.b.buf = bad.buf;
            bad.into.buf = nowhere;
            memcpy(bad.buf, "wxyz", 4);
            bad.flags = 0;
            memset(&bad.ov, 0, sizeof bad.ov);
            sprintf(what, "bad: %s, %s", stream ? "stream" : "datagram", BAD[i]);
            TRY(what, != 0, bad_call(i));
            // What there is to be received then, here or at the other end.
            WSASetLastError(0);
            int n = recv(i >= 8 ? bad.s : other, got, 8, 0);
            SAY("bad: then recv %d, error %d, %s, Internal 0x%08lX", n, n < 0 ? WSAGetLastError() : 0, got, (DWORD)bad.ov.Internal);
            closesocket(bad.s);
            if (stream)
                closesocket(other);
        }
    }
    char *page = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    SOCKET c, s;
    WSAOVERLAPPED ov;
    HANDLE e = new_event();
    DWORD was;
    pair(&c, &s);
    post(s, page, 4, &ov, e);
    SAY("bad: VirtualProtect of a waiting receive's buffer: %d", VirtualProtect(page, 4096, PAGE_NOACCESS, &was) != 0);
    send(c, "abcd", 4, 0);
    ended("bad: a receive whose buffer cannot be written any more", s, &ov, e);
}

static int CALLBACK faults(LPWSABUF caller, LPWSABUF data, LPQOS s, LPQOS g, LPWSABUF callee, LPWSABUF answer,
                           GROUP *group, DWORD_PTR given) {
    (void)caller, (void)data, (void)s, (void)g, (void)callee, (void)answer, (void)group;
    if (given)
        *(volatile int *)given = 1;
    return CF_ACCEPT;
}

static void condition(void) {
    struct sockaddr_in a;
    SOCKET l = listener(&a), c = client(&a);
    TRY("condition: an exception in it", != INVALID_SOCKET, WSAAccept(l, NULL, NULL, faults, (DWORD_PTR)nowhere));
    nonblocking(l, 1);
    TRY("condition: WSAAccept again", != INVALID_SOCKET, WSAAccept(l, NULL, NULL, faults, 0));
    char b;
    limit(c, 300);
    TRY("condition: the client's recv", > 0, recv(c, &b, 1, 0));
    c = client(&a);
    TRY("condition: WSAAccept of another client", != INVALID_SOCKET, WSAAccept(l, NULL, NULL, faults, 0));
    closesocket(c);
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

    closesocket(u);

    SOCKET l, c, s;
    for (int ws = 0; ws < 2; ws++) {
        for (int small = 0; small < 2; small++) {
            l = listener(&a);
            c = client(&a);
            len = small ? 4 : sizeof from;
            struct sockaddr *to = small ? (struct sockaddr *)&from : nowhere;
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
            closesocket(l);
        }
    }
    u = datagram(&a);
    int size = sizeof a;
    TRY("address: getsockname into nowhere", == 0, getsockname(u, nowhere, &size));
    TRY("address: getsockname with a bad length", == 0, getsockname(u, (struct sockaddr *)&a, nowhere));
    size = 4;
    TRY("address: getsockname with room for 4 bytes", == 0, getsockname(u, (struct sockaddr *)&a, &size));
    SAY("address: its length %d", size);
    TRY("address: bind to nowhere", == 0, bind(socket(AF_INET, SOCK_DGRAM, 0), nowhere, sizeof a));
    TRY("address: connect to nowhere", == 0, connect(socket(AF_INET, SOCK_STREAM, 0), nowhere, sizeof a));
}

// What WSADuplicateSocket gives, used again.
static void duplicate(void) {
    struct sockaddr_in a, name;
    int len = sizeof name;
    WSAPROTOCOL_INFOW info;
    SOCKET u = datagram(&a), made[4];
    WSADuplicateSocketW(u, GetCurrentProcessId(), &info);
    for (int i = 0; i < 4; i++) {
        if (i == 2)
            closesocket(made[0]);
        if (i == 3)
            closesocket(u);
        WSASetLastError(0);
        made[i] = WSASocketW(-1, -1, -1, &info, 0, 0);
        int e = WSAGetLastError();
        len = sizeof name;
        int works = made[i] != INVALID_SOCKET && !getsockname(made[i], (struct sockaddr *)&name, &len) && name.sin_port == a.sin_port;
        SAY("duplicate: socket %d: error %d, the source %d, the first %d, the one before %d, works %d", i, e, made[i] == u,
            i && made[i] == made[0], i && made[i] == made[i - 1], works);
    }
    for (int i = 1; i < 4; i++)
        SAY("duplicate: closesocket of socket %d: %d", i, closesocket(made[i]));
    WSASetLastError(0);
    SOCKET last = WSASocketW(-1, -1, -1, &info, 0, 0);
    int e = WSAGetLastError();
    SAY("duplicate: one more once all are closed: error %d, %d", e, last != INVALID_SOCKET);
    DWORD before, after;
    u = datagram(&a);
    GetProcessHandleCount(GetCurrentProcess(), &before);
    for (int i = 0; i < 10; i++)
        WSADuplicateSocketW(u, GetCurrentProcessId(), &info);
    GetProcessHandleCount(GetCurrentProcess(), &after);
    SAY("duplicate: 10 that nobody used: %ld handles", (long)(after - before));
}

static void duplicate_nowhere(void) {
    struct sockaddr_in a;
    SOCKET u = datagram(&a);
    TRY("duplicate: into nowhere", == 0, WSADuplicateSocketW(u, GetCurrentProcessId(), nowhere));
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
    static const struct {
        const char *what;
        int level, name;
    } ALL[] = {
#define O(level, name) {#name, level, name}
        O(SOL_SOCKET, SO_REUSEADDR), O(SOL_SOCKET, SO_EXCLUSIVEADDRUSE), O(SOL_SOCKET, SO_KEEPALIVE), O(SOL_SOCKET, SO_BROADCAST),
        O(SOL_SOCKET, SO_LINGER), O(SOL_SOCKET, SO_DONTLINGER), O(SOL_SOCKET, SO_OOBINLINE), O(SOL_SOCKET, SO_DONTROUTE),
        O(SOL_SOCKET, SO_SNDTIMEO), O(SOL_SOCKET, SO_RCVTIMEO), O(SOL_SOCKET, SO_ERROR), O(SOL_SOCKET, SO_TYPE),
        O(SOL_SOCKET, SO_ACCEPTCONN), O(SOL_SOCKET, SO_DEBUG), O(IPPROTO_TCP, TCP_NODELAY), O(IPPROTO_IP, IP_TOS),
        O(IPPROTO_IP, IP_TTL), O(IPPROTO_IP, IP_MULTICAST_TTL), O(IPPROTO_IP, IP_MULTICAST_LOOP), O(IPPROTO_IP, IP_MULTICAST_IF),
        O(IPPROTO_IP, IP_DONTFRAGMENT), O(IPPROTO_IPV6, IPV6_V6ONLY), O(IPPROTO_IPV6, IPV6_UNICAST_HOPS),
        O(IPPROTO_IPV6, IPV6_MULTICAST_HOPS), O(IPPROTO_IPV6, IPV6_MULTICAST_LOOP), O(IPPROTO_IPV6, IPV6_MULTICAST_IF),
        O(IPPROTO_IPV6, IPV6_ADD_MEMBERSHIP), O(IPPROTO_IPV6, 77)};
    SOCKET six[] = {t, u, socket(AF_INET6, SOCK_STREAM, 0), socket(AF_INET6, SOCK_DGRAM, 0)};
    static const char *const KIND[] = {"tcp", "udp", "tcp6", "udp6"};
    for (size_t i = 0; i < sizeof ALL / sizeof *ALL; i++) {
        for (int k = 0; k < 4; k++) {
            for (int room = 1; room <= 4; room += 3) {
                DWORD v = 0xEEEEEEEE;
                int len = room;
                WSASetLastError(0);
                int r = getsockopt(six[k], ALL[i].level, ALL[i].name, (char *)&v, &len);
                SAY("get %s of %s, room %d: %d, error %d, length %d, value 0x%lX", ALL[i].what, KIND[k], room, r, WSAGetLastError(),
                    len, v);
            }
            int one = 1;
            for (int size = 0; size <= 4; size += size ? 3 : 1) {
                WSASetLastError(0);
                int r = setsockopt(six[k], ALL[i].level, ALL[i].name, (char *)&one, size);
                SAY("set %s of %s, %d bytes: %d, error %d", ALL[i].what, KIND[k], size, r, WSAGetLastError());
            }
        }
    }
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

// ---------------------------------------------------------------- closed under calls

static int wsa_send(SOCKET s, WSAOVERLAPPED *ov, HANDLE event, LPWSAOVERLAPPED_COMPLETION_ROUTINE f) {
    WSABUF b = {BIG, big};
    DWORD n;
    memset(ov, 0, sizeof *ov);
    ov->hEvent = event;
    if (!WSASend(s, &b, 1, &n, 0, ov, f))
        return 0;
    return WSAGetLastError() == WSA_IO_PENDING ? 1 : 2;
}

// What the other end gets, once all is read.
static void other_end(const char *what, SOCKET s) {
    static char in[65536];
    int n, all = 0;
    limit(s, 1000);
    while ((n = recv(s, in, sizeof in, 0)) > 0)
        all += n;
    SAY("%s: %s, recv %d, error %d", what, part_of(all), n, n < 0 ? WSAGetLastError() : 0);
}

static void closing(void) {
    static WSAOVERLAPPED first, second, in;
    static char buf[8];
    SOCKET c, s;
    HANDLE e = new_event();

    // A pending send's routine, with and without the peer's data.
    pair(&c, &s);
    wsa_send(c, &first, NULL, NULL);
    routines = 0;
    int r = wsa_send(c, &second, NULL, routine);
    closesocket(c);
    SleepEx(1000, TRUE);
    SAY("closing: a send (%d) at closesocket: %d routines, error %lu, %lu bytes, Internal 0x%08lX", r, routines, routine_error,
        routine_bytes, (DWORD)second.Internal);
    other_end("closing: closesocket with a send pending", s);

    pair(&c, &s);
    wsa_send(c, &first, NULL, NULL);
    r = wsa_send(c, &second, e, NULL);
    CloseHandle((HANDLE)c);
    ended("closing: CloseHandle, a send", c, &second, e);
    other_end("closing: CloseHandle with a send pending", s);

    pair(&c, &s);
    send(c, "abc", 3, 0);
    CloseHandle((HANDLE)c);
    other_end("closing: CloseHandle with nothing pending", s);

    pair(&c, &s);
    post(c, buf, sizeof buf, &in, NULL);
    closesocket(c);
    other_end("closing: closesocket with a receive pending", s);

    pair(&c, &s);
    send(s, "unread", 6, 0);
    Sleep(50);
    closesocket(c);
    other_end("closing: closesocket with data unread", s);

    // A send that the peer's reset ends.
    pair(&c, &s);
    ResetEvent(e);
    wsa_send(c, &first, NULL, NULL);
    wsa_send(c, &second, e, NULL);
    struct linger hard = {1, 0};
    setsockopt(s, SOL_SOCKET, SO_LINGER, (const char *)&hard, sizeof hard);
    closesocket(s);
    ended("closing: a send at the peer's reset", c, &second, e);
    TRY("closing: a send after that", > 0, send(c, "x", 1, 0));
    TRY("closing: a recv after that", >= 0, recv(c, buf, 1, 0));
    closesocket(c);

    // An overlapped call on a socket that is connected no more, or never was.
    pair(&c, &s);
    shutdown(c, SD_SEND);
    r = wsa_send(c, &second, e, NULL);
    SAY("closing: WSASend after shutdown: %d, error %d, Internal 0x%08lX", r, r ? WSAGetLastError() : 0, (DWORD)second.Internal);
    SOCKET n = socket(AF_INET, SOCK_STREAM, 0);
    r = post(n, buf, 4, &in, e);
    SAY("closing: WSARecv without a connection: %d, error %d, Internal 0x%08lX", r, r ? WSAGetLastError() : 0, (DWORD)in.Internal);
}

// The last WSACleanup, as the other end of a connection sees it: a socket of
// another process.
static void cleanup_peer(int how) {
    struct sockaddr_in a;
    int len = sizeof a;
    char self[MAX_PATH], line[MAX_PATH + 64];
    SOCKET l = listener(&a);
    getsockname(l, (struct sockaddr *)&a, &len);
    GetModuleFileNameA(NULL, self, MAX_PATH);
    sprintf(line, "\"%s\" cleans %d %d", self, ntohs(a.sin_port), how);
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi))
        return;
    SOCKET s = accept(l, NULL, NULL);
    static const char *const HOW[] = {"cleanup: the peer of an idle socket", "cleanup: the peer of one with a receive pending",
                                      "cleanup: the peer of one with a send pending", "cleanup: the peer of one that sent",
                                      "cleanup: the peer of a process that ends"};
    other_end(HOW[how], s);
    WaitForSingleObject(pi.hProcess, 5000);
    closesocket(s);
    closesocket(l);
}

static void cleanup_peers(void) {
    for (int how = 0; how < 5; how++)
        cleanup_peer(how);
}

static int cleans(int port, int how) {
    static WSAOVERLAPPED first, second;
    static char buf[8];
    WSADATA d;
    HANDLE e = new_event();
    WSAStartup(MAKEWORD(2, 2), &d);
    struct sockaddr_in a = loopback();
    a.sin_port = htons((u_short)port);
    SOCKET c = client(&a);
    if (how == 1)
        post(c, buf, sizeof buf, &second, e);
    if (how == 2) {
        wsa_send(c, &first, NULL, NULL);
        wsa_send(c, &second, e, NULL);
    }
    if (how >= 3)
        send(c, "abc", 3, 0);
    if (how == 4)
        return 0;
    WSACleanup();
    if (how == 1 || how == 2)
        SAY("cleanup: its pending call: event %s, Internal 0x%08lX", is_set(e, 500), (DWORD)second.Internal);
    // Its process lives on for a while.
    Sleep(1500);
    return 0;
}

// ---------------------------------------------------------------- datagrams

static void datagrams(void) {
    struct sockaddr_in a, gone;
    static WSAOVERLAPPED ov;
    static char buf[8];
    HANDLE e = new_event();
    SOCKET u = datagram(&a), v = datagram(&gone);

    // Longer than its buffer.
    post(u, buf, 4, &ov, e);
    sendto(u, "12345678", 8, 0, (struct sockaddr *)&a, sizeof a);
    ended("datagram: one cut short, waited for", u, &ov, e);
    sendto(u, "12345678", 8, 0, (struct sockaddr *)&a, sizeof a);
    Sleep(50);
    ResetEvent(e);
    int r = post(u, buf, 4, &ov, e);
    SAY("datagram: one cut short, there already: %d, error %d, event %s, Internal 0x%08lX, InternalHigh %lu", r,
        r ? WSAGetLastError() : 0, is_set(e, 0), (DWORD)ov.Internal, (DWORD)ov.InternalHigh);
    routines = 0;
    post_with(u, buf, 4, &ov, NULL, routine);
    sendto(u, "12345678", 8, 0, (struct sockaddr *)&a, sizeof a);
    SleepEx(1000, TRUE);
    SAY("datagram: one cut short, with a routine: %d routines, error %lu, %lu bytes", routines, routine_error, routine_bytes);

    // To a port that nobody has.
    closesocket(v);
    limit(u, 500);
    sendto(u, "x", 1, 0, (struct sockaddr *)&gone, sizeof gone);
    Sleep(50);
    TRY("datagram: a recv after a send to nobody", > 0, recv(u, buf, 4, 0));
    connect(u, (struct sockaddr *)&gone, sizeof gone);
    ResetEvent(e);
    post(u, buf, 4, &ov, e);
    send(u, "x", 1, 0);
    ended("datagram: a receive that waits, connected to nobody", u, &ov, e);
    send(u, "x", 1, 0);
    Sleep(50);
    TRY("datagram: a recv, connected to nobody", > 0, recv(u, buf, 4, 0));
    TRY("datagram: a recv of 0 bytes", == 0, recv(u, buf, 0, 0));
}

// ---------------------------------------------------------------- more options

static void more_options(void) {
    SOCKET t = socket(AF_INET, SOCK_STREAM, 0), u = socket(AF_INET, SOCK_DGRAM, 0);
    static const struct {
        const char *what;
        int stream, level, name;
    } ASKED[] = {{"SO_REUSEADDR", 1, SOL_SOCKET, SO_REUSEADDR}, {"SO_TYPE", 1, SOL_SOCKET, SO_TYPE},
                 {"SO_SNDBUF", 1, SOL_SOCKET, SO_SNDBUF},       {"SO_RCVBUF", 0, SOL_SOCKET, SO_RCVBUF},
                 {"SO_ERROR", 1, SOL_SOCKET, SO_ERROR},         {"SO_RCVTIMEO", 1, SOL_SOCKET, SO_RCVTIMEO},
                 {"SO_LINGER", 1, SOL_SOCKET, SO_LINGER},       {"SO_KEEPALIVE", 1, SOL_SOCKET, SO_KEEPALIVE},
                 {"SO_CONNECT_TIME", 1, SOL_SOCKET, 0x700C},    {"SO_MAX_MSG_SIZE", 0, SOL_SOCKET, 0x2003},
                 {"SO_RCVLOWAT", 1, SOL_SOCKET, 0x1004},        {"SO_SNDLOWAT", 1, SOL_SOCKET, 0x1003},
                 {"SO_USELOOPBACK", 1, SOL_SOCKET, 0x40},       {"SO_REUSE_UNICASTPORT", 1, SOL_SOCKET, 0x3007},
                 {"TCP_NODELAY", 1, IPPROTO_TCP, TCP_NODELAY},  {"IP_TTL", 1, IPPROTO_IP, IP_TTL}};
    static const int ROOMS[] = {1, 2, 3, 4, 8, 16, 64, 300};
    static BYTE v[512];
    for (size_t i = 0; i < sizeof ASKED / sizeof *ASKED; i++) {
        for (int k = 0; k < 8; k++) {
            int len = ROOMS[k], last = 512;
            memset(v, 0xEE, sizeof v);
            WSASetLastError(0);
            int r = getsockopt(ASKED[i].stream ? t : u, ASKED[i].level, ASKED[i].name, (char *)v, &len);
            int e = WSAGetLastError();
            while (last && v[last - 1] == 0xEE)
                last--;
            SAY("more: %s, room %d: %d, error %d, length %d, %d bytes written", ASKED[i].what, ROOMS[k], r, e, len, last);
        }
    }
    // What a value of no bytes sets.
    static const struct {
        const char *what;
        int name;
    } FLAGS[] = {{"SO_REUSEADDR", SO_REUSEADDR}, {"SO_OOBINLINE", SO_OOBINLINE}, {"SO_DONTLINGER", SO_DONTLINGER}, {"SO_DEBUG", SO_DEBUG}};
    for (int i = 0; i < 4; i++) {
        int is[3] = {-1, -1, -1}, len = 4, one = 1, zero = 0;
        SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
        setsockopt(s, SOL_SOCKET, FLAGS[i].name, (char *)&one, 0);
        getsockopt(s, SOL_SOCKET, FLAGS[i].name, (char *)&is[0], &len);
        setsockopt(s, SOL_SOCKET, FLAGS[i].name, (char *)&one, 4);
        len = 4;
        getsockopt(s, SOL_SOCKET, FLAGS[i].name, (char *)&is[1], &len);
        setsockopt(s, SOL_SOCKET, FLAGS[i].name, (char *)&zero, 0);
        len = 4;
        getsockopt(s, SOL_SOCKET, FLAGS[i].name, (char *)&is[2], &len);
        SAY("more: %s of a new socket and 0 bytes of 1: %d; 4 bytes of 1: %d; 0 bytes of 0: %d", FLAGS[i].what, is[0], is[1], is[2]);
        closesocket(s);
    }
    // 1 byte of 4, and a byte whose int is not 0.
    int high = 0x100, got = -1, len = 4;
    setsockopt(t, SOL_SOCKET, SO_OOBINLINE, (char *)&high, 1);
    getsockopt(t, SOL_SOCKET, SO_OOBINLINE, (char *)&got, &len);
    SAY("more: SO_OOBINLINE set to 0x100 in 1 byte: %d", got);
    BYTE wide[8] = {0, 0, 0, 0, 1};
    len = 4;
    setsockopt(t, SOL_SOCKET, SO_OOBINLINE, (char *)wide, 8);
    getsockopt(t, SOL_SOCKET, SO_OOBINLINE, (char *)&got, &len);
    SAY("more: SO_OOBINLINE set to 0 in 8 bytes: %d", got);
    // IPv6's of an IPv4 socket.
    static const int SIX[] = {IPV6_V6ONLY, IPV6_UNICAST_HOPS, IPV6_MULTICAST_HOPS, IPV6_MULTICAST_LOOP};
    for (int i = 0; i < 4; i++) {
        int value = i == 0 || i == 3 ? 0 : 7;
        got = 0;
        len = 4;
        WSASetLastError(0);
        int r = setsockopt(u, IPPROTO_IPV6, SIX[i], (char *)&value, 4);
        int e = WSAGetLastError();
        getsockopt(u, IPPROTO_IPV6, SIX[i], (char *)&got, &len);
        SAY("more: IPV6 option %d of an IPv4 socket set to %d: %d, error %d, then %d in %d bytes", SIX[i], value, r, e, got, len);
    }
    // One after the other.
    int one = 1;
    SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
    TRY("more: SO_EXCLUSIVEADDRUSE", == 0, setsockopt(s, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, (char *)&one, 4));
    TRY("more: SO_REUSEADDR after it", == 0, setsockopt(s, SOL_SOCKET, SO_REUSEADDR, (char *)&one, 4));
    struct sockaddr_in a = loopback();
    bind(s, (struct sockaddr *)&a, sizeof a);
    TRY("more: SO_EXCLUSIVEADDRUSE after bind", == 0, setsockopt(s, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, (char *)&one, 4));
    TRY("more: SO_REUSEADDR after bind", == 0, setsockopt(u, SOL_SOCKET, SO_REUSEADDR, (char *)&one, 4));
}

// ---------------------------------------------------------------- messages

static int comes(UINT message, DWORD ms) {
    DWORD start = GetTickCount();
    MSG m;
    int n = 0;
    while (GetTickCount() - start < ms) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))
            n += m.message == message;
        MsgWaitForMultipleObjects(0, NULL, FALSE, 20, QS_ALLINPUT);
    }
    return n;
}

static void messages(void) {
    static const char *const WHAT[] = {"nothing between", "a WSAEventSelect with an invalid event", "a WSAEventSelect without events",
                                       "a WSAEventSelect with a mask that is none", "a WSAAsyncSelect of no window"};
    HWND w = CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
    SAY("messages: a window: %d", w != NULL);
    for (int i = 0; i < 5; i++) {
        SOCKET c, s;
        char buf[4];
        pair(&c, &s);
        int r = WSAAsyncSelect(s, w, WM_USER + 1, FD_READ), q = 0;
        WSASetLastError(0);
        if (i == 1)
            q = WSAEventSelect(s, (HANDLE)(ULONG_PTR)0x7FF0, FD_READ);
        if (i == 2)
            q = WSAEventSelect(s, NULL, 0);
        if (i == 3)
            q = WSAEventSelect(s, new_event(), 0x40000000);
        if (i == 4)
            q = WSAAsyncSelect(s, (HWND)(ULONG_PTR)0x7FF0, WM_USER + 1, FD_READ);
        int e = WSAGetLastError();
        send(c, "x", 1, 0);
        int n = comes(WM_USER + 1, 500);
        recv(s, buf, 1, 0);
        send(c, "y", 1, 0);
        SAY("messages: WSAAsyncSelect %d, then %s (%d, error %d): %d messages, after a recv %d", r, WHAT[i], q, e, n,
            comes(WM_USER + 1, 500));
        closesocket(c);
        closesocket(s);
    }
}

// ---------------------------------------------------------------- lookups

// The mingw headers leave it out.
WINSOCK_API_LINKAGE INT WSAAPI GetAddrInfoExOverlappedResult(LPOVERLAPPED overlapped);

static void lookups(void) {
    static const WCHAR *const NAMES[] = {L"127.0.0.1", L"localhost"};
    for (int i = 0; i < 2; i++) {
        for (int change = 0; change < 2; change++) {
            static OVERLAPPED ov;
            static ADDRINFOEXW *r;
            HANDLE own = new_event(), other = new_event();
            memset(&ov, 0, sizeof ov);
            r = NULL;
            ov.hEvent = own;
            ADDRINFOEXW hints = {0};
            hints.ai_family = AF_INET;
            int e = GetAddrInfoExW(NAMES[i], NULL, NS_DNS, NULL, &hints, &r, NULL, &ov, NULL, NULL);
            if (change)
                ov.hEvent = other;
            const char *mine = is_set(own, e == WSA_IO_PENDING ? 3000 : 0);
            SAY("lookups: %s%s: %d, own event %s, the other %s, result %d, answer %d", i ? "localhost" : "a number",
                change ? ", hEvent changed" : "", e, mine, is_set(other, 0), GetAddrInfoExOverlappedResult(&ov), r != NULL);
        }
    }
}

// ---------------------------------------------------------------- what run B7 left open

static void last(void) {
    struct sockaddr_in a;
    SOCKET c, s, gone, u = datagram(&a), v = datagram(&a);
    HANDLE e = new_event();
    char buf[16];
    pair(&c, &s);
    gone = socket(AF_INET, SOCK_DGRAM, 0);
    closesocket(gone);
    // WSAPoll and select of a socket that is none, alone and beside others.
    for (int i = 0; i < 6; i++) {
        static const char *const WITH[] = {"alone", "beside an idle one", "beside a ready one", "beside a skipped one", "twice",
                                            "beside a ready one, before it"};
        WSAPOLLFD p[2] = {{gone, POLLRDNORM, 0x55}, {gone, POLLRDNORM, 0x55}};
        if (i == 1)
            p[1].fd = s;
        if (i == 2)
            p[1].fd = s, p[1].events = POLLWRNORM;
        if (i == 3)
            p[1].fd = INVALID_SOCKET;
        if (i == 5)
            p[1] = p[0], p[0].fd = s, p[0].events = POLLWRNORM;
        WSASetLastError(0);
        int r = WSAPoll(p, i ? 2 : 1, 0);
        SAY("last: WSAPoll of a closed socket %s: %d, error %d, revents 0x%X 0x%X", WITH[i], r, WSAGetLastError(), p[0].revents,
            p[1].revents);
    }
    WSAPOLLFD none[2] = {{INVALID_SOCKET, POLLRDNORM, 0x55}, {INVALID_SOCKET, POLLRDNORM, 0x55}};
    WSASetLastError(0);
    int r = WSAPoll(none, 2, 0);
    SAY("last: WSAPoll of skipped entries only: %d, error %d, revents 0x%X", r, WSAGetLastError(), none[0].revents);

    // MSG_PARTIAL of a datagram, by every call.
    for (int connected = 0; connected < 2; connected++) {
        const char *how = connected ? "connected" : "not connected";
        if (connected)
            connect(u, (struct sockaddr *)&a, sizeof a);
        limit(v, 100);
        for (int i = 0; i < 6; i++) {
            static const char *const CALL[] = {"send", "sendto without an address", "sendto", "WSASend", "WSASendTo", "WSASendTo without an address"};
            WSABUF b = {3, "abc"};
            DWORD n = 0;
            struct sockaddr *to = (struct sockaddr *)&a;
            int ok = 0;
            WSASetLastError(0);
            switch (i) {
            case 0: ok = send(u, "abc", 3, MSG_PARTIAL) == 3; break;
            case 1: ok = sendto(u, "abc", 3, MSG_PARTIAL, NULL, 0) == 3; break;
            case 2: ok = sendto(u, "abc", 3, MSG_PARTIAL, to, sizeof a) == 3; break;
            case 3: ok = !WSASend(u, &b, 1, &n, MSG_PARTIAL, NULL, NULL); break;
            case 4: ok = !WSASendTo(u, &b, 1, &n, MSG_PARTIAL, to, sizeof a, NULL, NULL); break;
            case 5: ok = !WSASendTo(u, &b, 1, &n, MSG_PARTIAL, NULL, 0, NULL, NULL); break;
            }
            int error = WSAGetLastError(), got = 0, k;
            while ((k = recv(v, buf, sizeof buf, 0)) > 0)
                got += k;
            SAY("last: %s of a datagram with MSG_PARTIAL, %s: %s, error %d, %d bytes come", CALL[i], how, ok ? "ok" : "refused", error, got);
        }
        for (int f = 1; f <= 0x8000; f <<= 1) {
            WSASetLastError(0);
            int k = send(u, "abc", 3, f), error = WSAGetLastError();
            while (recv(v, buf, sizeof buf, 0) > 0)
                ;
            SAY("last: send of a datagram, %s, flag 0x%X: %d, error %d", how, f, k, error);
        }
    }

    // WSAEventSelect without an event.
    TRY("last: WSAEventSelect with a NULL event", == 0, WSAEventSelect(s, NULL, FD_READ));
    TRY("last: WSAEventSelect with a NULL event and no events", == 0, WSAEventSelect(s, NULL, 0));
    TRY("last: WSAEventSelect with an event and no events", == 0, WSAEventSelect(s, e, 0));
    TRY("last: WSAEventSelect with a bad event and no events", == 0, WSAEventSelect(s, (HANDLE)(ULONG_PTR)0x7FF0, 0));
    TRY("last: WSAEventSelect with a mutex", == 0, WSAEventSelect(s, CreateMutexW(NULL, 0, NULL), FD_READ));
    TRY("last: WSAEventSelect of a closed socket", == 0, WSAEventSelect(gone, e, FD_READ));

    // No room for an address, and nothing to receive.
    nonblocking(v, 1);
    struct sockaddr_in from;
    int len = 4;
    TRY("last: recvfrom, short length, nothing there", >= 0, recvfrom(v, buf, 4, 0, (struct sockaddr *)&from, &len));
    WSABUF b = {4, buf};
    DWORD n, f = 0;
    TRY("last: WSARecvFrom, short length, nothing there", == 0, WSARecvFrom(v, &b, 1, &n, &f, (struct sockaddr *)&from, &len, NULL, NULL));
    SOCKET l = listener(&a);
    nonblocking(l, 1);
    TRY("last: accept, short length, nothing there", != INVALID_SOCKET, accept(l, (struct sockaddr *)&from, &len));
    len = 4;
    TRY("last: getsockname, short length", == 0, getsockname(l, (struct sockaddr *)&from, &len));
    SAY("last: its length %d", len);

    // Names that are none, on a stream and on a datagram socket.
    static const struct {
        int level, name;
    } NAMES[] = {{SOL_SOCKET, 0x7777}, {SOL_SOCKET, 0}, {SOL_SOCKET, 0x1234}, {99, 1}, {0x1234, 1}, {IPPROTO_IP, 77}, {IPPROTO_IPV6, 99},
                 {IPPROTO_TCP, 99}, {IPPROTO_UDP, 99}, {IPPROTO_ICMP, 1}, {SOL_SOCKET, SO_ERROR}, {SOL_SOCKET, SO_ACCEPTCONN}};
    for (size_t i = 0; i < sizeof NAMES / sizeof *NAMES; i++) {
        for (int stream = 0; stream < 2; stream++) {
            SOCKET of = stream ? c : u;
            int value = 1, room = 4;
            WSASetLastError(0);
            int g = getsockopt(of, NAMES[i].level, NAMES[i].name, (char *)&value, &room), ge = g ? WSAGetLastError() : 0;
            value = 1;
            WSASetLastError(0);
            int w = setsockopt(of, NAMES[i].level, NAMES[i].name, (char *)&value, 4), we = w ? WSAGetLastError() : 0;
            SAY("last: option 0x%X 0x%X of a %s socket: get %d, length %d; set %d", NAMES[i].level, NAMES[i].name,
                stream ? "stream" : "datagram", ge, room, we);
        }
    }
}

// ------------------------------------------------------------- what m9_winsock's run left open

static SOCKET blocked_on;
static struct sockaddr_in blocked_to;
static int blocked_error, blocked_result;

static DWORD CALLBACK blocks(void *how) {
    char b[4];
    WSABUF w = {4, b};
    DWORD n, f = 0;
    fd_set r = {1, {blocked_on}};
    WSAPOLLFD p = {blocked_on, POLLRDNORM, 0};
    WSASetLastError(0);
    switch ((int)(INT_PTR)how) {
    case 0: blocked_result = recv(blocked_on, b, 4, 0); break;
    case 1: blocked_result = WSARecv(blocked_on, &w, 1, &n, &f, NULL, NULL); break;
    case 2: blocked_result = recvfrom(blocked_on, b, 4, 0, NULL, NULL); break;
    case 3: blocked_result = accept(blocked_on, NULL, NULL) == INVALID_SOCKET ? -1 : 0; break;
    case 4: blocked_result = select(0, &r, NULL, NULL, NULL); break;
    case 5: blocked_result = WSAPoll(&p, 1, -1); break;
    }
    blocked_error = WSAGetLastError();
    return 0;
}

static int CALLBACK senseless(LPWSABUF a, LPWSABUF b, LPQOS c, LPQOS d, LPWSABUF e, LPWSABUF f, GROUP *g, DWORD_PTR h) {
    (void)a, (void)b, (void)c, (void)d, (void)e, (void)f, (void)g, (void)h;
    return 77;
}

static void looked_up(const char *node, const char *service, int flags, int family, int type, int protocol) {
    ADDRINFOA h = {.ai_flags = flags, .ai_family = family, .ai_socktype = type, .ai_protocol = protocol}, *r = NULL;
    int e = getaddrinfo(node, service, &h, &r);
    printf("asks: getaddrinfo %s %s, flags 0x%X, family %d, type %d, protocol %d: %d;", node ? node : "NULL", service ? service : "NULL", flags,
           family, type, protocol, e);
    for (ADDRINFOA *i = r; i; i = i->ai_next)
        printf(" (flags 0x%X %d %d %d%s port %d)", i->ai_flags, i->ai_family, i->ai_socktype, i->ai_protocol, i->ai_canonname ? " named" : "",
               ntohs(((struct sockaddr_in *)i->ai_addr)->sin_port));
    SAY("");
    if (r)
        freeaddrinfo(r);
}

static void asks(void) {
    static const int TRIPLES[][3] = {{AF_INET, SOCK_STREAM, IPPROTO_UDP}, {AF_INET, SOCK_DGRAM, IPPROTO_TCP}, {AF_INET6, SOCK_DGRAM, IPPROTO_TCP},
                                     {AF_INET, SOCK_STREAM, 99}, {AF_INET, SOCK_DGRAM, 99}, {AF_INET, 99, 0}, {99, SOCK_STREAM, 0},
                                     {AF_INET, 0, IPPROTO_TCP}, {AF_INET, 0, 0}, {0, SOCK_STREAM, IPPROTO_TCP}, {0, SOCK_STREAM, 0}, {0, 0, 0},
                                     {AF_INET, 99, IPPROTO_TCP}, {99, 99, 99}, {AF_INET, SOCK_RDM, 0}, {AF_INET, SOCK_SEQPACKET, 0}};
    for (size_t i = 0; i < sizeof TRIPLES / sizeof *TRIPLES; i++) {
        char what[64];
        sprintf(what, "asks: socket(%d, %d, %d)", TRIPLES[i][0], TRIPLES[i][1], TRIPLES[i][2]);
        TRY(what, != INVALID_SOCKET, socket(TRIPLES[i][0], TRIPLES[i][1], TRIPLES[i][2]));
    }
    for (GROUP g = 0; g < 5; g++) {
        char what[64];
        sprintf(what, "asks: WSASocket in group %u", g);
        TRY(what, != INVALID_SOCKET, WSASocketW(AF_INET, SOCK_STREAM, 0, NULL, g, 0));
    }
    for (DWORD f = 1; f <= 0x800; f <<= 1) {
        char what[64];
        sprintf(what, "asks: WSASocket with flag 0x%lX", f);
        TRY(what, != INVALID_SOCKET, WSASocketW(AF_INET, SOCK_STREAM, 0, NULL, 0, f));
    }

    struct sockaddr_in a, ua;
    SOCKET c, s, u = datagram(&ua), gone;
    pair(&c, &s);
    gone = socket(AF_INET, SOCK_DGRAM, 0);
    closesocket(gone);
    // A time limit below zero.
    static const struct timeval LIMITS[] = {{-1, 0}, {0, -1}, {1, -900000}, {-1, 1000000}, {0, 1500000}, {-1, -1}};
    for (size_t i = 0; i < sizeof LIMITS / sizeof *LIMITS; i++) {
        fd_set r = {1, {s}};
        ULONGLONG t = GetTickCount64();
        WSASetLastError(0);
        int k = select(0, &r, NULL, NULL, &LIMITS[i]), e = WSAGetLastError();
        t = GetTickCount64() - t;
        SAY("asks: select for %ld s and %ld us: %d, error %d, %s, count %u", LIMITS[i].tv_sec, LIMITS[i].tv_usec, k, e,
            t < 50 ? "at once" : t < 700 ? "a tenth" : t < 1300 ? "a second" : "more", r.fd_count);
    }

    // What closesocket says to a call that waits.
    static const char *const CALL[] = {"recv", "WSARecv", "recvfrom of a datagram", "accept", "select", "WSAPoll"};
    for (int i = 0; i < 6; i++) {
        SOCKET other = INVALID_SOCKET;
        if (i == 2)
            blocked_on = datagram(&blocked_to);
        else if (i == 3)
            blocked_on = listener(&blocked_to);
        else
            pair(&other, &blocked_on);
        blocked_error = blocked_result = 12345;
        HANDLE t = CreateThread(NULL, 0, blocks, (void *)(INT_PTR)i, 0, NULL);
        Sleep(100);
        closesocket(blocked_on);
        DWORD w = WaitForSingleObject(t, 1500);
        SAY("asks: %s when its socket is closed: %s, result %d, error %d", CALL[i], w ? "goes on" : "ends", blocked_result, blocked_error);
        closesocket(other);
    }

    // Lookups.
    static const char *const SERVICE[] = {NULL, "80", "http", "domain", "tftp"};
    static const int KINDS[][2] = {{0, 0}, {SOCK_STREAM, 0}, {SOCK_DGRAM, 0}, {0, IPPROTO_TCP}, {0, IPPROTO_UDP}, {SOCK_STREAM, IPPROTO_TCP},
                                   {SOCK_STREAM, IPPROTO_UDP}, {SOCK_RAW, 0}, {99, 0}, {0, 99}};
    for (size_t i = 0; i < sizeof SERVICE / sizeof *SERVICE; i++)
        for (size_t k = 0; k < sizeof KINDS / sizeof *KINDS; k++)
            looked_up("127.0.0.1", SERVICE[i], 0, AF_UNSPEC, KINDS[k][0], KINDS[k][1]);
    looked_up(NULL, "80", 0, AF_UNSPEC, 0, 0);
    looked_up(NULL, "80", AI_PASSIVE, AF_UNSPEC, 0, 0);
    looked_up(NULL, "http", 0, AF_INET, 0, 0);
    looked_up("::1", "80", 0, AF_UNSPEC, SOCK_STREAM, 0);
    looked_up("localhost", "80", 0, AF_INET, 0, 0);
    looked_up("localhost", "http", 0, AF_UNSPEC, 0, 0);
    looked_up("127.0.0.1", "", 0, AF_UNSPEC, 0, 0);
    looked_up("", "80", 0, AF_INET, 0, 0);
    for (unsigned f = 1; f; f <<= 1)
        looked_up("127.0.0.1", "80", (int)f, AF_INET, SOCK_STREAM, 0);

    // The other way.
    struct sockaddr_in to = loopback();
    char host[NI_MAXHOST], service[NI_MAXSERV];
    to.sin_port = htons(80);
    for (unsigned f = 1; f; f <<= 1) {
        int e = getnameinfo((struct sockaddr *)&to, sizeof to, host, sizeof host, service, sizeof service, NI_NUMERICHOST | NI_NUMERICSERV | (int)f);
        SAY("asks: getnameinfo with flag 0x%X: %d", f, e);
    }
    for (int i = 0; i < 6; i++) {
        static const int ROOM[][2] = {{9, 32}, {10, 32}, {5, 32}, {64, 2}, {64, 3}, {1, 1}};
        memset(host, 'x', 16), memset(service, 'x', 8);
        WSASetLastError(0);
        int e = getnameinfo((struct sockaddr *)&to, sizeof to, host, ROOM[i][0], service, ROOM[i][1], NI_NUMERICHOST | NI_NUMERICSERV);
        SAY("asks: getnameinfo with room for %d and %d: %d, last error %d, first bytes 0x%02X 0x%02X", ROOM[i][0], ROOM[i][1], e, WSAGetLastError(),
            (unsigned char)host[0], (unsigned char)service[0]);
        WCHAR wide[64], wide_service[32];
        e = GetNameInfoW((struct sockaddr *)&to, sizeof to, wide, ROOM[i][0], wide_service, ROOM[i][1], NI_NUMERICHOST | NI_NUMERICSERV);
        SAY("asks: GetNameInfoW with room for %d and %d: %d", ROOM[i][0], ROOM[i][1], e);
    }
    TRY("asks: inet_ntop, short", != NULL, inet_ntop(AF_INET, &to.sin_addr, host, 9));
    TRY("asks: inet_ntop of IPv6, short", != NULL, inet_ntop(AF_INET6, &in6addr_loopback, host, 3));
    TRY("asks: inet_ntop, no room", != NULL, inet_ntop(AF_INET, &to.sin_addr, host, 0));
    TRY("asks: inet_ntop, NULL", != NULL, inet_ntop(AF_INET, &to.sin_addr, NULL, 64));
    TRY("asks: inet_ntop of another family", != NULL, inet_ntop(99, &to.sin_addr, host, 64));
    WCHAR wide[64];
    TRY("asks: InetNtopW, short", != NULL, InetNtopW(AF_INET, &to.sin_addr, wide, 9));

    // A condition function that says neither yes nor no.
    SOCKET l = listener(&a), d = client(&a);
    TRY("asks: WSAAccept with a senseless verdict", != INVALID_SOCKET, WSAAccept(l, NULL, NULL, senseless, 0));
    nonblocking(l, 1);
    TRY("asks: accept after it", != INVALID_SOCKET, accept(l, NULL, NULL));
    limit(d, 500);
    TRY("asks: recv of its peer", > 0, recv(d, host, 4, 0));

    // Commands that there are not.
    static const DWORD COMMANDS[] = {0x12345, 0, 0x8004667D, 0x4004747F, 0x4004667E};
    for (size_t i = 0; i < sizeof COMMANDS / sizeof *COMMANDS; i++) {
        char what[64];
        u_long on = 0;
        DWORD n = 0;
        sprintf(what, "asks: ioctlsocket 0x%lX", COMMANDS[i]);
        TRY(what, == 0, ioctlsocket(s, (long)COMMANDS[i], &on));
        TRY("asks: of a closed socket", == 0, ioctlsocket(gone, (long)COMMANDS[i], &on));
        TRY("asks: without an argument", == 0, ioctlsocket(s, (long)COMMANDS[i], NULL));
        TRY("asks: by WSAIoctl", == 0, WSAIoctl(s, COMMANDS[i], &on, 4, &on, 4, &n, NULL, NULL));
        TRY("asks: by WSAIoctl of a closed socket", == 0, WSAIoctl(gone, COMMANDS[i], &on, 4, &on, 4, &n, NULL, NULL));
    }
    WSAOVERLAPPED ov = {.hEvent = new_event()};
    u_long there = 77;
    DWORD n = 77;
    TRY("asks: WSAIoctl FIONREAD, overlapped", == 0, WSAIoctl(s, FIONREAD, NULL, 0, &there, 4, &n, &ov, NULL));
    SAY("asks: its answer %lu, length %lu, event %s, Internal 0x%lX", there, n, WaitForSingleObject(ov.hEvent, 0) ? "not set" : "set",
        (unsigned long)ov.Internal);

    // Data comes again before the first is received.
    HANDLE e = new_event();
    WSANETWORKEVENTS got;
    WSAEventSelect(s, e, FD_READ | FD_CLOSE);
    for (int i = 0; i < 4; i++) {
        send(c, "ab", 2, 0);
        DWORD w = WaitForSingleObject(e, 500);
        WSAEnumNetworkEvents(s, e, &got);
        SAY("asks: send %d: event %s, events 0x%lX", i, w ? "not set" : "set", got.lNetworkEvents);
        if (i == 2)
            SAY("asks: recv %d", recv(s, host, 1, 0));
    }

    // Data of a connection's begin and end, and a quality of service.
    WSABUF data = {3, "abc"};
    QOS q;
    memset(&q, 0, sizeof q);
    for (int i = 0; i < 3; i++) {
        l = listener(&a);
        SOCKET x = socket(AF_INET, SOCK_STREAM, 0);
        TRY(i == 0 ? "asks: WSAConnect with data" : i == 1 ? "asks: WSAConnect with a QOS" : "asks: WSAConnect with room for data", == 0,
            WSAConnect(x, (struct sockaddr *)&a, sizeof a, i == 0 ? &data : NULL, i == 2 ? &data : NULL, i == 1 ? &q : NULL, NULL));
        SAY("asks: its length %lu", data.len);
        data.len = 3;
        TRY("asks: WSARecvDisconnect with room for data", == 0, WSARecvDisconnect(x, &data));
        SAY("asks: its length %lu", data.len);
        data.len = 3;
        TRY("asks: WSASendDisconnect with data", == 0, WSASendDisconnect(x, &data));
        closesocket(x);
        closesocket(l);
    }
    TRY("asks: WSASendDisconnect of a datagram socket", == 0, WSASendDisconnect(u, NULL));
}

// A connection that is refused, as a poll and SO_ERROR see it.
static void refused(void) {
    struct sockaddr_in a;
    SOCKET shut = listener(&a);
    closesocket(shut);
    static const SHORT EVENTS[] = {POLLWRNORM, POLLRDNORM, POLLRDNORM | POLLWRNORM, 0, POLLWRNORM};
    for (int i = 0; i < 5; i++) {
        SOCKET x = socket(AF_INET, SOCK_STREAM, 0);
        nonblocking(x, 1);
        connect(x, (struct sockaddr *)&a, sizeof a);
        WSAPOLLFD p = {x, EVENTS[i], 0};
        int k = WSAPoll(&p, 1, 5000), e[2] = {77, 77}, room = 4;
        for (int j = 0; j < 2; j++)
            getsockopt(x, SOL_SOCKET, SO_ERROR, (char *)&e[j], &room);
        SAY("refused: refused, events 0x%X: %d, revents 0x%X, SO_ERROR %d, then %d", EVENTS[i], k, p.revents, e[0], e[1]);
    }
}

// ------------------------------------------------------------- what run B9 left open

static void looked_up_ex(const WCHAR *node, const WCHAR *service, int flags, int family, int type, int protocol) {
    ADDRINFOEXW h = {.ai_flags = flags, .ai_family = family, .ai_socktype = type, .ai_protocol = protocol}, *r = NULL;
    int e = GetAddrInfoExW(node, service, NS_DNS, NULL, &h, &r, NULL, NULL, NULL, NULL);
    printf("rest: GetAddrInfoExW %ls %ls, flags 0x%X, family %d, type %d, protocol %d: %d;", node ? node : L"NULL", service ? service : L"NULL",
           flags, family, type, protocol, e);
    for (ADDRINFOEXW *i = r; i; i = i->ai_next)
        printf(" (flags 0x%X %d %d %d%s port %d)", i->ai_flags, i->ai_family, i->ai_socktype, i->ai_protocol, i->ai_canonname ? " named" : "",
               ntohs(((struct sockaddr_in *)i->ai_addr)->sin_port));
    SAY("");
    if (r)
        FreeAddrInfoExW(r);
}

static void rest(void) {
    looked_up_ex(L"127.0.0.1", L"80", 0, AF_UNSPEC, 0, 0);
    looked_up_ex(L"127.0.0.1", L"80", 0, AF_UNSPEC, SOCK_STREAM, IPPROTO_TCP);
    looked_up_ex(L"127.0.0.1", L"http", 0, AF_UNSPEC, 0, 0);
    looked_up_ex(L"127.0.0.1", L"http", 0, AF_UNSPEC, SOCK_DGRAM, 0);
    looked_up_ex(L"127.0.0.1", L"80", 0, AF_UNSPEC, 99, 0);
    looked_up_ex(L"127.0.0.1", L"80", 0x10, AF_UNSPEC, 0, 0);
    looked_up_ex(L"127.0.0.1", L"80", AI_CANONNAME, AF_UNSPEC, 0, 0);
    looked_up_ex(L"localhost", L"80", 0, AF_UNSPEC, 0, 0);
    looked_up_ex(NULL, L"80", 0, AF_UNSPEC, 0, 0);
    looked_up_ex(NULL, L"80", AI_PASSIVE, AF_UNSPEC, SOCK_STREAM, 0);

    static const char *const SERVICE[] = {"nosuchservice", "HTTP", "www", "80 ", " 80", "080", "70000", "-1", "+80", "0x50", "80x", "0"};
    for (size_t i = 0; i < sizeof SERVICE / sizeof *SERVICE; i++) {
        looked_up("127.0.0.1", SERVICE[i], 0, AF_INET, 0, 0);
        looked_up("127.0.0.1", SERVICE[i], AI_NUMERICSERV, AF_INET, SOCK_STREAM, 0);
    }
    static const int TYPES[] = {4, 5, 6, -1};
    for (size_t i = 0; i < sizeof TYPES / sizeof *TYPES; i++)
        looked_up("127.0.0.1", "80", 0, AF_INET, TYPES[i], 0);
    looked_up("127.0.0.1", "80", 0, 99, 0, 0);
    looked_up("127.0.0.1", "80", 0, AF_UNIX, 0, 0);
    looked_up("127.0.0.1", "80", 0, AF_INET6, 0, 0);
    looked_up("::1", "80", 0, AF_INET, 0, 0);
    looked_up("127.0.0.1", "80", 0, 99, 99, 0);
    looked_up("127.0.0.1", "nosuchservice", 0, 99, 0, 0);
    looked_up("localhost", "80", AI_NUMERICHOST, AF_INET, 0, 0);
    looked_up("localhost", "nosuchservice", AI_NUMERICHOST, AF_INET, 0, 0);
    looked_up(NULL, NULL, 0, 99, 0, 0);
    looked_up(NULL, NULL, 0, AF_INET, 99, 0);
    static const char *const NODE[] = {"127.1", "0x7f000001", "2130706433", "127.0.0.1 ", " 127.0.0.1", "0177.0.0.1", "::1%1", "[::1]", "::ffff:127.0.0.1"};
    for (size_t i = 0; i < sizeof NODE / sizeof *NODE; i++)
        looked_up(NODE[i], "80", AI_NUMERICHOST, AF_UNSPEC, 0, 0);

    // The end of a connection's sides, of sockets in each state.
    char room[8] = "";
    for (int state = 0; state < 4; state++) {
        static const char *const STATE[] = {"a connected stream", "a stream not connected", "a connected datagram", "a datagram not connected"};
        for (int call = 0; call < 7; call++) {
            static const char *const CALL[] = {"shutdown 0", "shutdown 1", "shutdown 2", "WSARecvDisconnect", "WSASendDisconnect",
                                               "WSARecvDisconnect with room", "WSASendDisconnect with data"};
            struct sockaddr_in a;
            SOCKET s, other = INVALID_SOCKET;
            WSABUF data = {3, room};
            char what[96];
            if (state == 0)
                pair(&other, &s);
            else if (state == 1)
                s = socket(AF_INET, SOCK_STREAM, 0);
            else
                s = datagram(&a);
            if (state == 2)
                connect(s, (struct sockaddr *)&a, sizeof a);
            sprintf(what, "rest: %s of %s", CALL[call], STATE[state]);
            if (call < 3)
                TRY(what, == 0, shutdown(s, call));
            else if (call & 1)
                TRY(what, == 0, WSARecvDisconnect(s, call == 5 ? &data : NULL));
            else
                TRY(what, == 0, WSASendDisconnect(s, call == 6 ? &data : NULL));
            if (call > 4)
                SAY("rest: length afterwards %lu", data.len);
            if (state == 0 && (call & 1) == 0 && call) {
                limit(other, 1000);
                WSASetLastError(0);
                int k = recv(other, room, 4, 0);
                SAY("rest: its peer receives %d, error %d", k, WSAGetLastError());
            }
            closesocket(s);
            closesocket(other);
        }
    }

    // What a socket of no family or type is.
    static const int TRIPLES[][3] = {{AF_INET, 0, 0}, {AF_INET, 0, IPPROTO_UDP}, {AF_INET, 0, 99}, {0, SOCK_STREAM, IPPROTO_TCP}, {0, 0, IPPROTO_TCP},
                                     {0, 0, IPPROTO_UDP}, {0, SOCK_DGRAM, 0}, {0, SOCK_DGRAM, IPPROTO_TCP}, {0, 99, 0}, {99, 0, 0}, {99, 0, IPPROTO_TCP},
                                     {AF_INET6, 0, 0}, {0, SOCK_STREAM, 99}, {-1, SOCK_STREAM, 0}, {AF_INET, -1, 0}, {AF_INET, SOCK_STREAM, -1}};
    for (size_t i = 0; i < sizeof TRIPLES / sizeof *TRIPLES; i++) {
        WSASetLastError(0);
        SOCKET s = socket(TRIPLES[i][0], TRIPLES[i][1], TRIPLES[i][2]);
        int e = WSAGetLastError(), type = 0, n = 4;
        struct sockaddr_in a = loopback();
        getsockopt(s, SOL_SOCKET, SO_TYPE, (char *)&type, &n);
        SAY("rest: socket(%d, %d, %d): error %d, type %d, %s", TRIPLES[i][0], TRIPLES[i][1], TRIPLES[i][2], s == INVALID_SOCKET ? e : 0, type,
            s != INVALID_SOCKET && !bind(s, (struct sockaddr *)&a, sizeof a) ? "of IPv4" : "not of IPv4");
    }

    // Overlapped controls.
    SOCKET c, s;
    pair(&c, &s);
    send(c, "ab", 2, 0);
    Sleep(50);
    for (int i = 0; i < 7; i++) {
        static const char *const HOW[] = {"FIONREAD, no length wanted", "FIONREAD with a routine", "FIONBIO", "an unknown one", "FIONREAD without room",
                                          "FIONREAD, a bad event", "FIONREAD, a routine and no block"};
        WSAOVERLAPPED ov = {.hEvent = i == 1 ? NULL : i == 5 ? (HANDLE)(ULONG_PTR)0x7FF0 : new_event(), .Internal = 0x77, .InternalHigh = 0x77};
        u_long there = 1;
        DWORD n = 77, code = i == 2 ? FIONBIO : i == 3 ? 0x12345 : FIONREAD;
        routines = 0;
        WSASetLastError(0);
        int r = WSAIoctl(s, code, &there, 4, &there, i == 4 ? 2 : 4, i == 0 ? NULL : &n, i == 6 ? NULL : &ov, i == 1 || i == 6 ? routine : NULL);
        int e = WSAGetLastError();
        SleepEx(0, TRUE);
        SAY("rest: WSAIoctl %s: %d, error %d, answer %lu, length %lu, event %s, routines %d, Internal 0x%lX, InternalHigh %lu", HOW[i], r, e, there, n,
            i == 1 || i == 5 || WaitForSingleObject(ov.hEvent, 0) ? "not set" : "set", routines, (unsigned long)ov.Internal,
            (unsigned long)ov.InternalHigh);
    }

    // What a name that does not fit leaves.
    struct sockaddr_in to = loopback();
    to.sin_port = htons(80);
    for (int size = 1; size < 11; size += 4) {
        char host[17] = "xxxxxxxxxxxxxxxx", service[5] = "xxxx";
        int e = getnameinfo((struct sockaddr *)&to, sizeof to, host, size, service, 2, NI_NUMERICHOST | NI_NUMERICSERV);
        printf("rest: getnameinfo with room for %d and 2: %d,", size, e);
        for (int i = 0; i < 12; i++)
            printf(" %02X", (unsigned char)host[i]);
        SAY(", %02X %02X %02X", (unsigned char)service[0], (unsigned char)service[1], (unsigned char)service[2]);
    }
    WCHAR wide[17] = L"xxxxxxxxxxxxxxxx", wide_service[5] = L"xxxx";
    int e = GetNameInfoW((struct sockaddr *)&to, sizeof to, wide, 16, wide_service, 2, NI_NUMERICHOST | NI_NUMERICSERV);
    SAY("rest: GetNameInfoW with room for 16 and 2: %d, %04X %04X %04X, %04X %04X %04X", e, wide[0], wide[1], wide[9], wide_service[0], wide_service[1],
        wide_service[2]);
}

// -------------------------------------------------- what run B11 left open: the name spaces

static const char *whose_a(const char *name) {
    char own[256] = "";
    gethostname(own, sizeof own);
    return !name ? "none" : !_stricmp(name, own) ? "the computer's" : !strcmp(name, "localhost") ? "localhost" : "another";
}

static const char *whose(const WCHAR *name) {
    char a[256];
    if (!name)
        return "none";
    WideCharToMultiByte(CP_ACP, 0, name, -1, a, sizeof a, NULL, NULL);
    return whose_a(a);
}

static void ex_call(const char *what, const WCHAR *node, DWORD space, GUID *id, ADDRINFOEXW *hints, int with_block, HANDLE event) {
    ADDRINFOEXW *r = NULL;
    OVERLAPPED ov;
    memset(&ov, 0x77, sizeof ov);
    ov.hEvent = event;
    DWORD code = 0;
    int e = 0;
    if (event)
        ResetEvent(event);
    WSASetLastError(0);
    FAULT_CODE(code, e = GetAddrInfoExW(node, NULL, space, id, hints, &r, NULL, with_block ? &ov : NULL, NULL, NULL));
    if (code) {
        SAY("spaces: %s: exception 0x%08lX", what, code);
        return;
    }
    SAY("spaces: %s: %d, last error %d, %s, Internal 0x%lX", what, e, WSAGetLastError(), r ? "an answer" : "none", (unsigned long)ov.Internal);
    if (e == WSA_IO_PENDING && event) {
        e = WaitForSingleObject(event, 5000);
        SAY("spaces:   its end: %d, Internal 0x%lX, %s", e, (unsigned long)ov.Internal, r ? "an answer" : "none");
    }
    if (r)
        FreeAddrInfoExW(r);
}

static void query(const char *what, WSAQUERYSETW *q, DWORD flags) {
    static union {
        WSAQUERYSETW w;
        char room[4096];
    } out;
    HANDLE h = NULL;
    TRY(what, == 0, WSALookupServiceBeginW(q, flags, &h));
    if (!h)
        return;
    for (int i = 0; i < 3; i++) {
        DWORD len = sizeof out, code = 0;
        int r = -1;
        memset(&out, 0, sizeof out);
        WSASetLastError(0);
        FAULT_CODE(code, r = WSALookupServiceNextW(h, flags, &len, &out.w));
        if (code || r) {
            SAY("spaces:   next: error %d, exception 0x%lX", WSAGetLastError(), code);
            break;
        }
        SAY("spaces:   next: name %s, class %s, space %lu, %lu addresses", whose(out.w.lpszServiceInstanceName), out.w.lpServiceClassId ? "given" : "none",
            out.w.dwNameSpace, out.w.dwNumberOfCsAddrs);
        for (DWORD k = 0; k < out.w.dwNumberOfCsAddrs && k < 2; k++) {
            CSADDR_INFO *a = &out.w.lpcsaBuffer[k];
            struct sockaddr_in *l = (void *)a->LocalAddr.lpSockaddr, *t = (void *)a->RemoteAddr.lpSockaddr;
            SAY("spaces:     local %s, port %d; remote %s, port %d; type %d, protocol %d", !l ? "none" : l->sin_family == AF_INET && !l->sin_addr.s_addr ? "any" : "one",
                l ? ntohs(l->sin_port) : -1, !t ? "none" : t->sin_family == AF_INET && !t->sin_addr.s_addr ? "any" : "one", t ? ntohs(t->sin_port) : -1,
                a->iSocketType, a->iProtocol);
        }
    }
    WSALookupServiceEnd(h);
}

static SOCKET ending_listener;

static int CALLBACK ends_listener(LPWSABUF a, LPWSABUF b, LPQOS c, LPQOS d, LPWSABUF e, LPWSABUF f, GROUP *g, DWORD_PTR answer) {
    (void)a, (void)b, (void)c, (void)d, (void)e, (void)f, (void)g;
    closesocket(ending_listener);
    return (int)answer;
}

static void spaces(void) {
    static GUID stranger = {0x51A7C0DE, 0x1441, 0x4017, {0x88, 1, 2, 3, 4, 5, 6, 7}};
    static GUID by_name = {0x0002A803, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}}, hostname = {0x0002A800, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
    static GUID tcp = {0x00090000 | 8048, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
    ADDRINFOEXW h = {.ai_family = AF_INET, .ai_socktype = SOCK_STREAM}, number = h, odd = h;
    number.ai_flags = AI_NUMERICHOST;
    odd.ai_addrlen = 1;
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    static const DWORD SPACES[] = {NS_ALL, NS_DNS, NS_NIS, NS_BTH, 77};
    char what[80];
    for (int i = 0; i < 5; i++) {
        sprintf(what, "GetAddrInfoExW of a number in the space %lu", SPACES[i]);
        ex_call(what, L"192.0.2.1", SPACES[i], NULL, &h, 0, NULL);
        sprintf(what, "of localhost in the space %lu", SPACES[i]);
        ex_call(what, L"localhost", SPACES[i], NULL, &h, 0, NULL);
    }
    ex_call("of a number by an unknown provider", L"192.0.2.1", NS_ALL, &stranger, &h, 0, NULL);
    ex_call("of localhost by an unknown provider", L"localhost", NS_DNS, &stranger, &h, 0, NULL);
    ex_call("with odd hints", L"192.0.2.1", NS_DNS, NULL, &odd, 0, NULL);
    ex_call("no number, overlapped", L"not a number", NS_DNS, NULL, &number, 1, event);
    ex_call("localhost, not to be looked up, overlapped", L"localhost", NS_DNS, NULL, &number, 1, event);
    ex_call("localhost, overlapped", L"localhost", NS_DNS, NULL, &h, 1, event);
    ex_call("the empty name, overlapped", L"", NS_DNS, NULL, &h, 1, event);
    ex_call("this computer, overlapped", L"..localmachine", NS_DNS, NULL, &h, 1, event);

    // The providers' identifiers, as they are listed.
    static char buffer[16384];
    DWORD len = sizeof buffer;
    int n = WSAEnumNameSpaceProvidersW(&len, (WSANAMESPACE_INFOW *)buffer);
    SAY("spaces: WSAEnumNameSpaceProvidersW: %s", n > 0 ? "ok" : "none");
    for (int i = 0; i < n; i++) {
        WSANAMESPACE_INFOW *p = (WSANAMESPACE_INFOW *)buffer + i;
        if (p->dwNameSpace == NS_DNS)
            ex_call("of a number by the provider of DNS", L"192.0.2.1", NS_DNS, &p->NSProviderId, &h, 0, NULL);
    }
    static char ex[16384];
    len = sizeof ex;
    DWORD code = 0;
    FAULT_CODE(code, n = WSAEnumNameSpaceProvidersExW(&len, (WSANAMESPACE_INFOEXW *)ex));
    SAY("spaces: WSAEnumNameSpaceProvidersExW: %s, exception 0x%lX", n > 0 ? "ok" : "none", code);
    if (n > 0)
        SAY("spaces:   the first: blob %lu, identifier %s", ((WSANAMESPACE_INFOEXW *)ex)->ProviderSpecific.cbSize,
            ((WSANAMESPACE_INFOEXW *)ex)->lpszIdentifier ? "given" : "none");
    len = 10;
    TRY("spaces: WSAEnumNameSpaceProvidersExA without room", > 0, WSAEnumNameSpaceProvidersExA(&len, (WSANAMESPACE_INFOEXA *)ex));

    // What a name is called.
    struct hostent *entry = gethostbyname("localhost");
    SAY("spaces: gethostbyname localhost: %s", entry ? whose_a(entry->h_name) : "error");
    entry = gethostbyname("127.0.0.1");
    SAY("spaces: gethostbyname 127.0.0.1: %s", entry ? whose_a(entry->h_name) : "error");
    struct addrinfo ask = {.ai_flags = AI_CANONNAME, .ai_family = AF_INET, .ai_socktype = SOCK_STREAM}, *r = NULL;
    static const char *const NAMES[] = {"localhost", "LocalHost", "localhost.", ""};
    for (int i = 0; i < 4; i++) {
        r = NULL;
        int e = getaddrinfo(NAMES[i], NULL, &ask, &r);
        SAY("spaces: getaddrinfo '%s', the canonical name: %d, %s", NAMES[i], e, r ? whose_a(r->ai_canonname) : "none");
        if (r)
            freeaddrinfo(r);
    }

    // Registration.
    WCHAR name[] = L"p17-orchard", local[] = L"localhost";
    TRY("spaces: SetAddrInfoExW DNS", == 0, (WSASetLastError(SetAddrInfoExW(name, NULL, NULL, 0, NULL, 0, NS_DNS, NULL, NULL, NULL, NULL, NULL)), WSAGetLastError()));
    TRY("spaces: SetAddrInfoExW NIS", == 0, (WSASetLastError(SetAddrInfoExW(name, NULL, NULL, 0, NULL, 0, NS_NIS, NULL, NULL, NULL, NULL, NULL)), WSAGetLastError()));
    TRY("spaces: SetAddrInfoExW no name", == 0, (WSASetLastError(SetAddrInfoExW(NULL, NULL, NULL, 0, NULL, 0, NS_DNS, NULL, NULL, NULL, NULL, NULL)), WSAGetLastError()));
    WSAQUERYSETW q = {0};
    q.dwSize = sizeof q;
    q.lpszServiceInstanceName = name;
    q.lpServiceClassId = &by_name;
    q.dwNameSpace = NS_DNS;
    TRY("spaces: WSASetServiceW DNS", == 0, WSASetServiceW(&q, RNRSERVICE_REGISTER, 0));
    q.dwNameSpace = NS_NIS;
    TRY("spaces: WSASetServiceW NIS", == 0, WSASetServiceW(&q, RNRSERVICE_REGISTER, 0));
    TRY("spaces: WSASetServiceW NULL", == 0, WSASetServiceW(NULL, RNRSERVICE_REGISTER, 0));

    // Queries.
    q.dwNameSpace = NS_DNS;
    q.lpszServiceInstanceName = local;
    AFPROTOCOLS v4 = {AF_INET, IPPROTO_TCP};
    q.dwNumberOfProtocols = 1;
    q.lpafpProtocols = &v4;
    DWORD all = LUP_RETURN_NAME | LUP_RETURN_TYPE | LUP_RETURN_ADDR;
    query("spaces: WSALookupServiceBeginW localhost", &q, all);
    q.lpServiceClassId = &tcp;
    query("spaces: of a port", &q, all);
    query("spaces: of a port, a service", &q, all | LUP_RES_SERVICE);
    q.lpServiceClassId = &hostname;
    query("spaces: of the computer's name", &q, all);
    q.lpServiceClassId = NULL;
    query("spaces: without a class", &q, all);
    q.lpServiceClassId = &stranger;
    query("spaces: of an unknown class", &q, all);
    q.lpServiceClassId = &by_name;
    q.dwNameSpace = NS_NIS;
    query("spaces: in the space NIS", &q, all);
    q.dwNameSpace = 77;
    query("spaces: in the space 77", &q, all);
    q.dwNameSpace = NS_DNS;
    q.lpNSProviderId = &stranger;
    query("spaces: of an unknown provider", &q, all);
    q.lpNSProviderId = NULL;
    query("spaces: containers", &q, LUP_CONTAINERS);
    q.dwSize = 4;
    query("spaces: of a small structure", &q, all);
    q.dwSize = sizeof q + 8;
    query("spaces: of a large structure", &q, all);
    q.dwSize = sizeof q;
    q.lpafpProtocols = NULL;
    query("spaces: protocols missing", &q, all);
    HANDLE none = NULL;
    TRY("spaces: without a query", == 0, WSALookupServiceBeginW(NULL, all, &none));
    DWORD size = sizeof buffer;
    TRY("spaces: WSALookupServiceNextW of none", == 0, WSALookupServiceNextW(NULL, 0, &size, (WSAQUERYSETW *)buffer));
    TRY("spaces: WSALookupServiceEnd of none", == 0, WSALookupServiceEnd(NULL));

    // accept without a place for the length, and a listener that its condition function closes.
    struct sockaddr_in a, peer;
    SOCKET l = listener(&a), c = client(&a), s = INVALID_SOCKET;
    nonblocking(l, 1);
    Sleep(50);
    memset(&peer, 0x77, sizeof peer);
    TRY("spaces: accept with an address and no length", != INVALID_SOCKET, s = accept(l, (struct sockaddr *)&peer, NULL));
    SAY("spaces:   the address is %s", peer.sin_family == 0x7777 ? "as it was" : "written");
    closesocket(s), closesocket(c), closesocket(l);
    static const int ANSWERS[] = {CF_ACCEPT, CF_REJECT, CF_DEFER, 77};
    for (int i = 0; i < 4; i++) {
        l = ending_listener = listener(&a);
        c = client(&a);
        limit(c, 2000);
        s = INVALID_SOCKET;
        sprintf(what, "spaces: a listener closed by its condition function, answer %d", ANSWERS[i]);
        TRY(what, != INVALID_SOCKET, s = WSAAccept(l, NULL, NULL, ends_listener, ANSWERS[i]));
        char b;
        int got = recv(c, &b, 1, 0);
        SAY("spaces:   its peer receives %d, error %d", got, got < 0 ? WSAGetLastError() : 0);
        closesocket(s), closesocket(c);
    }

    // The other calls that need no connection.
    SOCKET u = datagram(&a);
    static const int VALUE[] = {0, 1};
    for (int i = 0; i < 2; i++)
        TRY("spaces: getsockname without a length", == 0, getsockname(u, (struct sockaddr *)&peer, i ? NULL : (int *)&VALUE[0]));
    char data[8];
    WSABUF buf = {sizeof data, data};
    DWORD got = 0, flags = 0;
    nonblocking(u, 1);
    sendto(u, "x", 1, 0, (struct sockaddr *)&a, sizeof a);
    Sleep(50);
    TRY("spaces: recvfrom with an address and no length", >= 0, recvfrom(u, data, 8, MSG_PEEK, (struct sockaddr *)&peer, NULL));
    TRY("spaces: WSARecvFrom with an address and no length", == 0, WSARecvFrom(u, &buf, 1, &got, &flags, (struct sockaddr *)&peer, NULL, NULL, NULL));
    CloseHandle(event);
}

// ------------------------------------------------------------- what run B13 left open

static void by_list_with(SOCKET s, struct sockaddr_in *to, struct timeval *limit, const char *what) {
    struct {
        SOCKET_ADDRESS_LIST list;
        SOCKET_ADDRESS more[1];
    } l = {.list.iAddressCount = 1, .list.Address = {{(struct sockaddr *)to, sizeof *to}}};
    TRY(what, != 0, WSAConnectByList(s, &l.list, NULL, NULL, NULL, NULL, limit, NULL));
}

// Limits of time, good and senseless, with what is there and what is not.
static void limits(void) {
    static struct timeval T[] = {{20, 0}, {0, 0}, {0, 1}, {-1, 0}, {0, -1}, {1, 2000000}, {-1, 2000000}, {0x7FFFFFFF, 0}};
    ADDRINFOEXW h = {.ai_family = AF_INET, .ai_socktype = SOCK_STREAM};
    ADDRINFOEXA ha = {.ai_family = AF_INET, .ai_socktype = SOCK_STREAM};
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    struct sockaddr_in to, gone = loopback();
    char what[120], port[8];
    WCHAR wide[8];
    SOCKET l = listener(&to), d = socket(AF_INET, SOCK_STREAM, 0);
    int n = sizeof gone;
    bind(d, (struct sockaddr *)&gone, sizeof gone);
    getsockname(d, (struct sockaddr *)&gone, &n); // bound, and nobody listens
    sprintf(port, "%d", ntohs(to.sin_port));
    for (int i = 0; i < 8; i++)
        wide[i] = port[i];
    for (int i = 0; i < 8; i++) {
        static const WCHAR *const NODE[] = {L"localhost", L"127.0.0.1", L""};
        for (int k = 0; k < 6; k++) {
            ADDRINFOEXW *r = NULL;
            OVERLAPPED ov = {0};
            ov.hEvent = event;
            ResetEvent(event);
            int e = GetAddrInfoExW(NODE[k % 3], L"80", NS_DNS, NULL, &h, &r, &T[i], k < 3 ? NULL : &ov, NULL, NULL);
            SAY("limits: %ld s %ld us, GetAddrInfoExW of '%ls'%s: %d, %s", T[i].tv_sec, T[i].tv_usec, NODE[k % 3], k < 3 ? "" : ", overlapped", e,
                r ? "an answer" : "none");
            if (e == WSA_IO_PENDING) {
                e = WaitForSingleObject(event, 5000);
                SAY("limits:   its end: %d, %d, %s", e, GetAddrInfoExOverlappedResult(&ov), r ? "an answer" : "none");
            }
            if (r)
                FreeAddrInfoExW(r);
        }
        ADDRINFOEXA *ra = NULL;
        int e = GetAddrInfoExA("127.0.0.1", "80", NS_DNS, NULL, &ha, &ra, &T[i], NULL, NULL, NULL);
        SAY("limits: %ld s %ld us, GetAddrInfoExA: %d, %s", T[i].tv_sec, T[i].tv_usec, e, ra ? "an answer" : "none");
        for (int k = 0; k < 2; k++) {
            SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
            sprintf(what, "limits: %ld s %ld us, WSAConnectByList, %s", T[i].tv_sec, T[i].tv_usec, k ? "nobody listens" : "somebody listens");
            by_list_with(s, k ? &gone : &to, &T[i], what);
            closesocket(s);
        }
        SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
        sprintf(what, "limits: %ld s %ld us, WSAConnectByNameW", T[i].tv_sec, T[i].tv_usec);
        TRY(what, != 0, WSAConnectByNameW(s, L"127.0.0.1", wide, NULL, NULL, NULL, NULL, &T[i], NULL));
        closesocket(s);
        s = socket(AF_INET, SOCK_STREAM, 0);
        sprintf(what, "limits: %ld s %ld us, WSAConnectByNameA", T[i].tv_sec, T[i].tv_usec);
        TRY(what, != 0, WSAConnectByNameA(s, "127.0.0.1", port, NULL, NULL, NULL, NULL, &T[i], NULL));
        closesocket(s);
    }
    closesocket(d);
    closesocket(l);
}

int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
    } PARTS[] = {{"event", the_event},
                 {"ends", ends},
                 {"thread", thread_end},
                 {"behind-receives", behind_receives},
                 {"behind-sends", behind_sends},
                 {"bad", bad_pointers},
                 {"condition", condition},
                 {"records", records},
                 {"lookup", lookup},
                 {"address", bad_address},
                 {"duplicate", duplicate},
                 {"duplicate-nowhere", duplicate_nowhere},
                 {"options", options},
                 {"flags", flags},
                 {"cleanup", cleanup},
                 {"closing", closing},
                 {"cleanup-peers", cleanup_peers},
                 {"datagrams", datagrams},
                 {"more-options", more_options},
                 {"messages", messages},
                 {"lookups", lookups}, {"last", last}, {"asks", asks}, {"refused", refused}, {"rest", rest}, {"spaces", spaces}, {"limits", limits}};
    if (argc > 3)
        return cleans(atoi(argv[2]), atoi(argv[3]));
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
