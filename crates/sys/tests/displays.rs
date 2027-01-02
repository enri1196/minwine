//! minwine's own list of monitors against SDL's (task T09 of
//! `docs/plans/wayland-without-sdl-tasks.md`), on a headless sway of the
//! test's own: one and two of them, scaled and turned, plugged in and out.
//! A window of our own shows meanwhile and outlives every change (D1100).
//! Without sway on `PATH` it says so and passes.
//!
//! SDL runs on the process's main thread only, hence no test harness.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sys::window::{DisplayInfo, Presented, WindowEvent};

/// Set for the process that compares, which is this program again: SDL reads
/// the display's name from its environment. `start` compares once, `steps`
/// makes the changes of [`STEPS`] too.
const INSIDE: &str = "MINWINE_TEST_DISPLAYS";
const LIMIT: Duration = Duration::from_secs(10);

const ONE: &str = "xwayland disable\noutput HEADLESS-1 mode 1920x1080@60Hz position 0 0 scale 1\n";
/// The likely primary is not the first by place.
const TWO: &str = "xwayland disable\noutput HEADLESS-1 mode 1920x1080@60Hz position 0 0 scale 1\n\
                   output HEADLESS-2 mode 3840x2160@60Hz position 1920 0 scale 1.5\n";

/// What is changed, and how many monitors there are then.
const STEPS: [(&str, usize); 7] = [
    ("output HEADLESS-1 scale 1.25", 1),
    ("create_output", 2),
    ("output HEADLESS-2 mode 2560x1440@144Hz position 1536 0 scale 1", 2),
    ("output HEADLESS-2 scale 2", 2),
    ("output HEADLESS-2 transform 90", 2),
    ("output HEADLESS-2 unplug", 1),
    ("output HEADLESS-1 scale 1.5 position 100 50", 1),
];

struct Sway(Child);

impl Drop for Sway {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(start.elapsed() < LIMIT, "{what}: not within {} s", LIMIT.as_secs());
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn main() {
    if let Some(what) = std::env::var_os(INSIDE) {
        return compare(if what == "steps" { &STEPS } else { &[] });
    }
    let on_path =
        |n: &str| std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|d| d.join(n).is_file());
    if !on_path("sway") || !on_path("swaymsg") {
        println!("displays: skipped, there is no sway");
        return;
    }
    for (outputs, config, what) in [("1", ONE, "steps"), ("2", TWO, "start")] {
        let dir = std::env::temp_dir().join(format!("minwine-displays-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        let passed = outside(&dir, outputs, config, what);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(passed, "the two lists differ");
    }
}

/// Start sway in `dir` with `outputs` monitors, and the comparison in it.
fn outside(dir: &Path, outputs: &str, config: &str, what: &str) -> bool {
    std::fs::write(dir.join("config"), config).unwrap();
    let sway = Command::new("sway")
        .arg("-c")
        .arg(dir.join("config"))
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .env("XDG_RUNTIME_DIR", dir)
        .env("WLR_BACKENDS", "headless")
        .env("WLR_HEADLESS_OUTPUTS", outputs)
        .env("WLR_RENDERER", "pixman")
        .env("WLR_LIBINPUT_NO_DEVICES", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let _sway = Sway(sway);
    let named = |start: &str| {
        let names = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap());
        let mut found = names.filter(|n| n.starts_with(start) && !n.ends_with(".lock"));
        found.next()
    };
    let (display, control) = wait("sway's sockets", || Some((named("wayland-")?, named("sway-ipc")?)));
    let status = Command::new(std::env::current_exe().unwrap())
        .env(INSIDE, what)
        .env("XDG_RUNTIME_DIR", dir)
        .env("WAYLAND_DISPLAY", display)
        .env("SWAYSOCK", dir.join(control))
        .status()
        .unwrap();
    status.success()
}

/// Each monitor without its number, which is the backend's own.
fn plain(v: &[DisplayInfo]) -> Vec<DisplayInfo> {
    v.iter().map(|d| DisplayInfo { id: 0, ..d.clone() }).collect()
}

/// Show a grey frame of the window's size.
fn draw(own: &mut sys::wayland::Owner, id: u64) -> Presented {
    let [_, _, _, _, width, height, _] = own.window_place(id).unwrap();
    let pixels = vec![0x80; (width * height * 4) as usize];
    own.present(id, width as u32, height as u32, &pixels, [0, 0, width, height], false, false).unwrap()
}

fn compare(steps: &[(&str, usize)]) {
    let mut sdl = sys::sdl::Owner::new().unwrap();
    let mut own = sys::wayland::Owner::new();
    let first = own.displays().unwrap();
    assert_eq!(plain(&first), plain(&sdl.displays().unwrap()), "at the start");
    println!("at the start: {first:?}");
    const WINDOW: u64 = 7;
    own.create_window(WINDOW, "monitors", 640, 480, true, false).unwrap();
    assert_eq!(draw(&mut own, WINDOW), Presented::Skipped, "a hidden window has no picture");
    own.show_window(WINDOW, true, true).unwrap();
    assert_eq!(draw(&mut own, WINDOW), Presented::Shown);
    for &(command, count) in steps {
        let before = own.displays().unwrap();
        let out = Command::new("swaymsg").arg(command).output().unwrap();
        assert!(out.status.success(), "{command}: {}", String::from_utf8_lossy(&out.stdout));
        // The change is told, then both agree.
        let mut told = None;
        let mut last = Vec::new();
        let mut agreed = |told: &mut Option<Vec<DisplayInfo>>, last: &mut Vec<_>| {
            sdl.pump();
            own.pump();
            for e in own.drain_window_events() {
                if let WindowEvent::Displays(v) = e {
                    *told = Some(v);
                }
            }
            *last = vec![own.displays().unwrap(), sdl.displays().unwrap()];
            (told.is_some() && *told != Some(before.clone()) && last[0].len() == count)
                .then_some(())
                .filter(|()| plain(&last[0]) == plain(&last[1]))
        };
        let start = Instant::now();
        while agreed(&mut told, &mut last).is_none() {
            assert!(start.elapsed() < LIMIT, "{command}:\n own {:?}\n SDL {:?}\n told {told:?}", last[0], last[1]);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(told.as_ref(), Some(&last[0]), "{command}: what was told is what is");
        println!("{command}: {:?}", last[0]);
        // The window has a size, a monitor and that monitor's scale, and is
        // drawn again.
        loop {
            let [on, scale, width, height, pixels, ..] = own.window_place(WINDOW).unwrap();
            let on = own.displays().unwrap().into_iter().find(|d| d.id as i32 == on);
            if on.is_some_and(|d| d.scale_milli == scale as u32) && draw(&mut own, WINDOW) == Presented::Shown {
                assert!(width > 640 && height > 480, "{command}: a tile of {width}x{height}");
                assert_eq!(
                    pixels,
                    (f64::from(width * scale) / 1000.0).round() as i32,
                    "{command}: a pixel for a pixel"
                );
                break;
            }
            assert!(start.elapsed() < LIMIT, "{command}: the window is not drawn at its monitor's scale, but {scale}");
            std::thread::sleep(Duration::from_millis(10));
            own.pump();
        }
        // A monitor that stays keeps its number.
        assert_eq!(last[0][0].id, before[0].id, "{command}");
    }
    own.destroy_window(WINDOW);
    assert!(own.window_place(WINDOW).is_err());
    own.shutdown();
    sdl.shutdown();
}
