// level: kernel32-only
// link: ws2_32 winhttp
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, D962: WinHttpWriteData against this program's own loopback
// HTTP/1.1 server (a winsock thread on 127.0.0.1; nothing leaves the
// machine). WinHttpSendRequest's dwTotalLength past its optional data
// leaves the rest of the body to WinHttpWriteData (Learn), as God of War
// Ragnarök's PsPcSdk.dll sends its requests.
//
// - Synchronous: 2 bytes with the send, then writes of 6 and 2; the server
//   sees Content-Length 10 and the ten bytes; the count written.
// - Synchronous: a 3 MiB body written in one call (several host transfers).
// - Asynchronous: the send's SENDREQUEST_COMPLETE starts a 3 MiB write;
//   one WRITE_COMPLETE with a DWORD of the bytes written (length 4), then
//   the response read from the callbacks.
// - Errors: a write before the send (ERROR_WINHTTP_INCORRECT_HANDLE_STATE),
//   a NULL buffer with a length (ERROR_INVALID_PARAMETER); the inferred
//   answers (a write past the declared length, a write with none declared,
//   a write after the receive) print as "observe" lines.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. No native run yet.

#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>
#include <winhttp.h>
#include "k32.h"

static int failures;

static void expect(const char *name, long long got, long long want) {
    if (got != want) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        dec(got);
        out(" want ");
        dec(want);
        out("\n");
    }
}

static void observe(const char *name, long long v) {
    out("observe ");
    out(name);
    out(" ");
    dec(v);
    out("\n");
}

static int slen(const char *s) {
    int n = 0;
    while (s[n]) n++;
    return n;
}

static int memeq(const char *a, const char *b, int n) {
    for (int i = 0; i < n; i++) if (a[i] != b[i]) return 0;
    return 1;
}

static const char *find(const char *h, int n, const char *needle) {
    int m = slen(needle);
    for (int i = 0; i + m <= n; i++) if (memeq(h + i, needle, m)) return h + i;
    return 0;
}

// The body's sum: s = s * 31 + byte, modulo 2^32.
static unsigned sum_of(const unsigned char *p, int n, unsigned s) {
    for (int i = 0; i < n; i++) s = s * 31 + p[i];
    return s;
}

// ---- the loopback server: answers "<length> <sum>" of the body ----

static SOCKET listener;
static unsigned short port;
static char req[8192];
static char chunk[65536];
#define BIG (3 << 20)
static unsigned char big[BIG];

static void send_all(SOCKET s, const char *p, int n) {
    while (n > 0) {
        int k = send(s, p, n, 0);
        if (k <= 0) return;
        p += k;
        n -= k;
    }
}

static long long parse_dec(const char *p) {
    long long v = 0;
    while (*p == ' ') p++;
    while (*p >= '0' && *p <= '9') v = v * 10 + (*p++ - '0');
    return v;
}

static int put_dec(char *b, unsigned long long v) {
    char t[24];
    int n = 0, k = 0;
    do {
        t[n++] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    while (n) b[k++] = t[--n];
    return k;
}

static void serve(SOCKET c) {
    int n = 0;
    const char *end = 0;
    while (n < (int)sizeof req - 1) {
        int k = recv(c, req + n, (int)sizeof req - 1 - n, 0);
        if (k <= 0) break;
        n += k;
        req[n] = 0;
        if ((end = find(req, n, "\r\n\r\n"))) break;
    }
    if (!end) return;
    int head = (int)(end - req) + 4;
    const char *cl = find(req, head, "Content-Length:");
    long long want = cl ? parse_dec(cl + 15) : -1;
    long long got = n - head;
    unsigned s = sum_of((const unsigned char *)req + head, n - head, 0);
    while (want >= 0 && got < want) {
        int k = recv(c, chunk, (int)sizeof chunk, 0);
        if (k <= 0) break;
        s = sum_of((const unsigned char *)chunk, k, s);
        got += k;
    }
    char body[64];
    int b = put_dec(body, (unsigned long long)got);
    body[b++] = ' ';
    b += put_dec(body + b, s);
    body[b++] = ' ';
    b += put_dec(body + b, (unsigned long long)(want < 0 ? 0 : want));
    char resp[160];
    const char *h = "HTTP/1.1 200 OK\r\nContent-Length: ";
    int r = 0;
    for (int i = 0; h[i]; i++) resp[r++] = h[i];
    r += put_dec(resp + r, (unsigned long long)b);
    resp[r++] = '\r', resp[r++] = '\n', resp[r++] = '\r', resp[r++] = '\n';
    for (int i = 0; i < b; i++) resp[r++] = body[i];
    send_all(c, resp, r);
}

static DWORD WINAPI server(LPVOID unused) {
    (void)unused;
    for (;;) {
        SOCKET c = accept(listener, 0, 0);
        if (c == INVALID_SOCKET) return 0;
        serve(c);
        shutdown(c, SD_SEND);
        closesocket(c);
    }
}

static void start_server(void) {
    WSADATA wd;
    WSAStartup(MAKEWORD(2, 2), &wd);
    for (int i = 0; i < BIG; i++) big[i] = (unsigned char)(i % 253);
    listener = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    bind(listener, (struct sockaddr *)&a, sizeof a);
    listen(listener, 16);
    int len = sizeof a;
    getsockname(listener, (struct sockaddr *)&a, &len);
    port = ntohs(a.sin_port);
    CloseHandle(CreateThread(0, 0, server, 0, 0, 0));
}

// The server's answer "<length> <sum> <content-length>", parsed.
static char answer[256];

static void parse_answer(const char *p, int n, long long v[3]) {
    int i = 0;
    for (int k = 0; k < 3; k++) {
        long long x = 0;
        while (i < n && p[i] >= '0' && p[i] <= '9') x = x * 10 + (p[i++] - '0');
        v[k] = x;
        i++;
    }
}

/// Receive and read a synchronous request's whole answer.
static int read_all(HINTERNET r) {
    if (!WinHttpReceiveResponse(r, 0)) return -1;
    int n = 0;
    for (;;) {
        DWORD got = 0;
        if (!WinHttpReadData(r, answer + n, (DWORD)(sizeof answer - 1 - n), &got)) return -1;
        if (got == 0) break;
        n += (int)got;
    }
    answer[n] = 0;
    return n;
}

static HINTERNET open_post(HINTERNET s, HINTERNET *c) {
    *c = WinHttpConnect(s, L"127.0.0.1", port, 0);
    return WinHttpOpenRequest(*c, L"POST", L"/sum", 0, 0, 0, 0);
}

static void sync_tests(void) {
    HINTERNET s = WinHttpOpen(L"m11-winhttp-write/1", WINHTTP_ACCESS_TYPE_NO_PROXY, 0, 0, 0);
    HINTERNET c;
    HINTERNET r = open_post(s, &c);
    DWORD w = 99;
    // Before the send.
    SetLastError(0);
    expect("sync.before_send", WinHttpWriteData(r, "x", 1, &w), 0);
    expect("sync.before_send_error", GetLastError(), ERROR_WINHTTP_INCORRECT_HANDLE_STATE);
    expect("sync.send", WinHttpSendRequest(r, 0, 0, (LPVOID) "ab", 2, 10, 0), 1);
    SetLastError(0);
    expect("sync.null_buffer", WinHttpWriteData(r, 0, 3, &w), 0);
    expect("sync.null_buffer_error", GetLastError(), ERROR_INVALID_PARAMETER);
    // Past the declared length (D962 infers ERROR_INVALID_PARAMETER).
    SetLastError(0);
    BOOL past = WinHttpWriteData(r, "0123456789", 10, &w);
    observe("sync.past_declared", past);
    observe("sync.past_declared_error", past ? 0 : GetLastError());
    w = 99;
    expect("sync.write1", WinHttpWriteData(r, "cdefgh", 6, &w), 1);
    expect("sync.write1_count", w, 6);
    w = 99;
    expect("sync.write2", WinHttpWriteData(r, "ij", 2, &w), 1);
    expect("sync.write2_count", w, 2);
    // Every declared byte given (D962 infers the handle-state error).
    SetLastError(0);
    BOOL more = WinHttpWriteData(r, "k", 1, &w);
    observe("sync.after_declared", more);
    observe("sync.after_declared_error", more ? 0 : GetLastError());
    int n = read_all(r);
    expect("sync.answer", n > 0, 1);
    long long v[3];
    parse_answer(answer, n, v);
    expect("sync.length", v[0], 10);
    expect("sync.sum", v[1], sum_of((const unsigned char *)"abcdefghij", 10, 0));
    expect("sync.content_length", v[2], 10);
    SetLastError(0);
    BOOL late = WinHttpWriteData(r, "z", 1, &w);
    expect("sync.after_receive", late, 0);
    observe("sync.after_receive_error", GetLastError());
    WinHttpCloseHandle(r);
    WinHttpCloseHandle(c);

    // A body of several host transfers in one call.
    r = open_post(s, &c);
    expect("big.send", WinHttpSendRequest(r, 0, 0, 0, 0, BIG, 0), 1);
    w = 0;
    expect("big.write", WinHttpWriteData(r, big, BIG, &w), 1);
    expect("big.count", w, BIG);
    n = read_all(r);
    parse_answer(answer, n, v);
    expect("big.length", v[0], BIG);
    expect("big.sum", v[1], sum_of(big, BIG, 0));
    expect("big.content_length", v[2], BIG);
    WinHttpCloseHandle(r);
    WinHttpCloseHandle(c);

    // A request that declared no more than its optional data.
    r = open_post(s, &c);
    expect("none.send", WinHttpSendRequest(r, 0, 0, (LPVOID) "ab", 2, 2, 0), 1);
    SetLastError(0);
    BOOL none = WinHttpWriteData(r, "c", 1, &w);
    observe("none.write", none);
    observe("none.write_error", none ? 0 : GetLastError());
    WinHttpCloseHandle(r);
    WinHttpCloseHandle(c);
    WinHttpCloseHandle(s);
}

// ---- asynchronous ----

static HANDLE async_done;
static int write_completes, write_info_len, async_error;
static DWORD write_count;
static char async_buf[256];
static int async_n;
static int order[16], norder;

static void CALLBACK async_cb(HINTERNET h, DWORD_PTR ctx, DWORD st, LPVOID info, DWORD len) {
    (void)ctx;
    if (st == WINHTTP_CALLBACK_STATUS_HANDLE_CREATED || st == WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING ||
        st == WINHTTP_CALLBACK_STATUS_RESOLVING_NAME || st == WINHTTP_CALLBACK_STATUS_NAME_RESOLVED ||
        st == WINHTTP_CALLBACK_STATUS_CONNECTING_TO_SERVER || st == WINHTTP_CALLBACK_STATUS_CONNECTED_TO_SERVER ||
        st == WINHTTP_CALLBACK_STATUS_SENDING_REQUEST || st == WINHTTP_CALLBACK_STATUS_REQUEST_SENT ||
        st == WINHTTP_CALLBACK_STATUS_RECEIVING_RESPONSE || st == WINHTTP_CALLBACK_STATUS_RESPONSE_RECEIVED ||
        st == WINHTTP_CALLBACK_STATUS_CLOSING_CONNECTION || st == WINHTTP_CALLBACK_STATUS_CONNECTION_CLOSED)
        return;
    // Logged on entry: a callback may complete the next operation inside
    // itself, its callback nested (D1025).
    int code = st == WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE ? 1
               : st == WINHTTP_CALLBACK_STATUS_WRITE_COMPLETE     ? 2
               : st == WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE  ? 3
               : st == WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE     ? 4
               : st == WINHTTP_CALLBACK_STATUS_READ_COMPLETE      ? 5
               : st == WINHTTP_CALLBACK_STATUS_REQUEST_ERROR      ? 9
                                                                  : 8;
    if (norder < 16) order[norder++] = code;
    switch (st) {
    case WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE:
        if (!WinHttpWriteData(h, big, BIG, 0)) {
            async_error = (int)GetLastError();
            SetEvent(async_done);
        }
        break;
    case WINHTTP_CALLBACK_STATUS_WRITE_COMPLETE:
        write_completes++;
        write_info_len = (int)len;
        write_count = info ? *(DWORD *)info : 0;
        if (!WinHttpReceiveResponse(h, 0)) {
            async_error = (int)GetLastError();
            SetEvent(async_done);
        }
        break;
    case WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE:
        WinHttpQueryDataAvailable(h, 0);
        break;
    case WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE:
        if (*(DWORD *)info == 0) {
            SetEvent(async_done);
        } else {
            WinHttpReadData(h, async_buf + async_n, (DWORD)(sizeof async_buf - 1 - async_n), 0);
        }
        break;
    case WINHTTP_CALLBACK_STATUS_READ_COMPLETE:
        async_n += (int)len;
        if (len == 0) {
            SetEvent(async_done);
        } else {
            WinHttpQueryDataAvailable(h, 0);
        }
        break;
    case WINHTTP_CALLBACK_STATUS_REQUEST_ERROR:
        async_error = (int)((WINHTTP_ASYNC_RESULT *)info)->dwError;
        SetEvent(async_done);
        break;
    default:
        break;
    }
}

static void async_tests(void) {
    async_done = CreateEventW(0, TRUE, FALSE, 0);
    HINTERNET s = WinHttpOpen(L"m11-winhttp-write/1", WINHTTP_ACCESS_TYPE_NO_PROXY, 0, 0, WINHTTP_FLAG_ASYNC);
    WinHttpSetStatusCallback(s, async_cb, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
    HINTERNET c;
    HINTERNET r = open_post(s, &c);
    expect("async.send", WinHttpSendRequest(r, 0, 0, (LPVOID) "hello", 5, 5 + BIG, (DWORD_PTR)r), 1);
    expect("async.done", WaitForSingleObject(async_done, 30000), WAIT_OBJECT_0);
    expect("async.error", async_error, 0);
    expect("async.write_completes", write_completes, 1);
    expect("async.write_info_len", write_info_len, 4);
    expect("async.write_count", write_count, BIG);
    expect("async.first", norder > 0 ? order[0] : 0, 1);
    expect("async.second", norder > 1 ? order[1] : 0, 2);
    expect("async.third", norder > 2 ? order[2] : 0, 3);
    async_buf[async_n] = 0;
    long long v[3];
    parse_answer(async_buf, async_n, v);
    unsigned want = sum_of(big, BIG, sum_of((const unsigned char *)"hello", 5, 0));
    expect("async.length", v[0], 5 + BIG);
    expect("async.sum", v[1], want);
    expect("async.content_length", v[2], 5 + BIG);
    WinHttpCloseHandle(r);
    WinHttpCloseHandle(c);
    WinHttpCloseHandle(s);
}

void entry(void) {
    start_server();
    sync_tests();
    async_tests();
    out(failures ? "m11_winhttp_write failed\n" : "m11_winhttp_write ok\n");
    ExitProcess(failures);
}
