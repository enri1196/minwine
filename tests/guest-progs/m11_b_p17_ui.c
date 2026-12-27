// level: crt
// link: shlwapi user32 ole32 uuid
//
// M11, D1324: shlwapi's small functions of menus, COM objects and dates, by
// Learn's page of each. What Wine answers differently or lacks, the dialogs,
// and what minwine infers, is in m11_b_p17_ui_learn.c.
#define COBJMACROS
#define _WIN32_IE 0x0700
#include <initguid.h>
#include <objbase.h>
#include <olectl.h>
#include "m11_b_p17.h"

// ---------------------------------------- an object with two interfaces, and a
// connection point whose container it is

static LONG refs;
static IUnknown *sunk;
static DWORD unadvised;

typedef struct { const void *vt; int name; } Face;
static struct { Face first, second, point; } thing;

static HRESULT STDMETHODCALLTYPE query(Face *f, REFIID iid, void **out) {
    static const QITAB table[] = {
        { &IID_IPersist, 0 },
        { &IID_IConnectionPointContainer, offsetof(__typeof__(thing), second) },
        { NULL, 0 },
    };
    (void)f;
    return QISearch(&thing, table, iid, out);
}
static ULONG STDMETHODCALLTYPE add(Face *f) { (void)f; return ++refs; }
static ULONG STDMETHODCALLTYPE let(Face *f) { (void)f; return --refs; }
static HRESULT STDMETHODCALLTYPE none(Face *f, void *p) { (void)f; (void)p; return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE find(Face *f, REFIID iid, void **out) {
    (void)f;
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IPropertyNotifySink)) return CONNECT_E_NOCONNECTION;
    *out = &thing.point;
    refs++;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE advise(Face *f, IUnknown *sink, DWORD *cookie) {
    (void)f;
    sunk = sink;
    *cookie = 1717;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE unadvise(Face *f, DWORD cookie) { (void)f; unadvised = cookie; return S_OK; }

static const void *const persist_vt[] = { query, add, let, none };
static const void *const container_vt[] = { query, add, let, none, find };
static const void *const point_vt[] = { query, add, let, none, none, advise, unadvise, none };

static void objects(void) {
    void *p = NULL;
    DWORD cookie = 0;
    IConnectionPoint *cp = NULL;
    IUnknown *self = (IUnknown *)&thing;
    thing.first.vt = persist_vt;
    thing.second.vt = container_vt;
    thing.point.vt = point_vt;
    check("qi-first", query(&thing.first, &IID_IPersist, &p) == S_OK && p == &thing.first && refs == 1);
    check("qi-offset", query(&thing.first, &IID_IConnectionPointContainer, &p) == S_OK && p == &thing.second && refs == 2);
    check("qi-unknown", query(&thing.first, &IID_IUnknown, &p) == S_OK && p == &thing.first && refs == 3);
    check("qi-none", query(&thing.first, &IID_IStream, &p) == E_NOINTERFACE && !p && refs == 3);
    check("qi-null", QISearch(&thing, NULL, &IID_IStream, NULL) == E_POINTER);
    check("connect", ConnectToConnectionPoint(self, &IID_IPropertyNotifySink, TRUE, self, &cookie, NULL) == S_OK
        && cookie == 1717 && sunk == self && refs == 3);
    check("connect-out", ConnectToConnectionPoint(self, &IID_IPropertyNotifySink, TRUE, self, &cookie, &cp) == S_OK
        && cp == (void *)&thing.point && refs == 4);
    check("disconnect", ConnectToConnectionPoint(NULL, &IID_IPropertyNotifySink, FALSE, self, &cookie, NULL) == S_OK
        && unadvised == 1717);
    check("connect-none", FAILED(ConnectToConnectionPoint(self, &IID_IStream, TRUE, self, &cookie, &cp)) && !cp && refs == 4);
}

static void menus(void) {
    HMENU m = CreatePopupMenu();
    AppendMenuW(m, MF_STRING, 40, L"plant");
    AppendMenuW(m, MF_SEPARATOR, 0, NULL);
    AppendMenuW(m, MF_STRING, 41, L"water");
    check("menu", GetMenuPosFromID(m, 40) == 0 && GetMenuPosFromID(m, 41) == 2);
    check("menu-none", GetMenuPosFromID(m, 42) == -1);
    // An item that opens a menu, with an ID of its own.
    MENUITEMINFOW item = {.cbSize = sizeof item, .fMask = MIIM_ID | MIIM_SUBMENU | MIIM_STRING, .wID = 43};
    item.hSubMenu = CreatePopupMenu();
    item.dwTypeData = (WCHAR *)L"prune";
    InsertMenuItemW(m, 1, TRUE, &item);
    check("menu-popup", GetMenuPosFromID(m, 43) == 1 && GetMenuPosFromID(m, 41) == 3 && GetMenuPosFromID(m, (UINT)-1) == -1);
    DestroyMenu(m);
}

/// The W form's count is without the terminator, against Learn (run 52106714478).
static BOOL date(DWORD flags, const WCHAR *want) {
    SYSTEMTIME st = { 2024, 3, 5, 8, 21, 4, 7, 0 };
    FILETIME local, ft;
    WCHAR text[80] = L"";
    DWORD f = flags | FDTF_NOAUTOREADINGORDER;
    SystemTimeToFileTime(&st, &local);
    LocalFileTimeToFileTime(&local, &ft);
    int n = SHFormatDateTimeW(&ft, &f, text, ARRAYSIZE(text));
    return same_w(text, want) && n == lstrlenW(want);
}

static void dates(void) {
    check("date-default", date(FDTF_DEFAULT, L"3/8/2024 9:04 PM"));
    check("date-long", date(FDTF_LONGDATE | FDTF_LONGTIME, L"Friday, March 8, 2024, 9:04:07 PM"));
    check("date-long-short", date(FDTF_LONGDATE | FDTF_SHORTTIME, L"Friday, March 8, 2024, 9:04 PM"));
    check("date-short-long", date(FDTF_SHORTDATE | FDTF_LONGTIME, L"3/8/2024 9:04:07 PM"));
    check("date-alone", date(FDTF_SHORTDATE, L"3/8/2024") && date(FDTF_LONGDATE, L"Friday, March 8, 2024"));
    check("time-alone", date(FDTF_SHORTTIME, L"9:04 PM") && date(FDTF_LONGTIME, L"9:04:07 PM"));
    check("date-none", date(0, L""));
    check("date-far", date(FDTF_LONGDATE | FDTF_RELATIVE, L"Friday, March 8, 2024"));
}

int main(void) {
    objects();
    menus();
    dates();
    check("platform", WhichPlatform() == PLATFORM_INTEGRATED);
    check("memory", !SHIsLowMemoryMachine(ILMM_IE4));
    printf("failures: %d\n", fails);
    return fails != 0;
}
