// level: crt
//
// M11, D1453, D1454: CancelIo and CancelIoEx on sockets, in both widths (the 32-bit
// program, m11_wow64_cancel_sockets.c, includes this file). Loopback only.
//
//   check C-pipe      both work on a pipe before ws2_32 is loaded, which they do not
//                     load, while it is loaded and once it is gone again
//   check C-one       CancelIoEx with an OVERLAPPED ends that receive with
//                     WSA_OPERATION_ABORTED, and the socket receives on
//   check C-all       CancelIoEx without one ends all, also another thread's
//   check C-thread    CancelIo ends no receive of another thread
//   check C-routine   the completion routine is told once, on the thread of the call,
//                     in its next alertable wait and not before
//   check C-none      nothing to cancel: ERROR_NOT_FOUND from CancelIoEx, success from
//                     CancelIo; a call that has ended keeps its results
//   check C-wrong     an OVERLAPPED that is none is only compared
//   check C-datagram  receives of datagrams
//
//   check C-send      the cancel of a send that waits resets the connection: the sends
//                     before it end with WSAECONNABORTED, the peer sees a reset (D1454)
//   check C-shutdown  the same with a shutdown behind the send
//   check C-closed    a socket that is closed is no handle (6)
//   check C-number    a cancel for a call on a closed socket leaves the calls of a new
//                     socket with its number alone
//   check C-race      a byte that comes while its receive is cancelled is received or
//                     still there, and the call ends once
//   check C-duplicate the calls of a socket through another handle of it (D1454)
//   check C-blocking  CancelIoEx without an OVERLAPPED ends a blocked recv and accept
//                     with WSAEINTR (D1454); CancelIo of another thread and
//                     CancelSynchronousIo do not
//
// Windows answers these so (runs B46 and B47, docs/m11-evidence/typed/). The others are
// minwine's own:
//   check C-behind    of several receives that wait on one stream only those end that
//                     were cancelled (Learn); on Windows the others end too
//   check C-partly    the send itself that is partly on its way, and a receive of its
//                     socket; Windows was not asked
//   check C-ends      with a thread its own calls end and no other's; on Windows the
//                     socket's others end too
//
// Lines "seen ..." are not checked: completion ports, and details.
//
// Self-checking (D49). With the argument "asked" the parts that hold on Windows, with
// "own" the others, with the name of a part only that one. Without one all of them,
// the own parts only told. It must not import ws2_32. Nothing waits without a limit.
#define _WIN32_WINNT 0x0A00
#define _WINSOCK_DEPRECATED_NO_WARNINGS
#include <winsock2.h>
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures, checks;
static const char *volatile part = "start";

static void check(int cond, const char *what) {
    checks++;
    if (!cond) {
        failures++;
        printf("FAIL %s: %s (error %lu)\n", part, what, GetLastError());
    }
    fflush(stdout);
}

#define FUNCTIONS(X)                                                                                                 \
    X(WSAStartup) X(WSACleanup) X(WSAGetLastError) X(socket) X(bind) X(listen) X(accept) X(connect) X(closesocket)     \
    X(getsockname) X(setsockopt) X(send) X(recv) X(sendto) X(shutdown) X(htonl) X(WSARecv) X(WSARecvFrom) X(WSASend)    \
    X(WSAGetOverlappedResult)
#define DECLARE(name) static __typeof__(&name) p_##name;
FUNCTIONS(DECLARE)

static HMODULE load(void) {
    HMODULE dll = LoadLibraryW(L"ws2_32.dll");
#define FIND(name) p_##name = (__typeof__(&name))(void *)GetProcAddress(dll, #name);
    FUNCTIONS(FIND)
    WSADATA d;
    check(p_WSAStartup(MAKEWORD(2, 2), &d) == 0, "WSAStartup");
    return dll;
}

static struct sockaddr_in loopback(void) {
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = p_htonl(INADDR_LOOPBACK);
    return a;
}

static void limit(SOCKET s, DWORD ms) {
    p_setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, (const char *)&ms, sizeof ms);
    p_setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, (const char *)&ms, sizeof ms);
}

// Another handle of the same socket.
static HANDLE duplicate(SOCKET s) {
    HANDLE h = NULL;
    DuplicateHandle(GetCurrentProcess(), (HANDLE)s, GetCurrentProcess(), &h, 0, FALSE, DUPLICATE_SAME_ACCESS);
    return h;
}

static SOCKET listener(struct sockaddr_in *a) {
    SOCKET l = p_socket(AF_INET, SOCK_STREAM, 0);
    int n = sizeof *a;
    *a = loopback();
    check(!p_bind(l, (struct sockaddr *)a, n) && !p_listen(l, 64) && !p_getsockname(l, (struct sockaddr *)a, &n),
          "a listening socket");
    return l;
}

static void join(SOCKET l, struct sockaddr_in *a, SOCKET *c, SOCKET *s) {
    *c = p_socket(AF_INET, SOCK_STREAM, 0);
    check(!p_connect(*c, (struct sockaddr *)a, sizeof *a), "connect");
    *s = p_accept(l, NULL, NULL);
    limit(*c, 2000);
    limit(*s, 2000);
}

static void pair(SOCKET *c, SOCKET *s) {
    struct sockaddr_in a;
    SOCKET l = listener(&a);
    join(l, &a, c, s);
    p_closesocket(l);
}

// An overlapped call. It is never freed: a DLL that forgets one may still write to it.
struct call {
    WSAOVERLAPPED ov;
    char buf[16];
};

static struct call *new_call(void) {
    struct call *c = calloc(1, sizeof *c);
    c->ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    return c;
}

static int is_pending(int r) {
    return r == SOCKET_ERROR && p_WSAGetLastError() == WSA_IO_PENDING;
}

static int receive(SOCKET s, struct call *c, LPWSAOVERLAPPED_COMPLETION_ROUTINE routine) {
    WSABUF b = {sizeof c->buf, c->buf};
    DWORD flags = 0;
    return p_WSARecv(s, &b, 1, NULL, &flags, &c->ov, routine);
}

static struct call *posted(SOCKET s) {
    struct call *c = new_call();
    check(is_pending(receive(s, c, NULL)), "the receive waits");
    return c;
}

static int over(struct call *c, DWORD ms) {
    return WaitForSingleObject(c->ov.hEvent, ms) == WAIT_OBJECT_0;
}

// The error of CancelIoEx, 0 for a success.
static DWORD cancel_ex(SOCKET s, WSAOVERLAPPED *ov) {
    SetLastError(0);
    return CancelIoEx((HANDLE)s, ov) ? 0 : GetLastError();
}

static DWORD cancel(SOCKET s) {
    SetLastError(0);
    return CancelIo((HANDLE)s) ? 0 : GetLastError();
}

// `c` has been cancelled, as every way to ask says.
static void check_cancelled(SOCKET s, struct call *c, const char *what) {
    if (!over(c, 2000)) {
        check(0, what);
        return;
    }
    DWORD moved = 77, flags = 77, error;
    int ok = !p_WSAGetOverlappedResult(s, &c->ov, &moved, FALSE, &flags);
    error = p_WSAGetLastError();
    ok &= error == WSA_OPERATION_ABORTED && moved == 0;
    DWORD moved2 = 77;
    SetLastError(0);
    ok &= !GetOverlappedResult((HANDLE)s, (OVERLAPPED *)&c->ov, &moved2, TRUE);
    DWORD error2 = GetLastError();
    ok &= error2 == ERROR_OPERATION_ABORTED && moved2 == 0;
    ok &= (DWORD)c->ov.Internal == 0xC0000120 && c->ov.InternalHigh == 0;
    if (!ok)
        printf("  errors %lu %lu, bytes %lu %lu, flags %lu, status %lx, %lu\n", error, error2, moved, moved2, flags,
               (DWORD)c->ov.Internal, (DWORD)c->ov.InternalHigh);
    check(ok, what);
}

static int waits(struct call *c) {
    return !over(c, 50) && c->ov.Internal == 0x103;
}

static int got(struct call *c, const char *text) {
    return over(c, 2000) && c->ov.Internal == 0 && c->ov.InternalHigh == strlen(text)
        && !memcmp(c->buf, text, strlen(text));
}

// Another thread, which lives until it is let go: with a thread its calls end.
struct helper {
    void (*work)(struct helper *);
    SOCKET s;
    struct call *c;
    DWORD answer;
    HANDLE thread, start, done;
};

static DWORD WINAPI helps(void *p) {
    struct helper *h = p;
    while (WaitForSingleObject(h->start, INFINITE) == WAIT_OBJECT_0 && h->work) {
        h->work(h);
        SetEvent(h->done);
    }
    return 0;
}

static struct helper *helper(SOCKET s) {
    struct helper *h = calloc(1, sizeof *h);
    h->s = s;
    h->start = CreateEventW(NULL, FALSE, FALSE, NULL);
    h->done = CreateEventW(NULL, FALSE, FALSE, NULL);
    h->thread = CreateThread(NULL, 0, helps, h, 0, NULL);
    return h;
}

static void have(struct helper *h, void (*work)(struct helper *)) {
    h->work = work;
    SetEvent(h->start);
}

static void do_it(struct helper *h, void (*work)(struct helper *)) {
    have(h, work);
    check(WaitForSingleObject(h->done, 5000) == WAIT_OBJECT_0, "the other thread's work");
}

static void end(struct helper *h) {
    have(h, NULL);
    check(WaitForSingleObject(h->thread, 5000) == WAIT_OBJECT_0, "the other thread ends");
}

static void posts(struct helper *h) { h->c = posted(h->s); }
static void cancels(struct helper *h) { h->answer = cancel(h->s); }
static void cancels_one(struct helper *h) { h->answer = cancel_ex(h->s, &h->c->ov); }

// ---------------------------------------------------------------- without ws2_32

static void pipe(const char *when) {
    char name[64], buf[4];
    snprintf(name, sizeof name, "\\\\.\\pipe\\m11_cancel_%lu", GetCurrentProcessId());
    HANDLE p = CreateNamedPipeA(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, 0, 1, 64, 64, 0, NULL);
    HANDLE f = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    int ok = 1;
    for (int i = 0; i < 2; i++) {
        OVERLAPPED *ov = calloc(1, sizeof *ov);
        ov->hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
        DWORD n;
        ok &= !ReadFile(p, buf, sizeof buf, NULL, ov) && GetLastError() == ERROR_IO_PENDING;
        ok &= i ? CancelIo(p) : CancelIoEx(p, ov);
        ok &= WaitForSingleObject(ov->hEvent, 2000) == WAIT_OBJECT_0;
        ok &= !GetOverlappedResult(p, ov, &n, FALSE) && GetLastError() == ERROR_OPERATION_ABORTED;
    }
    ok &= CancelIo(p);
    ok &= !CancelIoEx(p, NULL) && GetLastError() == ERROR_NOT_FOUND;
    CloseHandle(f);
    CloseHandle(p);
    check(ok, when);
}

static void c_pipe(void) {
    pipe("a pipe before ws2_32");
    check(!GetModuleHandleW(L"ws2_32.dll"), "nobody loads ws2_32");
    HMODULE dll = load();
    pipe("a pipe beside ws2_32");
    p_WSACleanup();
    FreeLibrary(dll);
    printf("seen ws2_32 after FreeLibrary: %s\n", GetModuleHandleW(L"ws2_32.dll") ? "still loaded" : "gone");
    pipe("a pipe after ws2_32");
}

// ---------------------------------------------------------------- receives

static void c_one(void) {
    SOCKET c, s;
    pair(&c, &s);
    struct call *r = posted(s);
    check(cancel_ex(s, &r->ov) == 0, "CancelIoEx");
    check_cancelled(s, r, "the receive is cancelled");
    check(cancel_ex(s, &r->ov) == ERROR_NOT_FOUND, "CancelIoEx again");
    r = posted(s);
    p_send(c, "data", 4, 0);
    check(got(r, "data"), "the next receive gets the data");
    // A wait in WSAGetOverlappedResult ends too.
    r = posted(s);
    DWORD n, flags;
    check(cancel_ex(s, &r->ov) == 0, "CancelIoEx before a wait");
    if (over(r, 2000))
        check(!p_WSAGetOverlappedResult(s, &r->ov, &n, TRUE, &flags) && p_WSAGetLastError() == WSA_OPERATION_ABORTED,
              "WSAGetOverlappedResult that waits");
    else
        check(0, "the event of a cancelled call");
    p_closesocket(c);
    p_closesocket(s);
}

static void c_all(void) {
    SOCKET c, s;
    pair(&c, &s);
    struct helper *h = helper(s);
    struct call *first = posted(s);
    do_it(h, posts);
    struct call *last = posted(s);
    check(cancel_ex(s, NULL) == 0, "CancelIoEx of all");
    check_cancelled(s, first, "the first");
    check_cancelled(s, h->c, "the other thread's");
    check_cancelled(s, last, "the last");
    check(cancel_ex(s, NULL) == ERROR_NOT_FOUND, "CancelIoEx of all again");
    struct call *next = posted(s);
    p_send(c, "data", 4, 0);
    check(got(next, "data"), "a later receive");
    // One of another thread by its OVERLAPPED.
    do_it(h, posts);
    check(cancel_ex(s, &h->c->ov) == 0, "CancelIoEx of the other thread's");
    check_cancelled(s, h->c, "the other thread's alone");
    // The other socket of the pair is not meant.
    first = posted(c), last = posted(s);
    check(cancel_ex(s, NULL) == 0, "CancelIoEx of one side");
    check_cancelled(s, last, "this side's");
    check(waits(first), "the other side's waits on");
    end(h);
    p_closesocket(c);
    p_closesocket(s);
}

static void c_thread(void) {
    SOCKET c, s;
    pair(&c, &s);
    struct helper *h = helper(s);
    struct call *mine = posted(s);
    do_it(h, cancels);
    check(h->answer == 0, "CancelIo of a thread without calls");
    check(waits(mine), "it leaves this thread's");
    check(cancel(s) == 0, "CancelIo");
    check_cancelled(s, mine, "this thread's is cancelled");
    do_it(h, posts);
    check(cancel(s) == 0, "CancelIo when this thread has none any more");
    check(waits(h->c), "the other thread's waits on");
    p_send(c, "data", 4, 0);
    check(got(h->c, "data"), "the other thread's gets the data");
    end(h);
    p_closesocket(c);
    p_closesocket(s);
}

static void tell(const char *what, struct call *c) {
    BOOL ended = over(c, 50);
    printf("seen %s: %s, status %lx, %lu bytes\n", what, ended ? "has ended" : "waits", (DWORD)c->ov.Internal,
           (DWORD)c->ov.InternalHigh);
}

static void c_behind(void) {
    SOCKET c, s;
    pair(&c, &s);
    struct call *first = posted(s), *second = posted(s);
    check(cancel_ex(s, &first->ov) == 0, "CancelIoEx of the first");
    check_cancelled(s, first, "the first is cancelled");
    tell("the receive behind a cancelled one", second);
    check(waits(second), "the second waits on");
    p_send(c, "data", 4, 0);
    check(got(second, "data"), "the second gets the data");
    p_closesocket(c);
    p_closesocket(s);

    pair(&c, &s);
    first = posted(s), second = posted(s);
    check(cancel_ex(s, &second->ov) == 0, "CancelIoEx of the last");
    check_cancelled(s, second, "the last is cancelled");
    tell("the receive before a cancelled one", first);
    p_send(c, "more", 4, 0);
    check(got(first, "more"), "the first gets the data");
    p_closesocket(c);
    p_closesocket(s);

    pair(&c, &s);
    struct helper *h = helper(s);
    first = posted(s);
    do_it(h, posts);
    second = posted(s);
    do_it(h, cancels);
    check(h->answer == 0, "CancelIo of the other thread");
    check_cancelled(s, h->c, "the other thread's is cancelled");
    tell("this thread's receive before it", first);
    tell("this thread's receive behind it", second);
    check(waits(first) && waits(second), "it leaves this thread's two");
    do_it(h, posts);
    check(cancel(s) == 0, "CancelIo");
    check_cancelled(s, first, "this thread's first is cancelled");
    check_cancelled(s, second, "this thread's second is cancelled");
    check(waits(h->c), "the other thread's waits on");
    p_send(c, "data", 4, 0);
    check(got(h->c, "data"), "the other thread's gets the data");
    end(h);
    p_closesocket(c);
    p_closesocket(s);
}

static struct {
    int calls;
    DWORD error, moved, flags, thread;
    WSAOVERLAPPED *ov;
} told;

static void CALLBACK routine(DWORD error, DWORD moved, WSAOVERLAPPED *ov, DWORD flags) {
    told.calls++;
    told.error = error;
    told.moved = moved;
    told.flags = flags;
    told.ov = ov;
    told.thread = GetCurrentThreadId();
}

static void c_routine(void) {
    SOCKET c, s;
    pair(&c, &s);
    struct helper *h = helper(s);
    for (int way = 0; way < 4; way++) {
        struct call *r = new_call();
        memset(&told, 0, sizeof told);
        check(is_pending(receive(s, r, routine)), "the receive waits");
        DWORD answer = 0;
        if (way == 0) {
            answer = cancel_ex(s, &r->ov);
        } else if (way == 1) {
            answer = cancel_ex(s, NULL);
        } else if (way == 2) {
            answer = cancel(s);
        } else {
            h->c = r;
            do_it(h, cancels_one);
            answer = h->answer;
        }
        check(answer == 0, "the cancel");
        Sleep(20);
        check(told.calls == 0, "no routine before the alertable wait");
        DWORD slept = SleepEx(2000, TRUE);
        SleepEx(20, TRUE);
        check(slept == WAIT_IO_COMPLETION && told.calls == 1, "the routine runs once");
        check(told.calls && told.error == WSA_OPERATION_ABORTED && told.moved == 0 && told.ov == &r->ov
                  && told.thread == GetCurrentThreadId(),
              "what the routine is told");
        if (way == 0)
            printf("seen the routine: error %lu, bytes %lu, flags %lu; its event is %s\n", told.error, told.moved,
                   told.flags, over(r, 0) ? "set" : "not set");
    }
    end(h);
    p_closesocket(c);
    p_closesocket(s);
}

static void c_none(void) {
    SOCKET c, s;
    pair(&c, &s);
    check(cancel_ex(s, NULL) == ERROR_NOT_FOUND, "CancelIoEx of a new socket");
    check(cancel(s) == 0, "CancelIo of a new socket");
    struct call *r = posted(s);
    p_send(c, "data", 4, 0);
    check(got(r, "data"), "the data");
    check(cancel_ex(s, &r->ov) == ERROR_NOT_FOUND, "CancelIoEx of a call that has ended");
    check(cancel_ex(s, NULL) == ERROR_NOT_FOUND, "CancelIoEx when all have ended");
    check(cancel(s) == 0, "CancelIo when all have ended");
    check(got(r, "data"), "the results stay");
    // On another socket than the call's.
    r = posted(s);
    check(cancel_ex(c, &r->ov) == ERROR_NOT_FOUND, "CancelIoEx with another socket's call");
    check(waits(r), "it waits on");
    p_closesocket(c);
    p_closesocket(s);
}

static void c_wrong(void) {
    SOCKET c, s;
    pair(&c, &s);
    struct call *r = posted(s);
    void *nowhere = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_NOACCESS);
    check(cancel_ex(s, (WSAOVERLAPPED *)16) == ERROR_NOT_FOUND, "a small number");
    check(cancel_ex(s, nowhere) == ERROR_NOT_FOUND, "memory that nobody may touch");
    check(cancel_ex(s, (WSAOVERLAPPED *)((char *)&r->ov + 1)) == ERROR_NOT_FOUND, "the byte behind");
    check(waits(r), "the receive waits on");
    // The OVERLAPPED is not read: what the program has written there meanwhile does not count.
    HANDLE event = r->ov.hEvent;
    r->ov.hEvent = (HANDLE)0x7777;
    check(cancel_ex(s, &r->ov) == 0, "CancelIoEx with a changed hEvent");
    r->ov.hEvent = event;
    check_cancelled(s, r, "the event of the call is set");
    p_closesocket(c);
    p_closesocket(s);
}

static void c_datagram(void) {
    struct sockaddr_in a = loopback();
    int n = sizeof a;
    SOCKET u = p_socket(AF_INET, SOCK_DGRAM, 0);
    p_bind(u, (struct sockaddr *)&a, sizeof a);
    p_getsockname(u, (struct sockaddr *)&a, &n);
    for (int way = 0; way < 3; way++) {
        struct call *r = new_call(), *next = new_call();
        struct sockaddr_in *from = calloc(2, sizeof *from);
        int *len = calloc(1, sizeof *len);
        *len = sizeof *from;
        WSABUF b = {sizeof r->buf, r->buf};
        DWORD flags = 0;
        check(is_pending(p_WSARecvFrom(u, &b, 1, NULL, &flags, (struct sockaddr *)from, len, &r->ov, NULL)),
              "the receive waits");
        check((way == 0 ? cancel_ex(u, &r->ov) : way == 1 ? cancel_ex(u, NULL) : cancel(u)) == 0, "the cancel");
        check_cancelled(u, r, "the receive is cancelled");
        check(is_pending(receive(u, next, NULL)), "the next receive waits");
        p_sendto(u, "data", 4, 0, (struct sockaddr *)&a, sizeof a);
        check(got(next, "data"), "the next receive");
    }
    p_closesocket(u);
}

// ---------------------------------------------------------------- sends

enum { BIG = 64 << 20 };
static char *big;

static struct call *big_send_through(SOCKET c, int buffer) {
    if (!big)
        big = VirtualAlloc(NULL, BIG, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    struct call *w = new_call();
    WSABUF b = {BIG, big};
    p_setsockopt(c, SOL_SOCKET, SO_SNDBUF, (const char *)&buffer, sizeof buffer);
    int r = p_WSASend(c, &b, 1, NULL, 0, &w->ov, NULL);
    check(is_pending(r), "the send waits");
    Sleep(200);
    return w;
}

// With a buffer Windows takes 64 MiB at once (run B46).
static struct call *big_send(SOCKET c) { return big_send_through(c, 0); }

// Read all there is: the bytes, and how it ended.
static unsigned drained(SOCKET s, int *last) {
    static char buf[1 << 16];
    unsigned total = 0;
    int n;
    limit(s, 700);
    while ((n = p_recv(s, buf, sizeof buf, 0)) > 0)
        total += n;
    *last = n ? p_WSAGetLastError() : 0;
    return total;
}

static const char *share(unsigned long long n) {
    return n == 0 ? "none" : n >= BIG ? "all" : "a part";
}

static int fails_with(SOCKET s, struct call *c, int error) {
    DWORD moved, flags;
    return !p_WSAGetOverlappedResult(s, &c->ov, &moved, FALSE, &flags) && p_WSAGetLastError() == error;
}

static void c_send(void) {
    SOCKET c, s;
    pair(&c, &s);
    struct call *w = big_send(c), *behind = new_call();
    WSABUF b = {6, "behind"};
    check(is_pending(p_WSASend(c, &b, 1, NULL, 0, &behind->ov, NULL)), "a send behind it waits");
    check(cancel_ex(c, &behind->ov) == 0, "CancelIoEx of the send behind");
    check_cancelled(c, behind, "the send behind is cancelled");
    // A stream cannot do without it.
    check(over(w, 2000) && (DWORD)w->ov.Internal == 0xC0000241, "the big send ends with the connection");
    check(fails_with(c, w, WSAECONNABORTED), "WSAGetOverlappedResult of the big send");
    check(p_send(c, "after", 5, 0) == -1 && p_WSAGetLastError() == WSAECONNABORTED, "a later send");
    int last;
    unsigned n = drained(s, &last);
    printf("seen the peer: gets %s, then error %d\n", share(n), last);
    check(last == WSAECONNRESET, "the peer sees a reset");
    p_closesocket(c);
    p_closesocket(s);
}

static void c_shutdown(void) {
    SOCKET c, s;
    pair(&c, &s);
    struct call *w = big_send(c);
    check(p_shutdown(c, SD_SEND) == 0, "shutdown behind the send");
    check(cancel_ex(c, NULL) == 0, "CancelIoEx then");
    check(over(w, 2000), "the send ends");
    int last;
    drained(s, &last);
    check(last == WSAECONNRESET, "the peer sees a reset");
    p_closesocket(c);
    p_closesocket(s);
}

// Of the send that is partly on its way itself, and what else the socket has.
static void c_partly(void) {
    for (int way = 0; way < 2; way++) {
        SOCKET c, s;
        pair(&c, &s);
        struct call *r = posted(c), *w = big_send(c);
        check((way ? cancel(c) : cancel_ex(c, &w->ov)) == 0, "the cancel of the big send");
        check(over(w, 2000) && (DWORD)w->ov.Internal == 0xC0000120, "the big send is cancelled");
        check(fails_with(c, w, WSA_OPERATION_ABORTED), "WSAGetOverlappedResult of the big send");
        tell("the big send", w);
        check(over(r, 2000), "the receive of the same socket ends");
        tell("the receive", r);
        check(fails_with(c, r, way ? WSA_OPERATION_ABORTED : WSAECONNABORTED), "the receive's error");
        check(cancel_ex(c, NULL) == ERROR_NOT_FOUND, "nothing is left");
        int last;
        drained(s, &last);
        check(last == WSAECONNRESET, "the peer sees a reset");
        p_closesocket(c);
        p_closesocket(s);
    }
}

// ---------------------------------------------------------------- numbers and races

static void c_closed(void) {
    SOCKET c, s;
    pair(&c, &s);
    struct call *r = posted(s);
    p_closesocket(s);
    check(over(r, 2000), "closesocket ends the receive");
    check(cancel_ex(s, NULL) == ERROR_INVALID_HANDLE, "CancelIoEx of a closed socket");
    check(cancel_ex(s, &r->ov) == ERROR_INVALID_HANDLE, "CancelIoEx of its call");
    check(cancel(s) == ERROR_INVALID_HANDLE, "CancelIo of a closed socket");
    p_closesocket(c);
}

static volatile LONG stop;

static void cancels_on(struct helper *h) {
    while (!stop) {
        struct call *c = InterlockedCompareExchangePointer((PVOID volatile *)&h->c, NULL, NULL);
        SOCKET s = (SOCKET)InterlockedCompareExchangePointer((PVOID volatile *)&h->s, NULL, NULL);
        if (c)
            CancelIoEx((HANDLE)s, (OVERLAPPED *)&c->ov);
        CancelIo((HANDLE)s);
    }
}

static void c_number(void) {
    struct sockaddr_in a;
    SOCKET l = listener(&a), c, s;
    join(l, &a, &c, &s);
    struct helper *h = helper(s);
    stop = 0;
    have(h, cancels_on);
    int reused = 0, lost = 0, open = 0, i;
    ULONGLONG until = GetTickCount64() + 3000;
    for (i = 0; i < 1000 && GetTickCount64() < until && !lost && !open; i++) {
        struct call *old = posted(s);
        SOCKET number = s;
        InterlockedExchangePointer((PVOID volatile *)&h->s, (PVOID)s);
        InterlockedExchangePointer((PVOID volatile *)&h->c, old);
        p_closesocket(s);
        p_closesocket(c);
        open = !over(old, 2000);
        join(l, &a, &c, &s);
        reused += s == number || c == number;
        // The old call's OVERLAPPED is still what the other thread names.
        struct call *now = posted(s);
        Sleep(0);
        p_send(c, "data", 4, 0);
        lost = !got(now, "data");
    }
    stop = 1;
    check(WaitForSingleObject(h->done, 5000) == WAIT_OBJECT_0, "the other thread stops");
    end(h);
    check(!open, "closesocket ends the old call");
    check(!lost, "the new socket's call gets its data");
    printf("seen %s of the numbers again\n", reused ? "some" : "none");
    p_closesocket(c);
    p_closesocket(s);
    p_closesocket(l);
}

static volatile LONG round_of, sent_of;

static void sends_on(struct helper *h) {
    LONG last = 0;
    while (!stop) {
        LONG now = round_of;
        if (now == last) {
            YieldProcessor();
            continue;
        }
        last = now;
        char byte = (char)now;
        p_send(h->s, &byte, 1, 0);
        InterlockedExchange(&sent_of, now);
    }
}

static void c_race(void) {
    SOCKET c, s;
    pair(&c, &s);
    struct helper *h = helper(c);
    stop = 0;
    have(h, sends_on);
    int cancelled = 0, received = 0, wrong = 0, answers[2][2] = {{0}};
    ULONGLONG until = GetTickCount64() + 5000;
    for (LONG i = 1; i <= 6000 && GetTickCount64() < until && !wrong; i++) {
        struct call *r = new_call();
        int by_routine = i % 2;
        memset(&told, 0, sizeof told);
        if (!is_pending(receive(s, r, by_routine ? routine : NULL)))
            wrong = 1;
        InterlockedExchange(&round_of, i);
        for (volatile int spin = i * 37 % 60000; spin > 0; spin--)
            ;
        DWORD e = i % 4 < 2 ? cancel_ex(s, &r->ov) : cancel_ex(s, NULL);
        if (e && e != ERROR_NOT_FOUND)
            wrong = 2;
        if (by_routine) {
            if (SleepEx(2000, TRUE) != WAIT_IO_COMPLETION)
                wrong = 3;
            SleepEx(0, TRUE);
            if (told.calls != 1)
                wrong = 4;
        } else if (!over(r, 2000)) {
            wrong = 5;
        }
        char byte = 0;
        int well = r->ov.Internal == 0;
        answers[e == 0][well]++;
        if (well) {
            received++;
            byte = r->buf[0];
            wrong = wrong ? wrong : r->ov.InternalHigh != 1 ? 6 : 0;
        } else {
            cancelled++;
            wrong = wrong ? wrong : (DWORD)r->ov.Internal != 0xC0000120 ? 7 : p_recv(s, &byte, 1, 0) != 1 ? 8 : 0;
        }
        if (!wrong && byte != (char)i)
            wrong = 9;
        CloseHandle(r->ov.hEvent);
    }
    stop = 1;
    check(WaitForSingleObject(h->done, 5000) == WAIT_OBJECT_0, "the other thread stops");
    end(h);
    if (wrong)
        printf("  wrong %d after %d receives and %d cancels\n", wrong, received, cancelled);
    check(!wrong, "every byte once and every call once");
    check(cancelled > 0, "some are cancelled");
    printf("seen %d receives that got their byte and %d that were cancelled\n", received, cancelled);
    printf("seen cancels that said not found and a call that was cancelled: %s\n", answers[0][0] ? "yes" : "no");
    printf("seen cancels that said yes and a call that got its byte: %s\n", answers[1][1] ? "yes" : "no");
    p_closesocket(c);
    p_closesocket(s);
}

// ---------------------------------------------------------------- a thread that ends

static DWORD WINAPI sends_and_ends(void *p) {
    struct call *c = new_call();
    WSABUF b = {6, "behind"};
    p_WSASend((SOCKET)p, &b, 1, NULL, 0, &c->ov, NULL);
    CloseHandle(c->ov.hEvent);
    return 0;
}

static DWORD WINAPI receives_and_ends(void *p) {
    struct helper *h = p;
    posts(h);
    return 0;
}

static void run_to_its_end(LPTHREAD_START_ROUTINE work, void *arg) {
    HANDLE t = CreateThread(NULL, 0, work, arg, 0, NULL);
    check(WaitForSingleObject(t, 5000) == WAIT_OBJECT_0, "a thread that ends");
    CloseHandle(t);
}

static DWORD WINAPI reads_all(void *p) {
    static char buf[1 << 16];
    unsigned total = 0;
    int n;
    while (total < BIG && (n = p_recv((SOCKET)p, buf, sizeof buf, 0)) > 0)
        total += n;
    return total;
}

// With a thread its own calls end. The big send before them is another thread's, and
// parts of it go out while they do.
static void c_ends(void) {
    SOCKET c, s;
    pair(&c, &s);
    struct helper other = {.s = s};
    struct call *first = posted(s);
    run_to_its_end(receives_and_ends, &other);
    check(over(other.c, 2000), "the receive of a thread that has ended");
    tell("the receive of a thread that has ended", other.c);
    tell("the receive before it", first);
    p_closesocket(c);
    p_closesocket(s);

    pair(&c, &s);
    first = big_send(c);
    run_to_its_end(sends_and_ends, (void *)c);
    tell("the big send before one of a thread that has ended", first);
    p_closesocket(c);
    p_closesocket(s);

    int threads = 0, lost = 0, less = 0;
    ULONGLONG until = GetTickCount64() + 6000;
    for (int i = 0; i < 10 && GetTickCount64() < until && !lost && !less; i++) {
        pair(&c, &s);
        // Without a buffer the host sends 64 MiB too slowly for this.
        struct call *w = big_send_through(c, 1 << 18);
        HANDLE reader = CreateThread(NULL, 0, reads_all, (void *)s, 0, NULL);
        for (; !over(w, 0) && GetTickCount64() < until; threads++)
            run_to_its_end(sends_and_ends, (void *)c);
        lost = !over(w, 3000);
        DWORD total = 0;
        check(WaitForSingleObject(reader, 5000) == WAIT_OBJECT_0, "the reader ends");
        GetExitCodeThread(reader, &total);
        CloseHandle(reader);
        less = total < BIG;
        printf("seen the big send: %s, status %lx, moved %s; the peer gets %s\n", lost ? "waits on" : "has ended",
               (DWORD)w->ov.Internal, share(w->ov.InternalHigh), share(total));
        lost |= (DWORD)w->ov.Internal != 0;
        p_closesocket(c);
        p_closesocket(s);
    }
    printf("seen threads that ended meanwhile: %s\n", threads > 100 ? "many" : threads ? "some" : "none");
    check(!lost, "the big send ends well");
    check(!less, "the peer gets all of it");
}

// ---------------------------------------------------------------- only asked

static void a_port(void) {
    for (int way = 0; way < 3; way++) {
        SOCKET c, s;
        pair(&c, &s);
        SetLastError(0);
        HANDLE port = CreateIoCompletionPort((HANDLE)s, NULL, 7, 0);
        printf("seen a port for a socket: %s, error %lu\n", port ? "yes" : "no", port ? 0 : GetLastError());
        struct call *r = calloc(1, sizeof *r);
        receive(s, r, NULL);
        DWORD e = way == 0 ? cancel_ex(s, &r->ov) : way == 1 ? cancel_ex(s, NULL) : cancel(s);
        DWORD n = 77;
        ULONG_PTR key = 0;
        OVERLAPPED *ov = NULL;
        SetLastError(0);
        BOOL ok = GetQueuedCompletionStatus(port, &n, &key, &ov, 500);
        printf("seen a cancel with a port: %lu; the packet: %s, error %lu, bytes %lu, key %lu, %s\n", e,
               ok ? "well" : "failed", GetLastError(), ov ? n : 0, (DWORD)key,
               ov == (OVERLAPPED *)&r->ov ? "this call's" : ov ? "another's" : "none");
        p_closesocket(c);
        p_closesocket(s);
        CloseHandle(port);
    }
}

static void c_duplicate(void) {
    SOCKET c, s;
    pair(&c, &s);
    HANDLE h = duplicate(s);
    struct call *r = posted(s);
    check(cancel_ex((SOCKET)h, NULL) == 0, "CancelIoEx through another handle of the socket");
    check_cancelled(s, r, "the receive ends");
    r = posted(s);
    check(cancel_ex((SOCKET)h, &r->ov) == 0, "CancelIoEx of one through another handle");
    check_cancelled(s, r, "that one ends");
    r = posted(s);
    check(cancel((SOCKET)h) == 0, "CancelIo through another handle");
    check_cancelled(s, r, "this thread's ends");
    check(cancel_ex((SOCKET)h, NULL) == ERROR_NOT_FOUND, "nothing is left");
    CloseHandle(h);
    p_closesocket(c);
    p_closesocket(s);
}

static void blocks_in_recv(struct helper *h) {
    char b[4];
    limit(h->s, 0);
    int r = p_recv(h->s, b, sizeof b, 0);
    h->answer = r < 0 ? p_WSAGetLastError() : 0;
}

static void blocks_in_accept(struct helper *h) {
    SOCKET s = p_accept(h->s, NULL, NULL);
    h->answer = s == INVALID_SOCKET ? p_WSAGetLastError() : 0;
}

static void c_blocking(void) {
    static const char *ways[] = {"CancelIoEx of all", "CancelIo of another thread", "CancelSynchronousIo"};
    for (int way = 0; way < 6; way++) {
        struct sockaddr_in a;
        SOCKET l = listener(&a), c = INVALID_SOCKET, s = INVALID_SOCKET;
        int in_recv = way < 3;
        if (in_recv)
            join(l, &a, &c, &s);
        struct helper *h = helper(in_recv ? s : l);
        have(h, in_recv ? blocks_in_recv : blocks_in_accept);
        Sleep(100);
        SetLastError(0);
        BOOL ok = way % 3 == 0 ? CancelIoEx((HANDLE)h->s, NULL)
            : way % 3 == 1     ? CancelIo((HANDLE)h->s)
                               : CancelSynchronousIo(h->thread);
        DWORD e = ok ? 0 : GetLastError();
        int ended = WaitForSingleObject(h->done, 500) == WAIT_OBJECT_0;
        printf("seen %s, a thread in %s: %lu; it %s", ways[way % 3], in_recv ? "recv" : "accept", e,
               ended ? "ends" : "waits on");
        if (ended)
            printf(", error %lu", h->answer);
        printf("\n");
        check(ok == (way % 3 != 2) && (ok || e == ERROR_NOT_FOUND), "the answer");
        check(ended == (way % 3 == 0), "whether the call ends");
        check(!ended || h->answer == WSAEINTR, "the error of the call that ends");
        if (!ended && in_recv) {
            p_send(c, "end", 3, 0);
        } else if (!ended) {
            c = p_socket(AF_INET, SOCK_STREAM, 0);
            p_connect(c, (struct sockaddr *)&a, sizeof a);
        }
        if (!ended)
            check(WaitForSingleObject(h->done, 5000) == WAIT_OBJECT_0, "the thread's call ends");
        end(h);
        p_closesocket(l);
        p_closesocket(c);
        p_closesocket(s);
    }
}

// ---------------------------------------------------------------- all of them

// Whether the parts that nobody watches here run as processes of their own.
static volatile int whole;

// A part in a process of its own, so that one that gets stuck costs no other's answer.
static int apart(const char *name) {
    char path[MAX_PATH], line[MAX_PATH + 40];
    GetModuleFileNameA(NULL, path, sizeof path);
    snprintf(line, sizeof line, "\"%s\" %s", path, name);
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(path, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi))
        return 1;
    DWORD code = 1;
    if (WaitForSingleObject(pi.hProcess, 25000) == WAIT_OBJECT_0)
        GetExitCodeProcess(pi.hProcess, &code);
    else {
        printf("FAIL %s: stuck\n", name);
        TerminateProcess(pi.hProcess, 98);
        WaitForSingleObject(pi.hProcess, 5000);
    }
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return code;
}

static DWORD WINAPI watches(void *p) {
    (void)p;
    Sleep(100000);
    if (whole)
        return 0;
    printf("FAIL %s: stuck\n", part);
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 98);
    return 0;
}

int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
        int own;
    } parts[] = {
        // First, for it asks about the time before ws2_32 is loaded.
        {"C-pipe", c_pipe, 0},
        {"C-one", c_one, 0},
        {"C-all", c_all, 0},
        {"C-thread", c_thread, 0},
        {"C-routine", c_routine, 0},
        {"C-none", c_none, 0},
        {"C-wrong", c_wrong, 0},
        {"C-datagram", c_datagram, 0},
        {"C-send", c_send, 0},
        {"C-shutdown", c_shutdown, 0},
        {"C-closed", c_closed, 0},
        {"C-number", c_number, 0},
        {"C-race", c_race, 0},
        {"C-duplicate", c_duplicate, 0},
        {"C-blocking", c_blocking, 0},
        {"C-behind", c_behind, 1},
        {"C-partly", c_partly, 1},
        {"C-ends", c_ends, 1},
        {"A-port", a_port, 1},
    };
    const char *only = argc > 1 ? argv[1] : "";
    int asked = !strcmp(only, "asked"), own = !strcmp(only, "own"), told = 0;
    HMODULE loaded = NULL;
    CreateThread(NULL, 0, watches, NULL, 0, NULL);
    for (unsigned i = 0; i < sizeof parts / sizeof *parts; i++) {
        if (asked ? parts[i].own : own ? !parts[i].own : *only && strcmp(only, parts[i].name))
            continue;
        part = parts[i].name;
        if (parts[i].own && !*only) {
            whole = 1;
            fflush(stdout);
            told += apart(part);
            continue;
        }
        // C-pipe unloads what it has loaded.
        if (!loaded && parts[i].run != c_pipe)
            loaded = load();
        int before = failures;
        parts[i].run();
        printf("%s %s\n", part, failures == before ? "holds" : "differs");
        fflush(stdout);
    }
    if (told)
        printf("told only: %d\n", told);
    printf("m11_cancel_sockets %s, %d checks, %d failures\n", failures ? "failed" : "ok", checks, failures);
    fflush(stdout);
    ExitProcess(failures > 90 ? 90 : failures);
}
