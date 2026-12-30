// The library that m11_fusion.c installs in the global assembly cache (D1634).
// Its key is made for this test, and signs nothing else.
// output: dll
// sdk: 2.0
// keyfile: m11_fusion_library.snk
using System.Reflection;

[assembly: AssemblyVersion("1.2.3.4")]

public static class Shared {
    public static int Answer() { return 42; }
}
