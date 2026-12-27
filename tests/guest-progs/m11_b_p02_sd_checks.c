// level: crt
// link: advapi32
//
// M11, D1273, self-checking (D49, oracle = no): what Wine lacks of ntdll's
// security descriptors or answers differently, boundary descriptors, and the
// descriptors of a program's own objects (RtlNewSecurityObject and its kin),
// by phnt's and Learn's contracts and what Windows gave (runs 51923981536,
// D1401, and 52106714478, D1417). "observe" lines are what those runs left
// open.
#include "m11_b_p02.h"
#include <sddl.h>

#define IS(call, want) ((call) == (want))
typedef SECURITY_DESCRIPTOR *SD;

static SD parse(const WCHAR *text) {
    PSECURITY_DESCRIPTOR sd = NULL;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(text, SDDL_REVISION_1, &sd, NULL)) {
        printf("parse %ls: FAIL %lu\n", text, GetLastError());
        fflush(stdout);
        ExitProcess(3);
    }
    return sd;
}

/// Entry `i` of a DACL (`sacl` 0) or a SACL as type, flags, mask and the
/// SID's last sub-authority; "-" for none.
static const char *entry(SD sd, int sacl, ULONG i) {
    static char text[64];
    BOOLEAN present = FALSE, defaulted;
    ACL *a = NULL;
    BYTE *ace;
    typedef ST(NTAPI * list_t)(SD, BOOLEAN *, ACL **, BOOLEAN *);
    list_t list = (list_t)(void *)proc_of(sacl ? "RtlGetSaclSecurityDescriptor" : "RtlGetDaclSecurityDescriptor");
    strcpy(text, "-");
    if (list(sd, &present, &a, &defaulted) == OK && present && a &&
        get_ace(a, i, (void **)&ace)) {
        int at = ace[0] >= 5 && ace[0] <= 8 ? 12 + (ace[8] & 1 ? 16 : 0) + (ace[8] & 2 ? 16 : 0) : 8;
        AnySid *s = (AnySid *)(ace + at);
        sprintf(text, "%x:%x:%lx:%lu", ace[0], ace[1], *(DWORD *)(ace + 4), s->sub[s->count - 1]);
    }
    return text;
}

static int is(SD sd, int sacl, ULONG i, const char *want) {
    const char *have = entry(sd, sacl, i);
    if (!strcmp(have, want))
        return 1;
    printf("  entry %lu is %s, not %s\n", i, have, want);
    return 0;
}

static DWORD owner_of(SD sd) {
    PSID s = NULL;
    BOOLEAN d;
    return NT(ST, RtlGetOwnerSecurityDescriptor, SD, PSID *, BOOLEAN *)(sd, &s, &d) == OK && s ? ((AnySid *)s)->sub[((AnySid *)s)->count - 1] : 0;
}

static WORD control_of(SD sd) {
    WORD c = 0;
    DWORD r;
    NT(ST, RtlGetControlSecurityDescriptor, SD, WORD *, DWORD *)(sd, &c, &r);
    return c;
}

static void descriptors(void) {
    FN(ST, RtlSetControlSecurityDescriptor, SD, WORD, WORD);
    FN(ST, RtlSetAttributesSecurityDescriptor, SD, WORD, ULONG *);
    FN(BOOLEAN, RtlGetSecurityDescriptorRMControl, SD, UCHAR *);
    FN(void, RtlSetSecurityDescriptorRMControl, SD, UCHAR *);
    FN(ST, RtlMakeSelfRelativeSD, SD, SD, ULONG *);
    FN(ST, RtlAbsoluteToSelfRelativeSD, SD, SD, ULONG *);
    FN(ST, RtlSelfRelativeToAbsoluteSD2, SD, ULONG *);
    FN(BOOLEAN, RtlValidRelativeSecurityDescriptor, SD, ULONG, ULONG);
    FN(ULONG, RtlLengthSecurityDescriptor, SD);
    FN(ST, RtlGetDaclSecurityDescriptor, SD, BOOLEAN *, ACL **, BOOLEAN *);
    FN(ST, RtlReplaceSidInSd, SD, PSID, PSID, ULONG *);
    FN(ST, RtlCopySecurityDescriptor, SD, SD *);
    FN(BOOLEAN, RtlFreeHeap, HANDLE, ULONG, void *);
    SECURITY_DESCRIPTOR sd;
    ULONG n = 0;
    InitializeSecurityDescriptor(&sd, 1);
    check("empty-length", RtlLengthSecurityDescriptor(&sd) == sizeof sd && sizeof sd == (sizeof(void *) == 8 ? 40 : 20));
    check("control-not-of-interest", IS(RtlSetControlSecurityDescriptor(&sd, 0x0400, 0x1000), E_PARAM));
    check("control-present-bit", IS(RtlSetControlSecurityDescriptor(&sd, 0x0004, 0x0004), E_PARAM));
    check("control-swap", IS(RtlSetControlSecurityDescriptor(&sd, 0x1000, 0x1000), OK) &&
                              IS(RtlSetControlSecurityDescriptor(&sd, 0x1400, 0x0400), OK) && sd.Control == 0x0400);
    check("attributes", IS(RtlSetAttributesSecurityDescriptor(&sd, 0x2000, &n), OK) && n == 1 && sd.Control == 0x2400);
    UCHAR rm = 7;
    check("rm-none", !RtlGetSecurityDescriptorRMControl(&sd, &rm) && rm == 0);
    rm = 0x5A;
    RtlSetSecurityDescriptorRMControl(&sd, &rm);
    rm = 0;
    check("rm-set", RtlGetSecurityDescriptorRMControl(&sd, &rm) && rm == 0x5A && (sd.Control & SE_RM_CONTROL_VALID));
    RtlSetSecurityDescriptorRMControl(&sd, NULL);
    check("rm-cleared", !RtlGetSecurityDescriptorRMControl(&sd, &rm) && !(sd.Control & SE_RM_CONTROL_VALID));
    BOOLEAN present = 9, defaulted = 9;
    ACL *a = (ACL *)&sd;
    check("no-dacl", IS(RtlGetDaclSecurityDescriptor(&sd, &present, &a, &defaulted), OK) && present == 0);
    observe("no-dacl-writes", (a != (ACL *)&sd) | (defaulted != 9) << 1);
    sd.Revision = 2;
    check("bad-revision", IS(RtlGetDaclSecurityDescriptor(&sd, &present, &a, &defaulted), E_UNKNOWN_REVISION));

    SD rel = parse(L"O:SYG:BAD:P(A;;0x3;;;WD)S:(AU;SA;0x1;;;WD)");
    ULONG len = sd_length(rel);
    _Alignas(8) BYTE buf[256], copy[256];
    n = sizeof buf;
    check("to-relative-of-relative", IS(RtlAbsoluteToSelfRelativeSD(rel, (SD)buf, &n), E_SD_FORMAT));
    n = sizeof buf;
    check("make-relative-of-relative", IS(RtlMakeSelfRelativeSD(rel, (SD)buf, &n), OK) && n != len &&
                                           owner_of((SD)buf) == 18 && is((SD)buf, 0, 0, "0:0:3:0"));
    observe("make-relative-length", n);
    n = len - 1;
    check("make-relative-short", IS(RtlMakeSelfRelativeSD(rel, (SD)copy, &n), E_SMALL) && n == len);
    check("valid-relative", RtlValidRelativeSecurityDescriptor((SD)buf, len, 0xF));
    check("valid-relative-short", !RtlValidRelativeSecurityDescriptor((SD)buf, len - 4, 0));
    // phnt's prototype: a new block, where the oracle takes a buffer.
    SD twin = NULL;
    check("copy", IS(RtlCopySecurityDescriptor(rel, &twin), OK) && twin && !memcmp(twin, rel, len));
    RtlFreeHeap(GetProcessHeap(), 0, twin);
    SD only = parse(L"O:SY");
    check("valid-relative-required", !RtlValidRelativeSecurityDescriptor(only, sd_length(only), 2));
    check("valid-relative-no-dacl", RtlValidRelativeSecurityDescriptor(only, sd_length(only), 4));
    observe("valid-relative-no-sacl", RtlValidRelativeSecurityDescriptor(only, sd_length(only), 8));
    n = len;
    ST st = RtlSelfRelativeToAbsoluteSD2((SD)buf, &n);
    if (sizeof(void *) == 8) {
        // 20 bytes more for the header, up to a multiple of 8.
        check("absolute-in-place-short", st == E_SMALL && n == len + 24 && (((SD)buf)->Control & SE_SELF_RELATIVE));
        st = RtlSelfRelativeToAbsoluteSD2((SD)buf, &n);
    }
    check("absolute-in-place", st == OK && !(((SD)buf)->Control & SE_SELF_RELATIVE) && valid_sd(buf) &&
                                   owner_of((SD)buf) == 18 && is((SD)buf, 0, 0, "0:0:3:0") && is((SD)buf, 1, 0, "2:40:1:0"));
    check("absolute-in-place-twice", IS(RtlSelfRelativeToAbsoluteSD2((SD)buf, &n), E_SD_FORMAT));

    SD many = parse(L"O:S-1-5-21-1-2-3-500G:S-1-5-21-1-2-4-513D:(A;;0x1;;;S-1-5-21-1-2-3-501)(A;;0x1;;;SY)");
    AnySid old = sid_of(5, 4, 21, 1, 2), new = sid_of(5, 4, 21, 7, 8);
    old.sub[3] = 3;
    new.sub[3] = 9;
    n = 99;
    check("replace", IS(RtlReplaceSidInSd(many, &old, &new, &n), OK) && n == 2);
    WCHAR *text = NULL;
    ConvertSecurityDescriptorToStringSecurityDescriptorW(many, 1, 7, &text, NULL);
    check("replaced", text && !wcscmp(text, L"O:S-1-5-21-7-8-9-500G:S-1-5-21-1-2-4-513D:(A;;CC;;;S-1-5-21-7-8-9-501)"
                                            L"(A;;CC;;;SY)"));
    // As many of a longer SID's sub-authorities as the old one has; the
    // header stays, its authority too. As many of a shorter one's memory.
    AnySid longer = sid_of(1, 5, 21, 60, 61);
    longer.sub[3] = 62;
    longer.sub[4] = 63;
    check("replace-longer", IS(RtlReplaceSidInSd(many, &new, &longer, &n), OK) && n == 2);
    ConvertSecurityDescriptorToStringSecurityDescriptorW(many, 1, 7, &text, NULL);
    check("replaced-longer", text && !wcscmp(text, L"O:S-1-5-21-60-61-62-500G:S-1-5-21-1-2-4-513D:(A;;CC;;;S-1-5-21-60-61-62-501)"
                                                   L"(A;;CC;;;SY)"));
    ULONG len_many = sd_length(many);
    memcpy(copy, many, len_many);
    AnySid was = sid_of(5, 4, 21, 60, 61), shorter = sid_of(5, 3, 21, 70, 71);
    was.sub[3] = 62;
    check("replace-shorter", IS(RtlReplaceSidInSd(many, &was, &shorter, &n), OK) && memcmp(copy, many, len_many));
    ConvertSecurityDescriptorToStringSecurityDescriptorW(many, 1, 7, &text, NULL);
    check("replaced-shorter", n == 2 && text &&
                                  !wcscmp(text, L"O:S-1-5-21-70-71-0-500G:S-1-5-21-1-2-4-513D:(A;;CC;;;S-1-5-21-70-71-0-501)"
                                                L"(A;;CC;;;SY)"));
}

static void boundaries(void) {
    FN(DWORD *, RtlCreateBoundaryDescriptor, UNICODE_STRING *, ULONG);
    FN(ST, RtlAddSIDToBoundaryDescriptor, DWORD **, PSID);
    FN(ST, RtlAddIntegrityLabelToBoundaryDescriptor, DWORD **, PSID);
    FN(void, RtlDeleteBoundaryDescriptor, DWORD *);
    UNICODE_STRING name = {6, 8, (WCHAR *)L"abc"}, empty = {0, 2, (WCHAR *)L""}, odd = {5, 8, (WCHAR *)L"abc"};
    AnySid world = sid_of(1, 1, 0, 0, 0), low = sid_of(16, 1, 0x1000, 0, 0), bad = world;
    bad.revision = 9;
    DWORD *b = RtlCreateBoundaryDescriptor(&name, 0);
    check("boundary", b && b[0] == 1 && b[1] == 1 && b[2] == 32 && b[3] == 0 && b[4] == 1 && b[5] == 14 &&
                          !memcmp(b + 6, L"abc", 6));
    check("boundary-names", !RtlCreateBoundaryDescriptor(&empty, 0) && !RtlCreateBoundaryDescriptor(&odd, 0));
    check("boundary-flags", !RtlCreateBoundaryDescriptor(&name, 2));
    // The size of a SID's entry counts its padding, that of a name's does not.
    check("boundary-sid", IS(RtlAddSIDToBoundaryDescriptor(&b, &world), OK) && b[1] == 2 && b[2] == 56 && b[5] == 14 &&
                              b[8] == 2 && b[9] == 24 && !memcmp(b + 10, &world, 12));
    check("boundary-bad-sid", IS(RtlAddSIDToBoundaryDescriptor(&b, &bad), E_PARAM) && b[1] == 2);
    check("boundary-label", IS(RtlAddIntegrityLabelToBoundaryDescriptor(&b, &low), OK) && b[1] == 3 && b[14] == 3);
    check("boundary-second-label", IS(RtlAddIntegrityLabelToBoundaryDescriptor(&b, &world), (ST)0xC000022A) &&
                                       IS(RtlAddIntegrityLabelToBoundaryDescriptor(&b, &low), (ST)0xC000022A));
    RtlDeleteBoundaryDescriptor(b);
    b = RtlCreateBoundaryDescriptor(&name, 0);
    check("boundary-label-of-a-sid", IS(RtlAddIntegrityLabelToBoundaryDescriptor(&b, &world), OK));
    // No descriptor to add to is not asked: Windows faults.
    RtlDeleteBoundaryDescriptor(b);
}

static GENERIC_MAPPING mapping = {0x120089, 0x120116, 0x1200A0, 0x1F01FF};

static void objects(void) {
    FN(ST, RtlNewSecurityObject, SD, SD, SD *, BOOLEAN, HANDLE, GENERIC_MAPPING *);
    FN(ST, RtlNewSecurityObjectEx, SD, SD, SD *, GUID *, BOOLEAN, ULONG, HANDLE, GENERIC_MAPPING *);
    FN(ST, RtlNewSecurityObjectWithMultipleInheritance, SD, SD, SD *, GUID **, ULONG, BOOLEAN, ULONG, HANDLE,
       GENERIC_MAPPING *);
    FN(ST, RtlNewInstanceSecurityObject, BOOLEAN, BOOLEAN, LUID *, LUID *, SD, SD, SD *, BOOLEAN, HANDLE,
       GENERIC_MAPPING *);
    FN(ST, RtlSetSecurityObject, ULONG, SD, SD *, GENERIC_MAPPING *, HANDLE);
    FN(ST, RtlSetSecurityObjectEx, ULONG, SD, SD *, ULONG, GENERIC_MAPPING *, HANDLE);
    FN(ST, RtlQuerySecurityObject, SD, ULONG, SD, ULONG, ULONG *);
    FN(ST, RtlDeleteSecurityObject, SD *);
    FN(ST, RtlConvertToAutoInheritSecurityObject, SD, SD, SD *, GUID *, BOOLEAN, GENERIC_MAPPING *);
    HANDLE token = NULL;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES, &token);
    union {
        TOKEN_USER u;
        BYTE b[128];
    } user;
    DWORD n;
    GetTokenInformation(token, TokenUser, &user, sizeof user, &n);
    SD o = NULL, parent = parse(L"O:SYG:SYD:(A;OICI;GR;;;CO)(D;CI;0x2;;;WD)(A;;0x4;;;SY)");

    // Nothing given: the token's owner, group and default DACL.
    check("new-of-token", IS(RtlNewSecurityObject(NULL, NULL, &o, FALSE, token, &mapping), OK) &&
                              valid_sd(o) && (o->Control & SE_SELF_RELATIVE) &&
                              owner_of(o) != 0);
    check("new-of-token-control", o->Control == 0x8004);
    ST st = RtlDeleteSecurityObject(&o);
    check("delete", st == OK && o != NULL);
    check("new-no-token", IS(RtlNewSecurityObject(NULL, NULL, &o, FALSE, NULL, &mapping), E_NO_TOKEN));

    // The parent's, on a file and on a directory.
    SD mine = parse(L"O:BAG:BA");
    check("inherit-file", IS(RtlNewSecurityObjectEx(parent, mine, &o, NULL, FALSE, 0x11, token, &mapping), OK) &&
                              is(o, 0, 0, "0:10:120089:544") && is(o, 0, 1, "-") && owner_of(o) == 544 &&
                              (control_of(o) & SE_DACL_AUTO_INHERITED));
    RtlDeleteSecurityObject(&o);
    check("inherit-directory", IS(RtlNewSecurityObjectEx(parent, mine, &o, NULL, TRUE, 0x11, token, &mapping), OK) &&
                                   is(o, 0, 0, "0:10:120089:544") && is(o, 0, 1, "0:1b:80000000:0") &&
                                   is(o, 0, 2, "1:12:2:0") && is(o, 0, 3, "-"));
    RtlDeleteSecurityObject(&o);
    check("inherit-unmarked", IS(RtlNewSecurityObjectEx(parent, mine, &o, NULL, FALSE, 0x10, token, &mapping), OK) &&
                                  is(o, 0, 0, "0:0:120089:544") && !(control_of(o) & SE_DACL_AUTO_INHERITED));
    RtlDeleteSecurityObject(&o);
    SD both = parse(L"O:BAG:BAD:(A;;GW;;;SY)"), closed = parse(L"O:BAG:BAD:P(A;;GW;;;SY)");
    check("inherit-both", IS(RtlNewSecurityObjectEx(parent, both, &o, NULL, FALSE, 0x11, token, &mapping), OK) &&
                              is(o, 0, 0, "0:0:120116:18") && is(o, 0, 1, "0:10:120089:544"));
    RtlDeleteSecurityObject(&o);
    check("inherit-protected", IS(RtlNewSecurityObjectEx(parent, closed, &o, NULL, FALSE, 0x11, token, &mapping), OK) &&
                                   is(o, 0, 0, "0:0:120116:18") && is(o, 0, 1, "-") &&
                                   (control_of(o) & SE_DACL_PROTECTED));
    RtlDeleteSecurityObject(&o);
    check("owner-of-parent", IS(RtlNewSecurityObjectEx(parent, NULL, &o, NULL, FALSE, 0x70, token, &mapping), OK) &&
                                 owner_of(o) == 18);
    RtlDeleteSecurityObject(&o);

    // The checks.
    SD world = parse(L"O:WDG:WD"), audit = parse(L"S:(AU;SA;GA;;;WD)");
    check("owner-checked", IS(RtlNewSecurityObject(NULL, world, &o, FALSE, token, &mapping), E_OWNER));
    check("owner-unchecked", IS(RtlNewSecurityObjectEx(NULL, world, &o, NULL, FALSE, 0x10, token, &mapping), OK));
    RtlDeleteSecurityObject(&o);
    check("sacl-privilege", IS(RtlNewSecurityObject(NULL, audit, &o, FALSE, token, &mapping), E_NOT_HELD));
    HANDLE query_only = NULL;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &query_only);
    check("sacl-query-only", IS(RtlNewSecurityObject(NULL, audit, &o, FALSE, query_only, &mapping), E_NOT_HELD));
    CloseHandle(query_only);
    check("sacl-unchecked", IS(RtlNewSecurityObjectEx(NULL, audit, &o, NULL, FALSE, 0x08, token, &mapping), OK) &&
                                is(o, 1, 0, "2:40:1f01ff:0"));
    RtlDeleteSecurityObject(&o);
    check("unknown-flag", IS(RtlNewSecurityObjectEx(NULL, world, &o, NULL, FALSE, 0x80000010, token, &mapping), OK));
    RtlDeleteSecurityObject(&o);

    // Object entries go to their type, where they are plain ones.
    SD typed = parse(L"O:SYG:SYD:(OA;OICI;0x1;;11111111-1111-1111-1111-111111111111;WD)");
    GUID ours = {0x11111111, 0x1111, 0x1111, {0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11}}, other = {1, 2, 3, {4}};
    check("typed", IS(RtlNewSecurityObjectEx(typed, mine, &o, &ours, FALSE, 0x11, token, &mapping), OK) &&
                       is(o, 0, 0, "0:10:1:0"));
    RtlDeleteSecurityObject(&o);
    check("typed-other", IS(RtlNewSecurityObjectEx(typed, mine, &o, &other, FALSE, 0x11, token, &mapping), OK) &&
                             entry(o, 0, 0)[0] != '5');
    RtlDeleteSecurityObject(&o);
    GUID *types[2] = {&other, &ours};
    check("typed-multiple",
          IS(RtlNewSecurityObjectWithMultipleInheritance(typed, mine, &o, types, 2, FALSE, 0x11, token, &mapping), OK) &&
              is(o, 0, 0, "0:10:1:0"));

    // Changing it.
    SD change = parse(L"O:WDG:WDD:(D;;GW;;;WD)");
    check("set-dacl", IS(RtlSetSecurityObject(DACL_SECURITY_INFORMATION, change, &o, &mapping, token), OK) &&
                          is(o, 0, 0, "1:0:120116:0") && is(o, 0, 1, "-") && owner_of(o) == 544);
    check("set-owner", IS(RtlSetSecurityObject(OWNER_SECURITY_INFORMATION, change, &o, &mapping, token), E_OWNER) &&
                           owner_of(o) == 544);
    // Not E_NO_TOKEN on Windows; which error is not known.
    ST none = RtlSetSecurityObject(OWNER_SECURITY_INFORMATION, change, &o, &mapping, NULL);
    check("set-owner-no-token", none != E_NO_TOKEN);
    observe("set-owner-no-token", (DWORD)none);
    if (none == OK) RtlSetSecurityObjectEx(OWNER_SECURITY_INFORMATION, mine, &o, 8, &mapping, NULL);
    check("set-owner-unchecked",
          IS(RtlSetSecurityObjectEx(OWNER_SECURITY_INFORMATION, change, &o, 8, &mapping, NULL), OK) && owner_of(o) == 0);
    check("set-group-none",
          IS(RtlSetSecurityObject(GROUP_SECURITY_INFORMATION, audit, &o, &mapping, token), E_PRIMARY_GROUP));
    RtlDeleteSecurityObject(&o);
    RtlNewSecurityObjectEx(parent, both, &o, NULL, FALSE, 0x11, token, &mapping);
    check("set-keeps-inherited",
          IS(RtlSetSecurityObjectEx(DACL_SECURITY_INFORMATION, change, &o, 1, &mapping, token), OK) &&
              is(o, 0, 0, "1:0:120116:0") && is(o, 0, 1, "0:10:120089:544") && is(o, 0, 2, "-"));

    // Reading it.
    _Alignas(8) BYTE buf[256];
    ULONG need = 0;
    check("query-size", IS(RtlQuerySecurityObject(o, OWNER_SECURITY_INFORMATION, NULL, 0, &need), E_SMALL) && need == 36);
    check("query", IS(RtlQuerySecurityObject(o, OWNER_SECURITY_INFORMATION, (SD)buf, need, &need), OK) &&
                       owner_of((SD)buf) == 544 && is((SD)buf, 0, 0, "-"));
    RtlDeleteSecurityObject(&o);

    // Which entries came from the parent: they become its own, whole. What
    // else Windows gives for these four was not told (run 52106714478).
    SD plain = parse(L"O:SYG:SYD:(A;;0x2;;;WD)(A;;0x1;;;SY)(A;;0x1;;;WD)"), from = parse(L"O:SYG:SYD:(A;OI;0x3;;;WD)");
    check("convert", IS(RtlConvertToAutoInheritSecurityObject(from, plain, &o, NULL, FALSE, &mapping), OK) &&
                         is(o, 0, 0, "0:0:1:18") && is(o, 0, 1, "0:10:3:0") && !(control_of(o) & SE_DACL_PROTECTED));
    printf("observe convert: %s, %x\n", entry(o, 0, 2), control_of(o));
    RtlDeleteSecurityObject(&o);
    check("convert-none", IS(RtlConvertToAutoInheritSecurityObject(NULL, plain, &o, NULL, FALSE, &mapping), OK) &&
                              is(o, 0, 0, "0:0:2:0"));
    observe("convert-none-control", control_of(o));
    RtlDeleteSecurityObject(&o);
    // An entry with no size in either descriptor.
    BOOLEAN present, defaulted;
    ACL *list = NULL;
    SD broken = parse(L"O:SYG:SYD:(A;OI;0x2;;;WD)(A;OI;0x1;;;SY)");
    NT(ST, RtlGetDaclSecurityDescriptor, SD, BOOLEAN *, ACL **, BOOLEAN *)(broken, &present, &list, &defaulted);
    ((ACE_HEADER *)((BYTE *)(list + 1) + 20))->AceSize = 0;
    SD untouched = o = (SD)&mapping;
    observe("convert-malformed", (DWORD)RtlConvertToAutoInheritSecurityObject(from, broken, &o, NULL, FALSE, &mapping));
    observe("convert-malformed-parent",
            (DWORD)RtlConvertToAutoInheritSecurityObject(broken, plain, &o, NULL, FALSE, &mapping));
    observe("convert-malformed-untouched", o == untouched);

    LUID before = {0, 0}, after = {0, 0};
    check("new-instance",
          IS(RtlNewInstanceSecurityObject(TRUE, TRUE, &before, &after, parent, NULL, &o, FALSE, token, &mapping), OK) &&
              valid_sd(o) && owner_of(o) != 0 && after.LowPart != 0);
    RtlDeleteSecurityObject(&o);
    o = (SD)&mapping;
    check("same-instance",
          IS(RtlNewInstanceSecurityObject(FALSE, FALSE, &after, &before, parent, NULL, &o, FALSE, token, &mapping), OK) &&
              o == NULL && before.LowPart == after.LowPart);
    CloseHandle(token);
}

static void ace_data(void) {
    struct {
        UCHAR type, inherit, flags;
        ACCESS_MASK mask;
        PSID *sid;
    } data[3];
    FN(ST, RtlCreateAndSetSD, void *, ULONG, PSID, PSID, SD *);
    FN(ST, RtlCreateUserSecurityObject, void *, ULONG, PSID, PSID, BOOLEAN, GENERIC_MAPPING *, SD *);
    FN(BOOLEAN, RtlFreeHeap, HANDLE, ULONG, void *);
    AnySid world = sid_of(1, 1, 0, 0, 0), system = sid_of(5, 1, 18, 0, 0), admins = sid_of(5, 2, 32, 544, 0);
    PSID w = &world, s = &system;
    memset(data, 0, sizeof data);
    data[0].mask = GENERIC_ALL;
    data[0].sid = &s;
    data[1].type = 1;
    data[1].inherit = 3;
    data[1].mask = 2;
    data[1].sid = &w;
    data[2].type = 5;
    data[2].sid = &w;
    SD o = NULL;
    check("ace-data", IS(RtlCreateAndSetSD(data, 2, &admins, NULL, &o), OK) && is(o, 0, 0, "0:0:10000000:18") &&
                          is(o, 0, 1, "1:3:2:0") && is(o, 0, 2, "-") && owner_of(o) == 544);
    RtlFreeHeap(GetProcessHeap(), 0, o);
    observe("ace-data-type-5", (DWORD)RtlCreateAndSetSD(data, 3, &admins, NULL, &o));
    HANDLE token = NULL;
    union {
        TOKEN_USER u;
        BYTE b[128];
    } user;
    DWORD n;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
    GetTokenInformation(token, TokenUser, &user, sizeof user, &n);
    CloseHandle(token);
    check("user-object", IS(RtlCreateUserSecurityObject(data, 1, user.u.User.Sid, &system, FALSE, &mapping, &o), OK) &&
                             is(o, 0, 0, "0:0:1f01ff:18"));
    RtlFreeHeap(GetProcessHeap(), 0, o);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    descriptors();
    boundaries();
    objects();
    ace_data();
    return fails != 0;
}
