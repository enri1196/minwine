//! Exact observations from Windows Server 2025 26100.33674, run 42085711142.
//! Independent literal vectors; no approximate-math expectations changed.
use crt::math::{Format, private_construct::normalize};

#[test]
fn native_normalization_vectors() {
    for (format, rows) in [
        (
            Format::Binary64,
            &[
                (0, 0, 1),
                (0x8000_0000_0000_0000, 0x8000_0000_0000_0000, 1),
                (0x3ff0_0000_0000_0000, 0, 1),
                (0x7ff0_0000_0000_0000, 0, 1),
                (0xfff0_0000_0000_0000, 0x8000_0000_0000_0000, 1),
                (1, 0, -51),
                (3, 0x0008_0000_0000_0000, -50),
                (0x0001_2345_6789_abcd, 0x0002_3456_789a_bcd0, -3),
                (0x000f_ffff_ffff_ffff, 0x000f_ffff_ffff_fffe, 0),
                (0x7ff8_0000_0000_0123, 0x246, 0),
                (0x7ff7_ffff_ffff_ffff, 0x000f_ffff_ffff_fffc, -1),
            ][..],
        ),
        (
            Format::Binary32,
            &[
                (0, 0, 1),
                (0x8000_0000, 0x8000_0000, 1),
                (0x3f80_0000, 0, 1),
                (0x7f80_0000, 0, 1),
                (1, 0, -22),
                (3, 0x0040_0000, -21),
                (0x007f_ffff, 0x007f_fffe, 0),
            ][..],
        ),
    ] {
        for &(input, output, characteristic) in rows {
            assert_eq!(normalize(format, input), (output, characteristic), "{format:?} {input:016x}");
        }
    }
}

#[test]
fn native_except1_directed_overflow_and_reports() {
    use crt::math::except_support::{Action, error_report, except1};
    assert_eq!(
        except1(1, 0x401c_0000_0000_0000, 0x7f80, 0x1f80),
        Action::Return { bits: 0x7fef_ffff_ffff_ffff, mxcsr: 0x7f88 }
    );
    assert_eq!(error_report(1), Some((3, Some(34))));
    assert_eq!(error_report(2), Some((4, None)));
    assert_eq!(error_report(4), Some((2, Some(34))));
    assert_eq!(error_report(8), Some((1, Some(33))));
    assert_eq!(error_report(0x20), Some((5, None)));
    assert_eq!(error_report(0x10), None);
}

fn units(text: &str) -> Vec<u16> {
    text.split(',').filter(|s| !s.is_empty()).map(|s| u16::from_str_radix(s, 16).unwrap()).collect()
}

#[test]
fn native_collation_matrix() {
    for line in include_str!("../../../tests/fixtures/task21/windows/collation.tsv").lines() {
        let f: Vec<_> = line.split('\t').collect();
        let flags = u32::from_str_radix(f[1], 16).unwrap();
        let (a, b) = (units(f[2]), units(f[3]));
        let got = crt::nls::cstr(crt::nls::compare(|i| a[i], a.len(), |i| b[i], b.len(), flags));
        assert_eq!(got, f[4].parse::<i32>().unwrap(), "{}", f[0]);
    }
}

#[test]
fn native_stable_orders() {
    let original = [
        "", "-", "'", "a", "A", "b", "B", "ab", "aB", "Ab", "AB", "abc", "ABC", "abd", "ac", "a-", "a'", "a-b", "a--b",
        "a'b", "a-bc", "ab-c", "9", "10", "2", "02", "007", "7", "a2", "a10", "a02", "billet", "bills", "bill's",
        "cannot", "cant", "can't", "con", "coop", "co-op",
    ];
    for line in include_str!("../../../tests/fixtures/task21/windows/orders.tsv").lines() {
        let f: Vec<_> = line.split('\t').collect();
        let flags = u32::from_str_radix(f[1], 16).unwrap();
        let mut list = original;
        let compare = |a: &str, b: &str| {
            let (a, b): (Vec<_>, Vec<_>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
            crt::nls::compare(|i| a[i], a.len(), |i| b[i], b.len(), flags)
        };
        // Replay the probe's stable insertion sort exactly. Its native
        // string-sort/case/punctuation matrix is not a total order (D187).
        for i in 1..list.len() {
            let v = list[i];
            let mut j = i;
            while j > 0 && compare(list[j - 1], v).is_gt() {
                list[j] = list[j - 1];
                j -= 1;
            }
            list[j] = v;
        }
        let got = format!("[{}]", list.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(","));
        assert_eq!(got, f[2], "native ORDER at {}", f[0]);
    }
}

/// The record's 112 bytes as the program reads them: each field
/// little-endian at its offset, the padding zero.
fn record_bytes(r: &crt::abi::FpieeeRecord) -> [u8; 112] {
    use core::mem::offset_of;
    use crt::abi::{FpieeeRecord, FpieeeValue};
    let mut b = [0u8; 112];
    let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
    put(offset_of!(FpieeeRecord, mode), &r.mode.to_le_bytes());
    put(offset_of!(FpieeeRecord, cause), &r.cause.to_le_bytes());
    put(offset_of!(FpieeeRecord, enable), &r.enable.to_le_bytes());
    put(offset_of!(FpieeeRecord, status), &r.status.to_le_bytes());
    for (at, v) in [
        (offset_of!(FpieeeRecord, operand1), r.operand1),
        (offset_of!(FpieeeRecord, operand2), r.operand2),
        (offset_of!(FpieeeRecord, result), r.result),
    ] {
        put(at + offset_of!(FpieeeValue, value), &v.value[0].to_le_bytes());
        put(at + offset_of!(FpieeeValue, value) + 8, &v.value[1].to_le_bytes());
        put(at + offset_of!(FpieeeValue, flags), &v.flags.to_le_bytes());
    }
    b
}

#[test]
fn native_except1_records() {
    for line in include_str!("../../../tests/fixtures/task21/windows/except-records.tsv").lines() {
        let f: Vec<_> = line.split('\t').collect();
        let hex = |s: &str| u64::from_str_radix(s, 16).unwrap();
        let got = crt::math::fpieee::except_record(
            f[1].parse().unwrap(),
            hex(f[2]) as u32,
            0,
            hex(f[3]) as u32,
            hex(f[4]),
            hex(f[5]),
        );
        let want: Vec<u8> =
            f[6].as_bytes().as_chunks::<2>().0.iter().map(|p| hex(core::str::from_utf8(p).unwrap()) as u8).collect();
        assert_eq!(record_bytes(&got).as_slice(), want, "probe_math-stdout.txt:{}", f[0]);
    }
}

#[test]
fn native_time_pictures() {
    let mut mismatches = 0;
    for line in include_str!("../../../tests/fixtures/task21/windows/times.tsv").lines() {
        let f: Vec<_> = line.split('\t').collect();
        let pic = units(f[5]);
        let mut out = Vec::new();
        crt::nls::format_time(
            |i| pic.get(i).copied().unwrap_or(0),
            f[2].parse().unwrap(),
            f[3].parse().unwrap(),
            f[4].parse().unwrap(),
            u32::from_str_radix(f[1], 16).unwrap(),
            &mut |c| out.push(c),
        );
        if out != units(f[6]) {
            eprintln!("probe_nls-stdout.txt:{} got={out:?} want={:?}", f[0], units(f[6]));
            mismatches += 1;
        }
    }
    assert_eq!(mismatches, 0);
}

#[test]
fn native_normalization_matrix() {
    for line in include_str!("../../../tests/fixtures/task21/windows/normalization.tsv").lines() {
        let f: Vec<_> = line.split('\t').collect();
        let format = if f[1] == "32" { Format::Binary32 } else { Format::Binary64 };
        let hex = |s| u64::from_str_radix(s, 16).unwrap();
        assert_eq!(normalize(format, hex(f[2])), (hex(f[3]), f[4].parse().unwrap()), "probe_math-stdout.txt:{}", f[0]);
    }
}
