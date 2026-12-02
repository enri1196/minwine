//! The m9_mui case embeds MUI probe run r2 (D667 item 6, D668 item 3).
//!
//! `tests/guest-progs/m9_mui.c` compares its child's lines with r2's
//! stdout, copied into its `R2` array by the sed line in its header (the
//! rules it applies to both sides are its own). This test keeps that copy
//! equal to the evidence.

/// Native run r2 of `m9_mui_probe` (GitHub run 46923264251, windows-2025,
/// 10.0.26100, built from 89f94f1; D668).
const R2: &str =
    include_str!("../../../../docs/m9-evidence/task41-mui-r2-windows/m9_mui_probe/m9_mui_probe-stdout.txt");

const CASE: &str = include_str!("../../../../tests/guest-progs/m9_mui.c");

#[test]
fn the_mui_case_embeds_r2() {
    let begin = "// BEGIN r2\nstatic const char *const R2[] = {\n";
    let start = CASE.find(begin).expect("BEGIN r2") + begin.len();
    let end = CASE[start..].find("};\n// END r2").expect("END r2") + start;
    let rows: Vec<&str> = CASE[start..end].lines().collect();
    let want: Vec<String> = R2
        .lines()
        .map(|l| format!("    \"{}\",", l.trim_end_matches('\r').replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    assert_eq!(rows.len(), want.len(), "row count");
    for (i, (a, b)) in rows.iter().zip(&want).enumerate() {
        assert_eq!(*a, b.as_str(), "r2 line {}", i + 1);
    }
}
