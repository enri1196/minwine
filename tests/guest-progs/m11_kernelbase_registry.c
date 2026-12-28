// level: crt
// link: advapi32 shlwapi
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
//   check K-classes   a key of HKEY_CLASSES_ROOT that is open while the root is replaced
//   check K-link      a link whose parent is not there yet
//   check K-user      another user's hive that is loaded before the user's own key is opened
//   check K-ask       sizes and copies that the second run left open
//   check K-tree      which copies of trees Windows refuses
// minwine's own:
//   check K-override  a predefined key that is replaced while it is used
//   check K-count     a list of values that is said to be longer than memory
//   check L-registry  what stays open or allocated when a pointer is bad
//   check U-close     an HUSKEY that two threads close
//   check U-stale     a closed HUSKEY whose memory the program has got since
//   check U-used      an HUSKEY that one thread closes while another reads a value by it
//   check U-written   a key that a write through an HUSKEY makes is read and closed with it
//   check U-read      what shlwapi is told of an HUSKEY, also of a closed one
//   check U-adopt     two threads give an HUSKEY the same key, or one while the other closes it
//   check L-uskey     what the functions of HUSKEYs leave when a pointer is bad
#include "edges.h"
#include <shlwapi.h>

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
    check(n == 1, "K-self the copy ends where it meets itself");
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
    check(d[0] == 't', "K-answers the data of another type is there");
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
    case 22: RegSetValueExA(key, (char *)nowhere, 0, REG_BINARY, d, 4); break;
    case 23: RegCopyTreeW(key, (WCHAR *)nowhere, key); break;
    case 24: GetComputerNameW((WCHAR *)nowhere, &n); break;
    case 25: SetComputerNameA((char *)nowhere); break;
    }
}
static void l_registry(void) {
    static const char *const names[] = {
        "RegOpenKeyExW", "RegOpenKeyExA", "RegCreateKeyExW", "RegCreateKeyExW (disposition)", "RegOpenCurrentUser",
        "RegQueryValueExW", "RegQueryValueExA", "RegGetValueW", "RegGetValueA", "RegGetValueW (expanded)", "RegEnumKeyExW",
        "RegEnumKeyExA", "RegEnumValueW", "RegEnumValueA", "RegQueryInfoKeyW", "RegQueryMultipleValuesW",
        "RegQueryMultipleValuesA", "RegSetValueExA", "RegSetKeyValueW", "RegDeleteKeyValueA", "RegCreateKeyExA", "RegLoadKeyA",
        "RegSetValueExA (binary)", "RegCopyTreeW", "GetComputerNameW", "SetComputerNameA"};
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
    // A value of HKEY_CURRENT_USER itself, by an empty path.
    RegSetValueExW(HKEY_CURRENT_USER, L"m11-kernelbase", 0, REG_SZ, (BYTE *)L"yes", 8);
    check(SHRegGetBoolUSValueW(L"", L"m11-kernelbase", FALSE, FALSE), "K-more a value of the root");
    RegDeleteValueW(HKEY_CURRENT_USER, L"m11-kernelbase");
    // The end of a converted text's place.
    char name[40], room[40];
    DWORD size = sizeof room;
    memset(room, '-', sizeof room), n = sizeof name;
    RegSetValueExW(key, L"s", 0, REG_SZ, (BYTE *)L"text", 10);
    LSTATUS e = RegEnumValueA(key, 0, name, &n, NULL, NULL, (BYTE *)room, &size);
    bytes("K-more: RegEnumValueA(text)", e, size, room);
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

// ------------------------------------------------------------ which key it is

#define CLASS L"Software\\Classes\\m11-kernelbase"
static void k_classes(void) {
    HKEY before = NULL, other, sub, k = NULL;
    fresh();
    RegCreateKeyExW(key, L"other", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &other, NULL);
    RegCreateKeyExW(HKEY_CURRENT_USER, CLASS, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &k, NULL);
    RegCreateKeyExW(k, L"sub", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &sub, NULL);
    RegCloseKey(k), RegCloseKey(sub);
    check(!RegOpenKeyExW(HKEY_CLASSES_ROOT, L"m11-kernelbase", 0, KEY_READ, &before), "K-classes the class is there");
    check(!RegOverridePredefKey(HKEY_CLASSES_ROOT, other), "K-classes another root");
    k = NULL;
    LSTATUS r = RegOpenKeyExW(before, L"sub", 0, KEY_READ, &k);
    printf("K-classes: a key below the open one: %ld\n", r);
    check(!r, "K-classes the open key is where it was");
    RegCloseKey(k);
    r = RegOpenKeyExW(HKEY_CLASSES_ROOT, L"m11-kernelbase", 0, KEY_READ, &k);
    printf("K-classes: the class below the other root: %ld\n", r);
    check(r == ERROR_FILE_NOT_FOUND, "K-classes the root is another");
    RegOverridePredefKey(HKEY_CLASSES_ROOT, NULL);
    RegCloseKey(before), RegCloseKey(other);
    RegDeleteTreeW(HKEY_CURRENT_USER, CLASS);
    gone();
}
static void k_link(void) {
    HKEY link = NULL, k = NULL;
    LSTATUS(NTAPI * delete_key)(HANDLE) = (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtDeleteKey");
    fresh();
    LSTATUS r = RegCreateKeyExW(key, L"above\\link", 0, NULL, REG_OPTION_VOLATILE | REG_OPTION_CREATE_LINK,
                                KEY_ALL_ACCESS | KEY_CREATE_LINK, NULL, &link, NULL);
    printf("K-link: a link below a key that is not there: %ld\n", r);
    check(r == ERROR_FILE_NOT_FOUND, "K-link no keys above a link");
    r = RegOpenKeyExW(key, L"above", 0, KEY_ALL_ACCESS, &k);
    printf("K-link: the key above it: %ld\n", r);
    check(r == ERROR_FILE_NOT_FOUND, "K-link the key above it");
    // Windows leaves a link there that leads nowhere, and that RegDeleteTree cannot delete
    // (run B31).
    r = RegOpenKeyExW(key, L"above", REG_OPTION_OPEN_LINK, KEY_ALL_ACCESS, &k);
    printf("observe K-link: a link above it: %ld\n", r);
    if (!r)
        delete_key(k), RegCloseKey(k);
    // One whose key above is there.
    RegCreateKeyExW(key, L"above", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);
    r = RegCreateKeyExW(key, L"above\\link", 0, NULL, REG_OPTION_VOLATILE | REG_OPTION_CREATE_LINK,
                        KEY_ALL_ACCESS | KEY_CREATE_LINK, NULL, &link, NULL);
    printf("K-link: a link below a key that is there: %ld\n", r);
    check(!r, "K-link a link");
    printf("K-link: the link, which leads nowhere: %ld\n", RegOpenKeyExW(key, L"above\\link", 0, KEY_READ, &k));
    r = RegOpenKeyExW(key, L"above\\link", REG_OPTION_OPEN_LINK, KEY_READ, &k);
    printf("K-link: the link itself: %ld\n", r);
    if (!r)
        RegCloseKey(k);
    delete_key(link);
    RegCloseKey(link);
    gone();
}
static void allow(const WCHAR *name) {
    HANDLE token;
    TOKEN_PRIVILEGES p = {.PrivilegeCount = 1, .Privileges[0].Attributes = SE_PRIVILEGE_ENABLED};
    OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &token);
    LookupPrivilegeValueW(NULL, name, &p.Privileges[0].Luid);
    AdjustTokenPrivileges(token, FALSE, &p, 0, NULL, NULL);
    CloseHandle(token);
}
#define ANOTHER L"S-1-5-21-0-0-0-1000"
static void k_user(void) {
    HKEY k;
    fresh_with(0);
    RegCreateKeyExW(key, L"hive", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL);
    allow(L"SeBackupPrivilege"), allow(L"SeRestorePrivilege");
    DeleteFileW(L"user.hiv");
    check(!RegSaveKeyExW(k, L"user.hiv", NULL, REG_LATEST_FORMAT), "K-user a hive");
    RegCloseKey(k);
    LSTATUS r = RegLoadKeyW(HKEY_USERS, ANOTHER, L"user.hiv");
    check(!r, "K-user another user's key");
    if (!r) {
        check(!alone("K-user-child"), "K-user the user is the same");
        check(!RegUnLoadKeyW(HKEY_USERS, ANOTHER), "K-user the hive can go");
    }
    DeleteFileW(L"user.hiv");
    gone();
}
static void k_user_child(void) {
    HKEY user, k;
    LSTATUS r = RegOpenKeyExW(HKEY_CURRENT_USER, PATH, 0, KEY_READ, &k);
    printf("K-user: the test's key below HKEY_CURRENT_USER: %ld\n", r);
    check(!r, "K-user HKEY_CURRENT_USER");
    r = RegOpenCurrentUser(KEY_READ, &user);
    check(!r && !RegOpenKeyExW(user, PATH, 0, KEY_READ, &k), "K-user RegOpenCurrentUser");
}

// What run B30 left open.
static void k_ask(void) {
    HKEY a, b, k;
    BYTE d[100];
    char text[40], what[100];
    WCHAR w[40];
    DWORD n, m, t;
    fresh_with(0);
    // The key after a failure.
    k = (HKEY)5;
    SAY_KEY("K-ask: RegCreateKeyExW(options 0x100)", RegCreateKeyExW(key, L"x", 0, NULL, 0x100, KEY_READ, NULL, &k, NULL));
    printf("K-ask: the key is then %s\n", !k ? "NULL" : k == (HKEY)5 ? "as it was" : "another");
    k = (HKEY)5;
    SAY_KEY("K-ask: RegCreateKeyExW(a long name)", RegCreateKeyExW(key, name_of(300), 0, NULL, 0, KEY_READ, NULL, &k, NULL));
    printf("K-ask: the key is then %s\n", !k ? "NULL" : k == (HKEY)5 ? "as it was" : "another");
    k = (HKEY)5;
    SAY_KEY("K-ask: RegCreateKeyExW(reserved 1)", RegCreateKeyExW(key, L"x", 1, NULL, 0, KEY_READ, NULL, &k, NULL));
    printf("K-ask: the key is then %s\n", !k ? "NULL" : k == (HKEY)5 ? "as it was" : "another");
    k = (HKEY)5;
    SAY_KEY("K-ask: RegCreateKeyExW(no such key)", RegCreateKeyExW((HKEY)0x12344, L"x", 0, NULL, 0, KEY_READ, NULL, &k, NULL));
    printf("K-ask: the key is then %s\n", !k ? "NULL" : k == (HKEY)5 ? "as it was" : "another");
    n = 10;
    SAY_KEY("K-ask: RegQueryValueExW(missing, nowhere)", RegQueryValueExW(key, L"missing", NULL, NULL, nowhere, &n));
    n = 10;
    SAY_KEY("K-ask: RegQueryValueExA(missing, nowhere)", RegQueryValueExA(key, "missing", NULL, NULL, nowhere, &n));
    t = 9, n = 10;
    SAY_KEY("K-ask: RegGetValueW(a missing key)", RegGetValueW(key, L"missing", L"v", RRF_RT_ANY, &t, d, &n));
    printf("K-ask: the type is then %lu, the size %lu\n", t, n);
    t = 9, n = 10;
    SAY_KEY("K-ask: RegGetValueW(a missing value)", RegGetValueW(key, NULL, L"missing", RRF_RT_ANY, &t, d, &n));
    printf("K-ask: the type is then %lu, the size %lu\n", t, n);
    // A text that becomes longer than what is stored.
    SetEnvironmentVariableW(L"M11X", L"0123456789");
    RegSetValueExW(key, L"e", 0, REG_EXPAND_SZ, (BYTE *)L"%M11X%z", 16);
    RegSetValueExW(key, L"f", 0, REG_EXPAND_SZ, (BYTE *)L"%M11X%z", 14);
    for (int open = 0; open < 2; open++)
        for (int room = -1; room < 28; room++) {
            memset(text, '-', sizeof text), n = room;
            LSTATUS r = RegGetValueA(key, NULL, open ? "f" : "e", RRF_RT_ANY, &t, room < 0 ? NULL : text, &n);
            sprintf(what, "K-ask: RegGetValueA(%s, %d), type %lu", open ? "f" : "e", room, t);
            bytes(what, r, n, text);
            memset(w, '-', sizeof w), n = room;
            r = RegGetValueW(key, NULL, open ? L"f" : L"e", RRF_RT_ANY, &t, room < 0 ? NULL : w, &n);
            sprintf(what, "K-ask: RegGetValueW(%s, %d), type %lu", open ? "f" : "e", room, t);
            bytes(what, r, n, (char *)w);
        }
    // A name that does not fit, whose data does.
    RegDeleteTreeW(key, NULL);
    RegSetValueExW(key, L"name", 0, REG_SZ, (BYTE *)L"text", 10);
    for (int room = 0; room < 6; room++) {
        n = room, m = 100, t = 9, memset(d, '-', sizeof d), memset(w, '-', sizeof w);
        LSTATUS r = RegEnumValueW(key, 0, w, &n, NULL, &t, d, &m);
        sprintf(what, "K-ask: RegEnumValueW(name in %d), type %lu, data's size %lu, first 0x%X", room, t, m, d[0]);
        bytes(what, r, n, (char *)w);
        n = room, m = 100, t = 9, memset(d, '-', sizeof d), memset(text, '-', sizeof text);
        r = RegEnumValueA(key, 0, text, &n, NULL, &t, d, &m);
        sprintf(what, "K-ask: RegEnumValueA(name in %d), type %lu, data's size %lu, first 0x%X", room, t, m, d[0]);
        bytes(what, r, n, text);
    }
    RegCreateKeyExW(key, L"k", 0, L"class", 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);
    for (int room = 0; room < 8; room++) {
        n = 40, m = room, memset(d, '-', sizeof d), memset(text, '-', sizeof text);
        LSTATUS r = RegEnumKeyExA(key, 0, text, &n, NULL, (char *)d, &m, NULL);
        sprintf(what, "K-ask: RegEnumKeyExA(class in %d), the name's size %lu, first 0x%X", room, n, text[0]);
        bytes(what, r, m, (char *)d);
        n = 40, m = room, memset(d, '-', sizeof d), memset(w, '-', sizeof w);
        r = RegEnumKeyExW(key, 0, w, &n, NULL, (WCHAR *)d, &m, NULL);
        sprintf(what, "K-ask: RegEnumKeyExW(class in %d), the name's size %lu, first 0x%X", room, n, w[0]);
        bytes(what, r, m, (char *)d);
    }
    // A class that does not fit: the A form cuts it and gives the name, the W form gives
    // nothing (run B32).
    n = 40, m = 3, memset(d, '-', sizeof d), memset(text, '-', sizeof text);
    LSTATUS cut = RegEnumKeyExA(key, 0, text, &n, NULL, (char *)d, &m, NULL);
    check(cut == ERROR_MORE_DATA && n == 1 && m == 3 && !strcmp(text, "k") && !strcmp((char *)d, "cl"), "K-ask a class is cut");
    n = 40, m = 3, memset(d, '-', sizeof d), memset(w, '-', sizeof w);
    cut = RegEnumKeyExW(key, 0, w, &n, NULL, (WCHAR *)d, &m, NULL);
    check(cut == ERROR_MORE_DATA && n == 40 && m == 0 && w[0] == 0x2D2D && d[0] == '-', "K-ask a class is not cut");
    VALENTA one_a = {.ve_valuename = (char *)"name"};
    for (int room = 0; room < 12; room++) {
        memset(text, '-', sizeof text), n = room, one_a.ve_valuelen = 99;
        LSTATUS r = RegQueryMultipleValuesA(key, &one_a, 1, text, &n);
        sprintf(what, "K-ask: RegQueryMultipleValuesA(%d), %lu", room, one_a.ve_valuelen);
        bytes(what, r, n, text);
    }
    // A text behind data of an odd size.
    RegSetValueExW(key, L"odd", 0, REG_BINARY, (BYTE *)"abc", 3);
    VALENTA two[2] = {{.ve_valuename = (char *)"odd"}, {.ve_valuename = (char *)"name"}};
    for (int room = 6; room < 16; room += 3) {
        memset(text, '-', sizeof text), n = room, two[1].ve_valuelen = 99;
        LSTATUS r = RegQueryMultipleValuesA(key, two, 2, text, &n);
        sprintf(what, "K-ask: RegQueryMultipleValuesA(odd and text, %d), %lu", room, two[1].ve_valuelen);
        bytes(what, r, n, text);
    }
    VALENTW two_w[2] = {{.ve_valuename = (WCHAR *)L"odd"}, {.ve_valuename = (WCHAR *)L"name"}};
    memset(d, '-', sizeof d), n = 40;
    LSTATUS r_w = RegQueryMultipleValuesW(key, two_w, 2, (WCHAR *)d, &n);
    bytes("K-ask: RegQueryMultipleValuesW(odd and text)", r_w, n, (char *)d);
    // Places that nobody may touch, when there is nothing for them or when it does not fit.
    n = 3;
    SAY_KEY("K-ask: RegQueryValueExW(short, nowhere)", RegQueryValueExW(key, L"name", NULL, NULL, nowhere, &n));
    n = 3;
    SAY_KEY("K-ask: RegQueryValueExA(short, nowhere)", RegQueryValueExA(key, "name", NULL, NULL, nowhere, &n));
    n = 40;
    SAY_KEY("K-ask: RegGetValueW(missing, nowhere)", RegGetValueW(key, NULL, L"missing", RRF_RT_ANY, NULL, nowhere, &n));
    n = 40;
    SAY_KEY("K-ask: RegGetValueA(missing, nowhere)", RegGetValueA(key, NULL, "missing", RRF_RT_ANY, NULL, nowhere, &n));
    n = 40, m = 40;
    SAY_KEY("K-ask: RegEnumValueW(9, nowhere)", RegEnumValueW(key, 9, (WCHAR *)nowhere, &n, NULL, NULL, nowhere, &m));
    n = 40, m = 40;
    SAY_KEY("K-ask: RegEnumKeyExW(9, nowhere)", RegEnumKeyExW(key, 9, (WCHAR *)nowhere, &n, NULL, NULL, NULL, NULL));
    n = 40, m = 40;
    LSTATUS past = RegEnumValueW(key, 9, (WCHAR *)nowhere, &n, NULL, NULL, nowhere, &m);
    n = 40;
    check(past == ERROR_NO_MORE_ITEMS && RegEnumKeyExW(key, 9, (WCHAR *)nowhere, &n, NULL, NULL, NULL, NULL) == past,
          "K-ask nothing is touched past the last");
    SAY_KEY("K-ask: RegQueryValueExW(missing, size nowhere)", RegQueryValueExW(key, L"missing", NULL, NULL, d, (DWORD *)nowhere));
    SAY_KEY("K-ask: RegQueryValueExW(missing, type nowhere)", RegQueryValueExW(key, L"missing", NULL, (DWORD *)nowhere, NULL, NULL));
    static VALENTW many[70000];
    static BYTE all[700000];
    for (int i = 0; i < 70000; i++)
        many[i].ve_valuename = (WCHAR *)L"name";
    static const DWORD counts[] = {4096, 4097, 5000, 65536, 65537, 70000};
    for (int i = 0; i < 6; i++) {
        n = sizeof all;
        sprintf(what, "K-ask: RegQueryMultipleValuesW(%lu values)", counts[i]);
        SAY_KEY(what, RegQueryMultipleValuesW(key, many, counts[i], (WCHAR *)all, &n));
        printf("K-ask: the size is then %lu\n", n);
    }
    // Copies of trees near themselves.
#define COPY(what, from, sub, to)                                                                         \
    do {                                                                                                  \
        RegDeleteTreeW(key, NULL);                                                                        \
        RegCreateKeyExW(key, L"a\\c\\d", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);     \
        RegCreateKeyExW(key, L"ab\\e", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);       \
        RegCreateKeyExW(key, L"g", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);           \
        RegSetKeyValueW(key, L"g", L"v", REG_SZ, L"text", 10);                                            \
        RegCreateKeyExW(key, from, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &a, NULL);                           \
        RegCreateKeyExW(key, to, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &b, NULL);                             \
        SAY_KEY("K-ask: RegCopyTreeW(" what ")", RegCopyTreeW(a, sub, b));                                \
        DWORD keys_ = 0, values_ = 0;                                                                     \
        RegQueryInfoKeyW(b, NULL, NULL, NULL, &keys_, NULL, NULL, &values_, NULL, NULL, NULL, NULL);      \
        printf("K-ask: there are then %lu keys and %lu values\n", keys_, values_);                        \
        RegCloseKey(a), RegCloseKey(b);                                                                   \
    } while (0)
    COPY("the key, to a\\c\\d", L"", NULL, L"a\\c\\d");
    COPY("a, to the key", L"a", NULL, L"");
    COPY("a\\c, to the key", L"a\\c", NULL, L"");
    COPY("a\\c, to a", L"a\\c", NULL, L"a");
    COPY("a, onto itself", L"a", NULL, L"a");
    COPY("g without keys, to the key", L"g", NULL, L"");
    COPY("g without keys, as a subkey, to the key", L"", L"g", L"");
    COPY("a, as a subkey, to the key", L"", L"a", L"");
    COPY("a, as a subkey, to a", L"", L"a", L"a");
    COPY("a, as a subkey, to ab", L"", L"a", L"ab");
    COPY("ab, to a", L"ab", NULL, L"a");
    COPY("a, to ab", L"a", NULL, L"ab");
    COPY("a, to a\\c", L"a", NULL, L"a\\c");
    COPY("a, to a\\new", L"a", NULL, L"a\\new");
    gone();
    // The computer's name.
    SAY("K-ask: GetComputerNameW(no size)", GetComputerNameW(w, NULL));
    SAY("K-ask: GetComputerNameW(size nowhere)", GetComputerNameW(w, (DWORD *)nowhere));
    n = 40;
    SAY("K-ask: GetComputerNameW(no buffer)", GetComputerNameW(NULL, &n));
    printf("K-ask: the size is then %s\n", n == 40 ? "as it was" : "another");
    n = 40;
    SAY("K-ask: GetComputerNameW(nowhere)", GetComputerNameW((WCHAR *)nowhere, &n));
    n = 40;
    SAY("K-ask: GetComputerNameA(nowhere)", GetComputerNameA((char *)nowhere, &n));
    n = 40;
    SAY("K-ask: GetComputerNameExW(no type 99)", GetComputerNameExW(99, w, &n));
    SAY("K-ask: GetComputerNameExW(size nowhere)", GetComputerNameExW(0, w, (DWORD *)nowhere));
}

// Where RegCopyTreeW refuses a copy that is of no key to one below it: the class, the
// depth and the name of both keys, and whether one is the parent of the other.
static void k_tree(void) {
    static const struct {
        const char *what;
        const WCHAR *from, *from_class, *to, *to_class;
        LSTATUS wanted;
    } trees[] = {
        {"to the parent, no class", L"p\\c", NULL, L"p", NULL, 0},
        {"to the parent of class", L"p\\c", NULL, L"p", L"class", 0},
        {"of class to the parent", L"p\\c", L"class", L"p", NULL, 0},
        {"to the grandparent", L"p\\q\\c", NULL, L"p", NULL, 0},
        {"to a sister", L"p\\c", NULL, L"p\\d", NULL, 0},
        {"to a sister of class", L"p\\c", NULL, L"p\\d", L"class", 87},
        {"to a cousin", L"p\\c", NULL, L"q\\d", NULL, 0},
        {"to a key with a long name", L"p\\c", NULL, L"q\\a-name-of-thirty-letters-or-so", NULL, 0},
        {"of a key with a long name", L"p\\a-name-of-thirty-letters-or-so", NULL, L"q", NULL, 0},
        {"to a name that begins alike", L"p", NULL, L"pq", NULL, 0},
        {"to a shorter name", L"pq", NULL, L"p", NULL, 0},
        {"of class to a sister", L"p", L"class", L"q", NULL, 87},
        {"of class to a sister of it", L"p", L"class", L"q", L"class", 0},
        {"of class to a sister of CLASS", L"p", L"class", L"q", L"CLASS", 0},
        {"of class to a sister of another", L"p", L"class", L"q", L"other", 87},
        {"of class to one of a longer", L"p", L"class", L"q", L"classes", 87},
    };
    fresh_with(0);
    for (int i = 0; i < (int)(sizeof trees / sizeof *trees); i++)
        for (int full = 0; full < 2; full++) {
            HKEY a, b, k;
            char what[120];
            DWORD keys = 0, values = 0;
            RegDeleteTreeW(key, NULL);
            RegCreateKeyExW(key, trees[i].from, 0, (WCHAR *)trees[i].from_class, 0, KEY_ALL_ACCESS, NULL, &a, NULL);
            RegCreateKeyExW(key, trees[i].to, 0, (WCHAR *)trees[i].to_class, 0, KEY_ALL_ACCESS, NULL, &b, NULL);
            RegSetValueExW(a, L"v", 0, REG_SZ, (BYTE *)L"text", 10);
            if (full)
                RegCreateKeyExW(a, L"below", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);
            sprintf(what, "K-tree: %s%s", trees[i].what, full ? ", with a key" : "");
            LSTATUS copied = RegCopyTreeW(a, NULL, b);
            RegQueryInfoKeyW(b, NULL, NULL, NULL, &keys, NULL, NULL, &values, NULL, NULL, NULL, NULL);
            printf("%s: %ld\n", what, copied);
            check(copied == trees[i].wanted && values == !copied, "K-tree keys of one class are copied");
            printf("K-tree: there are then %lu keys and %lu values\n", keys, values);
            RegCloseKey(a), RegCloseKey(b);
        }
    // The class of the keys above one that is made, and keys that are in both, of other classes.
    {
        HKEY a, b, k;
        WCHAR class[40] = L"";
        DWORD n = 40, keys = 0, values = 0;
        RegDeleteTreeW(key, NULL);
        RegCreateKeyExW(key, L"p\\c", 0, (WCHAR *)L"class", 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);
        RegOpenKeyExW(key, L"p", 0, KEY_ALL_ACCESS, &a);
        RegQueryInfoKeyW(a, class, &n, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL);
        printf("K-tree: the class of a key above one made with a class: \"%ls\"\n", class);
        check(!wcscmp(class, L"class"), "K-tree the keys above get the class");
        RegCloseKey(a);
        RegCreateKeyExW(key, L"one", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &a, NULL);
        RegCreateKeyExW(key, L"two", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &b, NULL);
        RegSetValueExW(a, L"v", 0, REG_SZ, (BYTE *)L"text", 10);
        RegCreateKeyExW(a, L"a", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);
        RegCreateKeyExW(a, L"b", 0, (WCHAR *)L"class", 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);
        RegCreateKeyExW(a, L"c", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);
        RegCreateKeyExW(b, L"b", 0, (WCHAR *)L"other", 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);
        SAY_KEY("K-tree: a key below it is there with another class", RegCopyTreeW(a, NULL, b));
        RegQueryInfoKeyW(b, NULL, NULL, NULL, &keys, NULL, NULL, &values, NULL, NULL, NULL, NULL);
        printf("K-tree: there are then %lu keys and %lu values\n", keys, values);
        RegCloseKey(a), RegCloseKey(b);
    }
    // The same with the key of the test, its class and its handle.
    for (int again = 0; again < 2; again++) {
        HKEY a, b;
        RegDeleteTreeW(key, NULL);
        RegSetKeyValueW(key, L"s", L"v", REG_SZ, L"text", 10);
        RegOpenKeyExW(key, L"s", 0, KEY_ALL_ACCESS, &a);
        RegOpenKeyExW(HKEY_CURRENT_USER, PATH, 0, KEY_ALL_ACCESS, &b);
        SAY_KEY("K-tree: a key to the test's", RegCopyTreeW(a, NULL, again ? b : key));
        RegCreateKeyExW(HKEY_CURRENT_USER, PATH L"-other", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &b, NULL);
        SAY_KEY("K-tree: a key to one beside the test's", RegCopyTreeW(a, NULL, b));
        SAY_KEY("K-tree: the test's to one beside it", RegCopyTreeW(key, NULL, b));
        RegDeleteTreeW(HKEY_CURRENT_USER, PATH L"-other");
        RegCloseKey(a), RegCloseKey(b);
    }
    gone();
    // Neither the name nor the class fits.
    WCHAR name[40], class[40];
    fresh_with(0);
    HKEY k;
    RegCreateKeyExW(key, L"a-name", 0, (WCHAR *)L"a-class", 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);
    for (int rooms = 0; rooms < 9; rooms++) {
        DWORD n = rooms, c = 3;
        LSTATUS r = RegEnumKeyExW(key, 0, name, &n, NULL, class, &c, NULL);
        printf("K-tree: RegEnumKeyExW, room %d and 3: %ld, sizes %lu and %lu\n", rooms, r, n, c);
        char narrow[40], narrow_class[40];
        n = rooms, c = 3;
        r = RegEnumKeyExA(key, 0, narrow, &n, NULL, narrow_class, &c, NULL);
        printf("K-tree: RegEnumKeyExA, room %d and 3: %ld, sizes %lu and %lu\n", rooms, r, n, c);
    }
    gone();
}

// ------------------------------------------------------------ HUSKEYs

static HUSKEY volatile user_key;
static volatile LONG turn, told;
static volatile DWORD theirs;
static DWORD WINAPI closes(void *p) {
    (void)p;
    for (LONG seen = 0;; seen++) {
        while (turn == seen)
            YieldProcessor();
        if (stop)
            return 0;
        theirs = SHRegCloseUSKey(user_key);
        InterlockedIncrement(&told);
    }
}
static void u_close(void) {
    int both = 0, none = 0, rounds = 0;
    fresh();
    HANDLE t = run(closes, NULL);
    for (DWORD end = GetTickCount() + 4000; GetTickCount() < end && !both; rounds++) {
        HUSKEY k;
        if (SHRegOpenUSKeyW(PATH, KEY_READ, NULL, &k, FALSE)) {
            check(0, "U-close a key");
            break;
        }
        user_key = k;
        LONG before = told;
        InterlockedIncrement(&turn);
        for (volatile int i = rounds % 300; i > 0; i--)
            ;
        DWORD own = SHRegCloseUSKey(k);
        while (told == before)
            YieldProcessor();
        both += !own && !theirs, none += own && theirs;
    }
    stop = 1;
    InterlockedIncrement(&turn);
    join(t);
    printf("  %s by both threads, %d by none\n", both ? "a key was closed" : "no key was closed", none);
    check(!both && !none, "U-close one thread closes it");
    check(HeapValidate(GetProcessHeap(), 0, NULL), "U-close the heap is well");
    gone();
}
// What every block of kernelbase's starts with while its handle is open.
#define OPEN_MARK 0x4B535548
static void u_stale(void) {
    HUSKEY k;
    fresh();
    check(!SHRegOpenUSKeyW(PATH, KEY_READ, NULL, &k, FALSE), "U-stale a key");
    check(!SHRegCloseUSKey(k), "U-stale it is closed");
    // The heap gives the same memory again to somebody who asks for as much.
    DWORD *found = NULL;
    HANDLE heap = GetProcessHeap();
    static void *others[4000];
    int n = 0;
    for (SIZE_T size = 8; size <= 64 && !found; size += 8)
        for (int i = 0; i < 400 && !found && n < 4000; i++) {
            void *p = HeapAlloc(heap, HEAP_ZERO_MEMORY, size);
            if (p == (void *)k)
                found = p;
            else
                others[n++] = p;
        }
    printf("  the memory came back: %s\n", found ? "yes" : "no");
    if (found) {
        found[0] = OPEN_MARK;
        DWORD size = 0;
        LSTATUS query = SHRegQueryUSValueW(k, L"v", NULL, NULL, &size, FALSE, NULL, 0);
        DWORD index = 0;
        WCHAR name[8];
        DWORD room = 8;
        LSTATUS next = SHRegEnumUSKeyW(k, index, name, &room, SHREGENUM_DEFAULT);
        LSTATUS deleted = SHRegDeleteUSValueW(k, L"v", SHREGDEL_HKCU);
        HUSKEY below = NULL;
        LSTATUS opened = SHRegOpenUSKeyW(L"x", KEY_READ, k, &below, FALSE);
        LSTATUS closed = SHRegCloseUSKey(k);
        printf("  query %ld, enumerate %ld, delete %ld, open below %ld, close %ld\n", query, next, deleted, opened, closed);
        check(query == 6 && next == 6 && deleted == 6 && opened == 6 && closed == 6, "U-stale a closed handle is refused");
        check(found[0] == OPEN_MARK, "U-stale the program's memory is left alone");
        // It is the program's still: nobody else is given it.
        int again = 0;
        for (SIZE_T size = 8; size <= 64; size += 8)
            for (int i = 0; i < 40 && n < 4000; i++) {
                void *p = HeapAlloc(heap, 0, size);
                again |= p == (void *)found;
                others[n++] = p;
            }
        check(!again, "U-stale the program's memory is not freed");
    }
    check(HeapValidate(heap, 0, NULL), "U-stale the heap is well");
    gone();
}

// The value "v" of the key is 1, that of every other key is 2.
static volatile LONG good, refused, wrong, first_wrong;
static DWORD WINAPI reads(void *p) {
    (void)p;
    while (!stop) {
        HUSKEY k = user_key;
        if (!k)
            continue;
        DWORD v = 0, size = sizeof v;
        LSTATUS r = SHRegQueryUSValueW(k, L"v", NULL, &v, &size, FALSE, NULL, 0);
        if (!r && v == 1)
            good++;
        else if (r == ERROR_INVALID_HANDLE && user_key != k)
            refused++;
        else if (!wrong++)
            first_wrong = r ? r : -(LONG)v;
    }
    return 0;
}
static void u_used(void) {
    int rounds = 0;
    DWORD one = 1, two = 2;
    HKEY other;
    fresh();
    RegSetValueExW(key, L"v", 0, REG_DWORD, (BYTE *)&one, 4);
    RegCreateKeyExW(key, L"other", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &other, NULL);
    RegSetValueExW(other, L"v", 0, REG_DWORD, (BYTE *)&two, 4);
    HANDLE t = run(reads, NULL);
    for (DWORD end = GetTickCount() + 4000; GetTickCount() < end; rounds++) {
        HUSKEY k;
        HKEY others[4];
        if (SHRegOpenUSKeyW(PATH, KEY_READ, NULL, &k, FALSE)) {
            check(0, "U-used a key");
            break;
        }
        user_key = k;
        for (volatile int i = rounds % 3000; i > 0; i--)
            ;
        user_key = NULL;
        SHRegCloseUSKey(k);
        // These get the numbers of the handles that were closed.
        for (int i = 0; i < 4; i++)
            RegOpenKeyExW(key, L"other", 0, KEY_READ, &others[i]);
        for (int i = 0; i < 4; i++)
            RegCloseKey(others[i]);
    }
    stop = 1;
    join(t);
    printf("  %s, first %ld\n", wrong ? "a wrong answer" : "no wrong answer", first_wrong);
    check(good > 0 && !wrong, "U-used a read by a key in use is of that key");
    check(HeapValidate(GetProcessHeap(), 0, NULL), "U-used the heap is well");
    RegCloseKey(other);
    gone();
}

// shlwapi puts the key that a write has made into the handle of kernelbase's.
static void u_written(void) {
    static const WCHAR ours[] = L"user", theirs[] = L"machine";
    HKEY machine;
    RegDeleteTreeW(HKEY_LOCAL_MACHINE, PATH);
    check(!RegCreateKeyExW(HKEY_LOCAL_MACHINE, PATH, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &machine, NULL), "U-written a key");
    RegSetValueExW(machine, L"v", 0, REG_SZ, (BYTE *)theirs, sizeof theirs);
    int read = 0, enumerated = 0, closed = 0;
    DWORD before = 0, after = 0;
    for (int i = 0; i < 40; i++) {
        HUSKEY k;
        WCHAR text[16] = L"";
        DWORD size = sizeof text, n = 0;
        // The first ones may open keys that stay open.
        if (i == 8)
            GetProcessHandleCount(GetCurrentProcess(), &before);
        RegDeleteTreeW(HKEY_CURRENT_USER, PATH);
        if (SHRegOpenUSKeyW(PATH, KEY_READ, NULL, &k, FALSE))
            break;
        SHRegWriteUSValueW(k, L"v", REG_SZ, ours, sizeof ours, SHREGSET_FORCE_HKCU);
        read += !SHRegQueryUSValueW(k, L"v", NULL, text, &size, FALSE, NULL, 0) && !wcscmp(text, ours);
        enumerated += !SHRegQueryInfoUSKeyW(k, NULL, NULL, &n, NULL, SHREGENUM_HKCU) && n == 1;
        closed += !SHRegCloseUSKey(k);
    }
    GetProcessHandleCount(GetCurrentProcess(), &after);
    printf("  %d read, %d asked, %d closed, %ld handles more\n", read, enumerated, closed, (long)(after - before));
    check(read == 40 && enumerated == 40, "U-written the key is seen by both DLLs");
    check(closed == 40 && after == before, "U-written the key is closed");
    RegCloseKey(machine);
    RegDeleteTreeW(HKEY_LOCAL_MACHINE, PATH);
    RegDeleteTreeW(HKEY_CURRENT_USER, PATH);
}

// What shlwapi asks kernelbase for (D1449), by functions that only minwine has.
static LSTATUS(WINAPI *uskey_read)(HUSKEY, HKEY[2], WCHAR *, DWORD *);
static LSTATUS(WINAPI *uskey_adopt)(HUSKEY, HKEY, HKEY);
static int private_functions(void) {
    HMODULE base = GetModuleHandleW(L"kernelbase.dll");
    uskey_read = (void *)GetProcAddress(base, "minwine_uskey_read");
    uskey_adopt = (void *)GetProcAddress(base, "minwine_uskey_adopt");
    check(uskey_read && uskey_adopt, "U the private functions");
    return uskey_read && uskey_adopt;
}
static void u_read(void) {
    static WCHAR path[600], room[600];
    HUSKEY k;
    HKEY keys[2] = {0};
    DWORD n, v = 0, size = 4, one = 1;
    if (!private_functions())
        return;
    // A path of more than 260 characters.
    wcscpy(path, PATH);
    for (int i = 0; i < 5; i++) {
        size_t end = wcslen(path);
        path[end] = L'\\';
        wmemset(path + end + 1, L'a' + i, 90), path[end + 91] = 0;
    }
    DWORD whole = wcslen(path) + 1;
    HKEY deep;
    fresh();
    check(!RegCreateKeyExW(HKEY_CURRENT_USER, path, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &deep, NULL), "U-read a long path");
    RegSetValueExW(deep, L"v", 0, REG_DWORD, (BYTE *)&one, 4);
    RegCloseKey(deep);
    check(!SHRegOpenUSKeyW(path, KEY_READ, NULL, &k, FALSE), "U-read a key");
    DWORD before = handles();
    n = 7;
    check(!uskey_read(k, NULL, NULL, &n) && n == whole, "U-read the length, by a NULL path");
    n = whole - 1, room[0] = L'!';
    check(uskey_read(k, keys, room, &n) == ERROR_MORE_DATA && n == whole && room[0] == L'!', "U-read a room that is too small");
    check(!keys[0] && !keys[1] && handles() == before, "U-read no key is given with an error");
    n = whole;
    check(!uskey_read(k, keys, room, &n) && n == whole && !wcscmp(room, path), "U-read the path");
    check(keys[0] && !keys[1] && handles() == before + 1, "U-read the user's key and no machine's");
    RegCloseKey(keys[0]);
    check(!uskey_read(k, keys, NULL, NULL) && keys[0], "U-read the keys alone");
    check(!uskey_read(k, NULL, NULL, NULL), "U-read nothing");
    // The key is the caller's own.
    check(!SHRegCloseUSKey(k), "U-read it is closed");
    check(!RegQueryValueExW(keys[0], L"v", NULL, NULL, (BYTE *)&v, &size) && v == 1, "U-read the key outlives the handle");
    check(!RegCloseKey(keys[0]), "U-read the caller closes it");
    // A closed handle, no handle and a predefined key.
    HKEY kept[2] = {(HKEY)1, (HKEY)2};
    n = 77, room[0] = L'!';
    check(uskey_read(k, kept, room, &n) == ERROR_INVALID_HANDLE, "U-read a closed handle");
    check(kept[0] == (HKEY)1 && kept[1] == (HKEY)2 && n == 77 && room[0] == L'!', "U-read nothing is given for it");
    check(uskey_read(NULL, kept, NULL, NULL) == ERROR_INVALID_HANDLE, "U-read no handle");
    check(uskey_adopt(k, HKEY_CURRENT_USER, key) == ERROR_INVALID_HANDLE, "U-read a closed handle adopts nothing");
    check(uskey_adopt(NULL, HKEY_CURRENT_USER, key) == ERROR_INVALID_HANDLE, "U-read no handle adopts nothing");
    n = 600;
    check(!uskey_read((HUSKEY)HKEY_CURRENT_USER, kept, room, &n) && n == 1 && !room[0], "U-read a predefined key has no path");
    check(kept[0] == HKEY_CURRENT_USER && kept[1] == HKEY_CURRENT_USER, "U-read it is both keys");
    check(uskey_adopt((HUSKEY)HKEY_CURRENT_USER, HKEY_CURRENT_USER, key) == ERROR_ALREADY_EXISTS, "U-read it adopts nothing");
    gone();
}

// Two threads offer a key for the same root, or one offers it while the other closes the handle.
static HKEY volatile offered;
static volatile int closing;
static LSTATUS offer(HUSKEY k, HKEY mine) {
    LSTATUS r = uskey_adopt(k, HKEY_LOCAL_MACHINE, mine);
    if (r)
        RegCloseKey(mine);
    return r;
}
static DWORD WINAPI offers(void *p) {
    (void)p;
    for (LONG seen = 0;; seen++) {
        while (turn == seen)
            YieldProcessor();
        if (stop)
            return 0;
        theirs = closing ? SHRegCloseUSKey(user_key) : offer(user_key, offered);
        InterlockedIncrement(&told);
    }
}
static void u_adopt(void) {
    HKEY machine, mine, yours, keys[2];
    HUSKEY k;
    if (!private_functions())
        return;
    fresh();
    RegDeleteTreeW(HKEY_LOCAL_MACHINE, PATH);
    check(!SHRegOpenUSKeyW(PATH, KEY_READ, NULL, &k, FALSE), "U-adopt a key of the user's only");
    check(!RegCreateKeyExW(HKEY_LOCAL_MACHINE, PATH, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &machine, NULL), "U-adopt the machine's");
    check(uskey_adopt(k, HKEY_CLASSES_ROOT, machine) == ERROR_INVALID_PARAMETER, "U-adopt another root");
    check(uskey_adopt(k, machine, machine) == ERROR_INVALID_PARAMETER, "U-adopt no root");
    check(uskey_adopt(k, HKEY_LOCAL_MACHINE, NULL) == ERROR_INVALID_PARAMETER, "U-adopt no key");
    check(uskey_adopt(k, HKEY_CURRENT_USER, machine) == ERROR_ALREADY_EXISTS, "U-adopt a root that has one");
    check(!uskey_read(k, keys, NULL, NULL) && !keys[1], "U-adopt none was taken");
    RegCloseKey(keys[0]);
    SHRegCloseUSKey(k);
    HANDLE t = run(offers, NULL);
    for (int kind = 0; kind < 2; kind++) {
        int rounds = 0, one = 0, seen = 0, closed = 0, own_taken = 0, odd = 0;
        DWORD before = 0;
        closing = kind;
        for (DWORD end = GetTickCount() + 3000; GetTickCount() < end; rounds++) {
            if (rounds == 8)
                before = handles();
            // A handle that has the user's key only.
            RegCloseKey(machine);
            RegDeleteTreeW(HKEY_LOCAL_MACHINE, PATH);
            if (SHRegOpenUSKeyW(PATH, KEY_READ, NULL, &k, FALSE))
                break;
            RegCreateKeyExW(HKEY_LOCAL_MACHINE, PATH, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &machine, NULL);
            RegOpenKeyExW(HKEY_LOCAL_MACHINE, PATH, 0, KEY_READ, &mine);
            yours = NULL;
            if (!kind)
                RegOpenKeyExW(HKEY_LOCAL_MACHINE, PATH, 0, KEY_READ, &yours);
            user_key = k, offered = yours;
            LONG was = told;
            InterlockedIncrement(&turn);
            for (volatile int i = rounds % 300; i > 0; i--)
                ;
            LSTATUS own = offer(k, mine);
            while (told == was)
                YieldProcessor();
            own_taken += !own;
            if (kind) {
                // Taken and closed with the handle, or refused.
                closed += !theirs;
                odd += own && own != ERROR_INVALID_HANDLE;
                continue;
            }
            one += !own != !theirs;
            odd += (own && own != ERROR_ALREADY_EXISTS) || (theirs && theirs != ERROR_ALREADY_EXISTS);
            if (!uskey_read(k, keys, NULL, NULL)) {
                seen += keys[0] && keys[1];
                RegCloseKey(keys[0]), RegCloseKey(keys[1]);
            }
            closed += !SHRegCloseUSKey(k);
        }
        long more = (long)(handles() - before);
        printf("  %s: %s rounds, %s, %ld handles more\n", kind ? "offered while it is closed" : "offered twice", rounds > 50 ? "many" : "few",
               own_taken == rounds ? "always the first" : own_taken ? "the one or the other" : "always the second", more);
        check(rounds > 50 && !odd && closed == rounds, "U-adopt every round ends");
        check(kind || (one == rounds && seen == rounds), "U-adopt one of two is taken");
        check(!more, "U-adopt no key is lost");
    }
    stop = 1;
    InterlockedIncrement(&turn);
    join(t);
    check(HeapValidate(GetProcessHeap(), 0, NULL), "U-adopt the heap is well");
    RegCloseKey(machine);
    RegDeleteTreeW(HKEY_LOCAL_MACHINE, PATH);
    gone();
}

static void bad_us_call(int which) {
    DWORD n = 100;
    BYTE d[100];
    switch (which) {
    case 0: SHRegGetUSValueW(PATH, (WCHAR *)nowhere, NULL, d, &n, FALSE, NULL, 0); break;
    case 1: SHRegGetUSValueW(PATH, L"v", NULL, nowhere, &n, FALSE, NULL, 0); break;
    case 2: SHRegGetUSValueA("Software\\m11-kernelbase-registry", "v", NULL, nowhere, &n, FALSE, NULL, 0); break;
    case 3: SHRegGetBoolUSValueW(PATH, (WCHAR *)nowhere, FALSE, FALSE); break;
    case 4: SHRegSetUSValueW(PATH, (WCHAR *)nowhere, REG_SZ, L"x", 4, SHREGSET_FORCE_HKCU); break;
    case 5: SHRegSetUSValueW(PATH, L"n", REG_SZ, nowhere, 4, SHREGSET_FORCE_HKCU); break;
    case 6: SHRegSetUSValueA("Software\\m11-kernelbase-registry", "n", REG_SZ, nowhere, 4, SHREGSET_FORCE_HKCU); break;
    }
}
static void l_uskey(void) {
    static const char *const names[] = {
        "SHRegGetUSValueW (name)", "SHRegGetUSValueW (data)", "SHRegGetUSValueA (data)", "SHRegGetBoolUSValueW",
        "SHRegSetUSValueW (name)", "SHRegSetUSValueW (data)", "SHRegSetUSValueA (data)"};
    fresh();
    RegSetValueExW(key, L"v", 0, REG_SZ, (BYTE *)L"text", 10);
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++)
        leaves("L-uskey", names[i], bad_us_call, i);
    gone();
}

static const struct part parts[] = {
    {"K-names", k_names, ASKED},       {"K-utf8", k_utf8, ASKED},       {"K-utf8-child", k_utf8_child, INNER},
    {"K-grow", k_grow, ASKED},         {"K-self", k_self, ASKED},       {"K-answers", k_answers, ASKED},   {"K-more", k_more, ASKED},
    {"K-classes", k_classes, ASKED},   {"K-link", k_link, ASKED},       {"K-user", k_user, ASKED},
    {"K-user-child", k_user_child, INNER}, {"K-ask", k_ask, ASKED},     {"K-tree", k_tree, ASKED},     {"U-close", u_close, OWN},     {"L-uskey", l_uskey, OWN},
    {"U-stale", u_stale, OWN},         {"U-used", u_used, OWN},           {"U-written", u_written, OWN},
    {"U-read", u_read, OWN},           {"U-adopt", u_adopt, OWN},
    {"K-override", k_override, OWN},   {"K-count", k_count, OWN},       {"L-registry", l_registry, OWN},
};
EDGES("m11_kernelbase_registry", parts)
