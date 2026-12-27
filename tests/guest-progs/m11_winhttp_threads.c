// level: crt
// link: winhttp ws2_32
//
// D1351, self-checking: one asynchronous WinHTTP request used by several
// threads at once, against this program's own loopback HTTP/1.1 server (a
// thread for each connection on 127.0.0.1; nothing leaves the machine). Learn
// allows one operation at a time on a request: of the threads that start one
// together, one is accepted here and the others get
// ERROR_WINHTTP_INCORRECT_HANDLE_STATE, and they must change nothing of the
// accepted one.
//
//   read.*     four threads start a read together, each with its own buffer
//              and count: the accepted one gets its byte, and the others'
//              stay as they were. Learn wants NULL for the count of an
//              asynchronous read; Windows does not always give it (native run
//              52106714478, D1417), minwine does
//   write.*    two threads write 3 MiB each: the accepted write goes to the
//              server whole
//   send.*     two threads send with their own dwContext: the callback gets
//              the accepted one's. In native run 52106714478 it was not always
//              one that was accepted: the first may be over when the second
//              starts
//   headers.*  four threads add 50 headers each: the server gets all 200
//   timeouts.* a thread sets the receive timeout while another one keeps
//              setting the connect timeout: the receive timeout holds
//   close.*    a thread sends while another one closes the handle: a send
//              that returned FALSE gets no REQUEST_ERROR, one that returned
//              TRUE gets one, or its completion, and HANDLE_CLOSING comes
//              last, once
//   stale.*    a REDIRECT callback closes its request and opens another one,
//              which may get the same HINTERNET: the new request, never sent,
//              gets no HEADERS_AVAILABLE of the old one's response
//
// Each check prints "check <id> pass|fail"; the program exits 1 if any failed.
#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>
#include <winhttp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures;

static void check(int ok, const char *id) {
    printf("check %s %s\n", id, ok ? "pass" : "fail");
    if (!ok) failures++;
}

// ---- the loopback server ----

#define BYTES 4000
#define PUT (3 * 1024 * 1024)

static SOCKET listener;
static unsigned short port;
// The body of the last POST /put: its length, and whether every byte was the
// first one.
static volatile LONG put_len, put_same;

static void send_all(SOCKET s, const char *p, int n) {
    while (n > 0) {
        int k = send(s, p, n, 0);
        if (k <= 0) return;
        p += k;
        n -= k;
    }
}

static DWORD WINAPI serve(LPVOID arg) {
    SOCKET c = (SOCKET)arg;
    char *req = malloc(65536 + 1);
    char *end = NULL;
    int n = 0;
    while (n < 65536 && !end) {
        int k = recv(c, req + n, 65536 - n, 0);
        if (k <= 0) goto out;
        n += k;
        req[n] = 0;
        end = strstr(req, "\r\n\r\n");
    }
    if (!end) goto out;
    if (!strncmp(req, "GET /bytes ", 11)) {
        char head[64];
        static char body[BYTES];
        for (int i = 0; i < BYTES; i++) body[i] = 'a';
        send_all(c, head, sprintf(head, "HTTP/1.1 200 OK\r\nContent-Length: %d\r\n\r\n", BYTES));
        send_all(c, body, BYTES);
    } else if (!strncmp(req, "POST /put ", 10)) {
        // The body may come after the headers.
        LONG got = 0, same = 1;
        char *b = end + 4;
        int have = n - (int)(b - req);
        char first = 0;
        for (;;) {
            if (got == 0 && have > 0) first = b[0];
            for (int i = 0; i < have; i++) if (b[i] != first) same = 0;
            got += have;
            b = req;
            if (got >= PUT || (have = recv(c, req, 65536, 0)) <= 0) break;
        }
        put_same = same;
        put_len = got;
        send_all(c, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", 38);
    } else if (!strncmp(req, "GET /count ", 11)) {
        int count = 0;
        char reply[64];
        for (char *p = req; (p = strstr(p, "\r\nX-T")); p += 2) count++;
        send_all(c, reply, sprintf(reply, "HTTP/1.1 200 OK\r\nX-Count: %d\r\nContent-Length: 0\r\n\r\n", count));
    } else if (!strncmp(req, "GET /hang ", 10)) {
        // Until the client gives up.
        recv(c, req, 1, 0);
    } else if (!strncmp(req, "GET /redirect ", 14)) {
        send_all(c, "HTTP/1.1 302 Found\r\nLocation: /empty\r\nContent-Length: 0\r\n\r\n", 59);
    } else {
        send_all(c, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", 38);
    }
    shutdown(c, SD_SEND);
out:
    free(req);
    closesocket(c);
    return 0;
}

static DWORD WINAPI server(LPVOID unused) {
    (void)unused;
    for (;;) {
        SOCKET c = accept(listener, NULL, NULL);
        if (c == INVALID_SOCKET) return 0;
        CloseHandle(CreateThread(NULL, 0, serve, (LPVOID)c, 0, NULL));
    }
}

static void start_server(void) {
    WSADATA wd;
    struct sockaddr_in a = {0};
    int len = sizeof a;
    WSAStartup(MAKEWORD(2, 2), &wd);
    listener = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    bind(listener, (struct sockaddr *)&a, sizeof a);
    listen(listener, 64);
    getsockname(listener, (struct sockaddr *)&a, &len);
    port = ntohs(a.sin_port);
    CloseHandle(CreateThread(NULL, 0, server, NULL, 0, NULL));
}

// ---- threads that start together ----

typedef void (*Work)(int thread, int round);

static Work work;
static int threads, rounds;
static volatile LONG arrived, left;
static Work between;  // run by thread 0 after each round, the others waiting

static void spin_until(volatile LONG *v, LONG n) {
    for (int i = 0; *v < n; i++) if (i > 2000) SwitchToThread();
}

static DWORD WINAPI worker(LPVOID arg) {
    int me = (int)(INT_PTR)arg;
    for (int r = 0; r < rounds; r++) {
        InterlockedIncrement(&arrived);
        spin_until(&arrived, (r + 1) * threads + r);
        work(me, r);
        InterlockedIncrement(&left);
        if (me == 0) {
            spin_until(&left, (r + 1) * threads);
            if (between) between(0, r);
            InterlockedIncrement(&arrived);
        } else {
            spin_until(&arrived, (r + 1) * threads + r + 1);
        }
    }
    return 0;
}

/// `f` in `n` threads at once, `times` times, with `after` after each time.
static void together(int n, int times, Work f, Work after) {
    HANDLE t[8];
    work = f;
    between = after;
    threads = n;
    rounds = times;
    arrived = left = 0;
    for (int i = 0; i < n; i++) t[i] = CreateThread(NULL, 0, worker, (LPVOID)(INT_PTR)i, 0, NULL);
    WaitForMultipleObjects(n, t, TRUE, INFINITE);
    for (int i = 0; i < n; i++) CloseHandle(t[i]);
}

// ---- requests ----

static HINTERNET session, server_h;
static HANDLE done;
static volatile DWORD last_status, last_written;

static void CALLBACK callback(HINTERNET h, DWORD_PTR ctx, DWORD status, LPVOID info, DWORD len) {
    (void)h;
    (void)ctx;
    (void)len;
    switch (status) {
    case WINHTTP_CALLBACK_STATUS_WRITE_COMPLETE:
        last_written = *(DWORD *)info;
        break;
    case WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE:
    case WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE:
    case WINHTTP_CALLBACK_STATUS_READ_COMPLETE:
    case WINHTTP_CALLBACK_STATUS_REQUEST_ERROR:
        break;
    default:
        return;
    }
    last_status = status;
    SetEvent(done);
}

static HINTERNET open_request(const wchar_t *verb, const wchar_t *path) {
    return WinHttpOpenRequest(server_h, verb, path, NULL, WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES, 0);
}

/// Wait for the callback of an operation that was accepted, and whether it is
/// `status`.
static int completes(DWORD status) {
    return WaitForSingleObject(done, 20000) == WAIT_OBJECT_0 && last_status == status;
}

static int send_and_receive(HINTERNET r) {
    return WinHttpSendRequest(r, NULL, 0, NULL, 0, 0, 1) && completes(WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE) &&
           WinHttpReceiveResponse(r, NULL) && completes(WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE);
}

/// What each thread's call of this round returned, and its last error.
static BOOL ok[8];
static DWORD error[8];
static HINTERNET request;

/// The thread whose call was accepted, or -1 unless it is just one and the
/// others failed because of it.
static int accepted(int n) {
    int one = -1;
    for (int i = 0; i < n; i++) {
        if (ok[i]) {
            if (one >= 0) return -1;
            one = i;
        } else if (error[i] != ERROR_WINHTTP_INCORRECT_HANDLE_STATE) {
            return -1;
        }
    }
    return one;
}

// ---- read ----

#define UNTOUCHED 77

static char byte_of[4];
static DWORD count_of[4];
static int read_strange, read_bytes, read_counts, read_others;

static void read_one(int i, int round) {
    (void)round;
    byte_of[i] = 0;
    ok[i] = WinHttpReadData(request, &byte_of[i], 1, &count_of[i]);
    error[i] = GetLastError();
}

/// Set once for each accepted read: more than one of a round can be, as the
/// first one may be over when the next one starts.
static HANDLE read_sem;

static void CALLBACK read_callback(HINTERNET h, DWORD_PTR ctx, DWORD status, LPVOID info, DWORD len) {
    (void)h;
    (void)ctx;
    (void)info;
    (void)len;
    if (status == WINHTTP_CALLBACK_STATUS_READ_COMPLETE || status == WINHTTP_CALLBACK_STATUS_REQUEST_ERROR)
        ReleaseSemaphore(read_sem, 1, NULL);
}

static void after_read(int i, int round) {
    (void)i;
    (void)round;
    for (int t = 0; t < 4; t++) {
        if (ok[t] ? WaitForSingleObject(read_sem, 20000) != WAIT_OBJECT_0
                  : error[t] != ERROR_WINHTTP_INCORRECT_HANDLE_STATE)
            read_strange++;
    }
    for (int t = 0; t < 4; t++) {
        if (ok[t] && byte_of[t] != 'a') read_bytes++;
        if (ok[t] && count_of[t] != 1) read_counts++;
        if (!ok[t] && (byte_of[t] || count_of[t] == 1)) read_others++;
        count_of[t] = UNTOUCHED;
    }
}

static void read_tests(void) {
    request = open_request(L"GET", L"/bytes");
    check(send_and_receive(request), "read.response");
    WinHttpSetStatusCallback(request, read_callback, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
    read_sem = CreateSemaphoreW(NULL, 0, 100, NULL);
    for (int t = 0; t < 4; t++) count_of[t] = UNTOUCHED;
    together(4, BYTES / 4, read_one, after_read);
    check(read_strange == 0, "read.accepted-or-refused");
    check(read_bytes == 0, "read.byte-to-its-buffer");
    printf("observe read.counts-not-given %d\n", read_counts);
    check(read_others == 0, "read.others-untouched");
    WinHttpCloseHandle(request);
}

// ---- write ----

static char *put_body[2];
static int write_strange, write_short;

static void write_body(int i, int round) {
    (void)round;
    ok[i] = WinHttpWriteData(request, put_body[i], PUT, NULL);
    error[i] = GetLastError();
}

static void write_tests(void) {
    for (int i = 0; i < 2; i++) {
        put_body[i] = malloc(PUT);
        memset(put_body[i], 'A' + i, PUT);
    }
    for (int round = 0; round < 6; round++) {
        request = open_request(L"POST", L"/put");
        put_len = 0;
        if (!WinHttpSendRequest(request, NULL, 0, NULL, 0, PUT, 1) ||
            !completes(WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE)) {
            write_strange++;
            continue;
        }
        together(2, 1, write_body, NULL);
        if (accepted(2) < 0 || !completes(WINHTTP_CALLBACK_STATUS_WRITE_COMPLETE)) {
            write_strange++;
        } else if (last_written != PUT) {
            write_short++;
        } else {
            for (int i = 0; put_len < PUT && i < 5000; i++) Sleep(1);
            if (put_len != PUT || !put_same) write_short++;
        }
        WinHttpCloseHandle(request);
    }
    check(write_strange == 0, "write.one-accepted");
    check(write_short == 0, "write.whole");
}

// ---- send ----

#define SENT 65536

static char *optional;
static int send_strange, send_context, send_both;
/// Set once for each send that ends, and when the handle is closed: nothing
/// of a round is told in the next one.
static HANDLE send_sem, send_closed;
static volatile LONG send_seen;

static void CALLBACK send_callback(HINTERNET h, DWORD_PTR ctx, DWORD status, LPVOID info, DWORD len) {
    (void)h;
    (void)info;
    (void)len;
    if (status == WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE || status == WINHTTP_CALLBACK_STATUS_REQUEST_ERROR) {
        if (ctx == 100 || ctx == 101) InterlockedOr(&send_seen, 1 << (ctx - 100));
        ReleaseSemaphore(send_sem, 1, NULL);
    }
    if (status == WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING) SetEvent(send_closed);
}

static void send_one(int i, int round) {
    (void)round;
    ok[i] = WinHttpSendRequest(request, NULL, 0, optional, SENT, SENT, (DWORD_PTR)(100 + i));
    error[i] = GetLastError();
}

static void send_tests(void) {
    optional = calloc(1, SENT);
    send_sem = CreateSemaphoreW(NULL, 0, 100, NULL);
    send_closed = CreateEventW(NULL, FALSE, FALSE, NULL);
    for (int round = 0; round < 150; round++) {
        request = open_request(L"POST", L"/empty");
        WinHttpSetStatusCallback(request, send_callback, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
        send_seen = 0;
        together(2, 1, send_one, NULL);
        LONG taken = 0;
        for (int i = 0; i < 2; i++) {
            if (ok[i]) {
                taken |= 1 << i;
                if (WaitForSingleObject(send_sem, 20000) != WAIT_OBJECT_0) send_strange++;
            } else if (error[i] != ERROR_WINHTTP_INCORRECT_HANDLE_STATE) {
                printf("  a refused send: error %lu\n", error[i]);
                send_strange++;
            }
        }
        if (!taken) send_strange++;
        if (taken == 3) send_both++;
        if (send_seen & ~taken) send_context++;
        WinHttpCloseHandle(request);
        if (taken) WaitForSingleObject(send_closed, 20000);
        while (WaitForSingleObject(send_sem, 0) == WAIT_OBJECT_0) {}
    }
    printf("observe send.both-accepted %d\n", send_both);
    check(send_strange == 0, "send.accepted-or-refused");
    check(send_context == 0, "send.context-of-the-accepted");
}

// ---- headers ----

static volatile LONG add_failed;

static void add_header(int i, int round) {
    wchar_t line[32];
    swprintf(line, 32, L"X-T%d-%d: 1", i, round);
    if (!WinHttpAddRequestHeaders(request, line, (DWORD)-1, WINHTTP_ADDREQ_FLAG_ADD)) InterlockedIncrement(&add_failed);
}

static void headers_tests(void) {
    DWORD count = 0, size = sizeof count;
    request = open_request(L"GET", L"/count");
    together(4, 50, add_header, NULL);
    check(add_failed == 0, "headers.added");
    check(send_and_receive(request), "headers.response");
    WinHttpQueryHeaders(request, WINHTTP_QUERY_CUSTOM | WINHTTP_QUERY_FLAG_NUMBER, L"X-Count", &count, &size, NULL);
    check(count == 200, "headers.all-sent");
    WinHttpCloseHandle(request);
}

// ---- timeouts ----

static volatile LONG stop;

static DWORD WINAPI set_connect_timeouts(LPVOID r) {
    for (DWORD ms = 5000; !stop; ms ^= 1) WinHttpSetOption(r, WINHTTP_OPTION_CONNECT_TIMEOUT, &ms, sizeof ms);
    return 0;
}

static void timeouts_tests(void) {
    int late = 0, strange = 0;
    for (int round = 0; round < 12; round++) {
        DWORD ms = 50;
        HINTERNET r = open_request(L"GET", L"/hang");
        WinHttpSetTimeouts(r, 0, 5000, 5000, 3000);
        stop = 0;
        HANDLE t = CreateThread(NULL, 0, set_connect_timeouts, r, 0, NULL);
        Sleep(5);
        if (!WinHttpSetOption(r, WINHTTP_OPTION_RECEIVE_TIMEOUT, &ms, sizeof ms)) strange++;
        stop = 1;
        WaitForSingleObject(t, INFINITE);
        CloseHandle(t);
        if (!WinHttpSendRequest(r, NULL, 0, NULL, 0, 0, 1) || !completes(WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE)) {
            strange++;
        } else {
            ULONGLONG from = GetTickCount64();
            WinHttpReceiveResponse(r, NULL);
            if (!completes(WINHTTP_CALLBACK_STATUS_REQUEST_ERROR)) strange++;
            if (GetTickCount64() - from > 2000) {
                late++;
                round = 12;
            }
        }
        WinHttpCloseHandle(r);
    }
    check(strange == 0, "timeouts.time-out");
    check(late == 0, "timeouts.both-kept");
}

// ---- close ----

static volatile LONG close_errors, close_sent, closings, after_closing;
static int close_strange, close_twice, close_silent;
static HANDLE closed;

static void CALLBACK close_callback(HINTERNET h, DWORD_PTR ctx, DWORD status, LPVOID info, DWORD len) {
    (void)h;
    (void)ctx;
    (void)info;
    (void)len;
    if (closings) after_closing++;
    if (status == WINHTTP_CALLBACK_STATUS_REQUEST_ERROR) close_errors++;
    if (status == WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE) close_sent++;
    if (status == WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING) {
        closings++;
        SetEvent(closed);
    }
}

static void send_or_close(int i, int round) {
    // The two calls meet at a different point each time.
    for (volatile int n = 0; i == 1 && n < (round % 60) * 40; n++) {}
    ok[i] = i ? WinHttpCloseHandle(request) : WinHttpSendRequest(request, NULL, 0, optional, 0, 0, 1);
    error[i] = GetLastError();
}

static void after_close(int i, int round) {
    (void)i;
    (void)round;
    if (!ok[1] || WaitForSingleObject(closed, 20000) != WAIT_OBJECT_0) close_strange++;
    LONG told = close_errors + close_sent;
    if (!ok[0] && told) close_twice++;
    if (ok[0] && told != 1) close_silent++;
    close_errors = close_sent = closings = 0;
    request = open_request(L"GET", L"/empty");
    DWORD_PTR context = 1;
    WinHttpSetOption(request, WINHTTP_OPTION_CONTEXT_VALUE, &context, sizeof context);
    WinHttpSetStatusCallback(request, close_callback, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
}

static void close_tests(void) {
    ok[1] = TRUE;
    closed = CreateEventW(NULL, FALSE, TRUE, NULL);
    after_close(0, 0);
    close_strange = close_silent = 0;
    together(2, 3000, send_or_close, after_close);
    check(close_strange == 0, "close.closes");
    check(close_twice == 0, "close.refused-is-not-told");
    check(close_silent == 0, "close.accepted-is-told-once");
    check(after_closing == 0, "close.closing-is-last");
    WinHttpSetStatusCallback(request, NULL, 0, 0);
    WinHttpCloseHandle(request);
}

// ---- stale ----

static HINTERNET next_request;
static int stale_headers, stale_redirects, stale_same;
static HANDLE stale_closed;

static void CALLBACK stale_callback(HINTERNET h, DWORD_PTR ctx, DWORD status, LPVOID info, DWORD len) {
    (void)ctx;
    (void)info;
    (void)len;
    if (status == WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE) WinHttpReceiveResponse(h, NULL);
    if (status == WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE) stale_headers++;
    if (status == WINHTTP_CALLBACK_STATUS_REDIRECT) {
        stale_redirects++;
        WinHttpCloseHandle(h);
        next_request = open_request(L"GET", L"/empty");
        WinHttpSetStatusCallback(next_request, stale_callback, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
        if (next_request == h) stale_same++;
        SetEvent(stale_closed);
    }
}

static void stale_tests(void) {
    stale_closed = CreateEventW(NULL, FALSE, FALSE, NULL);
    for (int round = 0; round < 20; round++) {
        HINTERNET r = open_request(L"GET", L"/redirect");
        WinHttpSetStatusCallback(r, stale_callback, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
        if (!WinHttpSendRequest(r, NULL, 0, NULL, 0, 0, 1)) break;
        if (WaitForSingleObject(stale_closed, 20000) != WAIT_OBJECT_0) break;
        // The callback thread is past the old request's callbacks once it
        // runs one for another request.
        r = open_request(L"GET", L"/empty");
        if (!WinHttpSendRequest(r, NULL, 0, NULL, 0, 0, 1) || !completes(WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE))
            break;
        WinHttpCloseHandle(r);
        WinHttpCloseHandle(next_request);
    }
    check(stale_redirects == 20, "stale.redirected");
    check(stale_headers == 0, "stale.nothing-of-the-old-request");
    printf("observe stale.same-handle %s\n", stale_same ? "yes" : "no");
}

int main(void) {
    start_server();
    done = CreateEventW(NULL, FALSE, FALSE, NULL);
    session = WinHttpOpen(L"m11-winhttp-threads/1", WINHTTP_ACCESS_TYPE_NO_PROXY, NULL, NULL, WINHTTP_FLAG_ASYNC);
    WinHttpSetStatusCallback(session, callback, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
    server_h = WinHttpConnect(session, L"127.0.0.1", port, 0);
    read_tests();
    write_tests();
    send_tests();
    headers_tests();
    timeouts_tests();
    close_tests();
    stale_tests();
    printf("failures %d\n", failures);
    return failures != 0;
}
