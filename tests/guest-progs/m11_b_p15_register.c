// level: crt
// link: oleaut32 ole32 uuid advapi32
//
// M11, P15 (D1321): type libraries in the registry: what RegisterTypeLib
// writes, how a version is looked for, and that nothing is left at the end.
#define COBJMACROS
#include <windows.h>
#include <oleauto.h>
#include <olectl.h>
#include <stdio.h>
#include <string.h>
#include "m11_b_p15_sampler.h"

static const GUID SAMPLER_ID = {0x03020160, 0x0504, 0x0706, {8, 9, 10, 11, 12, 13, 14, 15}};
static const GUID CALC = {0x03020177, 0x0504, 0x0706, {8, 9, 10, 11, 12, 13, 14, 15}};
static WCHAR path[MAX_PATH];

// Print the text of a key without the folder that a file is in.
static void value(const WCHAR *key, const WCHAR *name) {
    WCHAR v[MAX_PATH];
    DWORD n = sizeof v;
    HKEY k;
    printf("%ls %ls: ", key, name ? name : L"");
    if (RegOpenKeyExW(HKEY_CLASSES_ROOT, key, 0, KEY_READ, &k)) {
        printf("no key\n");
        return;
    }
    if (RegQueryValueExW(k, name, NULL, NULL, (BYTE *)v, &n)) printf("no value\n");
    else {
        WCHAR *last = wcsrchr(v, L'\\');
        printf("\"%ls\"\n", last ? last + 1 : v);
    }
    RegCloseKey(k);
}

static void keys(void) {
#define LIBRARY L"TypeLib\\{03020160-0504-0706-0809-0A0B0C0D0E0F}"
#define FACE L"Interface\\{03020175-0504-0706-0809-0A0B0C0D0E0F}"
#define DUAL L"Interface\\{03020177-0504-0706-0809-0A0B0C0D0E0F}"
    value(LIBRARY L"\\1.12", NULL);
#ifdef _WIN64
    value(LIBRARY L"\\1.12\\409\\win64", NULL);
#else
    value(LIBRARY L"\\1.12\\409\\win32", NULL);
#endif
    value(FACE, NULL);
    value(FACE L"\\ProxyStubClsid32", NULL);
    value(FACE L"\\TypeLib", NULL);
    value(FACE L"\\TypeLib", L"Version");
    value(DUAL, NULL);
    value(DUAL L"\\ProxyStubClsid32", NULL);
    // Neither a class nor an interface without automation's proxy has one.
    value(L"Interface\\{0302017B-0504-0706-0809-0A0B0C0D0E0F}", NULL);
    value(L"Interface\\{03020176-0504-0706-0809-0A0B0C0D0E0F}", NULL);
}

static void look(WORD major, WORD minor, LCID lcid) {
    BSTR p = NULL;
    ITypeLib *l = NULL;
    HRESULT hr = QueryPathOfRegTypeLib(&SAMPLER_ID, major, minor, lcid, &p);
    printf("%d.%d in %lx: path %lx %d", major, minor, (unsigned long)lcid, (unsigned long)hr, p && !_wcsicmp(p, path));
    SysFreeString(p);
    hr = LoadRegTypeLib(&SAMPLER_ID, major, minor, lcid, &l);
    printf(", load %lx", (unsigned long)hr);
    if (l) {
        ITypeInfo *t = NULL;
        printf(", type %lx", (unsigned long)ITypeLib_GetTypeInfoOfGuid(l, &CALC, &t));
        if (t) ITypeInfo_Release(t);
        ITypeLib_Release(l);
    }
    printf("\n");
}

static void versions(void) {
    look(1, 18, 0x409);
    look(1, 0, 0x409);
    look(1, 19, 0x409);
    look(2, 0, 0x409);
    look(0, 18, 0x409);
}

int main(void) {
    static const GUID STDOLE = {0x00020430, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
    ITypeLib *lib = NULL, *std = NULL;
    DWORD n;
    const SYSKIND system = sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32;
    CoInitialize(NULL);
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11_b_p15_register.tlb");
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, SAMPLER, sizeof SAMPLER, &n, NULL);
    CloseHandle(file);
    printf("## nothing is there\n");
    versions();

    printf("## a path does not register\n");
    printf("load: %lx\n", (unsigned long)LoadTypeLibEx(path, REGKIND_DEFAULT, &lib));
    look(1, 18, 0x409);
    ITypeLib_Release(lib);
    printf("## REGKIND_REGISTER\n");
    printf("load: %lx\n", (unsigned long)LoadTypeLibEx(path, REGKIND_REGISTER, &lib));
    keys();
    printf("unregister: %lx\n", (unsigned long)UnRegisterTypeLib(&SAMPLER_ID, 1, 18, 0x409, system));
    keys();
    versions();

    printf("## RegisterTypeLib\n");
    printf("register: %lx\n", (unsigned long)RegisterTypeLib(lib, path, (LPOLESTR)L"C:\\help"));
    value(LIBRARY L"\\1.12\\HELPDIR", NULL);
    versions();
    printf("unregister: %lx\n", (unsigned long)UnRegisterTypeLib(&SAMPLER_ID, 1, 18, 0x409, system));
    value(LIBRARY, NULL);

    ITypeLib_Release(lib);

    printf("## wrong\n");
#define SHOW(call) printf(#call ": %lx\n", (unsigned long)call)
    lib = NULL;
    SHOW(LoadTypeLib(NULL, &lib));
    SHOW(LoadTypeLib(path, NULL));
    SHOW(LoadTypeLib(L"C:\\not\\there.tlb", &lib));
    SHOW(RegisterTypeLib(NULL, path, NULL));

    printf("## the standard library\n");
    printf("load: %lx\n", (unsigned long)LoadRegTypeLib(&STDOLE, 2, 0, 0, &std));
    if (std) {
        static const IID *const all[] = {&IID_IUnknown, &IID_IDispatch, &IID_IFontDisp, &IID_IPictureDisp};
        for (int i = 0; i < 4; i++) {
            ITypeInfo *t = NULL;
            BSTR name = NULL;
            TYPEATTR *a = NULL;
            HRESULT hr = ITypeLib_GetTypeInfoOfGuid(std, all[i], &t);
            if (hr) {
                printf("type %d: %lx\n", i, (unsigned long)hr);
                continue;
            }
            ITypeInfo_GetDocumentation(t, MEMBERID_NIL, &name, NULL, NULL, NULL);
            ITypeInfo_GetTypeAttr(t, &a);
            printf("type %d: %ls kind %d\n", i, name, a->typekind);
            ITypeInfo_ReleaseTypeAttr(t, a);
            SysFreeString(name);
            ITypeInfo_Release(t);
        }
        ITypeLib_Release(std);
    }
    DeleteFileW(path);
    CoUninitialize();
    return 0;
}
