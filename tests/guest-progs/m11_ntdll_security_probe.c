// level: crt
// link: ntdll advapi32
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

/// The first entry's size, and which entry is asked for.
static void malformed(void) {
    static const WORD sizes[] = {0, 2, 4, 6, 20, 24, 200};
    void *at;
    char what[80];
    for (int i = 0; i < 7; i++) {
        BYTE room[64];
        ACL *a = (ACL *)room;
        memset(room, 0, sizeof room);
        a->AclRevision = 2, a->AclSize = 48, a->AceCount = 2;
        ((ACE_HEADER *)(a + 1))->AceSize = sizes[i], ((ACE_HEADER *)(room + 28))->AceSize = 20;
        for (ULONG n = 0; n < 3; n++) {
            at = NULL;
            sprintf(what, "RtlGetAce(%lu, a first entry of %u bytes)", n, sizes[i]);
            SEE(what, CALL(LONG, RtlGetAce, ACL *, ULONG, void **)(a, n, &at));
            printf(", at %d\n", at ? (int)((BYTE *)at - room) : 0);
        }
        at = NULL;
        sprintf(what, "RtlFirstFreeAce(a first entry of %u bytes)", sizes[i]);
        SEE(what, CALL(BYTE, RtlFirstFreeAce, ACL *, void **)(a, &at) & 0xFF);
        printf(", at %d\n", at ? (int)((BYTE *)at - room) : 0);
        sprintf(what, "RtlValidAcl(a first entry of %u bytes)", sizes[i]);
        ALONE(what, VALID(RtlValidAcl, a));
    }
    // A list whose end cannot be read, though its entries can.
    DWORD info[3] = {0};
    ALONE("RtlQueryInformationAcl(the entry, not the rest)", CALL(LONG, RtlQueryInformationAcl, ACL *, void *, ULONG, ULONG)(acl_of(28, 100, 1), info, 12, 2));
    ALONE("RtlDeleteAce(the entry, not the rest)", CALL(LONG, RtlDeleteAce, ACL *, ULONG)(acl_of(28, 100, 1), 0));
    ALONE("RtlOwnerAcesPresent(the entry, not the rest)", CALL(BYTE, RtlOwnerAcesPresent, ACL *)(acl_of(28, 100, 1)) & 0xFF);
    ALONE("RtlQueryInformationAcl(the header)", CALL(LONG, RtlQueryInformationAcl, ACL *, void *, ULONG, ULONG)(acl_of(8, 28, 1), info, 12, 2));
    ALONE("RtlDeleteAce(the header)", CALL(LONG, RtlDeleteAce, ACL *, ULONG)(acl_of(8, 28, 1), 0));
}

/// Calls with a SID of which only the header can be read.
static void half_a_sid(void) {
    void *half = sid_of(2, 8);
    BYTE room[256], yes = 77;
    BIGSID whole = {1, 2, {0, 0, 0, 0, 0, 5}, {1, 2}}, label = {1, 1, {0, 0, 0, 0, 0, 16}, {0x2000}};
    ACL *a = (ACL *)room;
    WCHAR text[64];
    STRING16 s = {0, sizeof text, text};
    ULONG n = 0;
    void *made = NULL;
    InitializeAcl(a, sizeof room, 4);
    SEE("RtlConvertSidToUnicodeString(8 bytes)", CALL(LONG, RtlConvertSidToUnicodeString, STRING16 *, void *, BYTE)(&s, half, 0));
    printf(", %u bytes\n", s.Length);
    ALONE("RtlEqualPrefixSid(8 bytes)", CALL(BYTE, RtlEqualPrefixSid, void *, void *)(half, &whole) & 0xFF);
    ALONE("RtlEqualPrefixSid(8 bytes, one sub-authority)", CALL(BYTE, RtlEqualPrefixSid, void *, void *)(sid_of(1, 8), sid_of(1, 8)) & 0xFF);
    ALONE("RtlAddAccessAllowedAce(8 bytes)", CALL(LONG, RtlAddAccessAllowedAce, ACL *, ULONG, ULONG, void *)(a, 2, 1, half));
    ALONE("RtlAddAccessDeniedObjectAce(8 bytes)", CALL(LONG, RtlAddAccessDeniedObjectAce, ACL *, ULONG, ULONG, ULONG, void *, void *, void *)(a, 4, 0, 1, &whole, NULL, half));
    ALONE("RtlAddCompoundAce(8 bytes)", CALL(LONG, RtlAddCompoundAce, ACL *, ULONG, BYTE, ULONG, void *, void *)(a, 4, 1, 1, &whole, half));
    ALONE("RtlAddMandatoryAce(8 bytes)", CALL(LONG, RtlAddMandatoryAce, ACL *, ULONG, ULONG, void *, BYTE, ULONG)(a, 2, 0, half, 0x11, 1));
    SEE("RtlSidDominates(8 bytes)", CALL(LONG, RtlSidDominates, void *, void *, BYTE *)(half, &label, &yes));
    printf(", %u\n", yes);
    ALONE("RtlSidHashInitialize(8 bytes)", ({ SID_AND_ATTRIBUTES e = {half, 0}; SID_AND_ATTRIBUTES_HASH h; CALL(LONG, RtlSidHashInitialize, void *, ULONG, void *)(&e, 1, &h); }));
    void *boundary = CALL(void *, RtlCreateBoundaryDescriptor, STRING16 *, ULONG)(&(STRING16){2, 2, L"b"}, 0);
    ALONE("RtlAddSIDToBoundaryDescriptor(8 bytes)", CALL(LONG, RtlAddSIDToBoundaryDescriptor, void **, void *)(&boundary, half));
    SECURITY_DESCRIPTOR sd;
    InitializeSecurityDescriptor(&sd, 1), sd.Owner = &whole;
    ALONE("RtlReplaceSidInSd(8 bytes)", CALL(LONG, RtlReplaceSidInSd, void *, void *, void *, ULONG *)(&sd, half, &whole, &n));
    sd.Owner = half;
    ALONE("RtlCopySecurityDescriptor(an owner of 8 bytes)", CALL(LONG, RtlCopySecurityDescriptor, void *, void **)(&sd, &made));
    ALONE("RtlLengthSecurityDescriptor(an owner of 8 bytes)", CALL(ULONG, RtlLengthSecurityDescriptor, void *)(&sd));
    ALONE("RtlReplaceSidInSd(an owner of 8 bytes)", CALL(LONG, RtlReplaceSidInSd, void *, void *, void *, ULONG *)(&sd, &whole, &whole, &n));
    SEE("RtlCheckTokenMembershipEx(no page)", CALL(LONG, RtlCheckTokenMembershipEx, HANDLE, void *, ULONG, BYTE *)(NULL, no_page(), 0, &yes));
    printf(", %u\n", yes);
    SEE("RtlCheckTokenMembershipEx(NULL)", CALL(LONG, RtlCheckTokenMembershipEx, HANDLE, void *, ULONG, BYTE *)(NULL, NULL, 0, &yes));
    printf(", %u\n", yes);
    whole.revision = 2;
    SEE("RtlCheckTokenMembershipEx(revision 2)", CALL(LONG, RtlCheckTokenMembershipEx, HANDLE, void *, ULONG, BYTE *)(NULL, &whole, 0, &yes));
    printf(", %u\n", yes);
}

/// Descriptors of another revision, of the other form, and none.
static void revisions(void) {
    BIGSID owner = {1, 1, {0, 0, 0, 0, 0, 5}, {18}};
    SECURITY_DESCRIPTOR sd;
    union { BYTE bytes[256]; SECURITY_DESCRIPTOR sd; SECURITY_DESCRIPTOR_RELATIVE relative; } room, other;
    void *made = NULL;
    ULONG n;
    InitializeSecurityDescriptor(&sd, 1), sd.Owner = &owner;
#define SIZED(what, name, p) do {                                                              \
        n = sizeof room, memset(&room, 0, sizeof room);                                        \
        SEE(what, CALL(LONG, name, void *, void *, ULONG *)(p, &room, &n));                    \
        printf(", length %lu, revision %u, control %#x\n", n, room.sd.Revision, room.sd.Control); \
    } while (0)
    SIZED("RtlMakeSelfRelativeSD(absolute)", RtlMakeSelfRelativeSD, &sd);
    memcpy(&other, &room, sizeof room);
    SIZED("RtlMakeSelfRelativeSD(self-relative)", RtlMakeSelfRelativeSD, &other);
    SIZED("RtlAbsoluteToSelfRelativeSD(NULL)", RtlAbsoluteToSelfRelativeSD, NULL);
    ALONE("RtlCopySecurityDescriptor(no descriptor)", CALL(LONG, RtlCopySecurityDescriptor, void *, void **)(NULL, &made));
    sd.Revision = 2, other.sd.Revision = 2;
    SIZED("RtlMakeSelfRelativeSD(absolute, revision 2)", RtlMakeSelfRelativeSD, &sd);
    SIZED("RtlMakeSelfRelativeSD(self-relative, revision 2)", RtlMakeSelfRelativeSD, &other);
    SIZED("RtlAbsoluteToSelfRelativeSD(revision 2)", RtlAbsoluteToSelfRelativeSD, &sd);
    ALONE("RtlCopySecurityDescriptor(revision 2)", CALL(LONG, RtlCopySecurityDescriptor, void *, void **)(&sd, &made));
    ALONE("RtlLengthSecurityDescriptor(absolute, revision 2)", CALL(ULONG, RtlLengthSecurityDescriptor, void *)(&sd));
    ALONE("RtlLengthSecurityDescriptor(self-relative, revision 2)", CALL(ULONG, RtlLengthSecurityDescriptor, void *)(&other));
    n = sizeof other;
    ALONE("RtlSelfRelativeToAbsoluteSD2(self-relative, revision 2)", CALL(LONG, RtlSelfRelativeToAbsoluteSD2, void *, ULONG *)(&other, &n));
    sd.Revision = 1;
    memcpy(&other, &room, sizeof room);
    n = sizeof other;
    ALONE("RtlSelfRelativeToAbsoluteSD2(absolute)", CALL(LONG, RtlSelfRelativeToAbsoluteSD2, void *, ULONG *)(&sd, &n));
    ALONE("RtlSelfRelativeToAbsoluteSD2(no descriptor)", CALL(LONG, RtlSelfRelativeToAbsoluteSD2, void *, ULONG *)(NULL, &n));
    ALONE("RtlSelfRelativeToAbsoluteSD2(NULL, NULL)", CALL(LONG, RtlSelfRelativeToAbsoluteSD2, void *, ULONG *)(NULL, NULL));

    // What an object's descriptor is changed by.
    static GENERIC_MAPPING mapping = {1, 2, 4, 7};
    HANDLE token = NULL;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
#define SET(what, change, object, t) ALONE(what, CALL(LONG, RtlSetSecurityObject, ULONG, void *, void **, void *, HANDLE)(DACL_SECURITY_INFORMATION, change, object, &mapping, t))
    BYTE lists[64];
    InitializeAcl((ACL *)lists, sizeof lists, 2);
    AddAccessAllowedAce((ACL *)lists, 2, 1, &owner);
    sd.Group = &owner, sd.Control = SE_DACL_PRESENT, sd.Dacl = (ACL *)lists;
    void *object = NULL, *change = NULL;
    CALL(LONG, RtlCopySecurityDescriptor, void *, void **)(&sd, &object);
    CALL(LONG, RtlCopySecurityDescriptor, void *, void **)(&sd, &change);
    printf("observe a copy of an absolute descriptor: control %#x\n", ((SECURITY_DESCRIPTOR *)object)->Control);
    SET("RtlSetSecurityObject(absolute change)", &sd, &object, token);
    SET("RtlSetSecurityObject(self-relative change)", change, &object, token);
    SET("RtlSetSecurityObject(absolute change, no token)", &sd, &object, NULL);
    SET("RtlSetSecurityObject(self-relative change, no token)", change, &object, NULL);
    void *absolute = &sd;
    SET("RtlSetSecurityObject(absolute object)", change, &absolute, token);
}

/// Calls that Windows does not raise for, though the place for the answer is bad.
static void statuses(void) {
    void *none = no_page();
    ULONG used = 77;
    ALONE("RtlOpenCurrentUser(no page)", CALL(LONG, RtlOpenCurrentUser, ULONG, HANDLE *)(KEY_READ, none));
    ALONE("RtlCheckPortableOperatingSystem(no page)", CALL(LONG, RtlCheckPortableOperatingSystem, void *)(none));
    ALONE("LdrOpenImageFileOptionsKey(no page)", CALL(LONG, LdrOpenImageFileOptionsKey, STRING16 *, BYTE, void *)(&(STRING16){14, 14, L"abc.exe"}, 0, none));
    ALONE("RtlFormatCurrentUserKeyPath(no page)", CALL(LONG, RtlFormatCurrentUserKeyPath, void *)(none));
    // An element that can be read at its start and at its end only.
    BYTE place[64] = {0}, *three = VirtualAlloc(NULL, 3 * 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    struct { STRING16 string; void *buffer, *own; SIZE_T size, own_size; void *more; } growing =
        {{0, sizeof place, (WCHAR *)place}, place, place, sizeof place, sizeof place, NULL};
    DWORD old;
    memset(three, 'a', 3 * 4096);
    STRING16 element = {4096 + 8, 4096 + 8, (WCHAR *)(three + 4092)};
    SEE("RtlAppendPathElement(a long one)", CALL(LONG, RtlAppendPathElement, ULONG, void *, STRING16 *)(0, &growing, &element));
    printf(", %u bytes\n", growing.string.Length);
    growing.string.Length = 0;
    VirtualProtect(three + 4096, 4096, PAGE_NOACCESS, &old);
    SEE("RtlAppendPathElement(a page that is missing)", CALL(LONG, RtlAppendPathElement, ULONG, void *, STRING16 *)(0, &growing, &element));
    printf(", %u bytes\n", growing.string.Length);
    ALONE("RtlImpersonateSelfEx(no page)", CALL(LONG, RtlImpersonateSelfEx, ULONG, ULONG, void *)(2, TOKEN_QUERY, none));
    RevertToSelf();
    struct { const WCHAR *name; WORD type, reserved; DWORD flags, count; void *values; } c;
    struct { WORD version, reserved; DWORD count; void *claim; } all = {1, 0, 1, &c};
    ULONGLONG value = 7;
    memset(&c, 0, sizeof c), c.name = L"claim", c.type = 2, c.count = 1, c.values = &value;
    BYTE room[512] = {0};
    BIGSID everyone = {1, 1, {0, 0, 0, 0, 0, 1}, {0}}, bad = {2, 1};
    ACL *a = (ACL *)room;
    InitializeAcl(a, sizeof room, 2);
    ALONE("RtlAddResourceAttributeAce(no SID, NULL for the length)", ATTRIBUTE(a, &bad, NULL));
    SEE("RtlAddResourceAttributeAce(no SID)", ATTRIBUTE(a, &bad, &used));
    printf(", length %lu\n", used);
    used = 77, all.version = 2;
    SEE("RtlAddResourceAttributeAce(claims of version 2)", ATTRIBUTE(a, &everyone, &used));
    printf(", length %lu\n", used);
}

/// What the calls of `revisions` make, and lists that cannot be read to their ends.
static void copies(void) {
    static GENERIC_MAPPING mapping = {1, 2, 4, 7};
    BIGSID owner = {1, 1, {0, 0, 0, 0, 0, 5}, {18}};
    union { BYTE bytes[256]; SECURITY_DESCRIPTOR sd; SECURITY_DESCRIPTOR_RELATIVE relative; } room;
    BYTE lists[64];
    InitializeAcl((ACL *)lists, sizeof lists, 2);
    AddAccessAllowedAce((ACL *)lists, 2, 1, &owner);
    SECURITY_DESCRIPTOR sd, *made = NULL;
    InitializeSecurityDescriptor(&sd, 1);
    sd.Owner = sd.Group = &owner, sd.Control = SE_DACL_PRESENT, sd.Dacl = (ACL *)lists;
    LONG (NTAPI *copy)(void *, void *) = CALL(LONG, RtlCopySecurityDescriptor, void *, void *);
    LONG (NTAPI *relative)(void *, void *, ULONG *) = CALL(LONG, RtlAbsoluteToSelfRelativeSD, void *, void *, ULONG *);
    if (!copy(&sd, &made)) {
        printf("observe a copy of an absolute descriptor: the same owner %d, the same list %d, a block of %d for %lu bytes\n",
               made->Owner == (PSID)&owner, made->Dacl == (ACL *)lists, (int)HeapSize(GetProcessHeap(), 0, made), GetSecurityDescriptorLength(&sd));
    }
    ULONG n = sizeof room;
    ALONE("RtlAbsoluteToSelfRelativeSD(absolute)", relative(&sd, &room, &n));
    void *object = NULL, *change = NULL;
    copy(&room, &object), copy(&room, &change);
    printf("observe a copy of a self-relative descriptor: control %#x\n", ((SECURITY_DESCRIPTOR *)object)->Control);
    HANDLE token = NULL;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
    SET("RtlSetSecurityObject(self-relative object, absolute change)", &sd, &object, token);
    SET("RtlSetSecurityObject(self-relative object and change)", change, &object, token);
    SET("RtlSetSecurityObject(no change)", NULL, &object, token);
    ((SECURITY_DESCRIPTOR *)change)->Revision = 2;
    SET("RtlSetSecurityObject(a change of revision 2)", change, &object, token);
    void *none = NULL;
    SET("RtlSetSecurityObject(no object)", &sd, &none, token);
#define QUERY(what, object) do {                                                                  \
        n = 77;                                                                                   \
        SEE(what, CALL(LONG, RtlQuerySecurityObject, void *, ULONG, void *, ULONG, ULONG *)(object, 7, &room, 0, &n)); \
        printf(", length %lu\n", n);                                                              \
    } while (0)
    QUERY("RtlQuerySecurityObject(self-relative)", object);
    QUERY("RtlQuerySecurityObject(absolute)", &sd);
    QUERY("RtlQuerySecurityObject(revision 2)", change);
    QUERY("RtlQuerySecurityObject(none)", NULL);
    void *new = NULL;
#define NEW(what, creator) ALONE(what, CALL(LONG, RtlNewSecurityObject, void *, void *, void **, BYTE, HANDLE, void *)(NULL, creator, &new, 0, token, &mapping))
    NEW("RtlNewSecurityObject(no creator)", NULL);
    NEW("RtlNewSecurityObject(a creator of revision 2)", change);

    // Every size is there.
    union { BYTE bytes[256]; SECURITY_DESCRIPTOR sd; } to;
    BYTE parts[4][256];
    ULONG sizes[5];
#define TO_ABSOLUTE(what, from) do {                                                                 \
        for (int i = 0; i < 5; i++) sizes[i] = 256;                                               \
        memset(&to, 0, sizeof to);                                                                \
        SEE(what, CALL(LONG, RtlSelfRelativeToAbsoluteSD, void *, void *, ULONG *, void *, ULONG *, void *, ULONG *, void *, ULONG *, void *, ULONG *)( \
            from, &to, &sizes[0], parts[0], &sizes[1], parts[1], &sizes[2], parts[2], &sizes[3], parts[3], &sizes[4]));                                 \
        printf(", sizes %d %lu %lu %lu %lu, revision %u\n", sizes[0] == sizeof(SECURITY_DESCRIPTOR), sizes[1], sizes[2], sizes[3], sizes[4], to.sd.Revision); \
    } while (0)
    TO_ABSOLUTE("RtlSelfRelativeToAbsoluteSD(self-relative)", object);
    TO_ABSOLUTE("RtlSelfRelativeToAbsoluteSD(revision 2)", change);
    TO_ABSOLUTE("RtlSelfRelativeToAbsoluteSD(absolute)", &sd);
    TO_ABSOLUTE("RtlSelfRelativeToAbsoluteSD(none)", NULL);

    void *part = &sd;
    BYTE yes = 77;
    WORD control = 77;
    sd.Revision = 2;
    ALONE("RtlValidSecurityDescriptor(revision 2)", VALID(RtlValidSecurityDescriptor, &sd));
    ALONE("RtlGetOwnerSecurityDescriptor(revision 2)", CALL(LONG, RtlGetOwnerSecurityDescriptor, void *, void **, BYTE *)(&sd, &part, &yes));
    ALONE("RtlGetDaclSecurityDescriptor(revision 2)", CALL(LONG, RtlGetDaclSecurityDescriptor, void *, BYTE *, void **, BYTE *)(&sd, &yes, &part, &yes));
    ALONE("RtlSetControlSecurityDescriptor(revision 2)", CALL(LONG, RtlSetControlSecurityDescriptor, void *, ULONG, ULONG)(&sd, 0, 0));
    ALONE("RtlGetControlSecurityDescriptor(revision 2)", CALL(LONG, RtlGetControlSecurityDescriptor, void *, WORD *, ULONG *)(&sd, &control, &n));
    sd.Revision = 1, sd.Dacl = acl_of(28, 100, 1);
    ALONE("RtlValidSecurityDescriptor(DACL whose entry only can be read)", VALID(RtlValidSecurityDescriptor, &sd));
    n = sizeof room;
    ALONE("RtlMakeSelfRelativeSD(DACL whose entry only can be read)", CALL(LONG, RtlMakeSelfRelativeSD, void *, void *, ULONG *)(&sd, &room, &n));
    ALONE("RtlOwnerAcesPresent(the header)", CALL(BYTE, RtlOwnerAcesPresent, ACL *)(acl_of(8, 28, 1)) & 0xFF);
    ALONE("RtlAddAce(the header)", CALL(LONG, RtlAddAce, ACL *, ULONG, ULONG, void *, ULONG)(acl_of(8, 28, 1), 2, 0, lists + 8, 20));
    ALONE("RtlAddAce(entries without a page)", CALL(LONG, RtlAddAce, ACL *, ULONG, ULONG, void *, ULONG)((ACL *)lists, 2, 0, no_page(), 20));
    ALONE("RtlSetInformationAcl(the header)", CALL(LONG, RtlSetInformationAcl, ACL *, void *, ULONG, ULONG)(acl_of(8, 28, 1), &(DWORD){3}, 4, 1));
    ALONE("RtlAddAccessAllowedAce(the header)", CALL(LONG, RtlAddAccessAllowedAce, ACL *, ULONG, ULONG, void *)(acl_of(8, 28, 1), 2, 1, &owner));

    static const WORD sizes_of[] = {0, 2, 6, 20, 200};
    for (int i = 0; i < 5; i++) {
        BYTE list[64];
        char what[80];
        void *at = NULL;
        ACL *a = (ACL *)list;
        memset(list, 0, sizeof list);
        a->AclRevision = 2, a->AclSize = 48, a->AceCount = 1;
        ((ACE_HEADER *)(a + 1))->AceSize = sizes_of[i];
        sprintf(what, "RtlFirstFreeAce(one entry of %u bytes)", sizes_of[i]);
        SEE(what, CALL(BYTE, RtlFirstFreeAce, ACL *, void **)(a, &at) & 0xFF);
        printf(", at %d\n", at ? (int)((BYTE *)at - list) : 0);
        a->AceCount = 2, list[28] = 1;
        ULONG index = 0;
        sprintf(what, "RtlFindAceByType(1, a first entry of %u bytes)", sizes_of[i]);
        SEE(what, (at = CALL(void *, RtlFindAceByType, ACL *, BYTE, ULONG *)(a, 1, &index)) != NULL);
        printf(", at %d, index %lu\n", at ? (int)((BYTE *)at - list) : 0, index);
        sprintf(what, "RtlAddAccessAllowedAce(a first entry of %u bytes)", sizes_of[i]);
        ALONE(what, CALL(LONG, RtlAddAccessAllowedAce, ACL *, ULONG, ULONG, void *)(a, 2, 1, &owner));
    }
    BYTE list[64] = {9, 0, 48, 0, 1};
    void *at = NULL;
    ((ACE_HEADER *)(list + 8))->AceSize = 20;
    ALONE("RtlGetAce(a list of revision 9)", CALL(LONG, RtlGetAce, ACL *, ULONG, void **)((ACL *)list, 0, &at));
    ALONE("RtlFirstFreeAce(a list of revision 9)", CALL(BYTE, RtlFirstFreeAce, ACL *, void **)((ACL *)list, &at) & 0xFF);

    HANDLE key = (HANDLE)77;
    SEE("LdrOpenImageFileOptionsKey(no such image)", CALL(LONG, LdrOpenImageFileOptionsKey, STRING16 *, BYTE, void *)(&(STRING16){14, 14, L"abc.exe"}, 0, &key));
    printf(", the handle is %d\n", (int)(LONG_PTR)key);
    LONG (NTAPI *impersonate)(ULONG, ULONG, void *) = CALL(LONG, RtlImpersonateSelfEx, ULONG, ULONG, void *);
    ALONE("RtlImpersonateSelfEx(no page), again", impersonate(2, TOKEN_QUERY, no_page()));
    key = NULL;
    printf("observe a token after it: %d\n", OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &key));
    RevertToSelf();
}

int main(void) {
    valid();
    read_part();
    bad_out();
    malformed();
    half_a_sid();
    revisions();
    statuses();
    copies();
    printf("done\n");
    return 0;
}
