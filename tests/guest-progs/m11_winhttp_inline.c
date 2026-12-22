// level: kernel32-only
// link: ws2_32 winhttp
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, D1025 (amends D1017; D751, D750 item 9): asynchronous
// WinHttpQueryDataAvailable and WinHttpReadData complete inside the call
// when their answer is ready, against this program's own loopback HTTP/1.1
// server (a winsock thread on 127.0.0.1; nothing leaves the machine).
//
// - God of War Ragnarök's pattern (D1017, D1025), 20 rounds: on the app thread
//   right after HEADERS_AVAILABLE, QueryDataAvailable, ReadData and the
//   final QueryDataAvailable (0) on a body sent with the headers, each
//   completing in its call with its count in the caller's pointer.
// - (a) A QueryDataAvailable whose bytes are buffered: the count is in
//   lpdwNumberOfBytesAvailable and DATA_AVAILABLE ran on the calling thread
//   before the call returned.
// - (b) A ReadData likewise: READ_COMPLETE on the calling thread, the count
//   in lpdwNumberOfBytesRead, the bytes in the buffer. A WinHttpCloseHandle
//   inside that inline callback returns, with HANDLE_CLOSING.
// - (c) A ReadData issued before the server sends more returns TRUE at once
//   with no callback and 0 read; READ_COMPLETE comes later on another
//   thread (the callback thread), the count written then (D1017).
// - (d) A READ_COMPLETE callback that starts the next read, over a 256 KiB
//   body in 512-byte reads: the whole body arrives, the callbacks nest
//   only a few levels deep (D1025's bound is minwine's: four inline
//   completions per request), and some completions run on the callback
//   thread past the bound.
// - (e) A close on the callback thread, inside its HEADERS_AVAILABLE, while
//   the app thread is inside an inline callback of the same request (D1059):
//   the close returns, and HANDLE_CLOSING comes once, with neither callback
//   still running. With a read in flight, its REQUEST_ERROR (cancelled)
//   comes first, also with neither running.
//
// Thread identity under Wine is Wine's, not Windows': no golden, oracle =
// no. Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. The depths reached
// print as "observe" lines. No native run.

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

// ---- the loopback server ----

#define BIGN (256 * 1024)
#define CH 512

static SOCKET listener;
static unsigned short port;
static HANDLE later_go;
static char req[8192];
static char big[64 + BIGN];
static int big_len;

static void send_all(SOCKET s, const char *p, int n) {
    while (n > 0) {
        int k = send(s, p, n, 0);
        if (k <= 0) return;
        p += k;
        n -= k;
    }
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

static int put(char *b, const char *s) {
    int n = slen(s);
    for (int i = 0; i < n; i++) b[i] = s[i];
    return n;
}

static void serve(SOCKET c) {
    int n = 0;
    while (n < (int)sizeof req - 1) {
        int k = recv(c, req + n, (int)sizeof req - 1 - n, 0);
        if (k <= 0) return;
        n += k;
        req[n] = 0;
        if (find(req, n, "\r\n\r\n")) break;
    }
    if (find(req, n, "GET /small ")) {
        const char *r = "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n0123456789";
        send_all(c, r, slen(r));
    } else if (find(req, n, "GET /later ")) {
        // The head and half the body, then the rest when the program says.
        const char *r = "HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\nabcd";
        send_all(c, r, slen(r));
        WaitForSingleObject(later_go, 20000);
        send_all(c, "efgh", 4);
    } else if (find(req, n, "GET /big ")) {
        send_all(c, big, big_len);
    } else {
        const char *r = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
        send_all(c, r, slen(r));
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
    later_go = CreateEventW(0, FALSE, FALSE, 0);
    // The big answer: its head, then BIGN bytes i % 251, in one buffer.
    int h = put(big, "HTTP/1.1 200 OK\r\nContent-Length: ");
    h += put_dec(big + h, BIGN);
    h += put(big + h, "\r\n\r\n");
    for (int i = 0; i < BIGN; i++) big[h + i] = (char)(i % 251);
    big_len = h + BIGN;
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

// ---- the status callback ----

static DWORD main_tid;
static HANDLE ev_headers, ev_data, ev_read, ev_done;
// DATA_AVAILABLE, READ_COMPLETE and REQUEST_ERROR callbacks so far, and the
// last one's thread, status, length and count.
static volatile LONG ncb;
static DWORD last_tid, last_st, last_len, last_avail, last_error;
static int close_in_cb, closing_seen;
static BOOL close_result;
// The chain of (d).
static int chain;
static unsigned char cbuf[CH];
static long long chain_total;
static unsigned chain_sum;
static int main_depth, cb_depth, max_depth, on_main, on_other;
static DWORD chain_error;

static void CALLBACK cb(HINTERNET h, DWORD_PTR ctx, DWORD st, LPVOID info, DWORD len) {
    (void)ctx;
    DWORD me = GetCurrentThreadId();
    switch (st) {
    case WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE:
        WinHttpReceiveResponse(h, 0);
        return;
    case WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE:
        SetEvent(ev_headers);
        return;
    case WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING:
        closing_seen++;
        return;
    case WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE:
    case WINHTTP_CALLBACK_STATUS_READ_COMPLETE:
    case WINHTTP_CALLBACK_STATUS_REQUEST_ERROR:
        break;
    default:
        return;
    }
    ncb++;
    last_tid = me;
    last_st = st;
    last_len = len;
    if (st == WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE) {
        last_avail = *(DWORD *)info;
        SetEvent(ev_data);
        return;
    }
    if (st == WINHTTP_CALLBACK_STATUS_REQUEST_ERROR) {
        last_error = ((WINHTTP_ASYNC_RESULT *)info)->dwError;
        chain_error = last_error;
        SetEvent(ev_data);
        SetEvent(ev_read);
        SetEvent(ev_done);
        return;
    }
    if (!chain) {
        if (close_in_cb) {
            close_in_cb = 0;
            close_result = WinHttpCloseHandle(h);
        }
        SetEvent(ev_read);
        return;
    }
    // (d): count the nesting on this thread, take the bytes, read on.
    int *depth = me == main_tid ? &main_depth : &cb_depth;
    ++*depth;
    if (*depth > max_depth) max_depth = *depth;
    if (me == main_tid) on_main++;
    else on_other++;
    chain_total += len;
    chain_sum = sum_of(cbuf, (int)len, chain_sum);
    if (len == 0) {
        SetEvent(ev_done);
    } else if (!WinHttpReadData(h, cbuf, CH, 0)) {
        chain_error = GetLastError();
        SetEvent(ev_done);
    }
    --*depth;
}

// (e): the callbacks of the raced request running now, and what the close
// and the last callbacks saw.
static int race_pending;
static HANDLE race_in_cb, race_closed, race_ended;
static volatile LONG race_running;
static LONG race_running_at_error, race_running_at_closing;
static int race_errors, race_errors_at_closing, race_closings;
static DWORD race_error, race_wait_in, race_wait_closed;
static BOOL race_close_result;
static char race_buf[16];

static void CALLBACK race_cb(HINTERNET h, DWORD_PTR ctx, DWORD st, LPVOID info, DWORD len) {
    (void)ctx;
    (void)len;
    switch (st) {
    case WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE:
        WinHttpReceiveResponse(h, 0);
        return;
    case WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE:
        // The callback thread: close once the app thread is in its callback.
        InterlockedIncrement(&race_running);
        SetEvent(ev_headers);
        race_wait_in = WaitForSingleObject(race_in_cb, 20000);
        race_close_result = WinHttpCloseHandle(h);
        SetEvent(race_closed);
        InterlockedDecrement(&race_running);
        return;
    case WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE:
        // The app thread, inline: stay in here until the close returned.
        InterlockedIncrement(&race_running);
        if (race_pending) {
            // The four bytes there, then a read that must wait.
            WinHttpReadData(h, race_buf, 4, 0);
            WinHttpReadData(h, race_buf, 4, 0);
        }
        SetEvent(race_in_cb);
        race_wait_closed = WaitForSingleObject(race_closed, 20000);
        InterlockedDecrement(&race_running);
        return;
    case WINHTTP_CALLBACK_STATUS_REQUEST_ERROR:
        race_errors++;
        race_error = ((WINHTTP_ASYNC_RESULT *)info)->dwError;
        race_running_at_error = race_running;
        return;
    case WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING:
        race_closings++;
        race_errors_at_closing = race_errors;
        race_running_at_closing = race_running;
        SetEvent(race_ended);
        return;
    }
}

static HINTERNET session, connect_h;

/// An asynchronous GET of `path`, sent, its headers received.
static HINTERNET get(const wchar_t *path, const char *name) {
    HINTERNET r = WinHttpOpenRequest(connect_h, L"GET", path, 0, 0, 0, 0);
    ResetEvent(ev_headers);
    expect(name, WinHttpSendRequest(r, 0, 0, 0, 0, 0, 1), 1);
    expect(name, WaitForSingleObject(ev_headers, 20000), WAIT_OBJECT_0);
    return r;
}

/// The first DATA_AVAILABLE, on whichever thread: its count.
static DWORD first_data(HINTERNET r, const char *name) {
    ResetEvent(ev_data);
    expect(name, WinHttpQueryDataAvailable(r, 0), 1);
    expect(name, WaitForSingleObject(ev_data, 20000), WAIT_OBJECT_0);
    return last_avail;
}

static char buf[128];

// God of War Ragnarök's pattern (D1017, D1025): on the app thread right
// after HEADERS_AVAILABLE, QueryDataAvailable and ReadData with non-NULL
// pointers on a body that came with the headers, then QueryDataAvailable
// for the end: each completes in its call.
static void gowr_tests(int round) {
    HINTERNET r = get(L"/small", "gowr.get");
    DWORD avail = 99;
    LONG before = ncb;
    expect("gowr.query", WinHttpQueryDataAvailable(r, &avail), 1);
    int inline_query = ncb - before == 1 && last_tid == main_tid && last_st == WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE;
    expect("gowr.query_in_call", inline_query, 1);
    expect("gowr.query_count", avail, 10);
    if (!inline_query) {
        // Let the late completion land before the next call.
        WaitForSingleObject(ev_data, 20000);
        observe("gowr.query_late_round", round);
    }
    DWORD got = 99;
    before = ncb;
    expect("gowr.read", WinHttpReadData(r, buf, 10, &got), 1);
    int inline_read = ncb - before == 1 && last_tid == main_tid && last_st == WINHTTP_CALLBACK_STATUS_READ_COMPLETE;
    expect("gowr.read_in_call", inline_read, 1);
    expect("gowr.read_count", got, 10);
    expect("gowr.read_bytes", memeq(buf, "0123456789", 10), 1);
    if (!inline_read) {
        WaitForSingleObject(ev_read, 20000);
        observe("gowr.read_late_round", round);
    }
    avail = 99;
    before = ncb;
    expect("gowr.end", WinHttpQueryDataAvailable(r, &avail), 1);
    int inline_end = ncb - before == 1 && last_tid == main_tid && last_st == WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE;
    expect("gowr.end_in_call", inline_end, 1);
    expect("gowr.end_count", avail, 0);
    if (!inline_end) {
        WaitForSingleObject(ev_data, 20000);
        observe("gowr.end_late_round", round);
    }
    WinHttpCloseHandle(r);
}

static void buffered_tests(void) {
    HINTERNET r = get(L"/small", "small.get");
    expect("small.first_count", first_data(r, "small.first"), 10);

    // (b) A read of buffered bytes.
    DWORD got = 99;
    LONG before = ncb;
    expect("b.read", WinHttpReadData(r, buf, 3, &got), 1);
    expect("b.callback_in_call", ncb - before, 1);
    expect("b.status", last_st, WINHTTP_CALLBACK_STATUS_READ_COMPLETE);
    expect("b.on_calling_thread", last_tid == main_tid, 1);
    expect("b.count", got, 3);
    expect("b.callback_len", last_len, 3);
    expect("b.bytes", memeq(buf, "012", 3), 1);

    // (a) The rest is buffered: QueryDataAvailable completes in the call.
    DWORD avail = 99;
    before = ncb;
    expect("a.query", WinHttpQueryDataAvailable(r, &avail), 1);
    expect("a.callback_in_call", ncb - before, 1);
    expect("a.status", last_st, WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE);
    expect("a.on_calling_thread", last_tid == main_tid, 1);
    expect("a.count", avail, 7);
    expect("a.callback_count", last_avail, 7);

    // (b) again, its callback closing the handle.
    got = 99;
    close_in_cb = 1;
    closing_seen = 0;
    before = ncb;
    expect("close.read", WinHttpReadData(r, buf, 100, &got), 1);
    expect("close.callback_in_call", ncb - before, 1);
    expect("close.on_calling_thread", last_tid == main_tid, 1);
    expect("close.count", got, 7);
    expect("close.bytes", memeq(buf, "3456789", 7), 1);
    expect("close.closed", close_result, 1);
    expect("close.closing", closing_seen, 1);
}

static void pending_tests(void) {
    HINTERNET r = get(L"/later", "later.get");
    expect("later.first_count", first_data(r, "later.first"), 4);
    DWORD got = 99;
    LONG before = ncb;
    expect("later.read", WinHttpReadData(r, buf, 4, &got), 1);
    expect("later.callback_in_call", ncb - before, 1);
    expect("later.count", got, 4);

    // (c) Nothing buffered: TRUE at once, no callback yet.
    got = 99;
    ResetEvent(ev_read);
    before = ncb;
    expect("c.read", WinHttpReadData(r, buf, 100, &got), 1);
    expect("c.no_callback_in_call", ncb - before, 0);
    expect("c.count_zero", got, 0);
    SetEvent(later_go);
    expect("c.completes", WaitForSingleObject(ev_read, 20000), WAIT_OBJECT_0);
    expect("c.on_other_thread", last_tid != main_tid, 1);
    expect("c.callback_len", last_len, 4);
    expect("c.count", got, 4);
    expect("c.bytes", memeq(buf, "efgh", 4), 1);
    expect("c.close", WinHttpCloseHandle(r), 1);
}

static void chain_tests(void) {
    HINTERNET r = get(L"/big", "chain.get");
    DWORD first = first_data(r, "chain.first");
    expect("d.first_buffered", first >= CH, 1);
    observe("d.first_count_at_least_5_reads", first >= 5 * CH);
    chain = 1;
    ResetEvent(ev_done);
    expect("d.start", WinHttpReadData(r, cbuf, CH, 0), 1);
    expect("d.done", WaitForSingleObject(ev_done, 30000), WAIT_OBJECT_0);
    expect("d.error", chain_error, 0);
    expect("d.total", chain_total, BIGN);
    unsigned want = 0;
    for (int i = 0; i < BIGN; i++) want = want * 31 + (unsigned char)(i % 251);
    expect("d.sum", chain_sum, want);
    // Bounded: the callback thread's own callback plus four inline levels.
    expect("d.depth_bounded", max_depth <= 5, 1);
    expect("d.nested", max_depth >= 2, 1);
    expect("d.on_calling_thread", on_main >= 1, 1);
    expect("d.on_callback_thread", on_other >= 1, 1);
    observe("d.max_depth", max_depth);
    observe("d.on_calling_thread", on_main);
    chain = 0;
    expect("d.close", WinHttpCloseHandle(r), 1);
}

static void close_race_tests(int pending) {
    race_pending = pending;
    race_errors = race_errors_at_closing = race_closings = 0;
    race_error = 0;
    race_running_at_error = race_running_at_closing = -1;
    HINTERNET r = WinHttpOpenRequest(connect_h, L"GET", pending ? L"/later" : L"/small", 0, 0, 0, 0);
    WinHttpSetStatusCallback(r, race_cb, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
    ResetEvent(ev_headers);
    expect("e.send", WinHttpSendRequest(r, 0, 0, 0, 0, 0, 1), 1);
    expect("e.headers", WaitForSingleObject(ev_headers, 20000), WAIT_OBJECT_0);
    DWORD avail = 99;
    expect("e.query", WinHttpQueryDataAvailable(r, &avail), 1);
    expect("e.count", avail, pending ? 4 : 10);
    expect("e.ended", WaitForSingleObject(race_ended, 20000), WAIT_OBJECT_0);
    expect("e.app_thread_in_callback", race_wait_in, WAIT_OBJECT_0);
    expect("e.close_returned", race_wait_closed, WAIT_OBJECT_0);
    expect("e.close", race_close_result, 1);
    expect("e.running_at_closing", race_running_at_closing, 0);
    expect("e.errors", race_errors, pending);
    expect("e.errors_before_closing", race_errors_at_closing, pending);
    if (pending) {
        expect("e.error", race_error, ERROR_WINHTTP_OPERATION_CANCELLED);
        expect("e.running_at_error", race_running_at_error, 0);
        SetEvent(later_go);
    }
    Sleep(50);
    expect("e.closings", race_closings, 1);
    expect("e.closed_twice", WinHttpCloseHandle(r), 0);
}

void entry(void) {
    start_server();
    main_tid = GetCurrentThreadId();
    ev_headers = CreateEventW(0, FALSE, FALSE, 0);
    ev_data = CreateEventW(0, FALSE, FALSE, 0);
    ev_read = CreateEventW(0, FALSE, FALSE, 0);
    ev_done = CreateEventW(0, FALSE, FALSE, 0);
    race_in_cb = CreateEventW(0, FALSE, FALSE, 0);
    race_closed = CreateEventW(0, FALSE, FALSE, 0);
    race_ended = CreateEventW(0, FALSE, FALSE, 0);
    session = WinHttpOpen(L"m11-winhttp-inline/1", WINHTTP_ACCESS_TYPE_NO_PROXY, 0, 0, WINHTTP_FLAG_ASYNC);
    WinHttpSetStatusCallback(session, cb, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
    WinHttpSetTimeouts(session, 20000, 20000, 20000, 20000);
    connect_h = WinHttpConnect(session, L"127.0.0.1", port, 0);
    for (int i = 0; i < 20; i++) gowr_tests(i);
    buffered_tests();
    pending_tests();
    chain_tests();
    for (int i = 0; i < 10; i++) {
        close_race_tests(0);
        close_race_tests(1);
    }
    WinHttpCloseHandle(connect_h);
    WinHttpCloseHandle(session);
    out(failures ? "m11_winhttp_inline failed\n" : "m11_winhttp_inline ok\n");
    ExitProcess(failures);
}
