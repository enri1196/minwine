// level: crt
// link: wininet ws2_32
//
// D1352, self-checking: wininet's handles used by several threads at once, and
// calls that fail part of the way, against this program's own loopback HTTP/1.1
// server (a thread for each connection on 127.0.0.1; nothing leaves the
// machine). The client is synchronous.
//
//   cut.*      the connection ends before the body's Content-Length: the bytes
//              that came are read, then InternetReadFile fails. Learn: TRUE
//              with 0 bytes is the end of the data
//   resend.*   a second HttpSendRequest before the body was read is refused, and
//              the response, its headers and its body, can still be read
//   busy.*     while a request waits for its response, a timeout that cannot
//              be set is not recorded, and a refused send does not add its
//              headers
//   headers.*  four threads add 50 headers each: the server gets all 200
//   timeouts.* a thread sets the receive timeout while another one sets the
//              connect timeout: both hold
//   read.*     two threads read 2 MiB each at the same time: the bytes of the
//              one that is accepted have no gap
//   agent.*    a user agent whose length ends at the end of its page is read
//              no further
//   close.*    threads close connections while others open requests on them: a
//              request is closed with its connection, never with another one
//              that got the same address
//
// Each check prints "check <id> pass|fail"; the program exits 1 if any failed.
#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <wininet.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures;

static void check(int ok, const char *id) {
    printf("check %s %s\n", id, ok ? "pass" : "fail");
    if (!ok) failures++;
}

// ---- the loopback server ----

#define BIG (8 * 1024 * 1024)

static SOCKET listener;
static unsigned short port;
static unsigned char *big;
/// Set when GET /wait has come, and by the client to have it answered.
static HANDLE waiting, answer;

static void send_all(SOCKET s, const char *p, int n) {
    while (n > 0) {
        int k = send(s, p, n, 0);
        if (k <= 0) return;
        p += k;
        n -= k;
    }
}

static void send_str(SOCKET s, const char *p) {
    send_all(s, p, (int)strlen(p));
}

static DWORD WINAPI serve(LPVOID arg) {
    SOCKET c = (SOCKET)arg;
    char *req = malloc(65536 + 1), head[96];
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
    if (!strncmp(req, "GET /cut ", 9)) {
        send_str(c, "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n0123456789");
    } else if (!strncmp(req, "GET /hello ", 11)) {
        send_str(c, "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nX-Test: yes\r\n\r\nhello");
    } else if (!strncmp(req, "GET /big ", 9)) {
        send_all(c, head, sprintf(head, "HTTP/1.1 200 OK\r\nContent-Length: %d\r\n\r\n", BIG));
        send_all(c, (char *)big, BIG);
    } else if (!strncmp(req, "GET /wait ", 10)) {
        SetEvent(waiting);
        WaitForSingleObject(answer, 20000);
        send_str(c, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
    } else if (!strncmp(req, "GET /count ", 11)) {
        int count = 0;
        for (char *p = req; (p = strstr(p, "\r\nX-T")); p += 2) count++;
        send_all(c, head, sprintf(head, "HTTP/1.1 200 OK\r\nX-Count: %d\r\nContent-Length: 0\r\n\r\n", count));
    } else {
        send_str(c, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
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
    big = malloc(BIG);
    // Each group of four bytes is its own number.
    for (unsigned i = 0; i < BIG / 4; i++) memcpy(big + i * 4, &i, 4);
    waiting = CreateEventW(NULL, FALSE, FALSE, NULL);
    answer = CreateEventW(NULL, FALSE, FALSE, NULL);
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

static HINTERNET session, connection;

static HINTERNET get(const wchar_t *path) {
    return HttpOpenRequestW(connection, L"GET", path, NULL, NULL, NULL, 0, 0);
}

static BOOL ok[8];
static DWORD error[8];

// ---- cut ----

static void cut_with(DWORD piece, const char *bytes, const char *fails, const char *again) {
    char buf[128];
    DWORD total = 0, got = 0, e = 0;
    HINTERNET r = get(L"/cut");
    BOOL read = HttpSendRequestW(r, NULL, 0, NULL, 0);
    while (read) {
        got = 0;
        read = InternetReadFile(r, buf + total, piece, &got);
        e = GetLastError();
        total += got;
        if (read && got == 0) break;
    }
    check(total == 10 && !memcmp(buf, "0123456789", 10), bytes);
    check(!read && e == ERROR_INTERNET_CONNECTION_ABORTED, fails);
    check(!InternetReadFile(r, buf, piece, &got), again);
    InternetCloseHandle(r);
}

static void cut_tests(void) {
    cut_with(1, "cut.small.bytes", "cut.small.fails", "cut.small.fails-again");
    cut_with(50, "cut.large.bytes", "cut.large.fails", "cut.large.fails-again");
}

// ---- resend ----

static void resend_tests(void) {
    char buf[16] = "";
    DWORD got = 0, code = 0, size = sizeof code;
    HINTERNET r = get(L"/hello");
    check(HttpSendRequestW(r, NULL, 0, NULL, 0), "resend.first");
    SetLastError(0);
    check(!HttpSendRequestW(r, NULL, 0, NULL, 0) && GetLastError() == ERROR_INTERNET_INCORRECT_HANDLE_STATE,
          "resend.refused");
    HttpQueryInfoW(r, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, &code, &size, NULL);
    check(code == 200, "resend.headers-kept");
    check(InternetReadFile(r, buf, sizeof buf, &got) && got == 5 && !memcmp(buf, "hello", 5), "resend.body-kept");
    check(InternetReadFile(r, buf, sizeof buf, &got) && got == 0, "resend.end");
    check(HttpSendRequestW(r, NULL, 0, NULL, 0), "resend.after-the-end");
    InternetCloseHandle(r);
}

// ---- busy ----

static DWORD WINAPI send_and_wait(LPVOID r) {
    return HttpSendRequestW(r, NULL, 0, NULL, 0);
}

static void busy_tests(void) {
    DWORD ms = 7000, now = 0, size = sizeof now, sent = 0;
    wchar_t name[16] = L"X-Late";
    HINTERNET r = get(L"/wait");
    InternetSetOptionW(r, INTERNET_OPTION_RECEIVE_TIMEOUT, &ms, sizeof ms);
    HANDLE t = CreateThread(NULL, 0, send_and_wait, r, 0, NULL);
    WaitForSingleObject(waiting, 20000);
    ms = 1234;
    SetLastError(0);
    check(!InternetSetOptionW(r, INTERNET_OPTION_RECEIVE_TIMEOUT, &ms, sizeof ms) &&
              GetLastError() == ERROR_INTERNET_INCORRECT_HANDLE_STATE,
          "busy.timeout-refused");
    InternetQueryOptionA(r, INTERNET_OPTION_RECEIVE_TIMEOUT, &now, &size);
    check(now == 7000, "busy.timeout-as-it-was");
    check(!HttpSendRequestW(r, L"X-Late: 1", (DWORD)-1, NULL, 0) &&
              GetLastError() == ERROR_INTERNET_INCORRECT_HANDLE_STATE,
          "busy.send-refused");
    SetEvent(answer);
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &sent);
    CloseHandle(t);
    check(sent == 1, "busy.first-send");
    // The next send, whose headers are the request's own.
    SetEvent(answer);
    HttpSendRequestW(r, NULL, 0, NULL, 0);
    size = sizeof name;
    check(!HttpQueryInfoW(r, HTTP_QUERY_CUSTOM | HTTP_QUERY_FLAG_REQUEST_HEADERS, name, &size, NULL),
          "busy.no-headers-of-the-refused");
    WaitForSingleObject(waiting, 0);
    InternetCloseHandle(r);
}

// ---- headers ----

static HINTERNET request;
static volatile LONG add_failed;

static void add_header(int i, int round) {
    wchar_t line[32];
    swprintf(line, 32, L"X-T%d-%d: 1", i, round);
    if (!HttpAddRequestHeadersW(request, line, (DWORD)-1, HTTP_ADDREQ_FLAG_ADD)) InterlockedIncrement(&add_failed);
}

static void headers_tests(void) {
    DWORD count = 0, size = sizeof count;
    wchar_t name[16] = L"X-Count";
    request = get(L"/count");
    together(4, 50, add_header, NULL);
    check(add_failed == 0, "headers.added");
    check(HttpSendRequestW(request, NULL, 0, NULL, 0), "headers.sent");
    size = sizeof name;
    if (HttpQueryInfoW(request, HTTP_QUERY_CUSTOM, name, &size, NULL)) count = (DWORD)wcstoul(name, NULL, 10);
    check(count == 200, "headers.all-sent");
    InternetCloseHandle(request);
}

// ---- timeouts ----

static int timeouts_lost;

static void set_timeout(int i, int round) {
    DWORD ms = 1000 + round;
    InternetSetOptionW(request, i ? INTERNET_OPTION_CONNECT_TIMEOUT : INTERNET_OPTION_RECEIVE_TIMEOUT, &ms, sizeof ms);
}

static void timeouts_set(int i, int round) {
    (void)i;
    DWORD receive = 0, connect = 0, size = sizeof receive;
    InternetQueryOptionA(request, INTERNET_OPTION_RECEIVE_TIMEOUT, &receive, &size);
    InternetQueryOptionA(request, INTERNET_OPTION_CONNECT_TIMEOUT, &connect, &size);
    if (receive != 1000u + round || connect != 1000u + round) timeouts_lost++;
}

static void timeouts_tests(void) {
    request = get(L"/hello");
    together(2, 3000, set_timeout, timeouts_set);
    check(timeouts_lost == 0, "timeouts.both-kept");
    InternetCloseHandle(request);
}

// ---- read ----

#define PIECE (2 * 1024 * 1024)

static unsigned char *read_into[2];
static DWORD read_count[2];
static int read_gaps, read_strange;

static void read_one(int i, int round) {
    (void)round;
    ok[i] = InternetReadFile(request, read_into[i], PIECE, &read_count[i]);
    error[i] = GetLastError();
}

static void read_tests(void) {
    for (int i = 0; i < 2; i++) read_into[i] = malloc(PIECE);
    for (int round = 0; round < 12; round++) {
        request = get(L"/big");
        if (!HttpSendRequestW(request, NULL, 0, NULL, 0)) read_strange++;
        together(2, 1, read_one, NULL);
        for (int i = 0; i < 2; i++) {
            if (!ok[i]) {
                if (error[i] != ERROR_INTERNET_INCORRECT_HANDLE_STATE) read_strange++;
                continue;
            }
            unsigned first = 0, n = 0;
            memcpy(&first, read_into[i], 4);
            if (read_count[i] != PIECE) read_gaps++;
            for (unsigned k = 0; k < read_count[i] / 4; k++) {
                memcpy(&n, read_into[i] + k * 4, 4);
                if (n != first + k) {
                    read_gaps++;
                    break;
                }
            }
        }
        if (!ok[0] && !ok[1]) read_strange++;
        InternetCloseHandle(request);
    }
    check(read_strange == 0, "read.accepted-or-refused");
    check(read_gaps == 0, "read.no-gap");
}

// ---- agent ----

static void agent_tests(void) {
    SYSTEM_INFO si;
    char now[32] = "";
    DWORD size = sizeof now;
    GetSystemInfo(&si);
    char *page = VirtualAlloc(NULL, 2 * si.dwPageSize, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(page, si.dwPageSize, MEM_COMMIT, PAGE_READWRITE);
    memcpy(page + si.dwPageSize - 5, "agent", 5);
    HINTERNET s = InternetOpenA("first", INTERNET_OPEN_TYPE_DIRECT, NULL, NULL, 0);
    printf("agent set %d\n", InternetSetOptionA(s, INTERNET_OPTION_USER_AGENT, page + si.dwPageSize - 5, 5));
    InternetQueryOptionA(s, INTERNET_OPTION_USER_AGENT, now, &size);
    check(!strcmp(now, "agent"), "agent.length-kept");
    InternetCloseHandle(s);
}

// ---- close ----

static HINTERNET shared;
static int close_strange;

/// Two threads close the connection's request and the connection; a third one
/// opens a request on a connection of its own, which nobody closes.
static HINTERNET own, own_request[4];

static void close_or_open(int i, int round) {
    (void)round;
    if (i == 0) {
        ok[0] = InternetCloseHandle(shared);
    } else if (i == 1) {
        InternetCloseHandle(request);
        own_request[0] = HttpOpenRequestW(own, L"GET", L"/", NULL, NULL, NULL, 0, 0);
    } else {
        own_request[1] = HttpOpenRequestW(own, L"GET", L"/", NULL, NULL, NULL, 0, 0);
    }
}

static void after_close(int i, int round) {
    (void)i;
    (void)round;
    if (!ok[0]) close_strange++;
    // The shared connection's request is gone, unless its address is one of
    // ours now; ours are both open.
    for (int k = 0; k < 2; k++) if (!own_request[k] || !InternetCloseHandle(own_request[k])) close_strange++;
    shared = InternetConnectW(session, L"127.0.0.1", port, NULL, NULL, INTERNET_SERVICE_HTTP, 0, 0);
    request = HttpOpenRequestW(shared, L"GET", L"/", NULL, NULL, NULL, 0, 0);
}

static void close_tests(void) {
    ok[0] = TRUE;
    own = connection;
    own_request[0] = get(L"/");
    own_request[1] = get(L"/");
    after_close(0, 0);
    together(3, 4000, close_or_open, after_close);
    check(close_strange == 0, "close.only-its-own");
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    start_server();
    session = InternetOpenW(L"m11-wininet-threads/1", INTERNET_OPEN_TYPE_DIRECT, NULL, NULL, 0);
    connection = InternetConnectW(session, L"127.0.0.1", port, NULL, NULL, INTERNET_SERVICE_HTTP, 0, 0);
    cut_tests();
    resend_tests();
    busy_tests();
    headers_tests();
    timeouts_tests();
    read_tests();
    close_tests();
    check(InternetCloseHandle(session), "close.session");
    agent_tests();
    printf("failures %d\n", failures);
    return failures != 0;
}
