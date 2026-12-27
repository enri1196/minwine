// level: crt
// link: ws2_32 user32
//
// M11, D1325: the five lookups of Windows Sockets 1.1 that answer by a window
// message, beside WSAAsyncGetHostByName (D1203): the same entries as the
// calls that wait, whole in the program's buffer. Rules of Learn's pages that
// Wine follows too. No name leaves the computer.
#include "m11_b_p17_async.h"

static void protocols(void) {
    const struct protoent *p = (void *)room;
    check("proto-name", answered(WSAAsyncGetProtoByName(box, DONE, "udp", room, sizeof room)) && !got_error);
    check("proto-entry", same_a(p->p_name, "udp") && p->p_proto == IPPROTO_UDP && inside(p->p_name, room) && inside(p->p_aliases, room));
    memset(room, 0, sizeof room);
    check("proto-number", answered(WSAAsyncGetProtoByNumber(box, DONE, IPPROTO_TCP, room, sizeof room)) && !got_error);
    check("proto-number-entry", same_a(p->p_name, "tcp") && p->p_proto == IPPROTO_TCP);
    const struct protoent *now = getprotobynumber(IPPROTO_TCP);
    int n = 0;
    while (now && now->p_aliases[n] && p->p_aliases[n] && !strcmp(now->p_aliases[n], p->p_aliases[n])) n++;
    check("proto-aliases", now && !now->p_aliases[n] && !p->p_aliases[n]);
    check("proto-unknown", refused(WSAAsyncGetProtoByName(box, DONE, "p17-parcel", room, sizeof room), WSANO_DATA));
    check("proto-unknown-number", refused(WSAAsyncGetProtoByNumber(box, DONE, 251, room, sizeof room), WSANO_DATA));
}

static void services(void) {
    const struct servent *s = (void *)room;
    check("service-name", answered(WSAAsyncGetServByName(box, DONE, "domain", "udp", room, sizeof room)) && !got_error);
    check("service-entry", same_a(s->s_name, "domain") && same_a(s->s_proto, "udp") && ntohs(s->s_port) == 53
        && inside(s->s_name, room) && inside(s->s_proto, room));
    memset(room, 0, sizeof room);
    check("service-any", answered(WSAAsyncGetServByName(box, DONE, "http", NULL, room, sizeof room)) && !got_error
        && same_a(s->s_name, "http") && ntohs(s->s_port) == 80);
    memset(room, 0, sizeof room);
    check("service-port", answered(WSAAsyncGetServByPort(box, DONE, htons(25), "tcp", room, sizeof room)) && !got_error);
    check("service-port-entry", same_a(s->s_name, "smtp") && same_a(s->s_proto, "tcp") && ntohs(s->s_port) == 25);
    check("service-other-proto", refused(WSAAsyncGetServByName(box, DONE, "domain", "p17", room, sizeof room), WSANO_DATA));
    check("service-unknown", refused(WSAAsyncGetServByPort(box, DONE, htons(8017), NULL, room, sizeof room), WSANO_DATA));
}

static void hosts(void) {
    struct in_addr a = { .s_addr = htonl(INADDR_LOOPBACK) };
    const struct hostent *h = (void *)room, *now = gethostbyaddr((char *)&a, sizeof a, AF_INET);
    check("host", answered(WSAAsyncGetHostByAddr(box, DONE, (char *)&a, sizeof a, AF_INET, room, sizeof room)) && !got_error);
    check("host-entry", h->h_addrtype == AF_INET && h->h_length == 4 && !memcmp(h->h_addr_list[0], &a, 4) && !h->h_addr_list[1]);
    check("host-same", now && same_a(h->h_name, now->h_name) && inside(h->h_name, room) && inside(h->h_addr_list[0], room));
}

int main(void) {
    open_box();
    protocols();
    services();
    hosts();
    check("cleanup", !WSACleanup());
    printf("failures: %d\n", fails);
    return fails != 0;
}
