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
//                     (inferred: Windows looks it up in the call)
//   check O-thread    the receives of a thread end with it (Learn, WSARecv), and
//                     nothing is written afterwards
//   check O-bind      closesocket with a receive pending leaves the port free
//   check O-plain     a recv behind a pending overlapped receive waits its turn
//   check S-once      what WSADuplicateSocket gave makes one socket (Learn), of
//                     two threads too
//   check S-accept    an accept whose address cannot be written loses neither the
//                     connection nor a handle
//   check S-fromlen   a recvfrom without room for the sender leaves the datagram
//                     (inferred)
//   check S-fault     WSADuplicateSocket to a bad pointer leaves no handle
//   check S-condition a condition function that an exception leaves costs no
//                     connection and no later WSAAccept (inferred)
//   check N-begin     WSALookupServiceBegin with a bad pointer leaves no query
//   check N-next      a result that cannot be written stays for the next call
//                     (inferred)
//   check N-handle    GetAddrInfoExW with a bad lpHandle leaves no lookup
//   check N-event     as O-event, of GetAddrInfoExW
//   check W-enum      WSAEnumNetworkEvents with a bad pointer keeps the record
//                     (inferred)
//   check A-failed    a WSAEventSelect that fails leaves WSAAsyncSelect as it was
//                     (inferred)
//   check A-buffer    a request whose buffer cannot be written brings WSAEFAULT
//                     (Learn), and the next one its answer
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

static int post(SOCKET s, char *buf, int len, WSAOVERLAPPED *ov, HANDLE event) {
    WSABUF b = {len, buf};
    DWORD n, flags = 0;
    memset(ov, 0, sizeof *ov);
    ov->hEvent = event;
    int r = WSARecv(s, &b, 1, &n, &flags, ov, NULL);
    return r == 0 || WSAGetLastError() == WSA_IO_PENDING;
}

// ---------------------------------------------------------------- overlapped

static void o_number(void) {
    int stolen = 0, same = 0, unanswered = 0;
    struct sockaddr_in a;
    SOCKET l = listener(&a);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < 100; i++) {
        SOCKET c1 = client(&a), s1 = accept(l, NULL, NULL);
        SOCKET c2 = client(&a);
        send(c2, "fresh", 5, 0);
        static char old[8], now[8];
        WSAOVERLAPPED ov;
        memset(old, 0, sizeof old);
        ResetEvent(event);
        post(s1, old, sizeof old, &ov, event);
        closesocket(s1);
        SOCKET s2 = accept(l, NULL, NULL);
        same += s1 == s2;
        limit(s2, 500);
        int n = recv(s2, now, sizeof now, 0);
        if (n != 5) {
            stolen++;
            shutdown(c2, SD_SEND);
        }
        closesocket(s2);
        if (WaitForSingleObject(event, 5000) != WAIT_OBJECT_0)
            unanswered++;
        closesocket(c1);
        closesocket(c2);
        if (stolen > 2 || unanswered)
            break;
    }
    if (stolen || unanswered)
        printf("  %d of %d new sockets lost their data to an old call; %d calls never ended\n", stolen, same, unanswered);
    check(same && !stolen && !unanswered, "O-number");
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
        if (i == 0)
            check(ov[0].Internal == 0x103, "O-stream the first send is pending");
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
    check(ov.Internal == 0x103, "O-shutdown the send is pending");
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
        while (bind(u, (struct sockaddr *)&a, sizeof a)) {
            busy++;
            Sleep(1);
        }
        if (WaitForSingleObject(event, 2000) != WAIT_OBJECT_0) {
            unended++;
            break;
        }
    }
    if (busy)
        printf("  the port was in use %d times in %d rounds\n", busy, rounds);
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

// ---------------------------------------------------------------- sockets

static WSAPROTOCOL_INFOW given;
static volatile LONG turn, done;
static SOCKET theirs;
#define ROUNDS 5000

static SOCKET from_given(void) {
    WSAPROTOCOL_INFOW copy = given;
    return WSASocketW(FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, &copy, 0, 0);
}

static DWORD WINAPI takes_too(void *p) {
    (void)p;
    for (LONG i = 1; i <= ROUNDS; i++) {
        while (turn != i)
            YieldProcessor();
        theirs = from_given();
        InterlockedExchange(&done, i);
    }
    return 0;
}

static void s_once(void) {
    SOCKET s = socket(AF_INET, SOCK_DGRAM, 0);
    check(!WSADuplicateSocketW(s, GetCurrentProcessId(), &given), "S-once given");
    SOCKET one = WSASocketW(FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, &given, 0, 0);
    SOCKET two = WSASocketW(FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, &given, 0, 0);
    check(one != INVALID_SOCKET && two == INVALID_SOCKET, "S-once the second gets none");
    closesocket(one);
    HANDLE t = CreateThread(NULL, 0, takes_too, NULL, 0, NULL);
    int both = 0, none = 0;
    for (LONG i = 1; i <= ROUNDS; i++) {
        WSADuplicateSocketW(s, GetCurrentProcessId(), &given);
        InterlockedExchange(&turn, i);
        SOCKET mine = from_given();
        while (done != i)
            YieldProcessor();
        both += mine != INVALID_SOCKET && theirs != INVALID_SOCKET;
        none += mine == INVALID_SOCKET && theirs == INVALID_SOCKET;
        if (mine != INVALID_SOCKET)
            closesocket(mine);
        if (theirs != INVALID_SOCKET && theirs != mine)
            closesocket(theirs);
    }
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    if (both || none)
        printf("  %d of %d sockets given twice, %d never\n", both, ROUNDS, none);
    check(!both && !none, "S-once of two threads");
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
        DWORD code = 0;
        int len = sizeof peer;
        FAULT_CODE(code, s = ws ? WSAAccept(l, nowhere, &len, NULL, 0) : accept(l, nowhere, &len));
        (void)code; // A fault here, WSAEFAULT on Windows (Learn).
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

static void s_fault(void) {
    SOCKET s = socket(AF_INET, SOCK_DGRAM, 0);
    DWORD before = handles(), a = 0, w = 0;
    for (int i = 0; i < 10; i++) {
        FAULT_CODE(w, WSADuplicateSocketW(s, GetCurrentProcessId(), nowhere));
        FAULT_CODE(a, WSADuplicateSocketA(s, GetCurrentProcessId(), nowhere));
    }
    (void)a, (void)w;
    DWORD after = handles();
    if (after != before)
        printf("  %ld handles are left\n", (long)(after - before));
    check(after == before, "S-fault");
    closesocket(s);
}

static int CALLBACK faults(LPWSABUF caller, LPWSABUF data, LPQOS s, LPQOS g, LPWSABUF callee, LPWSABUF answer,
                           GROUP *group, DWORD_PTR given) {
    (void)caller, (void)data, (void)s, (void)g, (void)callee, (void)answer, (void)group;
    if (given)
        *(volatile int *)given = 1;
    return CF_ACCEPT;
}

static void s_condition(void) {
    struct sockaddr_in a;
    SOCKET l = listener(&a), s = INVALID_SOCKET;
    DWORD before = handles(), code = 0;
    for (int i = 0; i < 80; i++) {
        SOCKET c = client(&a);
        FAULT_CODE(code, s = WSAAccept(l, NULL, NULL, faults, (DWORD_PTR)nowhere));
        closesocket(c);
    }
    check(code == EXCEPTION_ACCESS_VIOLATION && s == INVALID_SOCKET, "S-condition the exception comes through");
    SOCKET c = client(&a);
    s = WSAAccept(l, NULL, NULL, faults, 0);
    check(s != INVALID_SOCKET, "S-condition the next WSAAccept");
    if (s != INVALID_SOCKET)
        closesocket(s);
    closesocket(c);
    DWORD after = handles();
    if (after != before)
        printf("  %ld handles are left\n", (long)(after - before));
    check(after == before, "S-condition no connection is left");
    closesocket(l);
}

// ---------------------------------------------------------------- names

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

static void n_next(void) {
    static GUID hostname = {0x0002A800, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
    static _Alignas(16) char out[2048];
    WSAQUERYSETW q = {0};
    q.dwSize = sizeof q;
    q.lpServiceClassId = &hostname;
    q.dwNameSpace = NS_DNS;
    HANDLE h = NULL;
    check(!WSALookupServiceBeginW(&q, LUP_RETURN_NAME, &h), "N-next begin");
    DWORD code = 0, len = sizeof out;
    FAULT_CODE(code, WSALookupServiceNextW(h, 0, &len, nowhere));
    (void)code;
    len = sizeof out;
    check(!WSALookupServiceNextW(h, 0, &len, (WSAQUERYSETW *)out), "N-next the result is still there");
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

static void n_event(void) {
    int missed = 0, wrong = 0;
    HANDLE own = CreateEventW(NULL, TRUE, FALSE, NULL), other = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < 50; i++) {
        OVERLAPPED ov = {0};
        ADDRINFOEXW *r = NULL;
        ov.hEvent = own;
        ResetEvent(own);
        int e = GetAddrInfoExW(L"127.0.0.1", NULL, NS_DNS, NULL, NULL, &r, NULL, &ov, NULL, NULL);
        ov.hEvent = other;
        if (e != WSA_IO_PENDING && ++missed)
            continue;
        while (GetAddrInfoExOverlappedResult(&ov) == WSAEINPROGRESS)
            Sleep(0);
        missed += WaitForSingleObject(own, 50) != WAIT_OBJECT_0;
        found(r);
    }
    wrong = WaitForSingleObject(other, 0) == WAIT_OBJECT_0;
    if (missed || wrong)
        printf("  %d of 50 events missed%s\n", missed, wrong ? ", another one set" : "");
    check(!missed && !wrong, "N-event");
    CloseHandle(own);
    CloseHandle(other);
}

// ---------------------------------------------------------------- windows

static void w_enum(void) {
    SOCKET c, s;
    pair(&c, &s);
    WSAEVENT e = WSACreateEvent();
    check(!WSAEventSelect(s, e, FD_READ), "W-enum select");
    send(c, "x", 1, 0);
    check(WSAWaitForMultipleEvents(1, &e, FALSE, 3000, FALSE) == WSA_WAIT_EVENT_0, "W-enum the event");
    DWORD code = 0;
    FAULT_CODE(code, WSAEnumNetworkEvents(s, NULL, nowhere));
    (void)code;
    WSANETWORKEVENTS n = {0};
    check(!WSAEnumNetworkEvents(s, NULL, &n) && n.lNetworkEvents == FD_READ, "W-enum the record is still there");
    WSACloseEvent(e);
    closesocket(c);
    closesocket(s);
}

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
    SOCKET c, s;
    HWND w = window();
    pair(&c, &s);
    check(!WSAAsyncSelect(s, w, SOCKET_MESSAGE, FD_READ), "A-failed select");
    check(WSAEventSelect(s, (HANDLE)(ULONG_PTR)0x7FF0, FD_READ) == SOCKET_ERROR, "A-failed refused");
    send(c, "x", 1, 0);
    MSG m;
    check(comes(SOCKET_MESSAGE, 1000, &m) && m.wParam == s, "A-failed the message comes");
    closesocket(c);
    closesocket(s);
    DestroyWindow(w);
}

static void a_buffer(void) {
    HWND w = window();
    MSG m;
    static char buf[MAXGETHOSTSTRUCT];
    HANDLE t = WSAAsyncGetProtoByName(w, NAME_MESSAGE, "tcp", nowhere, sizeof buf);
    check(t && comes(NAME_MESSAGE, 3000, &m) && WSAGETASYNCERROR(m.lParam) == WSAEFAULT, "A-buffer refused");
    t = WSAAsyncGetProtoByName(w, NAME_MESSAGE, "tcp", buf, sizeof buf);
    check(t && comes(NAME_MESSAGE, 3000, &m) && !WSAGETASYNCERROR(m.lParam), "A-buffer the next one");
    check(((struct protoent *)buf)->p_proto == IPPROTO_TCP, "A-buffer its answer");
    DestroyWindow(w);
}

static const struct {
    const char *name;
    void (*run)(void);
} CHECKS[] = {
    {"O-number", o_number},   {"O-order", o_order},   {"O-stream", o_stream},
    {"O-shutdown", o_shutdown}, {"O-routines", o_routines}, {"O-event", o_event}, {"O-thread", o_thread}, {"O-bind", o_bind},
    {"O-plain", o_plain},   {"S-once", s_once},       {"S-accept", s_accept}, {"S-fromlen", s_fromlen},
    {"S-fault", s_fault},   {"S-condition", s_condition}, {"N-begin", n_begin}, {"N-next", n_next},
    {"N-handle", n_handle}, {"N-event", n_event},     {"W-enum", w_enum},     {"A-failed", a_failed},
    {"A-buffer", a_buffer},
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
    enum { ALL = sizeof CHECKS / sizeof *CHECKS };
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
    for (int i = 0; i < ALL; i++)
        if (!strcmp(argv[1], CHECKS[i].name))
            CHECKS[i].run();
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), failures);
}
