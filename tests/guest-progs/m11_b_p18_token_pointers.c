// level: crt
// link: advapi32 ntdll
//
// M11, D1327 (corrects D1300 and D1301), self-checking (D49, oracle = no): bad
// pointers to the token functions. A NULL PRIVILEGE_SET is ERROR_NOACCESS and
// leaves the length alone, whatever the length and the access are (known only
// from Wine: Learn names no error). An unreadable value or output is
// ERROR_NOACCESS and leaves no handle (inferred: the NT call stores the
// handle). A list that cannot be read raises an access violation (inferred).
#include "m11_b_p08.h"
#include <setjmp.h>

ULONG WINAPI RtlNtStatusToDosError(LONG status);

static jmp_buf back;

static LONG CALLBACK on_fault(EXCEPTION_POINTERS *p) {
    if (p->ExceptionRecord->ExceptionCode != EXCEPTION_ACCESS_VIOLATION) return EXCEPTION_CONTINUE_SEARCH;
    longjmp(back, 1);
}

static DWORD handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return n;
}

/// `call` fails with `want`, 0 for an access violation, and makes no handle.
#define BAD(name, call, want)                                                                                          \
    do {                                                                                                               \
        volatile DWORD before = handles(), got = 0;                                                                    \
        SetLastError(0xDEAD);                                                                                          \
        if (!setjmp(back)) got = (call) ? 0xFFFFFFFF : GetLastError();                                                 \
        if (got != (want)) printf("%s: error %lu, not %lu\n", name, got, (DWORD)(want));                               \
        check(name, got == (want) && handles() == before);                                                             \
    } while (0)

static void outputs(HANDLE own, void *bad) {
    HANDLE made = NULL;
    BAD("duplicate", DuplicateToken(own, SecurityImpersonation, bad), ERROR_NOACCESS);
    BAD("duplicate-ex", DuplicateTokenEx(own, 0, NULL, SecurityImpersonation, TokenPrimary, bad), ERROR_NOACCESS);
    BAD("restricted", CreateRestrictedToken(own, DISABLE_MAX_PRIVILEGE, 0, NULL, 0, NULL, 0, NULL, bad),
        ERROR_NOACCESS);
    // A list with a count that cannot be read.
    BAD("sids", CreateRestrictedToken(own, 0, 1, bad, 0, NULL, 0, NULL, &made), 0);
    BAD("privileges", CreateRestrictedToken(own, 0, 0, NULL, 1, bad, 0, NULL, &made), 0);
    BAD("restricting", CreateRestrictedToken(own, 0, 0, NULL, 0, NULL, 1, bad, &made), 0);
    check("not-made", made == NULL);
    BAD("set-owner", SetTokenInformation(own, TokenOwner, bad, sizeof(TOKEN_OWNER)), ERROR_NOACCESS);
    BAD("set-group", SetTokenInformation(own, TokenPrimaryGroup, bad, sizeof(TOKEN_PRIMARY_GROUP)), ERROR_NOACCESS);
    BAD("set-dacl", SetTokenInformation(own, TokenDefaultDacl, bad, sizeof(TOKEN_DEFAULT_DACL)), ERROR_NOACCESS);
    BAD("set-label", SetTokenInformation(own, TokenIntegrityLevel, bad, sizeof(TOKEN_MANDATORY_LABEL)),
        ERROR_NOACCESS);
    BAD("set-short", SetTokenInformation(own, TokenOwner, bad, 2), ERROR_BAD_LENGTH);
}

static void no_privilege_set(HANDLE own) {
    static OBJECT_TYPE_LIST type;
    static GUID guid;
    HANDLE client = NULL;
    PSECURITY_DESCRIPTOR sd = NULL;
    GENERIC_MAPPING map = {1, 2, 4, 7};
    type.ObjectType = &guid;
    check("client", DuplicateToken(own, SecurityImpersonation, &client) &&
                        ConvertStringSecurityDescriptorToSecurityDescriptorA("O:BAG:BAD:(A;;1;;;WD)", 1, &sd, NULL));
    for (int i = 0; i < 4; i++) {
        DWORD length = i == 0 ? sizeof(PRIVILEGE_SET) : i == 1 ? 4 : 0, before = length, granted = 9, status = 9;
        DWORD want = i == 3 ? GENERIC_READ : 1;
        BAD("check", AccessCheck(sd, client, want, &map, NULL, &length, &granted, (BOOL *)&status), ERROR_NOACCESS);
        BAD("check-type",
            AccessCheckByType(sd, NULL, client, want, &type, 1, &map, NULL, &length, &granted, (BOOL *)&status),
            ERROR_NOACCESS);
        BAD("check-list",
            AccessCheckByTypeResultList(sd, NULL, client, want, &type, 1, &map, NULL, &length, &granted, &status),
            ERROR_NOACCESS);
        check("check-untouched", length == before && granted == 9 && status == 9);
    }
    LocalFree(sd);
    CloseHandle(client);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    HANDLE own = NULL;
    check("open", OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &own));
    AddVectoredExceptionHandler(1, on_fault);
    outputs(own, NULL);
    outputs(own, (void *)0x10);
    no_privilege_set(own);
    // STATUS_NO_SUCH_LOGON_SESSION, a standard user's TokenLinkedToken.
    check("linked-error", RtlNtStatusToDosError(0xC000005F) == ERROR_NO_SUCH_LOGON_SESSION);
    TOKEN_LINKED_TOKEN linked = {NULL};
    TOKEN_ELEVATION_TYPE type = 0;
    DWORD n = 0;
    check("elevation", GetTokenInformation(own, TokenElevationType, &type, sizeof type, &n));
    if (type == TokenElevationTypeDefault)
        BAD("linked", GetTokenInformation(own, TokenLinkedToken, &linked, sizeof linked, &n),
            ERROR_NO_SUCH_LOGON_SESSION);
    check("close", CloseHandle(own));
    return finish();
}
