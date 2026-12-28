// level: crt
// link: advapi32 ole32
// cflags: -fms-extensions
//
// Asks shcore.dll what the repairs of D1466 left open: rooms below 0, file flags in the
// place of attributes, a file that is made to be deleted, and keys without a name. It
// only prints.
#define COBJMACROS
#include <initguid.h>
#include <objbase.h>
#include <stdio.h>
#include <windows.h>

static HMODULE core;
#define F(ret, name, args) ret(WINAPI *p##name) args = (void *)GetProcAddress(core, #name)
#define KEY L"Software\\m11-shcore-probe4"

static void rooms(void) {
    F(int, SHAnsiToAnsi, (LPCSTR, LPSTR, int));
    F(int, SHUnicodeToUnicode, (LPCWSTR, LPWSTR, int));
    F(int, SHAnsiToUnicode, (LPCSTR, LPWSTR, int));
    F(int, SHUnicodeToAnsi, (LPCWSTR, LPSTR, int));
    static const int less[] = {-1, -2, (int)0x80000000};
    for (int i = 0; i < 3; i++) {
        char a[8] = "pppp", b[8] = "pppp";
        WCHAR w[8] = L"pppp", v[8] = L"pppp";
        printf("room %d: A to A %d", less[i], pSHAnsiToAnsi("xy", a, less[i]));
        printf(" %s, W to W %d", a, pSHUnicodeToUnicode(L"xy", w, less[i]));
        printf(" %ls, A to W %d", w, pSHAnsiToUnicode("xy", v, less[i]));
        printf(" %ls, W to A %d", v, pSHUnicodeToAnsi(L"xy", b, less[i]));
        printf(" %s\n", b);
    }
}

static WCHAR path[MAX_PATH + 40];

static void flags(void) {
    F(HRESULT, SHCreateStreamOnFileEx, (LPCWSTR, DWORD, DWORD, BOOL, IStream *, IStream **));
    static const DWORD attributes[] = {0, 1, 2, 0x80, 0x100, 0x02000000, 0x04000000, 0x08000000, 0x10000000, 0x20000000, 0x40000000, 0x80000000};
    static const DWORD modes[] = {STGM_CREATE | STGM_READWRITE, STGM_CREATE | STGM_READWRITE | STGM_DELETEONRELEASE, STGM_READWRITE};
    for (int m = 0; m < 3; m++)
        for (int i = 0; i < 12; i++) {
            IStream *s = NULL;
            char b[4] = "";
            ULONG n = 0;
            SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
            DeleteFileW(path);
            if (m == 2) CloseHandle(CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
            HRESULT r = pSHCreateStreamOnFileEx(path, modes[m], attributes[i], m != 2, NULL, &s);
            printf("mode %lx, attributes %lx: %lx", modes[m], attributes[i], r);
            if (s) {
                HRESULT w = s->lpVtbl->Write(s, "abc", 3, &n);
                printf(", write %lx %lu", w, n);
                IStream_Seek(s, (LARGE_INTEGER){.QuadPart = 0}, STREAM_SEEK_SET, NULL);
                w = s->lpVtbl->Read(s, b, 3, &n);
                printf(", read %lx %lu %.3s", w, n, b);
                IStream_Release(s);
            }
            printf(", then %lx\n", GetFileAttributesW(path));
        }
    SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(path);
}

static void keys(void) {
    F(LSTATUS, SHDeleteKeyA, (HKEY, LPCSTR));
    F(LSTATUS, SHDeleteKeyW, (HKEY, LPCWSTR));
    F(LSTATUS, SHDeleteEmptyKeyA, (HKEY, LPCSTR));
    for (int i = 0; i < 5; i++) {
        HKEY key, sub;
        RegCreateKeyExW(HKEY_CURRENT_USER, KEY, 0, NULL, 0, i == 3 ? KEY_READ : KEY_ALL_ACCESS, NULL, &key, NULL);
        if (i != 2 && i != 3 && !RegCreateKeyExW(key, L"below", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &sub, NULL)) RegCloseKey(sub);
        LSTATUS r = i == 0 ? pSHDeleteKeyA(key, "") : i == 1 ? pSHDeleteKeyA(key, NULL) : i == 2 ? pSHDeleteEmptyKeyA(key, "") : i == 3 ? pSHDeleteKeyW(key, L"") : pSHDeleteKeyW(key, L"\\below");
        printf("delete %d: %ld", i, r);
        r = RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_READ, &sub);
        printf(", then %ld\n", r);
        if (!r) RegCloseKey(sub);
        RegCloseKey(key);
        RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
    }
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    core = LoadLibraryW(L"shcore.dll");
    GetTempPathW(MAX_PATH, path);
    lstrcatW(path, L"m11-shcore-probe4.txt");
    rooms();
    flags();
    keys();
    printf("end\n");
    return 0;
}
