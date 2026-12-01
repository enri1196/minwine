//! The m9_bcrypt_router case embeds router probe run r3 (D645 item 9).
//!
//! `tests/guest-progs/m9_bcrypt_router.c` compares its child's lines with
//! every line of r3's stdout, copied into its `R3` array by the sed line in
//! its header. This test keeps that copy equal to the evidence.

use std::format;
use std::string::String;
use std::vec::Vec;

/// Native run r3 of `m9_bcrypt_router_probe` (GitHub run 46753451967,
/// windows-2025, 10.0.26100, built from b762484; D645).
const R3: &str = include_str!(
    "../../../docs/m9-evidence/task39-bcrypt-router-r3-windows/m9_bcrypt_router_probe/m9_bcrypt_router_probe-stdout.txt"
);

const CASE: &str = include_str!("../../../tests/guest-progs/m9_bcrypt_router.c");

#[test]
fn the_router_case_embeds_r3() {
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
