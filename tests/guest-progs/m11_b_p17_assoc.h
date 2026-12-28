// The file types that m11_b_p17_assoc.c and m11_b_p17_assoc_learn.c register
// and take back (M11, D1324): for the machine where ROOT says so, because
// Wine's HKEY_CLASSES_ROOT does not show the user's classes, which on Windows
// needs an administrator.
#include <shlguid.h>

#ifndef ROOT
#define ROOT HKEY_CURRENT_USER
#endif
// The values of Learn's pages that the SDK's header lacks.
#define ASSOCSTR_PROGID 20
#define ASSOCSTR_APPID 21
#define ASSOCSTR_APPPUBLISHER 22
#define ASSOCF_IS_FULL_URI 0x4000

#define NONE HRESULT_FROM_WIN32(ERROR_NO_ASSOCIATION)
#define CLASSES L"Software\\Classes\\"
#define HANDLER L"{A9B1C2D3-0017-4A5B-8C6D-000000000017}"

static WCHAR w[260];
static char a[260];
static DWORD n;
static HKEY key;

static void put(const WCHAR *path, const WCHAR *name, const WCHAR *text) {
    WCHAR full[200] = CLASSES;
    lstrcatW(full, path);
    RegSetKeyValueW(ROOT, full, name, REG_SZ, text, 2 * lstrlenW(text) + 2);
}

static void clear(void) {
    static const WCHAR *const all[] = {
        L".p17apple", L"p17apple.fruit", L"p17fruit.base", L"Applications\\p17press.exe", L"p17scheme",
        L"CLSID\\{A9B1C2D3-0017-4A5B-8C6D-000000000001}", L".p17seed", L".p17plain", L".p17run", L".shs",
        L"p17bare", L".p17bare", L"p17empty", L".p17lost", L"p17seed.class", L"p17icon", L"SystemFileAssociations\\.p17kind", L"SystemFileAssociations\\.p17bare",
        L"Applications\\regsvr32.exe",
    };
    if (key) RegCloseKey(key);
    key = NULL;
    for (int i = 0; i < ARRAYSIZE(all); i++) {
        WCHAR full[200] = CLASSES;
        lstrcatW(full, all[i]);
        RegDeleteTreeW(ROOT, full);
    }
}

static void orchard(void) {
    DWORD flags = 0x00020000; // FTA_AlwaysUnsafe
    clear();
    put(L".p17apple", NULL, L"p17apple.fruit");
    put(L".p17apple", L"Content Type", L"text/x-orchard");
    put(L".p17apple", L"PerceivedType", L"image");
    put(L"p17apple.fruit", NULL, L"An apple");
    put(L"p17apple.fruit", L"FriendlyTypeName", L"Orchard fruit");
    put(L"p17apple.fruit", L"InfoTip", L"prop:System.Size");
    put(L"p17apple.fruit", L"BaseClass", L"p17fruit.base");
    put(L"p17apple.fruit\\DefaultIcon", NULL, L"C:\\p17\\fruit.dll,-3");
    put(L"p17apple.fruit\\shellex\\" HANDLER, NULL, L"{A9B1C2D3-0017-4A5B-8C6D-7E8F90A1B2C3}");
    put(L"p17apple.fruit\\shell\\open\\command", NULL, L"\"C:\\p17 orchard\\press.exe\" \"%1\"");
    put(L"p17apple.fruit\\shell\\slice\\command", NULL, L"C:\\p17\\knife.exe -s \"%1\"");
    put(L"p17apple.fruit\\shell\\slice\\ddeexec", NULL, L"[slice(\"%1\")]");
    put(L"p17apple.fruit\\shell\\host\\command", NULL, L"rundll32.exe C:\\p17\\press.dll,Run %1");
    put(L"p17fruit.base", L"QuickTip", L"prop:System.Kind");
    put(L"p17fruit.base\\shell\\weigh\\command", NULL, L"C:\\p17\\scale.exe");
    RegSetKeyValueW(ROOT, CLASSES L"p17apple.fruit", L"EditFlags", REG_DWORD, &flags, 4);
    RegOpenKeyExW(ROOT, CLASSES L"p17apple.fruit", 0, KEY_READ, &key);
}

static __attribute__((unused)) BOOL ask_w(ASSOCF f, ASSOCSTR s, const WCHAR *what, const WCHAR *extra, const WCHAR *want) {
    n = ARRAYSIZE(w);
    w[0] = 0;
    return AssocQueryStringW(f, s, what, extra, w, &n) == S_OK && same_w(w, want) && n == (DWORD)lstrlenW(want) + 1;
}

static __attribute__((unused)) BOOL ask_a(ASSOCF f, ASSOCSTR s, const char *what, const char *extra, const char *want) {
    n = sizeof a;
    a[0] = 0;
    return AssocQueryStringA(f, s, what, extra, a, &n) == S_OK && same_a(a, want) && n == (DWORD)lstrlenA(want) + 1;
}

static __attribute__((unused)) BOOL default_is(HKEY k, const WCHAR *want) {
    WCHAR text[64] = L"";
    DWORD size = sizeof text;
    return k && !RegQueryValueExW(k, NULL, NULL, NULL, (BYTE *)text, &size) && same_w(text, want);
}
