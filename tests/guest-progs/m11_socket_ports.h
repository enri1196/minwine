// The extension functions and the overlapped calls of the m11_socket_ports
// programs (D1657).
#include "m11_b_p17_winsock.h"

static LPFN_ACCEPTEX accept_ex;
static LPFN_CONNECTEX connect_ex;
static LPFN_DISCONNECTEX disconnect_ex;
static LPFN_TRANSMITFILE transmit_file;
static LPFN_GETACCEPTEXSOCKADDRS accept_addresses;
static LPFN_WSARECVMSG recv_msg;
static LPFN_WSASENDMSG send_msg;

/// The error of the lookup of `id`, 0 for none.
static int extension(SOCKET s, GUID id, void *f) {
    DWORD got = 0;
    int r = WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &id, sizeof id, f, sizeof(void *), &got, NULL, NULL);
    return r ? WSAGetLastError() : got == sizeof(void *) ? 0 : -1;
}

static int find_all(SOCKET s) {
    return !extension(s, (GUID)WSAID_ACCEPTEX, &accept_ex) && !extension(s, (GUID)WSAID_CONNECTEX, &connect_ex)
        && !extension(s, (GUID)WSAID_DISCONNECTEX, &disconnect_ex) && !extension(s, (GUID)WSAID_TRANSMITFILE, &transmit_file)
        && !extension(s, (GUID)WSAID_GETACCEPTEXSOCKADDRS, &accept_addresses) && !extension(s, (GUID)WSAID_WSARECVMSG, &recv_msg)
        && !extension(s, (GUID)WSAID_WSASENDMSG, &send_msg);
}

/// A call's block, its event and its room. None is freed: a DLL that forgets
/// one may still write to it.
struct call {
    OVERLAPPED ov;
    char buf[256];
};

static struct call *with_event(void) {
    struct call *c = calloc(1, sizeof *c);
    c->ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    return c;
}

static __attribute__((unused)) struct call *without(void) { return calloc(1, sizeof(struct call)); }

/// The answer of an overlapped call: 0 for an end at once, or its error.
static int answer_of(int good) { return good ? 0 : WSAGetLastError(); }

static int started(int answer) { return answer == 0 || answer == WSA_IO_PENDING; }

/// The call's error when it has ended (-1 if it does not within ten seconds),
/// and its bytes.
static int finish(SOCKET s, struct call *c, DWORD *bytes) {
    DWORD flags;
    *bytes = 77;
    if (c->ov.hEvent && WaitForSingleObject(c->ov.hEvent, 10000) != WAIT_OBJECT_0) return -1;
    return WSAGetOverlappedResult(s, (WSAOVERLAPPED *)&c->ov, bytes, FALSE, &flags) ? 0 : WSAGetLastError();
}

static int receive(SOCKET s, struct call *c) {
    WSABUF b = {sizeof c->buf, c->buf};
    DWORD flags = 0;
    return answer_of(!WSARecv(s, &b, 1, NULL, &flags, (WSAOVERLAPPED *)&c->ov, NULL));
}

static int give(SOCKET s, struct call *c, const char *text) {
    WSABUF b = {(ULONG)strlen(text), (char *)text};
    return answer_of(!WSASend(s, &b, 1, NULL, 0, (WSAOVERLAPPED *)&c->ov, NULL));
}

/// A stream socket that is bound, as ConnectEx wants it, and not listening.
static SOCKET fresh(int is_bound) {
    SOCKET s = WSASocketW(AF_INET, SOCK_STREAM, 0, NULL, 0, WSA_FLAG_OVERLAPPED);
    struct sockaddr_in a = at_loopback(0);
    if (is_bound && bind(s, (struct sockaddr *)&a, sizeof a)) printf("bind: FAIL\n"), fails++;
    return s;
}

/// Both ends of a connection.
static void pair(SOCKET *c, SOCKET *s) {
    SOCKET l = bound(SOCK_STREAM);
    *c = connected(l);
    *s = accept(l, NULL, NULL);
    patient(*c), patient(*s);
    closesocket(l);
}

#define ROOM (sizeof(struct sockaddr_in) + 16)

static int accepts(SOCKET l, SOCKET s, struct call *c, DWORD data) {
    return answer_of(accept_ex(l, s, c->buf, data, ROOM, ROOM, NULL, &c->ov));
}

static int connects(SOCKET s, int port, struct call *c, const char *text) {
    struct sockaddr_in a = at_loopback(port);
    return answer_of(connect_ex(s, (struct sockaddr *)&a, sizeof a, (void *)text, text ? (DWORD)strlen(text) : 0, NULL, &c->ov));
}

/// The next packet of `port`, waited for at most `ms`.
struct packet {
    BOOL ok;
    DWORD bytes, error;
    ULONG_PTR key;
    OVERLAPPED *ov;
};

static struct packet packet(HANDLE port, DWORD ms) {
    struct packet p = {0};
    SetLastError(0);
    p.ok = GetQueuedCompletionStatus(port, &p.bytes, &p.key, &p.ov, ms);
    p.error = GetLastError();
    return p;
}
