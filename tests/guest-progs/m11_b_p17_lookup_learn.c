// level: crt
// link: ws2_32
// cflags: -fms-extensions
//
// M11, D1325: the parts of Winsock's name calls that Wine lacks or answers
// differently, by Learn's pages, and minwine's inferred answers, marked
// "inferred" at their check. No name leaves the computer. Self-checking
// (D49); the "observe" lines are for a native run to compare.
// Native run 52106714478 confirmed nothing here: the program crashed on Windows
// before its buffered output was written (D1418).
#include <winsock2.h>
#include <ws2tcpip.h>
#include <initguid.h>
#include <svcguid.h>
#include "m11_b_p17_lookup.h"
#include "fault_code.h"

/// `call` fails as it says; in 32 bits Windows takes the exception of a bad
/// pointer to the program.
#define BAD(what, call)                                                                          \
    do {                                                                                         \
        volatile DWORD code_ = 0;                                                                \
        volatile int r_ = 0;                                                                     \
        FAULT_CODE(code_, r_ = (call));                                                          \
        check(what, code_ ? sizeof(void *) == 4 && code_ == EXCEPTION_ACCESS_VIOLATION : r_);    \
    } while (0)

static const GUID stranger = {0x51A7C0DE, 0x1325, 0x4017, {0x88, 1, 2, 3, 4, 5, 6, 7}};
static GUID dns;

static void providers(void) {
    static char buffer[8192];
    WSANAMESPACE_INFOEXA *a = (void *)buffer;
    WSANAMESPACE_INFOEXW *w = (void *)buffer;
    DWORD len = sizeof buffer;
    int n = WSAEnumNameSpaceProvidersExW(&len, w), found = 0;
    for (int i = 0; i < n; i++) {
        printf("observe provider-%d: %lu %d %lu %ls\n", i, w[i].dwNameSpace, w[i].fActive, w[i].dwVersion, w[i].lpszIdentifier);
        if (w[i].dwNameSpace == NS_DNS && !found++) dns = w[i].NSProviderId;
    }
    check("providers-ex", found && !w[0].ProviderSpecific.cbSize);
    len = 10;
    check("providers-ex-size", lost(WSAEnumNameSpaceProvidersExA(&len, a) == SOCKET_ERROR, WSAEFAULT) && len > sizeof *a);
    check("providers-ex-a", WSAEnumNameSpaceProvidersExA(&len, a) == n && a[0].lpszIdentifier[0]);
    len = sizeof buffer;
    check("providers-a", WSAEnumNameSpaceProvidersA(&len, (WSANAMESPACE_INFOA *)buffer) == n);
    len = 0;
    check("providers-size", lost(WSAEnumNameSpaceProvidersW(&len, NULL) == SOCKET_ERROR, WSAEFAULT) && len > sizeof(WSANAMESPACE_INFOW));
    check("providers-w", WSAEnumNameSpaceProvidersW(&len, (WSANAMESPACE_INFOW *)buffer) == n
        && ((WSANAMESPACE_INFOW *)buffer)[0].lpszIdentifier[0]);
    BAD("providers-null", lost(WSAEnumNameSpaceProvidersW(NULL, NULL) == SOCKET_ERROR, WSAEFAULT));
}

static int nodes(const ADDRINFOEXW *r) {
    int n = 0;
    for (; r; r = r->ai_next) n++;
    return n;
}

static void arguments(void) {
    ADDRINFOEXW h = {0}, *r = (void *)&h;
    ADDRINFOEXA ha = {0}, *ra = NULL;
    struct timeval limit = {20, 0};
    h.ai_family = ha.ai_family = AF_INET;
    h.ai_socktype = ha.ai_socktype = SOCK_STREAM;
    h.ai_flags = AI_NUMERICHOST | AI_CANONNAME;
    check("no-names", GetAddrInfoExW(NULL, NULL, NS_ALL, NULL, &h, &r, NULL, NULL, NULL, NULL) == WSAHOST_NOT_FOUND && !r);
    // A number is looked up in no name space (native run B12, 52159073815, D1441).
    GUID id = stranger;
    check("no-name-space", !GetAddrInfoExW(L"192.0.2.1", NULL, NS_NIS, &id, &h, &r, NULL, NULL, NULL, NULL) && r);
    FreeAddrInfoExW(r);
    h.ai_flags = 0;
    check("name-space", GetAddrInfoExW(L"localhost", NULL, NS_NIS, NULL, &h, &r, NULL, NULL, NULL, NULL) == WSASERVICE_NOT_FOUND && !r);
    check("provider", GetAddrInfoExW(L"localhost", NULL, NS_DNS, &id, &h, &r, NULL, NULL, NULL, NULL) == WSAEINVAL && !r);
    h.ai_flags = AI_NUMERICHOST | AI_CANONNAME;
    // The provider's identifier as the enumeration gave it.
    check("provider-dns", !GetAddrInfoExW(L"192.0.2.1", NULL, NS_DNS, &dns, &h, &r, NULL, NULL, NULL, NULL) && nodes(r) == 1);
    check("canonical", r && r->ai_canonname && same_w(r->ai_canonname, L"192.0.2.1"));
    FreeAddrInfoExW(r);
    h.ai_flags = 0;
    h.ai_addrlen = 1;
    check("hints", GetAddrInfoExW(L"192.0.2.1", NULL, NS_DNS, NULL, &h, &r, NULL, NULL, NULL, NULL) == WSANO_RECOVERY && !r);
    h.ai_addrlen = 0;
    h.ai_family = 77;
    check("family", GetAddrInfoExW(L"192.0.2.1", NULL, NS_DNS, NULL, &h, &r, NULL, NULL, NULL, NULL) == WSAEAFNOSUPPORT);
    h.ai_family = AF_INET;

    ha.ai_flags = AI_NUMERICHOST;
    check("ansi", !GetAddrInfoExA("192.0.2.9", "8046", NS_ALL, NULL, &ha, &ra, NULL, NULL, NULL, NULL)
        && one((ADDRINFOEXW *)ra, 0xC0000209, 8046));
    FreeAddrInfoEx(ra);
    // The ANSI form's last four must be NULL.
    check("ansi-timeout", GetAddrInfoExA("192.0.2.9", NULL, NS_ALL, NULL, &ha, &ra, &limit, NULL, NULL, NULL) == WSAEINVAL);

    // This computer: the empty name and ..localmachine.
    r = NULL;
    check("own", !GetAddrInfoExW(L"", NULL, NS_DNS, NULL, &h, &r, NULL, NULL, NULL, NULL) && nodes(r) >= 1);
    FreeAddrInfoExW(r);
    r = NULL;
    check("localmachine", !GetAddrInfoExW(L"..localmachine", NULL, NS_DNS, NULL, &h, &r, NULL, NULL, NULL, NULL) && nodes(r) >= 1);
    FreeAddrInfoExW(r);
    // A limit without an overlapped structure bounds the call itself.
    r = NULL;
    check("limited", !GetAddrInfoExW(L"localhost", L"80", NS_DNS, NULL, &h, &r, &limit, NULL, NULL, NULL) && r && one(r, INADDR_LOOPBACK, 80));
    FreeAddrInfoExW(r);
    limit.tv_usec = -1;
    check("limit-negative", GetAddrInfoExW(L"localhost", NULL, NS_DNS, NULL, &h, &r, &limit, NULL, NULL, NULL) == WSAEINVAL); // inferred
}

/// `GetAddrInfoExCancel`, which the toolchain's header lacks.
static int cancel_lookup(HANDLE *h) {
    FN("ws2_32.dll", INT, GetAddrInfoExCancel, LPHANDLE);
    return pGetAddrInfoExCancel(h);
}

static HANDLE done;
static DWORD done_error, done_bytes;
static ADDRINFOEXW **done_result;

static void CALLBACK routine(DWORD error, DWORD bytes, LPWSAOVERLAPPED o) {
    done_error = error;
    done_bytes = bytes;
    done_result = (ADDRINFOEXW **)o->Pointer;
    SetEvent(done);
}

static void asynchronous(void) {
    ADDRINFOEXW h = {0}, *r = NULL;
    OVERLAPPED o = {0};
    HANDLE cancel = NULL;
    h.ai_family = AF_INET;
    h.ai_socktype = SOCK_STREAM;
    done = CreateEventW(NULL, FALSE, FALSE, NULL);
    check("routine", GetAddrInfoExW(L"localhost", L"8047", NS_DNS, NULL, &h, &r, NULL, &o, routine, &cancel) == WSA_IO_PENDING);
    check("routine-ran", WaitForSingleObject(done, 20000) == WAIT_OBJECT_0 && !done_error && !done_bytes);
    check("routine-result", done_result == &r && r && one(r, INADDR_LOOPBACK, 8047) && !result_of(&o));
    FreeAddrInfoExW(r);
    // It has completed: nothing is left to cancel.
    check("cancel-late", cancel_lookup(&cancel) == WSA_INVALID_HANDLE);
    HANDLE none = NULL;
    check("cancel-none", cancel_lookup(&none) == WSA_INVALID_HANDLE);

    // A failure that needs no lookup is known at once (native run B12).
    memset(&o, 0, sizeof o);
    h.ai_flags = AI_NUMERICHOST;
    r = NULL;
    int e = GetAddrInfoExW(L"not a number", NULL, NS_DNS, NULL, &h, &r, NULL, &o, routine, NULL);
    check("failing", e == WSAHOST_NOT_FOUND && WaitForSingleObject(done, 100) == WAIT_TIMEOUT && !r);

    // A routine and an event exclude each other.
    memset(&o, 0, sizeof o);
    o.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    check("routine-and-event", GetAddrInfoExW(L"127.0.0.1", NULL, NS_DNS, NULL, &h, &r, NULL, &o, routine, NULL) == WSAEINVAL);
    check("routine-alone", GetAddrInfoExW(L"127.0.0.1", NULL, NS_DNS, NULL, &h, &r, NULL, NULL, routine, NULL) == WSAEINVAL); // inferred

    // A cancelled lookup, unless it was faster: then its answer stands. Of a name:
    // an address is answered at once (native run B6, D1441).
    r = NULL;
    h.ai_flags = 0;
    e = GetAddrInfoExW(L"localhost", NULL, NS_DNS, NULL, &h, &r, NULL, &o, NULL, &cancel);
    int c = cancel_lookup(&cancel);
    check("cancel-event", e == WSA_IO_PENDING && WaitForSingleObject(o.hEvent, 20000) == WAIT_OBJECT_0);
    e = result_of(&o);
    check("cancel", c ? c == WSA_INVALID_HANDLE && !e && r : e == WSA_E_CANCELLED && !r);
    FreeAddrInfoExW(r);
    check("overlapped-null", result_of(NULL) == WSAEINVAL); // inferred
    CloseHandle(o.hEvent);
    CloseHandle(done);
}

static void registration(void) {
    FN("ws2_32.dll", int, WSAUnadvertiseProvider, LPGUID);
    WCHAR name[] = L"p17-orchard";
    WSAQUERYSETW q = {0};
    WSASERVICECLASSINFOW info = {0};
    GUID class = SVCID_INET_HOSTADDRBYNAME, id = dns, other = stranger;
    static char buffer[1024];
    DWORD len = sizeof buffer;
    // Learn: the DNS provider supports no registration. The codes are of native
    // runs B11 (52157633207) and B12.
    check("set-addr", SetAddrInfoExW(name, NULL, NULL, 0, NULL, 0, NS_DNS, NULL, NULL, NULL, NULL, NULL) == ERROR_NOT_SUPPORTED);
    check("set-addr-a", SetAddrInfoExA("p17-orchard", NULL, NULL, 0, NULL, 0, NS_NIS, NULL, NULL, NULL, NULL, NULL) == WSANO_DATA);
    check("set-addr-null", SetAddrInfoExW(NULL, NULL, NULL, 0, NULL, 0, NS_DNS, NULL, NULL, NULL, NULL, NULL) == ERROR_NOT_SUPPORTED);
    q.dwSize = sizeof q;
    q.lpszServiceInstanceName = name;
    q.lpServiceClassId = &class;
    q.dwNameSpace = NS_DNS;
    check("set-service", lost(WSASetServiceW(&q, RNRSERVICE_REGISTER, 0) == SOCKET_ERROR, ERROR_NOT_SUPPORTED));
    check("set-service-a", lost(WSASetServiceA((WSAQUERYSETA *)&q, RNRSERVICE_DELETE, 0) == SOCKET_ERROR, ERROR_NOT_SUPPORTED));
    q.dwSize--;
    check("set-service-size", lost(WSASetServiceW(&q, RNRSERVICE_REGISTER, 0) == SOCKET_ERROR, ERROR_NOT_SUPPORTED));
    check("set-service-null", lost(WSASetServiceW(NULL, RNRSERVICE_REGISTER, 0) == SOCKET_ERROR, WSAEFAULT));
    check("class-info", lost(WSAGetServiceClassInfoW(&id, &class, &len, (WSASERVICECLASSINFOW *)buffer) == SOCKET_ERROR, WSAEOPNOTSUPP));
    check("class-info-a", lost(WSAGetServiceClassInfoA(&other, &class, &len, (WSASERVICECLASSINFOA *)buffer) == SOCKET_ERROR, WSAEINVAL));
    // Windows raises a C++ exception here in 32 bits, and has an error of routes in
    // 64 (native run B11).
    DWORD code = 0;
    FAULT_CODE(code, observe("class-name", WSAGetServiceClassNameByClassIdW(&class, (WCHAR *)buffer, &len) ? WSAGetLastError() : 0));
    if (code) observe("class-name-exception", code);
    info.lpServiceClassId = &other;
    info.lpszServiceClassName = name;
    observe("install-class", WSAInstallServiceClassW(&info) ? WSAGetLastError() : 0);
    check("install-class-a", lost(WSAInstallServiceClassA(NULL) == SOCKET_ERROR, WSAEINVAL));
    observe("remove-class", WSARemoveServiceClass(&other) ? WSAGetLastError() : 0);
    check("unadvertise", lost(pWSAUnadvertiseProvider(&other) == SOCKET_ERROR, WSASERVICE_NOT_FOUND));
}

static union {
    WSAQUERYSETW w;
    WSAQUERYSETA a;
    char room[4096];
} out;

static void queries(void) {
    WCHAR name[] = L"localhost", text[] = L"127.0.0.1", own[256] = L"";
    GUID class = SVCID_INET_HOSTADDRBYNAME, port = SVCID_TCP(8048);
    WSAQUERYSETW q = {0};
    HANDLE h = NULL;
    GetHostNameW(own, 256);
    q.dwSize = sizeof q;
    q.lpszServiceInstanceName = name;
    q.lpServiceClassId = &class;
    q.dwNameSpace = NS_DNS;
    AFPROTOCOLS v4 = {AF_INET, IPPROTO_TCP};
    q.dwNumberOfProtocols = 1;
    q.lpafpProtocols = &v4;
    DWORD all = LUP_RETURN_NAME | LUP_RETURN_TYPE | LUP_RETURN_ADDR;
    check("begin", !WSALookupServiceBeginW(&q, all, &h));
    DWORD len = sizeof q;
    memset(&out, 0, sizeof out);
    check("next-short", lost(WSALookupServiceNextW(h, all, &len, &out.w) == SOCKET_ERROR, WSAEFAULT) && len > sizeof q);
    check("next", !WSALookupServiceNextW(h, all, &len, &out.w));
    // localhost is a name of this computer (native run B12).
    check("next-name", out.w.lpszServiceInstanceName && !_wcsicmp(out.w.lpszServiceInstanceName, own));
    check("next-class", out.w.lpServiceClassId && IsEqualGUID(out.w.lpServiceClassId, &class) && out.w.dwNameSpace == NS_DNS);
    const struct sockaddr_in *a = out.w.dwNumberOfCsAddrs ? (void *)out.w.lpcsaBuffer[0].RemoteAddr.lpSockaddr : NULL;
    check("next-address", a && a->sin_family == AF_INET && a->sin_addr.s_addr == htonl(INADDR_LOOPBACK)
        && out.w.lpcsaBuffer[0].iSocketType == SOCK_STREAM && out.w.lpcsaBuffer[0].iProtocol == IPPROTO_TCP);
    a = a ? (void *)out.w.lpcsaBuffer[0].LocalAddr.lpSockaddr : NULL;
    check("next-local", a && a->sin_family == AF_INET && !a->sin_addr.s_addr && !a->sin_port);
    len = sizeof out;
    check("no-more", lost(WSALookupServiceNextW(h, all, &len, &out.w) == SOCKET_ERROR, WSA_E_NO_MORE));
    check("ioctl", lost(WSANSPIoctl(h, SIO_NSP_NOTIFY_CHANGE, NULL, 0, NULL, 0, &len, NULL) == SOCKET_ERROR, WSAEOPNOTSUPP));
    check("end", !WSALookupServiceEnd(h));
    check("end-twice", lost(WSALookupServiceEnd(h) == SOCKET_ERROR, WSA_INVALID_HANDLE));
    check("next-ended", lost(WSALookupServiceNextW(h, all, &len, &out.w) == SOCKET_ERROR, WSA_INVALID_HANDLE));

    // A port class puts its port in; the call's flags can only narrow. A
    // service of the program's own (LUP_RES_SERVICE) is at any address of it.
    q.lpServiceClassId = &port;
    check("port", !WSALookupServiceBeginW(&q, LUP_RETURN_ADDR | LUP_RES_SERVICE, &h));
    len = sizeof out;
    memset(&out, 0, sizeof out);
    check("port-next", !WSALookupServiceNextW(h, all, &len, &out.w) && !out.w.lpszServiceInstanceName && !out.w.lpServiceClassId);
    a = out.w.dwNumberOfCsAddrs ? (void *)out.w.lpcsaBuffer[0].RemoteAddr.lpSockaddr : NULL;
    check("port-remote", a && ntohs(a->sin_port) == 8048 && !a->sin_addr.s_addr);
    WSALookupServiceEnd(h);
    check("flush", !WSALookupServiceBeginW(&q, LUP_RETURN_ADDR, &h));
    len = sizeof out;
    check("flushed", lost(WSALookupServiceNextW(h, LUP_FLUSHPREVIOUS, &len, &out.w) == SOCKET_ERROR, WSA_E_NO_MORE));
    WSALookupServiceEnd(h);

    // The computer's own name, and the name of a numeric address.
    GUID host = SVCID_HOSTNAME, reverse = SVCID_INET_HOSTADDRBYINETSTRING;
    q.lpServiceClassId = &host;
    q.lpszServiceInstanceName = NULL;
    check("own", !WSALookupServiceBeginW(&q, LUP_RETURN_NAME, &h));
    len = sizeof out;
    check("own-name", !WSALookupServiceNextW(h, LUP_RETURN_NAME, &len, &out.w) && !_wcsicmp(out.w.lpszServiceInstanceName, own));
    WSALookupServiceEnd(h);
    q.lpServiceClassId = &reverse;
    q.lpszServiceInstanceName = text;
    check("reverse", !WSALookupServiceBeginW(&q, LUP_RETURN_NAME, &h));
    len = sizeof out;
    check("reverse-name", !WSALookupServiceNextW(h, LUP_RETURN_NAME, &len, &out.w) && out.w.lpszServiceInstanceName[0]);
    WSALookupServiceEnd(h);

    char narrow[] = "localhost", own_a[256] = "";
    gethostname(own_a, sizeof own_a);
    WSAQUERYSETA qa = {0};
    qa.dwSize = sizeof qa;
    qa.lpszServiceInstanceName = narrow;
    qa.lpServiceClassId = &class;
    qa.dwNameSpace = NS_ALL;
    check("ansi", !WSALookupServiceBeginA(&qa, LUP_RETURN_NAME, &h));
    len = sizeof out;
    check("ansi-next", !WSALookupServiceNextA(h, LUP_RETURN_NAME, &len, &out.a) && !_stricmp(out.a.lpszServiceInstanceName, own_a)
        && !out.a.dwNumberOfCsAddrs);
    WSALookupServiceEnd(h);

    q.lpszServiceInstanceName = name;
    q.lpServiceClassId = NULL;
    check("no-class", lost(WSALookupServiceBeginW(&q, LUP_RETURN_NAME, &h) == SOCKET_ERROR, WSA_INVALID_PARAMETER));
    GUID other = stranger;
    q.lpServiceClassId = &other;
    // As a host's name.
    check("strange-class", !WSALookupServiceBeginW(&q, LUP_RETURN_NAME, &h));
    WSALookupServiceEnd(h);
    q.lpServiceClassId = &class;
    q.dwNameSpace = NS_NIS;
    check("strange-space", lost(WSALookupServiceBeginW(&q, LUP_RETURN_NAME, &h) == SOCKET_ERROR, WSASERVICE_NOT_FOUND));
    q.dwNameSpace = NS_DNS;
    check("containers", lost(WSALookupServiceBeginW(&q, LUP_CONTAINERS, &h) == SOCKET_ERROR, WSANO_DATA));
    q.dwSize = 4;
    check("query-size", lost(WSALookupServiceBeginW(&q, LUP_RETURN_NAME, &h) == SOCKET_ERROR, WSAEFAULT));
    BAD("query-null", lost(WSALookupServiceBeginW(NULL, LUP_RETURN_NAME, &h) == SOCKET_ERROR, WSAEFAULT));
}

static void small_text(void) {
    WCHAR two[2];
    struct in_addr a;
    check("host-short", lost(GetHostNameW(two, 2) == SOCKET_ERROR, WSAEFAULT));
    check("host-null", lost(GetHostNameW(NULL, 256) == SOCKET_ERROR, WSAEFAULT));
    check("pton-null", InetPtonW(AF_INET, NULL, &a) == -1 && WSAGetLastError() == WSAEFAULT);
    check("pton-wide", !InetPtonW(AF_INET, L"192.0.2.\x0661", &a));
}

/// One part; an exception ends it alone.
static void part(const char *name, void (*run)(void)) {
    DWORD code = 0;
    FAULT_CODE(code, run());
    if (code) printf("  exception %#lx\n", code), check(name, 0);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    WSADATA d;
    ADDRINFOEXW *r;
    HANDLE h;
    WSAQUERYSETW q = {0};
    check("before", GetAddrInfoExW(L"127.0.0.1", NULL, NS_DNS, NULL, NULL, &r, NULL, NULL, NULL, NULL) == WSANOTINITIALISED);
    check("before-query", lost(WSALookupServiceBeginW(&q, 0, &h) == SOCKET_ERROR, WSANOTINITIALISED));
    check("startup", !WSAStartup(MAKEWORD(2, 2), &d));
    part("small_text", small_text);
    part("providers", providers);
    part("arguments", arguments);
    part("asynchronous", asynchronous);
    part("registration", registration);
    part("queries", queries);
    check("cleanup", !WSACleanup());
    printf("failures: %d\n", fails);
    return fails != 0;
}
