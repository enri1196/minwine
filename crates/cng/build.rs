//! Builds the cng crate's tables from `docs/m9-cng-matrix.tsv` (D574 item 3,
//! D576 item 1, D589 item 1): the algorithms, the provider name, the property
//! values of a plain and of an HMAC open (with the size a short buffer
//! reports), and the properties each algorithm refuses (with what the
//! refusal leaves in `*pcbResult`). The
//! output goes to `OUT_DIR/tables.rs`; nothing generated is checked in. A
//! record this script cannot read stops the build: the matrix is generated
//! (`docs/m9-cng-matrix.awk`) and never edited by hand, so a malformed line
//! means the generator or the file changed.

use std::fmt::Write as _;
use std::path::PathBuf;

/// Properties whose value is a string ("<s> nul=<n>").
const STRINGS: [&str; 4] = ["AlgorithmName", "ChainingMode", "ECCCurveName", "ParameterSetName"];

fn fail(line: usize, what: &str) -> ! {
    panic!("docs/m9-cng-matrix.tsv line {line}: {what}");
}

fn num(line: usize, s: &str) -> u64 {
    let r = match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16),
        None => s.parse(),
    };
    r.unwrap_or_else(|_| fail(line, &format!("`{s}` is not a number")))
}

fn rust_str(s: &str) -> String {
    format!("{s:?}")
}

/// The Rust expression of a `prop` record's value.
fn value(line: usize, prop: &str, size: u64, v: &str) -> String {
    if STRINGS.contains(&prop) {
        let (s, nul) = v.rsplit_once(" nul=").unwrap_or_else(|| fail(line, "a string without nul="));
        if num(line, nul) as usize != s.encode_utf16().count() || (s.encode_utf16().count() as u64 + 1) * 2 > size {
            fail(line, "a string's nul= or size does not fit");
        }
        return format!("Value::Str({})", rust_str(s));
    }
    let list = |v: &str| v.split(',').map(|x| num(line, x)).collect::<Vec<_>>();
    match prop {
        "ProviderHandle" => {
            if v != "same-as-handle" {
                fail(line, "ProviderHandle is not same-as-handle");
            }
            "Value::Handle".into()
        }
        "KeyLengths" | "AuthTagLength" => {
            let l = list(v);
            if l.len() != 3 {
                fail(line, "a triple without three numbers");
            }
            format!("Value::Triple([{}, {}, {}])", l[0], l[1], l[2])
        }
        "MultiObjectLength" => {
            let l = list(v);
            if l.len() != 2 {
                fail(line, "a pair without two numbers");
            }
            format!("Value::Pair([{}, {}])", l[0], l[1])
        }
        "BlockSizeList" => {
            let l: Vec<String> = list(v).iter().map(u64::to_string).collect();
            format!("Value::Dwords(&[{}])", l.join(", "))
        }
        "ECCCurveNameList" => {
            let mut it = v.split(' ');
            let count = it.next().and_then(|c| c.strip_prefix("count:")).map(|c| num(line, c));
            if it.next() != Some("arr-off:16") {
                fail(line, "a curve list whose array is not at 16");
            }
            let names: Vec<String> = it
                .map(|n| rust_str(n.rsplit_once('@').unwrap_or_else(|| fail(line, "a curve without @offset")).0))
                .collect();
            if count != Some(names.len() as u64) {
                fail(line, "a curve list's count differs from its names");
            }
            format!("Value::Curves(&[{}])", names.join(", "))
        }
        "HashOIDList" => {
            let mut it = v.split(' ');
            let count = it.next().and_then(|c| c.strip_prefix("count:")).map(|c| num(line, c));
            if it.next() != Some("arr-off:16") {
                fail(line, "an OID list whose array is not at 16");
            }
            let mut oids = Vec::new();
            let mut outside = 0u64;
            for o in it {
                if o == "outside" {
                    outside += 1;
                    continue;
                }
                let hex = o.rsplit_once('@').unwrap_or_else(|| fail(line, "an OID without @offset")).0;
                let bytes: Vec<String> = (0..hex.len() / 2).map(|i| format!("0x{}", &hex[2 * i..2 * i + 2])).collect();
                oids.push(format!("&[{}]", bytes.join(", ")));
            }
            let Some(count) = count else { fail(line, "an OID list without count:") };
            if count < oids.len() as u64 + outside || outside > 1 {
                fail(line, "an OID list's count differs from its entries");
            }
            format!("Value::Oids(&[{}], {})", oids.join(", "), count - oids.len() as u64)
        }
        "ECCParameters" => {
            let (len, fnv) = v.split_once(' ').unwrap_or_else(|| fail(line, "parameters without len= fnv="));
            let len = num(line, len.strip_prefix("len=").unwrap_or_else(|| fail(line, "no len=")));
            let fnv = num(line, fnv.strip_prefix("fnv=").unwrap_or_else(|| fail(line, "no fnv=")));
            if len != size {
                fail(line, "parameters whose len= differs from the size");
            }
            format!("Value::Ecc({len}, {fnv:#x})")
        }
        _ => format!("Value::Dword({})", num(line, v)),
    }
}

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let path = manifest.join("../../docs/m9-cng-matrix.tsv");
    println!("cargo:rerun-if-changed={}", path.display());
    println!("cargo:rerun-if-changed=build.rs");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));

    let mut algs: Vec<(String, u64, u64)> = Vec::new();
    let mut provider: Option<String> = None;
    let mut props = String::new();
    let mut nprops = 0;
    let mut refused = String::new();
    let mut nrefused = 0;
    let index = |algs: &[(String, u64, u64)], line: usize, name: &str| {
        algs.iter().position(|a| a.0 == name).unwrap_or_else(|| fail(line, &format!("unknown algorithm {name}")))
    };
    for (i, l) in text.lines().enumerate() {
        let line = i + 1;
        if l.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = l.split('\t').collect();
        match f[0] {
            "alg" => {
                if f.len() != 5 || num(line, f[1]) as usize != algs.len() {
                    fail(line, "an alg record out of order");
                }
                algs.push((f[2].to_string(), num(line, f[3]), num(line, f[4])));
            }
            "provider" => {
                if f.len() != 5 || f[2] != "0x0" || f[3] != "1" {
                    fail(line, "a provider record with other than one provider");
                }
                index(&algs, line, f[1]);
                match &provider {
                    None => provider = Some(f[4].to_string()),
                    Some(p) if p == f[4] => {}
                    Some(_) => fail(line, "a second provider name"),
                }
            }
            "prop" if (f.len() == 6 || f.len() == 7) && f[1] != "reusable" => {
                let a = index(&algs, line, f[2]);
                let size = num(line, f[4]);
                let v = value(line, f[3], size, f[5]);
                let hmac = f[1] == "hmac";
                let short = match f.get(6) {
                    None => size,
                    Some(s) => num(line, s.strip_prefix("short=").unwrap_or_else(|| fail(line, "a seventh field"))),
                };
                writeln!(
                    props,
                    "    Row {{ hmac: {hmac}, alg: {a}, prop: Prop::{}, size: {size}, short: {short}, value: {v} }},",
                    f[3]
                )
                .expect("write");
                nprops += 1;
            }
            "prop" if f.len() == 6 || f.len() == 7 => {}
            "prop-status" => {
                if f.len() != 6 {
                    fail(line, "a prop-status record with other than six fields");
                }
                let a = index(&algs, line, f[2]);
                let hmac = f[1] == "hmac";
                let status = num(line, f[3]);
                let names: Vec<String> = f[4].split(',').map(|p| format!("Prop::{p}")).collect();
                let wrote = match f[5] {
                    "untouched" => "None".to_string(),
                    n => format!("Some({})", num(line, n)),
                };
                writeln!(
                    refused,
                    "    Refused {{ hmac: {hmac}, alg: {a}, status: {status:#x}, props: &[{}], wrote: {wrote} }},",
                    names.join(", ")
                )
                .expect("write");
                nrefused += 1;
            }
            "prop" => fail(line, "a prop record with other than six or seven fields"),
            _ => {}
        }
    }
    let Some(provider) = provider else { panic!("docs/m9-cng-matrix.tsv: no provider record") };
    let mut out = String::new();
    writeln!(out, "// Generated by crates/cng/build.rs from docs/m9-cng-matrix.tsv (D576 item 1).").expect("write");
    writeln!(out, "pub static ALGS: [Alg; {}] = [", algs.len()).expect("write");
    for (name, class, flags) in &algs {
        writeln!(out, "    Alg {{ name: {}, class: {class}, flags: {flags:#x} }},", rust_str(name)).expect("write");
    }
    writeln!(out, "];").expect("write");
    writeln!(out, "pub const PROVIDER: &str = {};", rust_str(&provider)).expect("write");
    writeln!(out, "pub static PROPS: [Row; {nprops}] = [\n{props}];").expect("write");
    writeln!(out, "pub static REFUSED: [Refused; {nrefused}] = [\n{refused}];").expect("write");
    let dest = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("tables.rs");
    std::fs::write(&dest, out).unwrap_or_else(|e| panic!("{}: {e}", dest.display()));
}
