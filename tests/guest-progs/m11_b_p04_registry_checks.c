// level: crt
// link: ntdll advapi32
// ntdll's registry helpers (D1277) by Learn's pages (wdm.h) and phnt.
// Wine's RtlQueryRegistryValues fails the table entries that name a value,
// so there is no golden. An expectation is Learn's unless its comment says
// "inferred", or is native run 51923981536's (D1330): "run r1".

#include "m11_b_p04.h"

typedef ULONG(NTAPI *Routine)(WCHAR *, ULONG, void *, ULONG, void *, void *);
typedef struct {
    Routine QueryRoutine;
    ULONG Flags;
    const WCHAR *Name;
    void *EntryContext;
    ULONG DefaultType;
    const void *DefaultData;
    ULONG DefaultLength;
} Table;

enum { SUBKEY = 1, TOPKEY = 2, REQUIRED = 4, NOVALUE = 8, NOEXPAND = 16, DIRECT = 32, DELETE_IT = 64, TYPECHECK = 256 };
enum { ABSOLUTE_PATH = 0, WINDOWS_NT = 3, USER_KEY = 5, HANDLE_KEY = 0x40000000 };
#define OPTIONAL_KEY 0x80000000u

NT(ULONG) RtlQueryRegistryValues(ULONG, const void *, Table *, void *, void *);
NT(ULONG) RtlQueryRegistryValuesEx(ULONG, const void *, Table *, void *, void *);
NT(ULONG) RtlCheckRegistryKey(ULONG, const void *);
NT(ULONG) RtlCreateRegistryKey(ULONG, const WCHAR *);
NT(ULONG) RtlWriteRegistryValue(ULONG, const WCHAR *, const WCHAR *, ULONG, const void *, ULONG);
NT(ULONG) RtlDeleteRegistryValue(ULONG, const WCHAR *, const WCHAR *);
NT(ULONG) RtlQueryRegistryValueWithFallback(HANDLE, HANDLE, const Unicode *, ULONG, ULONG *, void *, ULONG *);
NT(ULONG) RtlFormatCurrentUserKeyPath(Unicode *);
NT(ULONG) RtlOpenCurrentUser(ACCESS_MASK, HANDLE *);
NT(void) RtlFreeUnicodeString(Unicode *);
NT(ULONG) LdrOpenImageFileOptionsKey(const Unicode *, BOOLEAN, HANDLE *);
NT(ULONG) LdrQueryImageFileKeyOption(HANDLE, const WCHAR *, ULONG, void *, ULONG, ULONG *);
NT(ULONG) LdrQueryImageFileExecutionOptions(const Unicode *, const WCHAR *, ULONG, void *, ULONG, ULONG *);
NT(ULONG) LdrQueryImageFileExecutionOptionsEx(const Unicode *, const WCHAR *, ULONG, void *, ULONG, ULONG *, BOOLEAN);
NT(ULONG) RtlGetPersistedStateLocation(const WCHAR *, const WCHAR *, const WCHAR *, ULONG, WCHAR *, ULONG, ULONG *);
NT(ULONG) NtClose(HANDLE);

#define KEY L"Software\\m11_b_p04_registry"

// What the routine saw, one "name:type:text or length;" per call.
static WCHAR seen[512];
static ULONG answer;
static int calls;

static ULONG NTAPI note(WCHAR *name, ULONG type, void *data, ULONG len, void *context, void *entry) {
    WCHAR one[128];
    calls++;
    CHECK(context == (void *)0x77);
    if (type == REG_SZ || type == REG_EXPAND_SZ)
        swprintf(one, 128, L"%ls:%lu:%ls", name, type, (WCHAR *)data);
    else
        swprintf(one, 128, L"%ls:%lu:%lu", name ? name : L"-", type, len);
    lstrcatW(seen, one);
    lstrcatW(seen, entry ? L"!;" : L";");
    return answer;
}

static ULONG query_at(ULONG relative, const void *path, Table *t) {
    seen[0] = 0;
    calls = 0;
    return RtlQueryRegistryValues(relative, path, t, (void *)0x77, NULL);
}
#define QUERY(...) query_at(USER_KEY, KEY, (Table[]){__VA_ARGS__, {0}})
#define SEEN(text) CHECK(!lstrcmpW(seen, text) || (printf("    saw '%ls'\n", seen), 0))

static ULONG write(const WCHAR *path, const WCHAR *name, ULONG type, const void *data, ULONG size) {
    return RtlWriteRegistryValue(USER_KEY, path, name, type, data, size);
}

static void setup(void) {
    EQUAL(RtlCheckRegistryKey(USER_KEY, KEY), 0xC0000034);
    // Learn: a missing key is created, when it is the last of its path.
    EQUAL(write(KEY, L"count", REG_DWORD, &(DWORD){0x1234}, 4), 0);
    EQUAL(RtlCheckRegistryKey(USER_KEY, KEY), 0);
    EQUAL(RtlCreateRegistryKey(USER_KEY, KEY L"\\sub"), 0);
    EQUAL(RtlCreateRegistryKey(USER_KEY, KEY L"\\sub"), 0);
    CHECK(RtlCreateRegistryKey(USER_KEY, KEY L"\\none\\sub"));
    EQUAL(write(KEY, L"text", REG_SZ, L"lathe", 12), 0);
    EQUAL(write(KEY, L"path", REG_EXPAND_SZ, L"%M11P04%\\bin", 26), 0);
    EQUAL(write(KEY, L"list", REG_MULTI_SZ, L"one\0two\0", 18), 0);
    EQUAL(write(KEY, L"blob", REG_BINARY, "0123456789", 10), 0);
    EQUAL(write(KEY L"\\sub", L"inner", REG_SZ, L"deep", 10), 0);
    SetEnvironmentVariableW(L"M11P04", L"D:\\shop");
}

static void routines(void) {
    EQUAL(QUERY({note, 0, L"text", (void *)1}, {note, 0, L"gone"}, {note, 0, L"count"}), 0);
    SEEN(L"text:1:lathe!;count:4:4;");
    EQUAL(QUERY({note, 0, L"path"}, {note, 0, L"list"}), 0);
    SEEN(L"path:1:D:\\shop\\bin;list:1:one;list:1:two;");
    EQUAL(QUERY({note, NOEXPAND, L"path"}, {note, NOEXPAND, L"list"}), 0);
    SEEN(L"path:2:%M11P04%\\bin;list:7:20;"); // run r1: a terminator more
    EQUAL(QUERY({note, NOVALUE, NULL}), 0);
    SEEN(L"-:0:0;");
    EQUAL(QUERY({note, 0, NULL}), 0);
    EQUAL(calls, 6); // five values, two strings in one
    CHECK(wcsstr(seen, L"text:1:lathe;") && wcsstr(seen, L"count:4:4;"));

    EQUAL(QUERY({note, 0, L"gone", NULL, REG_SZ, L"default", 0}), 0);
    SEEN(L"gone:1:default;");
    EQUAL(QUERY({note, REQUIRED, L"gone", NULL, REG_SZ, L"default", 0}), 0); // run r1: the default will do
    SEEN(L"gone:1:default;");
    EQUAL(QUERY({note, REQUIRED, L"gone"}), 0xC0000034);
    EQUAL(QUERY({note, REQUIRED, L"text"}), 0);

    EQUAL(QUERY({NULL, SUBKEY, L"sub"}, {note, 0, L"inner"}, {note, 0, L"text"}, {note, TOPKEY, L"text"}), 0);
    SEEN(L"inner:1:deep;text:1:lathe;");
    EQUAL(QUERY({NULL, SUBKEY | REQUIRED, L"none"}, {note, 0, L"inner"}), 0xC0000034);
    // Run r1: neither may a subkey be missing that is not required.
    EQUAL(QUERY({NULL, SUBKEY, L"none"}, {note, 0, L"text"}, {note, TOPKEY, L"text"}), 0xC0000034);
    SEEN(L"");

    // A routine's error ends the table, but for STATUS_BUFFER_TOO_SMALL.
    answer = 0xC0000001;
    EQUAL(QUERY({note, 0, L"text"}, {note, 0, L"count"}), 0xC0000001);
    EQUAL(calls, 1);
    answer = ST_BUFFER_TOO_SMALL;
    EQUAL(QUERY({note, 0, L"text"}, {note, 0, L"count"}), 0);
    EQUAL(calls, 2);
    answer = 0;
    EQUAL(QUERY({NULL, 0, L"text"}), 0); // run r1

    Table one[2] = {{note, 0, L"text"}, {0}};
    seen[0] = 0;
    EQUAL(RtlQueryRegistryValuesEx(USER_KEY, KEY, one, (void *)0x77, NULL), 0);
    SEEN(L"text:1:lathe;");
    EQUAL(query_at(USER_KEY, KEY L"\\none", one), 0xC0000034);
    EQUAL(query_at(USER_KEY | OPTIONAL_KEY, KEY L"\\none", one), 0xC0000034); // run r1
    HKEY key;
    CHECK(!RegOpenKeyW(HKEY_CURRENT_USER, KEY, &key));
    EQUAL(query_at(HANDLE_KEY, key, one), 0);
    SEEN(L"text:1:lathe;");
    EQUAL(RtlCheckRegistryKey(HANDLE_KEY, key), 0); // still open
    RegCloseKey(key);
}

static void direct(void) {
    DWORD number = 0;
    EQUAL(QUERY({NULL, DIRECT | TYPECHECK, L"count", &number, REG_DWORD << 24}), 0);
    EQUAL(number, 0x1234);
    EQUAL(QUERY({NULL, DIRECT | TYPECHECK, L"text", &number, REG_DWORD << 24}), 0xC0000024);
    WCHAR buffer[20];
    Unicode u = {0, 12, buffer};
    EQUAL(QUERY({NULL, DIRECT | TYPECHECK, L"text", &u, REG_SZ << 24}), 0);
    CHECK(u.Length == 10 && u.Buffer == buffer && !lstrcmpW(buffer, L"lathe"));
    // Run r1: a short buffer is no error. What it then holds is open; it is
    // printed for the next run.
    u.MaximumLength = 10;
    wcscpy(buffer, L"......");
    EQUAL(QUERY({NULL, DIRECT | TYPECHECK, L"text", &u, REG_SZ << 24}), 0);
    printf("short string: %u '%.6ls'\n", u.Length, buffer);
    u = (Unicode){0};
    EQUAL(QUERY({NULL, DIRECT | TYPECHECK, L"path", &u, REG_EXPAND_SZ << 24}), 0);
    CHECK(u.Buffer && !lstrcmpW(u.Buffer, L"D:\\shop\\bin"));
    RtlFreeUnicodeString(&u);
    u = (Unicode){0, sizeof buffer, buffer};
    EQUAL(QUERY({NULL, DIRECT | TYPECHECK | NOEXPAND, L"list", &u, REG_MULTI_SZ << 24}), 0);
    CHECK(!memcmp(buffer, L"one\0two\0", 18));

    // The LONG in front is the buffer's size; negative, the data alone.
    LONG blob[5] = {sizeof blob};
    EQUAL(QUERY({NULL, DIRECT | TYPECHECK, L"blob", blob, REG_BINARY << 24}), 0);
    CHECK(blob[0] == 10 && blob[1] == REG_BINARY && !memcmp(blob + 2, "0123456789", 10));
    blob[0] = -10;
    EQUAL(QUERY({NULL, DIRECT | TYPECHECK, L"blob", blob, REG_BINARY << 24}), 0);
    CHECK(!memcmp(blob, "0123456789", 10));
    blob[0] = 17;
    EQUAL(QUERY({NULL, DIRECT | TYPECHECK, L"blob", blob, REG_BINARY << 24}), 0);
    printf("short blob: %ld %lx %lx\n", blob[0], blob[1], blob[2]);
    EQUAL(QUERY({note, DIRECT | TYPECHECK, L"count", &number, REG_DWORD << 24}), ST_INVALID_PARAMETER);
}

static void deletes(void) {
    EQUAL(QUERY({note, DELETE_IT, L"count"}, {note, 0, L"count"}), 0);
    EQUAL(calls, 1);
    EQUAL(RtlDeleteRegistryValue(USER_KEY, KEY, L"text"), 0);
    EQUAL(RtlDeleteRegistryValue(USER_KEY, KEY, L"text"), 0xC0000034);
    EQUAL(RtlCheckRegistryKey(WINDOWS_NT, L""), 0);
    EQUAL(RtlCheckRegistryKey(ABSOLUTE_PATH, L"\\Registry\\User"), 0);
    EQUAL(RtlCheckRegistryKey(6, L""), ST_INVALID_PARAMETER);
}

static void users(void) {
    Unicode path;
    HANDLE key;
    EQUAL(RtlFormatCurrentUserKeyPath(&path), 0);
    CHECK(!_wcsnicmp(path.Buffer, L"\\REGISTRY\\USER\\S-1-5-21-", 24) && !path.Buffer[path.Length / 2]);
    EQUAL(RtlCheckRegistryKey(ABSOLUTE_PATH, path.Buffer), 0);
    RtlFreeUnicodeString(&path);
    EQUAL(RtlOpenCurrentUser(KEY_READ, &key), 0);
    HKEY sub;
    CHECK(!RegOpenKeyW((HKEY)key, KEY, &sub));
    RegCloseKey(sub);
    EQUAL(NtClose(key), 0);
}

static void fallbacks(void) {
    HKEY top = NULL, sub = NULL;
    ULONG type = 0, len = 0;
    WCHAR data[16];
    CHECK(!RegOpenKeyW(HKEY_CURRENT_USER, KEY, &top) && !RegOpenKeyW(top, L"sub", &sub));
    Unicode inner = us(L"inner"), none = us(L"none");
    EQUAL(RtlQueryRegistryValueWithFallback(top, sub, &inner, sizeof data, &type, data, &len), 0);
    CHECK(type == REG_SZ && len == 10 && !lstrcmpW(data, L"deep"));
    EQUAL(RtlQueryRegistryValueWithFallback(NULL, sub, &inner, sizeof data, NULL, data, &len), 0);
    EQUAL(RtlQueryRegistryValueWithFallback(top, NULL, &inner, sizeof data, NULL, data, &len), 0xC0000034);
    EQUAL(RtlQueryRegistryValueWithFallback(top, sub, &none, sizeof data, NULL, data, &len), 0xC0000034);
    EQUAL(RtlQueryRegistryValueWithFallback(top, sub, &inner, 8, NULL, data, &len), ST_BUFFER_OVERFLOW); // run r1
    EQUAL(len, 10);
    RegCloseKey(sub);
    RegCloseKey(top);
}

#define OPTIONS L"Software\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\m11_b_p04.exe"

static void image_options(void) {
    HKEY made;
    HANDLE key;
    CHECK(!RegCreateKeyW(HKEY_LOCAL_MACHINE, OPTIONS, &made));
    RegSetValueExW(made, L"Number", 0, REG_DWORD, (const BYTE *)&(DWORD){7}, 4);
    RegSetValueExW(made, L"Text", 0, REG_SZ, (const BYTE *)L"0x20", 10);
    RegCloseKey(made);
    Unicode path = us(L"\\??\\C:\\shop\\M11_B_P04.EXE"), other = us(L"m11_b_p04_other.exe");
    DWORD number = 0;
    WCHAR text[8];
    ULONG len = 0;
    EQUAL(LdrOpenImageFileOptionsKey(&other, FALSE, &key), 0xC0000034);
    EQUAL(LdrOpenImageFileOptionsKey(&path, FALSE, &key), 0);
    EQUAL(LdrQueryImageFileKeyOption(key, L"Number", REG_DWORD, &number, 4, &len), 0);
    CHECK(number == 7 && len == 4);
    // phnt: "the expected registry type"; the status is inferred.
    EQUAL(LdrQueryImageFileKeyOption(key, L"Number", REG_SZ, text, sizeof text, &len), 0xC0000024);
    // phnt: 0 is the raw value of any type.
    EQUAL(LdrQueryImageFileKeyOption(key, L"Text", 0, text, sizeof text, &len), 0);
    CHECK(len == 10 && !lstrcmpW(text, L"0x20"));
    EQUAL(NtClose(key), 0);
    EQUAL(LdrQueryImageFileExecutionOptionsEx(&path, L"Text", REG_DWORD, &number, 4, NULL, TRUE), 0);
    EQUAL(number, 0x20);
    EQUAL(LdrQueryImageFileExecutionOptions(&path, L"Number", REG_DWORD, &number, 4, NULL), 0);
    EQUAL(number, 7);
    CHECK(!RegDeleteKeyW(HKEY_LOCAL_MACHINE, OPTIONS));
}

static void state_location(void) {
    // Nothing is redirected: Learn's DefaultPath.
    WCHAR path[32];
    ULONG len = 0;
    EQUAL(RtlGetPersistedStateLocation(L"m11_b_p04", NULL, L"\\Registry\\Machine\\Shop", 0, path, sizeof path, &len), 0);
    CHECK(len == 46 && !lstrcmpW(path, L"\\Registry\\Machine\\Shop"));
    len = 0;
    EQUAL(RtlGetPersistedStateLocation(L"m11_b_p04", NULL, L"\\Registry\\Machine\\Shop", 0, path, 44, &len), ST_BUFFER_OVERFLOW);
    EQUAL(len, 46);
    CHECK(RtlGetPersistedStateLocation(L"m11_b_p04", NULL, NULL, 0, path, sizeof path, &len));
}

int main(void) {
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
    setup();
    routines();
    direct();
    fallbacks();
    users();
    deletes();
    image_options();
    state_location();
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
    return checked();
}
