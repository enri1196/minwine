//! The m9_bcrypt_router case embeds router probe run r4 (D645 item 9,
//! D647 item 7).
//!
//! `tests/guest-progs/m9_bcrypt_router.c` compares its child's lines with
//! every line of r4's stdout, copied into its `R4` array by the sed line in
//! its header. This test keeps that copy equal to the evidence.

use std::format;
use std::string::String;
use std::vec::Vec;

/// Native run r4 of `m9_bcrypt_router_probe` (GitHub run 46761946949,
/// windows-2025, 10.0.26100, built from 413b8dc; D647).
const R4: &str = include_str!(
    "../../../docs/m9-evidence/task39-bcrypt-router-r4-windows/m9_bcrypt_router_probe/m9_bcrypt_router_probe-stdout.txt"
);

const CASE: &str = include_str!("../../../tests/guest-progs/m9_bcrypt_router.c");

#[test]
fn the_router_case_embeds_r4() {
    let begin = "// BEGIN r4\nstatic const char *const R4[] = {\n";
    let start = CASE.find(begin).expect("BEGIN r4") + begin.len();
    let end = CASE[start..].find("};\n// END r4").expect("END r4") + start;
    let rows: Vec<&str> = CASE[start..end].lines().collect();
    let want: Vec<String> = R4
        .lines()
        .map(|l| format!("    \"{}\",", l.trim_end_matches('\r').replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    assert_eq!(rows.len(), want.len(), "row count");
    for (i, (a, b)) in rows.iter().zip(&want).enumerate() {
        assert_eq!(*a, b.as_str(), "r4 line {}", i + 1);
    }
}
