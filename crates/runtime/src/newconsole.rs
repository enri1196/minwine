//! A terminal for new consoles, when the user names one (M9 Task 40 slice
//! 6, D655 item 2), and the relay it runs.
//!
//! A new console (`CREATE_NEW_CONSOLE`, `AllocConsole`) is headless unless
//! the user named a terminal command with `--new-console-terminal` (or
//! `MINWINE_NEW_CONSOLE_TERMINAL`). Then minwine opens an owned PTY whose
//! slave is the console's terminal, binds a Unix socket in a private
//! directory (mode 0700), and runs the command through `/bin/sh -c` with
//! `{}` replaced by `minwine console-relay <socket>`. The relay connects,
//! receives the PTY's master by `SCM_RIGHTS` ([`relay`]) and copies bytes
//! between its own terminal and the master until either side ends.
//! Nothing is launched unless the user set the command; a command that
//! does not start, or a relay that does not connect within
//! [`ACCEPT_WAIT`], leaves the console without a terminal reader (its
//! writes then fail silently, as a headless console's go nowhere).

use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use nt_layer::console::TerminalLauncher;

/// How long a new console's socket waits for the relay.
pub const ACCEPT_WAIT: Duration = Duration::from_secs(30);

/// The message the PTY's master travels with.
const MASTER_MAGIC: &[u8; 8] = b"MWPTYMST";

/// The user's terminal command for new consoles, and the `minwine`
/// executable its relay runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewConsoleTerminal {
    /// The command, `{}` standing for the relay command.
    pub command: String,
    /// The `minwine` executable (`minwine console-relay <socket>`).
    pub minwine: PathBuf,
}

/// `s` quoted for `/bin/sh`.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The command line run for a socket: `{}` replaced by the relay command,
/// which is appended when the command has no `{}`.
pub fn command_line(t: &NewConsoleTerminal, socket: &Path) -> String {
    let relay = format!(
        "{} console-relay {}",
        shell_quote(&t.minwine.to_string_lossy()),
        shell_quote(&socket.to_string_lossy())
    );
    if t.command.contains("{}") { t.command.replace("{}", &relay) } else { format!("{} {relay}", t.command) }
}

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A private directory for one console's socket: under
/// `$XDG_RUNTIME_DIR` (the user's own), else the temporary directory, mode
/// 0700.
fn private_dir() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("minwine-console-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
    Ok(dir)
}

/// Open a terminal for a new console: the PTY's slave, the command running.
pub fn open(t: &NewConsoleTerminal) -> std::io::Result<OwnedFd> {
    let pty = sys::tty::open_pty()?;
    let raw = sys::tty::tcgetattr(pty.slave.as_fd())?.raw_input().raw_output();
    sys::tty::tcsetattr(pty.slave.as_fd(), &raw)?;
    let dir = private_dir()?;
    let socket = dir.join("s");
    let listener = match UnixListener::bind(&socket) {
        Ok(l) => l,
        Err(e) => {
            let _ = std::fs::remove_dir(&dir);
            return Err(e);
        }
    };
    let line = command_line(t, &socket);
    let null = std::fs::File::open("/dev/null")?;
    let plan = sys::process::ExecPlan::new(
        std::ffi::OsStr::new("/bin/sh"),
        &[std::ffi::OsStr::new("sh"), std::ffi::OsStr::new("-c"), std::ffi::OsStr::new(&line)],
        std::env::vars_os().collect::<Vec<_>>().iter().map(|(k, v)| (k.as_os_str(), v.as_os_str())),
        null.as_fd(),
        null.as_fd(),
    )?;
    let spawned = sys::process::spawn(&plan).map_err(|e| match e {
        sys::process::SpawnError::Setup(e) => e,
        sys::process::SpawnError::Exec(errno) => std::io::Error::from_raw_os_error(errno),
    });
    let spawned = match spawned {
        Ok(s) => s,
        Err(e) => {
            let _ = std::fs::remove_file(&socket);
            let _ = std::fs::remove_dir(&dir);
            return Err(e);
        }
    };
    // The command is reaped when it ends; the master goes to its relay.
    let master = pty.master;
    std::thread::Builder::new().name("minwine-newconsole".into()).spawn(move || {
        serve(&listener, master);
        drop(listener);
        let _ = std::fs::remove_file(&socket);
        let _ = std::fs::remove_dir(&dir);
        let _ = sys::process::wait_exit(spawned.pidfd.as_fd(), false, false);
    })?;
    Ok(pty.slave)
}

/// Hand `master` to the first relay that connects within [`ACCEPT_WAIT`].
fn serve(listener: &UnixListener, master: OwnedFd) {
    match sys::tty::wait_readable(listener.as_fd(), ACCEPT_WAIT) {
        Ok(true) => {}
        _ => return,
    }
    if let Ok((stream, _)) = listener.accept() {
        let _ = sys::fd::send_with_fds(stream.as_fd(), MASTER_MAGIC, &[master.as_fd()]);
    }
}

/// The NT layer's launcher for `t`: a failure is logged by `log` and gives
/// a headless console.
pub fn launcher(t: NewConsoleTerminal, log: Arc<dyn Fn(&str) + Send + Sync>) -> TerminalLauncher {
    TerminalLauncher(Arc::new(move || match open(&t) {
        Ok(slave) => Some(slave),
        Err(e) => {
            log(&format!("new console: the terminal command did not start ({e}); the console is headless (D655)"));
            None
        }
    }))
}

/// Receive a console's PTY master from `socket` (connected).
pub fn receive_master(stream: &UnixStream) -> std::io::Result<OwnedFd> {
    let mut buf = [0u8; 16];
    let r = sys::fd::recv_with_fds(stream.as_fd(), &mut buf)?;
    if r.len != MASTER_MAGIC.len() || &buf[..r.len] != MASTER_MAGIC || r.fds.len() != 1 {
        return Err(std::io::Error::other("no console master on the socket"));
    }
    Ok(r.fds.into_iter().next().expect("one descriptor"))
}

/// Copy between (`input`, `output`) and a console's `master` until either
/// side ends; the other relay is then stopped. `minwine console-relay`'s
/// body, on its own terminal (D655 item 2).
pub fn relay_between(
    input: std::os::fd::BorrowedFd<'_>,
    output: std::os::fd::BorrowedFd<'_>,
    master: &OwnedFd,
) -> std::io::Result<()> {
    let stop = sys::notify::wake_eventfd()?;
    let (to_master, stop_a) = (master.try_clone()?, stop.try_clone()?);
    let input = input.try_clone_to_owned()?;
    let t = std::thread::spawn(move || {
        let _ = sys::tty::relay(input.as_fd(), to_master.as_fd(), Some(stop_a.as_fd()));
        let _ = sys::notify::signal(&stop_a);
    });
    let _ = sys::tty::relay(master.as_fd(), output, Some(stop.as_fd()));
    let _ = sys::notify::signal(&stop);
    let _ = t.join();
    Ok(())
}

/// `minwine console-relay <socket>`: connect, receive the master, put this
/// process's terminal (when standard input is one) in raw mode with the
/// master at its size, and copy both ways until either side closes; the
/// terminal's state is put back.
pub fn relay(socket: &Path) -> std::io::Result<()> {
    let stream = UnixStream::connect(socket)?;
    let master = receive_master(&stream)?;
    drop(stream);
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let saved = if sys::tty::isatty(stdin.as_fd()) {
        if let Ok(size) = sys::tty::window_size(stdin.as_fd()) {
            let _ = sys::tty::set_window_size(master.as_fd(), size);
        }
        let saved = sys::tty::SavedTermios::save(stdin.as_fd())?;
        let raw = saved.saved().raw_input().raw_output();
        sys::tty::tcsetattr(stdin.as_fd(), &raw)?;
        Some(saved)
    } else {
        None
    };
    let r = relay_between(stdin.as_fd(), stdout.as_fd(), &master);
    drop(saved);
    r
}

#[cfg(test)]
mod tests;
