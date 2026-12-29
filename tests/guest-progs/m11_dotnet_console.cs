// A .NET Framework console program (M11, D1621): how it is started, what it
// is given, and how it ends. It is built twice from this file, as AnyCPU and
// for x86.
// x86: m11_wow64_dotnet_console
// reference: System.Configuration
// library: m11_dotnet_library
//
//   m11_dotnet_console.exe one "two  three"
//                                      the checks; the exit code is 42 when
//                                      all of them hold
//   m11_dotnet_console.exe unhandled   ends by an exception nothing catches
//   m11_dotnet_console.exe exit        ends by Environment.Exit, from a thread
//   m11_dotnet_console.exe threads     Main returns before its thread ends
using System;
using System.Configuration;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

static class Program {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern uint GetFileAttributesW(string name);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr GetModuleHandleW(string name);

    static int failed;

    static void Check(string name, object got, object want) {
        bool same = Equals(got, want);
        if (!same) failed++;
        Console.WriteLine((same ? "ok " : "FAIL ") + name + "=" + got + (same ? "" : " and not " + want));
    }

    static void Finalized() { Console.WriteLine("process-exit"); }

    static int Main(string[] args) {
        if (args.Length == 1 && args[0] == "unhandled")
            throw new InvalidOperationException("nobody catches this");
        if (args.Length == 1 && args[0] == "exit") {
            new Thread(() => Environment.Exit(7)).Start();
            Thread.Sleep(Timeout.Infinite);
        }
        if (args.Length == 1 && args[0] == "threads") {
            new Thread(() => { Thread.Sleep(200); Console.WriteLine("the thread ends last"); }).Start();
            return 5;
        }
        AppDomain.CurrentDomain.ProcessExit += (s, e) => Finalized();
        string exe = Assembly.GetEntryAssembly().Location;
        bool x86 = Path.GetFileName(exe).Contains("wow64");
        Check("bits", IntPtr.Size * 8, x86 ? 32 : 64);
        Check("runtime", Environment.Version.Major, 4);
        Check("arguments", string.Join("|", args), "one|two  three");
        Check("friendly-name", AppDomain.CurrentDomain.FriendlyName, Path.GetFileName(exe));
        Check("command-line-arguments", Environment.GetCommandLineArgs().Length, 3);
        Check("base-directory-is-the-programs",
              string.Equals(AppDomain.CurrentDomain.BaseDirectory.TrimEnd('\\'), Path.GetDirectoryName(exe),
                            StringComparison.OrdinalIgnoreCase), true);
        Check("setting", ConfigurationManager.AppSettings["greeting"], "hello from the configuration file");
        Check("library", Library.Twice("ab") + " " + typeof(Library).Assembly.GetName().Version, "abab 1.2.3.4");

        string file = Path.Combine(Path.GetTempPath(), "m11_dotnet_console.txt");
        File.WriteAllText(file, "first\nsecond \u00e8\n", Encoding.UTF8);
        Check("file-lines", string.Join("|", File.ReadAllLines(file)), "first|second \u00e8");
        File.Delete(file);
        Check("file-exists", File.Exists(file), false);

        string caught = "";
        try { throw new InvalidOperationException("boom"); }
        catch (InvalidOperationException e) { caught += e.Message; }
        finally { caught += " finally"; }
        Check("thrown", caught, "boom finally");
        caught = "";
        try { string none = args.Length > 1000 ? "" : null; caught += none.Length; }
        catch (NullReferenceException) { caught += "caught"; }
        Check("null-reference", caught, "caught");
        caught = "";
        try { int zero = args.Length / 1000; caught += 1 / zero; }
        catch (DivideByZeroException) { caught += "caught"; }
        Check("division-by-zero", caught, "caught");

        int sum = 0;
        var threads = new Thread[4];
        for (int i = 0; i < threads.Length; i++) {
            int n = i + 1;
            threads[i] = new Thread(() => { for (int k = 0; k < 1000; k++) Interlocked.Add(ref sum, n); });
            threads[i].Start();
        }
        foreach (Thread t in threads) t.Join();
        Check("threads-sum", sum, 10000);
        using (var done = new ManualResetEvent(false)) {
            ThreadPool.QueueUserWorkItem(_ => done.Set());
            Check("thread-pool", done.WaitOne(10000), true);
        }

        Check("missing-file-attributes", GetFileAttributesW("C:\\no such file"), 0xFFFFFFFFu);
        Check("missing-file-error", Marshal.GetLastWin32Error(), 2);
        Check("module-is-the-program", GetModuleHandleW(null) != IntPtr.Zero, true);
        return failed == 0 ? 42 : 1;
    }
}
