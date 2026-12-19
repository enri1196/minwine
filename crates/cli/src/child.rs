//! `minwine-child`: the private application-child entry (M9 Task 14, D278).
//!
//! Not a user command. `CreateProcess` in a minwine process starts it with
//! `clone3` and `execve`: the bootstrap socket (D271) is descriptor 3 and the
//! child's terminal status pipe (the D94 record) is descriptor 4. It takes no
//! arguments, so no user argument can ever be read as a launcher option: the
//! Windows command line travels only in the bootstrap. `minwine run` stays the
//! only user-facing path (D96).

use std::process::ExitCode;

/// The host extensions, as `minwine run` provides them (D837, D1005).
fn provide(id: u32) -> Option<std::sync::Arc<dyn runtime::extension::Extension>> {
    steam::extension::provide(id).or_else(|| media::provide(id))
}

fn main() -> ExitCode {
    if std::env::args_os().len() != 1 {
        eprintln!("minwine-child: private; started only by CreateProcess in a minwine process");
        return ExitCode::from(2);
    }
    let Some(sock) = sys::shm::adopt_fd(3) else {
        eprintln!("minwine-child: no bootstrap descriptor");
        return ExitCode::from(2);
    };
    if let Err(e) = sys::terminal::initialize(Some(4)) {
        eprintln!("minwine-child: the status descriptor: {e}");
        return ExitCode::from(2);
    }
    // The terminal channel kept a close-on-exec duplicate; the original goes,
    // so no grandchild inherits it.
    drop(sys::shm::adopt_fd(4));
    // The new consoles' terminal command, from the creator (D655 item 2);
    // its relay runs the `minwine` beside this entry.
    let entry = std::env::current_exe().ok();
    let terminal = std::env::var(runtime::launch::NEW_CONSOLE_TERMINAL)
        .ok()
        .filter(|c| !c.trim().is_empty())
        .zip(entry.as_ref().map(|e| e.with_file_name("minwine")))
        .map(|(command, minwine)| runtime::newconsole::NewConsoleTerminal { command, minwine });
    match runtime::run_child(sock, entry, terminal, &provide) {
        Ok(code) => {
            let code = sys::terminal::select(sys::terminal::Kind::Guest, code);
            std::process::exit(code as i32)
        }
        Err(e) => {
            sys::terminal::select(sys::terminal::Kind::Startup, e.terminal_status());
            eprintln!("minwine: {e}");
            ExitCode::FAILURE
        }
    }
}
