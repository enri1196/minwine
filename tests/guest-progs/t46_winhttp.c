// level: kernel32-only
// link: ws2_32 winhttp
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M9 Task 46 follow-up (D750): winhttp.dll against this program's own
// loopback HTTP/1.1 server (a winsock thread on 127.0.0.1); nothing leaves
// the machine.
//
// - WinHttpCrackUrl: components into buffers and as pointers into the URL,
//   the path with the query when no extra information is asked for, the
//   scheme numbers and default ports, ICU_REJECT_USERPWD, other schemes.
// - Handles: NULL and wrong-kind handles, SetTimeouts' range, calls out of
//   order, SetStatusCallback's previous callback.
// - Synchronous mode: GET with headers (status code as a number, status
//   text, version, Content-Length, a custom header, a repeated header by
//   index, the raw CRLF block, a NULL buffer's size, a missing header), the
//   body read in pieces; a redirect followed (REDIRECT delivered); a
//   chunked body; a 200000-byte body; a POST with a body and extra
//   headers; a refused connection; a receive timeout.
// - Asynchronous mode (WINHTTP_FLAG_ASYNC), the OpenTTD 15.3 pattern: each
//   next call made from the callback; the callback order
//   SENDREQUEST_COMPLETE, HEADERS_AVAILABLE, then DATA_AVAILABLE and
//   READ_COMPLETE pairs down to 0; completions on another thread; a call
//   while one is in progress; HANDLE_CLOSING inside WinHttpCloseHandle;
//   REQUEST_ERROR with API_SEND_REQUEST for a refused connection and
//   API_RECEIVE_RESPONSE for a redirect loop.
// - D751: 64 asynchronous requests in flight at once, interleaved (the
//   server holds every answer until all 64 sends completed); each
//   request's callbacks in order; every callback on one thread, the
//   process's callback thread, the same as the first section's; closing a
//   request whose receive is in flight gives REQUEST_ERROR
//   (OPERATION_CANCELLED, API_RECEIVE_RESPONSE) then HANDLE_CLOSING,
//   inside WinHttpCloseHandle.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. Values D750 marks
// inferred print as "observe <name> <value>" lines. No native run yet.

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

static int weq(const wchar_t *a, const wchar_t *b) {
    while (*a && *a == *b) a++, b++;
    return *a == *b;
}

static int wprefix(const wchar_t *s, const wchar_t *p) {
    while (*p) if (*s++ != *p++) return 0;
    return 1;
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

// ---- the loopback server ----

static SOCKET listener;
static unsigned short port;

static void send_all(SOCKET s, const char *p, int n) {
    while (n > 0) {
        int k = send(s, p, n, 0);
        if (k <= 0) return;
        p += k;
        n -= k;
    }
}

static void send_str(SOCKET s, const char *p) {
    send_all(s, p, slen(p));
}

static long long parse_dec(const char *p) {
    long long v = 0;
    while (*p == ' ') p++;
    while (*p >= '0' && *p <= '9') v = v * 10 + (*p++ - '0');
    return v;
}

static char req[8192];
static char big[200000];
static HANDLE multi_go;  // the server answers /multi once every send completed
static HANDLE hang_go;   // the server answers /hang once the request is closed

static void serve(SOCKET c) {
    int n = 0;
    const char *end = 0;
    while (n < (int)sizeof req - 1) {
        int k = recv(c, req + n, (int)sizeof req - 1 - n, 0);
        if (k <= 0) break;
        n += k;
        req[n] = 0;
        if ((unsigned char)req[0] == 0x16) break;  // a TLS ClientHello
        if ((end = find(req, n, "\r\n\r\n"))) break;
    }
    if (n > 0 && (unsigned char)req[0] == 0x16) {
        send_str(c, "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
        return;
    }
    if (!end) return;
    long long body_len = 0;
    const char *cl = find(req, n, "Content-Length:");
    if (!cl) cl = find(req, n, "content-length:");
    if (cl) body_len = parse_dec(cl + 15);
    int head = (int)(end - req) + 4;
    while (n - head < body_len && n < (int)sizeof req - 1) {
        int k = recv(c, req + n, (int)sizeof req - 1 - n, 0);
        if (k <= 0) break;
        n += k;
    }
    if (memeq(req, "GET /hello ", 11)) {
        send_str(c,
                 "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nX-Test: yes\r\nX-Twice: one\r\nX-Twice: two\r\n\r\nhello");
    } else if (memeq(req, "GET /redir ", 11)) {
        send_str(c, "HTTP/1.1 302 Found\r\nLocation: /hello\r\nContent-Length: 0\r\n\r\n");
    } else if (memeq(req, "GET /loop ", 10)) {
        send_str(c, "HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\n\r\n");
    } else if (memeq(req, "GET /chunked ", 13)) {
        send_str(c, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n4\r\ndefg\r\n0\r\n\r\n");
    } else if (memeq(req, "GET /big ", 9)) {
        send_str(c, "HTTP/1.1 200 OK\r\nContent-Length: 200000\r\n\r\n");
        send_all(c, big, (int)sizeof big);
    } else if (memeq(req, "POST /echo ", 11)) {
        const char *x = find(req, head, "X-Custom: ");
        send_str(c, "HTTP/1.1 201 Created\r\nContent-Length: 4\r\n\r\n");
        char r[4] = {(char)('0' + body_len / 10), (char)('0' + body_len % 10), x ? x[10] : '-', '!'};
        send_all(c, r, 4);
    } else if (memeq(req, "GET /multi ", 11)) {
        WaitForSingleObject(multi_go, 30000);
        send_str(c, "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nmulti");
    } else if (memeq(req, "GET /hang ", 10)) {
        WaitForSingleObject(hang_go, 30000);
        send_str(c, "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nlate");
    } else if (memeq(req, "GET /slow ", 10)) {
        Sleep(1500);
        send_str(c, "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nlate");
    } else {
        send_str(c, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
    }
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

static unsigned short refused_port;

static void start_server(void) {
    WSADATA wd;
    WSAStartup(MAKEWORD(2, 2), &wd);
    for (int i = 0; i < (int)sizeof big; i++) big[i] = (char)(i % 251);
    listener = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    bind(listener, (struct sockaddr *)&a, sizeof a);
    // Room for D751's 64 requests waiting at once.
    listen(listener, 128);
    int len = sizeof a;
    getsockname(listener, (struct sockaddr *)&a, &len);
    port = ntohs(a.sin_port);
    // A port nothing listens on: bound, then closed.
    SOCKET t = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    struct sockaddr_in b = {0};
    b.sin_family = AF_INET;
    b.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    bind(t, (struct sockaddr *)&b, sizeof b);
    len = sizeof b;
    getsockname(t, (struct sockaddr *)&b, &len);
    refused_port = ntohs(b.sin_port);
    closesocket(t);
    multi_go = CreateEventW(0, TRUE, FALSE, 0);
    hang_go = CreateEventW(0, TRUE, FALSE, 0);
    CloseHandle(CreateThread(0, 0, server, 0, 0, 0));
}

// ---- WinHttpCrackUrl ----

static void crack_tests(void) {
    URL_COMPONENTS uc;
    wchar_t scheme[16], host[64], path[128];
    const wchar_t *url = L"http://user:pw@example.test:8080/p/a?q=1#f";
    for (int i = 0; i < (int)sizeof uc; i++) ((char *)&uc)[i] = 0;
    uc.dwStructSize = sizeof uc;
    uc.lpszScheme = scheme;
    uc.dwSchemeLength = 16;
    uc.lpszHostName = host;
    uc.dwHostNameLength = 64;
    uc.lpszUrlPath = path;
    uc.dwUrlPathLength = 128;
    expect("crack.ok", WinHttpCrackUrl(url, 0, 0, &uc), 1);
    expect("crack.scheme", weq(scheme, L"http"), 1);
    expect("crack.nScheme", uc.nScheme, INTERNET_SCHEME_HTTP);
    expect("crack.host", weq(host, L"example.test"), 1);
    expect("crack.host_len", uc.dwHostNameLength, 12);
    expect("crack.port", uc.nPort, 8080);
    expect("crack.path_with_query", weq(path, L"/p/a?q=1#f"), 1);
    // Pointers into the URL, with the extra information asked for.
    for (int i = 0; i < (int)sizeof uc; i++) ((char *)&uc)[i] = 0;
    uc.dwStructSize = sizeof uc;
    uc.dwHostNameLength = 1;
    uc.dwUrlPathLength = 1;
    uc.dwExtraInfoLength = 1;
    uc.dwUserNameLength = 1;
    expect("crack.ptr_ok", WinHttpCrackUrl(url, 0, 0, &uc), 1);
    expect("crack.ptr_host", uc.lpszHostName == url + 15, 1);
    expect("crack.ptr_path_len", uc.dwUrlPathLength, 4);
    expect("crack.ptr_extra_len", uc.dwExtraInfoLength, 6);
    expect("crack.ptr_user_len", uc.dwUserNameLength, 4);
    // https's number and default port.
    for (int i = 0; i < (int)sizeof uc; i++) ((char *)&uc)[i] = 0;
    uc.dwStructSize = sizeof uc;
    expect("crack.https_ok", WinHttpCrackUrl(L"HTTPS://h/", 0, 0, &uc), 1);
    expect("crack.https_scheme", uc.nScheme, INTERNET_SCHEME_HTTPS);
    expect("crack.https_port", uc.nPort, 443);
    SetLastError(0);
    expect("crack.ftp", WinHttpCrackUrl(L"ftp://h/", 0, 0, &uc), 0);
    expect("crack.ftp_error", GetLastError(), ERROR_WINHTTP_UNRECOGNIZED_SCHEME);
    expect("crack.userpwd", WinHttpCrackUrl(url, 0, ICU_REJECT_USERPWD, &uc), 0);
    expect("crack.userpwd_error", GetLastError(), ERROR_WINHTTP_INVALID_URL);
    uc.lpszHostName = host;
    uc.dwHostNameLength = 3;
    expect("crack.small", WinHttpCrackUrl(url, 0, 0, &uc), 0);
    expect("crack.small_error", GetLastError(), ERROR_INSUFFICIENT_BUFFER);
    uc.dwStructSize = 8;
    expect("crack.size", WinHttpCrackUrl(url, 0, 0, &uc), 0);
    observe("crack.size_error", GetLastError());
}

// ---- synchronous mode ----

static int redirects_seen;

static void CALLBACK sync_cb(HINTERNET h, DWORD_PTR ctx, DWORD st, LPVOID info, DWORD len) {
    (void)h;
    (void)ctx;
    (void)len;
    if (st == WINHTTP_CALLBACK_STATUS_REDIRECT && info && wprefix((const wchar_t *)info, L"http://127.0.0.1:"))
        redirects_seen++;
    if (st == WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE || st == WINHTTP_CALLBACK_STATUS_READ_COMPLETE)
        expect("sync.no_completion_callbacks", 1, 0);
}

static HINTERNET open_req(HINTERNET conn, const wchar_t *verb, const wchar_t *path) {
    return WinHttpOpenRequest(conn, verb, path, 0, WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES, 0);
}

static long long read_all(HINTERNET r, char *dst, long long cap, int piece) {
    long long total = 0;
    for (;;) {
        DWORD avail = 0, got = 0;
        if (!WinHttpQueryDataAvailable(r, &avail)) return -1;
        DWORD want = avail < (DWORD)piece ? avail : (DWORD)piece;
        if (want == 0) want = 1;
        static char tmp[4096];
        if (!WinHttpReadData(r, tmp, want, &got)) return -1;
        if (got == 0) return total;
        for (DWORD i = 0; i < got && total + i < cap; i++) dst[total + i] = tmp[i];
        total += got;
    }
}

static void sync_tests(void) {
    SetLastError(0);
    expect("handles.connect_null", WinHttpConnect(0, L"127.0.0.1", port, 0) == 0, 1);
    expect("handles.connect_null_error", GetLastError(), ERROR_INVALID_HANDLE);
    HINTERNET s = WinHttpOpen(L"t46-winhttp/1", WINHTTP_ACCESS_TYPE_NO_PROXY, 0, 0, 0);
    expect("open.session", s != 0, 1);
    expect("handles.wrong_kind", WinHttpOpenRequest(s, 0, L"/", 0, 0, 0, 0) == 0, 1);
    expect("handles.wrong_kind_error", GetLastError(), ERROR_WINHTTP_INCORRECT_HANDLE_TYPE);
    expect("timeouts.range", WinHttpSetTimeouts(s, -2, 0, 0, 0), 0);
    expect("timeouts.range_error", GetLastError(), ERROR_INVALID_PARAMETER);
    expect("timeouts.ok", WinHttpSetTimeouts(s, -1, 5000, 5000, 5000), 1);
    expect("callback.first", (long long)WinHttpSetStatusCallback(s, sync_cb, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0) == 0, 1);
    expect("callback.previous",
           (long long)WinHttpSetStatusCallback(s, sync_cb, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0) == (long long)sync_cb, 1);
    // A connect handle takes its session's callback when it is made.
    HINTERNET c = WinHttpConnect(s, L"127.0.0.1", port, 0);
    expect("open.connect", c != 0, 1);
    expect("timeouts.connect_handle", WinHttpSetTimeouts(c, 0, 0, 0, 0), 0);
    expect("timeouts.connect_handle_error", GetLastError(), ERROR_WINHTTP_INCORRECT_HANDLE_TYPE);

    // GET with headers.
    HINTERNET r = open_req(c, L"GET", L"/hello");
    expect("get.open", r != 0, 1);
    expect("get.receive_early", WinHttpReceiveResponse(r, 0), 0);
    expect("get.receive_early_error", GetLastError(), ERROR_WINHTTP_INCORRECT_HANDLE_STATE);
    expect("get.send", WinHttpSendRequest(r, WINHTTP_NO_ADDITIONAL_HEADERS, 0, WINHTTP_NO_REQUEST_DATA, 0, 0, 0), 1);
    expect("get.receive", WinHttpReceiveResponse(r, 0), 1);
    DWORD code = 0, size = sizeof code;
    expect("get.status_ok",
           WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_HEADER_NAME_BY_INDEX,
                               &code, &size, WINHTTP_NO_HEADER_INDEX), 1);
    expect("get.status", code, 200);
    expect("get.status_size", size, 4);
    static wchar_t buf[512];
    size = sizeof buf;
    WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_TEXT, 0, buf, &size, 0);
    expect("get.status_text", weq(buf, L"OK"), 1);
    expect("get.status_text_size", size, 4);
    size = sizeof buf;
    WinHttpQueryHeaders(r, WINHTTP_QUERY_VERSION, 0, buf, &size, 0);
    expect("get.version", weq(buf, L"HTTP/1.1"), 1);
    size = sizeof buf;
    WinHttpQueryHeaders(r, WINHTTP_QUERY_CONTENT_LENGTH, 0, buf, &size, 0);
    expect("get.content_length", weq(buf, L"5"), 1);
    size = sizeof buf;
    expect("get.custom_ok", WinHttpQueryHeaders(r, WINHTTP_QUERY_CUSTOM, L"x-test", buf, &size, 0), 1);
    expect("get.custom", weq(buf, L"yes"), 1);
    DWORD index = 0;
    size = sizeof buf;
    WinHttpQueryHeaders(r, WINHTTP_QUERY_CUSTOM, L"X-Twice", buf, &size, &index);
    expect("get.twice_0", weq(buf, L"one"), 1);
    expect("get.twice_index", index, 1);
    size = sizeof buf;
    WinHttpQueryHeaders(r, WINHTTP_QUERY_CUSTOM, L"X-Twice", buf, &size, &index);
    expect("get.twice_1", weq(buf, L"two"), 1);
    size = sizeof buf;
    expect("get.twice_end", WinHttpQueryHeaders(r, WINHTTP_QUERY_CUSTOM, L"X-Twice", buf, &size, &index), 0);
    expect("get.twice_end_error", GetLastError(), ERROR_WINHTTP_HEADER_NOT_FOUND);
    size = sizeof buf;
    expect("get.missing", WinHttpQueryHeaders(r, WINHTTP_QUERY_LOCATION, 0, buf, &size, 0), 0);
    expect("get.missing_error", GetLastError(), ERROR_WINHTTP_HEADER_NOT_FOUND);
    size = 0;
    expect("get.null_buffer", WinHttpQueryHeaders(r, WINHTTP_QUERY_RAW_HEADERS_CRLF, 0, WINHTTP_NO_OUTPUT_BUFFER, &size, 0), 0);
    expect("get.null_buffer_error", GetLastError(), ERROR_INSUFFICIENT_BUFFER);
    DWORD need = size;
    expect("get.null_buffer_even", need % 2, 0);
    size = sizeof buf;
    expect("get.raw_ok", WinHttpQueryHeaders(r, WINHTTP_QUERY_RAW_HEADERS_CRLF, 0, buf, &size, 0), 1);
    expect("get.raw_size", size, need - 2);
    expect("get.raw_status_line", wprefix(buf, L"HTTP/1.1 200 OK\r\n"), 1);
    expect("get.raw_end", size >= 8 && weq(buf + size / 2 - 4, L"\r\n\r\n"), 1);
    char body[64];
    expect("get.body_len", read_all(r, body, sizeof body, 2), 5);
    expect("get.body", memeq(body, "hello", 5), 1);
    expect("get.close", WinHttpCloseHandle(r), 1);
    expect("get.close_again", WinHttpCloseHandle(r), 0);
    expect("get.close_again_error", GetLastError(), ERROR_INVALID_HANDLE);

    // A redirect, followed.
    r = open_req(c, L"GET", L"/redir");
    redirects_seen = 0;
    expect("redirect.send", WinHttpSendRequest(r, 0, 0, 0, 0, 0, 1), 1);
    expect("redirect.receive", WinHttpReceiveResponse(r, 0), 1);
    code = 0;
    size = sizeof code;
    WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, 0, &code, &size, 0);
    expect("redirect.status", code, 200);
    observe("redirect.callbacks", redirects_seen);
    expect("redirect.body_len", read_all(r, body, sizeof body, 4096), 5);
    WinHttpCloseHandle(r);

    // Chunked.
    r = open_req(c, L"GET", L"/chunked");
    WinHttpSendRequest(r, 0, 0, 0, 0, 0, 0);
    WinHttpReceiveResponse(r, 0);
    expect("chunked.body_len", read_all(r, body, sizeof body, 4096), 7);
    expect("chunked.body", memeq(body, "abcdefg", 7), 1);
    WinHttpCloseHandle(r);

    // A large body in pieces.
    static char got_big[200000];
    r = open_req(c, L"GET", L"/big");
    WinHttpSendRequest(r, 0, 0, 0, 0, 0, 0);
    WinHttpReceiveResponse(r, 0);
    expect("big.len", read_all(r, got_big, sizeof got_big, 3000), 200000);
    int same = 1;
    for (int i = 0; i < 200000; i++) if (got_big[i] != big[i]) same = 0;
    expect("big.same", same, 1);
    WinHttpCloseHandle(r);

    // POST with a body and an extra header.
    r = open_req(c, L"POST", L"/echo");
    const char data[] = "{\"twelve\":1}";
    expect("post.send", WinHttpSendRequest(r, L"Content-Type: application/json\r\nX-Custom: Q\r\n", (DWORD)-1, (LPVOID)data, 12, 12, 0), 1);
    expect("post.receive", WinHttpReceiveResponse(r, 0), 1);
    code = 0;
    size = sizeof code;
    WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, 0, &code, &size, 0);
    expect("post.status", code, 201);
    expect("post.body_len", read_all(r, body, sizeof body, 4096), 4);
    expect("post.echo", memeq(body, "12Q!", 4), 1);
    WinHttpCloseHandle(r);

    // A refused connection.
    HINTERNET c2 = WinHttpConnect(s, L"127.0.0.1", refused_port, 0);
    r = open_req(c2, L"GET", L"/");
    expect("refused.send", WinHttpSendRequest(r, 0, 0, 0, 0, 0, 0), 0);
    expect("refused.error", GetLastError(), ERROR_WINHTTP_CANNOT_CONNECT);
    WinHttpCloseHandle(r);
    WinHttpCloseHandle(c2);

    // TLS against a plain server: the handshake fails.
    r = WinHttpOpenRequest(c, L"GET", L"/hello", 0, 0, 0, WINHTTP_FLAG_SECURE);
    expect("tls_plain.send", WinHttpSendRequest(r, 0, 0, 0, 0, 0, 0), 0);
    observe("tls_plain.error", GetLastError());
    WinHttpCloseHandle(r);

    // A receive timeout.
    r = open_req(c, L"GET", L"/slow");
    WinHttpSetTimeouts(r, 0, 5000, 5000, 300);
    DWORD t0 = GetTickCount();
    expect("timeout.send", WinHttpSendRequest(r, 0, 0, 0, 0, 0, 0), 1);
    expect("timeout.receive", WinHttpReceiveResponse(r, 0), 0);
    expect("timeout.error", GetLastError(), ERROR_WINHTTP_TIMEOUT);
    expect("timeout.quick", GetTickCount() - t0 < 1400, 1);
    WinHttpCloseHandle(r);

    WinHttpCloseHandle(c);
    WinHttpCloseHandle(s);
}

// ---- asynchronous mode ----

#define MAX_EVENTS 256
static DWORD events[MAX_EVENTS];
static int nevents;
static HANDLE done;
static DWORD main_tid;
static int on_other_thread;
static int closing_seen;
static long long body_total;
static DWORD error_api, error_code;
static char abuf[8192];

struct ctx {
    HINTERNET req;
    int finished;
};

static DWORD async_cb_tid;

static void CALLBACK async_cb(HINTERNET h, DWORD_PTR context, DWORD st, LPVOID info, DWORD len) {
    struct ctx *x = (struct ctx *)context;
    if (!x) return;
    if (nevents < MAX_EVENTS) events[nevents++] = st;
    if (GetCurrentThreadId() != main_tid) {
        on_other_thread++;
        async_cb_tid = GetCurrentThreadId();
    }
    switch (st) {
    case WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE:
        WinHttpReceiveResponse(x->req, 0);
        break;
    case WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE: {
        DWORD code = 0, size = sizeof code;
        WinHttpQueryHeaders(x->req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, 0, &code, &size, 0);
        expect("async.status", code, 200);
        WinHttpQueryDataAvailable(x->req, 0);
        break;
    }
    case WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE: {
        DWORD n = *(DWORD *)info;
        expect("async.data_available_len", len, 4);
        if (n > sizeof abuf) n = sizeof abuf;
        WinHttpReadData(x->req, n ? abuf : 0, n, 0);
        break;
    }
    case WINHTTP_CALLBACK_STATUS_READ_COMPLETE:
        if (len && info != abuf) expect("async.read_buffer", 0, 1);
        body_total += len;
        if (len == 0) {
            x->finished = 1;
            SetEvent(done);
        } else {
            WinHttpQueryDataAvailable(x->req, 0);
        }
        break;
    case WINHTTP_CALLBACK_STATUS_REQUEST_ERROR: {
        WINHTTP_ASYNC_RESULT *r = (WINHTTP_ASYNC_RESULT *)info;
        error_api = (DWORD)r->dwResult;
        error_code = r->dwError;
        x->finished = 1;
        SetEvent(done);
        break;
    }
    case WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING:
        closing_seen++;
        expect("async.closing_handle", *(HINTERNET *)info == h, 1);
        break;
    default:
        break;
    }
}

static void async_tests(void) {
    main_tid = GetCurrentThreadId();
    done = CreateEventW(0, FALSE, FALSE, 0);
    HINTERNET s = WinHttpOpen(L"t46-winhttp/1", WINHTTP_ACCESS_TYPE_NO_PROXY, 0, 0, WINHTTP_FLAG_ASYNC);
    expect("async.session", s != 0, 1);
    WinHttpSetStatusCallback(s, async_cb, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
    WinHttpSetTimeouts(s, 10000, 10000, 10000, 10000);
    HINTERNET c = WinHttpConnect(s, L"127.0.0.1", port, 0);

    // The OpenTTD pattern on the large body.
    struct ctx x = {0};
    x.req = WinHttpOpenRequest(c, L"GET", L"/big", 0, 0, 0, 0);
    expect("async.send", WinHttpSendRequest(x.req, 0, 0, 0, 0, 0, (DWORD_PTR)&x), 1);
    expect("async.busy", WinHttpQueryDataAvailable(x.req, 0), 0);
    expect("async.busy_error", GetLastError(), ERROR_WINHTTP_INCORRECT_HANDLE_STATE);
    expect("async.done", WaitForSingleObject(done, 20000), WAIT_OBJECT_0);
    expect("async.body_total", body_total, 200000);
    expect("async.first", nevents > 0 ? events[0] : 0, WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE);
    expect("async.second", nevents > 1 ? events[1] : 0, WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE);
    int pairs_ok = nevents >= 4 && (nevents - 2) % 2 == 0;
    for (int i = 2; pairs_ok && i + 1 < nevents; i += 2)
        pairs_ok = events[i] == WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE && events[i + 1] == WINHTTP_CALLBACK_STATUS_READ_COMPLETE;
    expect("async.pairs", pairs_ok, 1);
    expect("async.on_other_thread", on_other_thread, nevents);
    int before = nevents;
    expect("async.close", WinHttpCloseHandle(x.req), 1);
    expect("async.closing_in_close", closing_seen, 1);
    expect("async.closing_last", nevents == before + 1 && events[before] == WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING, 1);
    expect("async.closing_on_caller", on_other_thread, before);

    // A refused connection: REQUEST_ERROR from WinHttpSendRequest.
    HINTERNET c2 = WinHttpConnect(s, L"127.0.0.1", refused_port, 0);
    struct ctx y = {0};
    y.req = WinHttpOpenRequest(c2, L"GET", L"/", 0, 0, 0, 0);
    nevents = 0;
    expect("async.refused_send", WinHttpSendRequest(y.req, 0, 0, 0, 0, 0, (DWORD_PTR)&y), 1);
    expect("async.refused_done", WaitForSingleObject(done, 20000), WAIT_OBJECT_0);
    expect("async.refused_event", nevents > 0 ? events[nevents - 1] : 0, WINHTTP_CALLBACK_STATUS_REQUEST_ERROR);
    expect("async.refused_api", error_api, API_SEND_REQUEST);
    expect("async.refused_error", error_code, ERROR_WINHTTP_CANNOT_CONNECT);
    WinHttpCloseHandle(y.req);
    WinHttpCloseHandle(c2);

    // A redirect loop: REQUEST_ERROR from WinHttpReceiveResponse.
    struct ctx z = {0};
    z.req = WinHttpOpenRequest(c, L"GET", L"/loop", 0, 0, 0, 0);
    nevents = 0;
    WinHttpSendRequest(z.req, 0, 0, 0, 0, 0, (DWORD_PTR)&z);
    expect("async.loop_done", WaitForSingleObject(done, 20000), WAIT_OBJECT_0);
    expect("async.loop_api", error_api, API_RECEIVE_RESPONSE);
    expect("async.loop_error", error_code, ERROR_WINHTTP_REDIRECT_FAILED);
    int redirects = 0;
    for (int i = 0; i < nevents; i++) redirects += events[i] == WINHTTP_CALLBACK_STATUS_REDIRECT;
    observe("async.loop_redirect_callbacks", redirects);
    WinHttpCloseHandle(z.req);
    WinHttpCloseHandle(c);
    WinHttpCloseHandle(s);
}

// ---- D751: many requests at once, one callback thread ----

#define NREQ 64
#define NLOG 16

struct mctx {
    HINTERNET req;
    int idx;
    DWORD log[NLOG];
    int n;
    int body;
    int closing;
};

static struct mctx m[NREQ];
static char mbuf[NREQ][16];
static HANDLE multi_done;
static int multi_sent, multi_finished, multi_errors;
static DWORD multi_tid;
static int multi_other_threads;
static int seq[NREQ * NLOG];  // the callbacks in delivery order, as STATUS bit numbers
static int nseq;

static int bit(DWORD st) {
    int b = 0;
    while (st > 1) st >>= 1, b++;
    return b;
}

static void CALLBACK multi_cb(HINTERNET h, DWORD_PTR context, DWORD st, LPVOID info, DWORD len) {
    (void)h;
    struct mctx *x = (struct mctx *)context;
    if (!x) return;
    DWORD me = GetCurrentThreadId();
    if (!multi_tid) multi_tid = me;
    else if (me != multi_tid && st != WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING) multi_other_threads++;
    if (x->n < NLOG) x->log[x->n++] = st;
    if (nseq < NREQ * NLOG) seq[nseq++] = bit(st);
    switch (st) {
    case WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE:
        WinHttpReceiveResponse(x->req, 0);
        if (__atomic_add_fetch(&multi_sent, 1, __ATOMIC_SEQ_CST) == NREQ) SetEvent(multi_go);
        break;
    case WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE:
        WinHttpQueryDataAvailable(x->req, 0);
        break;
    case WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE: {
        DWORD n = *(DWORD *)info;
        DWORD room = (DWORD)(sizeof mbuf[0] - x->body);
        if (n > room) n = room;
        WinHttpReadData(x->req, n ? mbuf[x->idx] + x->body : 0, n, 0);
        break;
    }
    case WINHTTP_CALLBACK_STATUS_READ_COMPLETE:
        x->body += len;
        if (len == 0) {
            if (__atomic_add_fetch(&multi_finished, 1, __ATOMIC_SEQ_CST) == NREQ) SetEvent(multi_done);
        } else {
            WinHttpQueryDataAvailable(x->req, 0);
        }
        break;
    case WINHTTP_CALLBACK_STATUS_REQUEST_ERROR:
        multi_errors++;
        if (__atomic_add_fetch(&multi_finished, 1, __ATOMIC_SEQ_CST) == NREQ) SetEvent(multi_done);
        break;
    case WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING:
        x->closing++;
        break;
    default:
        break;
    }
}

static int order_ok(const struct mctx *x) {
    // SENDREQUEST_COMPLETE, HEADERS_AVAILABLE, DATA_AVAILABLE/READ_COMPLETE
    // pairs, the last read 0 bytes; nothing else.
    if (x->n < 4 || (x->n - 2) % 2) return 0;
    if (x->log[0] != WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE) return 0;
    if (x->log[1] != WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE) return 0;
    for (int i = 2; i + 1 < x->n; i += 2)
        if (x->log[i] != WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE || x->log[i + 1] != WINHTTP_CALLBACK_STATUS_READ_COMPLETE)
            return 0;
    return 1;
}

static void multi_tests(void) {
    multi_done = CreateEventW(0, TRUE, FALSE, 0);
    HINTERNET s = WinHttpOpen(L"t46-winhttp/1", WINHTTP_ACCESS_TYPE_NO_PROXY, 0, 0, WINHTTP_FLAG_ASYNC);
    WinHttpSetStatusCallback(s, multi_cb, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
    WinHttpSetTimeouts(s, 30000, 30000, 30000, 30000);
    HINTERNET c = WinHttpConnect(s, L"127.0.0.1", port, 0);
    int sent_ok = 0;
    for (int i = 0; i < NREQ; i++) {
        m[i].idx = i;
        m[i].req = WinHttpOpenRequest(c, L"GET", L"/multi", 0, 0, 0, 0);
        sent_ok += WinHttpSendRequest(m[i].req, 0, 0, 0, 0, 0, (DWORD_PTR)&m[i]) == 1;
    }
    expect("multi.sent", sent_ok, NREQ);
    expect("multi.done", WaitForSingleObject(multi_done, 60000), WAIT_OBJECT_0);
    expect("multi.errors", multi_errors, 0);
    int in_order = 0, bodies = 0;
    for (int i = 0; i < NREQ; i++) {
        in_order += order_ok(&m[i]);
        bodies += m[i].body == 5 && memeq(mbuf[i], "multi", 5);
    }
    expect("multi.order_per_request", in_order, NREQ);
    expect("multi.bodies", bodies, NREQ);
    // The server held every answer until the 64th send completed: the
    // first 64 callbacks are the sends, the requests' others interleave.
    int sends_first = nseq >= NREQ;
    for (int i = 0; i < NREQ && sends_first; i++)
        sends_first = seq[i] == bit(WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE);
    expect("multi.sends_first", sends_first, 1);
    // One callback thread per process: every callback on it, and it is the
    // one that ran the first asynchronous section's callbacks.
    expect("multi.one_thread", multi_other_threads, 0);
    expect("multi.not_main", multi_tid != GetCurrentThreadId(), 1);
    expect("multi.same_thread_as_before", multi_tid == async_cb_tid, 1);
    int closed = 0, closing = 0;
    for (int i = 0; i < NREQ; i++) {
        closed += WinHttpCloseHandle(m[i].req);
        closing += m[i].closing;
    }
    expect("multi.closed", closed, NREQ);
    expect("multi.closing", closing, NREQ);
    WinHttpCloseHandle(c);
    WinHttpCloseHandle(s);
}

// ---- D751: closing a request with an operation in flight ----

static DWORD cancel_events[8];
static int ncancel;
static DWORD cancel_api, cancel_error, cancel_thread_ok;
static HANDLE cancel_sent;

static void CALLBACK cancel_cb(HINTERNET h, DWORD_PTR context, DWORD st, LPVOID info, DWORD len) {
    (void)h;
    (void)len;
    if (!context) return;
    if (ncancel < 8) cancel_events[ncancel++] = st;
    if (st == WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE) {
        WinHttpReceiveResponse((HINTERNET)context, 0);
        SetEvent(cancel_sent);
    } else if (st == WINHTTP_CALLBACK_STATUS_REQUEST_ERROR) {
        WINHTTP_ASYNC_RESULT *r = (WINHTTP_ASYNC_RESULT *)info;
        cancel_api = (DWORD)r->dwResult;
        cancel_error = r->dwError;
        cancel_thread_ok = GetCurrentThreadId() == main_tid;
    }
}

static void cancel_tests(void) {
    cancel_sent = CreateEventW(0, FALSE, FALSE, 0);
    HINTERNET s = WinHttpOpen(L"t46-winhttp/1", WINHTTP_ACCESS_TYPE_NO_PROXY, 0, 0, WINHTTP_FLAG_ASYNC);
    WinHttpSetStatusCallback(s, cancel_cb, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
    HINTERNET c = WinHttpConnect(s, L"127.0.0.1", port, 0);
    HINTERNET r = WinHttpOpenRequest(c, L"GET", L"/hang", 0, 0, 0, 0);
    expect("cancel.send", WinHttpSendRequest(r, 0, 0, 0, 0, 0, (DWORD_PTR)r), 1);
    expect("cancel.sent", WaitForSingleObject(cancel_sent, 20000), WAIT_OBJECT_0);
    Sleep(50);
    // The receive waits for an answer the server holds back: close now.
    expect("cancel.close", WinHttpCloseHandle(r), 1);
    expect("cancel.events", ncancel, 3);
    expect("cancel.error_event", ncancel > 1 ? cancel_events[1] : 0, WINHTTP_CALLBACK_STATUS_REQUEST_ERROR);
    expect("cancel.api", cancel_api, API_RECEIVE_RESPONSE);
    expect("cancel.error", cancel_error, ERROR_WINHTTP_OPERATION_CANCELLED);
    expect("cancel.on_closing_thread", cancel_thread_ok, 1);
    expect("cancel.closing_last", ncancel > 2 ? cancel_events[2] : 0, WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING);
    SetEvent(hang_go);
    WinHttpCloseHandle(c);
    WinHttpCloseHandle(s);
}

void entry(void) {
    start_server();
    crack_tests();
    sync_tests();
    async_tests();
    multi_tests();
    cancel_tests();
    out(failures ? "t46_winhttp failed\n" : "t46_winhttp ok\n");
    ExitProcess(failures);
}
