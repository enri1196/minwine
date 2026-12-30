// level: crt
// link: ws2_32
//
// M11, D1628: URLDownloadToFile (urlmon.dll), from a server that is a thread of
// this program. Self-checking: the file, the calls of OnProgress and the scheme
// are Learn's; the error codes are urlmon.h's by their names, and which failure
// gives which one is inferred (D1628), so those are asked to be failures only.
// Prints a line for each group and exits 0 only if all hold.
#include <winsock2.h>
#include <windows.h>
#include <stdio.h>
#include <string.h>

static int failed;

static void check(const char *what, int ok) {
    if (!ok) {
        failed++;
        printf("FAILED %s (error %lx)\n", what, GetLastError());
    }
}

#define BODY 100000

// The body's byte at a place.
static char at(int i) { return (char)(i * 7 % 251); }

// Answers each connection by its path: /whole with BODY bytes, /short with fewer
// than it says, /gone with 404.
static DWORD WINAPI serve(void *context) {
    SOCKET listening = *(SOCKET *)context;
    static char body[BODY];
    for (int i = 0; i < BODY; i++) body[i] = at(i);
    for (;;) {
        SOCKET s = accept(listening, NULL, NULL);
        char request[2048], head[256];
        int n = 0;
        if (s == INVALID_SOCKET) return 0;
        while (n < (int)sizeof request - 1) {
            int r = recv(s, request + n, (int)sizeof request - 1 - n, 0);
            if (r <= 0) break;
            n += r;
            request[n] = 0;
            if (strstr(request, "\r\n\r\n")) break;
        }
        request[n] = 0;
        int gone = !!strstr(request, "/gone");
        int length = gone ? 4 : BODY, sent = strstr(request, "/short") ? BODY / 2 : length;
        snprintf(head, sizeof head, "HTTP/1.1 %s\r\nContent-Length: %d\r\nConnection: close\r\n\r\n",
                 gone ? "404 Not Found" : "200 OK", length);
        send(s, head, (int)strlen(head), 0);
        for (int done = 0; done < sent;) {
            int r = send(s, body + done, sent - done, 0);
            if (r <= 0) break;
            done += r;
        }
        shutdown(s, SD_SEND);
        while (recv(s, request, sizeof request, 0) > 0) {
        }
        closesocket(s);
    }
}

// An IBindStatusCallback, of which OnProgress alone does something.
struct callback {
    const void *const *table;
    int began, ended, calls, backwards, abort;
    ULONG last;
};

static HRESULT WINAPI no_interface(void *me, REFIID id, void **out) {
    (void)me, (void)id;
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI count(void *me) {
    (void)me;
    return 1;
}
static HRESULT WINAPI on_start(void *me, DWORD reserved, IUnknown *binding) {
    (void)me, (void)reserved, (void)binding;
    return S_OK;
}
static HRESULT WINAPI one_argument(void *me, void *a) {
    (void)me, (void)a;
    return E_NOTIMPL;
}
static HRESULT WINAPI on_progress(void *me, ULONG done, ULONG all, ULONG status, LPCWSTR text) {
    struct callback *c = me;
    (void)all, (void)text;
    c->calls++;
    c->began += status == 4;  // BINDSTATUS_BEGINDOWNLOADDATA
    c->ended += status == 6;  // BINDSTATUS_ENDDOWNLOADDATA
    c->backwards += done < c->last;
    c->last = done;
    return c->abort ? E_ABORT : S_OK;
}
static HRESULT WINAPI on_stop(void *me, HRESULT result, LPCWSTR error) {
    (void)me, (void)result, (void)error;
    return S_OK;
}
static HRESULT WINAPI get_info(void *me, DWORD *flags, void *info) {
    (void)me, (void)flags, (void)info;
    return E_NOTIMPL;
}
static HRESULT WINAPI on_data(void *me, DWORD flags, DWORD size, void *format, void *medium) {
    (void)me, (void)flags, (void)size, (void)format, (void)medium;
    return S_OK;
}
static HRESULT WINAPI on_object(void *me, REFIID id, IUnknown *object) {
    (void)me, (void)id, (void)object;
    return S_OK;
}
static const void *const TABLE[] = {no_interface, count,    count,   on_start, one_argument, one_argument,
                                    on_progress,  on_stop, get_info, on_data,  on_object};

static int is_whole(const char *path) {
    static char got[BODY + 1];
    DWORD n = 0;
    HANDLE f = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return 0;
    ReadFile(f, got, sizeof got, &n, NULL);
    CloseHandle(f);
    for (int i = 0; i < BODY; i++)
        if (got[i] != at(i)) return 0;
    return n == BODY;
}

static int is_there(const char *path) { return GetFileAttributesA(path) != INVALID_FILE_ATTRIBUTES; }

typedef HRESULT(WINAPI *DownloadA_t)(IUnknown *, LPCSTR, LPCSTR, DWORD, void *);
typedef HRESULT(WINAPI *DownloadW_t)(IUnknown *, LPCWSTR, LPCWSTR, DWORD, void *);

int main(void) {
    WSADATA data;
    struct sockaddr_in here = {0};
    int size = sizeof here;
    char url[64], path[MAX_PATH], name[MAX_PATH];
    WCHAR wide_url[64], wide_path[MAX_PATH];
    HMODULE m = LoadLibraryA("urlmon.dll");
    DownloadA_t a = (DownloadA_t)(void *)GetProcAddress(m, "URLDownloadToFileA");
    DownloadW_t w = (DownloadW_t)(void *)GetProcAddress(m, "URLDownloadToFileW");
    check("urlmon", m && a && w);
    if (!a || !w) return 1;

    WSAStartup(MAKEWORD(2, 2), &data);
    SOCKET s = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    here.sin_family = AF_INET;
    here.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    check("listen", !bind(s, (struct sockaddr *)&here, sizeof here) && !listen(s, 4) &&
                        !getsockname(s, (struct sockaddr *)&here, &size));
    CloseHandle(CreateThread(NULL, 0, serve, &s, 0, NULL));
    GetTempPathA(MAX_PATH, path);
    snprintf(name, sizeof name, "%sminwine-urlmon-%lu", path, GetCurrentProcessId());

#define URL(what) (snprintf(url, sizeof url, "http://127.0.0.1:%u/%s", ntohs(here.sin_port), what), url)
    check("ansi", a(NULL, URL("whole"), name, 0, NULL) == S_OK && is_whole(name));
    DeleteFileA(name);
    struct callback c = {.table = TABLE};
    MultiByteToWideChar(CP_ACP, 0, URL("whole?a=b"), -1, wide_url, 64);
    MultiByteToWideChar(CP_ACP, 0, name, -1, wide_path, MAX_PATH);
    check("wide", w(NULL, wide_url, wide_path, 0, &c) == S_OK && is_whole(name));
    check("progress", c.began >= 1 && c.ended >= 1 && c.calls >= 2 && !c.backwards && c.last == BODY);
    DeleteFileA(name);
    printf("download done\n");

    c = (struct callback){.table = TABLE, .abort = 1};
    check("aborted", w(NULL, wide_url, wide_path, 0, &c) == E_ABORT && !is_there(name));
    check("not found", FAILED(a(NULL, URL("gone"), name, 0, NULL)) && !is_there(name));
    check("cut short", FAILED(a(NULL, URL("short"), name, 0, NULL)) && !is_there(name));
    check("scheme", FAILED(a(NULL, "minwine-none://a/b", name, 0, NULL)) && !is_there(name));
    check("no url", FAILED(a(NULL, NULL, name, 0, NULL)));
    check("no folder", FAILED(a(NULL, URL("whole"), "C:\\no such folder\\a", 0, NULL)));
    printf("failures done\n");
    closesocket(s);
    printf(failed ? "%d checks failed\n" : "all checks passed\n", failed);
    return failed != 0;
}
