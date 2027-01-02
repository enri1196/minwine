// level: crt
// link: ws2_32
//
// M11, D1657: sockets on completion ports, and Winsock's extension functions, in
// both widths (the 32-bit program, m11_wow64_socket_ports.c, includes this file).
// Loopback only. What is checked is Microsoft's documentation, or a rule of D1657
// that is marked as inferred there; m11_socket_ports_probe.c asks Windows for
// those.
#define _WIN32_WINNT 0x0A00
#include "m11_socket_ports.h"

// ---------------------------------------------------------------- lookups

static void lookups(void) {
    SOCKET s = fresh(0), u = bound(SOCK_DGRAM);
    check("lookup", find_all(s));
    check("lookup-datagram", find_all(u));
    GUID id = WSAID_ACCEPTEX, other = {0x12345678, 1, 2, {3, 4, 5, 6, 7, 8, 9, 10}};
    void *f = NULL;
    DWORD n = 0;
    check("lookup-unknown", extension(s, other, &f) == WSAEINVAL && !f);
    check("lookup-short-id", lost(WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &id, 15, &f, sizeof f, &n, NULL, NULL), WSAEFAULT));
    check("lookup-short-answer", lost(WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &id, sizeof id, &f, sizeof f - 1, &n, NULL, NULL), WSAEFAULT));
    // An overlapped one ends like any other call.
    struct call *c = with_event();
    int r = WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &id, sizeof id, &f, sizeof f, &n, (WSAOVERLAPPED *)&c->ov, NULL);
    check("lookup-overlapped", !r && f == (void *)accept_ex && finish(s, c, &n) == 0);
    closesocket(s), closesocket(u);
    check("lookup-closed", extension(s, id, &f) == WSAENOTSOCK);
}

// ---------------------------------------------------------------- ports

/// One packet for `c` with `key`, and nothing behind it.
static int told(HANDLE port, struct call *c, ULONG_PTR key, DWORD error, DWORD bytes) {
    struct packet p = packet(port, 10000);
    int ok = p.ov == &c->ov && p.key == key && p.bytes == bytes && p.ok == !error && (!error || p.error == error);
    if (!ok)
        printf("  packet %d, error %lu, bytes %lu, key %lu, %s\n", p.ok, p.error, p.bytes, (DWORD)p.key,
               p.ov == &c->ov ? "this call's" : p.ov ? "another's" : "none");
    return ok;
}

static int silent(HANDLE port) { return !packet(port, 50).ov; }

static void ports(void) {
    SOCKET c, s;
    pair(&c, &s);
    HANDLE port = CreateIoCompletionPort((HANDLE)s, NULL, 7, 0);
    check("port", port != NULL);
    check("port-again", !CreateIoCompletionPort((HANDLE)s, port, 8, 0) && GetLastError() == ERROR_INVALID_PARAMETER);
    struct call *r = without(), *w = without();
    check("recv-waits", receive(s, r) == WSA_IO_PENDING && silent(port));
    send(c, "data", 4, 0);
    check("recv-packet", told(port, r, 7, 0, 4) && !memcmp(r->buf, "data", 4));
    // A call that ends at once has its packet too.
    check("send-packet", started(give(s, w, "answer")) && told(port, w, 7, 0, 6));
    send(c, "more", 4, 0);
    recv(s, r->buf, 1, MSG_PEEK);
    r = without();
    check("recv-at-once", started(receive(s, r)) && told(port, r, 7, 0, 4) && silent(port));
    // The low bit of hEvent keeps the packet away.
    r = with_event();
    HANDLE event = r->ov.hEvent;
    r->ov.hEvent = (HANDLE)((ULONG_PTR)event | 1);
    receive(s, r);
    send(c, "odd", 3, 0);
    DWORD n, flags;
    check("recv-no-packet", WaitForSingleObject(event, 10000) == WAIT_OBJECT_0
          && WSAGetOverlappedResult(s, (WSAOVERLAPPED *)&r->ov, &n, FALSE, &flags) && n == 3 && silent(port));
    // Both an event and a port.
    r = with_event();
    receive(s, r);
    send(c, "both", 4, 0);
    check("recv-event-and-packet", told(port, r, 7, 0, 4) && WaitForSingleObject(r->ov.hEvent, 0) == WAIT_OBJECT_0);
    // A cancel and a close have their packets.
    r = without();
    receive(s, r);
    check("cancel", CancelIoEx((HANDLE)s, &r->ov) && told(port, r, 7, ERROR_OPERATION_ABORTED, 0));
    r = without();
    receive(s, r);
    closesocket(s);
    struct packet p = packet(port, 10000);
    check("close-packet", !p.ok && p.ov == &r->ov && p.key == 7 && p.error && silent(port));
    closesocket(c);

    // The end of the stream is a success with 0 bytes, a reset an error.
    pair(&c, &s);
    CreateIoCompletionPort((HANDLE)s, port, 8, 0);
    r = without();
    receive(s, r);
    shutdown(c, SD_SEND);
    check("end-packet", told(port, r, 8, 0, 0));
    closesocket(s), closesocket(c);
    pair(&c, &s);
    CreateIoCompletionPort((HANDLE)s, port, 9, 0);
    r = without();
    receive(s, r);
    struct linger hard = {1, 0};
    setsockopt(c, SOL_SOCKET, SO_LINGER, (char *)&hard, sizeof hard);
    closesocket(c);
    check("reset-packet", told(port, r, 9, ERROR_NETNAME_DELETED, 0));
    closesocket(s);
    CloseHandle(port);
}

static void skips(void) {
    SOCKET c, s;
    pair(&c, &s);
    HANDLE port = CreateIoCompletionPort((HANDLE)s, NULL, 3, 0);
    check("skip-modes", SetFileCompletionNotificationModes((HANDLE)s, FILE_SKIP_COMPLETION_PORT_ON_SUCCESS));
    struct call *w = without(), *r = without();
    int e = give(s, w, "quick");
    check("skip-at-once", e ? told(port, w, 3, 0, 5) : w->ov.InternalHigh == 5 && silent(port));
    printf("observe skip: a send ends %s\n", e ? "later" : "at once");
    check("skip-not-later", receive(s, r) == WSA_IO_PENDING && send(c, "late", 4, 0) == 4 && told(port, r, 3, 0, 4));
    closesocket(c), closesocket(s);
    CloseHandle(port);
}

static void datagrams(void) {
    SOCKET a = bound(SOCK_DGRAM), b = bound(SOCK_DGRAM);
    HANDLE port = CreateIoCompletionPort((HANDLE)a, NULL, 1, 0);
    CreateIoCompletionPort((HANDLE)b, port, 2, 0);
    struct call *r = without(), *w = without();
    struct sockaddr_in to = at_loopback(port_of(b)), from = {0};
    int size = sizeof from;
    WSABUF in = {4, r->buf}, out = {4, (char *)"ping"};
    DWORD flags = 0;
    check("recvfrom-waits", answer_of(!WSARecvFrom(b, &in, 1, NULL, &flags, (struct sockaddr *)&from, &size, (WSAOVERLAPPED *)&r->ov, NULL)) == WSA_IO_PENDING);
    check("sendto", started(answer_of(!WSASendTo(a, &out, 1, NULL, 0, (struct sockaddr *)&to, sizeof to, (WSAOVERLAPPED *)&w->ov, NULL))));
    // One packet each, in either order.
    struct packet p = packet(port, 10000), q = packet(port, 10000);
    check("datagram-packets", p.ok && q.ok && p.key + q.key == 3 && (p.key == 1 ? p.ov == &w->ov && q.ov == &r->ov : p.ov == &r->ov && q.ov == &w->ov));
    check("recvfrom-sender", ntohs(from.sin_port) == port_of(a) && size == sizeof from && !memcmp(r->buf, "ping", 4));
    // A datagram that is too long: the error is the packet's.
    r = without(), in.buf = r->buf, flags = 0;
    WSARecv(b, &in, 1, NULL, &flags, (WSAOVERLAPPED *)&r->ov, NULL);
    sendto(a, "much too long", 13, 0, (struct sockaddr *)&to, sizeof to);
    check("datagram-long", told(port, r, 2, ERROR_MORE_DATA, 4));

    // WSASendMsg and WSARecvMsg.
    r = without(), w = without();
    memset(&from, 0, sizeof from);
    in = (WSABUF){4, r->buf};
    WSABUF pieces[2] = {{2, (char *)"po"}, {2, (char *)"ng"}};
    WSAMSG m = {(struct sockaddr *)&from, sizeof from, &in, 1, {0, NULL}, 0};
    WSAMSG o = {(struct sockaddr *)&to, sizeof to, pieces, 2, {0, NULL}, 0};
    check("recvmsg-waits", answer_of(!recv_msg(b, &m, NULL, (WSAOVERLAPPED *)&r->ov, NULL)) == WSA_IO_PENDING);
    check("sendmsg", started(answer_of(!send_msg(a, &o, 0, NULL, (WSAOVERLAPPED *)&w->ov, NULL))) );
    p = packet(port, 10000), q = packet(port, 10000);
    check("message-packets", p.ok && q.ok && p.key + q.key == 3);
    check("recvmsg", !memcmp(r->buf, "pong", 4) && ntohs(from.sin_port) == port_of(a) && m.namelen == sizeof from && !m.dwFlags);
    sendto(a, "much too long", 13, 0, (struct sockaddr *)&to, sizeof to);
    DWORD n = 0;
    check("recvmsg-long", lost(recv_msg(b, &m, &n, NULL, NULL), WSAEMSGSIZE) && m.dwFlags & MSG_TRUNC);
    closesocket(a), closesocket(b);
    CloseHandle(port);
}

/// Many calls on one port: each has one packet, and the stream its order.
static void many(void) {
    enum { N = 200 };
    SOCKET c, s;
    pair(&c, &s);
    HANDLE port = CreateIoCompletionPort((HANDLE)s, NULL, 1, 0);
    CreateIoCompletionPort((HANDLE)c, port, 2, 0);
    static struct call *in[N], *out[N];
    int ok = 1;
    for (int i = 0; i < N; i++) {
        in[i] = without();
        WSABUF b = {4, in[i]->buf};
        DWORD flags = MSG_WAITALL;
        ok &= started(answer_of(!WSARecv(s, &b, 1, NULL, &flags, (WSAOVERLAPPED *)&in[i]->ov, NULL)));
    }
    for (int i = 0; i < N; i++) {
        char text[8];
        snprintf(text, sizeof text, "%04d", i);
        out[i] = without();
        memcpy(out[i]->buf, text, 4);
        ok &= started(give(c, out[i], out[i]->buf));
    }
    int next = 0, sent = 0;
    for (int i = 0; i < 2 * N; i++) {
        struct packet p = packet(port, 10000);
        ok &= p.ok && p.bytes == 4;
        if (p.key == 2) sent++;
        else ok &= next < N && p.ov == &in[next]->ov && atoi(in[next]->buf) == next, next++;
    }
    check("many", ok && next == N && sent == N && silent(port));
    closesocket(c), closesocket(s);
    CloseHandle(port);
}

// ---------------------------------------------------------------- AcceptEx

static void accepted(void) {
    SOCKET l = bound(SOCK_STREAM), s = fresh(0);
    HANDLE port = CreateIoCompletionPort((HANDLE)l, NULL, 5, 0);
    struct call *a = without();
    DWORD n, seconds = 0;
    int size = sizeof seconds;
    check("accept-waits", accepts(l, s, a, 100) == WSA_IO_PENDING && silent(port));
    check("accept-time-none", !getsockopt(s, SOL_SOCKET, SO_CONNECT_TIME, (char *)&seconds, &size) && seconds == 0xFFFFFFFF);
    SOCKET c = connected(l);
    // With room for data it waits for some.
    check("accept-waits-data", silent(port));
    check("accept-time", !getsockopt(s, SOL_SOCKET, SO_CONNECT_TIME, (char *)&seconds, &size) && seconds < 60);
    send(c, "hello", 5, 0);
    check("accept-packet", told(port, a, 5, 0, 5) && !memcmp(a->buf, "hello", 5));
    struct sockaddr *own = NULL, *peer = NULL;
    int own_size = 0, peer_size = 0;
    accept_addresses(a->buf, 100, ROOM, ROOM, &own, &own_size, &peer, &peer_size);
    check("accept-addresses", own_size == sizeof(struct sockaddr_in) && peer_size == own_size
          && ntohs(((struct sockaddr_in *)own)->sin_port) == port_of(l) && ntohs(((struct sockaddr_in *)peer)->sin_port) == port_of(c));
    check("accept-context", !setsockopt(s, SOL_SOCKET, SO_UPDATE_ACCEPT_CONTEXT, (char *)&l, sizeof l));
    struct sockaddr_in from = {0};
    size = sizeof from;
    check("accept-peer", !getpeername(s, (struct sockaddr *)&from, &size) && ntohs(from.sin_port) == port_of(c));
    char b[8];
    patient(c), patient(s);
    check("accept-works", send(s, "abc", 3, 0) == 3 && recv(c, b, 8, 0) == 3 && send(c, "de", 2, 0) == 2 && recv(s, b, 8, 0) == 2);
    closesocket(c), closesocket(s);

    // Without room for data the connection is enough, also one that stands already.
    c = connected(l), s = fresh(0), a = without();
    check("accept-at-once", started(accepts(l, s, a, 0)) && told(port, a, 5, 0, 0));
    // The socket is connected now.
    struct call *again = without();
    SOCKET c2 = connected(l);
    int e = accepts(l, s, again, 0);
    check("accept-used", e == WSAEINVAL || e == WSAEISCONN);
    SOCKET s2 = accept(l, NULL, NULL);
    check("accept-beside", s2 != INVALID_SOCKET);
    closesocket(c), closesocket(s), closesocket(c2), closesocket(s2);

    // A cancel leaves the accepting socket as it was, the close of the listener ends it.
    s = fresh(0), a = without();
    accepts(l, s, a, 0);
    check("accept-cancel", CancelIoEx((HANDLE)l, &a->ov) && told(port, a, 5, ERROR_OPERATION_ABORTED, 0));
    a = without();
    check("accept-after-cancel", accepts(l, s, a, 0) == WSA_IO_PENDING);
    closesocket(l);
    struct packet p = packet(port, 10000);
    check("accept-closed", !p.ok && p.ov == &a->ov && p.key == 5);

    // Errors that Learn names.
    l = fresh(1), a = with_event();
    check("accept-not-listening", accepts(l, s, a, 0) == WSAEINVAL);
    SOCKET l2 = bound(SOCK_STREAM);
    check("accept-no-socket", accepts(l2, INVALID_SOCKET, a, 0) == WSAENOTSOCK);
    closesocket(l), closesocket(l2), closesocket(s);
    CloseHandle(port);

    // Several sockets wait on one listener, and get their connections in order.
    l = bound(SOCK_STREAM);
    SOCKET in[3], out[3];
    struct call *calls[3];
    int ok = 1;
    for (int i = 0; i < 3; i++) ok &= accepts(l, in[i] = fresh(0), calls[i] = with_event(), 0) == WSA_IO_PENDING;
    for (int i = 0; i < 3; i++) {
        out[i] = connected(l);
        ok &= !finish(l, calls[i], &n);
        size = sizeof from;
        ok &= !getpeername(in[i], (struct sockaddr *)&from, &size) && ntohs(from.sin_port) == port_of(out[i]);
    }
    check("accept-several", ok);
    // One whose connection sends nothing does not keep the next one from its own.
    SOCKET quiet, loud;
    struct call *first = with_event(), *second = with_event();
    accepts(l, quiet = fresh(0), first, 64), accepts(l, loud = fresh(0), second, 64);
    SOCKET c3 = connected(l), c4 = connected(l);
    send(c4, "loud", 4, 0);
    check("accept-past-quiet", !finish(l, second, &n) && n == 4 && WaitForSingleObject(first->ov.hEvent, 50) == WAIT_TIMEOUT);
    send(c3, "q", 1, 0);
    check("accept-quiet", !finish(l, first, &n) && n == 1);
    closesocket(quiet), closesocket(loud), closesocket(c3), closesocket(c4);
    for (int i = 0; i < 3; i++) closesocket(in[i]), closesocket(out[i]);
    closesocket(l);
}

// ---------------------------------------------------------------- ConnectEx

static void connecting(void) {
    SOCKET l = bound(SOCK_STREAM), c = fresh(1);
    HANDLE port = CreateIoCompletionPort((HANDLE)c, NULL, 6, 0);
    struct call *a = without();
    DWORD n, seconds = 0;
    int size = sizeof seconds;
    char b[16] = {0};
    check("connect-packet", started(connects(c, port_of(l), a, "first")) && told(port, a, 6, 0, 5));
    check("connect-context", !setsockopt(c, SOL_SOCKET, SO_UPDATE_CONNECT_CONTEXT, NULL, 0));
    check("connect-time", !getsockopt(c, SOL_SOCKET, SO_CONNECT_TIME, (char *)&seconds, &size) && seconds < 60);
    SOCKET s = accept(l, NULL, NULL);
    patient(s), patient(c);
    check("connect-data", recv(s, b, 5, MSG_WAITALL) == 5 && !memcmp(b, "first", 5));
    check("connect-works", send(s, "back", 4, 0) == 4 && recv(c, b, 4, MSG_WAITALL) == 4);
    check("connect-again", connects(c, port_of(l), without(), NULL) == WSAEISCONN);
    closesocket(s), closesocket(c);
    CloseHandle(port);

    // It has to be bound.
    c = fresh(0);
    check("connect-unbound", connects(c, port_of(l), with_event(), NULL) == WSAEINVAL);
    check("connect-context-none", lost(setsockopt(c, SOL_SOCKET, SO_UPDATE_CONNECT_CONTEXT, NULL, 0), WSAENOTCONN));
    closesocket(c);
    check("connect-listening", connects(l, port_of(l), with_event(), NULL) == WSAEINVAL);

    // Nobody listens there. The socket may try again (Learn).
    SOCKET gone = bound(SOCK_STREAM);
    int none = port_of(gone);
    closesocket(gone);
    c = fresh(1), a = with_event();
    int e = connects(c, none, a, NULL);
    check("connect-refused", e == WSA_IO_PENDING ? finish(c, a, &n) == WSAECONNREFUSED : e == WSAECONNREFUSED);
    a = with_event();
    check("connect-retried", started(connects(c, port_of(l), a, NULL)) && !finish(c, a, &n) && n == 0);
    s = accept(l, NULL, NULL);
    check("connect-both", send(c, "x", 1, 0) == 1 && recv(s, b, 1, 0) == 1);
    closesocket(s), closesocket(c);

    // ConnectEx to AcceptEx, over IPv6 as well.
    SOCKET l6 = WSASocketW(AF_INET6, SOCK_STREAM, 0, NULL, 0, WSA_FLAG_OVERLAPPED);
    SOCKET s6 = WSASocketW(AF_INET6, SOCK_STREAM, 0, NULL, 0, WSA_FLAG_OVERLAPPED);
    SOCKET c6 = WSASocketW(AF_INET6, SOCK_STREAM, 0, NULL, 0, WSA_FLAG_OVERLAPPED);
    struct sockaddr_in6 six = {.sin6_family = AF_INET6, .sin6_addr = IN6ADDR_LOOPBACK_INIT}, at;
    size = sizeof at;
    if (bind(l6, (struct sockaddr *)&six, sizeof six) || listen(l6, 4) || getsockname(l6, (struct sockaddr *)&at, &size)
        || bind(c6, (struct sockaddr *)&six, sizeof six)) {
        printf("observe ipv6: none here\n");
    } else {
        struct call *in = with_event(), *out = with_event();
        DWORD room = sizeof six + 16;
        e = answer_of(accept_ex(l6, s6, in->buf, 64, room, room, NULL, &in->ov));
        int f = answer_of(connect_ex(c6, (struct sockaddr *)&at, sizeof at, (void *)"six", 3, NULL, &out->ov));
        check("v6", e == WSA_IO_PENDING && started(f) && !finish(c6, out, &n) && n == 3 && !finish(l6, in, &n) && n == 3);
        struct sockaddr *own = NULL, *peer = NULL;
        int own_size = 0, peer_size = 0;
        accept_addresses(in->buf, 64, room, room, &own, &own_size, &peer, &peer_size);
        check("v6-addresses", own_size == sizeof six && peer_size == sizeof six && !memcmp(own, &at, 24) && peer->sa_family == AF_INET6);
    }
    closesocket(l6), closesocket(s6), closesocket(c6), closesocket(l);
}

// ---------------------------------------------------------------- DisconnectEx

static void disconnecting(void) {
    SOCKET l = bound(SOCK_STREAM), c = fresh(1);
    struct call *a = with_event();
    char b[8];
    DWORD n;
    connects(c, port_of(l), a, NULL), finish(c, a, &n);
    setsockopt(c, SOL_SOCKET, SO_UPDATE_CONNECT_CONTEXT, NULL, 0);
    SOCKET s = accept(l, NULL, NULL);
    patient(s);
    HANDLE port = CreateIoCompletionPort((HANDLE)c, NULL, 4, 0);
    check("disconnect-flags", lost(!disconnect_ex(c, NULL, 1, 0), WSAEINVAL) && lost(!disconnect_ex(c, NULL, 0, 1), WSAEINVAL));
    a = without();
    check("disconnect", started(answer_of(disconnect_ex(c, &a->ov, TF_REUSE_SOCKET, 0))));
    check("disconnect-peer", recv(s, b, 8, 0) == 0);
    // The socket is free once the peer has closed too and its data is received
    // (Learn on TransmitFile, inferred for DisconnectEx).
    send(s, "last", 4, 0);
    closesocket(s);
    check("disconnect-waits", silent(port));
    check("disconnect-data", recv(c, b, 8, 0) == 4 && !memcmp(b, "last", 4));
    check("disconnect-packet", told(port, a, 4, 0, 0));
    // The socket connects again: it is still bound (Learn has no second bind).
    a = without();
    check("disconnect-reuse", started(connects(c, port_of(l), a, "re")) && told(port, a, 4, 0, 2));
    s = accept(l, NULL, NULL);
    patient(s);
    check("disconnect-reused", recv(s, b, 2, MSG_WAITALL) == 2);
    // Without an OVERLAPPED it waits.
    check("disconnect-blocking", disconnect_ex(c, NULL, 0, 0) && recv(s, b, 8, 0) == 0);
    // After that the connection can only be made free for another.
    check("disconnect-twice", lost(!disconnect_ex(c, NULL, 0, 0), WSAENOTCONN));
    closesocket(s);
    check("disconnect-then-reuse", disconnect_ex(c, NULL, TF_REUSE_SOCKET, 0));
    a = without();
    check("disconnect-free", started(connects(c, port_of(l), a, NULL)) && told(port, a, 4, 0, 0));
    closesocket(c), closesocket(l);
    c = fresh(1);
    check("disconnect-none", lost(!disconnect_ex(c, NULL, 0, 0), WSAENOTCONN));
    closesocket(c);
    CloseHandle(port);
}

// ---------------------------------------------------------------- TransmitFile

static HANDLE numbers(WCHAR *path, DWORD size) {
    WCHAR dir[MAX_PATH];
    GetTempPathW(MAX_PATH, dir);
    GetTempFileNameW(dir, L"tf", 0, path);
    HANDLE f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    char *data = malloc(size);
    for (DWORD i = 0; i < size; i++) data[i] = (char)(i * 7 + i / 251);
    DWORD n;
    WriteFile(f, data, size, &n, NULL);
    free(data);
    return f;
}

static char at_byte(DWORD i) { return (char)(i * 7 + i / 251); }

static DWORD WINAPI drains(void *p) {
    SOCKET s = *(SOCKET *)p;
    char b[4096];
    DWORD total = 0;
    int n;
    while ((n = recv(s, b, sizeof b, 0)) > 0) {
        for (int i = 0; i < n; i++)
            if (b[i] != at_byte(total + i)) return 0;
        total += n;
    }
    return total;
}

static void transmitting(void) {
    enum { SIZE = 3000000 };
    WCHAR path[MAX_PATH];
    HANDLE f = numbers(path, SIZE);
    SOCKET c, s;
    pair(&c, &s);
    HANDLE port = CreateIoCompletionPort((HANDLE)c, NULL, 2, 0);
    TRANSMIT_FILE_BUFFERS t = {(void *)"head", 4, (void *)"tail", 4};
    struct call *a = without();
    char b[64];
    a->ov.Offset = 1000;
    check("file", started(answer_of(transmit_file(c, f, 10, 0, &a->ov, &t, 0))) && told(port, a, 2, 0, 18));
    int ok = recv(s, b, 18, MSG_WAITALL) == 18 && !memcmp(b, "head", 4) && !memcmp(b + 14, "tail", 4);
    for (int i = 0; i < 10; i++) ok &= b[4 + i] == at_byte(1000 + i);
    check("file-data", ok);
    // Only the buffers, and up to the end of the file.
    a = without();
    check("file-none", started(answer_of(transmit_file(c, NULL, 0, 0, &a->ov, &t, 0))) && told(port, a, 2, 0, 8)
          && recv(s, b, 8, MSG_WAITALL) == 8 && !memcmp(b, "headtail", 8));
    a = without(), a->ov.Offset = SIZE - 5;
    check("file-end", started(answer_of(transmit_file(c, f, 0, 0, &a->ov, NULL, 0))) && told(port, a, 2, 0, 5)
          && recv(s, b, 5, MSG_WAITALL) == 5 && b[4] == at_byte(SIZE - 1));
    // All of it, more than the socket takes at once, with the end of the connection.
    HANDLE thread = CreateThread(NULL, 0, drains, &s, 0, NULL);
    a = without();
    check("file-all", started(answer_of(transmit_file(c, f, 0, 0, &a->ov, NULL, TF_DISCONNECT))) && told(port, a, 2, 0, SIZE));
    DWORD total = 0;
    WaitForSingleObject(thread, 20000);
    GetExitCodeThread(thread, &total);
    check("file-all-data", total == SIZE);
    closesocket(c), closesocket(s);

    // Without an OVERLAPPED from the file's position, and the call waits.
    pair(&c, &s);
    SetFilePointer(f, 20, NULL, FILE_BEGIN);
    check("file-blocking", transmit_file(c, f, 6, 0, NULL, NULL, 0) && recv(s, b, 6, MSG_WAITALL) == 6 && b[0] == at_byte(20));
    // A cancel of one that waits for the peer.
    a = with_event();
    int e = WSA_IO_PENDING, tries = 0;
    while ((e = answer_of(transmit_file(c, f, 0, 0, &a->ov, NULL, 0))) == 0 && tries++ < 20) a = with_event();
    check("file-waits", e == WSA_IO_PENDING && WaitForSingleObject(a->ov.hEvent, 50) == WAIT_TIMEOUT);
    DWORD n;
    check("file-cancel", CancelIoEx((HANDLE)c, &a->ov) && finish(c, a, &n) == WSA_OPERATION_ABORTED);
    closesocket(c), closesocket(s);

    SOCKET u = bound(SOCK_DGRAM);
    a = with_event();
    check("file-datagram", lost(!transmit_file(u, f, 1, 0, &a->ov, NULL, 0), WSAEINVAL));
    c = fresh(1);
    check("file-unconnected", lost(!transmit_file(c, f, 1, 0, &a->ov, NULL, 0), WSAENOTCONN));
    check("file-reuse-alone", lost(!transmit_file(c, f, 1, 0, &a->ov, NULL, TF_REUSE_SOCKET), WSAEINVAL));
    closesocket(c), closesocket(u);
    CloseHandle(f), CloseHandle(port);
}

// ---------------------------------------------------------------- the thread pool

static HANDLE pool_done;
static volatile LONG pool_error, pool_bytes, pool_calls;
static void *volatile pool_ov;

static VOID CALLBACK bound_done(DWORD error, DWORD bytes, OVERLAPPED *ov) {
    pool_error = error, pool_bytes = bytes, pool_ov = ov;
    InterlockedIncrement(&pool_calls);
    SetEvent(pool_done);
}

static VOID CALLBACK pool_io(PTP_CALLBACK_INSTANCE i, PVOID context, PVOID ov, ULONG error, ULONG_PTR bytes, PTP_IO io) {
    (void)i, (void)io, (void)context;
    bound_done(error, (DWORD)bytes, ov);
}

static int pooled(struct call *c, DWORD error, DWORD bytes) {
    int ok = WaitForSingleObject(pool_done, 10000) == WAIT_OBJECT_0;
    Sleep(20);
    ok = ok && pool_ov == (void *)&c->ov && (DWORD)pool_error == error && (DWORD)pool_bytes == bytes && pool_calls == 1;
    if (!ok) printf("  calls %ld, error %lx, bytes %ld\n", pool_calls, pool_error, pool_bytes);
    pool_calls = 0;
    return ok;
}

static void pools(void) {
    SOCKET c, s;
    pool_done = CreateEventW(NULL, FALSE, FALSE, NULL);
    pair(&c, &s);
    // minwine leaves it out (api/scope.txt); a pool's I/O object does the same.
    BOOL(WINAPI *bind_callback)(HANDLE, LPOVERLAPPED_COMPLETION_ROUTINE, ULONG) =
        (void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "BindIoCompletionCallback");
    struct call *r = without(), *w = without();
    if (bind_callback) {
        check("pool-bind", bind_callback((HANDLE)s, bound_done, 0));
        receive(s, r);
        send(c, "pool", 4, 0);
        check("pool-recv", pooled(r, 0, 4));
        check("pool-send", started(give(s, w, "sent")) && pooled(w, 0, 4));
    }
    closesocket(c), closesocket(s);

    pair(&c, &s);
    PTP_IO io = CreateThreadpoolIo((HANDLE)s, pool_io, NULL, NULL);
    check("threadpool-io", io != NULL);
    r = without(), w = without();
    StartThreadpoolIo(io);
    receive(s, r);
    send(c, "more", 4, 0);
    check("threadpool-recv", pooled(r, 0, 4));
    StartThreadpoolIo(io);
    check("threadpool-send", started(give(s, w, "sent")) && pooled(w, 0, 4));
    r = without();
    StartThreadpoolIo(io);
    receive(s, r);
    CancelIoEx((HANDLE)s, &r->ov);
    check("threadpool-cancel", pooled(r, ERROR_OPERATION_ABORTED, 0));
    closesocket(s), closesocket(c);
    WaitForThreadpoolIoCallbacks(io, FALSE);
    CloseThreadpoolIo(io);
}

static DWORD WINAPI watches(void *p) {
    (void)p;
    Sleep(100000);
    printf("stuck: FAIL\n");
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 98);
    return 0;
}

int main(void) {
    WSADATA d;
    setvbuf(stdout, NULL, _IONBF, 0);
    CreateThread(NULL, 0, watches, NULL, 0, NULL);
    check("startup", !WSAStartup(MAKEWORD(2, 2), &d));
    lookups();
    ports();
    skips();
    datagrams();
    many();
    accepted();
    connecting();
    disconnecting();
    transmitting();
    pools();
    check("cleanup", !WSACleanup());
    printf("m11_socket_ports %s, %d failures\n", fails ? "failed" : "ok", fails);
    return fails > 90 ? 90 : fails;
}
