// level: crt
// link: shlwapi advapi32 ole32 uuid user32
//
// M11, D1324: what shlwapi reads of file types and programs from the registry
// (AssocQueryString, AssocQueryStringByKey and AssocCreate), by Learn's page of each. What Wine answers differently or
// lacks, and what minwine infers, is in m11_b_p17_assoc_learn.c.
#define COBJMACROS
#define _WIN32_IE 0x0700
#include <initguid.h>
#include <objbase.h>
#include "m11_b_p17.h"
#define ROOT HKEY_LOCAL_MACHINE
#include "m11_b_p17_assoc.h"

static BOOL text_w(HRESULT r, const WCHAR *want) {
    return r == S_OK && same_w(w, want);
}

static void strings(void) {
    n = 260;
    check("command", text_w(AssocQueryStringW(0, ASSOCSTR_COMMAND, L".p17apple", L"slice", w, &n), L"C:\\p17\\knife.exe -s \"%1\""));
    n = 260;
    check("command-progid", text_w(AssocQueryStringW(0, ASSOCSTR_COMMAND, L"p17apple.fruit", L"slice", w, &n), L"C:\\p17\\knife.exe -s \"%1\""));
    n = 260;
    check("icon", text_w(AssocQueryStringW(0, ASSOCSTR_DEFAULTICON, L".p17apple", NULL, w, &n), L"C:\\p17\\fruit.dll,-3"));
    n = 260;
    check("content-type", text_w(AssocQueryStringW(0, ASSOCSTR_CONTENTTYPE, L".p17apple", NULL, w, &n), L"text/x-orchard"));
    n = 0;
    check("size", AssocQueryStringW(0, ASSOCSTR_CONTENTTYPE, L".p17apple", NULL, NULL, &n) == S_FALSE && n == 15);
    n = 5;
    check("short", AssocQueryStringW(ASSOCF_NOTRUNCATE, ASSOCSTR_CONTENTTYPE, L".p17apple", NULL, w, &n) == E_POINTER && n == 15);
    n = 260;
    check("by-key", text_w(AssocQueryStringByKeyW(0, ASSOCSTR_COMMAND, key, L"slice", w, &n), L"C:\\p17\\knife.exe -s \"%1\""));
    n = 260;
    check("no-verb", FAILED(AssocQueryStringW(0, ASSOCSTR_COMMAND, L".p17apple", L"peel", w, &n)));
    n = 260;
    // Else the "Unknown" class answers, with the program that asks for one (run
    // 52106714478).
    check("no-ext", FAILED(AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_COMMAND, L".p17pear", NULL, w, &n)));
}

static void object(void) {
    IQueryAssociations *q = NULL, *again = NULL;
    IUnknown *u = NULL;
    check("create", !AssocCreate(CLSID_QueryAssociations, &IID_IQueryAssociations, (void **)&q) && q);
    if (!q) return;
    check("query", !q->lpVtbl->QueryInterface(q, &IID_IUnknown, (void **)&u) && u && IUnknown_Release(u) == 1);
    check("query-none", q->lpVtbl->QueryInterface(q, &IID_IStream, (void **)&again) == E_NOINTERFACE);
    check("init", !q->lpVtbl->Init(q, 0, L".p17apple", NULL, NULL));
    n = 260;
    check("string", text_w(q->lpVtbl->GetString(q, 0, ASSOCSTR_COMMAND, L"slice", w, &n), L"C:\\p17\\knife.exe -s \"%1\""));
    check("init-key", !q->lpVtbl->Init(q, 0, NULL, key, NULL));
    n = 260;
    check("string-key", text_w(q->lpVtbl->GetString(q, 0, ASSOCSTR_COMMAND, L"slice", w, &n), L"C:\\p17\\knife.exe -s \"%1\""));
    check("release", q->lpVtbl->Release(q) == 0);
}

int main(void) {
    orchard();
    strings();
    object();
    clear();
    printf("failures: %d\n", fails);
    return fails != 0;
}
