// level: crt
// link: ws2_32 user32
//
// M11, D1325: the parts of the five message lookups where Wine differs from
// Learn's pages or they leave the answer open, minwine's inferred answers
// marked "inferred" at their check. Self-checking (D49); the "observe" lines
// are for a native run to compare. No name leaves the computer.
// Native run 52106714478 confirmed nothing here: the program crashed on Windows
// before its buffered output was written (D1418).
#include "m11_b_p17_async.h"

/// Each kind of request, with a buffer of the caller's choice.
static HANDLE ask(int kind, HWND to, char *b, int len) {
    static const struct in_addr a = { .S_un.S_un_b = {127, 0, 0, 1} };
    switch (kind) {
    case 0: return WSAAsyncGetHostByAddr(to, DONE, (const char *)&a, sizeof a, AF_INET, b, len);
    case 1: return WSAAsyncGetProtoByName(to, DONE, "tcp", b, len);
    case 2: return WSAAsyncGetProtoByNumber(to, DONE, IPPROTO_UDP, b, len);
    case 3: return WSAAsyncGetServByName(to, DONE, "smtp", "tcp", b, len);
    default: return WSAAsyncGetServByPort(to, DONE, htons(80), NULL, b, len);
    }
}

static void check_n(const char *what, int kind, int ok) {
    char name[48];
    sprintf(name, "%s-%d", what, kind);
    check(name, ok);
}

static void buffers(void) {
    for (int k = 0; k < 5; k++) {
        // Too small: WSAENOBUFS with the size to come back with, which is
        // enough, and one byte less is not. Nothing past it is written.
        check_n("small", k, refused(ask(k, box, room, 4), WSAENOBUFS) && got_size > 4 && got_size < 512);
        int need = got_size;
        check_n("one-less", k, refused(ask(k, box, room, need - 1), WSAENOBUFS) && got_size == need);
        memset(room, 0x5A, sizeof room);
        // The buffer is a char *: its address may be odd.
        check_n("exact", k, answered(ask(k, box, room + 1, need)) && !got_error && got_size == need);
        check_n("whole", k, room[0] == 0x5A && room[1 + need] == 0x5A && room[need] != 0x5A);
        check_n("no-buffer", k, refused(ask(k, box, NULL, MAXGETHOSTSTRUCT), WSAEFAULT)); // inferred
        check_n("bad-window", k, !ask(k, (HWND)(ULONG_PTR)0x7FFE, room, sizeof room) && WSAGetLastError() == WSAEINVAL); // inferred
        HANDLE t = ask(k, box, room, sizeof room);
        // The answer may be faster than the cancel.
        if (!WSACancelAsyncRequest(t)) {
            MSG m;
            Sleep(50);
            check_n("cancelled", k, !PeekMessageW(&m, box, DONE, DONE, PM_REMOVE));
        } else {
            check_n("cancelled", k, answered(t) && !got_error);
        }
    }
}

/// Learn has the message bring the error of an address that cannot be read;
/// the same for the other arguments is inferred.
static void arguments(void) {
    char ip[16] = {0};
    check("addr-null", refused(WSAAsyncGetHostByAddr(box, DONE, NULL, 4, AF_INET, room, sizeof room), WSAEFAULT));
    check("addr-short", refused(WSAAsyncGetHostByAddr(box, DONE, ip, 3, AF_INET, room, sizeof room), WSAEFAULT));
    check("addr-type", refused(WSAAsyncGetHostByAddr(box, DONE, ip, 16, 77, room, sizeof room), WSAEAFNOSUPPORT));
    check("proto-null", refused(WSAAsyncGetProtoByName(box, DONE, NULL, room, sizeof room), WSAEFAULT));
    check("service-null", refused(WSAAsyncGetServByName(box, DONE, NULL, NULL, room, sizeof room), WSAEFAULT));
    // The name is read by the call: it may change afterwards.
    char name[] = "smtp";
    HANDLE t = WSAAsyncGetServByName(box, DONE, name, NULL, room, sizeof room);
    memset(name, 'x', 4);
    check("name-copied", answered(t) && !got_error && ntohs(((struct servent *)room)->s_port) == 25);
    // The low 16 bits are the port (inferred).
    check("port-high", answered(WSAAsyncGetServByPort(box, DONE, htons(80) | 0x70000, "tcp", room, sizeof room)) && !got_error);
    ip[15] = 1;
    t = WSAAsyncGetHostByAddr(box, DONE, ip, sizeof ip, AF_INET6, room, sizeof room);
    check("host-v6", answered(t) && (got_error || (((struct hostent *)room)->h_length == 16
        && !memcmp(((struct hostent *)room)->h_addr_list[0], ip, 16))));
}

static void ordinals(void) {
    static const struct {
        int n;
        const char *name;
    } of[] = {{102, "WSAAsyncGetHostByAddr"}, {104, "WSAAsyncGetProtoByNumber"}, {105, "WSAAsyncGetProtoByName"},
              {106, "WSAAsyncGetServByPort"}, {107, "WSAAsyncGetServByName"}};
    HMODULE w = GetModuleHandleA("ws2_32.dll");
    for (int i = 0; i < 5; i++) {
        FARPROC p = GetProcAddress(w, of[i].name);
        check_n("ordinal", of[i].n, p && p == GetProcAddress(w, (LPCSTR)(ULONG_PTR)of[i].n));
    }
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    check("before", !WSAAsyncGetProtoByNumber(NULL, DONE, 6, room, sizeof room) && WSAGetLastError() == WSANOTINITIALISED);
    open_box();
    buffers();
    arguments();
    ordinals();
    check("cleanup", !WSACleanup());
    printf("failures: %d\n", fails);
    return fails != 0;
}
