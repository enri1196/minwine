// M11, D1634: the program that m11_fusion.c starts: its library is in the global
// assembly cache alone.
// library: m11_fusion_library
// x86: m11_wow64_fusion_user
using System;

public static class User {
    public static int Main() {
        try {
            return Call();
        } catch (System.IO.FileNotFoundException) {
            return 7;
        }
    }

    static int Call() {
        string at = typeof(Shared).Assembly.Location;
        bool cached = at.IndexOf("\\assembly\\GAC", StringComparison.OrdinalIgnoreCase) >= 0;
        return cached ? Shared.Answer() : 8;
    }
}
