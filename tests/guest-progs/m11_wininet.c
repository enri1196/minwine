// level: kernel32-only
// link: ws2_32 wininet
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D835): wininet.dll's HTTP client against this program's own
// loopback HTTP/1.1 server (a winsock thread on 127.0.0.1); nothing leaves
// the machine. The functions The Last of Us Part I (W) and Hogwarts Legacy
// (A) import:
//
// - handles: NULL and wrong-kind handles, state errors before a send, the
//   hierarchy (closing a session closes its connects and requests);
// - W: InternetOpenW, InternetConnectW, HttpOpenRequestW,
//   HttpAddRequestHeadersW (ADD_IF_NEW, COALESCE, REPLACE), HttpSendRequestW,
//   HttpQueryInfoW (STATUS_CODE as a number, status text, Content-Length,
//   CUSTOM with the name in the buffer and the index protocol, a missing
//   header, a NULL buffer's size, RAW_HEADERS_CRLF, RAW_HEADERS, DATE as a
//   SYSTEMTIME, the request headers), InternetReadFile to the end (TRUE with
//   0 bytes), a redirect followed and one not (NO_AUTO_REDIRECT), a
//   200000-byte body in pieces, a refused connection, TLS against a plain
//   server, a receive timeout through InternetSetOptionW;
// - A: InternetOpenA, InternetConnectA, HttpOpenRequestA, HttpSendRequestA
//   with headers and a body, HttpQueryInfoA, InternetQueryOptionA,
//   InternetSetOptionA;
// - InternetCreateUrlW and InternetTimeToSystemTimeW.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. Values D835 marks as
// chosen print as "observe <name> <value>" lines. No native run (D835).

#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>
#include <wininet.h>
#include "k32.h"

#ifndef HTTP_QUERY_FLAG_NUMBER64
#define HTTP_QUERY_FLAG_NUMBER64 0x08000000
#endif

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

static int seq(const char *a, const char *b) {
    while (*a && *a == *b) a++, b++;
    return *a == *b;
}

static void wcpy(wchar_t *d, const wchar_t *s) {
    while ((*d++ = *s++)) {}
}

static void scpy(char *d, const char *s) {
    while ((*d++ = *s++)) {}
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
static unsigned short port, refused_port;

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

static void put_dec(char *dst, int *at, int v) {
    char d[12];
    int n = 0;
    do d[n++] = (char)('0' + v % 10), v /= 10; while (v);
    while (n) dst[(*at)++] = d[--n];
}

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
    if (cl) body_len = parse_dec(cl + 15);
    int head = (int)(end - req) + 4;
    while (n - head < body_len && n < (int)sizeof req - 1) {
        int k = recv(c, req + n, (int)sizeof req - 1 - n, 0);
        if (k <= 0) break;
        n += k;
    }
    if (memeq(req, "GET /hello ", 11)) {
        send_str(c,
                 "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nX-Test: yes\r\nX-Twice: one\r\nX-Twice: two\r\n"
                 "Date: Sun, 06 Nov 1994 08:49:37 GMT\r\n\r\nhello");
    } else if (memeq(req, "GET /redir ", 11)) {
        send_str(c, "HTTP/1.1 302 Found\r\nLocation: /hello\r\nContent-Length: 0\r\n\r\n");
    } else if (memeq(req, "GET /big ", 9)) {
        send_str(c, "HTTP/1.1 200 OK\r\nContent-Length: 200000\r\n\r\n");
        send_all(c, big, (int)sizeof big);
    } else if (memeq(req, "GET /slow ", 10)) {
        Sleep(1500);
        send_str(c, "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nlate");
    } else if (memeq(req, "POST /echo ", 11) || memeq(req, "GET /echo ", 10)) {
        // The request's head and body back, as the body.
        static char resp[9000];
        int at = 0;
        const char *h1 = "HTTP/1.1 201 Created\r\nContent-Length: ";
        for (int i = 0; h1[i]; i++) resp[at++] = h1[i];
        put_dec(resp, &at, n);
        resp[at++] = '\r', resp[at++] = '\n', resp[at++] = '\r', resp[at++] = '\n';
        for (int i = 0; i < n; i++) resp[at++] = req[i];
        send_all(c, resp, at);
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

static void start_server(void) {
    WSADATA wd;
    WSAStartup(MAKEWORD(2, 2), &wd);
    for (int i = 0; i < (int)sizeof big; i++) big[i] = (char)(i % 251);
    listener = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    bind(listener, (struct sockaddr *)&a, sizeof a);
    listen(listener, 16);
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
    CloseHandle(CreateThread(0, 0, server, 0, 0, 0));
}

/// Read the whole body with InternetReadFile in `piece`-byte calls.
static long long read_all(HINTERNET r, char *dst, long long cap, DWORD piece, int *short_reads) {
    long long total = 0;
    static char tmp[8192];
    for (;;) {
        DWORD got = 12345;
        if (!InternetReadFile(r, tmp, piece, &got)) return -1;
        if (got == 0) return total;
        if (got < piece && short_reads) (*short_reads)++;
        for (DWORD i = 0; i < got && total + i < cap; i++) dst[total + i] = tmp[i];
        total += got;
    }
}

// ---- handles ----

static void handle_tests(void) {
    SetLastError(0);
    expect("handles.connect_null", InternetConnectW(0, L"127.0.0.1", port, 0, 0, INTERNET_SERVICE_HTTP, 0, 0) == 0, 1);
    expect("handles.connect_null_error", GetLastError(), ERROR_INVALID_HANDLE);
    expect("handles.bad_access", InternetOpenW(L"a", 7, 0, 0, 0) == 0, 1);
    expect("handles.bad_access_error", GetLastError(), ERROR_INVALID_PARAMETER);
    expect("handles.proxy_without_list", InternetOpenW(L"a", INTERNET_OPEN_TYPE_PROXY, 0, 0, 0) == 0, 1);
    expect("handles.proxy_without_list_error", GetLastError(), ERROR_INVALID_PARAMETER);
    HINTERNET s = InternetOpenW(L"m11-wininet/1", INTERNET_OPEN_TYPE_DIRECT, 0, 0, 0);
    expect("handles.session", s != 0, 1);
    expect("handles.request_on_session", HttpOpenRequestW(s, L"GET", L"/", 0, 0, 0, 0, 0) == 0, 1);
    expect("handles.request_on_session_error", GetLastError(), ERROR_INTERNET_INCORRECT_HANDLE_TYPE);
    DWORD got = 0;
    char b[16];
    expect("handles.read_session", InternetReadFile(s, b, sizeof b, &got), 0);
    expect("handles.read_session_error", GetLastError(), ERROR_INTERNET_INCORRECT_HANDLE_TYPE);
    expect("handles.ftp", InternetConnectW(s, L"127.0.0.1", 21, 0, 0, INTERNET_SERVICE_FTP, 0, 0) == 0, 1);
    observe("handles.ftp_error", GetLastError());
    HINTERNET c = InternetConnectW(s, L"127.0.0.1", port, 0, 0, INTERNET_SERVICE_HTTP, 0, 7);
    expect("handles.connect", c != 0, 1);
    expect("handles.connect_on_connect", InternetConnectW(c, L"h", 80, 0, 0, INTERNET_SERVICE_HTTP, 0, 0) == 0, 1);
    expect("handles.connect_on_connect_error", GetLastError(), ERROR_INTERNET_INCORRECT_HANDLE_TYPE);
    HINTERNET r = HttpOpenRequestW(c, L"GET", L"/hello", 0, 0, 0, 0, 0);
    expect("handles.request", r != 0, 1);
    DWORD size = sizeof b;
    expect("state.query_before_send", HttpQueryInfoW(r, HTTP_QUERY_STATUS_CODE, b, &size, 0), 0);
    expect("state.query_before_send_error", GetLastError(), ERROR_INTERNET_INCORRECT_HANDLE_STATE);
    expect("state.read_before_send", InternetReadFile(r, b, sizeof b, &got), 0);
    expect("state.read_before_send_error", GetLastError(), ERROR_INTERNET_INCORRECT_HANDLE_STATE);
    // Closing the session closes the connect and the request too.
    expect("hierarchy.close_session", InternetCloseHandle(s), 1);
    expect("hierarchy.request_gone", InternetCloseHandle(r), 0);
    expect("hierarchy.request_gone_error", GetLastError(), ERROR_INVALID_HANDLE);
    expect("hierarchy.connect_gone", InternetCloseHandle(c), 0);
    expect("hierarchy.close_null", InternetCloseHandle(0), 0);
    expect("hierarchy.close_null_error", GetLastError(), ERROR_INVALID_HANDLE);
}

// ---- options ----

static void option_tests(void) {
    HINTERNET s = InternetOpenA("m11-wininet-a/1", INTERNET_OPEN_TYPE_DIRECT, 0, 0, 0);
    HINTERNET c = InternetConnectA(s, "127.0.0.1", (INTERNET_PORT)port, 0, 0, INTERNET_SERVICE_HTTP, 0, 0);
    HINTERNET r = HttpOpenRequestA(c, "GET", "/hello", 0, 0, 0, 0, 0);
    DWORD v = 0, size = sizeof v;
    expect("option.type_session", InternetQueryOptionA(s, INTERNET_OPTION_HANDLE_TYPE, &v, &size), 1);
    expect("option.type_session_value", v, INTERNET_HANDLE_TYPE_INTERNET);
    size = sizeof v;
    InternetQueryOptionA(c, INTERNET_OPTION_HANDLE_TYPE, &v, &size);
    expect("option.type_connect", v, INTERNET_HANDLE_TYPE_CONNECT_HTTP);
    size = sizeof v;
    InternetQueryOptionA(r, INTERNET_OPTION_HANDLE_TYPE, &v, &size);
    expect("option.type_request", v, INTERNET_HANDLE_TYPE_HTTP_REQUEST);
    size = 2;
    expect("option.small", InternetQueryOptionA(r, INTERNET_OPTION_HANDLE_TYPE, &v, &size), 0);
    expect("option.small_error", GetLastError(), ERROR_INSUFFICIENT_BUFFER);
    expect("option.small_size", size, 4);
    char agent[64];
    size = sizeof agent;
    expect("option.agent", InternetQueryOptionA(r, INTERNET_OPTION_USER_AGENT, agent, &size), 1);
    expect("option.agent_value", seq(agent, "m11-wininet-a/1"), 1);
    expect("option.agent_size", size, 15);
    size = 4;
    expect("option.agent_small", InternetQueryOptionA(s, INTERNET_OPTION_USER_AGENT, agent, &size), 0);
    expect("option.agent_small_size", size, 16);
    v = 4321;
    expect("option.set_timeout", InternetSetOptionA(r, INTERNET_OPTION_RECEIVE_TIMEOUT, &v, sizeof v), 1);
    v = 0;
    size = sizeof v;
    InternetQueryOptionA(r, INTERNET_OPTION_RECEIVE_TIMEOUT, &v, &size);
    expect("option.timeout", v, 4321);
    expect("option.bad_length", InternetSetOptionA(r, INTERNET_OPTION_RECEIVE_TIMEOUT, &v, 2), 0);
    expect("option.bad_length_error", GetLastError(), ERROR_INTERNET_BAD_OPTION_LENGTH);
    expect("option.unknown", InternetSetOptionA(r, 9999, &v, sizeof v), 0);
    expect("option.unknown_error", GetLastError(), ERROR_INTERNET_INVALID_OPTION);
    expect("option.not_settable", InternetSetOptionA(r, INTERNET_OPTION_HANDLE_TYPE, &v, sizeof v), 0);
    expect("option.not_settable_error", GetLastError(), ERROR_INTERNET_OPTION_NOT_SETTABLE);
    DWORD_PTR ctx = 0x1234, ctx_out = 0;
    expect("option.context_set", InternetSetOptionA(r, INTERNET_OPTION_CONTEXT_VALUE, &ctx, sizeof ctx), 1);
    size = sizeof ctx_out;
    InternetQueryOptionA(r, INTERNET_OPTION_CONTEXT_VALUE, &ctx_out, &size);
    expect("option.context", ctx_out, 0x1234);
    v = SECURITY_FLAG_IGNORE_UNKNOWN_CA;
    expect("option.ignore_ca", InternetSetOptionA(r, INTERNET_OPTION_SECURITY_FLAGS, &v, sizeof v), 0);
    observe("option.ignore_ca_error", GetLastError());
    expect("option.global_refresh", InternetSetOptionA(0, INTERNET_OPTION_SETTINGS_CHANGED, 0, 0), 1);
    INTERNET_VERSION_INFO vi = {0};
    size = sizeof vi;
    expect("option.version", InternetQueryOptionA(0, INTERNET_OPTION_VERSION, &vi, &size), 1);
    expect("option.version_value", vi.dwMajorVersion * 10 + vi.dwMinorVersion, 12);
    expect("option.null_len", InternetQueryOptionA(r, INTERNET_OPTION_HANDLE_TYPE, &v, 0), 0);
    expect("option.null_len_error", GetLastError(), ERROR_INVALID_PARAMETER);
    // A new agent goes with the next request.
    expect("option.set_agent", InternetSetOptionA(s, INTERNET_OPTION_USER_AGENT, "agent-two", 9), 1);
    HINTERNET e = HttpOpenRequestA(c, "GET", "/echo", 0, 0, 0, 0, 0);
    expect("option.agent_send", HttpSendRequestA(e, 0, 0, 0, 0), 1);
    static char body[9000];
    long long n = read_all(e, body, sizeof body, 4096, 0);
    expect("option.agent_sent", n > 0 && find(body, (int)n, "User-Agent: agent-two\r\n") != 0, 1);
    InternetCloseHandle(e);
    InternetCloseHandle(r);
    InternetCloseHandle(c);
    InternetCloseHandle(s);
}

// ---- W requests ----

static void w_tests(void) {
    HINTERNET s = InternetOpenW(L"m11-wininet/1", INTERNET_OPEN_TYPE_DIRECT, 0, 0, 0);
    HINTERNET c = InternetConnectW(s, L"127.0.0.1", port, 0, 0, INTERNET_SERVICE_HTTP, 0, 0);
    const wchar_t *types[] = {L"text/plain", L"*/*", 0};
    HINTERNET r = HttpOpenRequestW(c, L"GET", L"/hello", 0, 0, types, INTERNET_FLAG_RELOAD, 0);
    expect("get.open", r != 0, 1);
    expect("get.add", HttpAddRequestHeadersW(r, L"X-Custom: Q\r\n", (DWORD)-1, HTTP_ADDREQ_FLAG_ADD), 1);
    expect("get.add_if_new", HttpAddRequestHeadersW(r, L"x-custom: R", (DWORD)-1, HTTP_ADDREQ_FLAG_ADD_IF_NEW), 0);
    expect("get.add_if_new_error", GetLastError(), ERROR_HTTP_HEADER_ALREADY_EXISTS);
    expect("get.add_bad", HttpAddRequestHeadersW(r, L"no colon here", (DWORD)-1, 0), 0);
    expect("get.add_bad_error", GetLastError(), ERROR_HTTP_INVALID_HEADER);
    expect("get.replace_missing", HttpAddRequestHeadersW(r, L"X-None: 1", (DWORD)-1, HTTP_ADDREQ_FLAG_REPLACE), 0);
    expect("get.replace_missing_error", GetLastError(), ERROR_HTTP_HEADER_NOT_FOUND);
    static wchar_t buf[1024];
    DWORD size = sizeof buf;
    // The request headers before the send: those added.
    wcpy(buf, L"X-Custom");
    expect("get.request_header", HttpQueryInfoW(r, HTTP_QUERY_CUSTOM | HTTP_QUERY_FLAG_REQUEST_HEADERS, buf, &size, 0), 1);
    expect("get.request_header_value", weq(buf, L"Q"), 1);
    expect("get.send", HttpSendRequestW(r, 0, 0, 0, 0), 1);
    DWORD code = 0;
    size = sizeof code;
    expect("get.status_ok", HttpQueryInfoW(r, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, &code, &size, 0), 1);
    expect("get.status", code, 200);
    expect("get.status_size", size, 4);
    unsigned long long code64 = 0;
    size = sizeof code64;
    HttpQueryInfoW(r, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER64, &code64, &size, 0);
    expect("get.status64", code64, 200);
    expect("get.status64_size", size, 8);
    size = sizeof buf;
    HttpQueryInfoW(r, HTTP_QUERY_STATUS_CODE, buf, &size, 0);
    expect("get.status_text_form", weq(buf, L"200"), 1);
    expect("get.status_text_form_size", size, 6);
    size = sizeof buf;
    HttpQueryInfoW(r, HTTP_QUERY_STATUS_TEXT, buf, &size, 0);
    expect("get.reason", weq(buf, L"OK"), 1);
    size = sizeof buf;
    HttpQueryInfoW(r, HTTP_QUERY_VERSION, buf, &size, 0);
    expect("get.version", weq(buf, L"HTTP/1.1"), 1);
    size = sizeof buf;
    HttpQueryInfoW(r, HTTP_QUERY_CONTENT_LENGTH, buf, &size, 0);
    expect("get.content_length", weq(buf, L"5"), 1);
    DWORD index = 0;
    wcpy(buf, L"X-Twice");
    size = sizeof buf;
    expect("get.custom_0", HttpQueryInfoW(r, HTTP_QUERY_CUSTOM, buf, &size, &index), 1);
    expect("get.custom_0_value", weq(buf, L"one"), 1);
    expect("get.custom_index", index, 1);
    wcpy(buf, L"x-twice");
    size = sizeof buf;
    HttpQueryInfoW(r, HTTP_QUERY_CUSTOM, buf, &size, &index);
    expect("get.custom_1_value", weq(buf, L"two"), 1);
    wcpy(buf, L"X-Twice");
    size = sizeof buf;
    expect("get.custom_end", HttpQueryInfoW(r, HTTP_QUERY_CUSTOM, buf, &size, &index), 0);
    expect("get.custom_end_error", GetLastError(), ERROR_HTTP_HEADER_NOT_FOUND);
    size = sizeof buf;
    expect("get.missing", HttpQueryInfoW(r, HTTP_QUERY_LOCATION, buf, &size, 0), 0);
    expect("get.missing_error", GetLastError(), ERROR_HTTP_HEADER_NOT_FOUND);
    size = sizeof buf;
    expect("get.bad_level", HttpQueryInfoW(r, 200, buf, &size, 0), 0);
    expect("get.bad_level_error", GetLastError(), ERROR_HTTP_INVALID_QUERY_REQUEST);
    size = 0;
    expect("get.null_buffer", HttpQueryInfoW(r, HTTP_QUERY_RAW_HEADERS_CRLF, 0, &size, 0), 0);
    expect("get.null_buffer_error", GetLastError(), ERROR_INSUFFICIENT_BUFFER);
    DWORD need = size;
    size = sizeof buf;
    expect("get.raw_crlf", HttpQueryInfoW(r, HTTP_QUERY_RAW_HEADERS_CRLF, buf, &size, 0), 1);
    expect("get.raw_crlf_size", size, need - 2);
    expect("get.raw_crlf_status_line", wprefix(buf, L"HTTP/1.1 200 OK\r\n"), 1);
    expect("get.raw_crlf_end", size >= 8 && weq(buf + size / 2 - 4, L"\r\n\r\n"), 1);
    size = sizeof buf;
    expect("get.raw", HttpQueryInfoW(r, HTTP_QUERY_RAW_HEADERS, buf, &size, 0), 1);
    expect("get.raw_first", weq(buf, L"HTTP/1.1 200 OK"), 1);
    expect("get.raw_double_nul", buf[size / 2 - 1] == 0 && buf[size / 2] == 0, 1);
    SYSTEMTIME st = {0};
    size = sizeof st;
    expect("get.date", HttpQueryInfoW(r, HTTP_QUERY_DATE | HTTP_QUERY_FLAG_SYSTEMTIME, &st, &size, 0), 1);
    expect("get.date_value", st.wYear * 10000 + st.wMonth * 100 + st.wDay, 19941106);
    expect("get.date_time", st.wHour * 10000 + st.wMinute * 100 + st.wSecond, 84937);
    expect("get.date_weekday", st.wDayOfWeek, 0);
    wcpy(buf, L"X-Custom");
    size = sizeof buf;
    expect("get.sent_header", HttpQueryInfoW(r, HTTP_QUERY_CUSTOM | HTTP_QUERY_FLAG_REQUEST_HEADERS, buf, &size, 0), 1);
    expect("get.sent_header_value", weq(buf, L"Q"), 1);
    size = sizeof buf;
    HttpQueryInfoW(r, HTTP_QUERY_ACCEPT | HTTP_QUERY_FLAG_REQUEST_HEADERS, buf, &size, 0);
    expect("get.accept_sent", weq(buf, L"text/plain, */*"), 1);
    size = sizeof buf;
    HttpQueryInfoW(r, HTTP_QUERY_REQUEST_METHOD, buf, &size, 0);
    expect("get.method", weq(buf, L"GET"), 1);
    char body[64];
    int shorts = 0;
    expect("get.body_len", read_all(r, body, sizeof body, 2, &shorts), 5);
    expect("get.body", memeq(body, "hello", 5), 1);
    DWORD got = 7;
    expect("get.read_end", InternetReadFile(r, body, sizeof body, &got), 1);
    expect("get.read_end_zero", got, 0);
    expect("get.close", InternetCloseHandle(r), 1);
    expect("get.close_again", InternetCloseHandle(r), 0);
    expect("get.close_again_error", GetLastError(), ERROR_INVALID_HANDLE);

    // Header edits, seen by the server.
    r = HttpOpenRequestW(c, L"GET", L"/echo", 0, 0, 0, 0, 0);
    HttpAddRequestHeadersW(r, L"Accept: a\r\nX-Gone: 1\r\nX-Swap: old", (DWORD)-1, HTTP_ADDREQ_FLAG_ADD);
    HttpAddRequestHeadersW(r, L"Accept: b", (DWORD)-1, HTTP_ADDREQ_FLAG_COALESCE_WITH_COMMA);
    HttpAddRequestHeadersW(r, L"X-Gone:", (DWORD)-1, HTTP_ADDREQ_FLAG_REPLACE);
    HttpAddRequestHeadersW(r, L"X-Swap: new", (DWORD)-1, HTTP_ADDREQ_FLAG_REPLACE);
    // Headers given to the send join the request's.
    expect("edit.send", HttpSendRequestW(r, L"X-Send: 1", (DWORD)-1, 0, 0), 1);
    static char echo[9000];
    long long n = read_all(r, echo, sizeof echo, 4096, 0);
    expect("edit.coalesced", find(echo, (int)n, "Accept: a, b\r\n") != 0, 1);
    expect("edit.removed", find(echo, (int)n, "X-Gone") == 0, 1);
    expect("edit.replaced", find(echo, (int)n, "X-Swap: new\r\n") != 0, 1);
    expect("edit.send_header", find(echo, (int)n, "X-Send: 1\r\n") != 0, 1);
    expect("edit.agent", find(echo, (int)n, "User-Agent: m11-wininet/1\r\n") != 0, 1);
    InternetCloseHandle(r);

    // A redirect, followed; and not, with NO_AUTO_REDIRECT.
    r = HttpOpenRequestW(c, L"GET", L"/redir", 0, 0, 0, 0, 0);
    expect("redirect.send", HttpSendRequestW(r, 0, 0, 0, 0), 1);
    size = sizeof code;
    HttpQueryInfoW(r, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, &code, &size, 0);
    expect("redirect.status", code, 200);
    expect("redirect.body_len", read_all(r, body, sizeof body, 4096, 0), 5);
    InternetCloseHandle(r);
    r = HttpOpenRequestW(c, L"GET", L"/redir", 0, 0, 0, INTERNET_FLAG_NO_AUTO_REDIRECT, 0);
    expect("no_redirect.send", HttpSendRequestW(r, 0, 0, 0, 0), 1);
    size = sizeof code;
    HttpQueryInfoW(r, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, &code, &size, 0);
    expect("no_redirect.status", code, 302);
    size = sizeof buf;
    HttpQueryInfoW(r, HTTP_QUERY_LOCATION, buf, &size, 0);
    expect("no_redirect.location", weq(buf, L"/hello"), 1);
    InternetCloseHandle(r);

    // A large body: each read fills the buffer until the end.
    static char got_big[200000];
    r = HttpOpenRequestW(c, L"GET", L"/big", 0, 0, 0, 0, 0);
    HttpSendRequestW(r, 0, 0, 0, 0);
    shorts = 0;
    expect("big.len", read_all(r, got_big, sizeof got_big, 3000, &shorts), 200000);
    expect("big.full_reads", shorts, 1);
    int same = 1;
    for (int i = 0; i < 200000; i++) if (got_big[i] != big[i]) same = 0;
    expect("big.same", same, 1);
    InternetCloseHandle(r);

    // A receive timeout through InternetSetOptionW.
    r = HttpOpenRequestW(c, L"GET", L"/slow", 0, 0, 0, 0, 0);
    DWORD ms = 300;
    expect("timeout.set", InternetSetOptionW(r, INTERNET_OPTION_RECEIVE_TIMEOUT, &ms, sizeof ms), 1);
    DWORD t0 = GetTickCount();
    expect("timeout.send", HttpSendRequestW(r, 0, 0, 0, 0), 0);
    expect("timeout.error", GetLastError(), ERROR_INTERNET_TIMEOUT);
    expect("timeout.quick", GetTickCount() - t0 < 1400, 1);
    InternetCloseHandle(r);

    // TLS against a plain server: the handshake fails.
    r = HttpOpenRequestW(c, L"GET", L"/hello", 0, 0, 0, INTERNET_FLAG_SECURE, 0);
    expect("tls_plain.send", HttpSendRequestW(r, 0, 0, 0, 0), 0);
    observe("tls_plain.error", GetLastError());
    InternetCloseHandle(r);

    // A refused connection.
    HINTERNET c2 = InternetConnectW(s, L"127.0.0.1", refused_port, 0, 0, INTERNET_SERVICE_HTTP, 0, 0);
    r = HttpOpenRequestW(c2, L"GET", L"/", 0, 0, 0, 0, 0);
    expect("refused.send", HttpSendRequestW(r, 0, 0, 0, 0), 0);
    expect("refused.error", GetLastError(), ERROR_INTERNET_CANNOT_CONNECT);
    InternetCloseHandle(c2);
    InternetCloseHandle(c);
    InternetCloseHandle(s);
}

// ---- A requests ----

static void a_tests(void) {
    HINTERNET s = InternetOpenA("m11-wininet-a/1", INTERNET_OPEN_TYPE_PRECONFIG, 0, 0, 0);
    expect("a.session", s != 0, 1);
    HINTERNET c = InternetConnectA(s, "127.0.0.1", (INTERNET_PORT)port, 0, 0, INTERNET_SERVICE_HTTP, 0, 0);
    HINTERNET r = HttpOpenRequestA(c, "POST", "/echo", "HTTP/1.1", 0, 0, 0, 0);
    expect("a.open", r != 0, 1);
    const char data[] = "{\"twelve\":1}";
    const char *hdrs = "Content-Type: application/json\r\nX-Custom: Q\r\n";
    expect("a.send", HttpSendRequestA(r, hdrs, (DWORD)slen(hdrs), (LPVOID)data, 12), 1);
    char buf[256];
    DWORD size = sizeof buf;
    expect("a.status_ok", HttpQueryInfoA(r, HTTP_QUERY_STATUS_CODE, buf, &size, 0), 1);
    expect("a.status", seq(buf, "201"), 1);
    expect("a.status_size", size, 3);
    size = 2;
    expect("a.small", HttpQueryInfoA(r, HTTP_QUERY_STATUS_TEXT, buf, &size, 0), 0);
    expect("a.small_error", GetLastError(), ERROR_INSUFFICIENT_BUFFER);
    expect("a.small_size", size, 8);
    size = sizeof buf;
    HttpQueryInfoA(r, HTTP_QUERY_STATUS_TEXT, buf, &size, 0);
    expect("a.reason", seq(buf, "Created"), 1);
    DWORD len = 0;
    size = sizeof len;
    expect("a.length_ok", HttpQueryInfoA(r, HTTP_QUERY_CONTENT_LENGTH | HTTP_QUERY_FLAG_NUMBER, &len, &size, 0), 1);
    size = sizeof buf;
    scpy(buf, "X-Missing");
    expect("a.custom_missing", HttpQueryInfoA(r, HTTP_QUERY_CUSTOM, buf, &size, 0), 0);
    expect("a.custom_missing_error", GetLastError(), ERROR_HTTP_HEADER_NOT_FOUND);
    static char echo[9000];
    long long n = read_all(r, echo, sizeof echo, 100, 0);
    expect("a.body_len", n, len);
    expect("a.posted_line", memeq(echo, "POST /echo HTTP/1.1\r\n", 21), 1);
    expect("a.posted_type", find(echo, (int)n, "Content-Type: application/json\r\n") != 0, 1);
    expect("a.posted_length", find(echo, (int)n, "Content-Length: 12\r\n") != 0, 1);
    expect("a.posted_body", n >= 12 && memeq(echo + n - 12, data, 12), 1);
    InternetCloseHandle(r);
    InternetCloseHandle(c);
    InternetCloseHandle(s);
}

// ---- URLs and times ----

static void url_tests(void) {
    URL_COMPONENTSW uc;
    for (int i = 0; i < (int)sizeof uc; i++) ((char *)&uc)[i] = 0;
    uc.dwStructSize = sizeof uc;
    uc.lpszScheme = L"https";
    uc.lpszHostName = L"example.test";
    uc.nPort = 8443;
    uc.lpszUrlPath = L"/a b";
    uc.lpszExtraInfo = L"?q=1";
    wchar_t url[128];
    DWORD len = 128;
    expect("create.ok", InternetCreateUrlW(&uc, 0, url, &len), 1);
    expect("create.url", weq(url, L"https://example.test:8443/a b?q=1"), 1);
    expect("create.len", len, 33);
    len = 128;
    expect("create.escape", InternetCreateUrlW(&uc, ICU_ESCAPE, url, &len), 1);
    expect("create.escaped", weq(url, L"https://example.test:8443/a%20b?q=1"), 1);
    len = 4;
    expect("create.small", InternetCreateUrlW(&uc, 0, url, &len), 0);
    expect("create.small_error", GetLastError(), ERROR_INSUFFICIENT_BUFFER);
    expect("create.small_bytes", len, 68);
    uc.lpszScheme = 0;
    uc.nScheme = INTERNET_SCHEME_HTTP;
    uc.nPort = 80;
    uc.lpszUrlPath = L"/x";
    uc.dwUrlPathLength = 2;
    uc.lpszExtraInfo = 0;
    len = 128;
    expect("create.scheme_number", InternetCreateUrlW(&uc, 0, url, &len), 1);
    expect("create.default_port", weq(url, L"http://example.test/x"), 1);
    uc.dwStructSize = 8;
    len = 128;
    expect("create.size", InternetCreateUrlW(&uc, 0, url, &len), 0);
    expect("create.size_error", GetLastError(), ERROR_INVALID_PARAMETER);

    SYSTEMTIME st;
    const wchar_t *forms[] = {L"Sun, 06 Nov 1994 08:49:37 GMT", L"Sunday, 06-Nov-94 08:49:37 GMT",
                              L"Sun Nov  6 08:49:37 1994"};
    for (int i = 0; i < 3; i++) {
        for (int k = 0; k < (int)sizeof st; k++) ((char *)&st)[k] = 0x55;
        expect("time.ok", InternetTimeToSystemTimeW(forms[i], &st, 0), 1);
        expect("time.date", st.wYear * 10000 + st.wMonth * 100 + st.wDay, 19941106);
        expect("time.clock", st.wHour * 10000 + st.wMinute * 100 + st.wSecond, 84937);
        expect("time.weekday", st.wDayOfWeek, 0);
        expect("time.ms", st.wMilliseconds, 0);
    }
    expect("time.null", InternetTimeToSystemTimeW(0, &st, 0), 0);
    expect("time.null_error", GetLastError(), ERROR_INVALID_PARAMETER);
    observe("time.garbage", InternetTimeToSystemTimeW(L"not a date", &st, 0));
}

void entry(void) {
    start_server();
    handle_tests();
    option_tests();
    w_tests();
    a_tests();
    url_tests();
    out(failures ? "m11_wininet failed\n" : "m11_wininet ok\n");
    ExitProcess((UINT)failures);
}
