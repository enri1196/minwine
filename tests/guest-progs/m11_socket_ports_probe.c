// level: crt
// link: ws2_32
// cflags: -Wno-unused-function
//
// M11, D1657, observation only: what Microsoft's documentation leaves open about
// Winsock's extension functions and about sockets on completion ports. Each line
// names a question and what Windows answers; minwine's answers are D1657's
// "Inferred". Loopback only. It prints no addresses of memory, ids, ports or
// paths.
#define _WIN32_WINNT 0x0A00
#include "m11_socket_ports.h"

static void say(const char *what, long value) { printf("%s: %ld\n", what, value); }

/// What is on `port` within `ms`.
static void say_packet(const char *what, HANDLE port, DWORD ms, struct call *c) {
    struct packet p = packet(port, ms);
    if (!p.ov) printf("%s: none\n", what);
    else printf("%s: %s, error %lu, bytes %lu, status %08lx, %s\n", what, p.ok ? "ok" : "failed", p.ok ? 0 : p.error, p.bytes,
                (DWORD)p.ov->Internal, p.ov == &c->ov ? "this call's" : "another's");
}

static HANDLE port_for(SOCKET s, HANDLE port) { return CreateIoCompletionPort((HANDLE)s, port, 1, 0); }

/// How a started call ended, with its status.
static void say_end(const char *what, SOCKET s, struct call *c, int answer) {
    DWORD n = 0;
    printf("%s: call %d", what, answer);
    if (started(answer)) printf(", end %d, bytes %lu, status %08lx", finish(s, c, &n), n, (DWORD)c->ov.Internal);
    printf("\n");
}

static void lookups(void) {
    SOCKET s = fresh(0), u = bound(SOCK_DGRAM);
    void *f = NULL;
    GUID other = {0x12345678, 1, 2, {3, 4, 5, 6, 7, 8, 9, 10}};
    say("lookup, stream", find_all(s));
    say("lookup, unknown", extension(s, other, &f));
    GUID ids[] = {WSAID_ACCEPTEX, WSAID_CONNECTEX, WSAID_DISCONNECTEX, WSAID_TRANSMITFILE, WSAID_GETACCEPTEXSOCKADDRS, WSAID_WSARECVMSG, WSAID_WSASENDMSG};
    for (int i = 0; i < 7; i++) printf("lookup, datagram %d: %d\n", i, extension(u, ids[i], &f));
    GUID id = WSAID_ACCEPTEX;
    DWORD n = 77;
    say("lookup, short id", answer_of(!WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &id, 15, &f, sizeof f, &n, NULL, NULL)));
    say("lookup, short answer", answer_of(!WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &id, sizeof id, &f, 3, &n, NULL, NULL)));
    say("lookup, no id", answer_of(!WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, NULL, 0, &f, sizeof f, &n, NULL, NULL)));
    find_all(s);
    closesocket(s), closesocket(u);
}

static void accepting(void) {
    SOCKET l = bound(SOCK_STREAM), s = fresh(0);
    struct call *a = with_event();
    DWORD n;
    say("accept, no overlapped", answer_of(accept_ex(l, s, a->buf, 0, ROOM, ROOM, NULL, NULL)));
    say("accept, no buffer", answer_of(accept_ex(l, s, NULL, 0, ROOM, ROOM, NULL, &a->ov)));
    say("accept, own room 16", answer_of(accept_ex(l, s, a->buf, 0, 16, ROOM, NULL, &a->ov)));
    say("accept, own room 0", answer_of(accept_ex(l, s, a->buf, 0, 0, ROOM, NULL, &a->ov)));
    say("accept, peer room 16", answer_of(accept_ex(l, s, a->buf, 0, ROOM, 16, NULL, &a->ov)));
    say("accept, peer room 0", answer_of(accept_ex(l, s, a->buf, 0, ROOM, 0, NULL, &a->ov)));
    CancelIoEx((HANDLE)l, NULL);
    closesocket(l), closesocket(s);

    // Where the addresses are, and what the room behind them holds.
    l = bound(SOCK_STREAM), s = fresh(0), a = with_event();
    memset(a->buf, 0x5A, sizeof a->buf);
    int e = accepts(l, s, a, 10);
    SOCKET other = fresh(0);
    say("accept, the same socket twice", accepts(l, s, with_event(), 0));
    SOCKET c = connected(l);
    struct sockaddr_in name;
    int size = sizeof name;
    say("accept waits for data, getpeername", answer_of(!getpeername(s, (struct sockaddr *)&name, &size)));
    DWORD seconds = 77;
    size = sizeof seconds;
    getsockopt(s, SOL_SOCKET, SO_CONNECT_TIME, (char *)&seconds, &size);
    say("accept waits for data, time is none", seconds == 0xFFFFFFFF);
    send(c, "abc", 3, 0);
    say_end("accept", l, a, e);
    printf("accept, block:");
    for (DWORD i = 10; i < 10 + 2 * ROOM; i++) {
        char b = a->buf[i];
        int own = port_of(l), peer = port_of(c);
        DWORD j = (i - 10) % ROOM;
        int p = i < 10 + ROOM ? own : peer;
        // A port's bytes are named, not printed.
        if ((j == 2 || j == 4) && b == (char)(p >> 8)) printf(" P");
        else if ((j == 3 || j == 5) && b == (char)p) printf(" p");
        else printf(" %02x", (unsigned char)b);
    }
    printf("\n");
    struct sockaddr *own = NULL, *peer = NULL;
    int own_size = 0, peer_size = 0;
    accept_addresses(a->buf, 10, ROOM, ROOM, &own, &own_size, &peer, &peer_size);
    printf("accept, addresses at %d and %d, of %d and %d\n", (int)((char *)own - a->buf), (int)((char *)peer - a->buf), own_size, peer_size);

    // Before SO_UPDATE_ACCEPT_CONTEXT.
    size = sizeof name;
    say("accepted, getpeername", answer_of(!getpeername(s, (struct sockaddr *)&name, &size)));
    size = sizeof name;
    say("accepted, getsockname", answer_of(!getsockname(s, (struct sockaddr *)&name, &size)));
    say("accepted, shutdown", answer_of(!shutdown(s, SD_SEND)));
    say("accepted, context of no socket", answer_of(!setsockopt(s, SOL_SOCKET, SO_UPDATE_ACCEPT_CONTEXT, (char *)&(SOCKET){INVALID_SOCKET}, sizeof l)));
    say("accepted, context of another", answer_of(!setsockopt(s, SOL_SOCKET, SO_UPDATE_ACCEPT_CONTEXT, (char *)&other, sizeof other)));
    say("accepted, short context", answer_of(!setsockopt(s, SOL_SOCKET, SO_UPDATE_ACCEPT_CONTEXT, (char *)&l, 2)));
    say("accepted, context", answer_of(!setsockopt(s, SOL_SOCKET, SO_UPDATE_ACCEPT_CONTEXT, (char *)&l, sizeof l)));
    say("accepted, getpeername after it", answer_of(!getpeername(s, (struct sockaddr *)&name, &size)));
    closesocket(c), closesocket(s), closesocket(other);

    // The order of several, and the end by a close of either socket.
    SOCKET in[3], out[3];
    struct call *calls[3];
    for (int i = 0; i < 3; i++) accepts(l, in[i] = fresh(0), calls[i] = with_event(), 0);
    printf("accept, order:");
    for (int i = 0; i < 3; i++) {
        out[i] = connected(l);
        for (int wait = 0, j; wait < 200; wait++, Sleep(5)) {
            for (j = 0; j < 3; j++) if (calls[j] && HasOverlappedIoCompleted(&calls[j]->ov)) break;
            if (j == 3) continue;
            printf(" %d", j), calls[j] = NULL;
            break;
        }
    }
    printf("\n");
    for (int i = 0; i < 3; i++) closesocket(in[i]), closesocket(out[i]);
    a = with_event();
    e = accepts(l, s = fresh(0), a, 0);
    closesocket(s);
    say_end("accept, its accepting socket closed", l, a, WaitForSingleObject(a->ov.hEvent, 500) ? -1 : e);
    CancelIoEx((HANDLE)l, NULL);
    a = with_event();
    e = accepts(l, s = fresh(0), a, 0);
    closesocket(l);
    say_end("accept, its listener closed", s, a, e);
    // One whose connection is reset before its data.
    l = bound(SOCK_STREAM), a = with_event();
    e = accepts(l, s = fresh(0), a, 10);
    c = connected(l);
    Sleep(50);
    struct linger hard = {1, 0};
    setsockopt(c, SOL_SOCKET, SO_LINGER, (char *)&hard, sizeof hard);
    closesocket(c);
    say_end("accept, its connection reset", l, a, e);
    say("accept, the socket after that", accepts(l, s, with_event(), 0));
    closesocket(s);
    a = with_event();
    e = accepts(l, s = fresh(0), a, 10);
    closesocket(connected(l));
    say_end("accept, its connection ended without data", l, a, e);
    closesocket(s), closesocket(l);
    (void)n;
}

static void connecting(void) {
    SOCKET l = bound(SOCK_STREAM), c = fresh(1), gone = bound(SOCK_STREAM);
    struct sockaddr_in to = at_loopback(port_of(l)), any = to, name;
    int none = port_of(gone), size = sizeof name;
    closesocket(gone);
    struct call *a = with_event();
    say("connect, no overlapped", answer_of(connect_ex(c, (struct sockaddr *)&to, sizeof to, NULL, 0, NULL, NULL)));
    say("connect, no data but a length", answer_of(connect_ex(c, (struct sockaddr *)&to, sizeof to, NULL, 3, NULL, &a->ov)));
    closesocket(c), c = fresh(1), a = with_event();
    any.sin_addr.s_addr = 0;
    say_end("connect, to 0.0.0.0", c, a, answer_of(connect_ex(c, (struct sockaddr *)&any, sizeof any, NULL, 0, NULL, &a->ov)));
    closesocket(c), c = fresh(1), a = with_event();
    say_end("connect, nobody there", c, a, connects(c, none, a, NULL));
    a = with_event();
    say_end("connect, again", c, a, connects(c, port_of(l), a, NULL));
    say("connected, getpeername", answer_of(!getpeername(c, (struct sockaddr *)&name, &size)));
    say("connected, shutdown", answer_of(!shutdown(c, SD_SEND)));
    say("connected, context", answer_of(!setsockopt(c, SOL_SOCKET, SO_UPDATE_CONNECT_CONTEXT, NULL, 0)));
    say("connected, connect again", connects(c, port_of(l), with_event(), NULL));
    closesocket(c);
    c = fresh(0), a = with_event();
    say("connect, not bound", connects(c, port_of(l), a, NULL));
    closesocket(c);
    SOCKET u = bound(SOCK_DGRAM);
    say("connect, a datagram socket", connects(u, port_of(l), with_event(), NULL));
    say("connect, a listening socket", connects(l, port_of(l), with_event(), NULL));
    closesocket(u), closesocket(l);
}

/// A connection made by ConnectEx, both contexts set.
static void joined(SOCKET l, SOCKET *c, SOCKET *s) {
    DWORD n;
    struct call *a = with_event();
    *c = fresh(1);
    if (started(connects(*c, port_of(l), a, NULL))) finish(*c, a, &n);
    setsockopt(*c, SOL_SOCKET, SO_UPDATE_CONNECT_CONTEXT, NULL, 0);
    *s = accept(l, NULL, NULL);
    patient(*c), patient(*s);
}

static int disconnects(SOCKET s, struct call *a, DWORD flags) { return answer_of(disconnect_ex(s, &a->ov, flags, 0)); }

static void disconnecting(void) {
    SOCKET l = bound(SOCK_STREAM), c, s;
    char b[16];
    // What DisconnectEx waits for: the peer's end, and its data.
    for (int reuse = 0; reuse < 2; reuse++) {
        printf("disconnect, flags %d\n", reuse * 2);
        joined(l, &c, &s);
        struct call *a = with_event(), *again = with_event();
        int e = disconnects(c, a, reuse ? TF_REUSE_SOCKET : 0);
        say(" ended while the peer is open", !WaitForSingleObject(a->ov.hEvent, 300));
        say(" peer's recv", recv(s, b, 16, 0));
        say(" once more", disconnects(c, again, 0));
        send(s, "last", 4, 0);
        closesocket(s);
        say(" ended while data is left", !WaitForSingleObject(a->ov.hEvent, 300));
        say(" recv", answer_of(recv(c, b, 16, 0) >= 0));
        say(" ended after the data", !WaitForSingleObject(a->ov.hEvent, 3000));
        say_end(" end", c, a, e);
        say(" and then to reuse it", disconnects(c, a = with_event(), TF_REUSE_SOCKET));
        WaitForSingleObject(a->ov.hEvent, 3000);
        struct sockaddr_in name;
        int size = sizeof name;
        say(" getsockname", answer_of(!getsockname(c, (struct sockaddr *)&name, &size)));
        a = with_event();
        say_end(" connect again", c, a, connects(c, port_of(l), a, NULL));
        say(" accept with it", accepts(l, c, with_event(), 0));
        closesocket(c);
        u_long on = 1;
        ioctlsocket(l, FIONBIO, &on);
        while ((s = accept(l, NULL, NULL)) != INVALID_SOCKET) closesocket(s);
        on = 0;
        ioctlsocket(l, FIONBIO, &on);
    }
    // With a receive that waits.
    joined(l, &c, &s);
    struct call *r = with_event(), *a = with_event();
    int f = receive(c, r), e = disconnects(c, a, TF_REUSE_SOCKET);
    closesocket(s);
    say_end("disconnect, the receive that waits", c, r, f);
    say_end("disconnect, beside a receive", c, a, e);
    closesocket(c), closesocket(l);
}

static void transmitting(void) {
    WCHAR dir[MAX_PATH], path[MAX_PATH];
    GetTempPathW(MAX_PATH, dir);
    GetTempFileNameW(dir, L"tf", 0, path);
    HANDLE f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    DWORD n;
    char b[64];
    WriteFile(f, "0123456789", 10, &n, NULL);
    SetFilePointer(f, 2, NULL, FILE_BEGIN);
    SOCKET c, s, u = bound(SOCK_DGRAM);
    pair(&c, &s);
    say("file, 3 bytes from 2, no overlapped", answer_of(transmit_file(c, f, 3, 0, NULL, NULL, 0)));
    say("file, the position after it", SetFilePointer(f, 0, NULL, FILE_CURRENT));
    recv(s, b, 3, MSG_WAITALL);
    struct call *a = with_event();
    a->ov.Offset = 8;
    say_end("file, more than there is", c, a, answer_of(transmit_file(c, f, 20, 0, &a->ov, NULL, 0)));
    a = with_event(), a->ov.Offset = 20;
    say_end("file, from behind its end", c, a, answer_of(transmit_file(c, f, 1, 0, &a->ov, NULL, 0)));
    a = with_event();
    say_end("file, no file and no buffers", c, a, answer_of(transmit_file(c, NULL, 0, 0, &a->ov, NULL, 0)));
    a = with_event();
    say_end("file, a count past the most", c, a, answer_of(transmit_file(c, f, 0x7FFFFFFF, 0, &a->ov, NULL, 0)));
    a = with_event();
    say_end("file, an unknown flag", c, a, answer_of(transmit_file(c, f, 1, 0, &a->ov, NULL, 0x100)));
    a = with_event();
    say_end("file, a datagram socket", u, a, answer_of(transmit_file(u, f, 1, 0, &a->ov, NULL, 0)));
    a = with_event();
    say_end("file, reuse without disconnect", c, a, answer_of(transmit_file(c, f, 1, 0, &a->ov, NULL, TF_REUSE_SOCKET)));
    closesocket(c), closesocket(s), closesocket(u);
    CloseHandle(f);
}

/// What a port gets of each way for a call to end.
static void ports(void) {
    SOCKET c, s;
    pair(&c, &s);
    HANDLE port = port_for(s, NULL);
    struct call *r = without();
    receive(s, r);
    CancelIoEx((HANDLE)s, &r->ov);
    say_packet("port, a cancelled receive", port, 1000, r);
    r = without();
    receive(s, r);
    closesocket(s);
    say_packet("port, a receive whose socket closes", port, 1000, r);
    closesocket(c);
    pair(&c, &s), port_for(s, port);
    r = without();
    receive(s, r);
    struct linger hard = {1, 0};
    setsockopt(c, SOL_SOCKET, SO_LINGER, (char *)&hard, sizeof hard);
    closesocket(c);
    say_packet("port, a receive whose peer resets", port, 1000, r);
    r = without();
    say("port, a receive after that", receive(s, r));
    say_packet("port, its packet", port, 300, r);
    closesocket(s);
    // A call that fails at once has none.
    s = fresh(1), port_for(s, port);
    r = without();
    say("port, a receive without a connection", receive(s, r));
    say_packet("port, its packet", port, 300, r);
    SOCKET gone = bound(SOCK_STREAM);
    int none = port_of(gone);
    closesocket(gone);
    r = without();
    say("port, a connect to nobody", connects(s, none, r, NULL));
    say_packet("port, its packet", port, 5000, r);
    closesocket(s);

    // ReadFile and WriteFile, the socket as an object to wait for, and a thread's end.
    pair(&c, &s), port_for(s, port);
    DWORD n = 0;
    r = without();
    say("port, WriteFile", WriteFile((HANDLE)s, "hi", 2, &n, &r->ov) ? 0 : (long)GetLastError());
    say_packet("port, its packet", port, 1000, r);
    r = without();
    say("port, ReadFile", ReadFile((HANDLE)s, r->buf, 4, &n, &r->ov) ? 0 : (long)GetLastError());
    send(c, "yo", 2, 0);
    say_packet("port, its packet", port, 1000, r);
    say("port, a wait for the socket", WaitForSingleObject((HANDLE)s, 0));
    closesocket(c), closesocket(s);

    SOCKET a = bound(SOCK_DGRAM), b = bound(SOCK_STREAM);
    char text[16];
    WSABUF in = {sizeof text, text};
    WSAMSG m = {NULL, 0, &in, 1, {0, NULL}, 0};
    say("WSARecvMsg, a stream socket", answer_of(!recv_msg(b, &m, &n, NULL, NULL)));
    closesocket(a), closesocket(b);
}

static SOCKET left_socket;
static struct call *left_call;

static DWORD WINAPI leaves(void *p) {
    (void)p;
    return receive(left_socket, left_call);
}

static void threads(void) {
    for (int ported = 0; ported < 2; ported++) {
        SOCKET c;
        pair(&c, &left_socket);
        HANDLE port = ported ? port_for(left_socket, NULL) : NULL;
        left_call = ported ? without() : with_event();
        HANDLE t = CreateThread(NULL, 0, leaves, NULL, 0, NULL);
        WaitForSingleObject(t, INFINITE);
        Sleep(100);
        printf("thread ended, %s: ended with it %d\n", ported ? "port" : "event", HasOverlappedIoCompleted(&left_call->ov));
        send(c, "x", 1, 0);
        if (ported) say_packet("thread ended, its packet", port, 1000, left_call);
        else printf("thread ended, its status: %08lx\n", (DWORD)(Sleep(100), left_call->ov.Internal));
        closesocket(c), closesocket(left_socket);
    }
}

int main(void) {
    WSADATA d;
    setvbuf(stdout, NULL, _IONBF, 0);
    WSAStartup(MAKEWORD(2, 2), &d);
    lookups();
    accepting();
    connecting();
    disconnecting();
    transmitting();
    ports();
    threads();
    WSACleanup();
    printf("m11_socket_ports_probe: done\n");
    return 0;
}
