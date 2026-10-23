use pe::Forwarder;

use super::*;

fn fwd(dll: &str, symbol: Symbol) -> ExportTarget {
    ExportTarget::Forward(Forwarder { dll: dll.into(), symbol })
}

fn name(s: &str) -> Symbol {
    Symbol::Name(s.into())
}

/// kernelbase: `Sleep` (ord 1) and `ExitProcess` (ord 2).
/// kernel32: `Sleep` forwards to `kernelbase.Sleep`; `ExitProcess` forwards
/// to the API set (importer kernel32 -> kernelbase); `GetTickCount` is its
/// own; `ByOrd` forwards to `kernelbase.#2`.
fn table() -> ModuleTable {
    let mut kb = Exports::new("kernelbase.dll", 1);
    kb.push(Some("Sleep"), ExportTarget::Rva(0x1000));
    kb.push(Some("ExitProcess"), ExportTarget::Rva(0x1010));
    let mut k32 = Exports::new("kernel32.dll", 1);
    k32.push(Some("Sleep"), fwd("kernelbase", name("Sleep")));
    k32.push(Some("ExitProcess"), fwd("api-ms-win-core-processthreads-l1-1-0", name("ExitProcess")));
    k32.push(Some("GetTickCount"), ExportTarget::Rva(0x2000));
    k32.push(Some("ByOrd"), fwd("KERNELBASE", Symbol::Ordinal(2)));
    let mut t = ModuleTable::new();
    t.insert(Module::mock("KernelBase.dll", 0x3FF8_0100_0000, kb)).unwrap();
    t.insert(Module::mock("kernel32", 0x3FF8_0200_0000, k32)).unwrap();
    t
}

#[test]
fn module_names_are_normalised() {
    assert_eq!(module_key("KERNEL32"), "kernel32.dll");
    assert_eq!(module_key("Foo.EXE"), "foo.exe");
    assert_eq!(forwarder_module("kernel.appcore"), "kernel.appcore.dll");
    assert_eq!(forwarder_module("NTDLL.DLL"), "ntdll.dll");
    let t = table();
    assert!(t.get("kernel32.dll").is_some());
    assert!(t.get("KERNEL32").is_some());
    assert_eq!(
        t.clone().insert(Module::mock("Kernel32.DLL", 0, Exports::default())).unwrap_err(),
        LoadError::DuplicateModule("kernel32.dll".into())
    );
}

#[test]
fn resolves_by_name_and_ordinal() {
    let t = table();
    assert_eq!(
        t.resolve("app.exe", "KERNEL32.dll", &name("GetTickCount")).unwrap(),
        ("kernel32.dll", 0x3FF8_0200_2000)
    );
    assert_eq!(t.resolve("app.exe", "kernelbase.dll", &Symbol::Ordinal(2)).unwrap().1, 0x3FF8_0100_1010);
    assert_eq!(
        t.resolve("app.exe", "kernel32.dll", &name("gettickcount")).unwrap_err(),
        LoadError::ExportNotFound { dll: "kernel32.dll".into(), symbol: name("gettickcount") }
    );
    assert_eq!(
        t.resolve("app.exe", "kernelbase.dll", &Symbol::Ordinal(3)).unwrap_err(),
        LoadError::ExportNotFound { dll: "kernelbase.dll".into(), symbol: Symbol::Ordinal(3) }
    );
    assert_eq!(
        t.resolve("app.exe", "user32.dll", &name("X")).unwrap_err(),
        LoadError::DllNotFound("user32.dll".into())
    );
}

#[test]
fn follows_named_and_ordinal_forwarders() {
    let t = table();
    assert_eq!(t.resolve("app.exe", "kernel32.dll", &name("Sleep")).unwrap(), ("kernelbase.dll", 0x3FF8_0100_1000));
    assert_eq!(t.resolve("app.exe", "kernel32.dll", &name("ByOrd")).unwrap(), ("kernelbase.dll", 0x3FF8_0100_1010));
    // A forwarder to a missing export reports the module where it failed.
    let mut t = table();
    let mut x = Exports::new("x.dll", 1);
    x.push(Some("Gone"), fwd("kernelbase", name("Nope")));
    t.insert(Module::mock("x.dll", 0x1000_0000, x)).unwrap();
    assert_eq!(
        t.resolve("app.exe", "x.dll", &name("Gone")).unwrap_err(),
        LoadError::ExportNotFound { dll: "kernelbase.dll".into(), symbol: name("Nope") }
    );
}

#[test]
fn api_sets_use_the_schema_and_importer_exceptions() {
    let t = table();
    let ps = "api-ms-win-core-processthreads-l1-1-0.dll";
    // An ordinary importer gets the default host, kernel32 ...
    assert_eq!(t.find_dll("app.exe", ps).unwrap().name, "kernel32.dll");
    // ... while kernel32 itself gets kernelbase.
    assert_eq!(t.find_dll("KERNEL32", ps).unwrap().name, "kernelbase.dll");
    // So the app's ExitProcess goes kernel32 -> (forwarder, importer
    // kernel32) API set -> kernelbase instead of looping on kernel32.
    assert_eq!(t.resolve("app.exe", ps, &name("ExitProcess")).unwrap(), ("kernelbase.dll", 0x3FF8_0100_1010));
    // Version suffixes don't matter; case doesn't either.
    assert_eq!(t.find_dll("app.exe", "API-MS-WIN-CORE-PROCESSTHREADS-L1-1-3.DLL").unwrap().name, "kernel32.dll");
    // A contract with no host fails; an unknown api-ms name is an ordinary
    // DLL name, and none is loaded.
    assert_eq!(
        t.find_dll("app.exe", "api-ms-win-coremessaging-host-l1-1-0.dll").unwrap_err(),
        LoadError::ApiSetNoHost("api-ms-win-coremessaging-host-l1-1-0.dll".into())
    );
    assert_eq!(
        t.find_dll("app.exe", "api-ms-win-nonexistent-l1-1-0.dll").unwrap_err(),
        LoadError::DllNotFound("api-ms-win-nonexistent-l1-1-0.dll".into())
    );
    // A host that isn't loaded.
    assert_eq!(
        t.find_dll("app.exe", "api-ms-win-core-com-l1-1-0.dll").unwrap_err(),
        LoadError::DllNotFound("combase.dll".into())
    );
}

#[test]
fn forwarder_cycles_fail() {
    let mut t = ModuleTable::new();
    let mut a = Exports::new("a.dll", 1);
    a.push(Some("Ping"), fwd("b", name("Pong")));
    let mut b = Exports::new("b.dll", 1);
    b.push(Some("Pong"), fwd("a", name("Ping")));
    t.insert(Module::mock("a.dll", 0x1000_0000, a)).unwrap();
    t.insert(Module::mock("b.dll", 0x2000_0000, b)).unwrap();
    assert_eq!(
        t.resolve("app.exe", "a.dll", &name("Ping")).unwrap_err(),
        LoadError::ForwarderTooDeep { dll: "a.dll".into(), symbol: name("Ping") }
    );
    // A self-forwarder chain just under the limit still resolves.
    let mut c = Exports::new("c.dll", 1);
    c.push(Some("F0"), ExportTarget::Rva(0x1234));
    for i in 1..=MAX_FORWARDER_DEPTH {
        c.push(Some(&format!("F{i}")), fwd("c", name(&format!("F{}", i - 1))));
    }
    t.insert(Module::mock("c.dll", 0x3000_0000, c)).unwrap();
    let top = format!("F{MAX_FORWARDER_DEPTH}");
    assert_eq!(t.resolve("app.exe", "c.dll", &name(&top)).unwrap().1, 0x3000_1234);
}

#[test]
fn init_order_puts_imports_first_and_breaks_cycles() {
    let deps = |m: &str| -> Vec<String> {
        match m {
            "exe" => vec!["a.dll".into(), "b.dll".into()],
            "a.dll" => vec!["k32.dll".into(), "b.dll".into()],
            "b.dll" => vec!["k32.dll".into(), "a.dll".into()],
            "k32.dll" => vec!["kb.dll".into()],
            _ => vec![],
        }
    };
    let none = |_: &str| false;
    assert_eq!(init_order("exe", deps, none), ["kb.dll", "k32.dll", "b.dll", "a.dll", "exe"]);
    let done = |m: &str| m == "k32.dll" || m == "kb.dll";
    assert_eq!(init_order("a.dll", deps, done), ["b.dll", "a.dll"]);
    assert!(init_order("k32.dll", deps, done).is_empty());
}
