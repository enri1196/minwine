// level: crt
// link: shlwapi advapi32 ole32 uuid user32
//
// M11, D1324: the parts of shlwapi's association functions that Wine answers
// differently or lacks, by Learn's pages, and minwine's inferred answers,
// marked "inferred" at their check. Self-checking (D49); the "observe" lines
// are for a native run to compare.
// A comment names the native run and the line of its output (docs/m11-evidence/typed) that an
// answer comes from.
#define COBJMACROS
#define _WIN32_IE 0x0700
#include <initguid.h>
#include <objbase.h>
#include "m11_b_p17.h"
#include "m11_b_p17_assoc.h"

/// The answer for a program that is not there.
#define MISSING CO_E_APPNOTFOUND
/// Not in the compiler's headers.
#define PER_MACHINE_ONLY 0x8000
/// What the shell has for a class that names no properties.
#define PROPERTIES L"prop:System.ItemTypeText;System.Size;System.DateModified"

/// A string that is refused: an empty text, and the count as it was.
static BOOL none_w(ASSOCF f, ASSOCSTR s, const WCHAR *what, const WCHAR *extra, HRESULT want) {
    n = ARRAYSIZE(w);
    lstrcpyW(w, L"~");
    HRESULT got = AssocQueryStringW(f, s, what, extra, w, &n);
    if (got != want || w[0] || n != ARRAYSIZE(w)) printf("  got %lx [%ls] %lu\n", got, w, n);
    return got == want && !w[0] && n == ARRAYSIZE(w);
}

/// The same as ask_w for a path of this program's registry: in what a 32-bit program writes
/// below Software\\Classes, Windows puts SysWow64 for a System32 in some places (C48 probe9,
/// "== written").
static BOOL ask_path(ASSOCF f, ASSOCSTR s, const WCHAR *what, const WCHAR *extra, const WCHAR *want) {
    n = ARRAYSIZE(w);
    w[0] = 0;
    HRESULT got = AssocQueryStringW(f, s, what, extra, w, &n);
    WCHAR *at = StrStrIW(w, L"SysWow64");
    if (at) memcpy(at, L"System32", 16);
    return got == S_OK && same_w(w, want) && n == (DWORD)lstrlenW(want) + 1;
}

/// Whether there is a class of this name.
static BOOL there(const WCHAR *name) {
    HKEY k;
    return !RegOpenKeyExW(HKEY_CLASSES_ROOT, name, 0, KEY_READ, &k) && !RegCloseKey(k);
}

#define CLSID_TEXT L"{A9B1C2D3-0017-4A5B-8C6D-000000000001}"

static void commands(void) {
    // Without a verb the default one, which is open.
    const WCHAR *cmd = L"\"C:\\p17 orchard\\press.exe\" \"%1\"";
    check("command", ask_w(0, ASSOCSTR_COMMAND, L".p17apple", NULL, cmd));
    check("command-verb", ask_w(0, ASSOCSTR_COMMAND, L".p17apple", L"slice", L"C:\\p17\\knife.exe -s \"%1\""));
    check("command-progid", ask_w(0, ASSOCSTR_COMMAND, L"p17apple.fruit", L"open", cmd));
    check("command-a", ask_a(0, ASSOCSTR_COMMAND, ".p17apple", "open", "\"C:\\p17 orchard\\press.exe\" \"%1\""));
    // The program has to be there (C43 probe2, "string 2 of .m11fruit: 800401f5").
    check("exe", none_w(0, ASSOCSTR_EXECUTABLE, L".p17apple", L"open", MISSING));
    n = 260;
    check("exe-a", AssocQueryStringA(0, ASSOCSTR_EXECUTABLE, ".p17apple", "open", a, &n) == MISSING);
    n = 260;
    check("no-verb", AssocQueryStringW(0, ASSOCSTR_COMMAND, L".p17apple", L"peel", w, &n) == NONE);
    // Windows has the class "Unknown" for it (C43 probe2, "string 1 of .m11none", also with 400).
    check("no-ext", AssocQueryStringW(0, ASSOCSTR_COMMAND, L".p17pear", NULL, w, &n) == (there(L"Unknown") ? S_OK : NONE));
    check("no-ext-ignored", none_w(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_COMMAND, L".p17pear", NULL, NONE));
}

static void sizes(void) {
    n = 0;
    check("size", AssocQueryStringW(0, ASSOCSTR_CONTENTTYPE, L".p17apple", NULL, NULL, &n) == S_FALSE && n == 15);
    n = 0;
    HRESULT size_a = AssocQueryStringA(0, ASSOCSTR_CONTENTTYPE, ".p17apple", NULL, NULL, &n);
    observe("size-a", size_a), observe("size-a count", n);
    // Room for two bytes a character (C46 probe7, "name in 0: 1 40", and this program's own line).
    check("size-a", size_a == S_FALSE && n == 30);
    // A cut text is whole to the A form (C46 probe7, "name in 18: ... 0 18 [A class with a na.").
    n = 5;
    check("short-a", !AssocQueryStringA(ASSOCF_NOTRUNCATE, ASSOCSTR_CONTENTTYPE, ".p17apple", NULL, a, &n) && n == 5 && same_a(a, "text"));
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
    check("by-key", AssocQueryStringByKeyW(0, ASSOCSTR_EXECUTABLE, key, L"open", w, &n) == MISSING);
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
    k = NULL;
    check("key-none", AssocQueryKeyW(0, ASSOCKEY_CLASS, L".p17pear", NULL, &k) == (there(L"Unknown") ? S_OK : NONE));
    if (k) RegCloseKey(k);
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
    check("string", q->lpVtbl->GetString(q, 0, ASSOCSTR_EXECUTABLE, L"open", w, &n) == MISSING);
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
    // Windows has the target without the flag too, and only one that is there (C45 probe6,
    // "string 2 of .m11cmd by dll"; C43 probe2, "by host: 80070002").
    static const WCHAR library[] = L"C:\\Windows\\System32\\shell32.dll";
    put(L"p17apple.fruit\\shell\\library\\command", NULL, L"rundll32.exe C:\\Windows\\System32\\shell32.dll,Run %1");
    check("remap", ask_w(ASSOCF_REMAPRUNDLL, ASSOCSTR_EXECUTABLE, L".p17apple", L"library", library)
        && ask_w(0, ASSOCSTR_EXECUTABLE, L".p17apple", L"library", library));
    check("remap-none", none_w(ASSOCF_REMAPRUNDLL, ASSOCSTR_EXECUTABLE, L".p17apple", L"host", HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)));
    check("content-type", ask_w(0, ASSOCSTR_CONTENTTYPE, L".p17apple", NULL, L"text/x-orchard"));
    check("info-tip", ask_w(0, ASSOCSTR_INFOTIP, L".p17apple", NULL, L"prop:System.Size"));
    // The value BaseClass counts for nothing (C41, this program's "base-class"; C43 probe2,
    // "string 1 of .m11fruit by weigh: 80070483").
    check("base-class", ask_w(0, ASSOCSTR_QUICKTIP, L".p17apple", NULL, PROPERTIES));
    check("no-base-class", ask_w(ASSOCF_IGNOREBASECLASS, ASSOCSTR_QUICKTIP, L".p17apple", NULL, PROPERTIES));
    check("base-verb", none_w(0, ASSOCSTR_COMMAND, L".p17apple", L"weigh", NONE));
    check("dde", ask_w(0, ASSOCSTR_DDECOMMAND, L".p17apple", L"slice", L"[slice(\"%1\")]"));
    // Learn's page on DDE says what stands for each subkey that is missing. Windows has none for
    // ifexec, and the program's name for the application, which needs the program (C43 probe2,
    // "string 8" and "string 9 of .m11fruit by slice"; C45 probe6, "string 9 of .m11cmd by dll").
    check("dde-ifexec", none_w(0, ASSOCSTR_DDEIFEXEC, L".p17apple", L"slice", NONE));
    check("dde-app", none_w(0, ASSOCSTR_DDEAPPLICATION, L".p17apple", L"slice", MISSING));
    check("dde-app-name", ask_w(0, ASSOCSTR_DDEAPPLICATION, L".p17apple", L"library", L"shell32"));
    check("dde-topic", ask_w(0, ASSOCSTR_DDETOPIC, L".p17apple", L"slice", L"System"));
    put(L"p17apple.fruit\\shell\\slice\\ddeexec\\topic", NULL, L"Kitchen");
    check("dde-topic-own", ask_w(0, ASSOCSTR_DDETOPIC, L".p17apple", L"slice", L"Kitchen"));
    // C43 probe2, "string 10 of .m11fruit".
    check("dde-none", ask_w(0, ASSOCSTR_DDETOPIC, L".p17apple", L"open", L"System"));
    check("progid", ask_w(0, ASSOCSTR_PROGID, L".p17apple", NULL, L"p17apple.fruit"));
    // An extension without a class of its own is the class (inferred).
    put(L".p17plain\\shell\\open\\command", NULL, L"C:\\p17\\plain.exe");
    check("plain", ask_w(0, ASSOCSTR_COMMAND, L".p17plain", NULL, L"C:\\p17\\plain.exe"));
    // C43 probe2, "string 20 of .m11plain".
    check("plain-progid", ask_w(0, ASSOCSTR_PROGID, L".p17plain", NULL, L"Unknown"));
    // Truncated without ASSOCF_NOTRUNCATE, and no success (C43 probe2, "string in 14, flags 0").
    n = 5;
    check("cut", AssocQueryStringW(0, ASSOCSTR_CONTENTTYPE, L".p17apple", NULL, w, &n) == HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)
        && n == 15 && same_w(w, L"text"));
    n = 260;
    check("unknown", AssocQueryStringW(0, 99, L".p17apple", NULL, w, &n) == E_INVALIDARG);
    // C43 probe2, "string 21 of .m11fruit".
    check("app-id", none_w(0, ASSOCSTR_APPID, L".p17apple", NULL, NONE));
    check("null", AssocQueryStringW(0, ASSOCSTR_COMMAND, NULL, NULL, w, &n) == E_INVALIDARG
        && AssocQueryStringW(0, ASSOCSTR_COMMAND, L".p17apple", NULL, w, NULL) == E_INVALIDARG);

    // The name of a program: FriendlyAppName, the version's description, the
    // file's name without its extension (C47 probe8, "string 4 of .m11own").
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wsprintfW(cmd, L"\"%s\" %%1", self);
    put(L".p17seed", NULL, L"p17seed.class");
    put(L"p17seed.class\\shell\\open\\command", NULL, cmd);
    check("verify", ask_w(ASSOCF_VERIFY, ASSOCSTR_EXECUTABLE, L".p17seed", NULL, self));
    // Without COM Windows has no name for such a program (inferred: C48, this line, and "string 4
    // of .m11class" of probe9, which starts COM).
    n = 260;
    observe("app-name-file without COM", AssocQueryStringW(0, ASSOCSTR_FRIENDLYAPPNAME, L".p17seed", NULL, w, &n));
    CoInitialize(NULL);
    PathRemoveExtensionW(self);
    check("app-name-file", ask_w(0, ASSOCSTR_FRIENDLYAPPNAME, L".p17seed", NULL, PathFindFileNameW(self)));
    // "string 22 of .m11own".
    check("no-publisher", none_w(0, ASSOCSTR_APPPUBLISHER, L".p17seed", NULL, HRESULT_FROM_WIN32(ERROR_NOT_FOUND)));
    CoUninitialize();
    // C43 probe2, "flags 40, string 2 of .m11fruit".
    check("verify-none", none_w(ASSOCF_VERIFY, ASSOCSTR_EXECUTABLE, L".p17apple", NULL, MISSING));
    put(L"Applications\\p17press.exe", L"FriendlyAppName", L"The cider press");
    put(L"Applications\\p17press.exe\\shell\\open\\command", NULL, L"C:\\p17\\p17press.exe");
    // FriendlyAppName is of no use without the program (C43 probe2, "flags 2, string 4 of
    // m11press.exe").
    check("app-name", none_w(ASSOCF_INIT_BYEXENAME, ASSOCSTR_FRIENDLYAPPNAME, L"p17press.exe", NULL, HRESULT_FROM_WIN32(ERROR_NOT_FOUND)));
    check("app-path", ask_w(ASSOCF_INIT_BYEXENAME, ASSOCSTR_COMMAND, L"D:\\x\\p17press.exe", NULL, L"C:\\p17\\p17press.exe"));

    // A name without a folder is searched for (inferred).
    put(L"p17seed.class\\shell\\open\\command", NULL, L"rundll32.exe C:\\p17\\press.dll,Run");
    n = 260;
    if (AssocQueryStringW(0, ASSOCSTR_EXECUTABLE, L".p17seed", NULL, w, &n) == S_OK)
        printf("observe: a bare name has a folder: %s\n", PathIsFileSpecW(w) ? "no" : "yes");
}

static void classes(void) {
    put(L"CLSID\\" CLSID_TEXT, NULL, L"The class");
    put(L"CLSID\\" CLSID_TEXT L"\\ProgID", NULL, L"p17apple.fruit");
    // Neither the class's name nor its program ID's, but the ID itself (C43 probe2, "string 3" and
    // "string 20 of {A9B1C2D3-0117-").
    check("clsid", none_w(0, ASSOCSTR_FRIENDLYDOCNAME, CLSID_TEXT, NULL, NONE));
    check("clsid-own", none_w(ASSOCF_INIT_NOREMAPCLSID, ASSOCSTR_FRIENDLYDOCNAME, CLSID_TEXT, NULL, NONE));
    check("clsid-progid", ask_w(0, ASSOCSTR_PROGID, CLSID_TEXT, NULL, L"p17apple.fruit"));
    put(L"p17scheme\\shell\\open\\command", NULL, L"C:\\p17\\scheme.exe %1");
    // The scheme's name alone finds it, even with the flag for a whole address (C43 probe2,
    // "flags 4000, string 1 of m11scheme://a/b", and "of m11scheme").
    check("uri", none_w(ASSOCF_IS_FULL_URI, ASSOCSTR_COMMAND, L"p17scheme://a/b", NULL, NONE));
    check("uri-scheme", ask_w(0, ASSOCSTR_COMMAND, L"p17scheme", NULL, L"C:\\p17\\scheme.exe %1"));
    // The test's classes are the user's, which this flag does not leave out (C43 probe2,
    // "flags 10, string 1 of .m11fruit").
    check("machine", ask_w(ASSOCF_NOUSERSETTINGS, ASSOCSTR_COMMAND, L".p17apple", NULL, L"\"C:\\p17 orchard\\press.exe\" \"%1\""));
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

/// What a class answers that lacks something: C46 probe7, "string N of" the class that has the same
/// here (m11bare.class, m11noproto, m11empty, m11none.class, .m11lost).
static void lacking(void) {
    const HRESULT no_file = HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND);
    const WCHAR *program = L"C:\\Windows\\System32\\regsvr32.exe", *command = L"C:\\Windows\\System32\\regsvr32.exe %1";
    put(L"p17bare\\shell\\open\\command", NULL, command);
    put(L".p17bare", NULL, L"p17bare");
    put(L"p17empty", NULL, L"");
    put(L".p17lost", NULL, L"p17lost.class");
    check("bare-name", none_w(0, ASSOCSTR_FRIENDLYDOCNAME, L"p17bare", NULL, no_file));
    check("bare-tip", none_w(0, ASSOCSTR_INFOTIP, L"p17bare", NULL, no_file) && none_w(0, ASSOCSTR_TILEINFO, L"p17bare", NULL, no_file));
    check("bare-type", none_w(0, ASSOCSTR_CONTENTTYPE, L"p17bare", NULL, no_file));
    check("bare-protocol", none_w(0, ASSOCSTR_SUPPORTED_URI_PROTOCOLS, L"p17bare", NULL, no_file));
    check("bare-icon", ask_path(0, ASSOCSTR_DEFAULTICON, L"p17bare", NULL, program) && ask_path(0, ASSOCSTR_DEFAULTICON, L".p17bare", NULL, program));
    put(L"p17bare", L"URL Protocol", L"");
    check("protocol", ask_w(0, ASSOCSTR_SUPPORTED_URI_PROTOCOLS, L"p17bare", NULL, L"p17bare:"));
    check("empty", none_w(0, ASSOCSTR_FRIENDLYDOCNAME, L"p17empty", NULL, no_file) && none_w(0, ASSOCSTR_DDETOPIC, L"p17empty", NULL, NONE)
        && none_w(0, ASSOCSTR_DEFAULTICON, L"p17empty", NULL, NONE) && none_w(0, ASSOCSTR_SUPPORTED_URI_PROTOCOLS, L"p17empty", NULL, NONE));
    check("no-class", none_w(0, ASSOCSTR_FRIENDLYDOCNAME, L"p17none", NULL, NONE) && none_w(0, ASSOCSTR_CONTENTTYPE, L"p17none", NULL, NONE)
        && none_w(0, ASSOCSTR_DDETOPIC, L"p17none", NULL, NONE) && none_w(0, ASSOCSTR_INFOTIP, L"p17none", NULL, NONE));
    check("lost-class", ask_w(0, ASSOCSTR_FRIENDLYDOCNAME, L".p17lost", NULL, L"p17lost.class") && ask_w(0, ASSOCSTR_PROGID, L".p17lost", NULL, L"Unknown")
        && ask_w(0, ASSOCSTR_SUPPORTED_URI_PROTOCOLS, L".p17lost", NULL, L"*:") && none_w(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_PROGID, L".p17lost", NULL, NONE));
    // Neither flag leaves the user's classes out ("flags 8000" and "flags 8010").
    check("per-machine", ask_w(PER_MACHINE_ONLY, ASSOCSTR_FRIENDLYDOCNAME, L".p17lost", NULL, L"p17lost.class")
        && ask_path(PER_MACHINE_ONLY | ASSOCF_NOUSERSETTINGS, ASSOCSTR_COMMAND, L"p17bare", NULL, command));
    // The icon is the program of open, whatever the verb asked for, the default one and the
    // program's own key (C47 probe8, "string 15 of .m11icon by lost", "of .m11self by none"; C45
    // probe6, "string 15 of .m11cmd", which has no open).
    put(L"p17icon\\shell\\other\\command", NULL, command);
    put(L"p17icon", NULL, L"A class");
    check("icon-other", none_w(0, ASSOCSTR_DEFAULTICON, L"p17icon", NULL, NONE));
    put(L"p17icon\\shell\\open\\command", NULL, command);
    put(L"Applications\\regsvr32.exe\\DefaultIcon", NULL, L"C:\\p17\\own.dll,1");
    check("icon-open", ask_path(0, ASSOCSTR_DEFAULTICON, L"p17icon", L"none", program) && ask_path(0, ASSOCSTR_DEFAULTICON, L"p17icon", L"other", program));
    // A kind of file has verbs, but only an icon that it names, and that after the class's
    // program (C48 probe9, "of .m11kind" with 400, "string 15 of .m11system").
    put(L"SystemFileAssociations\\.p17kind\\shell\\open\\command", NULL, command);
    check("kind", ask_path(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_COMMAND, L".p17kind", NULL, command)
        && none_w(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_DEFAULTICON, L".p17kind", NULL, NONE));
    put(L"SystemFileAssociations\\.p17bare\\DefaultIcon", NULL, L"C:\\p17\\kind.dll,2");
    check("kind-icon", ask_path(0, ASSOCSTR_DEFAULTICON, L".p17bare", NULL, program));
    // Nor has the program itself one ("flags 2, string 15 of regsvr32.exe").
    check("icon-program", none_w(ASSOCF_INIT_BYEXENAME, ASSOCSTR_DEFAULTICON, L"regsvr32.exe", NULL, NONE));
    // What takes a command, without one ("of .m11self by none", "of .m11none" with 400).
    check("protocol-none", none_w(0, ASSOCSTR_SUPPORTED_URI_PROTOCOLS, L".p17bare", L"none", NONE)
        && none_w(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_SUPPORTED_URI_PROTOCOLS, L".p17none", NULL, NONE)
        && none_w(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_DDETOPIC, L".p17none", NULL, NONE));
    // "flags 2, string 19 of m11look.exe".
    put(L"Applications\\p17press.exe\\shell\\open\\command", NULL, command);
    check("protocol-program", ask_w(ASSOCF_INIT_BYEXENAME, ASSOCSTR_SUPPORTED_URI_PROTOCOLS, L"p17press.exe", NULL, L"file:"));
    // "string 21 of m11icon.class", "string 11 of m11icon.class by none".
    check("bare-id", none_w(0, ASSOCSTR_APPID, L"p17bare", NULL, no_file) && none_w(0, ASSOCSTR_INFOTIP, L"p17bare", L"none", no_file)
        && none_w(0, ASSOCSTR_SHELLEXTENSION, L"p17bare", L"{none}", no_file)); // C48 probe9, "string 16 of m11proto by {none}"
    HKEY k = (HKEY)1;
    // "keys of m11none.exe", "keys of {A9B1C2D3-0117-".
    check("key-no-program", AssocQueryKeyW(ASSOCF_INIT_BYEXENAME, ASSOCKEY_CLASS, L"p17none.exe", NULL, &k) == HRESULT_FROM_WIN32(ERROR_NOT_FOUND) && !k);
    k = (HKEY)1;
    check("key-no-id", AssocQueryKeyW(0, ASSOCKEY_CLASS, L"{A9B1C2D3-0017-4A5B-8C6D-000000000002}", NULL, &k) == HRESULT_FROM_WIN32(ERROR_NOT_FOUND) && !k);
    k = (HKEY)1;
    check("key-no-class", AssocQueryKeyW(0, ASSOCKEY_CLASS, L"p17none", NULL, &k) == HRESULT_FROM_WIN32(ERROR_NOT_FOUND) && !k);
    // A program without its extension, in quotes or not ("by plain", "by quoted", "by quotedbare").
    put(L"p17bare\\shell\\short\\command", NULL, L"C:\\Windows\\System32\\regsvr32 %1");
    put(L"p17bare\\shell\\quoted\\command", NULL, L"\"C:\\Windows\\System32\\regsvr32\" %1");
    check("exe-short", ask_path(0, ASSOCSTR_EXECUTABLE, L"p17bare", L"short", program) && ask_path(0, ASSOCSTR_EXECUTABLE, L"p17bare", L"quoted", program));
    put(L"p17bare\\shell\\name\\command", NULL, L"\"regsvr32\" %1");
    n = 260;
    check("exe-name", !AssocQueryStringW(0, ASSOCSTR_EXECUTABLE, L"p17bare", L"name", w, &n) && !lstrcmpiW(w, program));
    // The A form leaves the buffer alone when it fails ("string 14 by there": [~]).
    n = 260;
    lstrcpyA(a, "~");
    check("none-a", AssocQueryStringA(0, ASSOCSTR_CONTENTTYPE, "p17bare", NULL, a, &n) == no_file && same_a(a, "~") && n == 260);
}

static void object(void) {
    IQueryAssociations *q = NULL;
    IEnumString *e = (void *)1;
    DWORD flags = 0, size = sizeof flags;
    check("create-class", FAILED(AssocCreate(IID_IStream, &IID_IQueryAssociations, (void **)&q)) && !q);
    check("create-iid", AssocCreate(CLSID_QueryAssociations, &IID_IStream, (void **)&q) == E_NOINTERFACE && !q);
    // Not IID_IUnknown: that pointer has none of the methods below, and run C46 ended there.
    check("create", !AssocCreate(CLSID_QueryAssociations, &IID_IQueryAssociations, (void **)&q) && q);
    // Before Init Windows faults (C43 probe2): m11_shlwapi_strict.c asks.
    check("init", !q->lpVtbl->Init(q, 0, L".p17apple", NULL, NULL));
    check("edit-flags", !q->lpVtbl->GetData(q, 0, ASSOCDATA_EDITFLAGS, NULL, &flags, &size) && flags == 0x20000 && size == 4);
    size = sizeof w;
    check("value", !q->lpVtbl->GetData(q, 0, ASSOCDATA_VALUE, L"InfoTip", w, &size) && same_w(w, L"prop:System.Size") && size == 34);
    check("value-none", FAILED(q->lpVtbl->GetData(q, 0, ASSOCDATA_VALUE, L"Nothing", w, &size)));
    // As much as there is room for, and the whole size (C45 probe6, "flags in 1").
    size = 1;
    w[0] = 0x7E7E;
    check("value-short", !q->lpVtbl->GetData(q, 0, ASSOCDATA_VALUE, L"InfoTip", w, &size) && size == 34 && w[0] == (0x7E00 | 'p'));
    // Of a key and a name the key counts, which has no name to give (C48 probe9, "an object of
    // the key and its name").
    n = 260;
    check("init-both", !q->lpVtbl->Init(q, 0, L"p17apple.fruit", key, NULL)
        && q->lpVtbl->GetString(q, 0, ASSOCSTR_PROGID, NULL, w, &n) == HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND));
    // "This method is not implemented" (Learn).
    check("enum", q->lpVtbl->GetEnum(q, 0, 0, NULL, &IID_IEnumString, (void **)&e) == E_NOTIMPL && !e);
    // The last Init counts, also of an extension that nothing is known of (C45 probe6, "a name
    // that is none"; C43 probe2, "string 20 of .m11none").
    check("init-again", !q->lpVtbl->Init(q, 0, L".p17pear", NULL, NULL));
    n = 260;
    check("init-last", !q->lpVtbl->GetString(q, 0, ASSOCSTR_PROGID, NULL, w, &n) && same_w(w, L"Unknown"));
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
    // An empty name is dangerous (C43 probe2, "dangerous:").
    check("danger-null", !AssocIsDangerous(NULL) && AssocIsDangerous(L"") && !AssocIsDangerous(L"exe"));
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
    lacking();
    object();
    danger();
    perceived();
    clear();
    printf("failures: %d\n", fails);
    return fails != 0;
}
