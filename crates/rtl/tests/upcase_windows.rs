//! `rtl::case::upcase` against Windows' `RtlUpcaseUnicodeChar`, every unit
//! that changes, from the native probe run of M9 Task 19
//! (docs/m9-evidence/task19-probe2-r1-windows/).

fn windows_table() -> std::collections::HashMap<u16, u16> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/m9-evidence/task19-probe2-r1-windows/m9_registry_probe2-stdout.txt"
    );
    let text = std::fs::read_to_string(path).expect("the evidence file");
    let mut map = std::collections::HashMap::new();
    for line in text.lines().filter(|l| l.starts_with("observe upcase ")) {
        for pair in line["observe upcase ".len()..].split_whitespace() {
            let (c, u) = pair.split_once(':').expect("c:u");
            let p = |s: &str| u16::from_str_radix(s.trim_start_matches("0x"), 16).expect("hex");
            map.insert(p(c), p(u));
        }
    }
    assert_eq!(map.len(), 973, "the probe's upcase-count");
    map
}

#[test]
fn upcase_matches_windows_for_every_unit() {
    let windows = windows_table();
    let mut diffs = Vec::new();
    for c in 0..=0xFFFFu16 {
        let want = windows.get(&c).copied().unwrap_or(c);
        let got = rtl::case::upcase(c);
        if got != want {
            diffs.push(format!("{c:04x}: ours {got:04x} windows {want:04x}"));
        }
    }
    assert!(diffs.is_empty(), "{} differences:\n{}", diffs.len(), diffs.join("\n"));
}
