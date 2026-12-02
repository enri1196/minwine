//! The m9_rtlmuipath case embeds RtlGetFileMUIPath probe run r1 (D671).
//!
//! `tests/guest-progs/m9_rtlmuipath.c` compares its child's lines with
//! r1's stdout, copied into its `R1` array by the sed line in its header
//! (the rule it applies to both sides is its own). This test keeps that
//! copy equal to the evidence.

/// Native run r1 of `m9_rtlmuipath_probe` (GitHub run 46966528350,
/// windows-2025, 10.0.26100, built from 2ed56d5; D671).
const R1: &str = include_str!(
    "../../../../docs/m9-evidence/task41-rtlmuipath-r1-windows/m9_rtlmuipath_probe/m9_rtlmuipath_probe-stdout.txt"
);

const CASE: &str = include_str!("../../../../tests/guest-progs/m9_rtlmuipath.c");

#[test]
fn the_rtlmuipath_case_embeds_r1() {
    let begin = "// BEGIN r1\nstatic const char *const R1[] = {\n";
    let start = CASE.find(begin).expect("BEGIN r1") + begin.len();
    let end = CASE[start..].find("};\n// END r1").expect("END r1") + start;
    let rows: Vec<&str> = CASE[start..end].lines().collect();
    let want: Vec<String> = R1
        .lines()
        .map(|l| format!("    \"{}\",", l.trim_end_matches('\r').replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    assert_eq!(rows.len(), want.len(), "row count");
    for (i, (a, b)) in rows.iter().zip(&want).enumerate() {
        assert_eq!(*a, b.as_str(), "r1 line {}", i + 1);
    }
}
