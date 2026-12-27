// arch: x86
// level: crt
// link: rpcrt4
// cflags: -Wl,--large-address-aware
//
// D1353, self-checking: binding handles above 2 GB, in a 32-bit program that
// is linked /LARGEADDRESSAWARE. The program reserves the address space below
// 2 GB, so its heap, which rpcrt4.dll's bindings are on, goes above it. Every
// function that takes an RPC_BINDING_HANDLE knows such a handle.
//
// Each check prints "check <id> pass|fail"; the program exits 1 if any failed.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <rpc.h>
#include <stdio.h>
#include <string.h>

static int failures;

static void check(int ok, const char *id) {
    printf("check %s %s\n", id, ok ? "pass" : "fail");
    if (!ok) failures++;
}

static int high(const void *p) {
    return (SIZE_T)p >= 0x80000000u;
}

/// Reserve what is free below 2 GB, then use up the heap's own room there.
static void fill_low_memory(void) {
    MEMORY_BASIC_INFORMATION mi;
    for (SIZE_T at = 0x10000; at < 0x80000000u && VirtualQuery((void *)at, &mi, sizeof mi);) {
        SIZE_T end = (SIZE_T)mi.BaseAddress + mi.RegionSize;
        if (mi.State == MEM_FREE) {
            for (SIZE_T p = (at + 0xFFFF) & ~(SIZE_T)0xFFFF; p + 0x10000 <= end && p < 0x80000000u; p += 0x10000)
                VirtualAlloc((void *)p, 0x10000, MEM_RESERVE, PAGE_NOACCESS);
        }
        at = end;
    }
    // The blocks of a handle's size and near it.
    for (SIZE_T size = 16; size <= 1024; size += 16)
        for (int n = 0, i = 0; n < 200 && i < 1000000; i++) {
            void *p = HeapAlloc(GetProcessHeap(), 0, size);
            if (!p) break;
            n += high(p);
        }
}

int main(void) {
    static GUID object = {0x01234567, 0x89ab, 0xcdef, {1, 2, 3, 4, 5, 6, 7, 8}};
    GUID g = {0};
    RPC_BINDING_HANDLE h = NULL;
    RPC_CSTR text = NULL;
    fill_low_memory();
    check(RpcBindingFromStringBindingA((RPC_CSTR) "ncalrpc:[minwine-rpc-nobody]", &h) == 0, "high.from-string");
    printf("observe above-2-GB binding %d\n", high(h));
    check(RpcBindingSetObject(h, &object) == 0, "high.set-object");
    check(RpcBindingInqObject(h, &g) == 0 && !memcmp(&g, &object, sizeof g), "high.inq-object");
    check(RpcBindingSetAuthInfoA(h, NULL, 6, 10, NULL, 0) == 0, "high.set-auth");
    check(RpcBindingToStringBindingA(h, &text) == 0 && text, "high.to-string");
    printf("observe text %s\n", text ? (char *)text : "none");
    RpcStringFreeA(&text);
    check(RpcMgmtIsServerListening(h) == RPC_S_NOT_LISTENING, "high.listening");
    check(RpcBindingFree(&h) == 0 && !h, "high.free");
    printf("failures %d\n", failures);
    return failures != 0;
}
