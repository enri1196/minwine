//! Native Windows Server 2025 26100.33674, run 42085711142 (D187).
use rtl::message::{self, Options, Out};
struct Buffer(Vec<u16>);
impl Out for Buffer {
    fn unit(&mut self, u: u16) {
        self.0.push(u);
    }
}
fn units(text: &str) -> Vec<u16> {
    text.split(',').filter(|s| !s.is_empty()).map(|s| u16::from_str_radix(s, 16).unwrap()).collect()
}
#[test]
fn native_wrapping_matrix() {
    for line in include_str!("../../../tests/fixtures/task21/windows/wrapping.tsv").lines() {
        let f: Vec<_> = line.split('\t').collect();
        let input = units(f[2]);
        let mut out = Buffer(Vec::new());
        message::format(
            |i| input.get(i).copied().unwrap_or(0),
            Options {
                width: f[1].parse().unwrap(),
                ignore_inserts: false,
                array: true,
                has_args: false,
                narrow: false,
            },
            &mut out,
            |_, _| Err(message::Error::Invalid),
        )
        .unwrap();
        assert_eq!(out.0, units(f[3]), "{}", f[0]);
    }
}
