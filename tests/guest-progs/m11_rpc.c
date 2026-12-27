// level: crt
// link: rpcrt4
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M11 (D963 to D967): rpcrt4's local RPC runtime between two processes.
// The program is the server; it starts itself again as the client
// ("client <endpoint>"), which prints its lines on the server's stdout.
// The stubs are hand-written in MIDL's shapes: two interfaces, one NDR 2.0
// (/Oicf: NdrClientCall2, NdrServerCall2) and one NDR64 only (NdrClientCall3,
// NdrServerCallAll; the NDR64 formats are hand-written, not MIDL's output).
// Self-checking against Learn's documentation of each function:
//
//   uuid.*      UuidToStringA/W, UuidFromStringA/W (NULL is the nil UUID,
//               bad text RPC_S_INVALID_STRING_UUID), RpcStringFreeA
//   compose.*   RpcStringBindingComposeA/ParseA, RpcBindingFromStringBindingA
//               errors (no ':' RPC_S_INVALID_STRING_BINDING, unknown
//               protocol sequence RPC_S_INVALID_RPC_PROTSEQ)
//   server.*    RpcServerUseProtseqEpA (a second use of an endpoint is
//               RPC_S_DUPLICATE_ENDPOINT), RpcServerRegisterIf2 (twice is
//               RPC_S_ALREADY_REGISTERED), RpcServerRegisterAuthInfoA,
//               RpcMgmtIsServerListening(NULL) before and after
//               RpcServerListen(DontWait)
//   client.*    binding, authentication, object UUID, listening check;
//               NDR 2.0 calls with base types, a string and a conformant
//               array, a structure with an embedded unique string and an
//               [out] pointer to a pointer; a server exception caught as
//               the client's exception with its code; a procedure number
//               the server lacks (RPC_S_PROCNUM_OUT_OF_RANGE); NDR64 calls
//               with a hyper, a string, an array and the same structure;
//               a binding to an endpoint nobody serves
//   attrs.*     what the manager saw: the object UUID, and
//               RpcServerInqCallAttributesW's V3 fields (level, service,
//               opnum, interface, the client's process id)
//   stop.*      RpcServerListen without DontWait returns after
//               RpcMgmtStopServerListening; RpcServerUnregisterIf
//
// Lines print relations ("yes"), codes Learn names, or values the program
// sent; no pids, endpoints or addresses.
#define WIN32_LEAN_AND_MEAN // no rpc.h: the program declares what it calls
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef long RPC_STATUS;
typedef void *RPC_BINDING_HANDLE;
typedef LONG_PTR CALL_RETURN;

__declspec(dllimport) RPC_STATUS __stdcall UuidToStringA(const GUID *, unsigned char **);
__declspec(dllimport) RPC_STATUS __stdcall UuidToStringW(const GUID *, unsigned short **);
__declspec(dllimport) RPC_STATUS __stdcall UuidFromStringA(unsigned char *, GUID *);
__declspec(dllimport) RPC_STATUS __stdcall UuidFromStringW(unsigned short *, GUID *);
__declspec(dllimport) RPC_STATUS __stdcall RpcStringFreeA(unsigned char **);
__declspec(dllimport) RPC_STATUS __stdcall RpcStringFreeW(unsigned short **);
__declspec(dllimport) RPC_STATUS __stdcall RpcStringBindingComposeA(unsigned char *, unsigned char *,
                                                                    unsigned char *, unsigned char *,
                                                                    unsigned char *, unsigned char **);
__declspec(dllimport) RPC_STATUS __stdcall RpcStringBindingParseA(unsigned char *, unsigned char **,
                                                                  unsigned char **, unsigned char **,
                                                                  unsigned char **, unsigned char **);
__declspec(dllimport) RPC_STATUS __stdcall RpcBindingFromStringBindingA(unsigned char *, RPC_BINDING_HANDLE *);
__declspec(dllimport) RPC_STATUS __stdcall RpcBindingFree(RPC_BINDING_HANDLE *);
__declspec(dllimport) RPC_STATUS __stdcall RpcBindingSetObject(RPC_BINDING_HANDLE, GUID *);
__declspec(dllimport) RPC_STATUS __stdcall RpcBindingInqObject(RPC_BINDING_HANDLE, GUID *);
__declspec(dllimport) RPC_STATUS __stdcall RpcBindingSetAuthInfoExA(RPC_BINDING_HANDLE, unsigned char *,
                                                                    unsigned long, unsigned long, void *,
                                                                    unsigned long, void *);
__declspec(dllimport) RPC_STATUS __stdcall RpcMgmtIsServerListening(RPC_BINDING_HANDLE);
__declspec(dllimport) RPC_STATUS __stdcall RpcMgmtStopServerListening(RPC_BINDING_HANDLE);
__declspec(dllimport) RPC_STATUS __stdcall RpcMgmtWaitServerListen(void);
__declspec(dllimport) RPC_STATUS __stdcall RpcServerUseProtseqEpA(unsigned char *, unsigned, unsigned char *, void *);
__declspec(dllimport) RPC_STATUS __stdcall RpcServerRegisterIf2(void *, GUID *, void *, unsigned, unsigned,
                                                                unsigned, void *);
__declspec(dllimport) RPC_STATUS __stdcall RpcServerUnregisterIf(void *, GUID *, unsigned);
__declspec(dllimport) RPC_STATUS __stdcall RpcServerRegisterAuthInfoA(unsigned char *, unsigned long, void *,
                                                                      void *);
__declspec(dllimport) RPC_STATUS __stdcall RpcServerListen(unsigned, unsigned, unsigned);
__declspec(dllimport) RPC_STATUS __stdcall RpcServerInqCallAttributesW(RPC_BINDING_HANDLE, void *);
__declspec(dllimport) CALL_RETURN NdrClientCall2(const void *, const unsigned char *, ...);
__declspec(dllimport) CALL_RETURN NdrClientCall3(const void *, unsigned long, void *, ...);
__declspec(dllimport) void __stdcall NdrServerCall2(void *);
__declspec(dllimport) void __stdcall NdrServerCallAll(void *);

static int failures;

static void check(const char *what, int ok) {
    printf("%s %s\n", what, ok ? "yes" : "no");
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

static void code(const char *what, long got, long want) {
    printf("%s %ld\n", what, got);
    if (got != want) {
        printf("FAIL %s (want %ld)\n", what, want);
        failures++;
    }
}

// ---------------------------------------------------------------- MIDL's structures (x64)

typedef struct {
    GUID uuid;
    unsigned short major, minor;
} SYNTAX;

typedef struct {
    unsigned count;
    void **table;
    LONG_PTR reserved;
} DISPATCH;

typedef struct {
    unsigned length;
    SYNTAX id;
    SYNTAX transfer;
    DISPATCH *dispatch;
    unsigned endpoint_count;
    void *endpoints;
    ULONG_PTR reserved;
    const void *interpreter;
    unsigned flags;
} IFACE;

typedef struct {
    const void *iface;
    void *(__stdcall *alloc)(size_t);
    void(__stdcall *free)(void *);
    void *implicit_handle;
    const void *rundown, *generic, *expr_eval, *xmit;
    const unsigned char *types;
    int check_bounds;
    unsigned long version;
    const void *malloc_free;
    long midl_version;
    const void *comm_fault, *user_marshal, *notify;
    ULONG_PTR flags;
    const void *cs, *proxy_server_info, *expr_info;
} STUB_DESC;

typedef struct {
    SYNTAX transfer;
    DISPATCH *dispatch;
    const unsigned char *proc_string;
    const void *offsets;
    const unsigned char *type_string;
    const void *user_marshal, *method_props;
    ULONG_PTR reserved;
} SYNTAX_INFO;

typedef struct {
    const STUB_DESC *desc;
    void **managers;
    const unsigned char *proc_string;
    const unsigned short *offsets;
    const void *thunks;
    const SYNTAX *transfer;
    ULONG_PTR count;
    const SYNTAX_INFO *syntax_info;
} SERVER_INFO;

typedef struct {
    const STUB_DESC *desc;
    const unsigned char *proc_string;
    const unsigned short *offsets;
    const SYNTAX *transfer;
    ULONG_PTR count;
    const SYNTAX_INFO *syntax_info;
} PROXY_INFO;

typedef struct {
    unsigned version;
    unsigned long flags;
    unsigned long server_name_len;
    unsigned short *server_name;
    unsigned long client_name_len;
    unsigned short *client_name;
    unsigned long level, service;
    BOOL null_session, kernel_mode;
    unsigned long protseq, is_local;
    HANDLE client_pid;
    unsigned long call_status;
    int call_type;
    void *local_address;
    unsigned short opnum;
    GUID iface;
    unsigned long client_id_len;
    unsigned char *client_id;
} CALL_ATTRIBUTES_V3;

static const SYNTAX NDR20 = {{0x8a885d04, 0x1ceb, 0x11c9, {0x9f, 0xe8, 0x08, 0x00, 0x2b, 0x10, 0x48, 0x60}}, 2, 0};
static const SYNTAX NDR64 = {{0x71710533, 0xbeba, 0x4937, {0x83, 0x19, 0xb5, 0xdb, 0xef, 0x9c, 0xcc, 0x36}}, 1, 0};
static const GUID CALC20 = {0x3f6c1e2a, 0x5b7d, 0x4c11, {0x9a, 0x01, 0x6e, 0x2b, 0x4d, 0x10, 0x20, 0x30}};
static const GUID CALC64 = {0x3f6c1e2b, 0x5b7d, 0x4c11, {0x9a, 0x01, 0x6e, 0x2b, 0x4d, 0x10, 0x20, 0x30}};
static GUID OBJECT = {0x01234567, 0x89ab, 0xcdef, {0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef}};

static void *__stdcall midl_alloc(size_t n) {
    return malloc(n);
}

static void __stdcall midl_free(void *p) {
    free(p);
}

// ---------------------------------------------------------------- NDR 2.0 formats

// `client` and `server`: the bytes that the parameters of known size take in the
// request and in the reply, as MIDL counts them; `flags` 1 and 2: the server,
// the client has others to add, 4 a result. A run on Windows with 0 for all of
// them failed every call with RPC_X_BAD_STUB_DATA (native run 52106714478,
// D1417); no run with these was made.
#define PROC(num, stack, client, server, flags, nparams)                                                     \
    0x00, 0x48, 0, 0, 0, 0, (num), 0, (stack), 0, 0x32, 0x00, 0x00, 0x00, (client), 0, (server), 0,            \
        0x40 | (flags), (nparams), 0x0a, 0x01, 0, 0, 0, 0, 0, 0, 0, 0
#define PARAM(attrs, offset, type) (attrs) & 0xff, (attrs) >> 8, (offset), 0, (type) & 0xff, (type) >> 8

// Procedures: 0 Add, 1 Text, 2 Rec, 3 Boom, 4 Who; 9 is not the server's.
static const unsigned char PROCS20[] = {
    // 0 (offset 0): long Add(h, [in] long a, [in] long b, [out] long *sum)
    PROC(0, 40, 16, 36, 4, 4), PARAM(0x48, 8, 0x08), PARAM(0x48, 16, 0x08), PARAM(0x150, 24, 0x08), PARAM(0x70, 32, 0x08),
    // 1 (54): long Text(h, [in, string] char *s, [in] long n, [in, size_is(n)] short *a, [out] long *total)
    PROC(1, 48, 8, 36, 6, 5), PARAM(0x10b, 8, 0), PARAM(0x48, 16, 0x08), PARAM(0x10b, 24, 2), PARAM(0x150, 32, 0x08),
    PARAM(0x70, 40, 0x08),
    // 2 (114): long Rec(h, [in] S *in, [out] S **out)
    PROC(2, 32, 0, 8, 7, 3), PARAM(0x10b, 8, 16), PARAM(0x2013, 16, 34), PARAM(0x70, 24, 0x08),
    // 3 (162): void Boom(h)
    PROC(3, 8, 0, 0, 0, 0),
    // 4 (192): long Who(h, [out] long *level, [out] long *same_object)
    PROC(4, 32, 0, 64, 4, 3), PARAM(0x150, 8, 0x08), PARAM(0x150, 16, 0x08), PARAM(0x70, 24, 0x08),
    // 9 (240): void Missing(h)
    PROC(9, 8, 0, 0, 0, 0),
};
static const unsigned short OFFSETS20[] = {0, 54, 114, 162, 192};
#define AT20(i) (PROCS20 + (i))

// struct S { long id; [unique, string] char *name; short tag; }
static const unsigned char TYPES20[] = {
    0x22, 0x5c,                                           // 0: [string] char *
    0x1b, 0x01, 0x02, 0x00, 0x28, 0x00, 0x10, 0x00, 0x00, // 2: short [size_is(arg at 16)]
    0x00, 0x06, 0x5b, 0, 0,                               //
    0x1a, 0x07, 0x18, 0x00, 0x00, 0x00, 0x08, 0x00,       // 16: S, pointer layout at 22 + 8
    0x08, 0x40, 0x36, 0x06, 0x42, 0x5b,                   //     long, pad 4, pointer, short, pad 6
    0x12, 0x08, 0x22, 0x5c,                               // 30: unique string
    0x11, 0x14, 0x02, 0x00,                               // 34: [ref] -> 38
    0x12, 0x00, 0xe8, 0xff,                               // 38: [unique] -> 16 (40 - 24)
    0, 0,
};

typedef struct {
    long id;
    char *name;
    short tag;
} S;

// ---------------------------------------------------------------- NDR64 formats

typedef struct {
    unsigned char code, flags;
    unsigned short reserved;
    unsigned pad;
    const void *pointee;
} PTR64;

typedef struct {
    const void *type;
    unsigned short attrs, reserved;
    unsigned offset;
} PARAM64;

#define PROC64_HEAD(stack, n)                                                                                 \
    unsigned flags, stack_size, client_buf, server_buf;                                                       \
    unsigned short rpc_flags, float_mask, nparams, ext;                                                       \
    unsigned char bind[8];                                                                                    \
    PARAM64 params[n]

static const unsigned char T64_I16 = 0x04, T64_I32 = 0x05, T64_I64 = 0x07;
static const unsigned char T64_STRING[4] = {0x63, 0, 1, 0};
static const struct {
    unsigned flags;
    unsigned char expr[8];
} T64_CORR16 = {0, {0x03, 0x05, 0, 0, 16, 0, 0, 0}};
static const struct {
    unsigned char head[8];
    const void *corr;
    unsigned elem_size, pad;
    const void *elem;
} T64_ARRAY = {{0x41, 0x01, 0, 0, 2, 0, 0, 0}, &T64_CORR16, 2, 0, &T64_I16};
static const PTR64 T64_UP_STRING = {0x21, 0x08, 0, 0, T64_STRING};
static const struct {
    unsigned char head[8];
    const void *reserved[2];
    const void *pointers;
    unsigned char members[6][8];
} T64_S = {{0x35, 0x07, 0x03, 0, 24, 0, 0, 0},
           {0, 0},
           &T64_UP_STRING,
           {{0x05}, {0x90, 0, 4, 0}, {0x14}, {0x04}, {0x90, 0, 6, 0}, {0x93}}};
static const PTR64 T64_UP_S = {0x21, 0, 0, 0, &T64_S};
static const PTR64 T64_RP_UP_S = {0x20, 0x14, 0, 0, &T64_UP_S};

// 0: long Mul(h, [in] hyper a, [in] long b, [out] hyper *r)
static const struct {
    PROC64_HEAD(40, 4);
} MUL64 = {0x01080040, 40, 24, 48, 0, 0, 4, 8, {0x72},
           {{&T64_I64, 0xc8, 0, 8}, {&T64_I32, 0xc8, 0, 16}, {&T64_I64, 0x150, 0, 24}, {&T64_I32, 0xf0, 0, 32}}};
// 1: long Count(h, [in, string] char *s, [in] long n, [in, size_is(n)] short *a, [out] long *total)
static const struct {
    PROC64_HEAD(48, 5);
} COUNT64 = {0x010c0040, // the client has sizes to add
             48,
             8,
             40,
             0,
             0,
             5,
             8,
             {0x72},
             {{T64_STRING, 0x10b, 0, 8},
              {&T64_I32, 0xc8, 0, 16},
              {&T64_ARRAY, 0x10b, 0, 24},
              {&T64_I32, 0x150, 0, 32},
              {&T64_I32, 0xf0, 0, 40}}};
// 2: long Rec(h, [in] S *in, [out] S **out)
static const struct {
    PROC64_HEAD(32, 3);
} REC64 = {0x010e0040, 32, 0, 8, 0, 0, 3, 8, {0x72},
           {{&T64_S, 0x10b, 0, 8}, {&T64_RP_UP_S, 0x2013, 0, 16}, {&T64_I32, 0xf0, 0, 24}}};
static const void *const PROCS64[] = {&MUL64, &COUNT64, &REC64};

// ---------------------------------------------------------------- the server

static long seen_level = -1, seen_service = -1, seen_opnum = -1, seen_iface = 0, seen_object = 0;
static DWORD seen_pid;

static long __stdcall Add(RPC_BINDING_HANDLE h, long a, long b, long *sum) {
    (void)h;
    *sum = a + b;
    return 7;
}

static long __stdcall Text(RPC_BINDING_HANDLE h, char *s, long n, short *a, long *total) {
    (void)h;
    long t = (long)strlen(s);
    for (long i = 0; i < n; i++)
        t += a[i];
    *total = t;
    return n;
}

static long __stdcall Rec(RPC_BINDING_HANDLE h, S *in, S **out) {
    (void)h;
    S *s = midl_alloc(sizeof *s);
    s->id = in->id + 1;
    s->tag = (short)(in->tag - 1);
    size_t n = in->name ? strlen(in->name) : 0;
    s->name = midl_alloc(n + 2);
    memcpy(s->name, in->name ? in->name : "", n);
    s->name[n] = '!';
    s->name[n + 1] = 0;
    *out = s;
    return in->name ? 1 : 0;
}

static void __stdcall Boom(RPC_BINDING_HANDLE h) {
    (void)h;
    RaiseException(1234567, 0, 0, NULL);
}

static long __stdcall Who(RPC_BINDING_HANDLE h, long *level, long *same_object) {
    GUID u;
    *same_object = RpcBindingInqObject(h, &u) == 0 && memcmp(&u, &OBJECT, sizeof u) == 0;
    seen_object = *same_object;
    CALL_ATTRIBUTES_V3 a;
    memset(&a, 0, sizeof a);
    a.version = 3;
    a.flags = 0x10; // RPC_QUERY_CLIENT_PID
    long st = RpcServerInqCallAttributesW(h, &a);
    if (st == 0) {
        seen_level = (long)a.level;
        seen_service = (long)a.service;
        seen_opnum = a.opnum;
        seen_iface = memcmp(&a.iface, &CALC20, sizeof a.iface) == 0;
        seen_pid = (DWORD)(ULONG_PTR)a.client_pid;
        *level = (long)a.level;
    }
    return st;
}

static long __stdcall Mul(RPC_BINDING_HANDLE h, LONGLONG a, long b, LONGLONG *r) {
    (void)h;
    *r = a * b;
    return 64;
}

static void *MANAGERS20[] = {(void *)Add, (void *)Text, (void *)Rec, (void *)Boom, (void *)Who};
static void *MANAGERS64[] = {(void *)Mul, (void *)Text, (void *)Rec};
static void *SERVE20[] = {(void *)NdrServerCall2, (void *)NdrServerCall2, (void *)NdrServerCall2,
                          (void *)NdrServerCall2, (void *)NdrServerCall2};
static void *SERVE64[] = {(void *)NdrServerCallAll, (void *)NdrServerCallAll, (void *)NdrServerCallAll};
static DISPATCH DISPATCH20 = {5, SERVE20, 0};
static DISPATCH DISPATCH64 = {3, SERVE64, 0};

static IFACE server20, server64, client20, client64;
static STUB_DESC sdesc20, sdesc64, cdesc20, cdesc64;
static SERVER_INFO sinfo20, sinfo64;
static SYNTAX_INFO ssyntax64, csyntax64;
static PROXY_INFO pinfo64;
static RPC_BINDING_HANDLE implicit;

static void setup(void) {
    server20 = (IFACE){sizeof(IFACE), {CALC20, 1, 0}, NDR20, &DISPATCH20, 0, 0, 0, &sinfo20, 0};
    sdesc20 = (STUB_DESC){.iface = &server20, .alloc = midl_alloc, .free = midl_free, .types = TYPES20,
                          .version = 0x50002, .midl_version = 0x8010274};
    sinfo20 = (SERVER_INFO){&sdesc20, MANAGERS20, PROCS20, OFFSETS20, 0, 0, 0, 0};
    client20 = (IFACE){sizeof(IFACE), {CALC20, 1, 0}, NDR20, 0, 0, 0, 0, 0, 0};
    cdesc20 = (STUB_DESC){.iface = &client20, .alloc = midl_alloc, .free = midl_free, .types = TYPES20,
                          .implicit_handle = &implicit, .version = 0x50002, .midl_version = 0x8010274};

    ssyntax64 = (SYNTAX_INFO){NDR64, &DISPATCH64, 0, PROCS64, 0, 0, 0, 0};
    server64 = (IFACE){sizeof(IFACE), {CALC64, 1, 0}, NDR64, &DISPATCH64, 0, 0, 0, &sinfo64, 0x02000000};
    sdesc64 = (STUB_DESC){.iface = &server64, .alloc = midl_alloc, .free = midl_free,
                          .version = 0x60001, .midl_version = 0x8010274};
    sinfo64 = (SERVER_INFO){&sdesc64, MANAGERS64, 0, 0, 0, &NDR64, 1, &ssyntax64};
    csyntax64 = (SYNTAX_INFO){NDR64, 0, 0, PROCS64, 0, 0, 0, 0};
    client64 = (IFACE){sizeof(IFACE), {CALC64, 1, 0}, NDR64, 0, 0, 0, 0, &pinfo64, 0x02000000};
    cdesc64 = (STUB_DESC){.iface = &client64, .alloc = midl_alloc, .free = midl_free,
                          .version = 0x60001, .midl_version = 0x8010274};
    pinfo64 = (PROXY_INFO){&cdesc64, 0, 0, &NDR64, 1, &csyntax64};
}

// ---------------------------------------------------------------- the client

static long caught;

static int filter(DWORD c) {
    caught = (long)c;
    return EXCEPTION_EXECUTE_HANDLER;
}

static int client(const char *endpoint) {
    unsigned char *text = NULL;
    RPC_BINDING_HANDLE h = NULL;
    code("client.compose", RpcStringBindingComposeA(NULL, (unsigned char *)"ncalrpc", NULL,
                                                    (unsigned char *)endpoint, NULL, &text), 0);
    code("client.from-string", RpcBindingFromStringBindingA(text, &h), 0);
    RpcStringFreeA(&text);
    struct {
        unsigned long version, capabilities, identity, impersonation;
    } qos = {1, 1, 1, 3};
    code("client.auth-unknown-service", RpcBindingSetAuthInfoExA(h, NULL, 6, 123, NULL, 0, &qos), 1747);
    code("client.auth", RpcBindingSetAuthInfoExA(h, NULL, 6, 10, NULL, 1, &qos), 0);
    code("client.set-object", RpcBindingSetObject(h, &OBJECT), 0);
    GUID back;
    RpcBindingInqObject(h, &back);
    check("client.inq-object", memcmp(&back, &OBJECT, sizeof back) == 0);
    code("client.listening", RpcMgmtIsServerListening(h), 0);

    long sum = 0;
    long r = (long)NdrClientCall2(&cdesc20, AT20(0), h, 2L, 40L, &sum);
    printf("ndr20.add returned %ld sum %ld\n", r, sum);
    check("ndr20.add", r == 7 && sum == 42);
    short arr[3] = {1, 2, 3};
    long total = 0;
    r = (long)NdrClientCall2(&cdesc20, AT20(54), h, "hello", 3L, arr, &total);
    printf("ndr20.text returned %ld total %ld\n", r, total);
    check("ndr20.text", r == 3 && total == 11);
    S in = {7, "in", -3}, *out = NULL;
    r = (long)NdrClientCall2(&cdesc20, AT20(114), h, &in, &out);
    check("ndr20.rec", r == 1 && out && out->id == 8 && out->tag == -4 && out->name && !strcmp(out->name, "in!"));
    if (out) {
        free(out->name);
        free(out);
    }
    in.name = NULL;
    out = NULL;
    r = (long)NdrClientCall2(&cdesc20, AT20(114), h, &in, &out);
    check("ndr20.rec-null-name", r == 0 && out && out->name && !strcmp(out->name, "!"));
    caught = 0;
    __try {
        NdrClientCall2(&cdesc20, AT20(162), h);
    } __except (filter(GetExceptionCode())) {
    }
    code("ndr20.server-exception", caught, 1234567);
    long level = 0, same = 0;
    r = (long)NdrClientCall2(&cdesc20, AT20(192), h, &level, &same);
    code("ndr20.who", r, 0);
    printf("ndr20.who level %ld same-object %ld\n", level, same);
    caught = 0;
    __try {
        NdrClientCall2(&cdesc20, AT20(240), h);
    } __except (filter(GetExceptionCode())) {
    }
    code("ndr20.missing-procnum", caught, 1745);

    LONGLONG big = 0;
    r = (long)NdrClientCall3(&pinfo64, 0, NULL, h, 0x100000000LL, 3L, &big);
    printf("ndr64.mul returned %ld high %ld low %ld\n", r, (long)(big >> 32), (long)(big & 0xffffffff));
    check("ndr64.mul", r == 64 && big == 0x300000000LL);
    total = 0;
    r = (long)NdrClientCall3(&pinfo64, 1, NULL, h, "abc", 3L, arr, &total);
    check("ndr64.count", r == 3 && total == 9);
    in.name = "x";
    out = NULL;
    r = (long)NdrClientCall3(&pinfo64, 2, NULL, h, &in, &out);
    check("ndr64.rec", r == 1 && out && out->id == 8 && out->name && !strcmp(out->name, "x!"));
    if (out) {
        free(out->name);
        free(out);
    }
    code("client.free", RpcBindingFree(&h), 0);
    check("client.free-nulls", h == NULL);

    // An endpoint nobody serves.
    char none[200];
    snprintf(none, sizeof none, "ncalrpc:[%s-none]", endpoint);
    code("client.none-from-string", RpcBindingFromStringBindingA((unsigned char *)none, &h), 0);
    check("client.none-not-listening", RpcMgmtIsServerListening(h) != 0);
    caught = 0;
    __try {
        NdrClientCall2(&cdesc20, AT20(0), h, 2L, 40L, &sum);
    } __except (filter(GetExceptionCode())) {
    }
    code("client.none-call", caught, 1722);
    RpcBindingFree(&h);
    printf("client done failures=%d\n", failures);
    fflush(stdout);
    return failures;
}

// ---------------------------------------------------------------- the checks without a peer

static void strings(void) {
    unsigned char *a = NULL;
    unsigned short *w = NULL;
    code("uuid.to-string-a", UuidToStringA(&OBJECT, &a), 0);
    check("uuid.to-string-a-text", a && !strcmp((char *)a, "01234567-89ab-cdef-0123-456789abcdef"));
    GUID g;
    code("uuid.from-string-a", UuidFromStringA((unsigned char *)"01234567-89AB-CDEF-0123-456789ABCDEF", &g), 0);
    check("uuid.from-string-a-same", memcmp(&g, &OBJECT, sizeof g) == 0);
    code("uuid.from-string-bad", UuidFromStringA((unsigned char *)"{01234567-89ab-cdef-0123-456789abcdef}", &g),
         1705);
    code("uuid.from-string-null", UuidFromStringA(NULL, &g), 0);
    static const GUID nil;
    check("uuid.from-string-null-nil", memcmp(&g, &nil, sizeof g) == 0);
    code("uuid.to-string-w", UuidToStringW(&OBJECT, &w), 0);
    code("uuid.from-string-w", UuidFromStringW(w, &g), 0);
    check("uuid.w-round-trip", memcmp(&g, &OBJECT, sizeof g) == 0);
    RpcStringFreeW(&w);
    code("uuid.free", RpcStringFreeA(&a), 0);
    check("uuid.free-nulls", a == NULL);

    unsigned char *s = NULL, *obj = NULL, *seq = NULL, *addr = NULL, *ep = NULL, *opt = NULL;
    code("compose.status", RpcStringBindingComposeA(a = (unsigned char *)"01234567-89ab-cdef-0123-456789abcdef",
                                                    (unsigned char *)"ncalrpc", NULL,
                                                    (unsigned char *)"\\RPC Control\\x", NULL, &s), 0);
    printf("compose.text %s\n", s);
    code("compose.parse", RpcStringBindingParseA(s, &obj, &seq, &addr, &ep, &opt), 0);
    printf("compose.parts [%s] [%s] [%s] [%s] [%s]\n", obj, seq, addr, ep, opt);
    RpcStringFreeA(&s);
    RpcStringFreeA(&obj);
    RpcStringFreeA(&seq);
    RpcStringFreeA(&addr);
    RpcStringFreeA(&ep);
    RpcStringFreeA(&opt);
    RPC_BINDING_HANDLE h = NULL;
    code("compose.no-colon", RpcBindingFromStringBindingA((unsigned char *)"ncalrpc", &h), 1700);
    code("compose.bad-protseq", RpcBindingFromStringBindingA((unsigned char *)"nosuch:[x]", &h), 1704);
}

static DWORD __stdcall listen_blocking(void *p) {
    (void)p;
    return (DWORD)RpcServerListen(1, 20, 0);
}

int main(int argc, char **argv) {
    setup();
    if (argc > 2 && !strcmp(argv[1], "client"))
        return client(argv[2]);
    strings();

    char endpoint[64];
    snprintf(endpoint, sizeof endpoint, "\\RPC Control\\minwine-rpc-test-%lu", GetCurrentProcessId());
    code("server.listen-none", RpcServerListen(1, 20, 1), 1714);
    code("server.use-protseq-bad", RpcServerUseProtseqEpA((unsigned char *)"ncacn_ip_tcp", 10,
                                                          (unsigned char *)"4747", NULL), 1703);
    code("server.use-protseq", RpcServerUseProtseqEpA((unsigned char *)"ncalrpc", 10, (unsigned char *)endpoint, NULL),
         0);
    code("server.use-protseq-again",
         RpcServerUseProtseqEpA((unsigned char *)"ncalrpc", 10, (unsigned char *)endpoint, NULL), 1740);
    code("server.register-20", RpcServerRegisterIf2(&server20, NULL, NULL, 0, 20, (unsigned)-1, NULL), 0);
    code("server.register-20-again", RpcServerRegisterIf2(&server20, NULL, NULL, 0, 20, (unsigned)-1, NULL), 1711);
    code("server.register-64", RpcServerRegisterIf2(&server64, NULL, NULL, 0, 20, (unsigned)-1, NULL), 0);
    code("server.auth", RpcServerRegisterAuthInfoA(NULL, 10, NULL, NULL), 0);
    code("server.auth-unknown", RpcServerRegisterAuthInfoA(NULL, 123, NULL, NULL), 1747);
    code("server.listening-before", RpcMgmtIsServerListening(NULL), 1715);
    code("server.listen", RpcServerListen(1, 20, 1), 0);
    code("server.listen-again", RpcServerListen(1, 20, 1), 1713);
    code("server.listening", RpcMgmtIsServerListening(NULL), 0);
    fflush(stdout);

    char exe[MAX_PATH], cmd[MAX_PATH + 100];
    GetModuleFileNameA(NULL, exe, sizeof exe);
    snprintf(cmd, sizeof cmd, "\"%s\" client \"%s\"", exe, endpoint);
    STARTUPINFOA si;
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(exe, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        printf("FAIL client start %lu\n", GetLastError());
        return 1;
    }
    WaitForSingleObject(pi.hProcess, 60000);
    DWORD exit = 99;
    GetExitCodeProcess(pi.hProcess, &exit);
    code("client.exit", (long)exit, 0);
    if (exit)
        failures++;

    check("attrs.object", seen_object == 1);
    code("attrs.level", seen_level, 6);
    code("attrs.service", seen_service, 10);
    code("attrs.opnum", seen_opnum, 4);
    check("attrs.interface", seen_iface == 1);
    check("attrs.client-pid", seen_pid == pi.dwProcessId);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);

    code("stop.stop", RpcMgmtStopServerListening(NULL), 0);
    code("stop.listening-after", RpcMgmtIsServerListening(NULL), 1715);
    HANDLE t = CreateThread(NULL, 0, listen_blocking, NULL, 0, NULL);
    for (int i = 0; i < 500 && RpcMgmtIsServerListening(NULL) != 0; i++)
        Sleep(10);
    code("stop.blocking-listening", RpcMgmtIsServerListening(NULL), 0);
    code("stop.stop-blocking", RpcMgmtStopServerListening(NULL), 0);
    code("stop.blocking-wait", WaitForSingleObject(t, 10000), 0);
    DWORD tr = 99;
    GetExitCodeThread(t, &tr);
    code("stop.blocking-returned", (long)tr, 0);
    CloseHandle(t);
    code("stop.unregister", RpcServerUnregisterIf(&server20, NULL, 1), 0);
    code("stop.unregister-again", RpcServerUnregisterIf(&server20, NULL, 1), 1717);
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
