// level: crt
// link: advapi32
//
// M11, D1281, self-checking (D49, oracle = no): where inherited entries come
// from, and access lists set over a tree of files and of keys, by Learn's
// contracts of GetInheritanceSource, FreeInheritedFromArray and
// TreeSet/TreeResetNamedSecurityInfo. "observe" lines are inferred rules for
// a native run. D1282, D1284: what links in a tree lead to stays as it is,
// also when a link takes a container's place during the call. Run 52106714478
// (D1417) got as far as `creators`, where this program had no right to make
// its file and crashed: nothing from there on is confirmed.
#include "m11_b_p08.h"

#define TOP L"m11_b_p08_tree.tmp"
#define DACL DACL_SECURITY_INFORMATION

static void file(const WCHAR *name) {
    CloseHandle(CreateFileW(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
}

static ACL *dacl_of(PSECURITY_DESCRIPTOR sd) {
    BOOL present, defaulted;
    ACL *a = NULL;
    GetSecurityDescriptorDacl(sd, &present, &a, &defaulted);
    return a;
}

static WCHAR *text_of(const WCHAR *name, SE_OBJECT_TYPE type) {
    static WCHAR out[512];
    PSECURITY_DESCRIPTOR sd = NULL;
    WCHAR *s = NULL;
    out[0] = 0;
    if (GetNamedSecurityInfoW((WCHAR *)name, type, DACL, NULL, NULL, NULL, NULL, &sd) == 0 &&
        ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, SDDL_REVISION_1, DACL, &s, NULL))
        lstrcpynW(out, s, 512);
    LocalFree(s);
    LocalFree(sd);
    return out;
}

/// Did `e`, a GetInheritanceSource's, fill the `count` entries of `from`? If
/// not, they are emptied: FreeInheritedFromArray must see no old bytes.
static int filled(DWORD e, INHERITED_FROMW *from, int count) {
    if (e) printf("  error %lu\n", e), memset(from, 0, count * sizeof *from);
    return e == 0;
}

/// The entries of `name`'s access list are `want`, whatever its flags.
static int entries_are(const WCHAR *name, SE_OBJECT_TYPE type, const WCHAR *want) {
    WCHAR *have = wcschr(text_of(name, type), L'(');
    return (have && !wcscmp(have, want)) || (printf("  %ls: %ls\n", name, have ? have : L"none"), 0);
}

static struct {
    int calls, set, failed;
    WCHAR last[MAX_PATH];
    PROG_INVOKE_SETTING next;
    const WCHAR *remove; // the directory to take away once told of it
    const WCHAR *at;     // once told of a name that ends so, call `swap`
    void (*swap)(void);
    int swapped, no_more; // `no_more`: ask for no more calls when first called
} seen;

/// `__stdcall`, as Windows calls it: the same program with the SDK's own
/// declaration, which is `__cdecl`, crashed in 32 bits.
static VOID WINAPI progress(LPWSTR name, DWORD status, PPROG_INVOKE_SETTING setting, PVOID args, WINBOOL set) {
    seen.calls++;
    seen.set += set && !status && args == &seen;
    seen.failed += status != 0;
    lstrcpynW(seen.last, name, MAX_PATH);
    if (seen.next)
        *setting = seen.next;
    if (seen.remove && wcsstr(name, seen.remove))
        RemoveDirectoryW(name);
    size_t n = wcslen(name), m = seen.at ? wcslen(seen.at) : n + 1;
    if (!seen.swapped && m <= n && !wcscmp(name + n - m, seen.at)) {
        seen.swapped = 1;
        seen.swap();
    }
    if (seen.no_more)
        *setting = ProgressInvokeNever;
}

#define PROGRESS ((FN_PROGRESS)(void *)progress)

static void reset_seen(PROG_INVOKE_SETTING next) {
    memset(&seen, 0, sizeof seen);
    seen.next = next;
}

static DWORD set_dacl(const WCHAR *name, SE_OBJECT_TYPE type, const WCHAR *text, DWORD how) {
    PSECURITY_DESCRIPTOR sd = parse(text);
    DWORD e = SetNamedSecurityInfoW((WCHAR *)name, type, DACL | how, NULL, NULL, dacl_of(sd), NULL);
    LocalFree(sd);
    return e;
}

static void files(void) {
    WCHAR top[] = TOP, leaf[] = TOP L"\\in\\leaf";
    CreateDirectoryW(top, NULL);
    CreateDirectoryW(TOP L"\\in", NULL);
    file(leaf);
    file(TOP L"\\other");
    PSECURITY_DESCRIPTOR sd = parse(L"D:P(A;OICI;FA;;;WD)(A;OICI;FR;;;BU)");
    reset_seen(0);
    check("tree-set", TreeSetNamedSecurityInfoW(top, SE_FILE_OBJECT, DACL | PROTECTED_DACL_SECURITY_INFORMATION, NULL, NULL, dacl_of(sd), NULL,
                                                TREE_SEC_INFO_RESET, PROGRESS, ProgressInvokeEveryObject, &seen) == 0);
    // Not so on Windows for a reset, for a reason not seen; `pre-post` is.
    observe("tree-told-of-each", seen.calls == 4 && seen.set == 4 && seen.failed == 0);
    check("tree-top", entries_are(top, SE_FILE_OBJECT, L"(A;OICI;FA;;;WD)(A;OICI;FR;;;BU)"));
    check("tree-container", entries_are(TOP L"\\in", SE_FILE_OBJECT, L"(A;OICIID;FA;;;WD)(A;OICIID;FR;;;BU)"));
    check("tree-leaf", entries_are(leaf, SE_FILE_OBJECT, L"(A;ID;FA;;;WD)(A;ID;FR;;;BU)"));

    // The inherited entries of the leaf: two levels up, and one of its own.
    check("leaf-set", set_dacl(leaf, SE_FILE_OBJECT, L"D:(A;;0x1;;;SY)", UNPROTECTED_DACL_SECURITY_INFORMATION) == 0);
    check("inner-set", set_dacl(TOP L"\\in", SE_FILE_OBJECT, L"D:(A;OI;FW;;;SY)", UNPROTECTED_DACL_SECURITY_INFORMATION) == 0);
    check("leaf-again", set_dacl(leaf, SE_FILE_OBJECT, L"D:(A;;0x1;;;SY)", UNPROTECTED_DACL_SECURITY_INFORMATION) == 0);
    GENERIC_MAPPING mapping = {FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_GENERIC_EXECUTE, FILE_ALL_ACCESS};
    PSECURITY_DESCRIPTOR leaf_sd = NULL;
    ACL *acl = NULL;
    GetNamedSecurityInfoW(leaf, SE_FILE_OBJECT, DACL, NULL, NULL, &acl, NULL, &leaf_sd);
    INHERITED_FROMW from[8];
    INHERITED_FROMA from_a[8];
    memset(from, 0xCC, sizeof from);
    check("source", filled(GetInheritanceSourceW(leaf, SE_FILE_OBJECT, DACL, FALSE, NULL, 0, acl, NULL, &mapping, from), from, 8));
    check("source-count", acl->AceCount == 4);
    if (acl->AceCount != 4) memset(from, 0, sizeof from);
    check("source-own", from[0].GenerationGap == 0 && from[0].AncestorName == NULL);
    WCHAR *slash = from[1].AncestorName ? wcsrchr(from[1].AncestorName, L'\\') : NULL;
    // Windows' names had another end than the directories' (inferred: a
    // backslash).
    observe("source-parent", from[1].GenerationGap == 1 && slash && !slash[1]);
    slash = from[3].AncestorName ? wcsrchr(from[3].AncestorName, L'\\') : NULL;
    observe("source-grandparent", from[2].GenerationGap == 2 && from[3].GenerationGap == 2 && slash && !slash[1]);
    check("source-free", FreeInheritedFromArray(from, 4, NULL) == 0);
    char leaf_a[] = "m11_b_p08_tree.tmp\\in\\leaf";
    // Windows has no ANSI forms.
    check("source-a", GetInheritanceSourceA(leaf_a, SE_FILE_OBJECT, DACL, FALSE, NULL, 0, acl, NULL, &mapping, from_a) ==
                          ERROR_CALL_NOT_IMPLEMENTED);
    // An entry marked inherited that no container holds (Learn: -1, NULL).
    PSECURITY_DESCRIPTOR stray = parse(L"D:(A;ID;0x40;;;S-1-5-21-1-2-3-4)");
    check("source-unknown", GetInheritanceSourceW(leaf, SE_FILE_OBJECT, DACL, FALSE, NULL, 0, dacl_of(stray), NULL, &mapping, from) == 0 &&
                                from[0].GenerationGap == -1 && from[0].AncestorName == NULL);
    LocalFree(stray);
    LocalFree(leaf_sd);

    // Explicit entries below the root stay, or go.
    PSECURITY_DESCRIPTOR everyone = parse(L"D:P(A;OICI;FA;;;WD)");
    check("keep", TreeResetNamedSecurityInfoW(top, SE_FILE_OBJECT, DACL | PROTECTED_DACL_SECURITY_INFORMATION, NULL, NULL, dacl_of(everyone), NULL, TRUE,
                                              NULL, ProgressInvokeNever, NULL) == 0);
    check("keep-leaf", entries_are(leaf, SE_FILE_OBJECT, L"(A;;CC;;;SY)(A;ID;FW;;;SY)(A;ID;FA;;;WD)"));
    check("keep-container", entries_are(TOP L"\\in", SE_FILE_OBJECT, L"(A;OI;FW;;;SY)(A;OICIID;FA;;;WD)"));
    char top_a[] = "m11_b_p08_tree.tmp";
    check("reset-a", TreeResetNamedSecurityInfoA(top_a, SE_FILE_OBJECT, DACL | PROTECTED_DACL_SECURITY_INFORMATION, NULL, NULL, dacl_of(everyone), NULL,
                                                 FALSE, NULL, ProgressInvokeNever, NULL) != 0);
    check("reset-a-leaf", entries_are(leaf, SE_FILE_OBJECT, L"(A;;CC;;;SY)(A;ID;FW;;;SY)(A;ID;FA;;;WD)"));
    check("reset", TreeResetNamedSecurityInfoW(top, SE_FILE_OBJECT, DACL | PROTECTED_DACL_SECURITY_INFORMATION, NULL, NULL, dacl_of(everyone), NULL,
                                               FALSE, NULL, ProgressInvokeNever, NULL) == 0);
    check("reset-leaf", entries_are(leaf, SE_FILE_OBJECT, L"(A;ID;FA;;;WD)"));

    // The settings of the progress function.
    reset_seen(0);
    check("set-a", TreeSetNamedSecurityInfoA(top_a, SE_FILE_OBJECT, DACL, NULL, NULL, dacl_of(everyone), NULL, TREE_SEC_INFO_SET,
                                             PROGRESS, ProgressInvokeOnError, &seen) != 0 && seen.calls == 0);
    check("on-error-silent", TreeSetNamedSecurityInfoW(top, SE_FILE_OBJECT, DACL, NULL, NULL, dacl_of(everyone), NULL,
                                                       TREE_SEC_INFO_SET, PROGRESS, ProgressInvokeOnError, &seen) == 0 && seen.calls == 0);
    TreeSetNamedSecurityInfoW(top, SE_FILE_OBJECT, DACL, NULL, NULL, dacl_of(everyone), NULL, TREE_SEC_INFO_SET, PROGRESS,
                              ProgressInvokePrePostError, &seen);
    check("pre-post", seen.calls == 8 && seen.set == 4);
    reset_seen(ProgressCancelOperation);
    DWORD e = TreeSetNamedSecurityInfoW(top, SE_FILE_OBJECT, DACL, NULL, NULL, dacl_of(everyone), NULL, TREE_SEC_INFO_SET,
                                        PROGRESS, ProgressInvokeEveryObject, &seen);
    check("cancelled", seen.calls == 1 && e == ERROR_ACCESS_DENIED);
    reset_seen(0);
    WCHAR none[] = L"m11_b_p08_none.tmp";
    check("no-root", TreeSetNamedSecurityInfoW(none, SE_FILE_OBJECT, DACL, NULL, NULL, dacl_of(everyone), NULL, TREE_SEC_INFO_SET,
                                               PROGRESS, ProgressInvokeOnError, &seen) == ERROR_FILE_NOT_FOUND);
    observe("no-root-calls", seen.calls);
    check("null-dacl", TreeSetNamedSecurityInfoW(top, SE_FILE_OBJECT, DACL, NULL, NULL, NULL, NULL, TREE_SEC_INFO_SET, NULL,
                                                 ProgressInvokeNever, NULL) != 0);
    LocalFree(everyone);
    LocalFree(sd);
    DeleteFileW(leaf);
    DeleteFileW(TOP L"\\other");
    RemoveDirectoryW(TOP L"\\in");
    RemoveDirectoryW(top);
}

/// An entry CREATOR OWNER stood for is the owner's: another trustee's entry
/// with the same rights comes from further up.
static void creators(void) {
    WCHAR leaf[] = TOP L"\\in\\leaf";
    CreateDirectoryW(TOP, NULL);
    CreateDirectoryW(TOP L"\\in", NULL);
    set_dacl(TOP, SE_FILE_OBJECT, L"D:(A;OICI;FR;;;SY)", PROTECTED_DACL_SECURITY_INFORMATION);
    // The entry for Everyone lets this program make the file.
    set_dacl(TOP L"\\in", SE_FILE_OBJECT, L"D:(A;;FA;;;WD)(A;OICIIO;FR;;;CO)", UNPROTECTED_DACL_SECURITY_INFORMATION);
    file(leaf);
    GENERIC_MAPPING mapping = {FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_GENERIC_EXECUTE, FILE_ALL_ACCESS};
    INHERITED_FROMW from[16];
    PSECURITY_DESCRIPTOR sd = NULL;
    PSID owner = NULL;
    ACL *acl = NULL;
    GetNamedSecurityInfoW(leaf, SE_FILE_OBJECT, DACL | OWNER_SECURITY_INFORMATION, &owner, NULL, &acl, NULL, &sd);
    int two = acl && acl->AceCount == 2;
    check("creator-entries", two);
    memset(from, 0, sizeof from);
    check("creator-source", two && filled(GetInheritanceSourceW(leaf, SE_FILE_OBJECT, DACL, FALSE, NULL, 0, acl, NULL, &mapping, from),
                                          from, 16));
    for (DWORD i = 0; two && i < 2; i++) {
        ACCESS_ALLOWED_ACE *ace;
        GetAce(acl, i, (void **)&ace);
        int owners = EqualSid(&ace->SidStart, owner);
        check(owners ? "creator-owner" : "creator-other", from[i].GenerationGap == (owners ? 1 : 2));
    }
    FreeInheritedFromArray(from, 2, NULL);
    LocalFree(sd);
    DeleteFileW(leaf);
    RemoveDirectoryW(TOP L"\\in");
    RemoveDirectoryW(TOP);
}

/// What a tree does with an object that goes away, and with settings that
/// do not say when to call (all inferred): each call ends.
static void trouble(void) {
    WCHAR top[] = TOP;
    PSECURITY_DESCRIPTOR sd = parse(L"D:P(A;OICI;FA;;;WD)");
    CreateDirectoryW(top, NULL);
    CreateDirectoryW(TOP L"\\in", NULL);
#define TREE(setting) TreeSetNamedSecurityInfoW(top, SE_FILE_OBJECT, DACL, NULL, NULL, dacl_of(sd), NULL, TREE_SEC_INFO_SET, PROGRESS, setting, &seen)
    reset_seen(0);
    DWORD e = TREE(ProgressRetryOperation);
    check("retry-first-ends", seen.calls <= 2);
    observe("retry-first", e);
    reset_seen(ProgressRetryOperation);
    e = TREE(ProgressInvokePrePostError);
    check("retry-of-success-ends", e == 0 && seen.calls == 4 && seen.failed == 0);
    reset_seen(0);
    seen.no_more = 1;
    check("no-more-calls", TREE(ProgressInvokePrePostError) == 0 && seen.calls == 1);
    reset_seen(0);
    seen.remove = L"\\in";
    check("gone-object", TREE(ProgressInvokeEveryObject) == 0 && seen.calls == 3 && seen.failed == 1);
    reset_seen(0);
    seen.remove = TOP;
    check("gone-root", TREE(ProgressInvokeEveryObject) == ERROR_FILE_NOT_FOUND && seen.calls == 2 && seen.failed == 1);
    LocalFree(sd);
}

/// Links in the tree lead out of it and round in it: what they lead to stays
/// as it is, and each is one object.
static void links(void) {
#define OUTSIDE L"m11_b_p08_outside.tmp"
    static const WCHAR KEPT[] = L"(A;OICI;FR;;;SY)";
    WCHAR top[] = TOP;
    CreateDirectoryW(top, NULL);
    CreateDirectoryW(OUTSIDE, NULL);
    file(TOP L"\\own");
    file(OUTSIDE L"\\f");
    set_dacl(OUTSIDE, SE_FILE_OBJECT, L"D:(A;OICI;FR;;;SY)", PROTECTED_DACL_SECURITY_INFORMATION);
    set_dacl(OUTSIDE L"\\f", SE_FILE_OBJECT, L"D:(A;OICI;FR;;;SY)", PROTECTED_DACL_SECURITY_INFORMATION);
    links_allowed(1);
    check("links", symbolic_link(TOP L"\\directory", L"..\\" OUTSIDE, SYMBOLIC_LINK_FLAG_DIRECTORY) &&
                       symbolic_link(TOP L"\\file", L"..\\" OUTSIDE L"\\f", 0) &&
                       symbolic_link(TOP L"\\loop", L"..\\" TOP, SYMBOLIC_LINK_FLAG_DIRECTORY));
    links_allowed(0);
    PSECURITY_DESCRIPTOR sd = parse(L"D:P(A;OICI;FA;;;WD)");
    for (int keep = 0; keep < 2; keep++) {
        reset_seen(0);
        check("links-tree", TreeResetNamedSecurityInfoW(top, SE_FILE_OBJECT, DACL | PROTECTED_DACL_SECURITY_INFORMATION, NULL, NULL,
                                                        dacl_of(sd), NULL, keep, PROGRESS, ProgressInvokeEveryObject, &seen) == 0);
        check("links-once-each", seen.calls == 5 && seen.set + seen.failed == 5);
        observe("links-not-set", seen.failed);
        check("links-own", entries_are(TOP L"\\own", SE_FILE_OBJECT, L"(A;ID;FA;;;WD)"));
        check("links-directory-kept", entries_are(OUTSIDE, SE_FILE_OBJECT, KEPT));
        check("links-file-kept", entries_are(OUTSIDE L"\\f", SE_FILE_OBJECT, KEPT));
    }
    LocalFree(sd);
    RemoveDirectoryW(TOP L"\\directory");
    RemoveDirectoryW(TOP L"\\loop");
    DeleteFileW(TOP L"\\file");
    DeleteFileW(TOP L"\\own");
    DeleteFileW(OUTSIDE L"\\f");
    RemoveDirectoryW(OUTSIDE);
    RemoveDirectoryW(top);
}

static int moved, linked;

static void swap_directory(void) {
    moved = MoveFileW(TOP L"\\in", TOP L"\\moved");
    linked = symbolic_link(TOP L"\\in", L"..\\" OUTSIDE, SYMBOLIC_LINK_FLAG_DIRECTORY);
}

/// A link to a directory with files of the same names takes a directory's
/// place, when the program is told of the directory or of its first file.
static void races(void) {
    static const WCHAR *const AT[] = {L"\\in", L"\\in\\a"};
    static const WCHAR KEPT[] = L"(A;OICI;FR;;;SY)";
    WCHAR top[] = TOP;
    PSECURITY_DESCRIPTOR sd = parse(L"D:P(A;OICI;FA;;;WD)");
    links_allowed(1);
    for (int i = 0; i < 2; i++) {
        CreateDirectoryW(top, NULL);
        CreateDirectoryW(TOP L"\\in", NULL);
        CreateDirectoryW(OUTSIDE, NULL);
        file(TOP L"\\in\\a");
        file(TOP L"\\in\\b");
        file(OUTSIDE L"\\a");
        file(OUTSIDE L"\\b");
        set_dacl(OUTSIDE, SE_FILE_OBJECT, L"D:(A;OICI;FR;;;SY)", PROTECTED_DACL_SECURITY_INFORMATION);
        set_dacl(OUTSIDE L"\\a", SE_FILE_OBJECT, L"D:(A;OICI;FR;;;SY)", PROTECTED_DACL_SECURITY_INFORMATION);
        set_dacl(OUTSIDE L"\\b", SE_FILE_OBJECT, L"D:(A;OICI;FR;;;SY)", PROTECTED_DACL_SECURITY_INFORMATION);
        reset_seen(0);
        seen.at = AT[i];
        seen.swap = swap_directory;
        check("race-tree", TreeResetNamedSecurityInfoW(top, SE_FILE_OBJECT, DACL | PROTECTED_DACL_SECURITY_INFORMATION, NULL, NULL,
                                                       dacl_of(sd), NULL, FALSE, PROGRESS, ProgressInvokeEveryObject, &seen) == 0);
        check("race-swapped", seen.swapped && moved && linked);
        check("race-told", seen.failed >= 1);
        check("race-directory-kept", entries_are(OUTSIDE, SE_FILE_OBJECT, KEPT));
        check("race-first-kept", entries_are(OUTSIDE L"\\a", SE_FILE_OBJECT, KEPT));
        check("race-second-kept", entries_are(OUTSIDE L"\\b", SE_FILE_OBJECT, KEPT));
        RemoveDirectoryW(TOP L"\\in");
        DeleteFileW(TOP L"\\moved\\a");
        DeleteFileW(TOP L"\\moved\\b");
        RemoveDirectoryW(TOP L"\\moved");
        DeleteFileW(OUTSIDE L"\\a");
        DeleteFileW(OUTSIDE L"\\b");
        RemoveDirectoryW(OUTSIDE);
        check("race-clean", RemoveDirectoryW(top));
    }
    links_allowed(0);
    LocalFree(sd);
}

/// Names a Win32 path cannot say, which lose the dots and spaces at their
/// end (Learn, "Naming Files, Paths, and Namespaces"): `...` in a directory
/// is that directory.
static void dots(void) {
    static const WCHAR *const NAMES[] = {L"...", L" ", L"x."};
    WCHAR top[] = TOP, full[MAX_PATH], name[MAX_PATH + 16];
    CreateDirectoryW(top, NULL);
    file(TOP L"\\x");
    lstrcpyW(full, L"\\\\?\\");
    GetFullPathNameW(top, MAX_PATH - 4, full + 4, NULL);
    for (int i = 0; i < 3; i++) {
        swprintf(name, MAX_PATH + 16, L"%ls\\%ls", full, NAMES[i]);
        file(name);
        check("dots-made", GetFileAttributesW(name) != INVALID_FILE_ATTRIBUTES);
        set_dacl(name, SE_FILE_OBJECT, L"D:(A;;FR;;;SY)", PROTECTED_DACL_SECURITY_INFORMATION);
    }
    PSECURITY_DESCRIPTOR sd = parse(L"D:P(A;OICI;FA;;;WD)");
    for (int literal = 0; literal < 2; literal++) {
        reset_seen(0);
        check("dots-tree", TreeResetNamedSecurityInfoW(literal ? full : top, SE_FILE_OBJECT, DACL | PROTECTED_DACL_SECURITY_INFORMATION,
                                                       NULL, NULL, dacl_of(sd), NULL, FALSE, PROGRESS, ProgressInvokeEveryObject,
                                                       &seen) == 0);
        check("dots-told", seen.calls == 5 && seen.failed == (literal ? 0 : 3));
        check("dots-directory", entries_are(top, SE_FILE_OBJECT, L"(A;OICI;FA;;;WD)"));
        check("dots-plain", entries_are(TOP L"\\x", SE_FILE_OBJECT, L"(A;ID;FA;;;WD)"));
        for (int i = 0; i < 3; i++) {
            swprintf(name, MAX_PATH + 16, L"%ls\\%ls", full, NAMES[i]);
            check("dots-named", entries_are(name, SE_FILE_OBJECT, literal ? L"(A;ID;FA;;;WD)" : L"(A;;FR;;;SY)"));
        }
    }
    LocalFree(sd);
    for (int i = 0; i < 3; i++) {
        swprintf(name, MAX_PATH + 16, L"%ls\\%ls", full, NAMES[i]);
        DeleteFileW(name);
    }
    DeleteFileW(TOP L"\\x");
    check("dots-clean", RemoveDirectoryW(top));
}

static WCHAR key_target[256];
static HKEY key_link_made;

static LONG make_key_link(const WCHAR *name) {
    LONG e = RegCreateKeyExW(HKEY_CURRENT_USER, name, 0, NULL, REG_OPTION_CREATE_LINK | REG_OPTION_VOLATILE,
                             KEY_ALL_ACCESS | KEY_CREATE_LINK, NULL, &key_link_made, NULL);
    return e ? e : RegSetValueExW(key_link_made, L"SymbolicLinkValue", 0, REG_LINK, (BYTE *)key_target, wcslen(key_target) * sizeof(WCHAR));
}

static int delete_key_link(void) {
    typedef LONG(WINAPI * Delete)(HANDLE);
    Delete delete_key = (Delete)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtDeleteKey");
    int gone = delete_key(key_link_made) == 0;
    RegCloseKey(key_link_made);
    return gone;
}

static void swap_key(void) {
    moved = RegRenameKey(HKEY_CURRENT_USER, L"Software\\m11_b_p08_tree\\in", L"moved") == 0;
    linked = make_key_link(L"Software\\m11_b_p08_tree\\in") == 0;
}

/// [`races`] with keys, whose link leads to `outside`.
static void key_races(WCHAR *top, WCHAR *outside) {
    static const WCHAR *const AT[] = {L"\\in", L"\\in\\a"};
    static const WCHAR KEPT[] = L"(A;CI;KR;;;SY)";
    PSECURITY_DESCRIPTOR sd = parse(L"D:P(A;CI;KA;;;WD)");
    WCHAR sub[128];
    HKEY k;
    for (int i = 0; i < 2; i++) {
        for (int j = 0; j < 4; j++) {
            swprintf(sub, 128, L"Software\\%ls\\%ls", j < 2 ? L"m11_b_p08_tree\\in" : L"m11_b_p08_outside", j & 1 ? L"b" : L"a");
            RegCreateKeyW(HKEY_CURRENT_USER, sub, &k);
            RegCloseKey(k);
            if (j >= 2) {
                swprintf(sub, 128, L"%ls\\%ls", outside, j & 1 ? L"b" : L"a");
                set_dacl(sub, SE_REGISTRY_KEY, L"D:(A;CI;KR;;;SY)", PROTECTED_DACL_SECURITY_INFORMATION);
            }
        }
        reset_seen(0);
        seen.at = AT[i];
        seen.swap = swap_key;
        check("key-race-tree", TreeResetNamedSecurityInfoW(top, SE_REGISTRY_KEY, DACL | PROTECTED_DACL_SECURITY_INFORMATION, NULL, NULL,
                                                           dacl_of(sd), NULL, FALSE, PROGRESS, ProgressInvokeEveryObject, &seen) == 0);
        check("key-race-swapped", seen.swapped && moved && linked);
        for (int j = 0; j < 2; j++) {
            swprintf(sub, 128, L"%ls\\%ls", outside, j ? L"b" : L"a");
            check("key-race-kept", entries_are(sub, SE_REGISTRY_KEY, KEPT));
        }
        check("key-race-clean", delete_key_link() && RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\m11_b_p08_tree") == 0);
    }
    LocalFree(sd);
}

/// The same with a link key.
static void key_links(void) {
    WCHAR top[] = L"CURRENT_USER\\Software\\m11_b_p08_tree", *user = NULL;
    WCHAR outside[] = L"CURRENT_USER\\Software\\m11_b_p08_outside";
    _Alignas(8) BYTE room[256];
    HANDLE token = NULL;
    HKEY k = NULL;
    DWORD n;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
    GetTokenInformation(token, TokenUser, room, sizeof room, &n);
    CloseHandle(token);
    ConvertSidToStringSidW(((TOKEN_USER *)room)->User.Sid, &user);
    swprintf(key_target, 256, L"\\Registry\\User\\%ls\\Software\\m11_b_p08_outside", user);
    LocalFree(user);
    RegCreateKeyW(HKEY_CURRENT_USER, L"Software\\m11_b_p08_outside\\sub", &k);
    RegCloseKey(k);
    set_dacl(outside, SE_REGISTRY_KEY, L"D:(A;CI;KR;;;SY)", PROTECTED_DACL_SECURITY_INFORMATION);
    RegCreateKeyW(HKEY_CURRENT_USER, L"Software\\m11_b_p08_tree", &k);
    RegCloseKey(k);
    check("key-link", make_key_link(L"Software\\m11_b_p08_tree\\link") == 0);
    PSECURITY_DESCRIPTOR sd = parse(L"D:P(A;CI;KA;;;WD)");
    reset_seen(0);
    check("key-link-tree", TreeResetNamedSecurityInfoW(top, SE_REGISTRY_KEY, DACL | PROTECTED_DACL_SECURITY_INFORMATION, NULL, NULL,
                                                       dacl_of(sd), NULL, FALSE, PROGRESS, ProgressInvokeEveryObject, &seen) == 0);
    check("key-link-once", seen.calls == 2 && seen.set == 2);
    check("key-link-kept", entries_are(outside, SE_REGISTRY_KEY, L"(A;CI;KR;;;SY)"));
    LocalFree(sd);
    check("key-link-gone", delete_key_link());
    key_races(top, outside);
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\m11_b_p08_outside");
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\m11_b_p08_tree");
}

static void keys(void) {
    WCHAR top[] = L"CURRENT_USER\\Software\\m11_b_p08_tree";
    WCHAR leaf[] = L"CURRENT_USER\\Software\\m11_b_p08_tree\\a\\b";
    HKEY k;
    RegCreateKeyW(HKEY_CURRENT_USER, L"Software\\m11_b_p08_tree\\a\\b", &k);
    RegCloseKey(k);
    PSECURITY_DESCRIPTOR sd = parse(L"D:P(A;CI;KA;;;WD)");
    reset_seen(0);
    check("keys-set", TreeSetNamedSecurityInfoW(top, SE_REGISTRY_KEY, DACL | PROTECTED_DACL_SECURITY_INFORMATION, NULL, NULL, dacl_of(sd), NULL,
                                                TREE_SEC_INFO_RESET, PROGRESS, ProgressInvokeEveryObject, &seen) == 0 &&
                          seen.calls == 3 && seen.set == 3);
    check("keys-leaf", entries_are(leaf, SE_REGISTRY_KEY, L"(A;CIID;KA;;;WD)"));
    GENERIC_MAPPING mapping = {KEY_READ, KEY_WRITE, KEY_EXECUTE, KEY_ALL_ACCESS};
    INHERITED_FROMW from[16] = {0};
    PSECURITY_DESCRIPTOR leaf_sd = NULL;
    ACL *acl = NULL;
    GetNamedSecurityInfoW(leaf, SE_REGISTRY_KEY, DACL, NULL, NULL, &acl, NULL, &leaf_sd);
    check("keys-source", acl->AceCount == 1 &&
                             filled(GetInheritanceSourceW(leaf, SE_REGISTRY_KEY, DACL, TRUE, NULL, 0, acl, NULL, &mapping, from), from, 16) &&
                             from[0].GenerationGap == 2);
    if (from[0].AncestorName)
        printf("observe keys-source-name: %ls\n", from[0].AncestorName);
    FreeInheritedFromArray(from, 1, NULL);
    LocalFree(leaf_sd);
    LocalFree(sd);
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\m11_b_p08_tree");
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    files();
    creators();
    trouble();
    links();
    races();
    dots();
    keys();
    key_links();
    return finish();
}
