// level: crt
// link: shlwapi advapi32 ole32 uuid user32
//
// M11, D1324: the parts of shlwapi's association functions that Wine answers
// differently or lacks, by Learn's pages, and minwine's inferred answers,
// marked "inferred" at their check. Self-checking (D49); the "observe" lines
// are for a native run to compare.
// Native run 52106714478 confirmed nothing here: the program crashed on Windows
// before its buffered output was written (D1418).
#define COBJMACROS
#define _WIN32_IE 0x0700
#include <initguid.h>
#include <objbase.h>
#include "m11_b_p17.h"
#include "m11_b_p17_assoc.h"

#define CLSID_TEXT L"{A9B1C2D3-0017-4A5B-8C6D-000000000001}"

static void commands(void) {
    // Without a verb the default one, which is open.
    const WCHAR *cmd = L"\"C:\\p17 orchard\\press.exe\" \"%1\"";
    check("command", ask_w(0, ASSOCSTR_COMMAND, L".p17apple", NULL, cmd));
    check("command-verb", ask_w(0, ASSOCSTR_COMMAND, L".p17apple", L"slice", L"C:\\p17\\knife.exe -s \"%1\""));
    check("command-progid", ask_w(0, ASSOCSTR_COMMAND, L"p17apple.fruit", L"open", cmd));
    check("command-a", ask_a(0, ASSOCSTR_COMMAND, ".p17apple", "open", "\"C:\\p17 orchard\\press.exe\" \"%1\""));
    check("exe", ask_w(0, ASSOCSTR_EXECUTABLE, L".p17apple", L"open", L"C:\\p17 orchard\\press.exe"));
    check("exe-a", ask_a(0, ASSOCSTR_EXECUTABLE, ".p17apple", "open", "C:\\p17 orchard\\press.exe"));
    n = 260;
    check("no-verb", AssocQueryStringW(0, ASSOCSTR_COMMAND, L".p17apple", L"peel", w, &n) == NONE);
    check("no-ext", AssocQueryStringW(0, ASSOCSTR_COMMAND, L".p17pear", NULL, w, &n) == NONE);
}

static void sizes(void) {
    n = 0;
    check("size", AssocQueryStringW(0, ASSOCSTR_CONTENTTYPE, L".p17apple", NULL, NULL, &n) == S_FALSE && n == 15);
    n = 0;
    check("size-a", AssocQueryStringA(0, ASSOCSTR_CONTENTTYPE, ".p17apple", NULL, NULL, &n) == S_FALSE && n == 15);
    n = 5;
    check("short", AssocQueryStringW(ASSOCF_NOTRUNCATE, ASSOCSTR_CONTENTTYPE, L".p17apple", NULL, w, &n) == E_POINTER && n == 15);
    n = 15;
    check("fits", AssocQueryStringW(ASSOCF_NOTRUNCATE, ASSOCSTR_CONTENTTYPE, L".p17apple", NULL, w, &n) == S_OK && n == 15
        && same_w(w, L"text/x-orchard"));
}

static void basic_strings(void) {
    check("doc-name", ask_w(0, ASSOCSTR_FRIENDLYDOCNAME, L".p17apple", NULL, L"Orchard fruit"));
    check("icon", ask_w(0, ASSOCSTR_DEFAULTICON, L".p17apple", NULL, L"C:\\p17\\fruit.dll,-3"));
    check("handler", ask_w(0, ASSOCSTR_SHELLEXTENSION, L".p17apple", HANDLER, L"{A9B1C2D3-0017-4A5B-8C6D-7E8F90A1B2C3}"));
    n = 260;
    check("by-key", !AssocQueryStringByKeyW(0, ASSOCSTR_EXECUTABLE, key, L"open", w, &n) && same_w(w, L"C:\\p17 orchard\\press.exe"));
    n = 260;
    check("by-key-a", !AssocQueryStringByKeyA(0, ASSOCSTR_COMMAND, key, "slice", a, &n) && same_a(a, "C:\\p17\\knife.exe -s \"%1\""));
}

static void keys(void) {
    HKEY k = NULL;
    check("key-class", !AssocQueryKeyW(0, ASSOCKEY_CLASS, L".p17apple", NULL, &k) && default_is(k, L"An apple"));
    if (k) RegCloseKey(k);
    k = NULL;
    check("key-class-a", !AssocQueryKeyA(0, ASSOCKEY_CLASS, "p17apple.fruit", NULL, &k) && default_is(k, L"An apple"));
    if (k) RegCloseKey(k);
    check("key-none", AssocQueryKeyW(0, ASSOCKEY_CLASS, L".p17pear", NULL, &k) == NONE);
}

static void basic_object(void) {
    IQueryAssociations *q = NULL, *again = NULL;
    IUnknown *u = NULL;
    HKEY k = NULL;
    check("create", !AssocCreate(CLSID_QueryAssociations, &IID_IQueryAssociations, (void **)&q) && q);
    if (!q) return;
    check("query", !q->lpVtbl->QueryInterface(q, &IID_IUnknown, (void **)&u) && u && IUnknown_Release(u) == 1);
    check("query-none", q->lpVtbl->QueryInterface(q, &IID_IStream, (void **)&again) == E_NOINTERFACE);
    check("init", !q->lpVtbl->Init(q, 0, L".p17apple", NULL, NULL));
    n = 260;
    check("string", !q->lpVtbl->GetString(q, 0, ASSOCSTR_EXECUTABLE, L"open", w, &n) && same_w(w, L"C:\\p17 orchard\\press.exe"));
    check("key", !q->lpVtbl->GetKey(q, 0, ASSOCKEY_CLASS, NULL, &k) && default_is(k, L"An apple"));
    if (k) RegCloseKey(k);
    check("init-key", !q->lpVtbl->Init(q, 0, NULL, key, NULL));
    n = 260;
    check("string-key", !q->lpVtbl->GetString(q, 0, ASSOCSTR_COMMAND, L"slice", w, &n) && same_w(w, L"C:\\p17\\knife.exe -s \"%1\""));
    check("init-none", FAILED(q->lpVtbl->Init(q, 0, NULL, NULL, NULL)));
    check("release", q->lpVtbl->Release(q) == 0);
}

static void basic_danger(void) {
    check("danger", AssocIsDangerous(L".exe") && AssocIsDangerous(L".Cmd") && AssocIsDangerous(L"exefile"));
    check("no-danger", !AssocIsDangerous(L".txt") && !AssocIsDangerous(L".p17pear"));
}

static void strings(void) {
    WCHAR self[MAX_PATH], cmd[MAX_PATH + 8];
    // Learn: "the first .exe or .dll in a command string", and with
    // ASSOCF_REMAPRUNDLL the target of Rundll.exe.
    check("remap", ask_w(ASSOCF_REMAPRUNDLL, ASSOCSTR_EXECUTABLE, L".p17apple", L"host", L"C:\\p17\\press.dll"));
    check("content-type", ask_w(0, ASSOCSTR_CONTENTTYPE, L".p17apple", NULL, L"text/x-orchard"));
    check("info-tip", ask_w(0, ASSOCSTR_INFOTIP, L".p17apple", NULL, L"prop:System.Size"));
    check("base-class", ask_w(0, ASSOCSTR_QUICKTIP, L".p17apple", NULL, L"prop:System.Kind"));
    n = 260;
    check("no-base-class", AssocQueryStringW(ASSOCF_IGNOREBASECLASS, ASSOCSTR_QUICKTIP, L".p17apple", NULL, w, &n) == NONE);
    check("base-verb", ask_w(0, ASSOCSTR_COMMAND, L".p17apple", L"weigh", L"C:\\p17\\scale.exe"));
    check("dde", ask_w(0, ASSOCSTR_DDECOMMAND, L".p17apple", L"slice", L"[slice(\"%1\")]"));
    // Learn's page on DDE says what stands for each subkey that is missing.
    check("dde-ifexec", ask_w(0, ASSOCSTR_DDEIFEXEC, L".p17apple", L"slice", L"[slice(\"%1\")]"));
    check("dde-app", ask_w(0, ASSOCSTR_DDEAPPLICATION, L".p17apple", L"slice", L"C:\\p17\\knife.exe -s \"%1\""));
    check("dde-topic", ask_w(0, ASSOCSTR_DDETOPIC, L".p17apple", L"slice", L"System"));
    put(L"p17apple.fruit\\shell\\slice\\ddeexec\\topic", NULL, L"Kitchen");
    check("dde-topic-own", ask_w(0, ASSOCSTR_DDETOPIC, L".p17apple", L"slice", L"Kitchen"));
    n = 260;
    check("dde-none", AssocQueryStringW(0, ASSOCSTR_DDETOPIC, L".p17apple", L"open", w, &n) == NONE);
    check("progid", ask_w(0, ASSOCSTR_PROGID, L".p17apple", NULL, L"p17apple.fruit"));
    // An extension without a class of its own is the class (inferred).
    put(L".p17plain\\shell\\open\\command", NULL, L"C:\\p17\\plain.exe");
    check("plain", ask_w(0, ASSOCSTR_COMMAND, L".p17plain", NULL, L"C:\\p17\\plain.exe"));
    n = 260;
    check("plain-progid", AssocQueryStringW(0, ASSOCSTR_PROGID, L".p17plain", NULL, w, &n) == NONE);
    // Truncated without ASSOCF_NOTRUNCATE.
    n = 5;
    check("cut", AssocQueryStringW(0, ASSOCSTR_CONTENTTYPE, L".p17apple", NULL, w, &n) == S_OK && n == 5 && same_w(w, L"text"));
    n = 260;
    check("unknown", AssocQueryStringW(0, 99, L".p17apple", NULL, w, &n) == E_INVALIDARG);
    check("app-id", AssocQueryStringW(0, ASSOCSTR_APPID, L".p17apple", NULL, w, &n) == HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED));
    check("null", AssocQueryStringW(0, ASSOCSTR_COMMAND, NULL, NULL, w, &n) == E_INVALIDARG
        && AssocQueryStringW(0, ASSOCSTR_COMMAND, L".p17apple", NULL, w, NULL) == E_INVALIDARG);

    // The name of a program: FriendlyAppName, the version's description, the
    // file's name.
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wsprintfW(cmd, L"\"%s\" %%1", self);
    put(L".p17seed\\shell\\open\\command", NULL, cmd);
    check("verify", ask_w(ASSOCF_VERIFY, ASSOCSTR_EXECUTABLE, L".p17seed", NULL, self));
    check("app-name-file", ask_w(0, ASSOCSTR_FRIENDLYAPPNAME, L".p17seed", NULL, PathFindFileNameW(self)));
    n = 260; // The error of a missing program is inferred.
    check("verify-none", AssocQueryStringW(ASSOCF_VERIFY, ASSOCSTR_EXECUTABLE, L".p17apple", NULL, w, &n)
        == HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND));
    put(L"Applications\\p17press.exe", L"FriendlyAppName", L"The cider press");
    put(L"Applications\\p17press.exe\\shell\\open\\command", NULL, L"C:\\p17\\p17press.exe");
    check("app-name", ask_w(ASSOCF_INIT_BYEXENAME, ASSOCSTR_FRIENDLYAPPNAME, L"p17press.exe", NULL, L"The cider press"));
    check("app-path", ask_w(ASSOCF_INIT_BYEXENAME, ASSOCSTR_COMMAND, L"D:\\x\\p17press.exe", NULL, L"C:\\p17\\p17press.exe"));

    // A name without a folder is searched for (inferred).
    put(L".p17seed\\shell\\open\\command", NULL, L"rundll32.exe C:\\p17\\press.dll,Run");
    n = 260;
    if (AssocQueryStringW(0, ASSOCSTR_EXECUTABLE, L".p17seed", NULL, w, &n) == S_OK)
        printf("observe: a bare name has a folder: %s\n", PathIsFileSpecW(w) ? "no" : "yes");
}

static void classes(void) {
    put(L"CLSID\\" CLSID_TEXT, NULL, L"The class");
    put(L"CLSID\\" CLSID_TEXT L"\\ProgID", NULL, L"p17apple.fruit");
    check("clsid", ask_w(0, ASSOCSTR_FRIENDLYDOCNAME, CLSID_TEXT, NULL, L"Orchard fruit"));
    check("clsid-own", ask_w(ASSOCF_INIT_NOREMAPCLSID, ASSOCSTR_FRIENDLYDOCNAME, CLSID_TEXT, NULL, L"The class"));
    put(L"p17scheme\\shell\\open\\command", NULL, L"C:\\p17\\scheme.exe %1");
    check("uri", ask_w(ASSOCF_IS_FULL_URI, ASSOCSTR_COMMAND, L"p17scheme://a/b", NULL, L"C:\\p17\\scheme.exe %1"));
    // HKEY_CURRENT_USER left out: the test's classes are the user's.
    n = 260;
    check("machine", AssocQueryStringW(ASSOCF_NOUSERSETTINGS, ASSOCSTR_COMMAND, L".p17apple", NULL, w, &n) == NONE);
    // Of verbs without a default the first (Learn, ShellExecuteEx's page).
    HKEY k = NULL;
    check("key-app", !AssocQueryKeyW(ASSOCF_INIT_BYEXENAME, ASSOCKEY_APP, L"p17press.exe", NULL, &k));
    n = sizeof w;
    check("key-app-name", !RegQueryValueExW(k, L"FriendlyAppName", NULL, NULL, (BYTE *)w, &n) && same_w(w, L"The cider press"));
    if (k) RegCloseKey(k);
    k = NULL;
    check("key-base", !AssocQueryKeyW(0, ASSOCKEY_BASECLASS, L".p17apple", NULL, &k) && k);
    if (k) RegCloseKey(k);
    k = NULL;
    check("key-exec", !AssocQueryKeyW(0, ASSOCKEY_SHELLEXECCLASS, L".p17apple", L"slice", &k) && default_is(k, L"An apple"));
    if (k) RegCloseKey(k);
    k = (HKEY)1;
    check("key-unknown", AssocQueryKeyW(0, 9, L".p17apple", NULL, &k) == E_INVALIDARG && !k);
}

static void object(void) {
    IQueryAssociations *q = NULL;
    IEnumString *e = (void *)1;
    DWORD flags = 0, size = sizeof flags;
    check("create-class", FAILED(AssocCreate(IID_IStream, &IID_IQueryAssociations, (void **)&q)) && !q);
    check("create-iid", AssocCreate(CLSID_QueryAssociations, &IID_IStream, (void **)&q) == E_NOINTERFACE && !q);
    check("create", !AssocCreate(CLSID_QueryAssociations, &IID_IUnknown, (void **)&q) && q);
    n = 260;
    check("before-init", q->lpVtbl->GetString(q, 0, ASSOCSTR_COMMAND, NULL, w, &n) == NONE);
    check("init", !q->lpVtbl->Init(q, 0, L".p17apple", NULL, NULL));
    check("edit-flags", !q->lpVtbl->GetData(q, 0, ASSOCDATA_EDITFLAGS, NULL, &flags, &size) && flags == 0x20000 && size == 4);
    size = sizeof w;
    check("value", !q->lpVtbl->GetData(q, 0, ASSOCDATA_VALUE, L"InfoTip", w, &size) && same_w(w, L"prop:System.Size") && size == 34);
    check("value-none", FAILED(q->lpVtbl->GetData(q, 0, ASSOCDATA_VALUE, L"Nothing", w, &size)));
    size = 1;
    check("value-short", q->lpVtbl->GetData(q, 0, ASSOCDATA_VALUE, L"InfoTip", w, &size) == HRESULT_FROM_WIN32(ERROR_MORE_DATA));
    // "This method is not implemented" (Learn).
    check("enum", q->lpVtbl->GetEnum(q, 0, 0, NULL, &IID_IEnumString, (void **)&e) == E_NOTIMPL && !e);
    // A root key that is not there leaves the old one (inferred).
    check("init-again", q->lpVtbl->Init(q, 0, L".p17pear", NULL, NULL) == NONE);
    n = 260;
    check("kept", !q->lpVtbl->GetString(q, 0, ASSOCSTR_PROGID, NULL, w, &n) && same_w(w, L"p17apple.fruit"));
    check("release", q->lpVtbl->Release(q) == 0);
}

static void danger(void) {
    // FTA_AlwaysUnsafe, and a class registered under a dangerous extension's
    // name (inferred).
    check("danger-flag", AssocIsDangerous(L".p17apple") && AssocIsDangerous(L"p17apple.fruit"));
    put(L".shs", NULL, L"p17fruit.script");
    put(L".p17plain", NULL, L"p17fruit.script");
    check("danger-of", AssocIsDangerous(L"p17fruit.script") && AssocIsDangerous(L".p17plain"));
    put(L".p17run", NULL, L"exefile");
    check("danger-class", AssocIsDangerous(L".p17run"));
    check("danger-null", !AssocIsDangerous(NULL) && !AssocIsDangerous(L"") && !AssocIsDangerous(L"exe"));
}

static void perceived(void) {
    PERCEIVED p = PERCEIVED_TYPE_FIRST;
    PERCEIVEDFLAG f = 99;
    LPWSTR name = NULL;
    check("png", AssocGetPerceivedType(L".png", &p, &f, &name) == S_OK && p == PERCEIVED_TYPE_IMAGE
        && f & PERCEIVEDFLAG_HARDCODED && name && same_w(name, L"image"));
    CoTaskMemFree(name);
    check("registered", AssocGetPerceivedType(L".p17apple", &p, &f, &name) == S_OK && p == PERCEIVED_TYPE_IMAGE
        && f == PERCEIVEDFLAG_SOFTCODED && name && same_w(name, L"image"));
    CoTaskMemFree(name);
    put(L".p17apple", L"PerceivedType", L"fruit");
    check("custom", AssocGetPerceivedType(L".p17apple", &p, &f, &name) == S_OK && p == PERCEIVED_TYPE_CUSTOM && name
        && same_w(name, L"fruit"));
    CoTaskMemFree(name);
    check("no-name", AssocGetPerceivedType(L".txt", &p, &f, NULL) == S_OK && p == PERCEIVED_TYPE_TEXT);
    name = (LPWSTR)1; // The HRESULT is inferred.
    check("unspecified", AssocGetPerceivedType(L".p17pear", &p, &f, &name) == HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)
        && p == PERCEIVED_TYPE_UNSPECIFIED && f == PERCEIVEDFLAG_UNDEFINED && !name);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    orchard();
    commands();
    sizes();
    basic_strings();
    keys();
    basic_object();
    basic_danger();
    strings();
    classes();
    object();
    danger();
    perceived();
    clear();
    printf("failures: %d\n", fails);
    return fails != 0;
}
