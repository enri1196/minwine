// level: crt
// link: advapi32
// cflags: -fms-extensions
//
// M11, D1447: kernelbase's registry functions, where a value or a predefined key changes
// while it is used, where a text is longer in UTF-8 than in units and where a pointer is
// bad. Both widths (the 32-bit program, m11_wow64_kernelbase_registry.c, includes this
// file).
//
// Asked of Windows too:
//   check K-names     names of keys and values that are too long
//   check K-utf8      names and texts in UTF-8, longer in bytes than in units
//   check K-grow      a value that grows while RegGetValueA reads it
//   check K-self      a tree that is copied below itself
//   check K-answers   what the functions say of odd arguments
//   check K-more      sizes and copies that the first run left open
// minwine's own:
//   check K-override  a predefined key that is replaced while it is used
//   check K-count     a list of values that is said to be longer than memory
//   check L-registry  what stays open or allocated when a pointer is bad
#include "edges.h"

static volatile LONG stop;
#define PATH L"Software\\m11-kernelbase-registry"
static HKEY key;
static void fresh_with(DWORD options) {
    RegDeleteTreeW(HKEY_CURRENT_USER, PATH);
    check(!RegCreateKeyExW(HKEY_CURRENT_USER, PATH, 0, L"class", options, KEY_ALL_ACCESS, NULL, &key, NULL), "a key");
}
static void fresh(void) { fresh_with(REG_OPTION_VOLATILE); }
static void gone(void) {
    RegCloseKey(key);
    RegDeleteTreeW(HKEY_CURRENT_USER, PATH);
}

// What a function returned, or its exception; the last error stays as it is.
#define SAY_KEY(what, call)                                                  \
    do {                                                                     \
        DWORD c_ = 0;                                                        \
        LSTATUS r_ = -1;                                                     \
        SetLastError(777);                                                   \
        FAULT_CODE(c_, r_ = (call));                                         \
        DWORD e_ = GetLastError();                                           \
        if (c_)                                                              \
            printf("%s: exception 0x%lX\n", what, c_);                       \
        else                                                                 \
            printf("%s: %ld%s\n", what, r_, e_ == 777 ? "" : ", the last error changed"); \
    } while (0)

// ------------------------------------------------------------ names

static WCHAR longest[66000];
static char longest_a[66000];
static const WCHAR *name_of(DWORD n) {
    wmemset(longest, L'n', n), longest[n] = 0;
    return longest;
}
static const char *name_of_a(DWORD n) {
    memset(longest_a, 'n', n), longest_a[n] = 0;
    return longest_a;
}
static void k_names(void) {
    static const DWORD values[] = {16383, 16384, 32766, 32767, 32768, 32769, 65535};
    static const DWORD keys[] = {255, 256, 32767, 32768, 32769};
    char what[100];
    fresh();
    RegSetValueExW(key, NULL, 0, REG_SZ, (BYTE *)L"default", 16);
    for (int i = 0; i < 7; i++) {
        DWORD n = values[i], v = 5, size = 4;
#define K(call) (sprintf(what, "K-names: %s, %lu", #call, n), what)
        SAY_KEY(K(RegSetValueExW), RegSetValueExW(key, name_of(n), 0, REG_DWORD, (BYTE *)&v, 4));
        SAY_KEY(K(RegQueryValueExW), RegQueryValueExW(key, name_of(n), NULL, NULL, (BYTE *)&v, &size));
        SAY_KEY(K(RegGetValueW), RegGetValueW(key, NULL, name_of(n), RRF_RT_ANY, NULL, NULL, NULL));
        SAY_KEY(K(RegDeleteValueW), RegDeleteValueW(key, name_of(n)));
        SAY_KEY(K(RegSetValueExA), RegSetValueExA(key, name_of_a(n), 0, REG_DWORD, (BYTE *)&v, 4));
        SAY_KEY(K(RegDeleteValueA), RegDeleteValueA(key, name_of_a(n)));
        WCHAR w[20] = L"";
        size = sizeof w;
        RegQueryValueExW(key, NULL, NULL, NULL, (BYTE *)w, &size);
        check(!wcscmp(w, L"default"), "K-names the default value is as it was");
        RegSetValueExW(key, NULL, 0, REG_SZ, (BYTE *)L"default", 16);
    }
    for (int i = 0; i < 5; i++) {
        DWORD n = keys[i];
        HKEY k = NULL;
        SAY_KEY(K(RegCreateKeyExW), RegCreateKeyExW(key, name_of(n), 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &k, NULL));
        RegCloseKey(k);
        SAY_KEY(K(RegOpenKeyExW), RegOpenKeyExW(key, name_of(n), 0, KEY_READ, &k));
        SAY_KEY(K(RegOpenKeyExA), RegOpenKeyExA(key, name_of_a(n), 0, KEY_READ, &k));
        SAY_KEY(K(RegDeleteKeyExW), RegDeleteKeyExW(key, name_of(n), 0, 0));
        SAY_KEY(K(RegDeleteTreeW), RegDeleteTreeW(key, name_of(n)));
    }
    DWORD type = 0;
    check(!RegQueryValueExW(key, NULL, NULL, &type, NULL, NULL) && type == REG_SZ, "K-names the key is as it was");
    gone();
}

// ------------------------------------------------------------ UTF-8

#define EURO L"\x20AC\x20AC\x20AC"
#define EURO_A "\xE2\x82\xAC\xE2\x82\xAC\xE2\x82\xAC"
static void bytes(const char *what, LSTATUS r, DWORD size, const char *a) {
    printf("%s: %ld, size %lu, bytes", what, r, size);
    for (int i = 0; i < 14; i++)
        printf(" %02X", (BYTE)a[i]);
    printf("\n");
}
static void k_utf8_child(void) {
    char a[100], what[100];
    DWORD size, type;
    HKEY k;
    fresh();
    check(!RegSetValueExA(key, EURO_A, 0, REG_SZ, (BYTE *)EURO_A, 10), "K-utf8 set");
    WCHAR w[20] = L"";
    size = sizeof w;
    RegQueryValueExW(key, EURO, NULL, NULL, (BYTE *)w, &size);
    check(!wcscmp(w, EURO) && size == 8, "K-utf8 a text that was set");
    for (int room = 0; room < 13; room++) {
        memset(a, '-', sizeof a);
        size = room;
        LSTATUS r = RegQueryValueExA(key, EURO_A, NULL, NULL, (BYTE *)a, &size);
        sprintf(what, "K-utf8: RegQueryValueExA, room %d", room);
        bytes(what, r, size, a);
        memset(a, '-', sizeof a);
        size = room;
        r = RegGetValueA(key, NULL, EURO_A, RRF_RT_ANY, NULL, a, &size);
        sprintf(what, "K-utf8: RegGetValueA, room %d", room);
        bytes(what, r, size, a);
        memset(a, '-', sizeof a);
        size = room;
        r = RegEnumValueA(key, 0, a, &size, NULL, NULL, NULL, NULL);
        sprintf(what, "K-utf8: RegEnumValueA, room %d", room);
        bytes(what, r, size, a);
    }
    size = 7;
    printf("K-utf8: without a place: %ld", RegQueryValueExA(key, EURO_A, NULL, &type, NULL, &size));
    printf(", size %lu\n", size);
    size = 7;
    printf("K-utf8: RegGetValueA without a place: %ld", RegGetValueA(key, NULL, EURO_A, RRF_RT_ANY, NULL, NULL, &size));
    printf(", size %lu\n", size);
    memset(a, '-', sizeof a);
    size = 50;
    check(!RegQueryValueExA(key, EURO_A, NULL, NULL, (BYTE *)a, &size) && !memcmp(a, EURO_A, 10), "K-utf8 a text");
    memset(a, '-', sizeof a);
    size = 50;
    check(!RegGetValueA(key, NULL, EURO_A, RRF_RT_ANY, NULL, a, &size) && !memcmp(a, EURO_A, 10), "K-utf8 a text of RegGetValueA");
    check(!RegCreateKeyExA(key, EURO_A, 0, EURO_A, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &k, NULL), "K-utf8 a key");
    for (int room = 0; room < 13; room++) {
        memset(a, '-', sizeof a);
        size = room;
        LSTATUS r = RegEnumKeyExA(key, 0, a, &size, NULL, NULL, NULL, NULL);
        sprintf(what, "K-utf8: RegEnumKeyExA, room %d", room);
        bytes(what, r, size, a);
        memset(a, '-', sizeof a);
        size = room;
        r = RegQueryInfoKeyA(k, a, &size, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL);
        sprintf(what, "K-utf8: RegQueryInfoKeyA, room %d", room);
        bytes(what, r, size, a);
    }
    memset(a, '-', sizeof a);
    size = 50;
    check(!RegEnumKeyExA(key, 0, a, &size, NULL, NULL, NULL, NULL) && !memcmp(a, EURO_A, 10) && size == 9, "K-utf8 a key's name");
    memset(a, '-', sizeof a);
    size = 50;
    check(!RegEnumValueA(key, 0, a, &size, NULL, NULL, NULL, NULL) && !memcmp(a, EURO_A, 10) && size == 9, "K-utf8 a value's name");
    VALENTA list = {.ve_valuename = EURO_A};
    memset(a, '-', sizeof a);
    size = 50;
    LSTATUS r = RegQueryMultipleValuesA(key, &list, 1, a, &size);
    bytes("K-utf8: RegQueryMultipleValuesA", r, size, a);
    printf("K-utf8: its length %lu\n", list.ve_valuelen);
    DWORD max_sub = 0, max_class = 0, max_name = 0, max_data = 0;
    RegQueryInfoKeyA(key, NULL, NULL, NULL, NULL, &max_sub, &max_class, NULL, &max_name, &max_data, NULL, NULL);
    printf("K-utf8: the longest key %lu, class %lu, name %lu, data %lu\n", max_sub, max_class, max_name, max_data);
    // A multi-string, a text without its NUL, one with an odd size.
    RegSetValueExW(key, L"multi", 0, REG_MULTI_SZ, (BYTE *)EURO L"\0" EURO L"\0", 18);
    RegSetValueExW(key, L"open", 0, REG_SZ, (BYTE *)EURO, 6);
    RegSetValueExW(key, L"odd", 0, REG_SZ, (BYTE *)EURO, 5);
    static const char *const names[] = {"multi", "open", "odd"};
    for (int i = 0; i < 3; i++) {
        memset(a, '-', sizeof a);
        size = 50;
        r = RegQueryValueExA(key, names[i], NULL, NULL, (BYTE *)a, &size);
        sprintf(what, "K-utf8: RegQueryValueExA(%s)", names[i]);
        bytes(what, r, size, a);
        memset(a, '-', sizeof a);
        size = 50;
        r = RegGetValueA(key, NULL, names[i], RRF_RT_ANY, NULL, a, &size);
        sprintf(what, "K-utf8: RegGetValueA(%s)", names[i]);
        bytes(what, r, size, a);
    }
    RegCloseKey(k);
    gone();
}
static void k_utf8(void) { in_utf8("K-utf8-child", "K-utf8"); }

// ------------------------------------------------------------ what changes meanwhile

static DWORD WINAPI sets(void *p) {
    static BYTE all[4000];
    (void)p;
    memset(all, 'v', sizeof all);
    while (!stop) {
        RegSetValueExW(key, L"v", 0, REG_BINARY, all, 10);
        RegSetValueExW(key, L"v", 0, REG_BINARY, all, sizeof all);
    }
    return 0;
}
static void k_grow(void) {
    static BYTE got[8000];
    int n = 0, more = 0, other = 0;
    fresh();
    RegSetValueExW(key, L"v", 0, REG_BINARY, got, 10);
    HANDLE t = run(sets, NULL);
    for (DWORD end = GetTickCount() + 3000; GetTickCount() < end; n++) {
        DWORD size = sizeof got;
        LSTATUS r = RegGetValueA(key, NULL, "v", RRF_RT_ANY, NULL, got, &size);
        more += r == ERROR_MORE_DATA, other += (r && r != ERROR_MORE_DATA) || (!r && size != 10 && size != 4000);
    }
    stop = 1;
    join(t);
    gone();
    printf("  %d reads, %d said that the buffer is too small, %d something else\n", n, more, other);
    check(!more && !other, "K-grow");
}
static HKEY one, two;
static DWORD WINAPI overrides(void *p) {
    (void)p;
    while (!stop)
        RegOverridePredefKey(HKEY_CURRENT_USER, one), RegOverridePredefKey(HKEY_CURRENT_USER, two);
    return 0;
}
static void k_override(void) {
    int n = 0, bad = 0;
    LSTATUS last = 0;
    fresh();
    RegCreateKeyExW(key, L"one", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &one, NULL);
    RegCreateKeyExW(key, L"two", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &two, NULL);
    RegSetValueExW(one, L"v", 0, REG_BINARY, (BYTE *)"1", 1);
    RegSetValueExW(two, L"v", 0, REG_BINARY, (BYTE *)"2", 1);
    RegOverridePredefKey(HKEY_CURRENT_USER, one);
    HANDLE t = run(overrides, NULL);
    for (DWORD end = GetTickCount() + 3000; GetTickCount() < end; n++) {
        BYTE got[2];
        DWORD size = 2;
        LSTATUS r = RegQueryValueExW(HKEY_CURRENT_USER, L"v", NULL, NULL, got, &size);
        if (r)
            bad++, last = r;
    }
    stop = 1;
    join(t);
    RegOverridePredefKey(HKEY_CURRENT_USER, NULL);
    RegCloseKey(one), RegCloseKey(two);
    gone();
    printf("  %d reads, %d of no key (error %ld)\n", n, bad, last);
    check(!bad, "K-override");
}
static void k_count(void) {
    fresh();
    RegSetValueExW(key, L"v", 0, REG_BINARY, (BYTE *)"1", 1);
    VALENTW *list = VirtualAlloc(NULL, 0x20000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    for (int i = 0; i < 4000; i++)
        list[i].ve_valuename = (WCHAR *)L"v";
    static const DWORD counts[] = {0x0AAAAAAB, 0x10000001, 0x1FFFFFFF, 0x7FFFFFFF, 0xFFFFFFFF};
    for (int i = 0; i < 5; i++) {
        BYTE all[100];
        DWORD size = sizeof all;
        SAY_KEY("K-count", RegQueryMultipleValuesW(key, list, counts[i], (WCHAR *)all, &size));
        check(HeapValidate(GetProcessHeap(), 0, NULL), "K-count the heap is well");
    }
    gone();
}
static void k_self(void) {
    HKEY below, k;
    DWORD n = 0;
    // Not volatile: a volatile key takes no others.
    fresh_with(0);
    RegCreateKeyExW(key, L"a", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &below, NULL);
    RegSetValueExW(key, L"v", 0, REG_BINARY, (BYTE *)"1", 1);
    SAY_KEY("K-self: RegCopyTreeW", RegCopyTreeW(key, NULL, below));
    static WCHAR path[4000] = L"a";
    while (n < 1000 && !RegOpenKeyExW(key, path, 0, KEY_READ, &k)) {
        RegCloseKey(k), n++;
        wcscat(path, L"\\a");
    }
    printf("K-self: %lu keys below each other\n", n);
    check(n && n < 1000, "K-self the copy ends");
    RegCloseKey(below);
    gone();
}

// ------------------------------------------------------------ odd arguments

static void k_answers(void) {
    HKEY k = NULL, bad = (HKEY)(ULONG_PTR)0x12344;
    BYTE d[100];
    WCHAR w[100];
    char a[100];
    DWORD n, m, t;
    FILETIME time;
    fresh();
    RegSetValueExW(key, L"v", 0, REG_SZ, (BYTE *)L"text", 10);
    RegSetValueExW(key, L"e", 0, REG_EXPAND_SZ, (BYTE *)L"%SystemRoot%\\x", 30);
    SAY_KEY("RegOpenKeyExW(no place)", RegOpenKeyExW(key, L"x", 0, KEY_READ, NULL));
    SAY_KEY("RegOpenKeyExW(nowhere)", RegOpenKeyExW(HKEY_CURRENT_USER, PATH, 0, KEY_READ, (HKEY *)nowhere));
    SAY_KEY("RegOpenKeyExW(name nowhere)", RegOpenKeyExW(key, (WCHAR *)nowhere, 0, KEY_READ, &k));
    SAY_KEY("RegOpenKeyExA(name nowhere)", RegOpenKeyExA(key, (char *)nowhere, 0, KEY_READ, &k));
    k = (HKEY)5;
    SAY_KEY("RegOpenKeyExW(missing)", RegOpenKeyExW(key, L"missing", 0, KEY_READ, &k));
    printf("K-answers: the key is then %s\n", k ? k == (HKEY)5 ? "as it was" : "another" : "NULL");
    k = (HKEY)5;
    SAY_KEY("RegOpenKeyExW(\"\\\\x\")", RegOpenKeyExW(key, L"\\x", 0, KEY_READ, &k));
    printf("K-answers: the key is then %s\n", k ? k == (HKEY)5 ? "as it was" : "another" : "NULL");
    SAY_KEY("RegOpenKeyExW(NULL key)", RegOpenKeyExW(NULL, L"x", 0, KEY_READ, &k));
    SAY_KEY("RegOpenKeyExW(no such key)", RegOpenKeyExW(bad, L"x", 0, KEY_READ, &k));
    SAY_KEY("RegOpenKeyExW(access 0)", RegOpenKeyExW(HKEY_CURRENT_USER, PATH, 0, 0, &k));
    SAY_KEY("RegOpenKeyExW(options 0x100)", RegOpenKeyExW(HKEY_CURRENT_USER, PATH, 0x100, KEY_READ, &k));
    SAY_KEY("RegOpenKeyExW(0x80000008)", RegOpenKeyExW((HKEY)(ULONG_PTR)(LONG)0x80000008, L"x", 0, KEY_READ, &k));
    SAY_KEY("RegCreateKeyExW(no place)", RegCreateKeyExW(key, L"x", 0, NULL, 1, KEY_READ, NULL, NULL, NULL));
    SAY_KEY("RegCreateKeyExW(nowhere)", RegCreateKeyExW(key, L"x", 0, NULL, 1, KEY_READ, NULL, (HKEY *)nowhere, NULL));
    SAY_KEY("RegCreateKeyExW(disposition nowhere)", RegCreateKeyExW(key, L"x", 0, NULL, 1, KEY_READ, NULL, &k, (DWORD *)nowhere));
    SAY_KEY("RegCreateKeyExW(attributes nowhere)", RegCreateKeyExW(key, L"y", 0, NULL, 1, KEY_READ, (SECURITY_ATTRIBUTES *)nowhere, &k, NULL));
    SAY_KEY("RegCreateKeyExW(no name)", RegCreateKeyExW(key, NULL, 0, NULL, 1, KEY_READ, NULL, &k, NULL));
    SAY_KEY("RegCreateKeyExW(\"\")", RegCreateKeyExW(key, L"", 0, NULL, 1, KEY_READ, NULL, &k, NULL));
    SAY_KEY("RegCreateKeyExW(reserved 1)", RegCreateKeyExW(key, L"x", 1, NULL, 1, KEY_READ, NULL, &k, NULL));
    SAY_KEY("RegCreateKeyExW(options 0x100)", RegCreateKeyExW(key, L"x", 0, NULL, 0x100, KEY_READ, NULL, &k, NULL));
    SAY_KEY("RegCreateKeyExW(\"a\\\\\\\\b\")", RegCreateKeyExW(key, L"a\\\\b", 0, NULL, 1, KEY_READ, NULL, &k, NULL));
    SAY_KEY("RegOpenKeyExW(\"a\\\\b\")", RegOpenKeyExW(key, L"a\\b", 0, KEY_READ, &k));
    SAY_KEY("RegOpenKeyExW(\"a\\\\b\\\\\")", RegOpenKeyExW(key, L"a\\b\\", 0, KEY_READ, &k));
    SAY_KEY("RegCloseKey(NULL)", RegCloseKey(NULL));
    SAY_KEY("RegCloseKey(no such key)", RegCloseKey(bad));
    SAY_KEY("RegOverridePredefKey(no predefined one)", RegOverridePredefKey(key, NULL));
    SAY_KEY("RegOverridePredefKey(no such key)", RegOverridePredefKey(HKEY_CURRENT_USER, bad));
    SAY_KEY("RegOpenCurrentUser(no place)", RegOpenCurrentUser(KEY_READ, NULL));
    SAY_KEY("RegOpenCurrentUser(nowhere)", RegOpenCurrentUser(KEY_READ, (HKEY *)nowhere));
    SAY_KEY("RegDeleteKeyExW(NULL)", RegDeleteKeyExW(key, NULL, 0, 0));
    SAY_KEY("RegDeleteKeyExW(missing)", RegDeleteKeyExW(key, L"missing", 0, 0));
    SAY_KEY("RegDeleteKeyExW(reserved 1)", RegDeleteKeyExW(key, L"x", 0, 1));
    SAY_KEY("RegDeleteKeyExW(with keys below)", RegDeleteKeyExW(key, L"a", 0, 0));
    SAY_KEY("RegDeleteTreeW(missing)", RegDeleteTreeW(key, L"missing"));
    SAY_KEY("RegDeleteValueW(missing)", RegDeleteValueW(key, L"missing"));
    SAY_KEY("RegDeleteValueW(nowhere)", RegDeleteValueW(key, (WCHAR *)nowhere));
    SAY_KEY("RegSetValueExW(no data)", RegSetValueExW(key, L"n", 0, REG_BINARY, NULL, 4));
    SAY_KEY("RegSetValueExW(data nowhere)", RegSetValueExW(key, L"n", 0, REG_BINARY, nowhere, 4));
    SAY_KEY("RegSetValueExW(text nowhere)", RegSetValueExW(key, L"n", 0, REG_SZ, nowhere, 4));
    SAY_KEY("RegSetValueExA(text nowhere)", RegSetValueExA(key, "n", 0, REG_SZ, nowhere, 4));
    SAY_KEY("RegSetValueExW(name nowhere)", RegSetValueExW(key, (WCHAR *)nowhere, 0, REG_SZ, d, 4));
    SAY_KEY("RegSetValueExW(reserved 1)", RegSetValueExW(key, L"n", 1, REG_BINARY, d, 4));
    SAY_KEY("RegSetKeyValueW(data nowhere)", RegSetKeyValueW(key, L"x", L"n", REG_BINARY, nowhere, 4));
    // A text whose NUL is beyond its size.
    SAY_KEY("RegSetValueExW(short text)", RegSetValueExW(key, L"s", 0, REG_SZ, (BYTE *)L"text", 8));
    n = 0;
    RegQueryValueExW(key, L"s", NULL, NULL, NULL, &n);
    printf("K-answers: its size is %lu\n", n);
    SAY_KEY("RegSetValueExA(short text)", RegSetValueExA(key, "s", 0, REG_SZ, (BYTE *)"text", 4));
    RegQueryValueExW(key, L"s", NULL, NULL, NULL, &n);
    printf("K-answers: its size is %lu\n", n);
    n = 100;
    SAY_KEY("RegQueryValueExW(no size)", RegQueryValueExW(key, L"v", NULL, NULL, d, NULL));
    SAY_KEY("RegQueryValueExW(size nowhere)", RegQueryValueExW(key, L"v", NULL, NULL, d, (DWORD *)nowhere));
    SAY_KEY("RegQueryValueExW(data nowhere)", RegQueryValueExW(key, L"v", NULL, NULL, nowhere, &n));
    printf("K-answers: the size is then %lu\n", n);
    n = 100;
    SAY_KEY("RegQueryValueExA(data nowhere)", RegQueryValueExA(key, "v", NULL, NULL, nowhere, &n));
    printf("K-answers: the size is then %lu\n", n);
    n = 100;
    SAY_KEY("RegQueryValueExW(type nowhere)", RegQueryValueExW(key, L"v", NULL, (DWORD *)nowhere, d, &n));
    SAY_KEY("RegQueryValueExW(reserved)", RegQueryValueExW(key, L"v", &m, NULL, d, &n));
    n = 100, t = 9;
    SAY_KEY("RegQueryValueExW(missing)", RegQueryValueExW(key, L"missing", NULL, &t, d, &n));
    printf("K-answers: the size is then %lu, the type %lu\n", n, t);
    n = 3;
    SAY_KEY("RegQueryValueExW(room 3)", RegQueryValueExW(key, L"v", NULL, &t, d, &n));
    printf("K-answers: the size is then %lu\n", n);
    n = 3;
    SAY_KEY("RegQueryValueExA(room 3)", RegQueryValueExA(key, "v", NULL, &t, d, &n));
    printf("K-answers: the size is then %lu\n", n);
    SAY_KEY("RegGetValueW(flags 0)", RegGetValueW(key, NULL, L"v", 0, NULL, NULL, NULL));
    SAY_KEY("RegGetValueW(both views)", RegGetValueW(key, L"x", L"v", RRF_RT_ANY | 0x30000, NULL, NULL, NULL));
    n = 100;
    SAY_KEY("RegGetValueW(data nowhere)", RegGetValueW(key, NULL, L"v", RRF_RT_ANY, NULL, nowhere, &n));
    n = 100;
    SAY_KEY("RegGetValueW(expanded to nowhere)", RegGetValueW(key, NULL, L"e", RRF_RT_ANY, NULL, nowhere, &n));
    n = 100;
    SAY_KEY("RegGetValueW(type nowhere)", RegGetValueW(key, NULL, L"v", RRF_RT_ANY, (DWORD *)nowhere, d, &n));
    SAY_KEY("RegGetValueW(size nowhere)", RegGetValueW(key, NULL, L"v", RRF_RT_ANY, NULL, NULL, (DWORD *)nowhere));
    n = 100, memset(d, '-', 100);
    SAY_KEY("RegGetValueW(another type)", RegGetValueW(key, NULL, L"v", RRF_RT_REG_DWORD, &t, d, &n));
    printf("K-answers: the size is then %lu, the type %lu, the data %s\n", n, t, d[0] == '-' ? "as it was" : "there");
    for (int room = 0; room < 40; room++) {
        n = room, memset(w, '-', sizeof w);
        LSTATUS r = RegGetValueW(key, NULL, L"e", RRF_RT_ANY, &t, w, &n);
        printf("K-answers: %%SystemRoot%%\\x in room for %d: %ld, size %lu, first 0x%X\n", room, r, n, w[0]);
        n = room, memset(w, '-', sizeof w);
        r = RegGetValueA(key, NULL, "e", RRF_RT_ANY, &t, w, &n);
        printf("K-answers: in ANSI: %ld, size %lu, first 0x%X\n", r, n, w[0]);
    }
    n = 100;
    SAY_KEY("RegEnumKeyExW(nowhere)", RegEnumKeyExW(key, 0, (WCHAR *)nowhere, &n, NULL, NULL, NULL, NULL));
    SAY_KEY("RegEnumKeyExA(nowhere)", RegEnumKeyExA(key, 0, (char *)nowhere, &n, NULL, NULL, NULL, NULL));
    SAY_KEY("RegEnumKeyExW(size nowhere)", RegEnumKeyExW(key, 0, w, (DWORD *)nowhere, NULL, NULL, NULL, NULL));
    SAY_KEY("RegEnumKeyExW(time nowhere)", RegEnumKeyExW(key, 0, w, &n, NULL, NULL, NULL, (FILETIME *)nowhere));
    n = 1, w[0] = '-';
    SAY_KEY("RegEnumKeyExW(room 1)", RegEnumKeyExW(key, 0, w, &n, NULL, NULL, NULL, &time));
    printf("K-answers: the size is then %lu, the first unit %s\n", n, w[0] == '-' ? "as it was" : w[0] ? "there" : "0");
    n = 100, m = 0;
    SAY_KEY("RegEnumKeyExW(class without room)", RegEnumKeyExW(key, 0, w, &n, NULL, w + 50, &m, NULL));
    n = 100;
    SAY_KEY("RegEnumKeyExW(class without a size)", RegEnumKeyExW(key, 0, w, &n, NULL, w + 50, NULL, NULL));
    SAY_KEY("RegEnumKeyExW(9)", RegEnumKeyExW(key, 9, w, &n, NULL, NULL, NULL, NULL));
    n = 1, w[0] = '-', m = 100;
    SAY_KEY("RegEnumValueW(room 1)", RegEnumValueW(key, 0, w, &n, NULL, &t, d, &m));
    printf("K-answers: the size is then %lu, the first unit %s, the data's %lu\n", n, w[0] == '-' ? "as it was" : w[0] ? "there" : "0", m);
    n = 1, a[0] = '-', m = 100;
    SAY_KEY("RegEnumValueA(room 1)", RegEnumValueA(key, 0, a, &n, NULL, &t, d, &m));
    printf("K-answers: the size is then %lu, the first byte %s, the data's %lu\n", n, a[0] == '-' ? "as it was" : a[0] ? "there" : "0", m);
    n = 100, m = 1;
    SAY_KEY("RegEnumValueW(data in 1)", RegEnumValueW(key, 0, w, &n, NULL, &t, d, &m));
    printf("K-answers: the size is then %lu, the data's %lu\n", n, m);
    n = 100, m = 100;
    SAY_KEY("RegEnumValueW(nowhere)", RegEnumValueW(key, 0, (WCHAR *)nowhere, &n, NULL, &t, d, &m));
    n = 100;
    SAY_KEY("RegEnumValueW(data nowhere)", RegEnumValueW(key, 0, w, &n, NULL, &t, nowhere, &m));
    n = 0, w[0] = '-';
    SAY_KEY("RegQueryInfoKeyW(class without room)", RegQueryInfoKeyW(key, w, &n, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL));
    printf("K-answers: the size is then %lu, the first unit %s\n", n, w[0] == '-' ? "as it was" : w[0] ? "there" : "0");
    n = 3, w[0] = '-';
    SAY_KEY("RegQueryInfoKeyW(class in 3)", RegQueryInfoKeyW(key, w, &n, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL));
    printf("K-answers: the size is then %lu, the first unit %s\n", n, w[0] == '-' ? "as it was" : w[0] ? "there" : "0");
    SAY_KEY("RegQueryInfoKeyW(class without a size)", RegQueryInfoKeyW(key, w, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL));
    SAY_KEY("RegQueryInfoKeyW(nowhere)", RegQueryInfoKeyW(key, NULL, NULL, NULL, (DWORD *)nowhere, NULL, NULL, NULL, NULL, NULL, NULL, NULL));
    SAY_KEY("RegQueryInfoKeyW(time nowhere)", RegQueryInfoKeyW(key, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, (FILETIME *)nowhere));
    VALENTW list[2] = {{.ve_valuename = (WCHAR *)L"v"}, {.ve_valuename = (WCHAR *)L"missing"}};
    n = 100;
    SAY_KEY("RegQueryMultipleValuesW", RegQueryMultipleValuesW(key, list, 1, w, &n));
    printf("K-answers: the size is then %lu, the value's %lu, type %lu\n", n, list[0].ve_valuelen, list[0].ve_type);
    n = 100;
    SAY_KEY("RegQueryMultipleValuesW(one missing)", RegQueryMultipleValuesW(key, list, 2, w, &n));
    n = 3;
    SAY_KEY("RegQueryMultipleValuesW(room 3)", RegQueryMultipleValuesW(key, list, 1, w, &n));
    printf("K-answers: the size is then %lu\n", n);
    n = 100;
    SAY_KEY("RegQueryMultipleValuesW(count 0)", RegQueryMultipleValuesW(key, list, 0, w, &n));
    SAY_KEY("RegQueryMultipleValuesW(no buffer)", RegQueryMultipleValuesW(key, list, 1, NULL, &n));
    n = 100;
    SAY_KEY("RegQueryMultipleValuesW(nowhere)", RegQueryMultipleValuesW(key, list, 1, (WCHAR *)nowhere, &n));
    SAY_KEY("RegQueryMultipleValuesW(list nowhere)", RegQueryMultipleValuesW(key, (VALENTW *)nowhere, 1, w, &n));
    SAY_KEY("RegQueryMultipleValuesW(no size)", RegQueryMultipleValuesW(key, list, 1, w, NULL));
    SAY_KEY("RegNotifyChangeKeyValue(no event)", RegNotifyChangeKeyValue(key, 0, REG_NOTIFY_CHANGE_NAME, NULL, TRUE));
    SAY_KEY("RegNotifyChangeKeyValue(filter 0)", RegNotifyChangeKeyValue(key, 0, 0, bad, TRUE));
    SAY_KEY("RegNotifyChangeKeyValue(no such event)", RegNotifyChangeKeyValue(key, 0, REG_NOTIFY_CHANGE_NAME, bad, TRUE));
    n = 0;
    SAY_KEY("RegGetKeySecurity(room 0)", RegGetKeySecurity(key, DACL_SECURITY_INFORMATION, d, &n));
    SAY_KEY("RegGetKeySecurity(no size)", RegGetKeySecurity(key, DACL_SECURITY_INFORMATION, d, NULL));
    SAY_KEY("RegGetKeySecurity(size nowhere)", RegGetKeySecurity(key, DACL_SECURITY_INFORMATION, d, (DWORD *)nowhere));
    SAY_KEY("RegSetKeySecurity(NULL)", RegSetKeySecurity(key, DACL_SECURITY_INFORMATION, NULL));
    SAY_KEY("RegSetKeySecurity(nowhere)", RegSetKeySecurity(key, DACL_SECURITY_INFORMATION, nowhere));
    SAY_KEY("RegLoadAppKeyW(no file)", RegLoadAppKeyW(NULL, &k, KEY_ALL_ACCESS, 0, 0));
    SAY_KEY("RegLoadAppKeyW(\"\")", RegLoadAppKeyW(L"", &k, KEY_ALL_ACCESS, 0, 0));
    SAY_KEY("RegLoadAppKeyW(options 2)", RegLoadAppKeyW(L"app.dat", &k, KEY_ALL_ACCESS, 2, 0));
    SAY_KEY("RegCopyTreeW(missing)", RegCopyTreeW(key, L"missing", key));
    SAY_KEY("RegCopyTreeW(no such key)", RegCopyTreeW(key, NULL, bad));
    SAY_KEY("RegFlushKey(no such key)", RegFlushKey(bad));
    SAY_KEY("RegFlushKey(NULL)", RegFlushKey(NULL));
    gone();
}

// ------------------------------------------------------------ what stays

static void bad_call(int which) {
    DWORD n = 100;
    BYTE d[100];
    WCHAR w[100];
    HKEY k;
    VALENTW list = {.ve_valuename = (WCHAR *)nowhere};
    VALENTA list_a = {.ve_valuename = (char *)"v"};
    switch (which) {
    case 0: RegOpenKeyExW(HKEY_CURRENT_USER, PATH, 0, KEY_READ, (HKEY *)nowhere); break;
    case 1: RegOpenKeyExA(key, "x", 0, KEY_READ, (HKEY *)nowhere); break;
    case 2: RegCreateKeyExW(key, L"x", 0, NULL, 1, KEY_READ, NULL, (HKEY *)nowhere, NULL); break;
    case 3:
        k = NULL;
        FAULT_CODE(n, RegCreateKeyExW(key, L"x", 0, NULL, 1, KEY_READ, NULL, &k, (DWORD *)nowhere));
        RegCloseKey(k);
        break;
    case 4: RegOpenCurrentUser(KEY_READ, (HKEY *)nowhere); break;
    case 5: RegQueryValueExW(key, L"v", NULL, NULL, nowhere, &n); break;
    case 6: RegQueryValueExA(key, "v", NULL, NULL, nowhere, &n); break;
    case 7: RegGetValueW(key, L"x", L"v", RRF_RT_ANY, NULL, nowhere, &n); break;
    case 8: RegGetValueA(key, "x", "v", RRF_RT_ANY, NULL, nowhere, &n); break;
    case 9: RegGetValueW(key, NULL, L"e", RRF_RT_ANY, NULL, nowhere, &n); break;
    case 10: RegEnumKeyExW(key, 0, (WCHAR *)nowhere, &n, NULL, NULL, NULL, NULL); break;
    case 11: RegEnumKeyExA(key, 0, (char *)nowhere, &n, NULL, NULL, NULL, NULL); break;
    case 12: RegEnumValueW(key, 0, w, &n, NULL, (DWORD *)nowhere, NULL, NULL); break;
    case 13: RegEnumValueA(key, 0, (char *)nowhere, &n, NULL, NULL, NULL, NULL); break;
    case 14: RegQueryInfoKeyW(key, NULL, NULL, NULL, (DWORD *)nowhere, NULL, NULL, NULL, NULL, NULL, NULL, NULL); break;
    case 15: RegQueryMultipleValuesW(key, &list, 1, w, &n); break;
    case 16: RegQueryMultipleValuesA(key, &list_a, 1, (char *)nowhere, &n); break;
    case 17: RegSetValueExA(key, "n", 0, REG_SZ, nowhere, 4); break;
    case 18: RegSetKeyValueW(key, L"x", (WCHAR *)nowhere, REG_BINARY, d, 4); break;
    case 19: RegDeleteKeyValueA(key, "x", (char *)nowhere); break;
    case 20: RegCreateKeyExA(key, "x", 0, (char *)nowhere, 1, KEY_READ, NULL, &k, NULL); break;
    case 21: RegLoadKeyA(key, "x", (char *)nowhere); break;
    }
}
static void l_registry(void) {
    static const char *const names[] = {
        "RegOpenKeyExW", "RegOpenKeyExA", "RegCreateKeyExW", "RegCreateKeyExW (disposition)", "RegOpenCurrentUser",
        "RegQueryValueExW", "RegQueryValueExA", "RegGetValueW", "RegGetValueA", "RegGetValueW (expanded)", "RegEnumKeyExW",
        "RegEnumKeyExA", "RegEnumValueW", "RegEnumValueA", "RegQueryInfoKeyW", "RegQueryMultipleValuesW",
        "RegQueryMultipleValuesA", "RegSetValueExA", "RegSetKeyValueW", "RegDeleteKeyValueA", "RegCreateKeyExA", "RegLoadKeyA"};
    HKEY k;
    fresh();
    RegCreateKeyExW(key, L"x", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &k, NULL);
    RegSetValueExW(k, L"v", 0, REG_SZ, (BYTE *)L"text", 10);
    RegSetValueExW(key, L"v", 0, REG_SZ, (BYTE *)L"text", 10);
    RegSetValueExW(key, L"e", 0, REG_EXPAND_SZ, (BYTE *)L"%SystemRoot%\\x", 30);
    RegCloseKey(k);
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++)
        leaves("L-registry", names[i], bad_call, i);
    gone();
}

// What run B29 left open.
static void k_more(void) {
    HKEY a, b, k;
    char bytes_[40], what[100];
    WCHAR w[40];
    DWORD n, t;
    fresh_with(0);
    RegSetValueExW(key, L"v", 0, REG_SZ, (BYTE *)L"text", 10);
    RegSetValueExW(key, L"open", 0, REG_SZ, (BYTE *)L"textX", 8);
    RegSetValueExW(key, L"multi", 0, REG_MULTI_SZ, (BYTE *)L"a\0b\0", 10);
    RegSetValueExW(key, L"multi1", 0, REG_MULTI_SZ, (BYTE *)L"a\0b\0", 8);
    RegSetValueExW(key, L"multi0", 0, REG_MULTI_SZ, (BYTE *)L"a\0bX", 6);
    RegSetValueExW(key, L"e", 0, REG_EXPAND_SZ, (BYTE *)L"%no-such%x", 22);
    RegSetValueExW(key, L"empty", 0, REG_SZ, (BYTE *)L"", 0);
    RegSetValueExW(key, L"one", 0, REG_SZ, (BYTE *)L"x", 1);
    static const char *const names[] = {"v", "open", "multi", "multi1", "multi0", "e", "empty", "one"};
    for (int i = 0; i < 8; i++) {
        WCHAR name[10];
        mbstowcs(name, names[i], 10);
        n = 99, t = 9;
        LSTATUS r = RegQueryValueExW(key, name, NULL, &t, NULL, &n);
        printf("K-more: %s: %ld, type %lu, size %lu\n", names[i], r, t, n);
        for (int room = -1; room < 14; room++) {
            memset(bytes_, '-', sizeof bytes_), n = room, t = 9;
            r = RegGetValueA(key, NULL, names[i], RRF_RT_ANY, &t, room < 0 ? NULL : bytes_, &n);
            sprintf(what, "K-more: RegGetValueA(%s, %d), type %lu", names[i], room, t);
            bytes(what, r, n, bytes_);
            memset(w, '-', sizeof w), n = room, t = 9;
            r = RegGetValueW(key, NULL, name, RRF_RT_ANY, &t, room < 0 ? NULL : w, &n);
            sprintf(what, "K-more: RegGetValueW(%s, %d), type %lu", names[i], room, t);
            bytes(what, r, n, (char *)w);
            memset(bytes_, '-', sizeof bytes_), n = room, t = 9;
            r = RegQueryValueExA(key, names[i], NULL, &t, room < 0 ? NULL : (BYTE *)bytes_, &n);
            sprintf(what, "K-more: RegQueryValueExA(%s, %d), type %lu", names[i], room, t);
            bytes(what, r, n, bytes_);
        }
    }
    // A text said to be shorter than it is, or whose next character is none.
    BYTE *page = VirtualAlloc(NULL, 8192, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(page, 4096, MEM_COMMIT, PAGE_READWRITE);
    memcpy(page + 4096 - 8, L"text", 8);
#define SIZE_OF(what, call) do { SAY_KEY(what, call); n = 0; RegQueryValueExW(key, L"s", NULL, NULL, NULL, &n); printf("K-more: its size is %lu\n", n); } while (0)
    SIZE_OF("K-more: RegSetValueExW(\"text\", 8)", RegSetValueExW(key, L"s", 0, REG_SZ, (BYTE *)L"text", 8));
    SIZE_OF("K-more: RegSetValueExW(\"text\", 7)", RegSetValueExW(key, L"s", 0, REG_SZ, (BYTE *)L"text", 7));
    SIZE_OF("K-more: RegSetValueExW(\"textX\", 8)", RegSetValueExW(key, L"s", 0, REG_SZ, (BYTE *)L"textX", 8));
    SIZE_OF("K-more: RegSetValueExW(at the end of a page, 8)", RegSetValueExW(key, L"s", 0, REG_SZ, page + 4096 - 8, 8));
    SIZE_OF("K-more: RegSetValueExW(expand, 8)", RegSetValueExW(key, L"s", 0, REG_EXPAND_SZ, (BYTE *)L"text", 8));
    SIZE_OF("K-more: RegSetValueExW(multi, 8)", RegSetValueExW(key, L"s", 0, REG_MULTI_SZ, (BYTE *)L"text\0", 8));
    SIZE_OF("K-more: RegSetValueExW(link, 8)", RegSetValueExW(key, L"s", 0, REG_LINK, (BYTE *)L"text", 8));
    SIZE_OF("K-more: RegSetValueExW(\"text\", 0)", RegSetValueExW(key, L"s", 0, REG_SZ, (BYTE *)L"", 0));
    SIZE_OF("K-more: RegSetValueExW(NULL, 0)", RegSetValueExW(key, L"s", 0, REG_SZ, NULL, 0));
    SIZE_OF("K-more: RegSetKeyValueW(\"text\", 8)", RegSetKeyValueW(key, NULL, L"s", REG_SZ, L"text", 8));
    SIZE_OF("K-more: RegSetValueExA(\"text\", 4)", RegSetValueExA(key, "s", 0, REG_SZ, (BYTE *)"text", 4));
    SIZE_OF("K-more: RegSetValueExA(\"textX\", 4)", RegSetValueExA(key, "s", 0, REG_SZ, (BYTE *)"textX", 4));
    SIZE_OF("K-more: RegSetValueExA(\"text\", 3)", RegSetValueExA(key, "s", 0, REG_SZ, (BYTE *)"text", 3));
    SIZE_OF("K-more: RegSetValueExA(multi, 4)", RegSetValueExA(key, "s", 0, REG_MULTI_SZ, (BYTE *)"text\0", 4));
    SIZE_OF("K-more: RegSetValueExA(\"\", 0)", RegSetValueExA(key, "s", 0, REG_SZ, (BYTE *)"", 0));
    SIZE_OF("K-more: RegSetKeyValueA(\"text\", 4)", RegSetKeyValueA(key, NULL, "s", REG_SZ, "text", 4));
    SIZE_OF("K-more: RegSetKeyValueA(\"textX\", 4)", RegSetKeyValueA(key, NULL, "s", REG_SZ, "textX", 4));
    // Copies of a tree into itself and near it.
    RegDeleteTreeW(key, NULL);
    RegCreateKeyExW(key, L"a", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &a, NULL);
    RegCreateKeyExW(key, L"a\\c", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL);
    RegCreateKeyExW(key, L"ab", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &b, NULL);
    RegSetValueExW(a, L"v", 0, REG_SZ, (BYTE *)L"text", 10);
    SAY_KEY("K-more: RegCopyTreeW(onto itself)", RegCopyTreeW(a, NULL, a));
    SAY_KEY("K-more: RegCopyTreeW(below itself)", RegCopyTreeW(a, NULL, k));
    printf("K-more: the value is %s\n", RegQueryValueExW(k, L"v", NULL, NULL, NULL, NULL) ? "not copied" : "copied");
    SAY_KEY("K-more: RegCopyTreeW(above itself)", RegCopyTreeW(k, NULL, a));
    SAY_KEY("K-more: RegCopyTreeW(beside itself)", RegCopyTreeW(a, NULL, b));
    SAY_KEY("K-more: RegCopyTreeW(a subkey, to its parent)", RegCopyTreeW(key, L"a", key));
    SAY_KEY("K-more: RegCopyTreeW(a subkey, onto itself)", RegCopyTreeW(key, L"a", a));
    RegCloseKey(a), RegCloseKey(b), RegCloseKey(k);
    // Places that are none.
    SAY_KEY("K-more: RegOpenKeyExA(nowhere)", RegOpenKeyExA(HKEY_CURRENT_USER, "Software", 0, KEY_READ, (HKEY *)nowhere));
    SAY_KEY("K-more: RegOpenKeyExA(no place)", RegOpenKeyExA(HKEY_CURRENT_USER, "Software", 0, KEY_READ, NULL));
    SAY_KEY("K-more: RegCreateKeyExA(no place)", RegCreateKeyExA(key, "x", 0, NULL, 0, KEY_READ, NULL, NULL, NULL));
    k = (HKEY)5;
    SAY_KEY("K-more: RegCreateKeyExW(\"\\x\")", RegCreateKeyExW(key, L"\\x", 0, NULL, 0, KEY_READ, NULL, &k, NULL));
    printf("K-more: the key is then %s\n", !k ? "NULL" : k == (HKEY)5 ? "as it was" : "another");
    VALENTA list[2] = {{.ve_valuename = (char *)"v"}, {.ve_valuename = (char *)"d"}};
    DWORD d = 5;
    RegSetValueExW(key, L"v", 0, REG_SZ, (BYTE *)L"text", 10);
    RegSetValueExW(key, L"d", 0, REG_DWORD, (BYTE *)&d, 4);
    for (int room = 0; room < 14; room++) {
        memset(bytes_, '-', sizeof bytes_), n = room;
        list[0].ve_valuelen = list[1].ve_valuelen = 99;
        LSTATUS r = RegQueryMultipleValuesA(key, list, 2, bytes_, &n);
        sprintf(what, "K-more: RegQueryMultipleValuesA(%d), %lu and %lu", room, list[0].ve_valuelen, list[1].ve_valuelen);
        bytes(what, r, n, bytes_);
    }
    n = 40;
    SAY_KEY("K-more: RegQueryMultipleValuesA(no buffer)", RegQueryMultipleValuesA(key, list, 2, NULL, &n));
    SAY_KEY("K-more: RegQueryMultipleValuesA(no size)", RegQueryMultipleValuesA(key, list, 2, bytes_, NULL));
    SAY_KEY("K-more: RegQueryMultipleValuesA(count 0x7FFFFFFF)", RegQueryMultipleValuesA(key, list, 0x7FFFFFFF, bytes_, &n));
    n = 40, list[1].ve_valuename = (char *)"none";
    SAY_KEY("K-more: RegQueryMultipleValuesA(one missing)", RegQueryMultipleValuesA(key, list, 2, bytes_, &n));
    gone();
}

static const struct part parts[] = {
    {"K-names", k_names, ASKED},       {"K-utf8", k_utf8, ASKED},       {"K-utf8-child", k_utf8_child, INNER},
    {"K-grow", k_grow, ASKED},         {"K-self", k_self, ASKED},       {"K-answers", k_answers, ASKED},   {"K-more", k_more, ASKED},
    {"K-override", k_override, OWN},   {"K-count", k_count, OWN},       {"L-registry", l_registry, OWN},
};
EDGES("m11_kernelbase_registry", parts)
