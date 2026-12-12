// level: kernel32-only
// link: ws2_32 winhttp
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D835): the five winhttp.dll functions Hogwarts Legacy and God of War
// Ragnarok import, against this program's own loopback HTTP/1.1 server (a
// winsock thread on 127.0.0.1); nothing leaves the machine.
//
// - WinHttpCheckPlatform; WinHttpGetDefaultProxyConfiguration and
//   WinHttpGetIEProxyConfigForCurrentUser (no proxy, no strings);
// - WinHttpAddRequestHeaders: ADD, ADD_IF_NEW, COALESCE, REPLACE (and
//   removal), a bad line, seen by the server and in the request headers;
// - WinHttpSetOption: the redirect policy (NEVER on a request and on a
//   session), DISABLE_FEATURE's redirects, a receive timeout, the context
//   value, the secure protocols, decompression, handle kinds, buffer
//   lengths and an unknown option.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. Values D835 marks as
// chosen print as "observe <name> <value>" lines. No native run (D835).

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

static char req[8192];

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
    if (memeq(req, "GET /redir ", 11)) {
        send_str(c, "HTTP/1.1 302 Found\r\nLocation: /echo\r\nContent-Length: 0\r\n\r\n");
    } else if (memeq(req, "GET /slow ", 10)) {
        Sleep(1500);
        send_str(c, "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nlate");
    } else if (memeq(req, "GET /echo ", 10)) {
        // The request's head back, as the body.
        static char resp[9000];
        int at = 0;
        const char *h1 = "HTTP/1.1 200 OK\r\nContent-Length: ";
        for (int i = 0; h1[i]; i++) resp[at++] = h1[i];
        char d[12];
        int k = 0, v = n;
        do d[k++] = (char)('0' + v % 10), v /= 10; while (v);
        while (k) resp[at++] = d[--k];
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

static long long read_all(HINTERNET r, char *dst, long long cap) {
    long long total = 0;
    static char tmp[4096];
    for (;;) {
        DWORD got = 0;
        if (!WinHttpReadData(r, tmp, sizeof tmp, &got)) return -1;
        if (got == 0) return total;
        for (DWORD i = 0; i < got && total + i < cap; i++) dst[total + i] = tmp[i];
        total += got;
    }
}

static DWORD status_of(HINTERNET r) {
    DWORD code = 0, size = sizeof code;
    WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, 0, &code, &size, 0);
    return code;
}

static void proxy_tests(void) {
    expect("platform", WinHttpCheckPlatform(), 1);
    WINHTTP_PROXY_INFO pi;
    for (int i = 0; i < (int)sizeof pi; i++) ((char *)&pi)[i] = 0x55;
    expect("proxy.default", WinHttpGetDefaultProxyConfiguration(&pi), 1);
    expect("proxy.default_type", pi.dwAccessType, WINHTTP_ACCESS_TYPE_NO_PROXY);
    expect("proxy.default_strings", pi.lpszProxy == 0 && pi.lpszProxyBypass == 0, 1);
    expect("proxy.default_null", WinHttpGetDefaultProxyConfiguration(0), 0);
    expect("proxy.default_null_error", GetLastError(), ERROR_INVALID_PARAMETER);
    WINHTTP_CURRENT_USER_IE_PROXY_CONFIG ie;
    for (int i = 0; i < (int)sizeof ie; i++) ((char *)&ie)[i] = 0x55;
    expect("proxy.ie", WinHttpGetIEProxyConfigForCurrentUser(&ie), 1);
    expect("proxy.ie_auto", ie.fAutoDetect, 0);
    expect("proxy.ie_strings", ie.lpszAutoConfigUrl == 0 && ie.lpszProxy == 0 && ie.lpszProxyBypass == 0, 1);
    expect("proxy.ie_null", WinHttpGetIEProxyConfigForCurrentUser(0), 0);
    expect("proxy.ie_null_error", GetLastError(), ERROR_INVALID_PARAMETER);
}

static void header_tests(HINTERNET c) {
    HINTERNET r = WinHttpOpenRequest(c, L"GET", L"/echo", 0, 0, 0, 0);
    expect("headers.add", WinHttpAddRequestHeaders(r, L"Accept: a\r\nX-Gone: 1\r\nX-Swap: old\r\n", (DWORD)-1,
                                                   WINHTTP_ADDREQ_FLAG_ADD), 1);
    expect("headers.if_new", WinHttpAddRequestHeaders(r, L"accept: z", (DWORD)-1, WINHTTP_ADDREQ_FLAG_ADD_IF_NEW), 0);
    expect("headers.if_new_error", GetLastError(), ERROR_WINHTTP_HEADER_ALREADY_EXISTS);
    expect("headers.coalesce", WinHttpAddRequestHeaders(r, L"Accept: b", (DWORD)-1, WINHTTP_ADDREQ_FLAG_COALESCE_WITH_COMMA), 1);
    expect("headers.remove", WinHttpAddRequestHeaders(r, L"X-Gone:", (DWORD)-1, WINHTTP_ADDREQ_FLAG_REPLACE), 1);
    expect("headers.replace", WinHttpAddRequestHeaders(r, L"X-Swap: new", 11, WINHTTP_ADDREQ_FLAG_REPLACE), 1);
    expect("headers.bad", WinHttpAddRequestHeaders(r, L"bad line", (DWORD)-1, WINHTTP_ADDREQ_FLAG_ADD), 0);
    expect("headers.bad_error", GetLastError(), ERROR_WINHTTP_INVALID_HEADER);
    expect("headers.null", WinHttpAddRequestHeaders(r, 0, 0, WINHTTP_ADDREQ_FLAG_ADD), 0);
    expect("headers.null_error", GetLastError(), ERROR_INVALID_PARAMETER);
    expect("headers.on_connect", WinHttpAddRequestHeaders(c, L"A: b", (DWORD)-1, 0), 0);
    expect("headers.on_connect_error", GetLastError(), ERROR_WINHTTP_INCORRECT_HANDLE_TYPE);
    expect("headers.send", WinHttpSendRequest(r, L"X-Send: 1", (DWORD)-1, 0, 0, 0, 0), 1);
    expect("headers.receive", WinHttpReceiveResponse(r, 0), 1);
    static char echo[9000];
    long long n = read_all(r, echo, sizeof echo);
    expect("headers.coalesced", find(echo, (int)n, "Accept: a, b\r\n") != 0, 1);
    expect("headers.removed", find(echo, (int)n, "X-Gone") == 0, 1);
    expect("headers.replaced", find(echo, (int)n, "X-Swap: new\r\n") != 0, 1);
    expect("headers.send_own", find(echo, (int)n, "X-Send: 1\r\n") != 0, 1);
    static wchar_t buf[256];
    DWORD size = sizeof buf;
    expect("headers.query", WinHttpQueryHeaders(r, WINHTTP_QUERY_CUSTOM | WINHTTP_QUERY_FLAG_REQUEST_HEADERS, L"X-Swap",
                                                buf, &size, 0), 1);
    expect("headers.query_value", weq(buf, L"new"), 1);
    WinHttpCloseHandle(r);
}

static void option_tests(HINTERNET s, HINTERNET c) {
    DWORD v;
    // The redirect policy on a request.
    HINTERNET r = WinHttpOpenRequest(c, L"GET", L"/redir", 0, 0, 0, 0);
    v = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    expect("redirect.set", WinHttpSetOption(r, WINHTTP_OPTION_REDIRECT_POLICY, &v, sizeof v), 1);
    WinHttpSendRequest(r, 0, 0, 0, 0, 0, 0);
    WinHttpReceiveResponse(r, 0);
    expect("redirect.never", status_of(r), 302);
    WinHttpCloseHandle(r);
    r = WinHttpOpenRequest(c, L"GET", L"/redir", 0, 0, 0, 0);
    WinHttpSendRequest(r, 0, 0, 0, 0, 0, 0);
    WinHttpReceiveResponse(r, 0);
    expect("redirect.default", status_of(r), 200);
    WinHttpCloseHandle(r);
    // WINHTTP_DISABLE_REDIRECTS.
    r = WinHttpOpenRequest(c, L"GET", L"/redir", 0, 0, 0, 0);
    v = WINHTTP_DISABLE_REDIRECTS;
    expect("disable.set", WinHttpSetOption(r, WINHTTP_OPTION_DISABLE_FEATURE, &v, sizeof v), 1);
    WinHttpSendRequest(r, 0, 0, 0, 0, 0, 0);
    WinHttpReceiveResponse(r, 0);
    expect("disable.redirects", status_of(r), 302);
    WinHttpCloseHandle(r);
    v = WINHTTP_DISABLE_REDIRECTS;
    expect("disable.on_session", WinHttpSetOption(s, WINHTTP_OPTION_DISABLE_FEATURE, &v, sizeof v), 0);
    expect("disable.on_session_error", GetLastError(), ERROR_WINHTTP_INCORRECT_HANDLE_TYPE);
    // A session's policy goes to the requests opened after.
    HINTERNET s2 = WinHttpOpen(L"m11-winhttp/1", WINHTTP_ACCESS_TYPE_NO_PROXY, 0, 0, 0);
    v = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    expect("redirect.session_set", WinHttpSetOption(s2, WINHTTP_OPTION_REDIRECT_POLICY, &v, sizeof v), 1);
    HINTERNET c2 = WinHttpConnect(s2, L"127.0.0.1", port, 0);
    r = WinHttpOpenRequest(c2, L"GET", L"/redir", 0, 0, 0, 0);
    WinHttpSendRequest(r, 0, 0, 0, 0, 0, 0);
    WinHttpReceiveResponse(r, 0);
    expect("redirect.session", status_of(r), 302);
    WinHttpCloseHandle(r);
    v = 7;
    expect("redirect.bad", WinHttpSetOption(s2, WINHTTP_OPTION_REDIRECT_POLICY, &v, sizeof v), 0);
    expect("redirect.bad_error", GetLastError(), ERROR_INVALID_PARAMETER);
    WinHttpCloseHandle(c2);
    WinHttpCloseHandle(s2);

    // A receive timeout.
    r = WinHttpOpenRequest(c, L"GET", L"/slow", 0, 0, 0, 0);
    v = 300;
    expect("timeout.set", WinHttpSetOption(r, WINHTTP_OPTION_RECEIVE_TIMEOUT, &v, sizeof v), 1);
    DWORD t0 = GetTickCount();
    WinHttpSendRequest(r, 0, 0, 0, 0, 0, 0);
    expect("timeout.receive", WinHttpReceiveResponse(r, 0), 0);
    expect("timeout.error", GetLastError(), ERROR_WINHTTP_TIMEOUT);
    expect("timeout.quick", GetTickCount() - t0 < 1400, 1);
    expect("timeout.short", WinHttpSetOption(r, WINHTTP_OPTION_RECEIVE_TIMEOUT, &v, 2), 0);
    observe("timeout.short_error", GetLastError());
    expect("timeout.on_connect", WinHttpSetOption(c, WINHTTP_OPTION_RECEIVE_TIMEOUT, &v, sizeof v), 0);
    expect("timeout.on_connect_error", GetLastError(), ERROR_WINHTTP_INCORRECT_HANDLE_TYPE);
    WinHttpCloseHandle(r);

    DWORD_PTR ctx = 42;
    expect("context.set", WinHttpSetOption(s, WINHTTP_OPTION_CONTEXT_VALUE, &ctx, sizeof ctx), 1);
    v = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2;
    expect("protocols.tls12", WinHttpSetOption(s, WINHTTP_OPTION_SECURE_PROTOCOLS, &v, sizeof v), 1);
    v = WINHTTP_FLAG_SECURE_PROTOCOL_SSL3;
    expect("protocols.ssl3", WinHttpSetOption(s, WINHTTP_OPTION_SECURE_PROTOCOLS, &v, sizeof v), 0);
    observe("protocols.ssl3_error", GetLastError());
    v = WINHTTP_DECOMPRESSION_FLAG_ALL;
    expect("decompression", WinHttpSetOption(s, WINHTTP_OPTION_DECOMPRESSION, &v, sizeof v), 1);
    expect("unknown", WinHttpSetOption(s, 9999, &v, sizeof v), 0);
    expect("unknown_error", GetLastError(), ERROR_WINHTTP_INVALID_OPTION);
    expect("null_handle", WinHttpSetOption(0, WINHTTP_OPTION_RECEIVE_TIMEOUT, &v, sizeof v), 0);
    observe("null_handle_error", GetLastError());
    expect("stale_handle", WinHttpSetOption((HINTERNET)(ULONG_PTR)0x1230, WINHTTP_OPTION_RECEIVE_TIMEOUT, &v, sizeof v), 0);
    expect("stale_handle_error", GetLastError(), ERROR_INVALID_HANDLE);
}

void entry(void) {
    start_server();
    proxy_tests();
    HINTERNET s = WinHttpOpen(L"m11-winhttp/1", WINHTTP_ACCESS_TYPE_NO_PROXY, 0, 0, 0);
    HINTERNET c = WinHttpConnect(s, L"127.0.0.1", port, 0);
    header_tests(c);
    option_tests(s, c);
    WinHttpCloseHandle(c);
    WinHttpCloseHandle(s);
    out(failures ? "m11_winhttp_options failed\n" : "m11_winhttp_options ok\n");
    ExitProcess((UINT)failures);
}
