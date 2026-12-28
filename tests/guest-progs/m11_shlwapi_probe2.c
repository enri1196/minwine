// level: crt
// link: advapi32 ole32
// cflags: -fms-extensions
//
// Asks shlwapi.dll about user-specific registry keys, memory that processes share, item
// ID lists in streams and file associations: which errors, which rooms, what NULL and bad
// pointers do, what a list in a stream looks like (D1467). It only prints.
#ifndef WIDE
#include "m11_shlwapi_ask.h"
#include <shlguid.h>
#include <shtypes.h>

#define KEY L"Software\\m11-shlwapi-probe"
#define KEY_ANSI "Software\\m11-shlwapi-probe"

static const char *there(HKEY root, const WCHAR *path) {
    HKEY key;
    if (RegOpenKeyExW(root, path, 0, KEY_READ, &key)) return "-";
    RegCloseKey(key);
    return "+";
}

static void clear(void) {
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
    RegDeleteTreeW(HKEY_LOCAL_MACHINE, KEY);
}

#define WIDE 0
#include "m11_shlwapi_probe2.c"
#undef WIDE
#define WIDE 1
#include "m11_shlwapi_probe2.c"
#undef WIDE

static void truths(void) {
    F(BOOL, SHRegGetBoolValueFromHKCUHKLM, (const WCHAR *, const WCHAR *, BOOL));
    static const WCHAR *const texts[] = {L"yes", L"no", L"true", L"false", L"TRUE", L"1", L"0", L"y", L"n", L"", L"perhaps", L"on", L"off", L"YES", L"noon", L"00", L"-1"};
    for (int i = 0; i < 17; i++) {
        RegSetKeyValueW(HKEY_CURRENT_USER, KEY, L"v", REG_SZ, texts[i], 2 * lstrlenW(texts[i]) + 2);
        printf("truth of %ls:", texts[i]), ASK(pSHRegGetBoolValueFromHKCUHKLM(KEY, L"v", FALSE)), ASK(pSHRegGetBoolValueFromHKCUHKLM(KEY, L"v", TRUE)), ASK(pSHRegGetBoolValueFromHKCUHKLM(KEY, L"v", 5)), printf("\n");
    }
    static const struct {
        DWORD kind, size, value;
    } raw[] = {{REG_DWORD, 4, 0}, {REG_DWORD, 4, 1}, {REG_DWORD, 4, 0x100}, {REG_BINARY, 4, 0}, {REG_BINARY, 4, 7}, {REG_BINARY, 1, 1}, {REG_BINARY, 2, 1}, {REG_BINARY, 0, 0}, {REG_QWORD, 8, 1}, {REG_NONE, 4, 1}};
    for (int i = 0; i < 10; i++) {
        DWORD v[2] = {raw[i].value, 0};
        RegSetKeyValueW(HKEY_CURRENT_USER, KEY, L"v", raw[i].kind, v, raw[i].size);
        printf("truth of type %lu, %lu bytes, %lx:", raw[i].kind, raw[i].size, raw[i].value), ASK(pSHRegGetBoolValueFromHKCUHKLM(KEY, L"v", FALSE)), ASK(pSHRegGetBoolValueFromHKCUHKLM(KEY, L"v", TRUE)), printf("\n");
    }
    printf("truth of nothing:"), ASK(pSHRegGetBoolValueFromHKCUHKLM(NULL, L"v", 5)), ASK(pSHRegGetBoolValueFromHKCUHKLM(KEY, NULL, 5)), ASK(pSHRegGetBoolValueFromHKCUHKLM(KEY, L"none", 5)), ASK(pSHRegGetBoolValueFromHKCUHKLM(L"Software\\m11 none", L"none", 5)), ASK(pSHRegGetBoolValueFromHKCUHKLM(BAD, L"v", 5)), ASK(pSHRegGetBoolValueFromHKCUHKLM(KEY, BAD, 5)), printf("\n");
    clear();
}

// ---------------------------------------------------------------- shared memory

static DWORD handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return n;
}

static void about(void *view) {
    MEMORY_BASIC_INFORMATION m = {0};
    if (!view || view == BAD) return;
    VirtualQuery(view, &m, sizeof m);
    printf(" at %lx of its page, region %lx, protect %lx, type %lx", (DWORD)((ULONG_PTR)view & 0xFFF), (DWORD)m.RegionSize, m.Protect, m.Type);
}

static void shared(DWORD other) {
    F(HANDLE, SHAllocShared, (const void *, DWORD, DWORD));
    F(void *, SHLockShared, (HANDLE, DWORD));
    F(BOOL, SHUnlockShared, (void *));
    F(BOOL, SHFreeShared, (HANDLE, DWORD));
    DWORD own = GetCurrentProcessId();
    static BYTE from[9000];
    for (int i = 0; i < 9000; i++) from[i] = (BYTE)(i * 7 + 1);
    static const DWORD sizes[] = {0, 1, 8, 4000, 4084, 4085, 4088, 4089, 4092, 4093, 4096, 8999, 0xFFFFFFF0, 0xFFFFFFFF};
    for (int i = 0; i < 14; i++)
        for (int data = 0; data < 2; data++) {
            HANDLE h = NULL;
            BYTE *v = NULL;
            if (data && sizes[i] > 9000) continue;
            printf("share %lx %s:", sizes[i], data ? "bytes" : "of no data"), ASK((h = pSHAllocShared(data ? from : NULL, sizes[i], own)) != NULL);
            if (h) {
                printf(", locked"), ASK((v = pSHLockShared(h, own)) != NULL), about(v);
                if (v) {
                    int same = 1;
                    for (DWORD k = 0; k < sizes[i] && k < 9000; k++) same &= v[k] == (data ? from[k] : 0);
                    printf(", data %s, before it", same ? "whole" : "wrong");
                    if (((ULONG_PTR)v & 0xFFF) >= 4) hex(v - ((ULONG_PTR)v & 0xFFF), (int)((ULONG_PTR)v & 0xFFF));
                    printf(", unlocked"), ASK(pSHUnlockShared(v));
                }
                printf(", freed"), ASK(pSHFreeShared(h, own));
            }
            printf("\n");
        }
    HANDLE h = pSHAllocShared(from, 100, own);
    BYTE *v = pSHLockShared(h, own), *second = pSHLockShared(h, own);
    printf("two views:"), ASK(v != second && !memcmp(v, second, 100)), v[3] = 99, ASK(second[3]);
    printf("\nunlock inside:"), ASK(pSHUnlockShared(v + 50)), ASK(pSHUnlockShared(second)), ASK(pSHUnlockShared(second));
    printf("\nunlock nothing:"), ASK(pSHUnlockShared(NULL)), ASK(pSHUnlockShared(BAD)), ASK(pSHUnlockShared(from));
    v = pSHLockShared(h, own);
    printf("\nfree while locked:"), ASK(pSHFreeShared(h, own)), ASK(v[3]), ASK(pSHUnlockShared(v)), ASK(pSHFreeShared(h, own)), ASK(pSHLockShared(h, own) != NULL);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL), section = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 5000, NULL);
    printf("\nlock what is none:"), ASK(pSHLockShared(NULL, own) != NULL), ASK(pSHLockShared(INVALID_HANDLE_VALUE, own) != NULL), ASK(pSHLockShared(event, own) != NULL);
    printf(", a section"), ASK((v = pSHLockShared(section, own)) != NULL), about(v);
    if (v) ASK(pSHUnlockShared(v));
    v = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 0);
    if (v) *(DWORD *)v = 100, printf(", a section with a size"), ASK((second = pSHLockShared(section, own)) != NULL), about(second);
    if (v) memcpy(v, "\144\0\0\0\144\0\0\0", 8), printf(", with two"), ASK((second = pSHLockShared(section, own)) != NULL), about(second);
    printf("\nfree what is none:"), ASK(pSHFreeShared(NULL, own)), ASK(pSHFreeShared(INVALID_HANDLE_VALUE, own)), ASK(pSHFreeShared((HANDLE)(ULONG_PTR)0x7770, own)), ASK(pSHFreeShared(event, own)), ASK(CloseHandle(event));
    printf("\nno such process:"), ASK(pSHAllocShared(from, 10, 0) != NULL), ASK(pSHAllocShared(from, 10, 0xFFFFFFF0) != NULL), ASK(pSHLockShared(section, 0) != NULL), ASK(pSHLockShared(section, 0xFFFFFFF0) != NULL), ASK(pSHFreeShared(section, 0xFFFFFFF0));
    CloseHandle(section);
    BYTE *edge = (BYTE *)VirtualAlloc(NULL, 0x20000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) + 0x10000;
    DWORD old, before = handles();
    VirtualProtect(edge, 0x10000, PAGE_NOACCESS, &old);
    printf("\nbad data:"), ASK(pSHAllocShared(BAD, 10, own) != NULL), ASK(pSHAllocShared(edge - 100, 200, own) != NULL), printf(", handles left %ld", (long)(handles() - before));
    printf("\nfor another process:"), ASK((h = pSHAllocShared(from, 10, other)) != NULL);
    if (h) {
        DWORD flags;
        printf(", here"), ASK(GetHandleInformation(h, &flags));
        printf(", locked"), ASK((v = pSHLockShared(h, other)) != NULL);
        if (v) printf(", data"), hex(v, 10), ASK(pSHUnlockShared(v));
        printf(", locked as ours"), ASK(pSHLockShared(h, own) != NULL);
        printf(", freed"), ASK(pSHFreeShared(h, other)), ASK(pSHFreeShared(h, other)), ASK(pSHLockShared(h, other) != NULL);
    }
    printf("\n");
}

static void sharing(void) {
    WCHAR self[MAX_PATH], line[MAX_PATH + 20];
    STARTUPINFOW s = {.cb = sizeof s};
    PROCESS_INFORMATION p = {0};
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wsprintfW(line, L"\"%s\" wait", self);
    if (!CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &s, &p)) printf("no other process %lu\n", GetLastError());
    Sleep(1000);
    GUARDED(shared(p.dwProcessId));
    if (fault) printf("\n!! shared ended by %lx\n", fault);
    TerminateProcess(p.hProcess, 0);
    CloseHandle(p.hProcess), CloseHandle(p.hThread);
}

// ---------------------------------------------------------------- item ID lists

static IStream *stream_of(const void *from, int n) {
    IStream *s;
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    s->lpVtbl->Write(s, from, n, NULL);
    s->lpVtbl->Seek(s, (LARGE_INTEGER){.QuadPart = 0}, STREAM_SEEK_SET, NULL);
    return s;
}

static int rest_of(IStream *s) {
    BYTE b[200];
    ULONG n = 0;
    s->lpVtbl->Read(s, b, 200, &n);
    return (int)n;
}

static void lists(void) {
    F(HRESULT, IStream_WritePidl, (IStream *, const void *));
    F(HRESULT, IStream_ReadPidl, (IStream *, void **));
    static const struct {
        const char *bytes;
    } lists[] = {{NULL}, {"\0\0"}, {"\5\0abc\0\0"}, {"\5\0abc\4\0de\0\0"}, {"\2\0\0\0"}, {"\1\0\0\0"}, {"\3\0a\0\0"}};
    for (int i = 0; i < 7; i++) {
        IStream *s = stream_of("", 0);
        BYTE b[100];
        ULONG n = 0;
        printf("write list %d:", i), ASK(pIStream_WritePidl(s, lists[i].bytes));
        s->lpVtbl->Seek(s, (LARGE_INTEGER){.QuadPart = 0}, STREAM_SEEK_SET, NULL);
        s->lpVtbl->Read(s, b, 100, &n);
        printf(", bytes"), hex(b, (int)n), printf("\n");
        s->lpVtbl->Release(s);
    }
    static const struct {
        const char *bytes;
        int n;
    } streams[] = {
        {"\0\0\0\0", 4}, {"\0\0\0", 3}, {"", 0}, {"\7\0\0\0\5\0abc\0\0", 11}, {"\7\0\0\0\5\0abc\0\0more", 15}, {"\7\0\0\0\5\0abc\0", 10},
        {"\6\0\0\0\5\0abc\0\0", 11}, {"\10\0\0\0\5\0abc\0\0\0", 12}, {"\5\0\0\0\5\0abc\0\0", 11}, {"\2\0\0\0\0\0", 6}, {"\1\0\0\0\0\0", 6}, {"\3\0\0\0\0\0\0", 7},
        {"\7\0\0\0\4\0abc\0\0", 11}, {"\7\0\0\0\11\0abc\0\0", 11}, {"\7\0\0\0\5\0abc\1\0", 11}, {"\6\0\0\0\2\0\2\0\0\0", 10}, {"\7\0\0\0\1\0abc\0\0", 11}, {"\377\377\377\377\5\0abc\0\0", 11}, {"\0\0\0\177\5\0abc\0\0", 11}, {"\0\20\0\0\5\0abc\0\0", 11},
    };
    for (int i = 0; i < 20; i++) {
        IStream *s = stream_of(streams[i].bytes, streams[i].n);
        BYTE *out = BAD;
        printf("read list %d:", i), ASK(pIStream_ReadPidl(s, (void **)&out));
        if (out == BAD) printf(" untouched");
        else if (!out) printf(" NULL");
        else {
            // As much as the size before it said.
            int n = (int)(BYTE)streams[i].bytes[0];
            printf(" list"), hex(out, n > 12 ? 12 : n);
            CoTaskMemFree(out);
        }
        printf(", rest %d\n", rest_of(s));
        s->lpVtbl->Release(s);
    }
    IStream *s = stream_of("\7\0\0\0\5\0abc\0\0", 11);
    void *out = BAD;
    printf("list NULL:"), ASK(pIStream_ReadPidl(s, NULL)), printf(" rest %d", rest_of(s)), ASK(pIStream_ReadPidl(NULL, &out)), printf(out == BAD ? " untouched" : " written"), ASK(pIStream_WritePidl(NULL, "\0\0")), ASK(pIStream_WritePidl(s, BAD)), printf(" rest %d", rest_of(s));
    s->lpVtbl->Seek(s, (LARGE_INTEGER){.QuadPart = 0}, STREAM_SEEK_SET, NULL);
    ASK(pIStream_ReadPidl(s, BAD)), printf(" rest %d\n", rest_of(s));
    s->lpVtbl->Release(s);
}

// ----------------------------------------------------------------- associations

#define CLASSES L"Software\\Classes\\"
static void put(const WCHAR *path, const WCHAR *name, const WCHAR *text) {
    WCHAR full[200] = CLASSES;
    lstrcatW(full, path);
    RegSetKeyValueW(HKEY_CURRENT_USER, full, name, REG_SZ, text, 2 * lstrlenW(text) + 2);
}
static const WCHAR *const made[] = {L".m11fruit", L"m11fruit.apple", L"m11fruit.base", L"Applications\\m11press.exe", L"m11scheme", L".m11plain", L".m11run", L".m11text", L".m11image", L".m11other", L"SystemFileAssociations\\.m11fruit", L"SystemFileAssociations\\image", L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000001}", L".m11empty"};
static void unput(void) {
    for (int i = 0; i < 14; i++) {
        WCHAR full[200] = CLASSES;
        if (i == 11) continue;
        lstrcatW(full, made[i]);
        RegDeleteTreeW(HKEY_CURRENT_USER, full);
    }
}
static void orchard(void) {
    DWORD flags = 0x00010000;
    unput();
    put(L".m11fruit", NULL, L"m11fruit.apple");
    put(L".m11fruit", L"Content Type", L"text/x-orchard");
    put(L".m11fruit", L"PerceivedType", L"image");
    put(L"m11fruit.apple", NULL, L"An apple");
    put(L"m11fruit.apple", L"InfoTip", L"prop:System.Size");
    put(L"m11fruit.apple", L"NoOpen", L"Do not open");
    put(L"m11fruit.apple", L"BaseClass", L"m11fruit.base");
    put(L"m11fruit.apple", L"AlwaysShowExt", L"");
    put(L"m11fruit.apple\\DefaultIcon", NULL, L"C:\\m11\\fruit.dll,-3");
    put(L"m11fruit.apple\\shellex\\{A9B1C2D3-0017-4A5B-8C6D-000000000017}", NULL, L"{A9B1C2D3-0017-4A5B-8C6D-7E8F90A1B2C3}");
    put(L"m11fruit.apple\\shell\\open", NULL, L"&Press");
    put(L"m11fruit.apple\\shell\\open\\command", NULL, L"\"C:\\m11 orchard\\press.exe\" \"%1\"");
    put(L"m11fruit.apple\\shell\\open\\command", L"command", L"descriptor");
    put(L"m11fruit.apple\\shell\\slice\\command", NULL, L"C:\\m11\\knife.exe -s \"%1\"");
    put(L"m11fruit.apple\\shell\\slice\\ddeexec", NULL, L"[slice(\"%1\")]");
    put(L"m11fruit.apple\\shell\\host\\command", NULL, L"rundll32.exe C:\\m11\\press.dll,Run %1");
    put(L"m11fruit.base", L"QuickTip", L"prop:System.Kind");
    put(L"m11fruit.base\\shell\\weigh\\command", NULL, L"C:\\m11\\scale.exe");
    put(L".m11plain\\shell\\open\\command", NULL, L"C:\\m11\\plain.exe");
    put(L".m11empty", L"none", L"none");
    put(L".m11run", NULL, L"exefile");
    put(L".m11text", L"PerceivedType", L"Text");
    put(L".m11image", L"PerceivedType", L"image");
    put(L".m11other", L"PerceivedType", L"fruit");
    put(L"m11scheme", L"URL Protocol", L"");
    put(L"m11scheme\\shell\\open\\command", NULL, L"C:\\m11\\scheme.exe %1");
    put(L"Applications\\m11press.exe", L"FriendlyAppName", L"The cider press");
    put(L"Applications\\m11press.exe\\shell\\open\\command", NULL, L"C:\\m11\\m11press.exe");
    put(L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000001}", NULL, L"The class");
    put(L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000001}\\ProgID", NULL, L"m11fruit.apple");
    put(L"SystemFileAssociations\\.m11fruit\\shell\\peel\\command", NULL, L"C:\\m11\\peel.exe");
    RegSetKeyValueW(HKEY_CURRENT_USER, CLASSES L"m11fruit.apple", L"EditFlags", REG_DWORD, &flags, 4);
}

/// The last part of a text, since a program is found in folders of the runner.
static void end_of(const WCHAR *t) {
    int n = lstrlenW(t);
    printf(" [");
    const WCHAR *from = n > 50 ? t + n - 20 : t;
    if (from != t) printf("...");
    for (; *from; from++) unit(*from);
    printf("]");
}

static void ask_string(DWORD flags, DWORD what, const WCHAR *name, const WCHAR *extra) {
    F(HRESULT, AssocQueryStringW, (DWORD, DWORD, const WCHAR *, const WCHAR *, WCHAR *, DWORD *));
    WCHAR b[600] = L"~~";
    DWORD n = 600;
    printf("flags %lx, string %lu of %ls%s%ls:", flags, what, name ? name : L"NULL", extra ? " by " : "", extra ? extra : L"");
    ASK(pAssocQueryStringW(flags, what, name, extra, b, &n));
    printf(" %lu", n), end_of(b), printf("\n");
}

static void strings(void) {
    F(HRESULT, AssocQueryStringW, (DWORD, DWORD, const WCHAR *, const WCHAR *, WCHAR *, DWORD *));
    for (DWORD what = 0; what < 30; what++) ask_string(0, what, L".m11fruit", NULL);
    for (DWORD what = 1; what < 24; what++) ask_string(0, what, L".m11fruit", L"slice");
    for (DWORD what = 1; what < 24; what++) ask_string(0, what, L".m11none", NULL);
    for (DWORD what = 1; what < 24; what++) ask_string(0, what, L".m11plain", NULL);
    ask_string(0, 1, L".m11fruit", L"peel"), ask_string(0, 1, L".m11fruit", L"weigh"), ask_string(1, 1, L".m11fruit", NULL), ask_string(0, 1, L".m11fruit", L"");
    ask_string(0, 16, L".m11fruit", L"{A9B1C2D3-0017-4A5B-8C6D-000000000017}"), ask_string(0, 16, L".m11fruit", L"{none}"), ask_string(0, 16, L".m11fruit", L"");
    ask_string(0x200, 17, L".m11fruit", NULL), ask_string(0x200, 1, L".m11fruit", L"weigh"), ask_string(0x80, 2, L".m11fruit", L"host"), ask_string(0, 2, L".m11fruit", L"host"), ask_string(0x40, 2, L".m11fruit", NULL), ask_string(0x40, 1, L".m11fruit", NULL);
    ask_string(0x40, 4, L".m11fruit", NULL), ask_string(2, 1, L"m11press.exe", NULL), ask_string(2, 4, L"m11press.exe", NULL), ask_string(2, 2, L"D:\\x\\m11press.exe", NULL), ask_string(2, 1, L"m11none.exe", NULL), ask_string(2, 1, L"m11press", NULL), ask_string(0, 1, L"m11press.exe", NULL);
    ask_string(0x4000, 1, L"m11scheme://a/b", NULL), ask_string(0, 1, L"m11scheme", NULL), ask_string(0x1000, 1, L"m11scheme", NULL), ask_string(0, 1, L"m11scheme:", NULL), ask_string(0x1000, 1, L"m11scheme:x", NULL), ask_string(0x4000, 1, L"m11none:x", NULL), ask_string(0x4000, 1, L"m11scheme", NULL);
    ask_string(0, 3, L"{A9B1C2D3-0117-4A5B-8C6D-000000000001}", NULL), ask_string(1, 3, L"{A9B1C2D3-0117-4A5B-8C6D-000000000001}", NULL), ask_string(0, 20, L"{A9B1C2D3-0117-4A5B-8C6D-000000000001}", NULL);
    ask_string(4, 1, L".m11none", NULL), ask_string(8, 1, L".m11none", NULL), ask_string(0x400, 1, L".m11none", NULL), ask_string(0x400, 20, L".m11none", NULL), ask_string(0x10, 1, L".m11fruit", NULL), ask_string(0x800, 1, L".m11fruit", NULL);
    ask_string(0, 1, L"", NULL), ask_string(0, 1, L".", NULL), ask_string(0, 1, L"D:\\a\\b.m11fruit", NULL), ask_string(0, 1, L"b.m11fruit", NULL), ask_string(0, 1, L"*", NULL), ask_string(0, 20, L".M11FRUIT", NULL), ask_string(0, 1, L".m11empty", NULL), ask_string(0, 20, L".m11empty", NULL), ask_string(0, 1, L".m11run", NULL);
    WCHAR b[40];
    DWORD n = 40;
#define STR(what, call) printf("%s:", what), wcscpy(b, L"~~~~~~~~~~~~~~~"), n = 40, ASK(call), printf(" %lu", n), units(b, 17), printf("\n")
    STR("string of NULL", pAssocQueryStringW(0, 1, NULL, NULL, b, &n));
    STR("string without a count", pAssocQueryStringW(0, 14, L".m11fruit", NULL, b, NULL));
    STR("string without either", pAssocQueryStringW(0, 14, L".m11fruit", NULL, NULL, NULL));
    STR("string without a place", pAssocQueryStringW(0, 14, L".m11fruit", NULL, NULL, &n));
    STR("string without a place, NOTRUNCATE", pAssocQueryStringW(0x20, 14, L".m11fruit", NULL, NULL, &n));
    STR("string with a bad place", pAssocQueryStringW(0, 14, L".m11fruit", NULL, BAD, &n));
    STR("string with a bad count", pAssocQueryStringW(0, 14, L".m11fruit", NULL, b, BAD));
    STR("string with a bad name", pAssocQueryStringW(0, 14, BAD, NULL, b, &n));
    STR("string with a bad extra", pAssocQueryStringW(0, 14, L".m11fruit", BAD, b, &n));
    for (int flags = 0; flags < 0x40; flags += 0x20)
        for (int room = 0; room < 18; room += room == 1 ? 13 : 1) {
            wcscpy(b, L"~~~~~~~~~~~~~~~~~"), n = room;
            printf("string in %d, flags %x:", room, flags), ASK(pAssocQueryStringW(flags, 14, L".m11fruit", NULL, b, &n)), printf(" %lu", n), units(b, 17), printf("\n");
        }
}

static void keys(void) {
    F(HRESULT, AssocQueryKeyW, (DWORD, DWORD, const WCHAR *, const WCHAR *, HKEY *));
    for (int what = 0; what < 7; what++)
        for (int extra = 0; extra < 3; extra++) {
            HKEY key = BAD;
            WCHAR b[40] = L"~";
            DWORD n = sizeof b;
            printf("key %d of .m11fruit by %d:", what, extra), ASK(pAssocQueryKeyW(0, what, L".m11fruit", extra == 0 ? NULL : extra == 1 ? L"slice" : L"none", &key));
            if (key == BAD) printf(" untouched");
            else if (!key) printf(" NULL");
            else printf(" default %lu", RegQueryValueExW(key, NULL, NULL, NULL, (BYTE *)b, &n)), units(b, lstrlenW(b)), RegCloseKey(key);
            printf("\n");
        }
    HKEY key = BAD;
    printf("key NULL:"), ASK(pAssocQueryKeyW(0, 3, NULL, NULL, &key)), printf(key == BAD ? " untouched" : " written"), ASK(pAssocQueryKeyW(0, 3, L".m11fruit", NULL, NULL)), ASK(pAssocQueryKeyW(0, 3, L".m11fruit", NULL, BAD));
    key = BAD, ASK(pAssocQueryKeyW(0, 3, L".m11none", NULL, &key)), printf(key == BAD ? " untouched\n" : " written\n");
}

static void objects(void) {
    F(HRESULT, AssocCreate, (CLSID, REFIID, void **));
    IQueryAssociations *q = BAD;
    static const CLSID query = {0xa07034fd, 0x6caa, 0x4954, {0xac, 0x3f, 0x97, 0xa2, 0x72, 0x16, 0xf9, 0x8a}};
#define NEW(what, class, iid, out) printf("create %s:", what), q = BAD, ASK(pAssocCreate(class, iid, out)), printf(q == BAD ? " untouched\n" : q ? " object\n" : " NULL\n")
    NEW("a query", query, &IID_IQueryAssociations, (void **)&q);
    if (q && q != BAD) q->lpVtbl->Release(q);
    NEW("another class", IID_IStream, &IID_IQueryAssociations, (void **)&q);
    NEW("another interface", query, &IID_IStream, (void **)&q);
    NEW("by IID", IID_IQueryAssociations, &IID_IQueryAssociations, (void **)&q);
    if (q && q != BAD) q->lpVtbl->Release(q);
    NEW("no interface", query, NULL, (void **)&q);
    NEW("bad interface", query, BAD, (void **)&q);
    NEW("no place", query, &IID_IQueryAssociations, NULL);
    NEW("bad place", query, &IID_IQueryAssociations, BAD);
    NEW("an unknown", query, &IID_IUnknown, (void **)&q);
    if (!q || q == BAD) return;
    WCHAR b[60] = L"~";
    DWORD n = 60;
    HKEY key = BAD;
    IUnknown *u = BAD;
    printf("before Init:"), ASK(q->lpVtbl->GetString(q, 0, 1, NULL, b, &n)), printf(" %lu", n), ASK(q->lpVtbl->GetKey(q, 0, 3, NULL, &key)), printf(key == BAD ? " untouched" : " written"), n = 60, ASK(q->lpVtbl->GetData(q, 0, 5, NULL, b, &n));
    printf("\ncounts:"), ASK(q->lpVtbl->AddRef(q)), ASK(q->lpVtbl->Release(q));
    printf("\nInit:"), ASK(q->lpVtbl->Init(q, 0, NULL, NULL, NULL)), ASK(q->lpVtbl->Init(q, 0, L".m11none", NULL, NULL)), ASK(q->lpVtbl->Init(q, 0, L"m11none", NULL, NULL)), ASK(q->lpVtbl->Init(q, 0, L"", NULL, NULL)), ASK(q->lpVtbl->Init(q, 0, BAD, NULL, NULL)), ASK(q->lpVtbl->Init(q, 0, NULL, (HKEY)(ULONG_PTR)0x7770, NULL)), ASK(q->lpVtbl->Init(q, 0, L".m11fruit", NULL, NULL)), ASK(q->lpVtbl->Init(q, 0, L".m11plain", NULL, NULL));
    n = 60, printf("\nafter two:"), ASK(q->lpVtbl->GetString(q, 0, 1, NULL, b, &n)), units(b, n < 60 ? (int)n : 1);
    n = 60, printf("\na failed third:"), ASK(q->lpVtbl->Init(q, 0, L"m11none", NULL, NULL)), ASK(q->lpVtbl->GetString(q, 0, 1, NULL, b, &n)), units(b, n < 60 ? (int)n : 1);
    ASK(q->lpVtbl->Init(q, 0, L".m11fruit", NULL, NULL));
    for (int what = 0; what < 8; what++)
        for (int extra = 0; extra < 3; extra++) {
            memset(b, '~', sizeof b), n = 60;
            printf("\ndata %d by %d:", what, extra), ASK(q->lpVtbl->GetData(q, 0, what, extra == 0 ? NULL : extra == 1 ? L"InfoTip" : L"open", b, &n)), printf(" %lu", n);
            if (n < 60) hex(b, n);
        }
    n = 1, printf("\ndata in 1:"), ASK(q->lpVtbl->GetData(q, 0, 5, NULL, b, &n)), printf(" %lu", n), ASK(q->lpVtbl->GetData(q, 0, 5, NULL, NULL, &n)), printf(" %lu", n), ASK(q->lpVtbl->GetData(q, 0, 5, NULL, NULL, NULL)), ASK(q->lpVtbl->GetData(q, 0, 5, NULL, b, NULL)), ASK(q->lpVtbl->GetData(q, 0, 5, NULL, BAD, &n));
    printf("\nstring NULL:"), ASK(q->lpVtbl->GetString(q, 0, 1, NULL, b, NULL)), n = 5, ASK(q->lpVtbl->GetString(q, 0, 1, NULL, NULL, &n)), printf(" %lu", n), ASK(q->lpVtbl->GetString(q, 0, 1, NULL, b, BAD));
    printf("\nkey NULL:"), ASK(q->lpVtbl->GetKey(q, 0, 3, NULL, NULL)), ASK(q->lpVtbl->GetKey(q, 0, 3, NULL, BAD));
    void *e = BAD;
    for (int what = 0; what < 3; what++) printf("\nenum %d:", what), e = BAD, ASK(q->lpVtbl->GetEnum(q, 0, what, NULL, &IID_IEnumString, &e)), printf(e == BAD ? " untouched" : e ? " object" : " NULL");
    ASK(q->lpVtbl->GetEnum(q, 0, 0, NULL, &IID_IEnumString, NULL));
    printf("\nquery:"), ASK(q->lpVtbl->QueryInterface(q, &IID_IStream, (void **)&u)), printf(u == BAD ? " untouched" : " written"), ASK(q->lpVtbl->QueryInterface(q, &IID_IUnknown, NULL)), ASK(q->lpVtbl->QueryInterface(q, NULL, (void **)&u)), ASK(q->lpVtbl->QueryInterface(q, &IID_IUnknown, BAD));
    printf("\nlast:"), ASK(q->lpVtbl->Release(q)), printf("\n");
}

static void dangers(void) {
    F(BOOL, AssocIsDangerous, (const WCHAR *));
    F(HRESULT, AssocGetPerceivedType, (const WCHAR *, PERCEIVED *, PERCEIVEDFLAG *, WCHAR **));
    static const WCHAR *const names[] = {
        L".ad", L".ade", L".adp", L".app", L".appref-ms", L".asp", L".aspx", L".asx", L".bas", L".bat", L".cer", L".chm", L".cmd", L".cnt", L".com", L".cpl", L".crt", L".csh", L".der", L".diagcab", L".dll", L".doc", L".docm", L".exe", L".fxp", L".gadget", L".grp", L".hlp", L".hpj", L".hta", L".htm", L".html", L".img", L".inf", L".ins", L".iso", L".isp", L".its", L".jar", L".jnlp", L".js", L".jse", L".ksh", L".library-ms", L".lnk", L".mad", L".maf", L".mag", L".mam", L".maq", L".mar", L".mas", L".mat", L".mau", L".mav", L".maw", L".mcf", L".mda", L".mdb", L".mde", L".mdt", L".mdw", L".mdz", L".msc", L".msh", L".mshxml", L".msi", L".msp", L".mst", L".msu", L".ocx", L".ops", L".osd", L".pcd", L".pif", L".pl", L".plg", L".prf", L".prg", L".printerexport", L".ps1", L".ps1xml", L".ps2", L".psc1", L".psd1", L".psm1", L".pst", L".py", L".rb", L".reg", L".scf", L".scr", L".sct", L".search-ms", L".settingcontent-ms", L".shb", L".shs", L".sys", L".theme", L".tmp", L".txt", L".url", L".vb", L".vbe", L".vbp", L".vbs", L".vhd", L".vhdx", L".vsmacros", L".vsw", L".vxd", L".webpnp", L".website", L".ws", L".wsc", L".wsf", L".wsh", L".xbap", L".xll", L".xnk", L".xls", L".zip",
        L".Cmd", L"exefile", L"batfile", L"JSFile", L"txtfile", L"exe", L"a.exe", L"C:\\a.exe", L"", L".", L".m11fruit", L"m11fruit.apple", L".m11run", L".m11plain", L"m11scheme", L"piffile", L"lnkfile", L"htmlfile",
    };
    printf("dangerous:");
    for (int i = 0; i < ARRAYSIZE(names); i++) {
        GUARDED(answer = pAssocIsDangerous(names[i]));
        printf(" %ls=%s", names[i], fault ? "fault" : answer == 1 ? "1" : answer ? "other" : "0");
    }
    DWORD flags = 0x20000;
    RegSetKeyValueW(HKEY_CURRENT_USER, CLASSES L"m11fruit.apple", L"EditFlags", REG_DWORD, &flags, 4);
    printf("\ndangerous by its flag:"), ASK(pAssocIsDangerous(L".m11fruit")), ASK(pAssocIsDangerous(L"m11fruit.apple"));
    printf("\ndangerous NULL:"), ASK(pAssocIsDangerous(NULL)), ASK(pAssocIsDangerous(BAD)), printf("\n");
    static const WCHAR *const exts[] = {
        L".png", L".PNG", L".jpg", L".jpeg", L".jpe", L".jfif", L".bmp", L".dib", L".gif", L".tif", L".tiff", L".ico", L".webp", L".svg", L".emf", L".wmf", L".psd", L".heic", L".dds", L".jxr", L".wdp",
        L".mp3", L".wav", L".wma", L".ogg", L".flac", L".mid", L".midi", L".m4a", L".aac", L".aif", L".aiff", L".aifc", L".au", L".snd", L".rmi", L".m3u", L".cda", L".wax",
        L".avi", L".mp4", L".mpg", L".mpeg", L".mkv", L".wmv", L".mov", L".webm", L".m2v", L".m4v", L".asf", L".asx", L".wm", L".wmx", L".wvx", L".mpe", L".m1v", L".mp2", L".mpa", L".3gp", L".flv", L".ts", L".vob",
        L".zip", L".7z", L".rar", L".gz", L".tar", L".cab", L".arc", L".arj", L".z", L".uu", L".taz", L".tgz", L".lzh", L".b64", L".bz2", L".iso",
        L".txt", L".c", L".cpp", L".h", L".cs", L".js", L".vbs", L".xml", L".htm", L".html", L".css", L".log", L".ini", L".inf", L".bat", L".cmd", L".py", L".json", L".md", L".reg", L".diz", L".sql", L".asm", L".java", L".rtf", L".csv", L".xsl", L".hxx", L".idl", L".rc", L".sln", L".tab", L".dic", L".mak",
        L".doc", L".docx", L".xls", L".xlsx", L".ppt", L".pptx", L".pdf", L".odt", L".wri", L".dot", L".mht",
        L".exe", L".dll", L".com", L".sys", L".lnk", L".msi", L".ocx", L".cpl", L".scr", L".pif", L".msc", L".url", L".hta", L".contact", L".library-ms", L".cer", L".crt", L".vob", L".wpl", L".zpl", L".search-ms", L".group", L".gmmp", L".wsz", L".wmz",
        L".m11text", L".m11image", L".m11other", L".m11fruit", L".m11none", L".m11run", L"png", L"a.png", L"C:\\a.png", L"", L".", L"m11fruit.apple", L"folder", L"*",
    };
    for (int i = 0; i < ARRAYSIZE(exts); i++) {
        PERCEIVED p = 77;
        PERCEIVEDFLAG f = 77;
        WCHAR *name = BAD;
        printf("perceived %ls:", exts[i]), ASK(pAssocGetPerceivedType(exts[i], &p, &f, &name)), printf(" type %d, flags %lx,", p, (DWORD)f);
        if (name == BAD) printf(" untouched");
        else if (!name) printf(" NULL");
        else units(name, lstrlenW(name)), CoTaskMemFree(name);
        printf("\n");
    }
    PERCEIVED p = 77;
    PERCEIVEDFLAG f = 77;
    WCHAR *name = BAD;
    printf("perceived NULL:"), ASK(pAssocGetPerceivedType(NULL, &p, &f, &name)), printf(" %d %lx %s", p, (DWORD)f, name == BAD ? "untouched" : name ? "text" : "NULL");
    ASK(pAssocGetPerceivedType(L".png", NULL, &f, &name)), ASK(pAssocGetPerceivedType(L".png", &p, NULL, &name)), ASK(pAssocGetPerceivedType(L".png", &p, &f, NULL)), ASK(pAssocGetPerceivedType(L".m11other", &p, &f, NULL));
    p = 77, f = 77;
    ASK(pAssocGetPerceivedType(L".png", &p, &f, BAD)), printf(" %d %lx", p, (DWORD)f), ASK(pAssocGetPerceivedType(BAD, &p, &f, &name)), ASK(pAssocGetPerceivedType(L".png", BAD, &f, &name)), printf("\n");
}

int main(int argc, char **argv) {
    (void)argv;
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1) return Sleep(60000), 0;
    shl = LoadLibraryW(L"shlwapi.dll");
    CoInitialize(NULL);
    clear();
    PART(usersA), PART(usersW);
    PART(truths);
    PART(sharing);
    PART(lists);
    orchard();
    PART(strings), PART(keys), PART(objects), PART(dangers);
    unput();
    clear();
    CoUninitialize();
    printf("end\n");
    return 0;
}
#else
#include "m11_shlwapi_ask.h"

static T *NAME(fresh)(T *b, int n) {
    for (int i = 0; i < n; i++) b[i] = '~';
    b[n] = 0;
    return b;
}

#undef P
#undef WAYS
#undef INFO
#define P(tail) (WIDE ? (const void *)(KEY L##tail) : (const void *)(KEY_ANSI tail))
#define WAYS printf(" user%s machine%s", there(HKEY_CURRENT_USER, KEY L"\\new"), there(HKEY_LOCAL_MACHINE, KEY L"\\new"))

static void NAME(users)(void) {
    FT(LONG, SHRegCreateUSKey, (const T *, REGSAM, HUSKEY, HUSKEY *, DWORD));
    FT(LONG, SHRegOpenUSKey, (const T *, REGSAM, HUSKEY, HUSKEY *, BOOL));
    FT(LONG, SHRegDeleteEmptyUSKey, (HUSKEY, const T *, DWORD));
    FT(LONG, SHRegEnumUSValue, (HUSKEY, DWORD, T *, DWORD *, DWORD *, void *, DWORD *, DWORD));
    FT(LONG, SHRegQueryInfoUSKey, (HUSKEY, DWORD *, DWORD *, DWORD *, DWORD *, DWORD));
    FT(LONG, SHRegWriteUSValue, (HUSKEY, const T *, DWORD, const void *, DWORD, DWORD));
    LONG(WINAPI * pSHRegCloseUSKey)(HUSKEY) = (void *)GetProcAddress(shl, "SHRegCloseUSKey");
    HUSKEY us, below;
    for (int flags = 0; flags < 17; flags++) {
        clear(), us = BAD;
        printf("create, flags %x:", flags), ASK(pSHRegCreateUSKey(P("\\new"), KEY_ALL_ACCESS, NULL, &us, flags)), WAYS;
        printf(us == BAD ? " untouched\n" : us ? " handle\n" : " NULL\n");
        if (us && us != BAD) pSHRegCloseUSKey(us);
    }
    us = BAD, printf("create NULL:"), ASK(pSHRegCreateUSKey(NULL, KEY_ALL_ACCESS, NULL, &us, 2)), printf(us == BAD ? " untouched" : us ? " handle" : " NULL"), ASK(pSHRegCreateUSKey(P(""), KEY_ALL_ACCESS, NULL, NULL, 2)), ASK(pSHRegCreateUSKey(BAD, KEY_ALL_ACCESS, NULL, &us, 2)), ASK(pSHRegCreateUSKey(P(""), KEY_ALL_ACCESS, NULL, BAD, 2));
    us = BAD, printf("\ncreate nothing:"), ASK(pSHRegCreateUSKey(T_(""), KEY_ALL_ACCESS, NULL, &us, 2)), printf(us == BAD ? " untouched" : us ? " handle" : " NULL");
    if (us && us != BAD) pSHRegCloseUSKey(us);
    us = BAD, ASK(pSHRegCreateUSKey(T_("\\m11x"), KEY_ALL_ACCESS, NULL, &us, 2)), printf(us == BAD ? " untouched" : us ? " handle" : " NULL");
    if (us && us != BAD) pSHRegCloseUSKey(us);
    RegDeleteTreeW(HKEY_CURRENT_USER, L"m11x");
    clear();
    pSHRegCreateUSKey(P(""), KEY_ALL_ACCESS, NULL, &us, 6);
    printf("\nbelow:"), below = BAD, ASK(pSHRegCreateUSKey(T_("new"), KEY_ALL_ACCESS, us, &below, 6)), WAYS;
    if (below && below != BAD) pSHRegCloseUSKey(below);
    below = BAD, ASK(pSHRegCreateUSKey(NULL, KEY_ALL_ACCESS, us, &below, 6)), printf(below == BAD ? " untouched" : below ? " handle" : " NULL");
    if (below && below != BAD) pSHRegCloseUSKey(below);
    below = BAD, ASK(pSHRegCreateUSKey(T_(""), KEY_ALL_ACCESS, us, &below, 6)), printf(below == BAD ? " untouched" : below ? " handle" : " NULL");
    if (below && below != BAD) pSHRegCloseUSKey(below);
    printf("\n");
    for (int flags = 0; flags < 19; flags += flags == 2 ? 14 : 1)
        for (int which = 0; which < 4; which++) {
            HKEY key;
            RegDeleteTreeW(HKEY_CURRENT_USER, KEY L"\\new"), RegDeleteTreeW(HKEY_LOCAL_MACHINE, KEY L"\\new");
            if (which & 1) RegCreateKeyExW(HKEY_CURRENT_USER, KEY L"\\new", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL), RegCloseKey(key);
            if (which & 2) RegCreateKeyExW(HKEY_LOCAL_MACHINE, KEY L"\\new", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL), RegCloseKey(key);
            printf("delete, flags %x, there %d:", flags, which), ASK(pSHRegDeleteEmptyUSKey(us, T_("new"), flags)), WAYS, printf("\n");
        }
    printf("delete NULL:"), ASK(pSHRegDeleteEmptyUSKey(NULL, T_("new"), 0)), ASK(pSHRegDeleteEmptyUSKey(us, NULL, 0)), ASK(pSHRegDeleteEmptyUSKey(us, T_("none"), 0)), ASK(pSHRegDeleteEmptyUSKey(us, BAD, 0)), ASK(pSHRegDeleteEmptyUSKey(BAD, T_("new"), 0));
    printf("\n%s", there(HKEY_CURRENT_USER, KEY));
    if (us) pSHRegCloseUSKey(us);
    clear(), us = NULL;
    pSHRegCreateUSKey(P(""), KEY_ALL_ACCESS, NULL, &us, 6);
    for (int flags = 0; flags < 17; flags++) {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, L"v"), RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, KEY, L"v");
        printf("write, flags %x:", flags), ASK(pSHRegWriteUSValue(us, T_("v"), REG_SZ, T_("one"), 4 * sizeof(T), flags));
        for (int m = 0; m < 2; m++) {
            WCHAR b[20] = L"~";
            DWORD n = sizeof b, kind = 99;
            LSTATUS r = RegGetValueW(m ? HKEY_LOCAL_MACHINE : HKEY_CURRENT_USER, KEY, L"v", RRF_RT_ANY, &kind, b, &n);
            printf(" %ld %lu", r, n), units(b, lstrlenW(b));
        }
        printf("\n");
    }
    static const struct {
        DWORD kind, size;
        const T *data;
    } writes[] = {{REG_SZ, 2, T_("abc")}, {REG_SZ, 0, T_("abc")}, {REG_SZ, 0, NULL}, {REG_SZ, 4, NULL}, {REG_EXPAND_SZ, 4, T_("abc")}, {REG_MULTI_SZ, 5, T_("a\0b\0")}, {REG_BINARY, 3, T_("abc")}, {REG_DWORD, 4, T_("abc")}, {REG_NONE, 3, T_("abc")}, {77, 4, T_("abc")}, {REG_SZ, 4, BAD}, {REG_BINARY, 4, BAD}, {REG_BINARY, 4, NULL}, {REG_LINK, 4, T_("abc")}, {REG_SZ, 3, T_("\xE9\xE8")}};
    for (int i = 0; i < 15; i++) {
        BYTE b[40];
        DWORD n = sizeof b, kind = 99;
        RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, L"v");
        DWORD size = writes[i].size * (writes[i].kind == REG_SZ || writes[i].kind == REG_EXPAND_SZ || writes[i].kind == REG_MULTI_SZ ? sizeof(T) : 1);
        printf("write type %lu, %lu:", writes[i].kind, writes[i].size), ASK(pSHRegWriteUSValue(us, T_("v"), writes[i].kind, writes[i].data, size, 2));
        LSTATUS r = RegGetValueW(HKEY_CURRENT_USER, KEY, L"v", RRF_RT_ANY | RRF_NOEXPAND, &kind, NULL, &n);
        HKEY key;
        n = sizeof b;
        if (!RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_READ, &key)) r = RegQueryValueExW(key, L"v", NULL, &kind, b, &n), RegCloseKey(key);
        printf(", then %ld type %lu:", r, kind);
        if (!r) hex(b, (int)n);
        printf("\n");
    }
    printf("write NULL:"), ASK(pSHRegWriteUSValue(NULL, T_("v"), REG_SZ, T_("abc"), 4 * sizeof(T), 2)), ASK(pSHRegWriteUSValue(us, NULL, REG_SZ, T_("abc"), 4 * sizeof(T), 2)), ASK(pSHRegWriteUSValue(us, BAD, REG_SZ, T_("abc"), 4 * sizeof(T), 2)), ASK(pSHRegWriteUSValue(BAD, T_("v"), REG_SZ, T_("abc"), 4 * sizeof(T), 2)), printf("\n");
    // A handle whose key is there for the user alone, and a write to the machine's.
    if (us) pSHRegCloseUSKey(us);
    clear(), us = NULL;
    pSHRegCreateUSKey(P(""), KEY_ALL_ACCESS, NULL, &us, 2);
    DWORD keys = 77, key_len = 77, values = 77, value_len = 77;
#define INFO(flags) keys = key_len = values = value_len = 77, ASK(pSHRegQueryInfoUSKey(us, &keys, &key_len, &values, &value_len, flags)), printf(" %lu %lu %lu %lu", keys, key_len, values, value_len)
    printf("the user's alone:"), INFO(0), INFO(1), INFO(2), INFO(0x11), INFO(0x12);
    printf("\nafter a write:"), ASK(pSHRegWriteUSValue(us, T_("m"), REG_SZ, T_("abc"), 4 * sizeof(T), 8)), INFO(0), INFO(1), INFO(2);
    pSHRegWriteUSValue(us, T_("name"), REG_SZ, T_("value"), 6 * sizeof(T), 2), pSHRegWriteUSValue(us, T_("m"), REG_SZ, T_("user"), 5 * sizeof(T), 2);
    printf("\nboth have values:");
    for (int flags = 0; flags < 5; flags++) INFO(flags);
    printf("\ninfo NULL:"), ASK(pSHRegQueryInfoUSKey(us, NULL, NULL, NULL, NULL, 0)), ASK(pSHRegQueryInfoUSKey(NULL, &keys, NULL, NULL, NULL, 0)), ASK(pSHRegQueryInfoUSKey(BAD, &keys, NULL, NULL, NULL, 0)), ASK(pSHRegQueryInfoUSKey(us, BAD, NULL, NULL, NULL, 0)), printf("\n");
    for (int flags = 0; flags < 4; flags++)
        for (DWORD index = 0; index < 3; index++) {
            T name[20], data[20];
            NAME(fresh)(name, 12), NAME(fresh)(data, 12);
            DWORD cch = 12, size = sizeof data, kind = 99;
            printf("value %lu, flags %x:", index, flags), ASK(pSHRegEnumUSValue(us, index, name, &cch, &kind, data, &size, flags)), printf(" %lu", cch), SHOW(name, 6), printf(" type %lu, %lu", kind, size), SHOW(data, 7), printf("\n");
        }
    for (DWORD room = 0; room < 6; room++) {
        T name[20], data[20];
        NAME(fresh)(name, 12), NAME(fresh)(data, 12);
        DWORD cch = room, size = room * 2, kind = 99;
        printf("value in %lu:", room), ASK(pSHRegEnumUSValue(us, 0, name, &cch, &kind, data, &size, 1)), printf(" %lu", cch), SHOW(name, 6), printf(" type %lu, %lu", kind, size), SHOW(data, 7), printf("\n");
    }
    T name[20];
    DWORD cch = 20, size = 20;
    printf("value NULL:"), ASK(pSHRegEnumUSValue(us, 0, NULL, &cch, NULL, NULL, NULL, 1)), ASK(pSHRegEnumUSValue(us, 0, name, NULL, NULL, NULL, NULL, 1)), ASK(pSHRegEnumUSValue(us, 0, name, &cch, NULL, NULL, NULL, 1)), cch = 20, ASK(pSHRegEnumUSValue(us, 0, name, &cch, NULL, NULL, &size, 1)), printf(" %lu", size), cch = 20, ASK(pSHRegEnumUSValue(us, 0, name, &cch, NULL, name, NULL, 1)), cch = 20, ASK(pSHRegEnumUSValue(NULL, 0, name, &cch, NULL, NULL, NULL, 1)), ASK(pSHRegEnumUSValue(BAD, 0, name, &cch, NULL, NULL, NULL, 1));
    if (us) printf("\nclose:"), ASK(pSHRegCloseUSKey(us)), ASK(pSHRegCloseUSKey(NULL));
    (void)pSHRegOpenUSKey;
    printf("\n");
    clear();
}
#endif
