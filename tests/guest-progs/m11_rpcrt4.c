// level: crt
//
// M11 (D808): rpcrt4's UuidCreate and iphlpapi's GetAdaptersInfo, which
// God of War (2018) imports. The DLLs are loaded at run time, so a System32
// without them is a FAIL line.
//
//   check U-load      rpcrt4.dll loads and exports UuidCreate
//   check U-create    RPC_S_OK; version 4 and the RFC 4122 variant; two
//                     calls differ
//   check A-null      GetAdaptersInfo with a NULL size pointer is
//                     ERROR_INVALID_PARAMETER
//   observe adapters  GetAdaptersInfo(NULL, &size)'s status: on Windows
//                     ERROR_BUFFER_OVERFLOW with adapters, ERROR_NO_DATA
//                     without; minwine answers ERROR_NO_DATA (limit
//                     iphlpapi-adapters)
//
// "observe" lines print relations only (the UUIDs are random).
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef long(WINAPI *Create)(GUID *);
typedef ULONG(WINAPI *Adapters)(void *, ULONG *);

static int failures;

static void check(int ok, const char *what) {
    printf("observe %s %s\n", what, ok ? "yes" : "no");
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

int main(void) {
    HMODULE m = LoadLibraryA("rpcrt4.dll");
    Create create = m ? (Create)(void *)GetProcAddress(m, "UuidCreate") : NULL;
    check(create != NULL, "load");
    if (!create)
        return 1;
    GUID a, b;
    memset(&a, 0, sizeof a);
    memset(&b, 0, sizeof b);
    check(create(&a) == 0, "create.status-ok");
    check(create(&b) == 0, "create.second-status-ok");
    check((a.Data3 >> 12) == 4, "create.version-4");
    check((a.Data4[0] & 0xC0) == 0x80, "create.variant-rfc4122");
    check(memcmp(&a, &b, sizeof a) != 0, "create.distinct");
    HMODULE ip = LoadLibraryA("iphlpapi.dll");
    Adapters adapters = ip ? (Adapters)(void *)GetProcAddress(ip, "GetAdaptersInfo") : NULL;
    check(adapters != NULL, "adapters.load");
    if (adapters) {
        check(adapters(NULL, NULL) == ERROR_INVALID_PARAMETER, "adapters.null-size");
        ULONG size = 0;
        ULONG status = adapters(NULL, &size);
        printf("observe adapters.status %lu size-nonzero %s\n", status, size ? "yes" : "no");
    }
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
