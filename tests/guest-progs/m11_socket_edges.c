// level: crt
// cflags: -fms-extensions
// link: ws2_32 user32
//
// M11, D1441: ws2_32 where threads share a socket, where an overlapped call
// outlives what it was given, and where a pointer is bad, in both widths (the
// 32-bit program, m11_wow64_socket_edges.c, includes this file). Loopback only.
//
//   check O-number    a pending receive ends with its socket: a new socket with
//                     the same number keeps its data
//   check O-order     pending receives on one stream get its bytes in the order
//                     they were posted
//   check O-stream    a send issued behind a pending one goes out behind it
//                     (Learn, WSASend: the order of the calls), and so does send
//   check O-shutdown  shutdown behind a pending send lets it go out first (Learn)
//   check O-routines  1500 completion routines that wait for one alertable wait
//                     are all called, in order
//   check O-event     the event of the call is set, whatever hEvent says later
//   check O-thread    the receives of a thread end with it (Learn, WSARecv), and
//                     nothing is written afterwards
//   check O-bind      closesocket with a receive pending leaves the port free. Not
//                     within the instant: the host has it a moment longer after any
//                     wait for the socket, a select alone too (D1441)
//   check O-plain     a recv behind a pending overlapped receive waits its turn
//   check O-gone      a socket closed under a receive is none for any call
//   check O-ends      what a call that waits ends with: closesocket, CloseHandle,
//                     the peer's reset
//   check O-datagram  the same of a datagram cut short, and of one to nobody
//   check O-block     calls whose OVERLAPPED cannot be written any more once they are
//                     on their way: the socket can still be closed
//   check O-watch     who watches Internal sees the call pending or ended, and no
//                     value between the two
//   check O-loader    a DllMain (here a TLS callback) closes a socket whose first
//                     overlapped call another thread is making
//   check S-duplicate what WSADuplicateSocket gave is one socket, however often
//                     WSASocket is given it, and one handle
//   check S-accept    an accept whose address has no room leaves no handle, and one
//                     refused for it leaves the connection
//   check S-fromlen   a recvfrom without room for the sender leaves the datagram
//   check S-condition a condition function that an exception leaves costs neither
//                     a handle nor the next WSAAccept
//   check S-cleanup   the last WSACleanup closes the sockets
//   check S-options   which options there are, and the lengths of their values
//   check S-flags     which flags a socket takes
//   check S-arguments what the other calls make of arguments that are odd: families
//                     and types of 0, groups, time limits below 0, controls,
//                     connection data, the sides of a datagram socket
//   check S-listener  a listening socket has nothing to shut down, and listens on
//   check S-state     the state of a socket is judged before the arguments of a call
//   check S-mark      SIOCATMARK, before, with and after out-of-band data
//   check S-poll      WSAPoll takes its entries one after the other
//   check S-text      WSAStringToAddress, WSAAddressToString and inet_pton with odd
//                     text and too little room
//   check S-refused   a refused connection as WSAPoll sees it
//   check N-begin     WSALookupServiceBegin with a bad pointer leaves no query
//   check N-handle    GetAddrInfoExW with a bad lpHandle leaves no lookup
//   check N-again     a query that another thread ends, and one with a longer name
//                     that gets its handle, while WSALookupServiceNext is at it
//   check N-texts     of two names of which the second is bad, no copy stays
//   check N-number    GetAddrInfoExW of an address has the answer at once
//   check N-event     at the end of a lookup the event is set that hEvent names then
//   check N-entries   what getaddrinfo lists for each type, protocol and service
//   check N-numbers   what is a number: its canonical name, its flags, name spaces
//                     that there are not, limits of time
//   check N-room      what getnameinfo and inet_ntop do without room
//   check A-failed    a WSAEventSelect that fails ends WSAAsyncSelect all the same;
//                     a WSAAsyncSelect that fails does not
//
// Native runs B4 to B16 (docs/m11-evidence/typed/) say what Windows does.
//
// Self-checking (D49). Each check runs in a process of its own; with an argument,
// only the one named.
#define _WIN32_WINNT 0x0A00
#define _WINSOCK_DEPRECATED_NO_WARNINGS
#include <winsock2.h>
#include <windows.h>
#include <ws2tcpip.h>
#include <stdio.h>
#include <string.h>

#include "fault_code.h"

static int failures;

static void check(int cond, const char *what) {
    int e = WSAGetLastError();
    if (!cond) {
        failures++;
        printf("FAIL %s (error %d)\n", what, e);
    }
    fflush(stdout);
}

// Memory that nobody may touch.
static void *nowhere;

static DWORD handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return n;
}

static struct sockaddr_in loopback(u_short port) {
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    a.sin_port = port;
    return a;
}

// A listening socket and its address.
static SOCKET listener(struct sockaddr_in *a) {
    SOCKET l = socket(AF_INET, SOCK_STREAM, 0);
    int n = sizeof *a;
    *a = loopback(0);
    if (bind(l, (struct sockaddr *)a, sizeof *a) || listen(l, 64) || getsockname(l, (struct sockaddr *)a, &n))
        check(0, "listener");
    return l;
}

static SOCKET client(const struct sockaddr_in *a) {
    SOCKET c = socket(AF_INET, SOCK_STREAM, 0);
    if (connect(c, (const struct sockaddr *)a, sizeof *a))
        check(0, "connect");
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
    *a = loopback(0);
    if (bind(u, (struct sockaddr *)a, sizeof *a) || getsockname(u, (struct sockaddr *)a, &n))
        check(0, "datagram");
    return u;
}

static void limit(SOCKET s, DWORD ms) {
    setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, (const char *)&ms, sizeof ms);
}

static void nonblocking(SOCKET s) {
    u_long on = 1;
    ioctlsocket(s, FIONBIO, &on);
}

static int post(SOCKET s, char *buf, int len, WSAOVERLAPPED *ov, HANDLE event) {
    WSABUF b = {len, buf};
    DWORD n, flags = 0;
    memset(ov, 0, sizeof *ov);
    ov->hEvent = event;
    int r = WSARecv(s, &b, 1, &n, &flags, ov, NULL);
    return r == 0 || WSAGetLastError() == WSA_IO_PENDING;
}

// ---------------------------------------------------------------- overlapped

static volatile LONG spinning;

static DWORD WINAPI spins(void *p) {
    (void)p;
    while (spinning)
        YieldProcessor();
    return 0;
}

static void o_number(void) {
    int stolen = 0, unanswered = 0, i;
    struct sockaddr_in a;
    SOCKET l = listener(&a);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL), spinners[64];
    // Busy processors: whoever is to end the old call is late.
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    int count = si.dwNumberOfProcessors * 2 < 64 ? si.dwNumberOfProcessors * 2 : 64;
    spinning = 1;
    for (i = 0; i < count; i++)
        spinners[i] = CreateThread(NULL, 0, spins, NULL, 0, NULL);
    ULONGLONG until = GetTickCount64() + 5000;
    for (i = 0; i < 3000 && GetTickCount64() < until && !stolen && !unanswered; i++) {
        SOCKET c1 = client(&a), s1 = accept(l, NULL, NULL);
        SOCKET c2 = client(&a);
        send(c2, "fresh", 5, 0);
        static char old[8], now[8];
        static WSAOVERLAPPED ov;
        ResetEvent(event);
        post(s1, old, sizeof old, &ov, event);
        if (i % 2)
            CloseHandle((HANDLE)s1);
        else
            closesocket(s1);
        SOCKET s2 = accept(l, NULL, NULL);
        limit(s2, 1000);
        stolen = recv(s2, now, sizeof now, 0) != 5;
        closesocket(s2);
        closesocket(c1);
        closesocket(c2);
        unanswered = WaitForSingleObject(event, 5000) != WAIT_OBJECT_0;
    }
    spinning = 0;
    WaitForMultipleObjects(count, spinners, TRUE, 5000);
    if (stolen || unanswered)
        printf("  round %d: %s\n", i, stolen ? "a new socket lost its data to an old call" : "the old call never ended");
    check(!stolen && !unanswered, "O-number");
    for (i = 0; i < count; i++)
        CloseHandle(spinners[i]);
    CloseHandle(event);
    closesocket(l);
}

static void o_order(void) {
    enum { CALLS = 8, ROUNDS = 100 };
    int wrong = 0;
    SOCKET c, s;
    pair(&c, &s);
    HANDLE events[CALLS];
    for (int i = 0; i < CALLS; i++)
        events[i] = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int round = 0; round < ROUNDS && !wrong; round++) {
        char in[CALLS][4], out[CALLS][4];
        WSAOVERLAPPED ov[CALLS];
        for (int i = 0; i < CALLS; i++) {
            memset(out[i], 'a' + i, 4);
            if (!post(s, in[i], 4, &ov[i], events[i]))
                check(0, "O-order post");
        }
        send(c, out[0], sizeof out, 0);
        if (WaitForMultipleObjects(CALLS, events, TRUE, 5000) != WAIT_OBJECT_0)
            wrong++;
        for (int i = 0; i < CALLS; i++)
            wrong += memcmp(in[i], out[i], 4) != 0;
        if (wrong)
            printf("  round %d: %d of %d buffers have another's bytes\n", round, wrong, CALLS);
    }
    check(!wrong, "O-order");
    closesocket(c);
    closesocket(s);
    for (int i = 0; i < CALLS; i++)
        CloseHandle(events[i]);
}

#define BIG (6u << 20)

struct reader {
    SOCKET s;
    unsigned words, total, wrong_at;
};

// Every word sent is one more than the last.
static DWORD WINAPI reads(void *p) {
    struct reader *r = p;
    static unsigned char buf[65536 + 4];
    unsigned have = 0, next = 0, got = 0;
    r->wrong_at = ~0u;
    Sleep(100);
    while (got < r->total) {
        int n = recv(r->s, (char *)buf + have, 65536, 0);
        if (n <= 0)
            break;
        got += n;
        have += n;
        unsigned i = 0;
        for (; i + 4 <= have; i += 4, next++) {
            unsigned v;
            memcpy(&v, buf + i, 4);
            if (v != next && r->wrong_at == ~0u)
                r->wrong_at = next;
        }
        memmove(buf, buf + i, have - i);
        have -= i;
    }
    r->words = next;
    return 0;
}

static void o_stream(void) {
    SOCKET c, s;
    pair(&c, &s);
    unsigned words = BIG / 4, extra = 1024;
    unsigned *data = malloc(BIG + 5 * 4 * extra);
    for (unsigned i = 0; i < words + 5 * extra; i++)
        data[i] = i;
    struct reader r = {s, 0, BIG + 5 * 4 * extra, 0};
    WSAOVERLAPPED ov[5] = {{0}};
    HANDLE events[5];
    for (int i = 0; i < 5; i++) {
        events[i] = ov[i].hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
        WSABUF b = {i ? 4 * extra : BIG, (char *)(i ? data + words + (i - 1) * extra : data)};
        DWORD n;
        if (WSASend(c, &b, 1, &n, 0, &ov[i], NULL) && WSAGetLastError() != WSA_IO_PENDING)
            check(0, "O-stream send");
    }
    HANDLE t = CreateThread(NULL, 0, reads, &r, 0, NULL);
    int last = send(c, (char *)(data + words + 4 * extra), 4 * extra, 0);
    check(last == (int)(4 * extra), "O-stream send at last");
    check(WaitForSingleObject(t, 20000) == WAIT_OBJECT_0, "O-stream all arrives");
    check(WaitForMultipleObjects(5, events, TRUE, 5000) == WAIT_OBJECT_0, "O-stream all end");
    if (r.wrong_at != ~0u)
        printf("  the stream is wrong from word %u of %u\n", r.wrong_at, words + 5 * extra);
    check(r.wrong_at == ~0u && r.words == words + 5 * extra, "O-stream");
    closesocket(c);
    WaitForSingleObject(t, 5000);
    closesocket(s);
    for (int i = 0; i < 5; i++)
        CloseHandle(events[i]);
    free(data);
}

static void o_shutdown(void) {
    SOCKET c, s;
    pair(&c, &s);
    unsigned *data = malloc(BIG);
    for (unsigned i = 0; i < BIG / 4; i++)
        data[i] = i;
    struct reader r = {s, 0, BIG, 0};
    WSAOVERLAPPED ov = {0};
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    WSABUF b = {BIG, (char *)data};
    DWORD n = 0, flags;
    WSASend(c, &b, 1, &n, 0, &ov, NULL);
    check(!shutdown(c, SD_SEND), "O-shutdown");
    HANDLE t = CreateThread(NULL, 0, reads, &r, 0, NULL);
    check(WaitForSingleObject(ov.hEvent, 20000) == WAIT_OBJECT_0, "O-shutdown the send ends");
    check(WSAGetOverlappedResult(c, &ov, &n, FALSE, &flags) && n == BIG, "O-shutdown all is sent");
    check(WaitForSingleObject(t, 5000) == WAIT_OBJECT_0 && r.words == BIG / 4, "O-shutdown all arrives");
    char last;
    limit(s, 2000);
    check(recv(s, &last, 1, 0) == 0, "O-shutdown the end follows");
    check(send(c, "x", 1, 0) == SOCKET_ERROR && WSAGetLastError() == WSAESHUTDOWN, "O-shutdown no more sends");
    closesocket(c);
    closesocket(s);
    CloseHandle(t);
    CloseHandle(ov.hEvent);
    free(data);
}

#define ROUTINES 1500
static WSAOVERLAPPED many[ROUTINES];
static int called, out_of_order;

static void CALLBACK counts(DWORD error, DWORD bytes, LPWSAOVERLAPPED ov, DWORD flags) {
    (void)flags;
    out_of_order += ov != &many[called] || error || bytes != 1;
    called++;
}

static void o_routines(void) {
    struct sockaddr_in to;
    SOCKET sink = datagram(&to), u = socket(AF_INET, SOCK_DGRAM, 0);
    WSABUF b = {1, "x"};
    int sent = 0;
    for (int i = 0; i < ROUTINES; i++) {
        DWORD n;
        int r = WSASendTo(u, &b, 1, &n, 0, (struct sockaddr *)&to, sizeof to, &many[i], counts);
        sent += r == 0 || WSAGetLastError() == WSA_IO_PENDING;
    }
    check(sent == ROUTINES, "O-routines sends");
    for (int i = 0; i < 20 && called < ROUTINES; i++)
        SleepEx(10, TRUE);
    if (called != ROUTINES)
        printf("  %d of %d routines called\n", called, ROUTINES);
    check(called == ROUTINES && !out_of_order, "O-routines");
    closesocket(sink);
    closesocket(u);
}

static void o_event(void) {
    SOCKET c, s;
    pair(&c, &s);
    HANDLE mine = CreateEventW(NULL, TRUE, FALSE, NULL), other = CreateEventW(NULL, TRUE, FALSE, NULL);
    char buf[8];
    WSAOVERLAPPED ov;
    post(s, buf, sizeof buf, &ov, mine);
    ov.hEvent = other;
    send(c, "x", 1, 0);
    check(WaitForSingleObject(mine, 2000) == WAIT_OBJECT_0, "O-event the call's own is set");
    check(WaitForSingleObject(other, 0) == WAIT_TIMEOUT, "O-event no other is");
    closesocket(c);
    closesocket(s);
    CloseHandle(mine);
    CloseHandle(other);
}

static struct {
    SOCKET s;
    WSAOVERLAPPED ov;
    char buf[8];
    HANDLE event;
} left;

static DWORD WINAPI leaves(void *p) {
    (void)p;
    return post(left.s, left.buf, sizeof left.buf, &left.ov, left.event);
}

static void o_thread(void) {
    SOCKET c;
    pair(&c, &left.s);
    left.event = CreateEventW(NULL, TRUE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, leaves, NULL, 0, NULL);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    check(WaitForSingleObject(left.event, 1000) == WAIT_OBJECT_0, "O-thread its receive ends");
    DWORD n = 9, flags;
    int r = WSAGetOverlappedResult(left.s, &left.ov, &n, FALSE, &flags);
    check(!r && WSAGetLastError() == WSA_OPERATION_ABORTED, "O-thread aborted");
    send(c, "late", 4, 0);
    Sleep(50);
    check(left.buf[0] == 0, "O-thread nothing is written");
    char now[8];
    limit(left.s, 500);
    check(recv(left.s, now, sizeof now, 0) == 4, "O-thread the data is still there");
    closesocket(c);
    closesocket(left.s);
    CloseHandle(left.event);
}

static void o_bind(void) {
    int busy = 0, unended = 0, rounds = 300;
    struct sockaddr_in a;
    SOCKET u = datagram(&a);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < rounds; i++) {
        WSAOVERLAPPED ov;
        char buf[8];
        ResetEvent(event);
        post(u, buf, sizeof buf, &ov, event);
        if (i % 2)
            Sleep(1);
        closesocket(u);
        u = socket(AF_INET, SOCK_DGRAM, 0);
        ULONGLONG closed = GetTickCount64();
        int bound;
        while (!(bound = !bind(u, (struct sockaddr *)&a, sizeof a)) && GetTickCount64() - closed < 1000)
            Sleep(1);
        busy += !bound;
        if (!bound || WaitForSingleObject(event, 2000) != WAIT_OBJECT_0) {
            unended += bound;
            break;
        }
    }
    check(!busy, "O-bind");
    check(!unended, "O-bind the receive ends");
    closesocket(u);
    CloseHandle(event);
}

static void o_plain(void) {
    SOCKET c, s;
    pair(&c, &s);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    int wrong = 0;
    for (int i = 0; i < 200; i++) {
        WSAOVERLAPPED ov;
        char first[4] = {0}, second[4] = {0};
        ResetEvent(event);
        post(s, first, 4, &ov, event);
        send(c, "1111", 4, 0);
        send(c, "2222", 4, 0);
        int n = recv(s, second, 4, 0);
        WaitForSingleObject(event, 5000);
        wrong += n != 4 || memcmp(first, "1111", 4) || memcmp(second, "2222", 4);
    }
    if (wrong)
        printf("  %d of 200 recv calls overtook the call before them\n", wrong);
    check(!wrong, "O-plain");
    closesocket(c);
    closesocket(s);
    CloseHandle(event);
}

// How the call of `ov` ended: its status, its error and its bytes.
static void ends(const char *what, SOCKET s, WSAOVERLAPPED *ov, DWORD status, int error, DWORD bytes) {
    DWORD n = 0, flags;
    int set = WaitForSingleObject(ov->hEvent, 3000) == WAIT_OBJECT_0;
    int e = WSAGetOverlappedResult(s, ov, &n, FALSE, &flags) ? 0 : WSAGetLastError();
    if (!set || (DWORD)ov->Internal != status || e != error || ov->InternalHigh != bytes) {
        printf("  %s: event %s, 0x%08lX, error %d, %lu bytes\n", what, set ? "set" : "not set", (DWORD)ov->Internal, e,
               (DWORD)ov->InternalHigh);
        WSASetLastError(e);
        check(0, what);
    }
    ResetEvent(ov->hEvent);
}

// Two sends, of which the second waits.
static void sends(SOCKET s, WSAOVERLAPPED ov[2], HANDLE event) {
    static char data[BIG];
    WSABUF b = {BIG, data};
    DWORD n;
    memset(ov, 0, 2 * sizeof *ov);
    ov[1].hEvent = event;
    WSASend(s, &b, 1, &n, 0, &ov[0], NULL);
    check(WSASend(s, &b, 1, &n, 0, &ov[1], NULL) == SOCKET_ERROR && WSAGetLastError() == WSA_IO_PENDING, "O-ends a send waits");
}

static void hard_close(SOCKET s) {
    struct linger hard = {1, 0};
    setsockopt(s, SOL_SOCKET, SO_LINGER, (const char *)&hard, sizeof hard);
    closesocket(s);
}

static void o_ends(void) {
    static WSAOVERLAPPED ov, two[2];
    static char buf[8];
    struct sockaddr_in a;
    SOCKET c, s, u;
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);

    pair(&c, &s);
    post(s, buf, sizeof buf, &ov, event);
    closesocket(s);
    ends("O-ends a receive at closesocket", s, &ov, 0xC0000241, WSAENOTSOCK, 0);
    closesocket(c);

    pair(&c, &s);
    post(s, buf, sizeof buf, &ov, event);
    CloseHandle((HANDLE)s);
    ends("O-ends a receive at CloseHandle", s, &ov, 0xC0000241, WSAECONNABORTED, 0);
    closesocket(c);

    pair(&c, &s);
    sends(c, two, event);
    CloseHandle((HANDLE)c);
    ends("O-ends a send at CloseHandle", c, &two[1], 0xC000013B, WSAECONNABORTED, 0);
    closesocket(s);

    u = datagram(&a);
    post(u, buf, sizeof buf, &ov, event);
    CloseHandle((HANDLE)u);
    ends("O-ends a datagram's receive at CloseHandle", u, &ov, 0xC0000120, WSA_OPERATION_ABORTED, 0);

    pair(&c, &s);
    post(s, buf, sizeof buf, &ov, event);
    hard_close(c);
    ends("O-ends a receive at the peer's reset", s, &ov, 0xC000020D, WSAECONNRESET, 0);
    closesocket(s);

    pair(&c, &s);
    sends(c, two, event);
    hard_close(s);
    ends("O-ends a send at the peer's reset", c, &two[1], 0xC000013C, WSAECONNRESET, 0);
    closesocket(c);
    CloseHandle(event);
}

static void o_gone(void) {
    static WSAOVERLAPPED ov;
    static char buf[8];
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    SOCKET idle = socket(AF_INET, SOCK_DGRAM, 0);
    for (int i = 0; i < 50; i++) {
        SOCKET c, s;
        pair(&c, &s);
        post(s, buf, sizeof buf, &ov, event);
        closesocket(s);
        // For whoever waited for it to be gone.
        Sleep(i % 5);
        WSAPOLLFD p = {s, POLLRDNORM, 0};
        fd_set r;
        FD_ZERO(&r);
        FD_SET(s, &r);
        struct timeval now = {0, 0};
        check(select(0, &r, NULL, NULL, &now) == SOCKET_ERROR && WSAGetLastError() == WSAENOTSOCK, "O-gone select");
        check(WSAPoll(&p, 1, 0) == SOCKET_ERROR && WSAGetLastError() == WSAENOTSOCK && p.revents == POLLNVAL, "O-gone WSAPoll");
        // It neither counts nor ends the wait for another.
        WSAPOLLFD both[3] = {p, {INVALID_SOCKET, POLLRDNORM, 0}, {idle, POLLWRNORM, 0}};
        check(WSAPoll(both, 3, 0) == 1 && both[1].revents == POLLNVAL && both[2].revents == POLLWRNORM, "O-gone WSAPoll beside a ready one");
        if (i == 0) {
            both[2] = (WSAPOLLFD){idle, POLLRDNORM, 0};
            ULONGLONG t = GetTickCount64();
            check(WSAPoll(both, 3, 200) == 0 && both[0].revents == POLLNVAL && !both[2].revents, "O-gone WSAPoll beside an idle one");
            check(GetTickCount64() - t > 150, "O-gone WSAPoll waits");
        }
        check(recv(s, buf, 1, 0) == SOCKET_ERROR && WSAGetLastError() == WSAENOTSOCK, "O-gone recv");
        check(closesocket(s) == SOCKET_ERROR && WSAGetLastError() == WSAENOTSOCK, "O-gone closesocket");
        closesocket(c);
        if (failures)
            break;
    }
    closesocket(idle);
    CloseHandle(event);
}

// 1: the page changes; 2: it rests, writable, and `resting` says so.
static volatile LONG turning, resting;

static DWORD WINAPI protects(void *page) {
    DWORD old;
    while (turning) {
        if (turning == 2) {
            resting = 1;
            YieldProcessor();
            continue;
        }
        VirtualProtect(page, 4096, PAGE_READONLY, &old);
        VirtualProtect(page, 4096, PAGE_READWRITE, &old);
    }
    return 0;
}

// The block that `watches` looks at, NULL for none, and what it saw first that was
// not STATUS_PENDING.
static WSAOVERLAPPED *volatile watched;
static volatile ULONG_PTR seen;

static DWORD WINAPI watches(void *done) {
    for (;;) {
        WSAOVERLAPPED *ov = watched;
        if (ov == (void *)done)
            return 0;
        if (!ov) {
            YieldProcessor();
            continue;
        }
        volatile ULONG_PTR *status = &ov->Internal;
        ULONG_PTR v;
        do
            v = *status;
        while (v == STATUS_PENDING);
        seen = v;
        watched = NULL;
    }
}

static void o_watch(void) {
    enum { ROUNDS = 20000 };
    static WSAOVERLAPPED ov, end;
    static char buf[8];
    SOCKET c, s;
    pair(&c, &s);
    BOOL on = TRUE;
    setsockopt(c, IPPROTO_TCP, TCP_NODELAY, (const char *)&on, sizeof on);
    HANDLE t = CreateThread(NULL, 0, watches, &end, 0, NULL);
    int pending = 0, between = 0;
    for (int i = 0; i < ROUNDS; i++) {
        if (!post(s, buf, 1, &ov, NULL)) {
            check(0, "O-watch WSARecv");
            break;
        }
        pending += ov.Internal == STATUS_PENDING;
        watched = &ov;
        if (send(c, "x", 1, 0) != 1)
            check(0, "O-watch send");
        while (watched)
            YieldProcessor();
        if (seen != 0 && !between++)
            printf("  the status was seen as %#Ix\n", (size_t)seen);
    }
    watched = &end;
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    check(pending > ROUNDS / 2, "O-watch the receives wait");
    check(!between, "O-watch");
    closesocket(c);
    closesocket(s);
}

static DWORD WINAPI closes(void *s) {
    return closesocket((SOCKET)s);
}

static void o_block(void) {
    WSAOVERLAPPED *ov = VirtualAlloc(NULL, 4096, MEM_COMMIT, PAGE_READWRITE);
    static char buf[8];
    turning = 1;
    HANDLE t = CreateThread(NULL, 0, protects, ov, 0, NULL);
    ULONGLONG until = GetTickCount64() + 4000;
    int closed = 1, rounds = 0;
    for (; closed && rounds < 2000 && GetTickCount64() < until; rounds++) {
        struct sockaddr_in a;
        SOCKET u = datagram(&a);
        for (int i = 0; i < 8; i++) {
            WSABUF b = {sizeof buf, buf};
            DWORD n, flags = 0, code = 0;
            FAULT_CODE(code, WSARecv(u, &b, 1, &n, &flags, ov, NULL));
            (void)code;
        }
        // The end of a call is written to a block that is there again: taking it
        // away then is the program's fault.
        resting = 0;
        turning = 2;
        while (!resting)
            YieldProcessor();
        HANDLE c = CreateThread(NULL, 0, closes, (void *)u, 0, NULL);
        closed = WaitForSingleObject(c, 5000) == WAIT_OBJECT_0;
        CloseHandle(c);
        turning = 1;
    }
    turning = 0;
    if (!closed)
        printf("  closesocket %d never returns\n", rounds);
    check(closed, "O-block");
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
}

static volatile LONG at_loader;
static HANDLE entered, departed;
static SOCKET shared;

// Runs under the loader's lock.
static void NTAPI attaches(void *module, DWORD reason, void *reserved) {
    (void)module, (void)reserved;
    if (reason == DLL_THREAD_ATTACH && InterlockedExchange(&at_loader, 0)) {
        SetEvent(entered);
        Sleep(300);
        closesocket(shared);
        SetEvent(departed);
    }
}
// The CRT's TLS directory is linked when something refers to it.
extern const IMAGE_TLS_DIRECTORY _tls_used;
__attribute__((used)) static const void *const tls_directory = &_tls_used;
__attribute__((used, section(".CRT$XLM"))) static const PIMAGE_TLS_CALLBACK callback = attaches;

static DWORD WINAPI posts(void *p) {
    static WSAOVERLAPPED ov;
    static char buf[8];
    (void)p;
    WaitForSingleObject(entered, 5000);
    post(shared, buf, sizeof buf, &ov, NULL);
    return 0;
}

static DWORD WINAPI nothing(void *p) {
    (void)p;
    return 0;
}

static void o_loader(void) {
    struct sockaddr_in a;
    shared = datagram(&a);
    entered = CreateEventW(NULL, TRUE, FALSE, NULL);
    departed = CreateEventW(NULL, TRUE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, posts, NULL, 0, NULL);
    Sleep(50);
    at_loader = 1;
    CreateThread(NULL, 0, nothing, NULL, 0, NULL);
    check(WaitForSingleObject(entered, 5000) == WAIT_OBJECT_0, "O-loader the callback runs");
    check(WaitForSingleObject(departed, 5000) == WAIT_OBJECT_0, "O-loader closesocket returns");
    check(WaitForSingleObject(t, 5000) == WAIT_OBJECT_0, "O-loader the call returns");
}

static void o_datagram(void) {
    static WSAOVERLAPPED ov;
    static char buf[8];
    struct sockaddr_in a, gone;
    SOCKET u = datagram(&a);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);

    post(u, buf, 4, &ov, event);
    sendto(u, "12345678", 8, 0, (struct sockaddr *)&a, sizeof a);
    ends("O-datagram cut short", u, &ov, 0x80000005, WSAEMSGSIZE, 4);
    sendto(u, "12345678", 8, 0, (struct sockaddr *)&a, sizeof a);
    Sleep(50);
    WSABUF b = {4, buf};
    DWORD n, flags = 0;
    int r = WSARecv(u, &b, 1, &n, &flags, &ov, NULL);
    check(r == SOCKET_ERROR && WSAGetLastError() == WSA_IO_PENDING, "O-datagram there already, is pending");
    ends("O-datagram there already, cut short", u, &ov, 0x80000005, WSAEMSGSIZE, 4);

    closesocket(datagram(&gone));
    connect(u, (struct sockaddr *)&gone, sizeof gone);
    post(u, buf, 4, &ov, event);
    send(u, "x", 1, 0);
    ends("O-datagram to nobody", u, &ov, 0xC000023F, WSAECONNRESET, 0);
    limit(u, 2000);
    send(u, "x", 1, 0);
    Sleep(50);
    check(recv(u, buf, 4, 0) == SOCKET_ERROR && WSAGetLastError() == WSAECONNRESET, "O-datagram recv, to nobody");
    closesocket(u);
    CloseHandle(event);
}

// ---------------------------------------------------------------- sockets

static void s_duplicate(void) {
    SOCKET s = socket(AF_INET, SOCK_DGRAM, 0);
    WSAPROTOCOL_INFOW given;
    check(!WSADuplicateSocketW(s, GetCurrentProcessId(), &given), "S-duplicate given");
    DWORD before = handles();
    SOCKET one = WSASocketW(FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, &given, 0, 0);
    SOCKET two = WSASocketW(FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, &given, 0, 0);
    check(one != INVALID_SOCKET && one != s && one == two, "S-duplicate the same socket again");
    check(handles() == before, "S-duplicate and no more handles");
    check(!closesocket(one), "S-duplicate closed");
    check(closesocket(two) == SOCKET_ERROR && WSAGetLastError() == WSAENOTSOCK, "S-duplicate and gone");
    int type = 0, len = sizeof type;
    check(!getsockopt(s, SOL_SOCKET, SO_TYPE, (char *)&type, &len) && type == SOCK_DGRAM, "S-duplicate the first one stays");
    closesocket(s);
}

static struct {
    struct sockaddr_in at;
    int len;
} room;

static DWORD WINAPI shrinks(void *p) {
    Sleep(50);
    room.len = 4;
    MemoryBarrier();
    *(SOCKET *)p = client(&room.at);
    return 0;
}

static void s_accept(void) {
    struct sockaddr_in a, peer;
    SOCKET l = listener(&a), c = INVALID_SOCKET;
    for (int ws = 0; ws < 2; ws++) {
        DWORD before = handles();
        room.at = a;
        room.len = sizeof peer;
        HANDLE t = CreateThread(NULL, 0, shrinks, &c, 0, NULL);
        SOCKET s = ws ? WSAAccept(l, (struct sockaddr *)&peer, &room.len, NULL, 0)
                      : accept(l, (struct sockaddr *)&peer, &room.len);
        WaitForSingleObject(t, INFINITE);
        CloseHandle(t);
        closesocket(c);
        if (s != INVALID_SOCKET)
            closesocket(s);
        DWORD after = handles();
        if (after != before)
            printf("  %s left %ld handles\n", ws ? "WSAAccept" : "accept", (long)(after - before));
        check(after == before, "S-accept no handle is left");

        c = client(&a);
        int len = 4;
        s = ws ? WSAAccept(l, (struct sockaddr *)&peer, &len, NULL, 0) : accept(l, (struct sockaddr *)&peer, &len);
        check(s == INVALID_SOCKET && WSAGetLastError() == WSAEFAULT, "S-accept refused");
        u_long on = 1;
        ioctlsocket(l, FIONBIO, &on);
        s = accept(l, NULL, NULL);
        check(s != INVALID_SOCKET, "S-accept the connection is still there");
        closesocket(s);
        closesocket(c);
        on = 0;
        ioctlsocket(l, FIONBIO, &on);
    }
    closesocket(l);
}

static void s_fromlen(void) {
    struct sockaddr_in a, from;
    SOCKET u = datagram(&a);
    char buf[8];
    limit(u, 1000);
    sendto(u, "abc", 3, 0, (struct sockaddr *)&a, sizeof a);
    int len = 4;
    int r = recvfrom(u, buf, sizeof buf, 0, (struct sockaddr *)&from, &len);
    check(r == SOCKET_ERROR && WSAGetLastError() == WSAEFAULT, "S-fromlen refused");
    len = sizeof from;
    r = recvfrom(u, buf, sizeof buf, 0, (struct sockaddr *)&from, &len);
    check(r == 3 && from.sin_port == a.sin_port && len == sizeof from, "S-fromlen the datagram is still there");
    closesocket(u);
}

static int CALLBACK faults(LPWSABUF caller, LPWSABUF data, LPQOS s, LPQOS g, LPWSABUF callee, LPWSABUF answer,
                           GROUP *group, DWORD_PTR given) {
    (void)caller, (void)data, (void)s, (void)g, (void)callee, (void)answer, (void)group;
    if (given)
        *(volatile int *)given = 1;
    return CF_ACCEPT;
}

static int CALLBACK senseless(LPWSABUF a, LPWSABUF b, LPQOS c, LPQOS d, LPWSABUF e, LPWSABUF f, GROUP *g, DWORD_PTR h) {
    (void)a, (void)b, (void)c, (void)d, (void)e, (void)f, (void)g, (void)h;
    return 77;
}

static void s_condition(void) {
    struct sockaddr_in a;
    SOCKET l = listener(&a), s = INVALID_SOCKET;
    DWORD code = 0;
    SOCKET gone = client(&a);
    FAULT_CODE(code, s = WSAAccept(l, NULL, NULL, faults, (DWORD_PTR)nowhere));
    closesocket(gone);
    check(code == EXCEPTION_ACCESS_VIOLATION && s == INVALID_SOCKET, "S-condition the exception comes through");
    SOCKET c = client(&a);
    s = WSAAccept(l, NULL, NULL, faults, 0);
    check(s != INVALID_SOCKET, "S-condition the next WSAAccept");
    if (s != INVALID_SOCKET)
        closesocket(s);
    closesocket(c);
    // One that says neither yes nor no: the connection does not stay.
    c = client(&a);
    check(WSAAccept(l, NULL, NULL, senseless, 0) == INVALID_SOCKET && WSAGetLastError() == WSAEINVAL, "S-condition no verdict");
    nonblocking(l);
    check(accept(l, NULL, NULL) == INVALID_SOCKET && WSAGetLastError() == WSAEWOULDBLOCK, "S-condition nor the connection");
    closesocket(c);
    closesocket(l);
}

static void s_cleanup(void) {
    static WSAOVERLAPPED ov;
    static char buf[8];
    SOCKET c, s;
    WSADATA d;
    pair(&c, &s);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    post(s, buf, sizeof buf, &ov, event);
    WSAStartup(MAKEWORD(2, 2), &d);
    WSACleanup();
    check(send(c, "", 0, 0) == 0 && WaitForSingleObject(event, 50) == WAIT_TIMEOUT, "S-cleanup not the last");
    check(!WSACleanup(), "S-cleanup");
    check(WaitForSingleObject(event, 2000) == WAIT_OBJECT_0, "S-cleanup the receive ends");
    WSAStartup(MAKEWORD(2, 2), &d);
    check(send(c, "x", 1, 0) == SOCKET_ERROR && WSAGetLastError() == WSAENOTSOCK, "S-cleanup no socket any more");
    check(closesocket(s) == SOCKET_ERROR && WSAGetLastError() == WSAENOTSOCK, "S-cleanup nor the other");
    CloseHandle(event);
}

#define NONE 0xEEEEEEEE

// getsockopt of `name` with `room` bytes: the error, the length and the first four
// bytes of 16 that it leaves.
static void got(const char *what, SOCKET s, int level, int name, int room, int error, int length, DWORD value) {
    DWORD v[4];
    memset(v, 0xEE, sizeof v);
    int len = room;
    int e = getsockopt(s, level, name, (char *)v, &len) ? WSAGetLastError() : 0;
    if (e != error || len != length || v[0] != value) {
        printf("  %s, room %d: error %d, length %d, 0x%08lX\n", what, room, e, len, v[0]);
        check(0, "S-options");
    }
}

static void set(const char *what, SOCKET s, int level, int name, DWORD value, int len, int error) {
    int e = setsockopt(s, level, name, (const char *)&value, len) ? WSAGetLastError() : 0;
    if (e != error) {
        printf("  %s set to %lu in %d bytes: error %d\n", what, value, len, e);
        check(0, "S-options");
    }
}

static void s_options(void) {
    SOCKET t = socket(AF_INET, SOCK_STREAM, 0), u = socket(AF_INET, SOCK_DGRAM, 0);
    got("no room", t, SOL_SOCKET, SO_TYPE, 0, WSAEFAULT, 0, NONE);
    got("less than none", t, SOL_SOCKET, SO_TYPE, -1, WSAEFAULT, -1, NONE);
    got("no socket", INVALID_SOCKET, SOL_SOCKET, SO_TYPE, 4, WSAENOTSOCK, 4, NONE);
    got("an unknown level", t, 0x1234, 1, 4, WSAEINVAL, 0, NONE);
    got("an unknown SOL_SOCKET option", t, SOL_SOCKET, 0x7777, 4, WSAENOPROTOOPT, 0, NONE);
    got("an unknown SOL_SOCKET option", u, SOL_SOCKET, 0x7777, 4, WSAEINVAL, 0, NONE);
    got("an unknown IPPROTO_TCP option", t, IPPROTO_TCP, 99, 4, WSAENOPROTOOPT, 0, NONE);
    got("an unknown IPPROTO_TCP option", u, IPPROTO_TCP, 99, 4, WSAEINVAL, 0, NONE);
    got("an unknown IPPROTO_IP option", u, IPPROTO_IP, 77, 4, WSAENOPROTOOPT, 0, NONE);
    set("SO_ERROR", t, SOL_SOCKET, SO_ERROR, 1, 4, 0);
    got("SO_RCVLOWAT", t, SOL_SOCKET, SO_RCVLOWAT, 4, WSAENOPROTOOPT, 0, NONE);
    got("IP_HDRINCL", t, IPPROTO_IP, IP_HDRINCL, 4, WSAEINVAL, 0, NONE);
    got("SO_REUSEADDR", t, SOL_SOCKET, SO_REUSEADDR, 1, 0, 1, 0xEEEEEE00);
    got("SO_REUSEADDR", t, SOL_SOCKET, SO_REUSEADDR, 3, 0, 1, 0xEE000000);
    got("SO_REUSEADDR", t, SOL_SOCKET, SO_REUSEADDR, 16, 0, 4, 0);
    got("SO_TYPE", t, SOL_SOCKET, SO_TYPE, 1, WSAEFAULT, 1, 0xEEEEEE00);
    got("SO_RCVTIMEO", t, SOL_SOCKET, SO_RCVTIMEO, 1, WSAEFAULT, 1, NONE);
    got("SO_KEEPALIVE", t, SOL_SOCKET, SO_KEEPALIVE, 4, 0, 1, 0xEEEEEE00);
    got("TCP_NODELAY", t, IPPROTO_TCP, TCP_NODELAY, 4, 0, 1, 0xEEEEEE00);
    got("IP_TOS", t, IPPROTO_IP, IP_TOS, 3, 0, 1, 0xEEEEEE00);
    got("IP_TOS", t, IPPROTO_IP, IP_TOS, 4, 0, 4, 0);
    set("SO_REUSEADDR", u, SOL_SOCKET, SO_REUSEADDR, 1, 0, 0);
    got("SO_REUSEADDR after 0 bytes of 1", u, SOL_SOCKET, SO_REUSEADDR, 4, 0, 4, 1);
    set("SO_EXCLUSIVEADDRUSE after SO_REUSEADDR", u, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, 1, 4, WSAEINVAL);
    set("SO_REUSEADDR", u, SOL_SOCKET, SO_REUSEADDR, 0, 4, 0);
    set("SO_EXCLUSIVEADDRUSE", u, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, 1, 4, 0);
    set("SO_REUSEADDR after SO_EXCLUSIVEADDRUSE", u, SOL_SOCKET, SO_REUSEADDR, 1, 4, WSAEINVAL);
    set("SO_TYPE of a stream", t, SOL_SOCKET, SO_TYPE, 1, 4, WSAENOPROTOOPT);
    set("SO_TYPE of a datagram socket", u, SOL_SOCKET, SO_TYPE, 1, 4, WSAEINVAL);
    set("SO_RCVTIMEO", t, SOL_SOCKET, SO_RCVTIMEO, 700, 2, WSAEFAULT);
    set("IP_TTL", t, IPPROTO_IP, IP_TTL, 256, 4, WSAEINVAL);
    closesocket(t);
    closesocket(u);
}

static void s_flags(void) {
    // Each flag, and whether a send and a receive take it, of a datagram socket and
    // of a stream.
    static const struct {
        int flag, dgram_send, dgram_recv, stream_send, stream_recv;
    } FLAGS[] = {{MSG_PARTIAL, 1, 1, 1, 1}, {0x20, 0, 1, 0, 1}, {MSG_WAITALL, 0, 0, 0, 1}, {MSG_PEEK, 0, 1, 0, 1}, {0x400, 0, 0, 0, 0}};
    struct sockaddr_in a;
    SOCKET u = datagram(&a), c, s;
    char buf[8];
    connect(u, (struct sockaddr *)&a, sizeof a);
    pair(&c, &s);
    for (int i = 0; i < (int)(sizeof FLAGS / sizeof *FLAGS); i++) {
        int f = FLAGS[i].flag;
        for (int stream = 0; stream < 2; stream++) {
            SOCKET from = stream ? c : u, to = stream ? s : u;
            limit(to, 200);
            int sent = send(from, "x", 1, f) == 1, e1 = sent ? 0 : WSAGetLastError();
            if (!sent)
                send(from, "x", 1, 0);
            int got = recv(to, buf, 1, f) == 1, e2 = got ? 0 : WSAGetLastError();
            // What is still there, of a refused or a peeking receive.
            limit(to, 20);
            while (recv(to, buf, sizeof buf, 0) > 0)
                ;
            int take = stream ? FLAGS[i].stream_send : FLAGS[i].dgram_send;
            int give = stream ? FLAGS[i].stream_recv : FLAGS[i].dgram_recv;
            if (e1 != (take ? 0 : WSAEOPNOTSUPP) || e2 != (give ? 0 : WSAEOPNOTSUPP)) {
                printf("  flag 0x%X of a %s: send error %d, recv error %d\n", f, stream ? "stream" : "datagram", e1, e2);
                check(0, "S-flags");
            }
        }
    }
    // MSG_PARTIAL and an address: only a datagram's own does not take it.
    check(sendto(u, "x", 1, MSG_PARTIAL, (struct sockaddr *)&a, sizeof a) == SOCKET_ERROR && WSAGetLastError() == WSAEOPNOTSUPP,
          "S-flags MSG_PARTIAL to an address");
    closesocket(u);
    closesocket(c);
    closesocket(s);
}

// The check that GIVES is in.
static const char *part = "S-arguments";

// `call` succeeds (0), or fails with the Winsock error `error`.
#define GIVES(what, error, call)                                                       \
    do {                                                                               \
        WSASetLastError(0);                                                            \
        int error_ = (call) ? 0 : WSAGetLastError();                                   \
        if (error_ != (error)) {                                                       \
            printf("  %s: error %d\n", what, error_);                                  \
            check(0, part);                                                            \
        }                                                                              \
    } while (0)

static int routines;

static void CALLBACK routine(DWORD error, DWORD bytes, LPWSAOVERLAPPED ov, DWORD flags) {
    (void)ov, (void)flags;
    routines += !error && !bytes;
}

static void s_arguments(void) {
    static const struct {
        int family, type, protocol, error, is;
    } SOCKETS[] = {{AF_INET, 0, 0, 0, SOCK_STREAM}, {AF_INET, 0, IPPROTO_UDP, 0, SOCK_DGRAM}, {0, SOCK_STREAM, IPPROTO_TCP, 0, SOCK_STREAM},
                   {0, SOCK_STREAM, 0, WSAEINVAL}, {0, 99, 0, WSAEINVAL}, {8, 0, 226, WSAEAFNOSUPPORT}, {8, 4, 0, WSAESOCKTNOSUPPORT},
                   {AF_INET, 0, 256, WSAEPROTONOSUPPORT}, {AF_INET, SOCK_STREAM, IPPROTO_UDP, WSAEPROTONOSUPPORT},
                   {AF_INET, SOCK_DGRAM, IPPROTO_TCP, WSAEPROTONOSUPPORT}, {99, 99, 99, WSAESOCKTNOSUPPORT}, {99, 0, 0, WSAEAFNOSUPPORT}};
    for (int i = 0; i < (int)(sizeof SOCKETS / sizeof *SOCKETS); i++) {
        SOCKET s = INVALID_SOCKET;
        int type = 0, n = sizeof type;
        GIVES("socket", SOCKETS[i].error, (s = socket(SOCKETS[i].family, SOCKETS[i].type, SOCKETS[i].protocol)) != INVALID_SOCKET);
        getsockopt(s, SOL_SOCKET, SO_TYPE, (char *)&type, &n);
        check(type == SOCKETS[i].is, "S-arguments the type of a socket");
        closesocket(s);
    }
    GIVES("a group", 0, WSASocketW(AF_INET, SOCK_STREAM, 0, NULL, 1, 0) != INVALID_SOCKET);
    GIVES("a multipoint socket", WSAEPROTOTYPE, WSASocketW(AF_INET, SOCK_STREAM, 0, NULL, 0, WSA_FLAG_MULTIPOINT_C_LEAF) != INVALID_SOCKET);

    struct sockaddr_in a;
    SOCKET c, s, u = datagram(&a), gone = socket(AF_INET, SOCK_DGRAM, 0);
    pair(&c, &s);
    static const struct timeval BELOW[] = {{-1, 0}, {0, -1}, {-1, 1000000}};
    for (int i = 0; i < 3; i++) {
        fd_set r = {1, {s}};
        ULONGLONG t = GetTickCount64();
        check(select(0, &r, NULL, NULL, &BELOW[i]) == 0 && r.fd_count == 0 && GetTickCount64() - t < 500, "S-arguments select below 0");
    }

    u_long there = 0;
    DWORD n = 77;
    GIVES("an unknown control", WSAEOPNOTSUPP, !ioctlsocket(s, 0x12345, &there));
    closesocket(gone);
    GIVES("an unknown control of no socket", WSAENOTSOCK, !ioctlsocket(gone, 0x12345, &there));
    GIVES("the same by WSAIoctl", WSAENOTSOCK, !WSAIoctl(gone, 0x12345, NULL, 0, NULL, 0, &n, NULL, NULL));
    WSAOVERLAPPED ov = {.Internal = 0x77, .InternalHigh = 0x77, .hEvent = CreateEventW(NULL, TRUE, FALSE, NULL)};
    send(c, "ab", 2, 0);
    Sleep(50);
    GIVES("an overlapped control", 0, !WSAIoctl(s, FIONREAD, NULL, 0, &there, sizeof there, &n, &ov, NULL));
    check(there == 2 && n == 4 && !ov.Internal && !ov.InternalHigh && !WaitForSingleObject(ov.hEvent, 0), "S-arguments its end");
    CloseHandle(ov.hEvent);
    ov.hEvent = NULL;
    GIVES("one with a routine", 0, !WSAIoctl(s, FIONREAD, NULL, 0, &there, sizeof there, &n, &ov, routine));
    check(!routines, "S-arguments the routine waits");
    SleepEx(0, TRUE);
    check(routines == 1, "S-arguments the routine");

    char room[] = "abc";
    WSABUF data = {3, room};
    QOS qos;
    memset(&qos, 0, sizeof qos);
    GIVES("the end of a stream with data", 0, !WSASendDisconnect(s, &data));
    GIVES("the end of its other side", 0, !WSARecvDisconnect(s, &data));
    check(data.len == 3, "S-arguments no data came");
    GIVES("the end of a datagram socket with data", WSAEINVAL, !WSASendDisconnect(u, &data));
    GIVES("the end of a datagram socket", 0, !WSASendDisconnect(u, NULL));
    GIVES("the end of its other side", 0, !shutdown(u, SD_RECEIVE));
    closesocket(s);
    closesocket(c);
    s = socket(AF_INET, SOCK_STREAM, 0);
    GIVES("the end of what is not connected", WSAENOTCONN, !shutdown(s, SD_SEND));
    SOCKET l = listener(&a);
    GIVES("a connection with data and a quality", 0, !WSAConnect(s, (struct sockaddr *)&a, sizeof a, &data, NULL, &qos, NULL));
    closesocket(s);
    closesocket(l);
    closesocket(u);
}

// `bytes` in the first of four buffers, received from `s`.
static int receives(SOCKET s, int count, DWORD *flags, WSAOVERLAPPED *ov) {
    static char room[4][8];
    WSABUF b[4] = {{8, room[0]}, {8, room[1]}, {8, room[2]}, {8, room[3]}};
    DWORD n;
    return !WSARecv(s, b, count, &n, flags, ov, NULL);
}

static void s_state(void) {
    part = "S-state";
    struct sockaddr_in a, from;
    struct sockaddr_in6 six = {.sin6_family = AF_INET6, .sin6_addr = IN6ADDR_LOOPBACK_INIT, .sin6_port = htons(9)};
    char b[16] = "abc";
    int few = 4;
    DWORD flags = 0;
    WSAOVERLAPPED ov = {0};

    // Datagrams, of a socket without an address.
    SOCKET u = socket(AF_INET, SOCK_DGRAM, 0);
    nonblocking(u);
    GIVES("recv, not bound", WSAEINVAL, recv(u, b, sizeof b, 0) >= 0);
    GIVES("recv of all", WSAEINVAL, recv(u, b, sizeof b, MSG_WAITALL) >= 0);
    GIVES("recv with no flag of its", WSAEOPNOTSUPP, recv(u, b, sizeof b, 0x40) >= 0);
    GIVES("recvfrom, not bound", WSAEINVAL, recvfrom(u, b, sizeof b, 0, (struct sockaddr *)&from, &few) >= 0);
    GIVES("WSARecv, not bound", WSAEINVAL, receives(u, 1, &flags, NULL));
    GIVES("the same, overlapped", WSAEINVAL, receives(u, 1, &flags, &ov));
    flags = MSG_PEEK;
    GIVES("WSARecv of no buffers", WSAEINVAL, receives(u, 0, &flags, NULL));
    check(flags == 0, "S-state the flags of a receive that fails");
    GIVES("accept of a datagram socket", WSAEOPNOTSUPP, accept(u, NULL, NULL) != INVALID_SOCKET);
    GIVES("accept of it without room", WSAEOPNOTSUPP, accept(u, (struct sockaddr *)&from, &few) != INVALID_SOCKET);
    GIVES("shutdown nowhere of it", WSAEINVAL, !shutdown(u, 3));
    closesocket(u);
    u = datagram(&a);
    nonblocking(u);
    GIVES("recv, bound", WSAEWOULDBLOCK, recv(u, b, sizeof b, 0) >= 0);
    GIVES("a second bind of 4 bytes", WSAEINVAL, !bind(u, (struct sockaddr *)&a, 4));
    closesocket(u);

    // Streams without a connection.
    SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
    WSABUF none = {0, b};
    DWORD sent;
    GIVES("recv, not connected", WSAENOTCONN, recv(s, b, sizeof b, 0) >= 0);
    GIVES("recvfrom, not bound either", WSAEINVAL, recvfrom(s, b, sizeof b, 0, NULL, NULL) >= 0);
    flags = 0;
    GIVES("WSARecv of no buffers, not connected", WSAENOTCONN, receives(s, 0, &flags, NULL));
    GIVES("send, not connected", WSAENOTCONN, send(s, b, 3, 0) >= 0);
    GIVES("WSASend, not connected", WSAENOTCONN, !WSASend(s, &none, 1, &sent, 0, NULL, NULL));
    GIVES("WSASend of no buffers", WSAENOTCONN, !WSASend(s, &none, 0, &sent, 0, NULL, NULL));
    GIVES("sendto of another family", WSAENOTCONN, sendto(s, b, 3, 0, (struct sockaddr *)&six, sizeof six) >= 0);
    GIVES("shutdown nowhere", WSAENOTCONN, !shutdown(s, 3));
    a = loopback(0);
    bind(s, (struct sockaddr *)&a, sizeof a);
    GIVES("recvfrom, bound", WSAENOTCONN, recvfrom(s, b, sizeof b, 0, NULL, NULL) >= 0);
    GIVES("accept without room, not listening", WSAEINVAL, accept(s, (struct sockaddr *)&from, &few) != INVALID_SOCKET);
    closesocket(s);

    // A shutdown before the connection changes nothing.
    s = socket(AF_INET, SOCK_STREAM, 0);
    GIVES("shutdown before", WSAENOTCONN, !shutdown(s, SD_BOTH));
    SOCKET l = listener(&a), c;
    GIVES("connect after it", 0, !connect(s, (struct sockaddr *)&a, sizeof a));
    c = accept(l, NULL, NULL);
    limit(s, 2000), limit(c, 2000);
    send(c, "xy", 2, 0);
    check(recv(s, b, sizeof b, 0) == 2 && send(s, "z", 1, 0) == 1 && recv(c, b, sizeof b, 0) == 1, "S-state data after an early shutdown");

    // The program's own end of the sending side.
    GIVES("the end of the sending side", 0, !shutdown(s, SD_SEND));
    GIVES("send after it", WSAESHUTDOWN, send(s, b, 3, 0) >= 0);
    GIVES("WSASend after it", WSAESHUTDOWN, !WSASend(s, &none, 1, &sent, 0, NULL, NULL));
    closesocket(s);
    closesocket(c);
    closesocket(l);

    // An address too short for the socket is that before it is of another family.
    s = socket(AF_INET6, SOCK_STREAM, 0);
    u = socket(AF_INET6, SOCK_DGRAM, 0);
    GIVES("connect of IPv6 to IPv4", WSAEFAULT, !connect(s, (struct sockaddr *)&a, sizeof a));
    GIVES("sendto of IPv6 to IPv4", WSAEFAULT, sendto(u, b, 3, 0, (struct sockaddr *)&a, sizeof a) >= 0);
    GIVES("bind of IPv6 to IPv4", WSAEFAULT, !bind(u, (struct sockaddr *)&a, sizeof a));
    closesocket(s);
    closesocket(u);
}

static void s_mark(void) {
    part = "S-mark";
    SOCKET c, s = socket(AF_INET, SOCK_STREAM, 0);
    u_long mark = 7;
    char b[8];
    GIVES("no connection", 0, !ioctlsocket(s, SIOCATMARK, &mark));
    check(mark == 1, "S-mark not connected");
    closesocket(s);
    pair(&c, &s);
    limit(s, 2000);
    mark = 7, ioctlsocket(s, SIOCATMARK, &mark);
    check(mark == 1, "S-mark nothing came");
    send(c, "ab", 2, 0);
    Sleep(50);
    mark = 7, ioctlsocket(s, SIOCATMARK, &mark);
    check(mark == 1, "S-mark data came");
    send(c, "u", 1, MSG_OOB);
    Sleep(50);
    mark = 7, ioctlsocket(s, SIOCATMARK, &mark);
    check(mark == 0, "S-mark data before the mark");
    check(recv(s, b, sizeof b, MSG_OOB) == 1 && *b == 'u', "S-mark the urgent byte");
    mark = 7, ioctlsocket(s, SIOCATMARK, &mark);
    check(mark == 1, "S-mark the urgent byte is read");
    closesocket(s);
    closesocket(c);

    // In line it is all there is to read; whether it comes at once is not judged.
    pair(&c, &s);
    limit(s, 2000);
    BOOL on = TRUE;
    setsockopt(s, SOL_SOCKET, SO_OOBINLINE, (char *)&on, sizeof on);
    send(c, "ab", 2, 0);
    send(c, "u", 1, MSG_OOB);
    Sleep(50);
    check(recv(s, b, 3, MSG_WAITALL) == 3 && !memcmp(b, "abu", 3), "S-mark the urgent byte in line");
    closesocket(s);
    closesocket(c);
}

static void s_poll(void) {
    part = "S-poll";
    struct sockaddr_in a;
    SOCKET u = datagram(&a), gone = socket(AF_INET, SOCK_DGRAM, 0);
    closesocket(gone);
    static const short REFUSED[] = {POLLERR, POLLHUP, POLLNVAL, 8, POLLWRBAND, 0x40, 0x80, POLLPRI, 0x800};
    for (int i = 0; i < (int)(sizeof REFUSED / sizeof *REFUSED); i++) {
        WSAPOLLFD p[4] = {{INVALID_SOCKET, REFUSED[i], 5}, {u, POLLWRNORM, 5}, {u, REFUSED[i], 5}, {u, POLLWRNORM, 5}};
        GIVES("an event that there is not", WSAEINVAL, WSAPoll(p, 4, 0) >= 0);
        check(p[0].revents == POLLNVAL && p[1].revents == 0 && p[2].revents == 0 && p[3].revents == 5, "S-poll the entries up to it");
        check(WSAPoll(p, 2, 0) == 1 && p[0].revents == POLLNVAL && p[1].revents == POLLWRNORM, "S-poll of what is no socket");
        p[0].fd = gone;
        GIVES("the same event of a closed socket", WSAEINVAL, WSAPoll(p, 2, 0) >= 0);
    }
    closesocket(u);
}

// ---------------------------------------------------------------- text

static int all(const void *at, int byte, int n) {
    for (int i = 0; i < n; i++)
        if (((const unsigned char *)at)[i] != byte)
            return 0;
    return 1;
}

static void s_text(void) {
    part = "S-text";
    static const struct {
        const char *text;
        int family;
        const char *is;
    } GOOD[] = {{"1.2.3", AF_INET, "1.2.0.3"}, {"0x7f.1", AF_INET, "127.0.0.1"}, {"010.1.1.1", AF_INET, "8.1.1.1"},
                {"4294967295", AF_INET, "255.255.255.255"}, {"1:82", AF_INET, "0.0.0.1:82"}, {"1.2.3.4:0x50", AF_INET, "1.2.3.4:80"},
                {"[::1]:80", AF_INET6, "[::1]:80"}, {"fe80::1%3", AF_INET6, "fe80::1%3"}, {"1:2:3:4:5:6:1.2.3.4", AF_INET6, "1:2:3:4:5:6:102:304"}};
    union {
        struct sockaddr_storage any;
        unsigned char bytes[64];
    } to;
    for (int i = 0; i < (int)(sizeof GOOD / sizeof *GOOD); i++) {
        char text[80] = "";
        DWORD room = sizeof text;
        int n = sizeof to;
        GIVES(GOOD[i].text, 0, !WSAStringToAddressA((char *)GOOD[i].text, GOOD[i].family, NULL, (void *)&to, &n));
        WSAAddressToStringA((void *)&to, n, NULL, text, &room);
        if (strcmp(text, GOOD[i].is)) {
            printf("  %s is %s\n", GOOD[i].text, text);
            check(0, part);
        }
    }

    // The room comes first, then zeroes, then the text.
    int n = 15;
    memset(&to, 7, sizeof to);
    GIVES("no address in no room", WSAEFAULT, !WSAStringToAddressA((char *)"nothing", AF_INET, NULL, (void *)&to, &n));
    check(n == 16 && all(&to, 7, sizeof to), "S-text the length that it needs");
    n = 27;
    GIVES("the same of IPv6", WSAEFAULT, !WSAStringToAddressA((char *)"nothing", AF_INET6, NULL, (void *)&to, &n));
    check(n == 28 && all(&to, 7, sizeof to), "S-text the length that IPv6 needs");
    n = 64;
    GIVES("no address", WSAEINVAL, !WSAStringToAddressA((char *)"nothing", AF_INET, NULL, (void *)&to, &n));
    check(n == 64 && all(&to, 0, 16) && all(to.bytes + 16, 7, 48), "S-text zeroes for no address");
    GIVES("a family that there is not", WSAEINVAL, !WSAStringToAddressA((char *)"1.2.3.4", 77, NULL, (void *)&to, &n));

    struct sockaddr_in a = loopback(0), other = {.sin_family = 77};
    char text[80];
    DWORD room = sizeof text;
    GIVES("an address of no bytes", WSAEINVAL, !WSAAddressToStringA((void *)&a, 0, NULL, text, &room));
    GIVES("one of too few", WSAEFAULT, !WSAAddressToStringA((void *)&a, 8, NULL, text, &room));
    GIVES("one of another family", WSAEINVAL, !WSAAddressToStringA((void *)&other, 8, NULL, text, &room));

    // Only the wide form says why. What was read before the text went wrong stays.
    unsigned char ip[16];
    WSASetLastError(777);
    check(!inet_pton(AF_INET, "1.2.3", ip) && WSAGetLastError() == 777, "S-text inet_pton's last error");
    check(!InetPtonW(AF_INET, L"1.2.3", ip) && WSAGetLastError() == WSAEINVAL, "S-text InetPton's last error");
    memset(ip, 7, sizeof ip);
    check(!inet_pton(AF_INET, "1.2.3.4x", ip) && !memcmp(ip, "\1\2\3\4\7", 5), "S-text an address with more behind it");
    check(inet_addr(" ") == 0 && inet_addr("") == INADDR_NONE, "S-text inet_addr of a space");
}

static void s_refused(void) {
    struct sockaddr_in a;
    closesocket(listener(&a));
    SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
    nonblocking(s);
    connect(s, (struct sockaddr *)&a, sizeof a);
    WSAPOLLFD p = {s, POLLWRNORM, 0};
    check(WSAPoll(&p, 1, 10000) == 1 && p.revents == (POLLERR | POLLHUP | POLLWRNORM), "S-refused");
    closesocket(s);
}

// ---------------------------------------------------------------- names

static void n_entries(void) {
    static const struct {
        const char *node, *service;
        int flags, type, protocol;
        const char *gives;
    } ASKED[] = {
        {"127.0.0.1", "80", 0, 0, 0, "0 (4 2 0 0 80)"},
        {"127.0.0.1", "80", 0, SOCK_STREAM, 0, "0 (4 2 1 0 80)"},
        {"127.0.0.1", "80", 0x10010, SOCK_STREAM, 6, "0 (4 2 1 6 80)"},
        {"127.0.0.1", "80", 0, SOCK_STREAM, 17, "0 (4 2 1 17 80)"},
        {"127.0.0.1", "80", 0, 0, 99, "0 (4 2 0 99 80)"},
        {"127.0.0.1", "80", 0, 99, 0, "10044"},
        {"127.0.0.1", "HTTP", 0, 0, 0, "0 (4 2 1 0 80)"},
        {"127.0.0.1", "http", 0, SOCK_DGRAM, 0, "10109"},
        {"127.0.0.1", "tftp", 0, 0, 0, "0 (4 2 2 0 69)"},
        {"127.0.0.1", "domain", 0, 0, 0, "0 (4 2 0 0 53)"},
        {"127.0.0.1", "nosuchservice", 0, 0, 0, "10109"},
        {"127.0.0.1", "http", AI_NUMERICSERV, 0, 0, "11001"},
        {"127.0.0.1", " +80", 0, 0, 0, "0 (4 2 0 0 80)"},
        {"127.0.0.1", "80 ", 0, 0, 0, "10109"},
        {"127.0.0.1", "", 0, 0, 0, "0 (4 2 0 0 0)"},
        {"[::1]", "80", AI_NUMERICHOST, 0, 0, "0 (4 23 0 0 80)"},
        {"127.1", "80", AI_NUMERICHOST, 0, 0, "0 (4 2 0 0 80)"},
        {"127.0.0.1 ", "80", AI_NUMERICHOST, 0, 0, "11001"},
        {NULL, "80", 0, SOCK_STREAM, 0, "0 (0 23 1 0 80) (0 2 1 0 80)"},
        {NULL, "80", AI_PASSIVE, SOCK_STREAM, 0, "0 (0 23 1 0 80) (0 2 1 0 80)"},
        {"localhost", "80", 0, 0, 0, "0 (0 23 0 0 80) (0 2 0 0 80)"},
    };
    for (int i = 0; i < (int)(sizeof ASKED / sizeof *ASKED); i++) {
        ADDRINFOA hints = {.ai_flags = ASKED[i].flags, .ai_socktype = ASKED[i].type, .ai_protocol = ASKED[i].protocol}, *r = NULL;
        char gives[256];
        int at = sprintf(gives, "%d", getaddrinfo(ASKED[i].node, ASKED[i].service, &hints, &r));
        for (ADDRINFOA *e = r; e && at < 200; e = e->ai_next)
            at += sprintf(gives + at, " (%d %d %d %d %d)", e->ai_flags, e->ai_family, e->ai_socktype, e->ai_protocol,
                          ntohs(((struct sockaddr_in *)e->ai_addr)->sin_port));
        if (r)
            freeaddrinfo(r);
        if (strcmp(gives, ASKED[i].gives)) {
            printf("  %s %s, flags 0x%X, type %d, protocol %d: %s\n", ASKED[i].node ? ASKED[i].node : "NULL", ASKED[i].service, ASKED[i].flags,
                   ASKED[i].type, ASKED[i].protocol, gives);
            check(0, "N-entries");
        }
    }
}

static void n_numbers(void) {
    part = "N-numbers";
    static const struct {
        const char *node, *service;
        int flags, family, error;
        const char *name;
        int is, port;
    } ASKED[] = {
        {"127.0.0.1", "http", AI_CANONNAME, 0, 0, "127.0.0.1:80", AI_NUMERICHOST, 80},
        {"127.0.0.1", NULL, AI_CANONNAME, 0, 0, "127.0.0.1", AI_NUMERICHOST, 0},
        {"0x7f.1", "80", AI_CANONNAME | AI_NUMERICHOST, 0, 0, "127.0.0.1:80", AI_NUMERICHOST, 80},
        {"::1", "80", AI_CANONNAME | AI_NUMERICHOST, 0, 0, "[::1]:80", AI_NUMERICHOST, 80},
        {"::1", NULL, AI_CANONNAME, 0, 0, "::1", AI_NUMERICHOST, 0},
        {"127.0.0.1", "80", AI_V4MAPPED, AF_INET6, 0, NULL, 0, 80},
        {"127.0.0.1", NULL, 0, AF_INET6, WSAHOST_NOT_FOUND},
        {"", NULL, AI_NUMERICHOST, 0, WSAHOST_NOT_FOUND},
        {"0x7f.1", NULL, 0, 0, WSAHOST_NOT_FOUND},
        {NULL, "80", AI_CANONNAME, 0, WSAEINVAL},
        {NULL, "nosuchservice", AI_CANONNAME, 77, WSAEINVAL},
        {NULL, NULL, 0, 77, WSAHOST_NOT_FOUND},
    };
    for (int i = 0; i < (int)(sizeof ASKED / sizeof *ASKED); i++) {
        ADDRINFOA hints = {.ai_flags = ASKED[i].flags, .ai_family = ASKED[i].family}, *r = NULL;
        int e = getaddrinfo(ASKED[i].node, ASKED[i].service, &hints, &r);
        const char *name = r && r->ai_canonname ? r->ai_canonname : "";
        if (e != ASKED[i].error || strcmp(name, ASKED[i].name ? ASKED[i].name : "")
            || (r && (r->ai_flags != ASKED[i].is || r->ai_next || ntohs(((struct sockaddr_in *)r->ai_addr)->sin_port) != ASKED[i].port))) {
            printf("  %s %s, flags 0x%X, family %d: %d %s\n", ASKED[i].node ? ASKED[i].node : "NULL", ASKED[i].service ? ASKED[i].service : "NULL",
                   ASKED[i].flags, ASKED[i].family, e, name);
            check(0, part);
        }
        if (r)
            freeaddrinfo(r);
    }
    // No name is given to a number in one of the older forms, by any call.
    check(!gethostbyname("0x7f.1"), "N-numbers gethostbyname of an older form");

    // A name space that there is not knows no name, and a number needs none.
    enum { NOWHERE = 99 };
    ADDRINFOEXW h = {.ai_family = AF_INET}, *r = NULL;
    GIVES("a number in no name space", 0, !WSAGetLastError() && !GetAddrInfoExW(L"127.0.0.1", NULL, NOWHERE, NULL, &h, &r, NULL, NULL, NULL, NULL));
    FreeAddrInfoExW(r);
    h.ai_family = AF_UNSPEC;
    GIVES("the same of no family", WSASERVICE_NOT_FOUND, !GetAddrInfoExW(L"127.0.0.1", NULL, NOWHERE, NULL, &h, &r, NULL, NULL, NULL, NULL));
    GIVES("a name there", WSASERVICE_NOT_FOUND, !GetAddrInfoExW(L"localhost", NULL, NOWHERE, NULL, &h, &r, NULL, NULL, NULL, NULL));

    // A limit is for a lookup that the caller does not wait for.
    static struct timeval LIMITS[] = {{5, 0}, {0, 0}, {-1, 0}, {0, -1}, {1, -1}};
    for (int i = 0; i < 5; i++) {
        OVERLAPPED ov = {.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL)};
        r = NULL;
        GIVES("a limit alone", WSAEINVAL, !GetAddrInfoExW(L"localhost", NULL, NS_DNS, NULL, NULL, &r, &LIMITS[i], NULL, NULL, NULL));
        GIVES("a limit", i ? WSAEINVAL : WSA_IO_PENDING, !GetAddrInfoExW(L"localhost", NULL, NS_DNS, NULL, NULL, &r, &LIMITS[i], &ov, NULL, NULL));
        if (!i) {
            WaitForSingleObject(ov.hEvent, 10000);
            check(!ov.Internal && r, "N-numbers a lookup with a limit");
            FreeAddrInfoExW(r);
        }
        CloseHandle(ov.hEvent);
    }

    // The connect calls take any.
    struct sockaddr_in a;
    SOCKET l = listener(&a);
    SOCKET_ADDRESS_LIST list = {1, {{(struct sockaddr *)&a, sizeof a}}};
    for (int i = 1; i < 5; i++) {
        SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
        GIVES("WSAConnectByList", 0, WSAConnectByList(s, &list, NULL, NULL, NULL, NULL, &LIMITS[i], NULL));
        closesocket(s);
    }
    closesocket(l);
}

static void n_room(void) {
    enum { NUMBERS = NI_NUMERICHOST | NI_NUMERICSERV };
    // The names of services are Windows' own, not all that there are.
    static const struct {
        int port, flags;
        const char *is;
    } SERVICES[] = {{80, 0, "http"}, {118, 0, "sqlserv"}, {133, 0, "133"}, {69, 0, "69"}, {69, NI_DGRAM, "tftp"}, {80, NI_NUMERICSERV, "80"}};
    for (int i = 0; i < (int)(sizeof SERVICES / sizeof *SERVICES); i++) {
        struct sockaddr_in at = loopback(htons(SERVICES[i].port));
        char name[32] = "";
        getnameinfo((struct sockaddr *)&at, sizeof at, NULL, 0, name, sizeof name, SERVICES[i].flags);
        if (strcmp(name, SERVICES[i].is)) {
            printf("  port %d is %s\n", SERVICES[i].port, name);
            check(0, "N-room the name of a service");
        }
    }
    struct sockaddr_in a = loopback(htons(80));
    struct sockaddr *at = (struct sockaddr *)&a;
    char host[16], service[4];
    WCHAR wide[16], wide_service[4];
    memset(host, 'x', sizeof host);
    memset(service, 'x', sizeof service);
    check(getnameinfo(at, sizeof a, host, 5, service, 4, NUMBERS) == ERROR_INSUFFICIENT_BUFFER, "N-room a host");
    check(!memcmp(host, "127.0xxx", 8) && service[0] == 'x', "N-room what fits of a host");
    check(getnameinfo(at, sizeof a, host, 16, service, 2, NUMBERS) == ERROR_INSUFFICIENT_BUFFER, "N-room a service");
    check(!strcmp(host, "127.0.0.1") && !memcmp(service, "80xx", 4), "N-room what fits of a service");
    check(GetNameInfoW(at, sizeof a, wide, 5, wide_service, 4, NUMBERS) == WSAEFAULT, "N-room a wide host");
    wide_service[2] = 'x';
    check(GetNameInfoW(at, sizeof a, wide, 16, wide_service, 2, NUMBERS) == ERROR_INSUFFICIENT_BUFFER, "N-room a wide service");
    check(!wcscmp(wide, L"127.0.0.1") && !memcmp(wide_service, L"80x", 6), "N-room what fits of a wide service");
    check(!getnameinfo(at, sizeof a, host, 10, service, 3, NUMBERS | NI_NAMEREQD | 0x100), "N-room enough, and flags that say nothing");
    check(!inet_ntop(AF_INET, &a.sin_addr, host, 9) && WSAGetLastError() == WSAEINVAL, "N-room inet_ntop");
    check(!InetNtopW(AF_INET, &a.sin_addr, NULL, 64) && WSAGetLastError() == WSAEINVAL, "N-room InetNtopW");
}

static void s_listener(void) {
    struct sockaddr_in a;
    SOCKET l = listener(&a);
    check(shutdown(l, SD_SEND) == SOCKET_ERROR && WSAGetLastError() == WSAENOTCONN, "S-listener shutdown of the sending side");
    check(shutdown(l, SD_RECEIVE) == SOCKET_ERROR && WSAGetLastError() == WSAENOTCONN, "S-listener of the receiving side");
    check(shutdown(l, SD_BOTH) == SOCKET_ERROR && WSAGetLastError() == WSAENOTCONN, "S-listener of both");
    check(WSARecvDisconnect(l, NULL) == SOCKET_ERROR && WSAGetLastError() == WSAENOTCONN, "S-listener WSARecvDisconnect");
    SOCKET c = client(&a);
    nonblocking(l);
    Sleep(50);
    SOCKET s = accept(l, NULL, NULL);
    check(s != INVALID_SOCKET, "S-listener listens on");
    closesocket(s);
    closesocket(c);
    closesocket(l);
}

static void n_begin(void) {
    static GUID hostname = {0x0002A800, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
    WSAQUERYSETW q = {0};
    q.dwSize = sizeof q;
    q.lpServiceClassId = &hostname;
    q.dwNameSpace = NS_DNS;
    HANDLE h = NULL;
    DWORD code = 0;
    for (int i = 0; i < 300; i++)
        FAULT_CODE(code, WSALookupServiceBeginW(&q, LUP_RETURN_NAME, nowhere));
    (void)code;
    check(WSALookupServiceBeginW(&q, LUP_RETURN_NAME, &h) == 0, "N-begin");
    if (h)
        WSALookupServiceEnd(h);
}

static int found(ADDRINFOEXW *r) {
    int ok = r && r->ai_addr && ((struct sockaddr_in *)r->ai_addr)->sin_addr.s_addr == htonl(INADDR_LOOPBACK);
    if (r)
        FreeAddrInfoExW(r);
    return ok;
}

static void n_handle(void) {
    OVERLAPPED ov;
    ADDRINFOEXW *r = NULL;
    DWORD code = 0;
    for (int i = 0; i < 300; i++) {
        memset(&ov, 0, sizeof ov);
        FAULT_CODE(code, GetAddrInfoExW(L"127.0.0.1", NULL, NS_DNS, NULL, NULL, &r, NULL, &ov, NULL, nowhere));
    }
    (void)code;
    memset(&ov, 0, sizeof ov);
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    r = NULL;
    int e = GetAddrInfoExW(L"127.0.0.1", NULL, NS_DNS, NULL, NULL, &r, NULL, &ov, NULL, NULL);
    check(e == WSA_IO_PENDING || !e, "N-handle the next lookup");
    if (e == WSA_IO_PENDING)
        check(WaitForSingleObject(ov.hEvent, 3000) == WAIT_OBJECT_0, "N-handle it ends");
    if (e == WSA_IO_PENDING || !e)
        check(found(r), "N-handle its answer");
    CloseHandle(ov.hEvent);
}

// The mingw headers leave it out.
WINSOCK_API_LINKAGE INT WSAAPI GetAddrInfoExOverlappedResult(LPOVERLAPPED overlapped);

static int lookup(const WCHAR *name, OVERLAPPED *ov, HANDLE event, ADDRINFOEXW **r) {
    ADDRINFOEXW hints = {0};
    hints.ai_family = AF_INET;
    memset(ov, 0, sizeof *ov);
    ov->hEvent = event;
    *r = NULL;
    return GetAddrInfoExW(name, NULL, NS_DNS, NULL, &hints, r, NULL, ov, NULL, NULL);
}

static void n_number(void) {
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    OVERLAPPED ov;
    ADDRINFOEXW *r;
    check(lookup(L"127.0.0.1", &ov, event, &r) == 0, "N-number no waiting");
    check(found(r), "N-number its answer");
    check(WaitForSingleObject(event, 50) == WAIT_TIMEOUT, "N-number no event");
    CloseHandle(event);
}

static void n_event(void) {
    HANDLE own = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < 20; i++) {
        OVERLAPPED ov;
        ADDRINFOEXW *r;
        ResetEvent(own);
        check(lookup(L"localhost", &ov, own, &r) == WSA_IO_PENDING, "N-event is pending");
        check(WaitForSingleObject(own, 3000) == WAIT_OBJECT_0 && !GetAddrInfoExOverlappedResult(&ov), "N-event is set");
        check(found(r), "N-event its answer");
    }
    CloseHandle(own);
}

// A query of `name`, which is this computer's.
static HANDLE begins(const WCHAR *name) {
    static GUID address = {0x0002A803, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
    WSAQUERYSETW q = {0};
    HANDLE h = NULL;
    q.dwSize = sizeof q;
    q.lpServiceClassId = &address;
    q.dwNameSpace = NS_DNS;
    q.lpszServiceInstanceName = (WCHAR *)name;
    return WSALookupServiceBeginW(&q, LUP_RETURN_NAME | LUP_RES_SERVICE, &h) ? NULL : h;
}

static WCHAR longer[220];
static HANDLE query, touched, replaced;
static BYTE *result;
static int again;

static DWORD WINAPI replaces(void *p) {
    (void)p;
    WaitForSingleObject(touched, INFINITE);
    WSALookupServiceEnd(query);
    // Others come and go until one gets the handle, or it is not used again.
    HANDLE other[20] = {0};
    unsigned random = 1;
    for (int i = 0; i < 500 && !again; i++) {
        random = random * 1103515245 + 12345;
        HANDLE *h = &other[(random >> 16) % 20];
        if (*h)
            WSALookupServiceEnd(*h);
        *h = *h ? NULL : begins(random & 0x100 ? longer : L"localhost.");
        again = *h == query;
    }
    SetEvent(replaced);
    return 0;
}

// The first touch of the result lets the other thread go on.
static LONG CALLBACK touches(EXCEPTION_POINTERS *p) {
    DWORD old;
    EXCEPTION_RECORD *r = p->ExceptionRecord;
    if (r->ExceptionCode != EXCEPTION_ACCESS_VIOLATION || (BYTE *)r->ExceptionInformation[1] - result >= 4096ULL)
        return EXCEPTION_CONTINUE_SEARCH;
    SetEvent(touched);
    WaitForSingleObject(replaced, 1000);
    VirtualProtect(result, 4096, PAGE_READWRITE, &old);
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void n_again(void) {
    static const WCHAR number[] = L"127.0.0.1";
    // Not every host knows names below localhost; "localhost." is longer too.
    for (int i = 0; i < 190; i++)
        longer[i] = i % 50 == 49 ? L'.' : L'a';
    wcscpy(longer + 190, L".localhost");
    touched = CreateEventW(NULL, TRUE, FALSE, NULL);
    replaced = CreateEventW(NULL, TRUE, FALSE, NULL);
    result = VirtualAlloc(NULL, 4096, MEM_COMMIT, PAGE_READWRITE);
    query = begins(number);
    check(query != NULL, "N-again begin");
    DWORD need = 0, len, old;
    check(WSALookupServiceNextW(query, LUP_RETURN_NAME, &need, NULL) == SOCKET_ERROR && need > sizeof(WSAQUERYSETW), "N-again the size");
    CloseHandle(CreateThread(NULL, 0, replaces, NULL, 0, NULL));
    AddVectoredExceptionHandler(1, touches);
    VirtualProtect(result, 4096, PAGE_NOACCESS, &old);
    WSASetLastError(0);
    int r = WSALookupServiceNextW(query, LUP_RETURN_NAME, (len = need, &len), (WSAQUERYSETW *)result);
    int e = r ? WSAGetLastError() : 0;
    VirtualProtect(result, 4096, PAGE_READWRITE, &old);
    // Of the query that was there when it began, or none.
    WSAQUERYSETW *q = (WSAQUERYSETW *)result;
    printf("observe N-again: the handle is %s, error %d\n", again ? "used again" : "another", e);
    check(r || (q->lpszServiceInstanceName && !wcscmp(q->lpszServiceInstanceName, number)), "N-again one answer");
    check(!r || e != WSAEFAULT || len > need, "N-again the size needed now");
    check(HeapValidate(GetProcessHeap(), 0, NULL), "N-again the heap");
}

static SIZE_T heap_blocks(void) {
    PROCESS_HEAP_ENTRY e = {0};
    SIZE_T n = 0;
    while (HeapWalk(GetProcessHeap(), &e))
        n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    return n;
}

// A call with a good name and a bad one.
static void two_names(int which, SOCKET s, char *name, WCHAR *wide) {
    struct addrinfo *a;
    ADDRINFOW *w;
    ADDRINFOEXA *xa;
    ADDRINFOEXW *xw;
    switch (which) {
    case 0: getaddrinfo(name, nowhere, NULL, &a); break;
    case 1: GetAddrInfoW(wide, nowhere, NULL, &w); break;
    case 2: GetAddrInfoExA(name, nowhere, NS_DNS, NULL, NULL, &xa, NULL, NULL, NULL, NULL); break;
    case 3: GetAddrInfoExW(wide, nowhere, NS_DNS, NULL, NULL, &xw, NULL, NULL, NULL, NULL); break;
    case 4: getservbyname(name, nowhere); break;
    case 5: WSAConnectByNameA(s, name, nowhere, NULL, NULL, NULL, NULL, NULL, NULL); break;
    case 6: WSAConnectByNameW(s, wide, nowhere, NULL, NULL, NULL, NULL, NULL, NULL); break;
    case 7: WSAAsyncGetServByName(NULL, 0, name, nowhere, NULL, 0); break;
    case 8: { // a good name, and a list of protocols that is not there
        static GUID hostname = {0x0002A800, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
        WSAQUERYSETW q = {.dwSize = sizeof q, .lpszServiceInstanceName = wide, .lpServiceClassId = &hostname,
                          .dwNameSpace = NS_DNS, .dwNumberOfProtocols = 100, .lpafpProtocols = nowhere};
        HANDLE h;
        WSALookupServiceBeginW(&q, LUP_RETURN_NAME, &h);
        break;
    }
    }
}

static void n_texts(void) {
    static WCHAR wide[4000];
    static char narrow[4000];
    static const char *const NAMES[] = {"getaddrinfo", "GetAddrInfoW", "GetAddrInfoExA", "GetAddrInfoExW",
                                        "getservbyname", "WSAConnectByNameA", "WSAConnectByNameW",
                                        "WSAAsyncGetServByName", "WSALookupServiceBeginW"};
    SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
    for (int i = 0; i < 3999; i++)
        wide[i] = narrow[i] = 'a';
    for (int which = 0; which < 9; which++) {
        SIZE_T before = 0;
        for (int i = 0; i < 220; i++) {
            DWORD code = 0;
            if (i == 20)
                before = heap_blocks();
            FAULT_CODE(code, two_names(which, s, narrow, wide));
            (void)code;
        }
        SIZE_T after = heap_blocks();
        if (after > before + 20) {
            printf("  %s: 200 calls leave %u blocks\n", NAMES[which], (unsigned)(after - before));
            check(0, "N-texts");
        }
    }
    closesocket(s);
}

// ---------------------------------------------------------------- windows

#define SOCKET_MESSAGE (WM_USER + 1)
#define NAME_MESSAGE (WM_USER + 2)

static HWND window(void) {
    return CreateWindowExW(0, L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
}

// The next `message` within `ms`.
static int comes(UINT message, DWORD ms, MSG *m) {
    DWORD start = GetTickCount();
    for (;;) {
        while (PeekMessageW(m, NULL, 0, 0, PM_REMOVE))
            if (m->message == message)
                return 1;
        if (GetTickCount() - start > ms)
            return 0;
        MsgWaitForMultipleObjects(0, NULL, FALSE, 20, QS_ALLINPUT);
    }
}

static void a_failed(void) {
    HWND w = window();
    for (int how = 0; how < 3; how++) {
        SOCKET c, s;
        MSG m;
        pair(&c, &s);
        check(!WSAAsyncSelect(s, w, SOCKET_MESSAGE, FD_READ), "A-failed select");
        WSAEVENT e = WSACreateEvent();
        int error;
        if (how == 0)
            error = WSAEventSelect(s, (HANDLE)(ULONG_PTR)0x7FF0, FD_READ) ? WSAGetLastError() : 0;
        else if (how == 1)
            error = WSAEventSelect(s, e, 0x40000000) ? WSAGetLastError() : 0;
        else
            error = WSAAsyncSelect(s, (HWND)(ULONG_PTR)0x7FF0, SOCKET_MESSAGE, FD_READ) ? WSAGetLastError() : 0;
        check(error == (how == 0 ? WSAENOTSOCK : WSAEINVAL), "A-failed refused");
        send(c, "x", 1, 0);
        int came = comes(SOCKET_MESSAGE, how == 2 ? 2000 : 200, &m);
        check(came == (how == 2), "A-failed the messages");
        closesocket(c);
        closesocket(s);
        WSACloseEvent(e);
    }
    DestroyWindow(w);
}

static const struct {
    const char *name;
    void (*run)(void);
} CHECKS[] = {
    {"O-number", o_number}, {"O-order", o_order}, {"O-stream", o_stream}, {"O-shutdown", o_shutdown},
    {"O-routines", o_routines}, {"O-event", o_event}, {"O-thread", o_thread}, {"O-bind", o_bind},
    {"O-plain", o_plain}, {"O-ends", o_ends}, {"O-gone", o_gone}, {"O-datagram", o_datagram},
    {"O-block", o_block}, {"O-watch", o_watch}, {"O-loader", o_loader}, {"S-duplicate", s_duplicate},
    {"S-accept", s_accept}, {"S-fromlen", s_fromlen}, {"S-condition", s_condition}, {"S-cleanup", s_cleanup},
    {"S-options", s_options}, {"S-flags", s_flags}, {"S-arguments", s_arguments}, {"S-refused", s_refused},
    {"S-state", s_state}, {"S-mark", s_mark}, {"S-poll", s_poll}, {"S-text", s_text}, {"N-numbers", n_numbers},
    {"S-listener", s_listener}, {"N-entries", n_entries}, {"N-room", n_room}, {"N-begin", n_begin}, {"N-handle", n_handle},
    {"N-again", n_again}, {"N-number", n_number}, {"N-event", n_event}, {"A-failed", a_failed},
    // Asked for by name only: Windows keeps a block for each such call of the narrow functions, and its
    // WSAAsyncGetServByName reads the text on another thread and ends the process (run B18).
    {"N-texts", n_texts},
};

// The check `name` in a process of its own: how many of its lines fail.
static int alone(const char *name) {
    char self[MAX_PATH], line[MAX_PATH + 32];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    sprintf(line, "\"%s\" %s", self, name);
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 1;
    if (!CreateProcessA(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi))
        return 1;
    if (WaitForSingleObject(pi.hProcess, 30000) != WAIT_OBJECT_0) {
        printf("FAIL %s never ends\n", name);
        TerminateProcess(pi.hProcess, 1);
        WaitForSingleObject(pi.hProcess, 5000);
    }
    GetExitCodeProcess(pi.hProcess, &code);
    if (code > 100)
        printf("FAIL %s ends with 0x%lX\n", name, code);
    fflush(stdout);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return code != 0;
}

int main(int argc, char **argv) {
    enum { NAMED = sizeof CHECKS / sizeof *CHECKS, ALL = NAMED - 1 };
    if (argc < 2) {
        int bad = 0;
        for (int i = 0; i < ALL; i++)
            bad += alone(CHECKS[i].name);
        printf("m11_socket_edges %s, %d of %d parts\n", bad ? "failed" : "ok", ALL - bad, ALL);
        return bad;
    }
    WSADATA d;
    nowhere = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS);
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
    check(!WSAStartup(MAKEWORD(2, 2), &d), "WSAStartup");
    for (int i = 0; i < NAMED; i++)
        if (!strcmp(argv[1], CHECKS[i].name))
            CHECKS[i].run();
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), failures);
}
