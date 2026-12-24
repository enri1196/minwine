// arch: x86
// level: kernel32-only
// link: rpcrt4
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// D1130: what the i686 rpcrt4.dll has: the UUID and string functions, the
// string bindings and binding handles, with the statuses m11_rpc.c checks in
// the 64-bit one. The server runtime and MIDL's interpreted stubs are not
// there: GetProcAddress gives NULL for them.
//
// Self-checking: a FAIL line for each difference, the failure count as the
// exit code.
#include "crt32.h"

#include <rpc.h>

static int failures;

static void code(const char *what, long got, long want) {
    if (got != want) {
        printf("FAIL %s %d want %d\n", what, (int)got, (int)want);
        failures++;
    }
}

static const GUID OBJECT = {0x01234567, 0x89ab, 0xcdef, {0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef}};

static void uuids(void) {
    RPC_CSTR a = NULL;
    RPC_WSTR w = NULL;
    GUID g = {0}, h = {0}, nil = {0};
    code("create", UuidCreate(&g), RPC_S_OK);
    code("create-again", UuidCreate(&h), RPC_S_OK);
    code("create-differs", memcmp(&g, &h, sizeof g) != 0, 1);
    code("create-version", g.Data3 >> 12, 4);
    code("to-string-a", UuidToStringA((GUID *)&OBJECT, &a), RPC_S_OK);
    code("to-string-a-text", strcmp((char *)a, "01234567-89ab-cdef-0123-456789abcdef"), 0);
    code("from-string-a", UuidFromStringA(a, &g), RPC_S_OK);
    code("from-string-a-same", memcmp(&g, &OBJECT, sizeof g), 0);
    code("from-string-bad", UuidFromStringA((RPC_CSTR) "{0}", &g), RPC_S_INVALID_STRING_UUID);
    code("from-string-null", UuidFromStringA(NULL, &g), RPC_S_OK);
    code("from-string-null-nil", memcmp(&g, &nil, sizeof g), 0);
    code("to-string-w", UuidToStringW((GUID *)&OBJECT, &w), RPC_S_OK);
    code("from-string-w", UuidFromStringW(w, &g), RPC_S_OK);
    code("from-string-w-same", memcmp(&g, &OBJECT, sizeof g), 0);
    code("free-a", RpcStringFreeA(&a), RPC_S_OK);
    code("free-w", RpcStringFreeW(&w), RPC_S_OK);
    code("free-nulls", a == NULL && w == NULL, 1);
}

static void bindings(void) {
    RPC_CSTR s = NULL, obj = NULL, seq = NULL, addr = NULL, ep = NULL, opt = NULL;
    // The slot past each pointer stays as it is: 4-byte results.
    struct {
        RPC_BINDING_HANDLE h;
        DWORD guard;
    } b = {NULL, 0x5AA5C33C};
    GUID g;
    code("compose", RpcStringBindingComposeA(NULL, (RPC_CSTR) "ncalrpc", NULL, (RPC_CSTR) "minwine-none", NULL, &s), 0);
    code("compose-text", strcmp((char *)s, "ncalrpc:[minwine-none]"), 0);
    code("parse", RpcStringBindingParseA(s, &obj, &seq, &addr, &ep, &opt), 0);
    code("parse-protseq", strcmp((char *)seq, "ncalrpc"), 0);
    code("parse-endpoint", strcmp((char *)ep, "minwine-none"), 0);
    code("parse-empty", *obj == 0 && *addr == 0 && *opt == 0, 1);
    code("no-colon", RpcBindingFromStringBindingA((RPC_CSTR) "ncalrpc", &b.h), RPC_S_INVALID_STRING_BINDING);
    code("bad-protseq", RpcBindingFromStringBindingA((RPC_CSTR) "nosuch:[x]", &b.h), RPC_S_INVALID_RPC_PROTSEQ);
    code("from-string", RpcBindingFromStringBindingA(s, &b.h), 0);
    code("from-string-handle", b.h != NULL, 1);
    code("from-string-guard", b.guard == 0x5AA5C33C, 1);
    code("set-object", RpcBindingSetObject(b.h, (GUID *)&OBJECT), 0);
    code("inq-object", RpcBindingInqObject(b.h, &g), 0);
    code("inq-object-same", memcmp(&g, &OBJECT, sizeof g), 0);
    code("no-server", RpcMgmtIsServerListening(b.h), RPC_S_NOT_LISTENING);
    code("free", RpcBindingFree(&b.h), 0);
    code("free-null", b.h == NULL, 1);
    code("free-guard", b.guard == 0x5AA5C33C, 1);
    code("free-again", RpcBindingFree(&b.h), RPC_S_INVALID_BINDING);
    RpcStringFreeA(&s), RpcStringFreeA(&obj), RpcStringFreeA(&seq);
    RpcStringFreeA(&addr), RpcStringFreeA(&ep), RpcStringFreeA(&opt);
}

int main(void) {
    uuids();
    bindings();
    HMODULE m = GetModuleHandleA("rpcrt4.dll");
    static const char *const ABSENT[] = {"NdrClientCall2", "NdrServerCall2", "RpcServerListen", "RpcServerRegisterIf2"};
    for (int i = 0; i < 4; i++)
        code(ABSENT[i], GetProcAddress(m, ABSENT[i]) != NULL, 0);
    printf("m11_wow64_rpc: %d failures\n", failures);
    return failures;
}
