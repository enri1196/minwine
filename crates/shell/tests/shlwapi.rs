//! What Windows' shlwapi answered in the runs of D1467, against the rules here: each line
//! of a probe is made again on the host and must be the native one. The inputs are read
//! from the probe's own source, so both sides have the same lists.

use shell::color::{adjust_luma, hls_to_colorref};
use shell::dates;
use shell::matchspec::{PMSF_DONT_STRIP_SPACES, PMSF_MULTIPLE, path_match_by};
use shell::nprintf::{self, Call, Form, Room};
use shell::paths::{self, Fit};
use shell::text::{NUL, Text, TextMut, upper};
use shell::{assoc, legacy, strs, uskey};

macro_rules! run {
    ($run:literal, $probe:literal) => {
        Probe {
            source: include_str!(concat!("../../../tests/guest-progs/", $probe, ".c")),
            native: include_str!(concat!("../../../docs/m11-evidence/typed/", $run, "/", $probe, "-stdout.txt")),
        }
    };
}

struct Probe {
    source: &'static str,
    native: &'static str,
}

impl Probe {
    /// The texts between `start` and the end of its statement, by C's rules for the
    /// escapes that the probes have.
    fn list(&self, start: &str) -> Vec<Vec<u16>> {
        let from = self.source.find(start).unwrap_or_else(|| panic!("no list {start}")) + start.len();
        let body = &self.source[from..];
        let body = &body[..body.find("};").expect("the list's end")];
        let mut texts = Vec::new();
        for part in body.split("T_(\"").skip(1) {
            let mut text = Vec::new();
            let mut chars = part.chars().peekable();
            loop {
                let c = chars.next().expect("a closing quotation mark");
                text.push(match c {
                    '"' => break,
                    '\\' => match chars.next() {
                        Some('t') => 9,
                        Some('x') => {
                            let mut v = 0;
                            while let Some(d) = chars.peek().and_then(|c| c.to_digit(16)) {
                                v = v * 16 + d;
                                chars.next();
                            }
                            v as u16
                        }
                        other => other.expect("an escape") as u16,
                    },
                    c => c as u16,
                });
            }
            texts.push(text);
        }
        assert!(!texts.is_empty(), "{start} is empty");
        texts
    }

    /// The lines of a part, such as `menusW`.
    fn part(&self, name: &str) -> Vec<&'static str> {
        let head = format!("== {name}");
        self.native.lines().skip_while(|&l| l != head).skip(1).take_while(|l| !l.starts_with("== ")).collect()
    }

    /// The lines of a part that begin with `start`, after it.
    fn answers(&self, part: &str, start: &str) -> Vec<&'static str> {
        let lines: Vec<_> = self.part(part).into_iter().filter_map(|l| l.strip_prefix(start)).collect();
        assert!(!lines.is_empty(), "no line {start} in {part}");
        lines
    }
}

/// A text in a buffer that a test fails on reading or writing outside of.
struct Buf(Vec<u16>);

impl Buf {
    /// The probes' own: `~` with the text at the start.
    fn new(text: &[u16], len: usize) -> Buf {
        let mut units = vec![u16::from(b'~'); len];
        units[..text.len()].copy_from_slice(text);
        units[text.len()] = NUL;
        Buf(units)
    }
    fn show(&self, n: usize) -> String {
        let unit = |&c: &u16| match c {
            0 => ".".into(),
            32..127 => char::from(c as u8).to_string(),
            _ => format!("\\x{c:x}"),
        };
        format!("[{}]", self.0[..n].iter().map(unit).collect::<String>())
    }
}

impl Text for Buf {
    fn at(&self, i: usize) -> u16 {
        self.0[i]
    }
}

impl TextMut for Buf {
    fn put(&mut self, i: usize, c: u16) {
        self.0[i] = c;
    }
}

const C41: Probe = run!("C41", "m11_shlwapi_probe");
const SMALL: Probe = run!("C41", "m11_shlwapi_probe3");
const KEYS: Probe = run!("C42", "m11_shlwapi_probe2");
const NAMES: Probe = run!("C43", "m11_shlwapi_probe2");
const C43: Probe = run!("C43", "m11_shlwapi_probe4");
const C44: Probe = run!("C44", "m11_shlwapi_probe5");
const C45: Probe = run!("C45", "m11_shlwapi_probe6");
const C46: Probe = run!("C46", "m11_shlwapi_probe7");

fn hex(words: &str) -> Vec<u32> {
    words.split_whitespace().map(|w| u32::from_str_radix(w, 16).unwrap()).collect()
}

#[test]
fn colours() {
    let mut steps: Vec<i32> = (-12..=12).collect();
    steps.extend(std::iter::successors(Some(40), |n| Some(n * 2 + 7)).take_while(|&n| n < 3000));
    steps.extend(std::iter::successors(Some(-40), |n| Some(n * 2 - 7)).take_while(|&n| n > -3000));
    steps.extend([i32::MAX, i32::MIN]);
    for line in C43.answers("colours", "luma of ") {
        let (rgb, answers) = line.split_once(':').unwrap();
        let rgb = u32::from_str_radix(rgb, 16).unwrap();
        let ours: Vec<_> =
            steps.iter().flat_map(|&n| [adjust_luma(rgb, n, true), adjust_luma(rgb, n, false)]).collect();
        assert_eq!(ours, hex(answers), "{rgb:x}");
    }
    for line in C41.answers("colours", "colour ") {
        let (rgb, answers) = line.split_once(':').unwrap();
        let rgb = u32::from_str_radix(rgb, 16).unwrap();
        let luma = answers.split_once("luma").unwrap().1;
        let ours: Vec<_> =
            (-3..=3).flat_map(|n| [adjust_luma(rgb, n * 500, true), adjust_luma(rgb, n * 50, false)]).collect();
        assert_eq!(ours, hex(luma), "{rgb:x}");
    }
    const VALUES: [u16; 32] = [
        0, 1, 39, 40, 41, 79, 80, 119, 120, 121, 159, 160, 161, 199, 200, 239, 240, 241, 255, 280, 281, 320, 479, 480,
        481, 1000, 32767, 32768, 65000, 65295, 65456, 65535,
    ];
    for (line, l) in C43.answers("colours", "hls with luminance ").into_iter().zip(VALUES) {
        let hues = VALUES.iter().step_by(3);
        let ours: Vec<_> =
            hues.flat_map(|&h| VALUES.iter().step_by(5).map(move |&s| hls_to_colorref(h, l, s))).collect();
        assert_eq!(ours, hex(line.split_once(':').unwrap().1), "luminance {l}");
    }
    let mut sum = 0u32;
    for h in 0..=240 {
        for l in (0..=240).step_by(7) {
            for s in (0..=240).step_by(11) {
                sum = sum.wrapping_mul(31).wrapping_add(hls_to_colorref(h, l, s));
            }
        }
    }
    assert_eq!(vec![sum], hex(C43.answers("colours", "all in range:")[0]));
}

fn table(files: &[Vec<u16>], specs: &[Vec<u16>], lines: &[&str]) {
    assert_eq!(specs.len(), lines.len());
    for (spec, line) in specs.iter().zip(lines) {
        let native = line.split_once(": ").unwrap().1.split(',').next().unwrap();
        let ours: Vec<_> = files
            .iter()
            .map(|f| u8::from(path_match_by(&f[..], &spec[..], PMSF_MULTIPLE, upper)).to_string())
            .collect();
        assert_eq!(ours.join(" "), native, "{:?}", String::from_utf16_lossy(spec));
    }
}

#[test]
fn patterns() {
    for form in ["matchesA", "matchesW"] {
        table(&C43.list("*const files[] ="), &C43.list("*const specs[] ="), &C43.answers(form, "spec "));
    }
    for form in ["endsA", "endsW"] {
        table(&C44.list("*const files[] ="), &C44.list("*const specs[] ="), &C44.answers(form, "end "));
    }
    for form in ["patternsA", "patternsW"] {
        table(&C45.list("T *const files[] ="), &C45.list("T *const specs[] ="), &C45.answers(form, "pattern "));
    }
    let pairs = C41.list("*const specs[][2] =");
    let ours: Vec<_> = pairs
        .chunks(2)
        .map(|p| u8::from(path_match_by(&p[0][..], &p[1][..], PMSF_MULTIPLE, upper)).to_string())
        .collect();
    assert_eq!(ours.join(" "), C41.answers("partsW", "match: ")[0]);
}

/// `PathMatchSpecEx` with each flag, and `PathMatchSpec` after the stroke.
#[test]
fn patterns_with_flags() {
    const STRIP: u32 = PMSF_DONT_STRIP_SPACES;
    for form in ["patternsA", "patternsW"] {
        let (files, specs) = (C46.list("T *const files[] ="), C46.list("T *const specs[] ="));
        let lines = C46.answers(form, "pattern ");
        assert_eq!((files.len(), specs.len(), lines.len()), (14, 99, 99));
        for (spec, line) in specs.iter().zip(lines) {
            let one = |file: &[u16], flags| u8::from(path_match_by(file, &spec[..], flags, upper));
            let cell = |f: &Vec<u16>| {
                let four = [0, PMSF_MULTIPLE, STRIP, STRIP | PMSF_MULTIPLE].map(|flags| one(f, flags).to_string());
                format!("{}/{}", four.concat(), one(f, PMSF_MULTIPLE))
            };
            let ours: Vec<_> = files.iter().map(cell).collect();
            assert_eq!(ours.join(" "), line.split_once("]: ").unwrap().1, "{:?}", String::from_utf16_lossy(spec));
        }
        // Only these two bits are flags: `a` against `a`, `b;a` and ` a`.
        for line in C46.answers(form, "flags ") {
            let (flags, answers) = line.split_once(": ").unwrap();
            let flags = u32::from_str_radix(flags, 16).unwrap();
            let ours = ["a", "b;a", " a"].map(|spec| {
                let matched = path_match_by(&wide("a")[..], &wide(spec)[..], flags, upper);
                u8::from(!matched).to_string()
            });
            assert_eq!(ours.join(" "), answers, "{flags:x}");
        }
    }
}

/// Lines such as `short 3 in 7: 1 [...]`.
fn compacted(paths: &[Vec<u16>], lines: &[&str], shown: usize) {
    let mut seen = 0;
    for line in lines {
        let (what, native) = line.split_once(": ").unwrap();
        let Some((path, cch)) = what.split_once(" in ") else { continue };
        let (path, cch) = (&paths[path.parse::<usize>().unwrap()], cch.parse::<usize>().unwrap());
        let mut out = Vec::new();
        if cch > 0 {
            paths::compact(&path[..], cch - 1, |c| out.push(c));
            assert!(out.len() < cch);
            out.push(NUL);
        }
        out.resize(shown, u16::from(b'~'));
        // The rest of the room is empty.
        let ours = Buf(out).show(shown);
        assert_eq!(format!("{} {ours}", u8::from(cch > 0)).replace('.', "~"), native.replace('.', "~"), "{line}");
        seen += 1;
    }
    assert!(seen > 100);
}

#[test]
fn short_paths() {
    for form in ["shortA", "shortW"] {
        compacted(&C43.list("*const paths[] ="), &C43.answers(form, "short "), 18);
    }
    for form in ["compactsA", "compactsW"] {
        compacted(&C41.list("*const paths[] ="), &C41.answers(form, "compact "), 32);
    }
}

#[test]
fn widths() {
    let paths = C43.list("*const paths[] = {T_(\"D:\\\\maps\\\\northern\\\\village.map\")");
    let paths: Vec<_> = [r"D:\maps\northern\village.map".encode_utf16().collect()].into_iter().chain(paths).collect();
    for form in ["pixelsA", "pixelsW"] {
        let mut native = C43.answers(form, "pixels ").into_iter();
        for (i, path) in paths.iter().enumerate() {
            let mut last = String::new();
            for dx in 0..240 {
                // The font has seven pixels for each character.
                let fits = |fit: Fit| paths::compacted(&path[..], fit).count() * 7 <= dx;
                let units: Vec<_> = paths::compacted(&path[..], paths::compact_width(&path[..], fits)).collect();
                let text = String::from_utf16(&units).unwrap();
                if text != last {
                    let line = format!("{i} from {dx}: 1 [{text}] {} wide", units.len() * 7);
                    assert_eq!(Some(line.as_str()), native.next());
                    last = text;
                }
            }
        }
        assert_eq!(native.next(), None);
    }
}

/// Each text of a list changed in place and shown as the probe did.
fn edited(texts: &[Vec<u16>], lines: &[&str], shown: usize, edit: impl Fn(&mut Buf) -> u16) {
    assert_eq!(texts.len(), lines.len());
    for (text, line) in texts.iter().zip(lines) {
        let mut buf = Buf::new(text, 40);
        let answer = edit(&mut buf);
        let (number, native) = line.split_once(": ").unwrap();
        // An error is the caller's.
        assert_eq!(format!("{answer} {}", buf.show(shown)), native.replace("(error 87) ", ""), "{number} of {lines:?}");
    }
}

#[test]
fn edits() {
    for (form, suffix) in [("A", false), ("W", true)] {
        let strip = |b: &mut Buf| strs::strip_mnemonic(b, suffix);
        edited(&C43.list("*const menus[] ="), &C43.answers(&format!("menus{form}"), "menu "), 20, strip);
        let parts = format!("parts{form}");
        let mut lines = C41.answers(&parts, "menu ");
        assert!(lines.pop().unwrap().starts_with("NULL"));
        edited(&C41.list("*const menus[] ="), &lines, 20, strip);
        let mut lines = C41.answers(&parts, "blanks ");
        assert!(lines.pop().unwrap().starts_with("NULL"));
        let one = |edit: fn(&mut Buf)| {
            move |b: &mut Buf| {
                edit(b);
                1
            }
        };
        edited(&C41.list("*const blanks[] ="), &lines, 10, one(legacy::remove_blanks));
        let edits = format!("edits{form}");
        edited(&C41.list("*const lines[] ="), &C41.answers(&edits, "no arguments "), 16, one(paths::remove_args));
        edited(&C41.list("*const marked[] ="), &C41.answers(&edits, "undecorate "), 16, one(paths::undecorate));
        let up = |c: u16| if (0xE0..0xFF).contains(&c) { c - 32 } else { upper(c) };
        let down =
            |c: u16| if up(c) == c && (0x41..0x5B).contains(&c) || (0xC0..0xDF).contains(&c) { c + 32 } else { c };
        edited(&C41.list("*const pretty[] ="), &C41.answers(&edits, "pretty "), 16, |b| {
            u16::from(paths::make_pretty(b, up, down))
        });
    }
}

/// An argument of `wnsprintf`: a number in its place of 64 bits, or a text with its width.
#[derive(Clone, Copy)]
enum Arg {
    N(i64),
    Null,
    Narrow(&'static str),
    Wide(&'static str),
    /// A text of the call's own width.
    Own(&'static str),
    Other(&'static str),
    /// The text of a structure with a count, and whether that text is wide.
    Counted(&'static str, bool),
    /// A text whose reading ends the test.
    Bad,
}

struct Print<'a> {
    args: std::slice::Iter<'a, Arg>,
    wide: bool,
    out: Vec<u16>,
    room: usize,
}

impl Call for Print<'_> {
    type Source = Vec<u16>;

    fn number(&mut self, big: bool) -> u64 {
        let Some(&Arg::N(v)) = self.args.next() else { panic!("a number asked where there is none") };
        if big { v as u64 } else { u64::from(v as u32) }
    }
    fn pointer(&mut self) -> u64 {
        self.number(true)
    }
    fn text(&mut self, wide: bool) -> Option<Vec<u16>> {
        let (text, is_wide) = match *self.args.next().expect("an argument") {
            Arg::Null => return None,
            Arg::N(_) | Arg::Counted(..) => panic!("a text asked where something else is"),
            Arg::Bad => panic!("a text read after the end of the room"),
            Arg::Narrow(t) => (t, false),
            Arg::Wide(t) => (t, true),
            Arg::Own(t) => (t, self.wide),
            Arg::Other(t) => (t, !self.wide),
        };
        // Bytes read in pairs have no meaning here, and pairs read as bytes end early.
        assert!(is_wide || !wide);
        Some(
            text.encode_utf16().flat_map(|c| if is_wide && !wide { vec![c & 0xFF, c >> 8] } else { vec![c] }).collect(),
        )
    }
    fn counted(&mut self, wide: bool) -> Option<(Vec<u16>, usize)> {
        let (text, is_wide) = match *self.args.next().expect("an argument") {
            Arg::Null => return None,
            Arg::Counted(text, is_wide) => (text, is_wide),
            _ => panic!("a counted text asked where something else is"),
        };
        assert!(is_wide || !wide);
        let bytes = |c| if is_wide && !wide { vec![c & 0xFF, c >> 8] } else { vec![c] };
        let text: Vec<u16> = text.encode_utf16().flat_map(bytes).collect();
        let n = text.len();
        Some((text, n))
    }
    fn unit(&self, text: &Vec<u16>, i: usize) -> u16 {
        text.get(i).copied().unwrap_or(0)
    }
    fn push(&mut self, c: u16, wide: bool) -> Room {
        if self.out.len() + 1 >= self.room {
            return Room::Break(());
        }
        // The characters that the probes have beyond ASCII.
        self.out.push(match c {
            0x20AC if wide && !self.wide => 0x80,
            0x100.. if wide && !self.wide => u16::from(b'?'),
            c => c,
        });
        Room::Continue(())
    }
}

fn printed(format: &str, args: &[Arg], wide: bool, room: usize) -> (i32, String) {
    let mut call = Print { args: args.iter(), wide, out: Vec::new(), room };
    let format: Vec<u16> = format.encode_utf16().collect();
    let done = nprintf::format(&format[..], Form { wide, wide_pointers: true }, &mut call).is_continue();
    let n = call.out.len();
    assert!(!done || call.args.next().is_none(), "arguments left");
    (if done { n as i32 } else { -1 }, Buf::new(&call.out, 70).show(n + 1))
}

#[test]
fn formats() {
    use Arg::{Bad, Counted, N, Narrow, Null, Other, Own, Wide};
    let t = Own("text");
    let n = N(42);
    let cases: &[(&str, &[Arg])] = &[
        ("%+5d|%+05d|%-+5d|%+d|", &[n, n, n, N(-42)]),
        ("% 5d|% 05d|% -5d|% d|", &[n, n, n, N(-42)]),
        ("%+ d|% +d|%+u|% u|%+x|", &[n; 5]),
        ("%.3x|%8.3d|%08.3d|%-8.3d|%.3d|", &[N(5), N(5), N(5), N(5), N(-5)]),
        ("%#x|%#o|%#o|%#X|%#d|", &[N(0), N(0), N(8), N(0), N(5)]),
        ("%#08x|%-#8x|%#8x|%#.4x|", &[N(0xAB); 4]),
        ("%I64d|%I64u|%I64x|", &[N(-5), N(-5), N(0x12_3456_789A)]),
        ("%I64i|%I64o|%I64X|", &[N(-5), N(-5), N(0x12_3456_789A)]),
        ("%lld|%llu|%Ld|", &[N(-5), N(-5), N(5)]),
        ("%zd|%zu|", &[N(5), N(6)]),
        ("%td|%d|", &[N(5), N(6)]),
        ("%jd|%d|", &[N(5), N(6)]),
        ("%hhd|%hhu|%hhx|", &[N(0x1FF); 3]),
        ("%hd|%hu|%hx|%ho|%hi|", &[N(-1), N(-1), N(-1), N(8), N(0x18000)]),
        ("%Id|%Iu|%Io|", &[N(-5), N(6), N(8)]),
        ("%I|%d|", &[N(5)]),
        ("%I6d|%d|", &[N(5)]),
        ("%I3x|%d|", &[N(5)]),
        ("%wd|%wx|", &[N(-5), N(0xAB)]),
        ("%*d|%-*d|%*d|", &[N(5), n, N(5), n, N(-5), n]),
        ("%.*d|%.*d|%*.*d|", &[N(4), n, N(-4), n, N(6), N(4), n]),
        ("%.d|%5.d|%.0x|%.0d|%#.0x|", &[N(0), N(0), N(0), N(7), N(0)]),
        ("%.s|%.0s|%5.1s|%-5.2s|", &[t; 4]),
        ("%05s|%-05s|%.*s|%.*s|", &[t, t, N(2), t, N(-1), t]),
        ("%5c|%-5c|%05c|%.0c|", &[N(120), N(121), N(122), N(119)]),
        ("%hc|%lc|%wc|", &[N(120), N(121), N(122)]),
        ("%5C|%hC|%lC|", &[N(120), N(121), N(122)]),
        ("%ws|%ls|%lS|%wS|", &[Wide("wide"); 4]),
        ("%hs|%hS|%5hs|%.2hs|", &[Narrow("narrow"); 4]),
        ("%Ls|", &[t]),
        ("%lls|", &[Wide("wide")]),
        ("%5p|%-20p|", &[N(0xABCD); 2]),
        ("%#p|%020p|", &[N(0xABCD); 2]),
        ("%.3p|%hp|%d|", &[N(0xABCD), N(0xABCD), N(7)]),
        ("%P|%d|", &[N(5)]),
        ("%f|%d|", &[N(5)]),
        ("%5.2f|%d|", &[N(5)]),
        ("%g|%G|%a|%A|%d|", &[N(5)]),
        ("%k|%v|%y|%d|", &[N(5)]),
        ("%U|%D|%O|%d|", &[N(5)]),
        ("%5q|%-5q|%d|", &[N(5)]),
        ("%'d|%d|", &[N(5)]),
        ("% |%d|", &[N(5)]),
        ("%-|%d|", &[N(5)]),
        ("%5|%d|", &[N(5)]),
        ("%.|%d|", &[N(5)]),
        ("%l|%d|", &[N(5)]),
        ("%h|%d|", &[N(5)]),
        ("%-%|%05%|%d|", &[N(5)]),
        ("%0-5d|%-05d|%00005d|", &[n; 3]),
        ("%5-d|%d|", &[N(5)]),
        ("%5+d|%d|", &[N(5)]),
        ("%1$d|%d|", &[N(5)]),
        ("%lhd|%hld|", &[N(0x12345); 2]),
        ("%500d|", &[N(5)]),
        ("%.500d|", &[N(5)]),
        ("%.30d|", &[N(5)]),
        ("%c%c|", &[N(0xE9), N(0x20AC)]),
        ("%C%C|", &[N(0xE9), N(0x20AC)]),
        ("%s|%5s|%.3s|", &[Null; 3]),
        ("%S|%hs|%ls|", &[Null; 3]),
        ("a%5", &[]),
        ("a%l", &[]),
        ("a%.", &[]),
    ];
    let odd: &[(&str, &[Arg], [&str; 2])] = &[
        ("%S|%.2S|%10S|", &[Other("wide"); 3], ["wide|wi|      wide|", ""]),
        ("%S|%.2S|%10S|", &[Other("narrow"); 3], ["", "narrow|na|    narrow|"]),
    ];
    let mut seen = 0;
    for (form, wide) in [("printsA", false), ("printsW", true)] {
        let lines = C44.part(form);
        for (format, args) in cases {
            let native = lines.iter().find_map(|l| l.strip_prefix(&format!("{format}: "))).expect(format);
            let (n, text) = printed(format, args, wide, 40);
            // Two units after the end are shown, or the whole buffer.
            let native = if n < 0 { native.to_string() } else { native.replacen(".~]", ".]", 1) };
            assert_eq!(format!("{n} {text}"), native, "{format}");
            seen += 1;
        }
        for (format, args, answers) in odd {
            let text = answers[usize::from(wide)];
            if !text.is_empty() {
                assert_eq!(printed(format, args, wide, 40), (text.len() as i32, format!("[{text}.]")));
                let native = format!("{format}: {} [{text}.~]", text.len());
                assert!(lines.contains(&native.as_str()), "{native}");
            }
        }
        for cch in 2..8 {
            let (n, text) = printed("abc%d", &[N(45)], wide, cch);
            let native = C41.answers(form, &format!("print in {cch}: "))[0];
            assert!(native.starts_with(format!("{n} {}", &text[..text.len() - 1]).as_str()), "{cch}: {native}");
        }
        assert_eq!(printed("%#010x|%08X", &[N(0xAB); 2], wide, 60), (19, "[0x000000ab|000000AB.]".into()));
        assert!(C41.answers(form, "%#010x: ")[0].starts_with("19 [0x000000ab|000000AB."));
    }
    assert_eq!(seen, 2 * cases.len());
    let (bytes, units) = (Counted("abc", false), Counted("uvw", true));
    let more: &[(&str, &str, &[Arg], usize)] = &[
        ("%Z of bytes", "%Z|", &[bytes], 40),
        ("%hZ", "%hZ|", &[bytes], 40),
        ("%wZ", "%wZ|", &[units], 40),
        ("%lZ", "%lZ|", &[units], 40),
        ("%5.2Z", "%5.2Z|", &[bytes], 40),
        ("%Z of NULL", "%Z|%d", &[Null, N(7)], 40),
        ("%N", "%N|%d", &[N(5)], 40),
        ("%n", "a%n|%d", &[N(0)], 40),
        ("%#.0o", "%#.0o|%#.0x|%d", &[N(0), N(0), N(7)], 40),
        ("%05.2s", "%05.2s|%05c|", &[t, N(0x63)], 40),
        ("out of room, then bad", "abcdef%s", &[Bad], 3),
        ("a text that ends the room", "%s", &[Own("abcd")], 4),
        ("a width beyond the room", "%8d", &[N(5)], 4),
        ("a pointer", "%p|%P|", &[N(0xAB)], 40),
    ];
    for (form, wide) in [("printsA", false), ("printsW", true)] {
        for (what, format, args, room) in more {
            // The probe gave `%N|%d` a second number that nothing asked for.
            let (n, text) = printed(format, args, wide, *room);
            let native = C45.answers(form, &format!("{what}: "))[0];
            assert!(native.starts_with(format!("{n} {}", &text[..text.len() - 1]).as_str()), "{what}: {native}");
        }
    }
    // The address has the digits of the program's width.
    let mut call = Print { args: [N(0xABCD)].iter(), wide: true, out: Vec::new(), room: 40 };
    let format: Vec<u16> = "%#p".encode_utf16().collect();
    assert!(nprintf::format(&format[..], Form { wide: true, wide_pointers: false }, &mut call).is_continue());
    assert_eq!(String::from_utf16(&call.out).unwrap(), "0X0000ABCD");
}

/// The times of today, seen from the minute that the run printed.
#[test]
fn times_ago() {
    const SECOND: u64 = 10_000_000;
    let day = 865 * 86400 * SECOND;
    for (form, now) in [("todayA", 18 * 3600 + 9 * 60 + 18), ("todayW", 18 * 3600 + 9 * 60 + 19)] {
        assert_eq!(C44.part(form)[0], "it is 18:09");
        let now = day + now * SECOND;
        let mut seen = 0;
        for line in C44.part(form) {
            let Some((seconds, native)) = line.split_once(" s ago, flags 18: ") else { continue };
            let back = seconds.parse::<i64>().unwrap() * SECOND as i64 - 1_000_000;
            let text = native.split_once('[').unwrap().1.trim_end_matches(']');
            match dates::ago((now as i64 - back) as u64, now) {
                Some((n, unit)) => {
                    let marks = if form == "todayA" { "??" } else { "\\x200f\\x200e" };
                    assert_eq!(text, format!("{marks}{n}{unit}"), "{line}");
                }
                None => assert!(text.ends_with(" PM"), "{line}"),
            }
            seen += 1;
        }
        assert_eq!(seen, 38);
    }
    for (form, marks) in [("hoursA", "??"), ("hoursW", "\\x200f\\x200e")] {
        for line in C45.part(form) {
            let (clock, rest) = line.split_once(" less ").unwrap();
            let clock = clock.split(':').fold(0, |s, part| s * 60 + part.parse::<u64>().unwrap());
            let (minutes, native) = rest.split_once(" minutes: ").unwrap();
            let now = day + clock * SECOND + SECOND / 2;
            let (n, unit) = dates::ago(now - minutes.parse::<u64>().unwrap() * 60 * SECOND, now).unwrap();
            assert!(native.ends_with(&format!("[{marks}{n}{unit}]")), "{line}");
        }
        assert_eq!(C45.part(form).len(), 42);
    }
    for (flags, date, time) in [
        (0, "\u{200E}", "\u{200F}\u{200E}"),
        (0x100, "\u{200E}", "\u{200F}\u{200E}"),
        (0x200, "\u{200F}", "\u{200E}\u{200F}"),
        (0x300, "\u{200E}", "\u{200E}\u{200F}"),
        (0x400, "", ""),
        (0x500, "\u{200E}", "\u{200F}\u{200E}"),
        (0x600, "\u{200F}", "\u{200E}\u{200F}"),
        (0x700, "\u{200E}", "\u{200E}\u{200F}"),
    ] {
        let show = |marks: &[u16]| marks.iter().map(|m| format!("\\x{m:x}")).collect::<String>();
        let (d, t): (Vec<u16>, Vec<u16>) = (date.encode_utf16().collect(), time.encode_utf16().collect());
        assert_eq!(
            (dates::date_mark(flags).into_iter().collect(), dates::time_marks(flags)),
            (d.clone(), &t[..]),
            "{flags:x}"
        );
        if flags != 0 {
            let native = C43.answers("daysW", &format!("order {:x}: ", flags | 3))[0];
            let line = format!("[{0}3/{0}5/{0}2026 {1}2:07 PM.", show(&d), show(&t));
            assert!(native.contains(&line), "{native} has not {line}");
        }
    }
}

fn wide(t: &str) -> Vec<u16> {
    t.encode_utf16().collect()
}

#[test]
fn dangers() {
    // What the runner's registry said is not here: `.m11run` has the class `exefile`.
    let line = NAMES.answers("dangers", "dangerous:")[0];
    let mut n = 0;
    for word in line.split(' ').skip(1).filter(|w| !w.starts_with(".m11run")) {
        let (name, native) = word.rsplit_once('=').expect("name=answer");
        let ours = assoc::is_dangerous(&wide(name)) || assoc::is_dangerous_class(&wide(name));
        assert_eq!(u32::from(ours).to_string(), native, "{name}");
        n += 1;
    }
    assert!(n > 130, "{n}");
}

#[test]
fn perceived() {
    let mut n = 0;
    for line in NAMES.answers("dangers", "perceived ") {
        let (ext, native) = line.split_once(": ").expect("the extension");
        // The probe's own keys, and the call without a text.
        if ext.starts_with(".m11") || ext == "NULL" {
            continue;
        }
        let ext = wide(ext);
        let ours = match assoc::perceived_builtin(&ext).or_else(|| assoc::perceived_default(&ext)) {
            None => "80070002 type -2, flags 0, NULL".into(),
            Some(p) => match p.name() {
                None => format!("80004005 type {}, flags {:x}, NULL", p.kind, p.flags),
                Some(name) => format!("0 type {}, flags {:x}, [{name}]", p.kind, p.flags),
            },
        };
        assert_eq!(ours, native.replace(" (error 0)", ""), "{line}");
        n += 1;
    }
    assert!(n > 100, "{n}");
}

#[test]
fn deletions() {
    let mut n = 0;
    for line in KEYS.answers("usersW", "delete, flags ") {
        let (flags, rest) = line.split_once(", there ").expect("which are there");
        let (there, native) = rest.split_once(": ").expect("the answer");
        let flags = u32::from_str_radix(flags, 16).unwrap();
        let there: u32 = there.parse().unwrap();
        let left = std::cell::Cell::new(there);
        let one = |root: u32| {
            let had = left.replace(left.get() & !root) & root != 0;
            if had { 0 } else { 2 }
        };
        let r = uskey::delete(flags, || one(1), || one(2)).unwrap_or(87);
        let sign = |root| if left.get() & root != 0 { '+' } else { '-' };
        assert_eq!(format!("{r} user{} machine{}", sign(1), sign(2)), native, "{line}");
        n += 1;
    }
    assert_eq!(n, 24);
}

/// The programs of the verbs' commands, on a machine that has Windows' own and no other.
#[test]
fn programs() {
    let (_, verbs) = C45.source.split_once("verbs[][2] = {").unwrap();
    let mut n = 0;
    for verb in verbs[..verbs.find("};").unwrap()].lines().filter_map(|l| l.trim().strip_prefix("{L\"")) {
        let (name, command) = verb.split_once("\", L\"").unwrap();
        let command = command.strip_suffix("\"},").unwrap().replace("\\\"", "\"").replace("\\\\", "\\");
        let command = wide(&command.replace("%SystemRoot%", "C:\\Windows"));
        let native = |what: u32| C45.answers("strings", &format!("flags 0, string {what} of .m11cmd by {name}: "))[0];
        let program = assoc::program(&command);
        let file = String::from_utf16(&command[program.name.clone()]).unwrap();
        let found = match file.as_str() {
            "cmd" | "cmd.exe" => Some(r"C:\Windows\system32\cmd.exe".to_owned()),
            "shell32.dll" => Some(r"C:\Windows\system32\shell32.dll".to_owned()),
            f if f.starts_with(r"C:\Windows") => Some(file.clone()),
            _ => None,
        };
        let answer = |text: Option<String>, error: u32| match text {
            _ if command.is_empty() => ("80070483".to_owned(), "[]".to_owned()),
            Some(text) => ("0".into(), format!("[{text}]")),
            None => (format!("{error:x}"), "[]".into()),
        };
        let stem = found.as_ref().map(|f| String::from_utf16(assoc::stem(&wide(f))).unwrap());
        // The verb `plain` names its DDE application.
        let stem = if name == "plain" { Some("m11app".into()) } else { stem };
        let icon = found.clone().or(program.quoted.then(|| file.clone()));
        for (what, text) in [(2, found), (9, stem), (23, icon)] {
            let (status, text) = answer(text, program.error());
            let line = native(what);
            assert!(line.starts_with(&format!("{status} (")) && line.ends_with(&text), "{name} {what}: {line}");
            n += 1;
        }
    }
    assert_eq!(n, 33);
}

#[test]
fn guids() {
    let (_, source) = SMALL.source.split_once("NAME(guids)").unwrap();
    let texts = Probe { source, native: SMALL.native }.list("texts[] = {");
    assert_eq!(texts.len(), 17);
    for part in ["guidsA", "guidsW"] {
        for (i, text) in texts.iter().enumerate() {
            let native = SMALL.answers(part, &format!("guid {i}: "))[0];
            let (answer, bytes) = native.split_once(' ').unwrap();
            let bytes = bytes.rsplit(')').next().unwrap();
            let mut ours = [0xEE; 16];
            let (id, n) = strs::guid(&text[..]);
            ours[..n].copy_from_slice(&id[..n]);
            let ours: Vec<u32> = ours.into_iter().map(u32::from).collect();
            assert_eq!((u32::from(n == 16).to_string().as_str(), ours), (answer, hex(bytes)), "{part} {i}");
        }
    }
}
