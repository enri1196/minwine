//! Replays the DPI-only families of the native probe (`m9_dpi_probe.c`:
//! contexts, metrics, adjust and the SystemParametersInfoForDpi lines of
//! spi) through the crate and compares every line with native run r3's
//! (docs/m9-evidence/task25-dpi-probe-r3-windows), as `gdi::evidence`
//! replays Task 24's probe. The display-describing values come from run
//! r3's display (1024x768, work area 0,0,1024,720, one monitor, 96 dpi).

use display::Rect;
use display::dpi::{self, Context};
use display::metrics::{self, Screen};
use std::collections::BTreeMap;

const EVIDENCE: &str = include_str!("../../../docs/m9-evidence/task25-dpi-probe-r3-windows/m9_dpi_probe-stdout.txt");

fn lines() -> BTreeMap<String, String> {
    EVIDENCE
        .lines()
        .filter_map(|l| l.strip_prefix("observe "))
        .filter_map(|l| l.split_once(' '))
        .map(|(k, v)| (k.to_string(), v.trim_end().to_string()))
        .collect()
}

fn screen() -> Screen {
    Screen {
        primary: Rect::new(0, 0, 1024, 768),
        work: Rect::new(0, 0, 1024, 720),
        virt: Rect::new(0, 0, 1024, 768),
        monitors: 1,
        system_dpi: 96,
    }
}

#[test]
fn metrics_match_run_r3() {
    let ev = lines();
    let s = screen();
    let mut checked = 0;
    for (k, v) in &ev {
        if let Some(d) = k.strip_prefix("smdpi-") {
            let d: u32 = d.parse().unwrap();
            for (i, want) in v.split_whitespace().enumerate() {
                if i == 93 {
                    continue; // varies between native runs (r2 6416, r3 7324)
                }
                let (val, err) = metrics::metric(i as i32, d, &s);
                let got = if err != 0 { format!("{val}e{err}") } else { val.to_string() };
                assert_eq!(got, want, "smdpi-{d} index {i}");
                checked += 1;
            }
        } else if let Some(i) = k.strip_prefix("sm-") {
            let i: i32 = i.parse().unwrap();
            if i == 93 {
                continue;
            }
            let (val, err) = metrics::metric(i, 96, &s);
            assert_eq!(format!("{val} {err}"), *v, "sm-{i}");
            checked += 1;
        }
    }
    assert!(checked > 2000, "{checked}");
}

/// The probe's `shapes` table.
const SHAPES: &[(&str, u32, u32, bool)] = &[
    ("overlapped", 0, 0, false),
    ("overlappedwindow", 0x00CF_0000, 0, false),
    ("overlappedwindow-menu", 0x00CF_0000, 0, true),
    ("caption", 0x00C0_0000, 0, false),
    ("caption-sysmenu", 0x00C8_0000, 0, false),
    ("popup", 0x8000_0000, 0, false),
    ("popup-menu", 0x8000_0000, 0, true),
    ("popup-border", 0x8080_0000, 0, false),
    ("popup-dlgframe", 0x8040_0000, 0, false),
    ("popup-thick", 0x8004_0000, 0, false),
    ("popup-caption-thick", 0x80C4_0000, 0, false),
    ("child-border", 0x4080_0000, 0, false),
    ("overlapped-vscroll", 0x00CF_0000 | 0x0020_0000 | 0x0010_0000, 0, false),
    ("tool", 0x00CF_0000, 0x80, false),
    ("clientedge", 0x00CF_0000, 0x200, false),
    ("windowedge", 0x8000_0000, 0x100, false),
    ("staticedge", 0x8000_0000, 0x2_0000, false),
    ("dlgmodal", 0x8000_0000, 0x1, false),
    ("dlgmodal-caption", 0x80C0_0000, 0x1, false),
    ("popup-clientedge", 0x8000_0000, 0x200, false),
    ("overlappedwindow-ex-all", 0x00CF_0000, 0x200 | 0x100 | 0x2_0000, false),
    ("layered", 0x8000_0000, 0x8_0000 | 0x8, false),
];

fn rect_s(r: Rect) -> String {
    format!("{},{},{},{}", r.left, r.top, r.right, r.bottom)
}

#[test]
fn adjusted_rectangles_match_run_r3() {
    let ev = lines();
    let r = Rect::new(0, 0, 100, 100);
    let mut checked = 0;
    for &(name, style, ex, menu) in SHAPES {
        let a = metrics::adjust(r, style, menu, ex, 96);
        assert_eq!(ev[&format!("adjust-ex-{name}")], format!("1 0 {}", rect_s(a)), "{name}");
        for d in [96, 120, 144, 168, 192, 72, 0, 480, 97, 108, 115, 128, 132, 156, 180, 216, 240, 264, 288, 336, 384] {
            let want = if d == 0 {
                format!("0 87 {}", rect_s(r))
            } else {
                format!("1 0 {}", rect_s(metrics::adjust(r, style, menu, ex, d)))
            };
            assert_eq!(ev[&format!("adjust-dpi-{name}@{d}")], want, "{name}@{d}");
            checked += 1;
        }
    }
    assert_eq!(ev["adjust-plain"], rect_s(metrics::adjust(Rect::new(10, 20, 110, 220), 0x00CF_0000, false, 0, 96)));
    assert_eq!(ev["adjust-plain-menu"], rect_s(metrics::adjust(Rect::new(10, 20, 110, 220), 0x00CF_0000, true, 0, 96)));
    assert!(checked > 400);
}

fn ncm_line(n: &metrics::NonClient, cb: u32) -> String {
    let font = |f: &metrics::Font| format!(" h={} w=400 cs=1 q=5 face=Segoe?UI", f.height);
    format!(
        "1 0 cb={cb} border={} scroll={},{} caption={},{} sm={},{} menu={},{} padded={} captionfont{} smfont{} menufont{} statusfont{} msgfont{}",
        n.border,
        n.scroll.0,
        n.scroll.1,
        n.caption.0,
        n.caption.1,
        n.small_caption.0,
        n.small_caption.1,
        n.menu.0,
        n.menu.1,
        if cb >= 504 { n.padded } else { 0 },
        font(&n.caption_font),
        font(&n.font),
        font(&n.font),
        font(&n.font),
        font(&n.font),
    )
}

#[test]
fn nonclient_metrics_match_run_r3() {
    let ev = lines();
    for d in [96, 120, 144, 168, 192, 72, 0, 480, 97, 108, 115, 128, 132, 156, 180, 216, 240, 264, 288, 336, 384] {
        let n = metrics::nonclient(d);
        assert_eq!(ev[&format!("ncm-dpi-{d}")], ncm_line(&n, 504), "ncm at {d}");
        let f = metrics::icon_title_font(d);
        assert_eq!(ev[&format!("icontitle-dpi-{d}")], format!("1 0 h={} w=400 cs=1 q=5 face=Segoe?UI", f.height));
        let sp = metrics::icon_spacing(d);
        assert_eq!(
            ev[&format!("iconmetrics-dpi-{d}")],
            format!("1 0 spacing={sp},{sp} wrap=1 h={} w=400 cs=1 q=5 face=Segoe?UI", f.height),
            "icon metrics at {d}"
        );
    }
    assert_eq!(ev["ncm-full"], ncm_line(&metrics::nonclient(96), 504));
    assert_eq!(ev["ncm-pre-vista"], ncm_line(&metrics::nonclient(96), 500));
}

#[test]
fn contexts_match_run_r3() {
    let ev = lines();
    for (name, v) in [
        ("m1", u64::MAX),
        ("m2", u64::MAX - 1),
        ("m3", u64::MAX - 2),
        ("m4", u64::MAX - 3),
        ("m5", u64::MAX - 4),
        ("m6", u64::MAX - 5),
        ("zero", 0),
        ("one", 1),
        ("0x10", 0x10),
        ("0x11", 0x11),
        ("0x12", 0x12),
        ("0x22", 0x22),
        ("0x6010", 0x6010),
        ("0x9011", 0x9011),
        ("0x7811", 0x7811),
        ("0x40006010", 0x4000_6010),
        ("garbage", 0x1234_5678),
    ] {
        let c = Context::decode(v, 96);
        let line = ev[&format!("ctx-{name}")].clone();
        let (valid, aw, d) = match c {
            Some(c) => ("1,0".to_string(), format!("{},0", c.awareness.level()), format!("{},0", c.dpi_value())),
            None => ("0,87".to_string(), "-1,87".to_string(), "0,87".to_string()),
        };
        assert!(line.starts_with(&format!("valid={valid} aw={aw} dpi={d} ")), "{name}: {line}");
    }
    // AreDpiAwarenessContextsEqual over the first six.
    let pseudo = [u64::MAX, u64::MAX - 1, u64::MAX - 2, u64::MAX - 3, u64::MAX - 4, u64::MAX - 5];
    let names = ["m1", "m2", "m3", "m4", "m5", "m6"];
    for (i, a) in pseudo.iter().enumerate() {
        for (j, b) in pseudo.iter().enumerate() {
            let want = &ev[&format!("equal-{}-{}", names[i], names[j])];
            let got = match dpi::equal(*a, *b, 96) {
                Some(e) => format!("{} 0", u8::from(e)),
                None => "0 87".to_string(),
            };
            assert_eq!(*want, got, "{}-{}", names[i], names[j]);
        }
    }
}
