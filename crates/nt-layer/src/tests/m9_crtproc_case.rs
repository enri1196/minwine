//! The m9_crtproc case embeds CRT process probe run r3 (D674 to D676).
//!
//! `tests/guest-progs/m9_crtproc.c` compares its child's lines with r3's
//! stdout, copied into its `R3` array by the sed line in its header (the
//! rules it applies to both sides are its own). This test keeps that copy
//! equal to the evidence.

/// Native run r3 of `m9_crtproc_probe` (GitHub run 47080069744,
/// windows-2025, 10.0.26100, built from bc9d0f6; D676).
const R3: &str =
    include_str!("../../../../docs/m9-evidence/task42-crtproc-r3-windows/m9_crtproc_probe/m9_crtproc_probe-stdout.txt");

const CASE: &str = include_str!("../../../../tests/guest-progs/m9_crtproc.c");

#[test]
fn the_crtproc_case_embeds_r3() {
    let begin = "// BEGIN r3\nstatic const char *const R3[] = {\n";
    let start = CASE.find(begin).expect("BEGIN r3") + begin.len();
    let end = CASE[start..].find("};\n// END r3").expect("END r3") + start;
    let rows: Vec<&str> = CASE[start..end].lines().collect();
    let want: Vec<String> = R3
        .lines()
        .map(|l| format!("    \"{}\",", l.trim_end_matches('\r').replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    assert_eq!(rows.len(), want.len(), "row count");
    for (i, (a, b)) in rows.iter().zip(&want).enumerate() {
        assert_eq!(*a, b.as_str(), "r3 line {}", i + 1);
    }
}
