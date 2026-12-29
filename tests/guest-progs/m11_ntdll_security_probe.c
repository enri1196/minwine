// level: crt
// link: ntdll, advapi32
// cflags: -fms-extensions
//
// M11, D1429: what ntdll of Windows answers for SIDs, ACLs and security descriptors
// that it cannot read to their end, and what a call has done when the place for its
// answer is bad. Prints answers, no addresses and no names of the machine.
#include "m11_ntdll_parts.h"

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;
typedef struct { BYTE revision, count, authority[6]; DWORD sub[15]; } BIGSID;
typedef struct { ULONG Count; LUID_AND_ATTRIBUTES One; } PRIVILEGE1;

#define CALL(ret, name, ...) ((ret(NTAPI *)(__VA_ARGS__))nt(#name))

/// What a call answers, or raises.
#define SEE(what, call)                                                         \
    do {                                                                        \
        volatile ULONG r_ = 0;                                                  \
        GUARD(r_ = (ULONG)(call));                                              \
        if (raised) printf("observe %s: raises %#lx", what, raised);            \
        else printf("observe %s: %#lx", what, r_);                              \
        fflush(stdout);                                                         \
    } while (0)
#define ALONE(what, call) do { SEE(what, call); printf("\n"); } while (0)

/// The last `n` bytes before a page that nobody may read, zeroed.
static BYTE *at_end(size_t n) {
    BYTE *p = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(p + 4096, 4096, PAGE_NOACCESS, &old);
    return p + 4096 - n;
}

/// A SID S-1-5-1-2-3... of which `n` bytes can be read.
static void *sid_of(int count, size_t n) {
    BIGSID s = {1, count, {0, 0, 0, 0, 0, 5}};
    for (int i = 0; i < 15; i++) s.sub[i] = i + 1;
    return memcpy(at_end(n), &s, n);
}

/// An ACL of one entry for a SID with one sub-authority, `n` bytes of it readable.
static ACL *acl_of(size_t n, WORD size, WORD count) {
    struct { ACL acl; ACE_HEADER ace; DWORD mask; BYTE sid[12]; } a = {{2, 0, size, count, 0}, {0, 0, 20}, 1, {1, 1, 0, 0, 0, 0, 0, 5, 18}};
    return (ACL *)memcpy(at_end(n), &a, n);
}

static void valid(void) {
#define VALID(name, p) (CALL(BYTE, name, const void *)(p) & 0xFF)
    BYTE *none = no_page();
    ALONE("RtlValidSid(NULL)", VALID(RtlValidSid, NULL));
    ALONE("RtlValidSid(no page)", VALID(RtlValidSid, none));
    ALONE("RtlValidSid(whole)", VALID(RtlValidSid, sid_of(2, 16)));
    ALONE("RtlValidSid(1 byte)", VALID(RtlValidSid, sid_of(2, 1)));
    ALONE("RtlValidSid(2 bytes)", VALID(RtlValidSid, sid_of(2, 2)));
    ALONE("RtlValidSid(8 bytes)", VALID(RtlValidSid, sid_of(2, 8)));
    ALONE("RtlValidSid(8 bytes, no sub-authority)", VALID(RtlValidSid, sid_of(0, 8)));
    ALONE("RtlValidSid(all but the last sub-authority)", VALID(RtlValidSid, sid_of(2, 12)));
    ALONE("RtlValidAcl(NULL)", VALID(RtlValidAcl, NULL));
    ALONE("RtlValidAcl(no page)", VALID(RtlValidAcl, none));
    ALONE("RtlValidAcl(whole)", VALID(RtlValidAcl, acl_of(28, 28, 1)));
    ALONE("RtlValidAcl(4 bytes)", VALID(RtlValidAcl, acl_of(4, 28, 1)));
    ALONE("RtlValidAcl(the header)", VALID(RtlValidAcl, acl_of(8, 28, 1)));
    ALONE("RtlValidAcl(the header, no entry)", VALID(RtlValidAcl, acl_of(8, 28, 0)));
    ALONE("RtlValidAcl(the entry, not the rest)", VALID(RtlValidAcl, acl_of(28, 100, 1)));
    ALONE("RtlValidAcl(half of the entry's SID)", VALID(RtlValidAcl, acl_of(24, 28, 1)));
    ALONE("RtlValidSecurityDescriptor(NULL)", VALID(RtlValidSecurityDescriptor, NULL));
    ALONE("RtlValidSecurityDescriptor(no page)", VALID(RtlValidSecurityDescriptor, none));
    SECURITY_DESCRIPTOR sd;
    InitializeSecurityDescriptor(&sd, 1);
    ALONE("RtlValidSecurityDescriptor(empty)", VALID(RtlValidSecurityDescriptor, &sd));
    sd.Owner = none;
    ALONE("RtlValidSecurityDescriptor(owner without a page)", VALID(RtlValidSecurityDescriptor, &sd));
    sd.Owner = NULL, sd.Control = SE_DACL_PRESENT, sd.Dacl = (ACL *)none;
    ALONE("RtlValidSecurityDescriptor(DACL without a page)", VALID(RtlValidSecurityDescriptor, &sd));
    sd.Control = 0;
    ALONE("RtlValidSecurityDescriptor(DACL without a page, not present)", VALID(RtlValidSecurityDescriptor, &sd));
    ALONE("RtlValidRelativeSecurityDescriptor(no page)", CALL(BYTE, RtlValidRelativeSecurityDescriptor, void *, ULONG, ULONG)(none, 20, 0) & 0xFF);
}

static void read_part(void) {
    ULONG n = 77;
    BYTE yes = 77;
    void *at = NULL;
    ALONE("RtlLengthSecurityDescriptor(NULL)", CALL(ULONG, RtlLengthSecurityDescriptor, void *)(NULL));
    ALONE("RtlLengthSid(NULL)", CALL(ULONG, RtlLengthSid, void *)(NULL));
    ALONE("RtlLengthSid(2 bytes)", CALL(ULONG, RtlLengthSid, void *)(sid_of(2, 2)));
    SEE("RtlLengthSidAsUnicodeString(8 bytes)", CALL(LONG, RtlLengthSidAsUnicodeString, void *, ULONG *)(sid_of(2, 8), &n));
    printf(", %lu\n", n);
    ALONE("RtlEqualSid(different counts, 8 bytes)", CALL(BYTE, RtlEqualSid, void *, void *)(sid_of(2, 8), sid_of(3, 8)) & 0xFF);
    ALONE("RtlEqualSid(the same, 8 bytes)", CALL(BYTE, RtlEqualSid, void *, void *)(sid_of(2, 8), sid_of(2, 8)) & 0xFF);
    ALONE("RtlEqualPrefixSid(all but the last)", CALL(BYTE, RtlEqualPrefixSid, void *, void *)(sid_of(2, 12), sid_of(2, 12)) & 0xFF);
    ALONE("RtlGetAce(the header)", CALL(LONG, RtlGetAce, ACL *, ULONG, void **)(acl_of(8, 28, 1), 0, &at));
    ALONE("RtlGetAce(index 1 of 1, the header)", CALL(LONG, RtlGetAce, ACL *, ULONG, void **)(acl_of(8, 28, 1), 1, &at));
    ALONE("RtlFirstFreeAce(no entry, the header)", CALL(BYTE, RtlFirstFreeAce, ACL *, void **)(acl_of(8, 28, 0), &at) & 0xFF);
    BYTE sid[SECURITY_MAX_SID_SIZE];
    ALONE("RtlCopySid(no page)", CALL(LONG, RtlCopySid, ULONG, void *, void *)(sizeof sid, sid, no_page()));
    ALONE("RtlCopySid(8 bytes, too short a place)", CALL(LONG, RtlCopySid, ULONG, void *, void *)(8, sid, sid_of(2, 8)));
    SEE("RtlCheckTokenMembershipEx(8 bytes)", CALL(LONG, RtlCheckTokenMembershipEx, HANDLE, void *, ULONG, BYTE *)(NULL, sid_of(2, 8), 0, &yes));
    printf(", %u\n", yes);
}

static BOOL enabled(DWORD privilege) {
    HANDLE t;
    PRIVILEGE_SET s = {1, PRIVILEGE_SET_ALL_NECESSARY, {{{privilege, 0}, 0}}};
    BOOL yes = FALSE;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t);
    PrivilegeCheck(t, &s, &yes), CloseHandle(t);
    return yes;
}

static DWORD handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return n;
}

/// Calls whose place for the answer is bad: is what they do done, and do they keep
/// a handle?
static void bad_out(void) {
    const ULONG notify = 23; // SeChangeNotifyPrivilege, which every token has enabled.
    void *none = no_page();
    BYTE was = 77;
    volatile BYTE *place = none;
    SEE("RtlAdjustPrivilege(off, no page)", CALL(LONG, RtlAdjustPrivilege, ULONG, BYTE, BYTE, volatile BYTE *)(notify, 0, 0, place));
    printf(", enabled then %d\n", enabled(notify));
    CALL(LONG, RtlAdjustPrivilege, ULONG, BYTE, BYTE, BYTE *)(notify, 1, 0, &was);
    ALONE("RtlAdjustPrivilege(a thread without a token, no page)", CALL(LONG, RtlAdjustPrivilege, ULONG, BYTE, BYTE, volatile BYTE *)(notify, 1, 1, place));
    ALONE("RtlAdjustPrivilege(one that is not held, no page)", CALL(LONG, RtlAdjustPrivilege, ULONG, BYTE, BYTE, volatile BYTE *)(2, 1, 0, place));
    ULONG list[1] = {notify};
    ALONE("RtlAcquirePrivilege(no page)", CALL(LONG, RtlAcquirePrivilege, ULONG *, ULONG, ULONG, void **)(list, 1, 0, none));
    ALONE("RtlAcquirePrivilege(one that is not held, no page)", CALL(LONG, RtlAcquirePrivilege, ULONG *, ULONG, ULONG, void **)((ULONG[]){2}, 1, 0, none));
    DWORD before = handles();
    for (int i = 0; i < 50; i++) GUARD(CALL(LONG, RtlAdjustPrivilege, ULONG, BYTE, BYTE, volatile BYTE *)(notify, 1, 0, place));
    printf("observe 50 of RtlAdjustPrivilege(no page): %ld more handles\n", (long)(handles() - before));
    before = handles();
    for (int i = 0; i < 50; i++) GUARD(CALL(LONG, RtlOpenCurrentUser, ULONG, HANDLE *)(KEY_READ, none));
    printf("observe 50 of RtlOpenCurrentUser(no page): %ld more handles\n", (long)(handles() - before));

    // A resource attribute's entry, whose length has no place.
    struct { const WCHAR *name; WORD type, reserved; DWORD flags, count; void *values; } c;
    struct { WORD version, reserved; DWORD count; void *claim; } all = {1, 0, 1, &c};
    ULONGLONG value = 7;
    memset(&c, 0, sizeof c), c.name = L"claim", c.type = 2, c.count = 1, c.values = &value;
    BYTE room[512] = {0};
    BIGSID everyone = {1, 1, {0, 0, 0, 0, 0, 1}, {0}};
    ACL *a = (ACL *)room;
    ULONG used = 77;
#define ATTRIBUTE(acl, sid, out) CALL(LONG, RtlAddResourceAttributeAce, ACL *, ULONG, ULONG, ULONG, void *, void *, void *)(acl, 2, 0, 0, sid, &all, out)
    InitializeAcl(a, sizeof room, 2);
    SEE("RtlAddResourceAttributeAce(no page for the length)", ATTRIBUTE(a, &everyone, none));
    printf(", %u entries\n", a->AceCount);
    InitializeAcl(a, sizeof room, 2);
    SEE("RtlAddResourceAttributeAce(NULL for the length)", ATTRIBUTE(a, &everyone, NULL));
    printf(", %u entries\n", a->AceCount);
    everyone.revision = 2;
    ALONE("RtlAddResourceAttributeAce(no SID, no page for the length)", ATTRIBUTE(a, &everyone, none));
    everyone.revision = 1;
    a->AclRevision = 9;
    SEE("RtlAddResourceAttributeAce(ACL of revision 9)", ATTRIBUTE(a, &everyone, &used));
    printf(", length %lu\n", used);

    // The answers to nobody.
    SECURITY_DESCRIPTOR sd;
    InitializeSecurityDescriptor(&sd, 1);
    ALONE("RtlCopySecurityDescriptor(NULL)", CALL(LONG, RtlCopySecurityDescriptor, void *, void **)(&sd, NULL));
    SEE("RtlConvertSidToUnicodeString(NULL)", CALL(LONG, RtlConvertSidToUnicodeString, STRING16 *, void *, BYTE)(NULL, &everyone, 1));
    printf("\n");
    ALONE("RtlSelfRelativeToAbsoluteSD2(absolute, NULL)", CALL(LONG, RtlSelfRelativeToAbsoluteSD2, void *, ULONG *)(&sd, NULL));
    used = 0;
    ALONE("RtlMakeSelfRelativeSD(NULL, NULL)", CALL(LONG, RtlMakeSelfRelativeSD, void *, void *, ULONG *)(NULL, NULL, &used));
    sd.Revision = 2;
    SEE("RtlMakeSelfRelativeSD(revision 2)", CALL(LONG, RtlMakeSelfRelativeSD, void *, void *, ULONG *)(&sd, NULL, &used));
    printf(", length %lu\n", used);
}

int main(void) {
    valid();
    read_part();
    bad_out();
    printf("done\n");
    return 0;
}
