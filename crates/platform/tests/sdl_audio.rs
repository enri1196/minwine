//! A real-SDL check of the platform's audio part (M9 Task 31, D467, D470):
//! the service's owner on the process's main thread (so no libtest
//! harness) starts SDL's audio through the `Audio(Start)` command, without
//! video, and the endpoint table and its notifications follow a hotplugged
//! sink, a default change, its removal and its return under the same GUID.
//! It runs only when asked (`cargo test -p platform --test sdl_audio --
//! --ignored`) and only inside an owned PipeWire instance: it skips unless
//! `MINWINE_AUDIO_LOOPBACK` names a directory and `XDG_RUNTIME_DIR` is that
//! directory (D470), so it never reaches the user's session. The instance
//! has the null sinks `minwine test sink` and `minwine mic feed` and the
//! loopback source `minwine test mic`. Every wait is bounded.

use std::process::Command as Process;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use platform::audio::{Change, Command as A, Direction, Notification, Snapshot, State, endpoint_guid};
use platform::service::{Client, Command, Owner, Phase, SdlBackend};

const HOTPLUG: &str = "minwine hotplug sink";

type Seen = Arc<Mutex<Vec<Notification>>>;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if !args.iter().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("sdl_audio: skipped (real SDL; run with --ignored)");
        return;
    }
    let owned = std::env::var_os("MINWINE_AUDIO_LOOPBACK");
    let runtime = std::env::var_os("XDG_RUNTIME_DIR");
    match (&owned, &runtime) {
        (Some(o), Some(r)) if !o.is_empty() && o == r && std::path::Path::new(o).is_dir() => {}
        _ => {
            println!(
                "sdl_audio: skipped (needs an owned PipeWire instance: MINWINE_AUDIO_LOOPBACK must name a directory \
                 equal to XDG_RUNTIME_DIR, D470)"
            );
            return;
        }
    }
    let backend = SdlBackend::new().expect("the SDL owner on the main thread");
    let (mut owner, client) = Owner::new(backend);
    let seen: Seen = Arc::default();
    let lost = Arc::new(Mutex::new(false));
    let (c, s, l) = (client.clone(), seen.clone(), lost.clone());
    client.set_audio_waker(Arc::new(move || {
        let d = c.drain_audio_notifications();
        *l.lock().unwrap() |= d.lost;
        s.lock().unwrap().extend(d.notifications);
    }));
    let c = client.clone();
    let worker = std::thread::spawn(move || {
        // The owner must stop whatever happens, or `run` never returns.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| checks(&c, &seen)));
        c.stop();
        if let Err(p) = r {
            std::panic::resume_unwind(p);
        }
    });
    owner.run(|| {});
    worker.join().expect("the checks passed");
    assert_eq!(client.phase(), Phase::Stopped);
    assert!(!*lost.lock().unwrap(), "no notification was dropped");
    println!("sdl_audio: ok");
}

fn checks(c: &Client, seen: &Seen) {
    let start = |name: &str| {
        let command = Command::Audio(A::Start { stream_name: name.into() });
        c.submit(c.generation(), command).unwrap().wait(Duration::from_secs(10))
    };
    let done = start("minwine sdl_audio platform test").expect("SDL audio through PipeWire");
    assert!(done.pumps > 0, "answered after a pump");
    let snap = c.audio_endpoints();
    print_table("at start", &snap);
    assert!(seen.lock().unwrap().is_empty(), "the endpoints present at start queue no notification");
    let find = |snap: &Snapshot, dir: Direction, name: &str| {
        snap.endpoints
            .iter()
            .find(|e| e.direction == dir && e.name == name)
            .unwrap_or_else(|| panic!("no {dir:?} endpoint {name:?}: {snap:?}"))
            .clone()
    };
    for (dir, name) in [
        (Direction::Playback, "minwine test sink"),
        (Direction::Playback, "minwine mic feed"),
        (Direction::Recording, "minwine test mic"),
    ] {
        let e = find(&snap, dir, name);
        assert_eq!((e.state, e.occurrence), (State::Active, 0));
        assert_eq!(e.guid, endpoint_guid(dir, name, 0), "the GUID of D467's canonical name");
        assert!(e.sdl_format.channels > 0 && e.sdl_format.freq > 0, "SDL's choice of format: {e:?}");
    }
    for dir in [Direction::Playback, Direction::Recording] {
        let n = snap.endpoints.iter().filter(|e| e.direction == dir && e.default).count();
        assert_eq!(n, 1, "one {dir:?} default: {snap:?}");
    }
    let first_default = snap.endpoints.iter().find(|e| e.direction == Direction::Playback && e.default).unwrap().guid;
    assert!(snap.generation > 0);
    // Started: a second start answers at once.
    start("again").expect("a second start");

    // A sink is plugged in.
    let hot = endpoint_guid(Direction::Playback, HOTPLUG, 0);
    let create = || {
        tool(&[
            "pw-cli",
            "create-node",
            "adapter",
            "{ factory.name=support.null-audio-sink node.name=minwine-hotplug-sink \
             node.description=\"minwine hotplug sink\" media.class=Audio/Sink audio.position=[FL FR] \
             object.linger=true }",
        ])
    };
    create();
    let added = wait_for(seen, 0, |n| n.change == Change::Added(hot));
    println!("hotplug added: {added:?}");
    let snap = c.audio_endpoints();
    let e = find(&snap, Direction::Playback, HOTPLUG);
    assert_eq!((e.guid, e.state, e.default), (hot, State::Active, false));
    assert!(snap.generation >= added.last().unwrap().generation, "the snapshot is at least that generation");
    assert!(
        added.windows(2).all(|w| w[0].generation < w[1].generation),
        "each notification has its own, rising generation: {added:?}"
    );

    // It becomes the default: SDL raises no event, the pump reads the name.
    let mark = seen.lock().unwrap().len();
    let info = tool(&["pw-cli", "info", "minwine-hotplug-sink"]);
    let id = info
        .lines()
        .find_map(|l| l.trim().strip_prefix("id: "))
        .unwrap_or_else(|| panic!("no id in {info}"))
        .trim()
        .to_string();
    tool(&["wpctl", "set-default", &id]);
    let changed =
        wait_for(seen, mark, |n| n.direction == Direction::Playback && n.change == Change::DefaultChanged(Some(hot)));
    println!("default changed: {changed:?}");
    let snap = c.audio_endpoints();
    assert!(find(&snap, Direction::Playback, HOTPLUG).default);
    assert!(!snap.endpoints.iter().any(|e| e.guid == first_default && e.default), "the old default is not");

    // It goes: absent, kept, and no longer the default.
    let mark = seen.lock().unwrap().len();
    tool(&["pw-cli", "destroy", "minwine-hotplug-sink"]);
    let removed = wait_for(seen, mark, |n| n.change == Change::Removed(hot));
    let removed = wait_for_from(seen, mark, removed.len(), |n| {
        n.direction == Direction::Playback && matches!(n.change, Change::DefaultChanged(g) if g != Some(hot))
    });
    println!("hotplug removed: {removed:?}");
    let snap = c.audio_endpoints();
    print_table("after the removal", &snap);
    let e = find(&snap, Direction::Playback, HOTPLUG);
    assert_eq!((e.guid, e.state, e.default), (hot, State::Absent, false), "absent, kept");
    let count = snap.endpoints.len();

    // It comes back with a new SDL instance id: the same endpoint.
    let mark = seen.lock().unwrap().len();
    create();
    let back = wait_for(seen, mark, |n| n.change == Change::Added(hot));
    println!("hotplug back: {back:?}");
    let snap = c.audio_endpoints();
    print_table("after the return", &snap);
    let e = find(&snap, Direction::Playback, HOTPLUG);
    assert_eq!((e.guid, e.state), (hot, State::Active), "the same GUID, active again");
    assert_eq!(snap.endpoints.len(), count, "no new record");
    tool(&["pw-cli", "destroy", "minwine-hotplug-sink"]);
    let mark = seen.lock().unwrap().len();
    wait_for(seen, mark, |n| n.change == Change::Removed(hot));
}

fn print_table(when: &str, snap: &Snapshot) {
    println!("table {when}: generation {}", snap.generation);
    for e in &snap.endpoints {
        println!(
            "  {:?} {} {:?} occurrence {} {:?}{} SDL's choice {:?}",
            e.direction,
            e.guid,
            e.name,
            e.occurrence,
            e.state,
            if e.default { " default" } else { "" },
            e.sdl_format
        );
    }
}

/// Wait up to 5 s for a notification after the first `from` that matches:
/// the notifications after `from` up to it.
fn wait_for(seen: &Seen, from: usize, found: impl Fn(&Notification) -> bool) -> Vec<Notification> {
    wait_for_from(seen, from, 0, found)
}

/// As [`wait_for`], matching only from `skip` notifications after `from`.
fn wait_for_from(seen: &Seen, from: usize, skip: usize, found: impl Fn(&Notification) -> bool) -> Vec<Notification> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let got: Vec<Notification> = seen.lock().unwrap()[from..].to_vec();
        if let Some(i) = got.iter().skip(skip).position(&found) {
            return got[..=skip + i].to_vec();
        }
        assert!(Instant::now() < end, "the awaited notification did not come: {got:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `pw-cli`/`wpctl` in the owned instance (the environment is inherited),
/// bounded by `timeout`.
fn tool(args: &[&str]) -> String {
    let out = Process::new("timeout").arg("10").args(args).output().expect("run timeout");
    assert!(out.status.success(), "{args:?}: {:?} {}", out.status, String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}
