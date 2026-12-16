// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin
//
// M11 installer slice 4b (D932): the 64-bit custom action EXE of the test
// package tests/conformance/m11_msi_custom_action/ca.msi, which holds it in
// its Binary table (row EXE) and also runs it by path (types 34 and 50).
// Built here, copied to tests/fixtures/msi/caexe64.exe, and embedded by
// msi-package's fixture test. Its arguments are words, done in order:
//
//   wait <ms>     sleep
//   mark <Name>   write HKLM\SOFTWARE\MinwineCa (64-bit view): Exe<Name>
//                 (REG_DWORD 1) and Exe<Name>Dir (the current directory)
//   exit <n>      end with exit code n
//
// With no exit word it ends with 0. The conformance case
// m11_msi_custom_action checks those values.

#include <windows.h>

static const WCHAR *skip_spaces(const WCHAR *p) {
    while (*p == L' ' || *p == L'\t') p++;
    return p;
}

// The next word of p into out (at most n - 1 units); the rest after it.
static const WCHAR *word(const WCHAR *p, WCHAR *out, int n) {
    int i = 0;
    p = skip_spaces(p);
    while (*p && *p != L' ' && *p != L'\t') {
        if (i < n - 1) out[i++] = *p;
        p++;
    }
    out[i] = 0;
    return p;
}

static DWORD number(const WCHAR *s) {
    DWORD v = 0;
    while (*s >= L'0' && *s <= L'9') v = v * 10 + (DWORD)(*s++ - L'0');
    return v;
}

static int same(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b) a++, b++;
    return *a == *b;
}

static void mark(const WCHAR *name) {
    WCHAR value[80] = L"Exe";
    int i = 3;
    while (*name && i < 70) value[i++] = *name++;
    value[i] = 0;
    HKEY k;
    if (RegCreateKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\MinwineCa", 0, NULL, 0, KEY_SET_VALUE | KEY_WOW64_64KEY, NULL,
                        &k, NULL) != ERROR_SUCCESS)
        return;
    DWORD one = 1;
    RegSetValueExW(k, value, 0, REG_DWORD, (const BYTE *)&one, sizeof one);
    WCHAR dir[MAX_PATH];
    DWORD n = GetCurrentDirectoryW(MAX_PATH, dir);
    if (n > 0 && n < MAX_PATH) {
        value[i] = L'D';
        value[i + 1] = L'i';
        value[i + 2] = L'r';
        value[i + 3] = 0;
        RegSetValueExW(k, value, 0, REG_SZ, (const BYTE *)dir, (n + 1) * sizeof(WCHAR));
    }
    RegCloseKey(k);
}

void entry(void) {
    const WCHAR *p = skip_spaces(GetCommandLineW());
    // The program's own name, quoted or not.
    if (*p == L'"') {
        p++;
        while (*p && *p != L'"') p++;
        if (*p) p++;
    } else {
        while (*p && *p != L' ' && *p != L'\t') p++;
    }
    WCHAR verb[16], arg[64];
    for (;;) {
        p = word(p, verb, 16);
        if (!verb[0]) break;
        p = word(p, arg, 64);
        if (same(verb, L"wait")) Sleep(number(arg));
        else if (same(verb, L"mark")) mark(arg);
        else if (same(verb, L"exit")) ExitProcess(number(arg));
    }
    ExitProcess(0);
}
