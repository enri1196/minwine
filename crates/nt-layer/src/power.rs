//! `SetThreadExecutionState`'s per-thread states and `GetSystemPowerStatus`'s
//! answer from the host's power supplies (D436).

use std::collections::HashMap;

use nt_types::abi::{Plain, SystemPowerStatus};

pub const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
pub const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
pub const ES_USER_PRESENT: u32 = 0x0000_0004;
pub const ES_AWAYMODE_REQUIRED: u32 = 0x0000_0040;
pub const ES_CONTINUOUS: u32 = 0x8000_0000;

/// The requirements a thread can keep (`ES_CONTINUOUS` aside).
const KEPT: u32 = ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED | ES_AWAYMODE_REQUIRED;

/// The process's execution states, by thread.
#[derive(Debug, Default)]
pub struct Power {
    /// The requirements each thread set with `ES_CONTINUOUS` (none when
    /// absent).
    states: HashMap<u32, u32>,
    /// What the host was last asked: the screen saver inhibited.
    pub inhibit_sent: bool,
    /// The host could not be asked once already (logged then).
    pub logged: bool,
}

impl Power {
    /// `SetThreadExecutionState(flags)` for thread `tid`: the thread's
    /// previous state (always with `ES_CONTINUOUS`), or `None` for flags
    /// Learn rules out: an unknown bit, `ES_USER_PRESENT` ("not supported";
    /// with other values "the call will fail"), `ES_AWAYMODE_REQUIRED`
    /// without `ES_CONTINUOUS`. Without `ES_CONTINUOUS` the call only
    /// resets the idle timers and the state stays.
    pub fn set(&mut self, tid: u32, flags: u32) -> Option<u32> {
        if flags & !(KEPT | ES_USER_PRESENT | ES_CONTINUOUS) != 0
            || flags & ES_USER_PRESENT != 0
            || (flags & ES_AWAYMODE_REQUIRED != 0 && flags & ES_CONTINUOUS == 0)
        {
            return None;
        }
        let old = self.state(tid);
        if flags & ES_CONTINUOUS != 0 {
            if flags & KEPT == 0 {
                self.states.remove(&tid);
            } else {
                self.states.insert(tid, flags & KEPT);
            }
        }
        Some(old)
    }

    /// Thread `tid`'s state, as `SetThreadExecutionState` returns it.
    pub fn state(&self, tid: u32) -> u32 {
        ES_CONTINUOUS | self.states.get(&tid).copied().unwrap_or(0)
    }

    /// A thread ended: its requirements end with it.
    pub fn end_thread(&mut self, tid: u32) {
        self.states.remove(&tid);
    }

    /// Does some thread keep the display on?
    pub fn display_required(&self) -> bool {
        self.states.values().any(|s| s & ES_DISPLAY_REQUIRED != 0)
    }
}

/// `SYSTEM_POWER_STATUS`'s "unknown" values (Learn).
pub const UNKNOWN: u8 = 255;
pub const UNKNOWN_TIME: u32 = u32::MAX;
/// `BatteryFlag` bits.
pub const BATTERY_HIGH: u8 = 1;
pub const BATTERY_LOW: u8 = 2;
pub const BATTERY_CRITICAL: u8 = 4;
pub const BATTERY_CHARGING: u8 = 8;
pub const NO_SYSTEM_BATTERY: u8 = 128;

/// `SYSTEM_POWER_STATUS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub ac_line: u8,
    pub battery_flag: u8,
    pub battery_percent: u8,
    pub system_status: u8,
    pub life_time: u32,
    pub full_life_time: u32,
}

impl Status {
    /// Nothing known: the host's supplies could not be listed.
    pub const UNKNOWN: Status = Status {
        ac_line: UNKNOWN,
        battery_flag: UNKNOWN,
        battery_percent: UNKNOWN,
        system_status: 0,
        life_time: UNKNOWN_TIME,
        full_life_time: UNKNOWN_TIME,
    };

    /// The structure's 12 bytes ([`SystemPowerStatus`]).
    pub fn bytes(&self) -> [u8; SystemPowerStatus::SIZE] {
        let mut b = [0u8; SystemPowerStatus::SIZE];
        SystemPowerStatus {
            ac_line_status: self.ac_line,
            battery_flag: self.battery_flag,
            battery_life_percent: self.battery_percent,
            system_status_flag: self.system_status,
            battery_life_time: self.life_time,
            battery_full_life_time: self.full_life_time,
        }
        .write_to(&mut b);
        b
    }
}

fn attr<'a>(s: &'a [(&'static str, String)], name: &str) -> Option<&'a str> {
    s.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
}

fn num(s: &[(&'static str, String)], name: &str) -> Option<u64> {
    attr(s, name)?.parse().ok()
}

/// A battery of the system, not of a device (a mouse's has `scope`
/// `Device`), and present.
fn system_battery(s: &[(&'static str, String)]) -> bool {
    attr(s, "type") == Some("Battery") && attr(s, "scope") != Some("Device") && num(s, "present") != Some(0)
}

/// The answer from the supplies Linux lists (`sys::power::supplies`), or
/// [`Status::UNKNOWN`] when they could not be listed.
///
/// - The AC line is online when a mains, USB or UPS supply says so, and
///   offline when such supplies exist and none does. Without one, a battery
///   that is charging or full says online and one that is discharging
///   offline; a machine with no system battery runs on mains, as Windows
///   reports for a desktop; otherwise it is unknown.
/// - The batteries are combined, as Windows' composite battery: the charge
///   in percent from the energies (or charges) when every battery has them,
///   else the mean of their `capacity`; the flag from it (above 66 high,
///   below 33 low, below 5 critical too) and charging when one charges.
/// - The remaining time, while discharging only: `time_to_empty_*`, else
///   energy (or charge) over power (or current); the full time likewise
///   from the full energy. Unknown otherwise, and on AC (Learn).
pub fn status(supplies: Option<&[Vec<(&'static str, String)>]>) -> Status {
    let Some(supplies) = supplies else { return Status::UNKNOWN };
    let mains: Vec<_> = supplies.iter().filter(|s| matches!(attr(s, "type"), Some("Mains" | "USB" | "UPS"))).collect();
    let batteries: Vec<_> = supplies.iter().filter(|s| system_battery(s)).collect();
    let statuses: Vec<&str> = batteries.iter().filter_map(|b| attr(b, "status")).collect();
    let charging = statuses.contains(&"Charging");
    let discharging = statuses.contains(&"Discharging");
    let ac_line = if !mains.is_empty() {
        u8::from(mains.iter().any(|m| num(m, "online") == Some(1)))
    } else if batteries.is_empty() {
        1
    } else if discharging {
        0
    } else if charging || statuses.contains(&"Full") {
        1
    } else {
        UNKNOWN
    };
    if batteries.is_empty() {
        return Status {
            ac_line,
            battery_flag: NO_SYSTEM_BATTERY,
            battery_percent: UNKNOWN,
            system_status: 0,
            life_time: UNKNOWN_TIME,
            full_life_time: UNKNOWN_TIME,
        };
    }
    // Energies in µWh and power in µW, or charges in µAh and current in µA.
    let pairs = |now: &str, full: &str, rate: &str| -> Option<(u64, u64, u64)> {
        batteries.iter().try_fold((0u64, 0u64, 0u64), |(n, f, r), b| {
            Some((n + num(b, now)?, f + num(b, full)?, r + num(b, rate).unwrap_or(0)))
        })
    };
    let amounts =
        pairs("energy_now", "energy_full", "power_now").or_else(|| pairs("charge_now", "charge_full", "current_now"));
    let percent = match amounts {
        Some((now, full, _)) if full > 0 => Some((now.saturating_mul(100) / full).min(100) as u8),
        _ => {
            let caps: Vec<u64> = batteries.iter().filter_map(|b| num(b, "capacity")).collect();
            (caps.len() == batteries.len()).then(|| (caps.iter().sum::<u64>() / caps.len() as u64).min(100) as u8)
        }
    };
    let Some(percent) = percent else {
        return Status { ac_line, battery_percent: UNKNOWN, battery_flag: UNKNOWN, ..Status::UNKNOWN };
    };
    let mut flag = 0;
    if percent > 66 {
        flag |= BATTERY_HIGH;
    }
    if percent < 33 {
        flag |= BATTERY_LOW;
    }
    if percent < 5 {
        flag |= BATTERY_CRITICAL;
    }
    if charging {
        flag |= BATTERY_CHARGING;
    }
    let (mut life, mut full_life) = (UNKNOWN_TIME, UNKNOWN_TIME);
    if discharging && ac_line != 1 {
        let reported: Option<u64> = batteries
            .iter()
            .filter_map(|b| num(b, "time_to_empty_now").or_else(|| num(b, "time_to_empty_avg")))
            .reduce(|a, b| a + b);
        let secs = |amount: u64, rate: u64| (rate > 0).then(|| amount.saturating_mul(3600) / rate);
        if let Some((now, full, rate)) = amounts {
            life = reported.or_else(|| secs(now, rate)).map_or(UNKNOWN_TIME, |s| s.min(u64::from(u32::MAX - 1)) as u32);
            full_life = secs(full, rate).map_or(UNKNOWN_TIME, |s| s.min(u64::from(u32::MAX - 1)) as u32);
        } else if let Some(s) = reported {
            life = s.min(u64::from(u32::MAX - 1)) as u32;
        }
    }
    Status {
        ac_line,
        battery_flag: flag,
        battery_percent: percent,
        system_status: 0,
        life_time: life,
        full_life_time: full_life,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supply(attrs: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
        attrs.iter().map(|(n, v)| (*n, (*v).to_owned())).collect()
    }

    #[test]
    fn execution_states_are_per_thread() {
        let mut p = Power::default();
        assert_eq!(p.set(1, ES_CONTINUOUS), Some(ES_CONTINUOUS), "a new thread");
        assert_eq!(p.set(1, ES_CONTINUOUS | ES_DISPLAY_REQUIRED), Some(ES_CONTINUOUS));
        assert!(p.display_required());
        assert_eq!(p.set(1, ES_SYSTEM_REQUIRED), Some(ES_CONTINUOUS | ES_DISPLAY_REQUIRED), "a one-off reset");
        assert_eq!(p.state(1), ES_CONTINUOUS | ES_DISPLAY_REQUIRED);
        assert_eq!(p.state(2), ES_CONTINUOUS, "another thread");
        assert_eq!(p.set(2, ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_AWAYMODE_REQUIRED), Some(ES_CONTINUOUS));
        assert_eq!(p.set(1, ES_CONTINUOUS), Some(ES_CONTINUOUS | ES_DISPLAY_REQUIRED));
        assert!(!p.display_required());
        p.set(1, ES_CONTINUOUS | ES_DISPLAY_REQUIRED);
        p.end_thread(1);
        assert!(!p.display_required());
        assert_eq!(p.state(1), ES_CONTINUOUS);
    }

    #[test]
    fn execution_states_refuse_what_learn_rules_out() {
        let mut p = Power::default();
        p.set(1, ES_CONTINUOUS | ES_DISPLAY_REQUIRED);
        for bad in [ES_USER_PRESENT, ES_CONTINUOUS | ES_USER_PRESENT, ES_AWAYMODE_REQUIRED, 0x8, 0x100, 0x4000_0000] {
            assert_eq!(p.set(1, bad), None, "{bad:#x}");
        }
        assert_eq!(p.state(1), ES_CONTINUOUS | ES_DISPLAY_REQUIRED, "a refused call changes nothing");
        assert_eq!(p.set(1, 0), Some(ES_CONTINUOUS | ES_DISPLAY_REQUIRED), "0 is a reset of nothing");
    }

    #[test]
    fn no_list_is_unknown_and_no_battery_is_a_desktop() {
        assert_eq!(status(None), Status::UNKNOWN);
        let mouse = supply(&[("type", "Battery"), ("scope", "Device"), ("capacity", "40"), ("status", "Discharging")]);
        let s = status(Some(&[mouse]));
        assert_eq!((s.ac_line, s.battery_flag, s.battery_percent), (1, NO_SYSTEM_BATTERY, UNKNOWN));
        assert_eq!((s.life_time, s.full_life_time), (UNKNOWN_TIME, UNKNOWN_TIME));
        let off = supply(&[("type", "Mains"), ("online", "0")]);
        assert_eq!(status(Some(&[off])).ac_line, 0);
    }

    #[test]
    fn a_discharging_laptop() {
        let ac = supply(&[("type", "Mains"), ("online", "0")]);
        let bat = supply(&[
            ("type", "Battery"),
            ("status", "Discharging"),
            ("present", "1"),
            ("capacity", "30"),
            ("energy_now", "15000000"),
            ("energy_full", "50000000"),
            ("power_now", "10000000"),
        ]);
        let s = status(Some(&[ac, bat]));
        assert_eq!(s.ac_line, 0);
        assert_eq!(s.battery_percent, 30);
        assert_eq!(s.battery_flag, BATTERY_LOW);
        assert_eq!(s.life_time, 5400, "15 Wh at 10 W");
        assert_eq!(s.full_life_time, 18000);
        assert_eq!(s.bytes()[..4], [0, 2, 30, 0]);
        assert_eq!(s.bytes()[4..8], 5400u32.to_le_bytes());
    }

    #[test]
    fn charging_and_combined_batteries() {
        let a = supply(&[("type", "Battery"), ("status", "Charging"), ("charge_now", "900"), ("charge_full", "1000")]);
        let b = supply(&[("type", "Battery"), ("status", "Full"), ("charge_now", "1000"), ("charge_full", "1000")]);
        let s = status(Some(&[a, b]));
        assert_eq!((s.ac_line, s.battery_percent, s.battery_flag), (1, 95, BATTERY_HIGH | BATTERY_CHARGING));
        assert_eq!(s.life_time, UNKNOWN_TIME, "on AC");
        let low =
            supply(&[("type", "Battery"), ("status", "Discharging"), ("capacity", "3"), ("time_to_empty_now", "600")]);
        let s = status(Some(&[low]));
        assert_eq!((s.ac_line, s.battery_flag, s.life_time), (0, BATTERY_LOW | BATTERY_CRITICAL, 600));
        let mystery = supply(&[("type", "Battery"), ("status", "Unknown")]);
        let s = status(Some(&[mystery]));
        assert_eq!((s.ac_line, s.battery_flag, s.battery_percent), (UNKNOWN, UNKNOWN, UNKNOWN));
    }
}
