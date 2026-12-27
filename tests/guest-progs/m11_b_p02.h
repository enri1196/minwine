// What P02's programs share (D1273): ntdll's functions looked up by name,
// so that a missing export is a line of the output, and the checks'
// counting. Structures are the SDK's; prototypes are phnt's.
#ifndef M11_B_P02_H
#define M11_B_P02_H
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <winternl.h>

typedef LONG ST;
#define OK 0
#define E_OVERFLOW ((ST)0x80000005)
#define E_INFO_CLASS ((ST)0xC0000003)
#define E_HANDLE_ ((ST)0xC0000008)
#define E_PARAM ((ST)0xC000000D)
#define E_SMALL ((ST)0xC0000023)
#define E_UNKNOWN_REVISION ((ST)0xC0000058)
#define E_REVISION ((ST)0xC0000059)
#define E_NOT_IMPLEMENTED ((ST)0xC0000002)
#define E_NOT_SUPPORTED ((ST)0xC00000BB)
#define E_OWNER ((ST)0xC000005A)
#define E_PRIMARY_GROUP ((ST)0xC000005B)
#define E_NO_IMPERSONATION ((ST)0xC000005C)
#define E_NO_PRIVILEGE ((ST)0xC0000060)
#define E_NOT_HELD ((ST)0xC0000061)
#define E_ACL ((ST)0xC0000077)
#define E_SID ((ST)0xC0000078)
#define E_SD ((ST)0xC0000079)
#define E_NO_TOKEN ((ST)0xC000007C)
#define E_SPACE ((ST)0xC0000099)
#define E_SD_FORMAT ((ST)0xC00000E7)

static int fails;

static __attribute__((unused)) void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

/// A rule Microsoft does not document: what this system answers, for a
/// native run to compare.
static __attribute__((unused)) void observe(const char *what, unsigned long long value) {
    printf("observe %s: 0x%llx\n", what, value);
}

static FARPROC proc_of(const char *name) {
    FARPROC p = GetProcAddress(GetModuleHandleA("ntdll.dll"), name);
    if (!p) {
        printf("export %s: FAIL\n", name);
        fflush(stdout);
        ExitProcess(2);
    }
    return p;
}

#define FN(ret, name, ...)                                                                                             \
    typedef ret(NTAPI *name##_t)(__VA_ARGS__);                                                                         \
    name##_t name = (name##_t)(void *)proc_of(#name)

/// One call of an ntdll function by its name.
#define NT(ret, name, ...) ((ret(NTAPI *)(__VA_ARGS__))(void *)proc_of(#name))

// advapi32's readers, over ntdll's.
static __attribute__((unused)) BOOL valid_acl(ACL *a) { return NT(BOOLEAN, RtlValidAcl, ACL *)(a); }
static __attribute__((unused)) BOOL get_ace(ACL *a, ULONG i, void **ace) {
    return NT(ST, RtlGetAce, ACL *, ULONG, void **)(a, i, ace) == OK;
}
static __attribute__((unused)) BOOL valid_sd(void *sd) { return NT(BOOLEAN, RtlValidSecurityDescriptor, void *)(sd); }
static __attribute__((unused)) ULONG sd_length(void *sd) { return NT(ULONG, RtlLengthSecurityDescriptor, void *)(sd); }

/// S-1-`authority`-..., with up to 5 sub-authorities.
typedef struct {
    BYTE revision, count, authority[6];
    DWORD sub[6];
} AnySid;

static __attribute__((unused)) AnySid sid_of(BYTE authority, BYTE count, DWORD a, DWORD b, DWORD c) {
    AnySid s = {1, count, {0, 0, 0, 0, 0, authority}, {a, b, c}};
    return s;
}
#endif
