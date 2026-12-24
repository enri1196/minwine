// level: kernel32-only
// abi: msvc
// output: dll
// link: vcruntime140_cxx
//
// M8b Task 14 (D165, D168): the DLL half of the cross-DLL C++ exception
// fixture (cxxeh_xdll.cpp). Built for the Microsoft C++ ABI like cxxeh.cpp,
// so its ThrowInfo graph and FuncInfo are relative to this image. It
// throws a LibError (a LibBase) that the program catches by base, runs a
// destructor in its own frame while the program's exception passes
// through it, and catches the program's exception by a type it declares
// itself (the TypeDescriptors are separate copies: matching is by name).

extern "C" const void *const msvc_type_info_vftable[2] = {0, 0};
#ifdef __i386__
#pragma comment(linker, "/alternatename:??_7type_info@@6B@=_msvc_type_info_vftable")
#pragma comment(linker, "/alternatename:__CxxThrowException@8=__CxxThrowException")
#else
#pragma comment(linker, "/alternatename:??_7type_info@@6B@=msvc_type_info_vftable")
#endif

struct LibBase {
    int code;
};

struct LibError : LibBase {
    int extra;
    explicit LibError(int c) : extra(99) {
        code = c;
    }
    LibError(const LibError &o) : LibBase(o), extra(o.extra) {}
    ~LibError();
};

struct Shared {
    int v;
};

static int destroyed;

LibError::~LibError() {
    destroyed++;
}

struct Guard {
    int *cleaned;
    ~Guard() {
        (*cleaned)++;
    }
};

extern "C" __declspec(dllexport) int lib_destroyed(void) {
    return destroyed;
}

extern "C" __declspec(dllexport) __declspec(noinline) void lib_throw(int code) {
    throw LibError(code);
}

/// Call `cb` with a destructor of this image's on the stack.
extern "C" __declspec(dllexport) __declspec(noinline) void lib_call_through(void (*cb)(void), int *cleaned) {
    Guard g{cleaned};
    cb();
}

/// The `v` of a Shared that `cb` throws, or -1.
extern "C" __declspec(dllexport) __declspec(noinline) int lib_catch(void (*cb)(void)) {
    try {
        cb();
    } catch (const Shared &s) {
        return s.v;
    }
    return -1;
}

extern "C" int __stdcall DllMain(void *, unsigned long, void *) {
    return 1;
}
