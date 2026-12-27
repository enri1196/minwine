// What the programs on type libraries share (D1321): everything ITypeLib2 and
// ITypeInfo2 say of a library, as text. HREFTYPEs are printed as the names
// they lead to, and no address is.
#pragma once
#define COBJMACROS
#include <windows.h>
#include <oleauto.h>
#include <stdio.h>
#include <string.h>

static void print_guid(const GUID *g) {
    WCHAR w[40];
    StringFromGUID2(g, w, 40);
    printf("%ls", w);
}

static void print_value(const VARIANT *v) {
    VARIANT t;
    VariantInit(&t);
    printf("(%d)", V_VT(v));
    if (V_VT(v) == VT_BSTR) printf("\"%ls\"", V_BSTR(v) ? V_BSTR(v) : L"<null>");
    else if (V_VT(v) == VT_ERROR) printf("%lx", (unsigned long)V_ERROR(v));
    else if (SUCCEEDED(VariantChangeTypeEx(&t, (VARIANT *)v, 0x409, VARIANT_NOUSEROVERRIDE, VT_BSTR))) printf("%ls", V_BSTR(&t));
    VariantClear(&t);
}

static void print_text(const char *what, BSTR s) {
    if (s) printf(" %s \"%ls\"", what, s);
    SysFreeString(s);
}

// A help file without its folder, which is the library's on Windows (run
// 52106714478): the oracle gives none.
static void print_file(BSTR s) {
    const WCHAR *last = s ? wcsrchr(s, L'\\') : NULL;
    if (s) printf(" file \"%ls\"", last ? last + 1 : s);
    SysFreeString(s);
}

static void print_type(ITypeInfo *t, const TYPEDESC *d) {
    switch (d->vt) {
    case VT_PTR:
        printf("*");
        print_type(t, d->lptdesc);
        break;
    case VT_SAFEARRAY:
        printf("array of ");
        print_type(t, d->lptdesc);
        break;
    case VT_CARRAY:
        for (int i = 0; i < d->lpadesc->cDims; i++) printf("[%lu from %ld]", (unsigned long)d->lpadesc->rgbounds[i].cElements, (long)d->lpadesc->rgbounds[i].lLbound);
        print_type(t, &d->lpadesc->tdescElem);
        break;
    case VT_USERDEFINED: {
        ITypeInfo *r = NULL;
        BSTR name = NULL;
        HRESULT hr = ITypeInfo_GetRefTypeInfo(t, d->hreftype, &r);
        if (hr) {
            printf("<%lx>", (unsigned long)hr);
            break;
        }
        ITypeInfo_GetDocumentation(r, MEMBERID_NIL, &name, NULL, NULL, NULL);
        printf("<%ls>", name);
        SysFreeString(name);
        ITypeInfo_Release(r);
        break;
    }
    default:
        printf("%d", d->vt);
    }
}

static void print_custom(HRESULT hr, CUSTDATA *c) {
    if (hr) printf(" custom %lx", (unsigned long)hr);
    for (DWORD i = 0; !hr && i < c->cCustData; i++) {
        printf(" custom ");
        print_guid(&c->prgCustData[i].guid);
        print_value(&c->prgCustData[i].varValue);
    }
    if (!hr) ClearCustData(c);
}

static void print_doc(ITypeInfo2 *t, MEMBERID id) {
    BSTR name = NULL, doc = NULL, file = NULL;
    DWORD context = 0;
    HRESULT hr = ITypeInfo2_GetDocumentation(t, id, &name, &doc, &context, &file);
    if (hr) printf(" doc %lx", (unsigned long)hr);
    print_text("name", name);
    print_text("doc", doc);
    print_file(file);
    if (context) printf(" context %lx", (unsigned long)context);
}

static void print_names(ITypeInfo2 *t, MEMBERID id) {
    BSTR names[20] = {0};
    UINT n = 0;
    HRESULT hr = ITypeInfo2_GetNames(t, id, names, 20, &n);
    printf(" names %lx:", (unsigned long)hr);
    for (UINT i = 0; i < n; i++) {
        printf(" %ls", names[i] ? names[i] : L"<null>");
        SysFreeString(names[i]);
    }
}

// `shown` is the function's number without the restricted ones, which are
// those of IUnknown and IDispatch.
static void print_func(ITypeInfo2 *t, UINT i, int *shown) {
    FUNCDESC *f = NULL;
    HRESULT hr = ITypeInfo2_GetFuncDesc(t, i, &f);
    if (hr) {
        printf("  func %u: %lx\n", i, (unsigned long)hr);
        return;
    }
    if (f->wFuncFlags & FUNCFLAG_FRESTRICTED) {
        ITypeInfo2_ReleaseFuncDesc(t, f);
        return;
    }
    // The method with a parameter for the locale, whose number is 7 in both
    // libraries, as an IDispatch has it: Windows counts and names that parameter,
    // and the oracle does not. m11_b_p15_typelib_own checks it.
    if (f->funckind == FUNC_DISPATCH && f->memid == 7) {
        printf("  func %d: with a locale\n", (*shown)++);
        ITypeInfo2_ReleaseFuncDesc(t, f);
        return;
    }
    printf("  func %d: id %lx kind %d invoke %d call %d params %d optional %d flags %x", (*shown)++, (unsigned long)f->memid, f->funckind,
           f->invkind, f->callconv, f->cParams, f->cParamsOpt, f->wFuncFlags);
    // Only a function that is called there has a place in the vtable.
    if (f->funckind == FUNC_PUREVIRTUAL) printf(" slot %d", (int)(f->oVft / (SHORT)sizeof(void *)));
    printf(" returns ");
    print_type((ITypeInfo *)t, &f->elemdescFunc.tdesc);
    print_names(t, f->memid);
    printf("\n   ");
    print_doc(t, f->memid);
    CUSTDATA c = {0, NULL};
    print_custom(ITypeInfo2_GetAllFuncCustData(t, i, &c), &c);
    printf("\n");
    for (int k = 0; k < f->cParams; k++) {
        const ELEMDESC *e = &f->lprgelemdescParam[k];
        printf("    param %d: flags %x type ", k, e->paramdesc.wParamFlags);
        print_type((ITypeInfo *)t, &e->tdesc);
        if (e->paramdesc.wParamFlags & PARAMFLAG_FHASDEFAULT) {
            printf(" default ");
            print_value(&e->paramdesc.pparamdescex->varDefaultValue);
        }
        memset(&c, 0, sizeof c);
        print_custom(ITypeInfo2_GetAllParamCustData(t, i, k, &c), &c);
        printf("\n");
    }
    ITypeInfo2_ReleaseFuncDesc(t, f);
}

static void print_var(ITypeInfo2 *t, UINT i) {
    VARDESC *v = NULL;
    HRESULT hr = ITypeInfo2_GetVarDesc(t, i, &v);
    if (hr) {
        printf("  var %u: %lx\n", i, (unsigned long)hr);
        return;
    }
    printf("  var %u: id %lx kind %d flags %x type ", i, (unsigned long)v->memid, v->varkind, v->wVarFlags);
    print_type((ITypeInfo *)t, &v->elemdescVar.tdesc);
    if (v->varkind == VAR_CONST) {
        printf(" value ");
        print_value(v->lpvarValue);
    } else if (v->varkind == VAR_PERINSTANCE) printf(" at %lu", (unsigned long)v->oInst);
    print_names(t, v->memid);
    print_doc(t, v->memid);
    CUSTDATA c = {0, NULL};
    print_custom(ITypeInfo2_GetAllVarCustData(t, i, &c), &c);
    printf("\n");
    ITypeInfo2_ReleaseVarDesc(t, v);
}

static void dump_info(ITypeInfo *info, int partner) {
    ITypeInfo2 *t = NULL;
    TYPEATTR *a = NULL;
    ITypeInfo_QueryInterface(info, &IID_ITypeInfo2, (void **)&t);
    HRESULT hr = ITypeInfo2_GetTypeAttr(t, &a);
    if (hr) {
        printf(" attributes %lx\n", (unsigned long)hr);
        ITypeInfo2_Release(t);
        return;
    }
    printf(" type kind %d flags %x version %d.%d size %lu align %d vars %d bases %d slots %d ", a->typekind, a->wTypeFlags, a->wMajorVerNum,
           a->wMinorVerNum, (unsigned long)a->cbSizeInstance, a->cbAlignment, a->cVars, a->cImplTypes, (int)(a->cbSizeVft / sizeof(void *)));
    print_guid(&a->guid);
    print_doc(t, MEMBERID_NIL);
    CUSTDATA c = {0, NULL};
    print_custom(ITypeInfo2_GetAllCustData(t, &c), &c);
    printf("\n");
    if (a->typekind == TKIND_ALIAS) {
        printf("  alias of ");
        print_type((ITypeInfo *)t, &a->tdescAlias);
        printf("\n");
    }
    for (UINT i = 0; i < a->cImplTypes; i++) {
        HREFTYPE h = 0;
        ITypeInfo *r = NULL;
        INT flags = -1;
        BSTR name = NULL;
        hr = ITypeInfo2_GetRefTypeOfImplType(t, i, &h);
        HRESULT hf = ITypeInfo2_GetImplTypeFlags(t, i, &flags);
        printf("  base %u: %lx flags %lx %d", i, (unsigned long)hr, (unsigned long)hf, flags);
        if (!hr) hr = ITypeInfo2_GetRefTypeInfo(t, h, &r);
        if (!hr) {
            TYPEATTR *b = NULL;
            ITypeInfo_GetDocumentation(r, MEMBERID_NIL, &name, NULL, NULL, NULL);
            ITypeInfo_GetTypeAttr(r, &b);
            printf(" %ls kind %d", name, b ? (int)b->typekind : -1);
            if (b) ITypeInfo_ReleaseTypeAttr(r, b);
            ITypeInfo_Release(r);
            SysFreeString(name);
        } else printf(" %lx", (unsigned long)hr);
        memset(&c, 0, sizeof c);
        // That others have none is an error on Windows, and none for the oracle.
        if (a->typekind == TKIND_COCLASS) print_custom(ITypeInfo2_GetAllImplTypeCustData(t, i, &c), &c);
        printf("\n");
    }
    int shown = 0;
    // Which functions a dispinterface counts that is not dual, the program on
    // it checks: the oracle has another answer than [MS-OAUT] 2.2.44.
    int counted = a->typekind != TKIND_DISPATCH || a->wTypeFlags & TYPEFLAG_FDUAL;
    for (UINT i = 0; counted && i < a->cFuncs; i++) print_func(t, i, &shown);
    for (UINT i = 0; i < a->cVars; i++) print_var(t, i);
    if ((a->wTypeFlags & TYPEFLAG_FDUAL) && !partner) {
        HREFTYPE h = 0;
        ITypeInfo *r = NULL;
        hr = ITypeInfo2_GetRefTypeOfImplType(t, (UINT)-1, &h);
        if (!hr) hr = ITypeInfo2_GetRefTypeInfo(t, h, &r);
        printf("  partner %lx\n", (unsigned long)hr);
        if (!hr) {
            dump_info(r, 1);
            ITypeInfo_Release(r);
        }
    }
    ITypeInfo2_ReleaseTypeAttr(t, a);
    ITypeInfo2_Release(t);
}

static void dump_lib(ITypeLib *lib) {
    ITypeLib2 *t = NULL;
    TLIBATTR *a = NULL;
    ITypeLib_QueryInterface(lib, &IID_ITypeLib2, (void **)&t);
    UINT n = ITypeLib2_GetTypeInfoCount(t);
    HRESULT hr = ITypeLib2_GetLibAttr(t, &a);
    printf("library %lx types %u version %d.%d lcid %lx flags %x system %d ", (unsigned long)hr, n, a->wMajorVerNum, a->wMinorVerNum,
           (unsigned long)a->lcid, a->wLibFlags, a->syskind);
    print_guid(&a->guid);
    ITypeLib2_ReleaseTLibAttr(t, a);
    BSTR name = NULL, doc = NULL, file = NULL;
    ITypeLib2_GetDocumentation(t, -1, &name, &doc, NULL, &file);
    print_text("name", name);
    print_text("doc", doc);
    print_file(file);
    CUSTDATA c = {0, NULL};
    hr = ITypeLib2_GetAllCustData(t, &c);
    print_custom(hr, &c);
    printf("\n");
    for (UINT i = 0; i < n; i++) {
        ITypeInfo *info = NULL;
        hr = ITypeLib2_GetTypeInfo(t, i, &info);
        printf("%u:", i);
        if (hr) printf(" %lx\n", (unsigned long)hr);
        else {
            dump_info(info, 0);
            ITypeInfo_Release(info);
        }
    }
    ITypeLib2_Release(t);
}
