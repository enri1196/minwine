//! DPI awareness contexts (D339).
//!
//! Values are what native runs r1 and r2 of `m9_dpi_probe` returned:
//! `GetThreadDpiAwarenessContext` gives `dpi << 8 | 0x10` for unaware,
//! `dpi << 8 | 0x11` for system aware, `0x12` per monitor, `0x22` per
//! monitor v2 and `0x40000000 | 0x6010` for GDI-scaled unaware; the pseudo
//! contexts -1 to -5 are valid inputs everywhere and compare equal to the
//! values they stand for (system aware at the system DPI).

/// The DPI Windows calls 100%.
pub const BASE: u32 = 96;

/// `E_ACCESSDENIED`.
pub const E_ACCESSDENIED: u32 = 0x8007_0005;
/// `E_INVALIDARG`.
pub const E_INVALIDARG: u32 = 0x8007_0057;
pub const ERROR_ACCESS_DENIED: u32 = 5;
pub const ERROR_INVALID_PARAMETER: u32 = 87;

/// `MulDiv(a, b, c)`: `a * b / c` rounded half away from zero, or -1 when
/// `c` is 0 or the result does not fit (as Windows' MulDiv).
pub fn mul_div(a: i32, b: i32, c: i32) -> i32 {
    if c == 0 {
        return -1;
    }
    let n = i64::from(a) * i64::from(b);
    let c = i64::from(c);
    let (q, r) = (n / c, n % c);
    let q = if 2 * r.abs() >= c.abs() { q + if (n < 0) != (c < 0) { -1 } else { 1 } } else { q };
    i32::try_from(q).unwrap_or(-1)
}

/// The one scaling rule of every coordinate and metric that follows a DPI:
/// `v` at `from` dpi expressed at `to` dpi (MulDiv's rounding).
pub fn scale(v: i32, from: u32, to: u32) -> i32 {
    if from == to || from == 0 {
        return v;
    }
    let n = i64::from(v) * i64::from(to);
    let d = i64::from(from);
    let q = n / d;
    let r = n % d;
    let q = if 2 * r.abs() >= d { q + n.signum() } else { q };
    q.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// The DPI of a compositor scale (`scale` in thousandths, 1250 for 125%):
/// 96 times the scale, rounded.
pub fn dpi_of_scale(milli: u32) -> u32 {
    ((u64::from(milli) * u64::from(BASE) + 500) / 1000).clamp(u64::from(BASE / 2), 96 * 8) as u32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Awareness {
    Unaware,
    System,
    PerMonitor,
    PerMonitorV2,
    /// Unaware with GDI scaling (`DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED`).
    GdiScaled,
}

impl Awareness {
    /// `DPI_AWARENESS`: 0 unaware, 1 system, 2 per monitor.
    pub fn level(self) -> i32 {
        match self {
            Awareness::Unaware | Awareness::GdiScaled => 0,
            Awareness::System => 1,
            Awareness::PerMonitor | Awareness::PerMonitorV2 => 2,
        }
    }
    pub fn per_monitor(self) -> bool {
        self.level() == 2
    }
}

/// A context: its awareness and, for unaware and system aware, the DPI its
/// coordinates are in (96 for unaware, the system DPI for system aware).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Context {
    pub awareness: Awareness,
    pub dpi: u32,
}

/// The pseudo contexts as the u64 a guest passes.
pub const UNAWARE: u64 = u64::MAX;
pub const SYSTEM_AWARE: u64 = u64::MAX - 1;
pub const PER_MONITOR_AWARE: u64 = u64::MAX - 2;
pub const PER_MONITOR_AWARE_V2: u64 = u64::MAX - 3;
pub const UNAWARE_GDISCALED: u64 = u64::MAX - 4;

impl Context {
    pub fn of(awareness: Awareness, system_dpi: u32) -> Context {
        let dpi = match awareness {
            Awareness::System => system_dpi,
            Awareness::PerMonitor | Awareness::PerMonitorV2 => 0,
            _ => BASE,
        };
        Context { awareness, dpi }
    }

    /// The value `GetThreadDpiAwarenessContext` and friends return.
    pub fn value(self) -> u64 {
        let d = u64::from(self.dpi & 0xFFFF) << 8;
        match self.awareness {
            Awareness::Unaware => d | 0x10,
            Awareness::System => d | 0x11,
            Awareness::PerMonitor => 0x12,
            Awareness::PerMonitorV2 => 0x22,
            Awareness::GdiScaled => 0x4000_0000 | d | 0x10,
        }
    }

    /// A context a guest passed: a pseudo context or a returned value
    /// (`IsValidDpiAwarenessContext`); `None` for anything else.
    pub fn decode(v: u64, system_dpi: u32) -> Option<Context> {
        let a = match v {
            UNAWARE => return Some(Context::of(Awareness::Unaware, system_dpi)),
            SYSTEM_AWARE => return Some(Context::of(Awareness::System, system_dpi)),
            PER_MONITOR_AWARE => return Some(Context::of(Awareness::PerMonitor, system_dpi)),
            PER_MONITOR_AWARE_V2 => return Some(Context::of(Awareness::PerMonitorV2, system_dpi)),
            UNAWARE_GDISCALED => return Some(Context::of(Awareness::GdiScaled, system_dpi)),
            0x12 => Awareness::PerMonitor,
            0x22 => Awareness::PerMonitorV2,
            _ => {
                let gdi = v & 0x4000_0000 != 0;
                let low = v & 0xFF;
                let dpi = (v >> 8) & 0xFFFF;
                if v & !0x40FF_FFFF != 0 || dpi == 0 || (gdi && low != 0x10) {
                    return None;
                }
                let awareness = match (low, gdi) {
                    (0x10, false) => Awareness::Unaware,
                    (0x10, true) => Awareness::GdiScaled,
                    (0x11, false) => Awareness::System,
                    _ => return None,
                };
                return Some(Context { awareness, dpi: dpi as u32 });
            }
        };
        Some(Context { awareness: a, dpi: 0 })
    }

    /// `GetDpiFromDpiAwarenessContext`: 0 for the per-monitor contexts.
    pub fn dpi_value(self) -> u32 {
        self.dpi
    }
}

/// `AreDpiAwarenessContextsEqual`: both valid and the same context.
pub fn equal(a: u64, b: u64, system_dpi: u32) -> Option<bool> {
    Some(Context::decode(a, system_dpi)? == Context::decode(b, system_dpi)?)
}

/// The awareness a manifest gives the process (D339): the first
/// `dpiAwareness` token Windows knows (case-insensitive, comma-separated),
/// otherwise `dpiAware` (`true` system, `true/pm` and `per monitor` per
/// monitor, anything else unaware); `None` without either element. Run r1:
/// "system, unaware" is system, "bogus, PerMonitorV2" per monitor v2,
/// dpiAware true with dpiAwareness unaware is unaware.
pub fn from_manifest(dpi_aware: Option<&str>, dpi_awareness: Option<&str>) -> Option<Awareness> {
    if let Some(list) = dpi_awareness {
        for token in list.split(',') {
            let t = token.trim().to_ascii_lowercase();
            let a = match t.as_str() {
                "unaware" => Awareness::Unaware,
                "system" => Awareness::System,
                "permonitor" => Awareness::PerMonitor,
                "permonitorv2" => Awareness::PerMonitorV2,
                _ => continue,
            };
            return Some(a);
        }
    }
    let v = dpi_aware?.trim().to_ascii_lowercase();
    Some(match v.as_str() {
        "true" => Awareness::System,
        "true/pm" | "per monitor" => Awareness::PerMonitor,
        _ => Awareness::Unaware,
    })
}

/// A process's awareness: set once, by its manifest or the first setter
/// that succeeds (runs r1 and r2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Process {
    awareness: Option<Awareness>,
    /// `gdiScaling` true in the manifest of an unaware process: its windows
    /// are GDI-scaled (run r1, m-gdiscaling).
    pub gdi_scaling: bool,
    pub system_dpi: u32,
}

impl Default for Process {
    fn default() -> Process {
        Process { awareness: None, gdi_scaling: false, system_dpi: BASE }
    }
}

impl Process {
    pub fn new(system_dpi: u32) -> Process {
        Process { system_dpi, ..Process::default() }
    }

    /// The manifest's awareness, before any code runs.
    pub fn from_manifest(&mut self, a: Option<Awareness>, gdi_scaling: bool) {
        if let Some(a) = a {
            self.awareness = Some(a);
        }
        self.gdi_scaling = gdi_scaling && self.awareness().level() == 0;
    }

    pub fn awareness(&self) -> Awareness {
        self.awareness.unwrap_or(Awareness::Unaware)
    }

    /// The process default context (new threads start in it).
    pub fn context(&self) -> Context {
        Context::of(self.awareness(), self.system_dpi)
    }

    /// The context a new window of a thread in context `thread` gets.
    pub fn window_context(&self, thread: Context) -> Context {
        if self.gdi_scaling && thread.awareness == Awareness::Unaware {
            Context { awareness: Awareness::GdiScaled, ..thread }
        } else {
            thread
        }
    }

    /// `SetProcessDpiAwarenessContext`: `Err(87)` for an invalid context
    /// (the process stays unset), `Err(5)` once set, even to the same value.
    pub fn set_context(&mut self, v: u64) -> Result<(), u32> {
        let c = Context::decode(v, self.system_dpi).ok_or(ERROR_INVALID_PARAMETER)?;
        if self.awareness.is_some() {
            return Err(ERROR_ACCESS_DENIED);
        }
        self.awareness = Some(c.awareness);
        Ok(())
    }

    /// shcore's `SetProcessDpiAwareness`: an HRESULT.
    pub fn set_shcore(&mut self, v: u32) -> u32 {
        let a = match v {
            0 => Awareness::Unaware,
            1 => Awareness::System,
            2 => Awareness::PerMonitor,
            _ => return E_INVALIDARG,
        };
        if self.awareness.is_some() {
            return E_ACCESSDENIED;
        }
        self.awareness = Some(a);
        0
    }

    /// `SetProcessDPIAware`: TRUE always; system aware if nothing was set.
    pub fn set_dpi_aware(&mut self) {
        if self.awareness.is_none() {
            self.awareness = Some(Awareness::System);
        }
    }

    /// `GetProcessDpiAwareness`'s value.
    pub fn level(&self) -> u32 {
        self.awareness().level() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mul_div_rounds_half_away_from_zero() {
        assert_eq!(mul_div(17, 144, 96), 26);
        assert_eq!(mul_div(23, 144, 96), 35);
        assert_eq!(mul_div(-3, 1, 2), -2);
        assert_eq!(mul_div(3, 1, 2), 2);
        assert_eq!(mul_div(1, 1, 0), -1);
        assert_eq!(scale(22, 96, 144), 33);
        assert_eq!(scale(-11, 96, 144), -17);
        assert_eq!(scale(640, 96, 120), 800);
        assert_eq!(scale(800, 120, 96), 640);
        assert_eq!(dpi_of_scale(1250), 120);
        assert_eq!(dpi_of_scale(1750), 168);
        assert_eq!(dpi_of_scale(1333), 128);
    }

    #[test]
    fn context_values_of_runs_r1_r2() {
        let c = |a| Context::of(a, 96).value();
        assert_eq!(c(Awareness::Unaware), 0x6010);
        assert_eq!(c(Awareness::System), 0x6011);
        assert_eq!(c(Awareness::PerMonitor), 0x12);
        assert_eq!(c(Awareness::PerMonitorV2), 0x22);
        assert_eq!(c(Awareness::GdiScaled), 0x4000_6010);
        assert_eq!(Context::of(Awareness::System, 144).value(), 0x9011);
        // ctx-* lines: validity, awareness and DPI.
        for (v, ok, aw, dpi) in [
            (u64::MAX, true, 0, 96),
            (u64::MAX - 1, true, 1, 96),
            (u64::MAX - 2, true, 2, 0),
            (u64::MAX - 3, true, 2, 0),
            (u64::MAX - 4, true, 0, 96),
            (u64::MAX - 5, false, -1, 0),
            (0, false, -1, 0),
            (1, false, -1, 0),
            (0x10, false, -1, 0),
            (0x11, false, -1, 0),
            (0x12, true, 2, 0),
            (0x22, true, 2, 0),
            (0x6010, true, 0, 96),
            (0x9011, true, 1, 144),
            (0x7811, true, 1, 120),
            (0x4000_6010, true, 0, 96),
            (0x1234_5678, false, -1, 0),
        ] {
            let d = Context::decode(v, 96);
            assert_eq!(d.is_some(), ok, "{v:#x}");
            assert_eq!(d.map_or(-1, |c| c.awareness.level()), aw, "{v:#x}");
            assert_eq!(d.map_or(0, |c| c.dpi_value()), dpi, "{v:#x}");
        }
        assert_eq!(equal(u64::MAX - 1, 0x6011, 96), Some(true));
        assert_eq!(equal(u64::MAX - 1, 0x9011, 96), Some(false));
        assert_eq!(equal(u64::MAX, u64::MAX - 4, 96), Some(false));
        assert_eq!(equal(u64::MAX - 5, u64::MAX - 5, 96), None);
    }

    #[test]
    fn manifests_and_setters_of_run_r1() {
        use Awareness::*;
        assert_eq!(from_manifest(Some("true"), None), Some(System));
        assert_eq!(from_manifest(Some("false"), None), Some(Unaware));
        assert_eq!(from_manifest(Some("true/pm"), None), Some(PerMonitor));
        assert_eq!(from_manifest(Some("Per Monitor"), None), Some(PerMonitor));
        assert_eq!(from_manifest(None, Some("PerMonitorV2")), Some(PerMonitorV2));
        assert_eq!(from_manifest(None, Some("system, unaware")), Some(System));
        assert_eq!(from_manifest(None, Some("bogus, PerMonitorV2")), Some(PerMonitorV2));
        assert_eq!(from_manifest(Some("true"), Some("unaware")), Some(Unaware));
        assert_eq!(from_manifest(None, None), None);
        let mut p = Process::new(96);
        assert_eq!(p.set_context(u64::MAX - 77), Err(87));
        assert_eq!(p.set_context(u64::MAX - 3), Ok(()));
        assert_eq!(p.set_context(u64::MAX - 3), Err(5));
        assert_eq!(p.set_shcore(2), E_ACCESSDENIED);
        p.set_dpi_aware();
        assert_eq!(p.context().value(), 0x22);
        let mut p = Process::new(96);
        assert_eq!(p.set_shcore(3), E_INVALIDARG);
        assert_eq!(p.set_shcore(1), 0);
        assert_eq!(p.set_shcore(1), E_ACCESSDENIED);
        assert_eq!(p.level(), 1);
        let mut p = Process::new(96);
        p.from_manifest(Some(Unaware), true);
        assert_eq!(p.window_context(p.context()).value(), 0x4000_6010);
        assert_eq!(p.context().value(), 0x6010);
    }
}
