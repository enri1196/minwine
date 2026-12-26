// An object of the P14 programs' own (D1319): it is loaded from a file or a
// storage, has items of its own and parses display names; and its class
// object.
#ifndef M11_B_P14_THING_H
#define M11_B_P14_THING_H

DEFINE_GUID(class_thing, 0x7b1f0c55, 0x0014, 0x4a6e, 0x9c, 0x01, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab);

typedef struct Thing {
    IPersistFile file;
    IPersistStorage storage;
    IOleItemContainer items;
    LONG refs;
    WCHAR loaded[MAX_PATH], asked[64];
    DWORD mode;
    CLSID storage_class;
} Thing;

static int things;

static ULONG thing_add(Thing *t) { return InterlockedIncrement(&t->refs); }
static ULONG thing_release(Thing *t) {
    ULONG n = InterlockedDecrement(&t->refs);
    if (!n) {
        things--;
        CoTaskMemFree(t);
    }
    return n;
}
static HRESULT thing_query(Thing *t, REFIID iid, void **out) {
    if (IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IPersistFile) || IsEqualIID(iid, &IID_IPersist))
        *out = &t->file;
    else if (IsEqualIID(iid, &IID_IPersistStorage))
        *out = &t->storage;
    else if (IsEqualIID(iid, &IID_IOleItemContainer) || IsEqualIID(iid, &IID_IOleContainer) ||
             IsEqualIID(iid, &IID_IParseDisplayName))
        *out = &t->items;
    else {
        *out = NULL;
        return E_NOINTERFACE;
    }
    thing_add(t);
    return S_OK;
}

#define THING(p, m) CONTAINING_RECORD(p, Thing, m)
#define UNKNOWN(I, m)                                                                                                   \
    static HRESULT WINAPI m##_query(I *p, REFIID i, void **o) { return thing_query(THING(p, m), i, o); }                \
    static ULONG WINAPI m##_add(I *p) { return thing_add(THING(p, m)); }                                                \
    static ULONG WINAPI m##_release(I *p) { return thing_release(THING(p, m)); }
UNKNOWN(IPersistFile, file)
UNKNOWN(IPersistStorage, storage)
UNKNOWN(IOleItemContainer, items)

static HRESULT WINAPI file_class(IPersistFile *p, CLSID *c) {
    (void)p;
    *c = class_thing;
    return S_OK;
}
static HRESULT WINAPI file_dirty(IPersistFile *p) { return (void)p, S_FALSE; }
static HRESULT WINAPI file_load(IPersistFile *p, LPCOLESTR name, DWORD mode) {
    lstrcpynW(THING(p, file)->loaded, name, MAX_PATH);
    THING(p, file)->mode = mode;
    return S_OK;
}
static HRESULT WINAPI file_save(IPersistFile *p, LPCOLESTR n, BOOL r) { return (void)p, (void)n, (void)r, E_NOTIMPL; }
static HRESULT WINAPI file_saved(IPersistFile *p, LPCOLESTR n) { return (void)p, (void)n, S_OK; }
static HRESULT WINAPI file_current(IPersistFile *p, LPOLESTR *n) { return (void)p, *n = NULL, E_NOTIMPL; }
static const IPersistFileVtbl file_vt = {file_query, file_add,  file_release, file_class,  file_dirty,
                                         file_load,  file_save, file_saved,   file_current};

static HRESULT WINAPI storage_class_id(IPersistStorage *p, CLSID *c) { return (void)p, *c = class_thing, S_OK; }
static HRESULT WINAPI storage_dirty(IPersistStorage *p) { return (void)p, S_FALSE; }
static HRESULT WINAPI storage_init(IPersistStorage *p, IStorage *s) { return (void)p, (void)s, S_OK; }
static HRESULT WINAPI storage_load(IPersistStorage *p, IStorage *s) {
    return ReadClassStg(s, &THING(p, storage)->storage_class);
}
static HRESULT WINAPI storage_save(IPersistStorage *p, IStorage *s, BOOL same) { return (void)p, (void)s, (void)same, S_OK; }
static HRESULT WINAPI storage_saved(IPersistStorage *p, IStorage *s) { return (void)p, (void)s, S_OK; }
static HRESULT WINAPI storage_hands_off(IPersistStorage *p) { return (void)p, S_OK; }
static const IPersistStorageVtbl storage_vt = {storage_query, storage_add,  storage_release, storage_class_id, storage_dirty,
                                               storage_init,  storage_load, storage_save,    storage_saved,    storage_hands_off};

/// The whole rest is one item.
static HRESULT WINAPI items_parse(IOleItemContainer *p, IBindCtx *b, LPOLESTR name, ULONG *eaten, IMoniker **out) {
    (void)p, (void)b;
    if (name[0] != '!') return MK_E_SYNTAX;
    *eaten = (ULONG)wcslen(name);
    return CreateItemMoniker(L"!", name + 1, out);
}
static HRESULT WINAPI items_enum(IOleItemContainer *p, DWORD f, IEnumUnknown **e) {
    return (void)p, (void)f, *e = NULL, E_NOTIMPL;
}
static HRESULT WINAPI items_lock(IOleItemContainer *p, BOOL l) { return (void)p, (void)l, S_OK; }
static HRESULT WINAPI items_get(IOleItemContainer *p, LPOLESTR name, DWORD speed, IBindCtx *b, REFIID iid, void **out) {
    Thing *t = THING(p, items);
    (void)speed, (void)b;
    lstrcpynW(t->asked, name, 64);
    *out = NULL;
    return wcscmp(name, L"missing") ? thing_query(t, iid, out) : MK_E_NOOBJECT;
}
static HRESULT WINAPI items_storage(IOleItemContainer *p, LPOLESTR name, IBindCtx *b, REFIID iid, void **out) {
    return (void)p, (void)name, (void)b, (void)iid, *out = NULL, MK_E_NOSTORAGE;
}
static HRESULT WINAPI items_running(IOleItemContainer *p, LPOLESTR name) {
    return (void)p, wcscmp(name, L"missing") ? S_OK : MK_E_NOOBJECT;
}
static const IOleItemContainerVtbl items_vt = {items_query, items_add,  items_release, items_parse,   items_enum,
                                               items_lock,  items_get, items_storage, items_running};

/// A new one with one reference (that of `&t->file`).
static Thing *new_thing(void) {
    Thing *t = CoTaskMemAlloc(sizeof *t);
    memset(t, 0, sizeof *t);
    t->file.lpVtbl = (IPersistFileVtbl *)&file_vt;
    t->storage.lpVtbl = (IPersistStorageVtbl *)&storage_vt;
    t->items.lpVtbl = (IOleItemContainerVtbl *)&items_vt;
    t->refs = 1;
    things++;
    return t;
}

static UNUSED HRESULT WINAPI factory_query(IClassFactory *f, REFIID iid, void **out) {
    *out = IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IClassFactory) ? f : NULL;
    return *out ? S_OK : E_NOINTERFACE;
}
static UNUSED ULONG WINAPI factory_ref(IClassFactory *f) { return (void)f, 2; }
static UNUSED HRESULT WINAPI factory_create(IClassFactory *f, IUnknown *outer, REFIID iid, void **out) {
    (void)f;
    *out = NULL;
    if (outer) return CLASS_E_NOAGGREGATION;
    Thing *t = new_thing();
    HRESULT r = thing_query(t, iid, out);
    thing_release(t);
    return r;
}
static UNUSED HRESULT WINAPI factory_lock(IClassFactory *f, BOOL l) { return (void)f, (void)l, S_OK; }
static UNUSED IClassFactoryVtbl factory_vt = {factory_query, factory_ref, factory_ref, factory_create, factory_lock};
static UNUSED IClassFactory thing_factory = {&factory_vt};
#endif
