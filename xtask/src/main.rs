//! `cargo xtask <command>`: project automation. Run `cargo xtask help`.

mod apiref;
mod apisets;
mod bench;
mod checks;
mod collation;
mod compattool;
mod conformance;
mod corpus;
mod coverage;
mod ctype;
mod cxxnames;
mod decisions;
mod defs;
mod delay;
mod deps;
mod desktop;
mod dxvk;
mod faudio;
mod ffmpeg;
mod gamepad_db;
mod guest;
mod hands;
mod idle;
mod ime;
mod keyboard;
mod loopback;
mod m9;
mod m9check;
mod mesa;
mod messages;
mod mono;
mod nvapi;
mod oracle;
mod package;
mod peer;
mod physical;
mod privatesink;
mod probe;
mod rawaddr;
mod serialport;
mod steamcheck;
mod steamgen;
mod sway;
mod target_run;
mod targets;
mod texts;
mod threadcpu;
mod tone;
mod unicode;
mod util;
mod vkd3d;
mod vkgen;
mod wayland;
mod widereturn;
mod windowcases;
mod xfrm;

use std::path::PathBuf;
use std::process::{Command, ExitCode};

use util::Result;

const HELP: &str = "\
cargo xtask <command>

API coverage
  api-status [--check] [--strict] [--write]   coverage report against api/reference (text, or --write api/STATUS.md
                                              and the M9 ledger docs/m9-api-scope.tsv); --check also checks every
                                              tests= reference, docs/abi.md's syscall table and the ledger (D828)
  api-status --list <dll-glob> [--target M4] [--status missing]
                                              one line per function: dll, name, target, status
  api-status --corpus <dir> [--top N]         per-program import coverage + most-needed missing functions
  api-ref import-mingw <mingw-w64 checkout>   regenerate api/reference/exports-x64.tsv
  api-ref import-syscalls <windows-syscalls checkout>
                                              regenerate api/reference/nt-syscalls-x64.tsv
  api-ref import-apiset <apisetschema.dll>    regenerate api/apiset.txt (and the loader's table)
  api-ref import-apiset-observed <stdout>     the same from an m9_version_probe run's in-memory schema
  apiset-table [--check]                      compile api/apiset.txt into crates/rtl/src/apiset_table.rs
  ctype-table [--check]                       compile Windows BMP observations into crates/crt/src/ctype_data.rs
  collation-table [--check]                   compile Windows BMP collation keys (D214)
  xfrm-table [probe-stdout.txt] [--check]      preserve observed wcsxfrm keys (data only)
  keyboard-tables [probe-stdout.txt] [--check] the Windows layouts of crates/keyboard from native run r2 (D407)
  gamepad-db [--check] [--commit <sha> --sha256 <hash>]
                                              the pinned SDL_GameControllerDB's Linux mappings into crates/sys/data (D455)
  message-table [--check]                     the system message texts of crates/win32-messages from the pinned
                                              MicrosoftDocs pages (D1115); downloads them once
  unicode-tables [--check]                    the normalization and IDNA tables of crates/rtl from the
                                              unicode-normalization crate and the pinned RFC 3454 (D1116)
  cxx-names [--check]                         the x86 names of msvcp140's C++ exports, from its exports.def (D1175)
  vk-gen <vk.xml> [--check | --compile <dir>] the Vulkan tables from the pinned registry (D754, D1160);
                                              --compile: the C compiler's x86 and x64 offsets, from the
                                              headers in <dir>, for the test of the layout tables
  steam-gen [--check|--report]                the Steam bridge's tables from api/steam/interfaces.txt (D787); --report
                                              counts its slots per interface and why= class (D1038)
  steam-check [--x86] [--bridge [--only <name>...] | --steam-dll] | --install-script | --descendants
                                              SteamAPI_Init as app 480 under minwine, with the user's Steam (D787);
                                              --x86: the 32-bit program and bridge (D1181); with --steam-dll it loads
                                              Valve's Steam.dll and calls its first exports (D1184);
                                              --bridge asks the bridge itself for every described interface version
                                              and makes a few calls, without a steam_api64.dll (D1039);
                                              --only makes only the calls named (`inventory.*`, D1050);
                                              --install-script: what Steam's install-script step gets (D1611)

Builds
  guest-dlls [--release] [--fill-freed]       build guest-dlls/ into target/guest/system32/, marked as a debug or
                                              release set in target/guest/system32.profile (D821); two cargo
                                              builds, the DLLs that reach cng, then the rest (D976);
                                              --fill-freed: a test set, unmarked, whose heap overwrites freed
                                              memory and ends a process that writes to it (D1406)
  guest-clippy [--target TRIPLE]              clippy -D warnings over guest-dlls/ in the same two runs (D976;
                                              default target x86_64-unknown-linux-gnu)
  guest-progs [name...]                      build tests/guest-progs/*.c, *.cpp, *.def, or only the programs
                                              named (and the DLL of the tests that one links, named too)
  oracle [--wine <path>] [case...]            record golden outputs under Wine
  conformance [--corpus] [--repeat N] [--keep-prefix] [case...]
                                              run the cases under minwine
                                              and compare with the goldens
                                              (--keep-prefix: in the prefix the
                                              case's previous run left)
  bench [--engines minwine,wine,proton] [--wine PATH] [--proton PATH]
        [--warmups N] [--samples N] [workload...]
                                              sample the common workloads under each engine
                                              and report statistics (D99; default minwine,wine,proton;
                                              Wine is the installed build and Proton the pinned one, D101, D102)
  bench --check                              validate the common workload manifest (D91)
  bench --smoke                            validate ready common workloads under minwine, not a comparison
  idle-window [--seconds N] [--samples N]     wakeups and CPU time of an idle program without a window, with one
                                              and with a gamepad (10 s and 3 readings), on a headless sway
  input-delay [--samples N]                   from a key, button or motion to the program's message, on a headless
                                              sway (200 events of each kind)
  scripted-desktop [--repeat N]               type, click, open menus and copy in a guest window on a headless sway,
                                              and check what the program got
  window-cases [--windows own|sdl] [case...]  the conformance cases that need a window, with minwine's windows and
                                              with SDL's, on a headless sway; tests/conformance/window-cases.txt
                                              names those left out, and why
  bench-engines                              download and verify the pinned engines (tests/bench/engines.txt)
  bench-publish [RUN_DIR]                    commit a clean run (default: HEAD's newest) to bench-results

Checks
  check-lints [--list-warnings]               unsafe-code lint levels of every crate; D682's source rules (#[path], raw allocations)
                                              and D688's computed-address rule, whose warnings print as a summary
                                              unless --list-warnings lists each; and that a DLL whose types are done
                                              gained no raw address (D1407, xtask/raw-addresses.txt)
  check-lints --record-raw-addresses [dll...]  lower that file's counts to today's, and add the DLLs named
  decisions [--check|--index]                 validate docs/decisions/ and regenerate its index (claude.md, Decisions)
  check-guest-unsafe                          unsafe confinement in guest DLL sources; #[global_allocator] only in the DLLs that need one (D623, D682, D1490, D1627)
  check-guest-binaries                        imports/exports of built guest DLLs; no `alloc` feature outside
                                              the cng group (D976)
  check-nt-layer-deps                         NT semantics do not depend on the loader or PE parser (D90)
  check-platform-deps                         platform reaches no runtime, NT or guest crate (plan §4)
  fetch-tools                                 download and verify the pinned CMake, SDL3, FAudio, DXVK, vkd3d-proton, DXVK-NVAPI, Mesa and Wine Mono archives (xtask/deps.toml)
  dxvk-stage                                  the pinned DXVK's x64 DLLs, hash-checked, into target/guest/system32 (D762),
                                              the 32-bit ones into target/guest/syswow64 (D1170), its licence into
                                              target/guest/licenses/dxvk (D823)
  vkd3d-stage                                 the pinned vkd3d-proton's x64 DLLs, hash-checked, into target/guest/system32, its licence
                                              into target/guest/licenses/vkd3d-proton (D765; needs dxvk-stage's DXGI)
  nvapi-stage                                 the pinned DXVK-NVAPI's nvapi64.dll, hash-checked, into target/guest/system32, the
                                              32-bit nvapi.dll into target/guest/syswow64 (D1170), its licence into
                                              target/guest/licenses/dxvk-nvapi (D1080; needs both of the above)
  mesa-stage                                  the pinned Mesa's x64 opengl32.dll and libgallium_wgl.dll, hash-checked, into
                                              target/guest/system32, the 32-bit ones into target/guest/syswow64 (D1149), the
                                              licences into target/guest/licenses/mesa (D1087)
  mono-stage                                  the pinned Wine Mono's files, but for the excluded ones, checked, into
                                              target/guest/mono, the licences into target/guest/licenses/wine-mono (D1620)
  nvapi-check                                 DXVK-NVAPI's own unit tests, from the pinned archive, under minwine (D1080; needs
                                              guest-dlls, dxvk-stage and vkd3d-stage, no card, Vulkan driver or display)
  sdl-build                                   build and install the pinned SDL3 into target/deps
  nasm-build                                  build and install the pinned NASM into target/deps
  ffmpeg-build                                build and install the pinned FFmpeg (_minwine shared libraries) into target/deps (after nasm-build)
  faudio-check                                provenance of the FAudio in our xaudio2_9.dll and of the guest XAudio2 DLLs (D552, D1601)
  faudio-tests                                FAudio's own tests/xaudio2.c, unmodified, on SDL's dummy driver (D552, D553)
  m9-host-check [--probe-display] [--probe-audio]
                                              minwine doctor as JSON in target/m9/task-02/host-check.json
  m9-check --profile <name> [--start-compositor] [--allow-physical-desktop]
           [--allow-physical-audio --sink <node> --source <node> [--sink-port P] [--source-port P]]
           [--rehearse] [--evidence <dir>] [case...]
                                              run the M9 cases of one host profile (unit-mock, no-display,
                                              nested-wayland, physical-desktop, controller, audio-loopback,
                                              physical-audio, native-windows); results.json and
                                              environment.json in target/m9/task-05/check/<profile>/;
                                              absent is never a pass; physical-audio joins the user's
                                              PipeWire session only with its flag, and plays
                                              loud only after a quiet probe passed (D529, D530)
  targets [--check] [--tier T] [--status S]   validate and list tests/targets/manifest.txt (plan §5.2)
  targets fetch <id>...|--all                 download and verify the selected targets' pinned files (Task 45)
  targets run <id> --engine minwine|proton [--keep] [--debug|--release] [--case-file F] [--run R] [--proton DIR]
                                              run a target's case in an owned nested cosmic-comp (Task 45),
                                              with the release engine unless --debug (D741); --proton names
                                              a Proton folder instead of the pin; the release engine refuses a
                                              debug, unmarked or changed guest DLL set (D821)
  targets fixtures                            write the generated target fixtures (the SumatraPDF PDFs)
  targets frametimes-compare <runA> <runB>    compare two target runs' frametimes.tsv (MangoHud frame times)
  targets timings-compare <runA> <runB>       compare two target runs' timings.tsv (time marks, D822)
  keys --socket <path> [--pause-ms N] [--hold-ms H] <key>... | --stdin
                                              type key combinations (`[ctrl+|alt+|shift+|super+]key`) through
                                              xtask's virtual keyboard (D734) on the nested compositor at <path>;
                                              refuses the caller's own WAYLAND_DISPLAY socket
  wayland-globals [--socket PATH]             the protocols a compositor offers, and which of those minwine
                                              uses are missing (the session's own compositor by default)
  private-sink --dir DIR [--seconds N]        D470's owned PipeWire instance for a game run (D815): DIR/env joins it,
                                              its default sink is recorded to DIR/sink.wav with DIR/stats.txt;
                                              stops when DIR/stop exists or after N s (600)
  compat-tool install|uninstall|status [--steam-root DIR]
                                              minwine as a Steam compatibility tool (D812): a copy of the release
                                              build in <steam root>/compatibilitytools.d/minwine; restart Steam;
                                              install takes only a release guest DLL set, status names its profile
                                              and commit (D821)
  package [--allow-dirty] [--label NAME | --version VERSION]
                                              a tarball for outside testers (D823): release host binaries and guest DLLs
                                              built with build paths remapped, laid out as compat-tool's folder with a
                                              glibc-checking bin/minwine, README, notices and every third-party licence;
                                              scanned for private values; target/package/minwine-<label>-x86_64.tar.xz
                                              and SHA256SUMS; a dirty tree is refused unless --allow-dirty (`-dirty`);
                                              --version makes a release's version the label (D1055)
  package-check [TARBALL]                     extract a package under target/package-work/check and run its bin/minwine:
                                              --version, hello.exe with a scratch HOME, the 32-bit Direct3D DLLs, Steam's
                                              path verbs from a scratch compatibilitytools.d, the launcher's refusal of an older glibc
  ci [--release] [--without-math-reference]   fmt, clippy, tests, check-lints, check-guest-unsafe,
                                              check-nt-layer-deps, faudio-check, apiset-table --check, api-status --strict;
                                              --release builds clippy and every test in the release profile
                                              (the math-reference tests run once, in release);
                                              --without-math-reference skips the math-reference clippy lint and tests
";

fn report(errs: Vec<String>, what: &str) -> Result<()> {
    if errs.is_empty() {
        println!("{what}: ok");
        Ok(())
    } else {
        for e in &errs {
            eprintln!("error: {e}");
        }
        Err(format!("{what}: {} error(s)", errs.len()))
    }
}

fn take_value(args: &mut Vec<String>, flag: &str) -> Option<String> {
    let i = args.iter().position(|a| a == flag)?;
    args.remove(i);
    (i < args.len()).then(|| args.remove(i))
}

fn take_flag(args: &mut Vec<String>, flag: &str) -> bool {
    match args.iter().position(|a| a == flag) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    }
}

fn no_more(args: &[String]) -> Result<()> {
    if args.is_empty() { Ok(()) } else { Err(format!("unexpected arguments: {args:?}")) }
}

fn api_status(mut args: Vec<String>) -> Result<()> {
    let root = util::root();
    let m = coverage::Model::load(&root)?;
    if let Some(dir) = take_value(&mut args, "--corpus") {
        let top = take_value(&mut args, "--top").map(|t| t.parse().map_err(|_| "bad --top")).transpose()?.unwrap_or(30);
        no_more(&args)?;
        print!("{}", coverage::corpus(&m, &PathBuf::from(dir), top)?);
        return Ok(());
    }
    if let Some(dll) = take_value(&mut args, "--list") {
        let target = take_value(&mut args, "--target");
        let status = take_value(&mut args, "--status");
        no_more(&args)?;
        print!("{}", coverage::list(&m, &dll, target.as_deref(), status.as_deref())?);
        return Ok(());
    }
    let check = take_flag(&mut args, "--check");
    let strict = take_flag(&mut args, "--strict");
    let write = take_flag(&mut args, "--write");
    no_more(&args)?;
    if check || strict {
        // D828: the tests= references, docs/abi.md's syscall table and the
        // generated M9 ledger are checked with the model.
        let mut errs = coverage::check(&m, strict);
        errs.extend(coverage::check_test_refs(&m, &root));
        errs.extend(coverage::check_syscall_table(&root));
        errs.extend(coverage::check_ledger(&m, &root));
        report(errs, if strict { "api-status --strict" } else { "api-status --check" })?;
        let md = coverage::render_markdown(&m);
        let current = util::read(&root.join(coverage::STATUS_MD)).unwrap_or_default();
        if md != current {
            return Err(format!("{} is out of date: run `cargo xtask api-status --write`", coverage::STATUS_MD));
        }
        println!("{}", coverage::status_counts(&m));
        return Ok(());
    }
    if write {
        util::write(&root.join(coverage::STATUS_MD), &coverage::render_markdown(&m))?;
        println!("wrote {}", coverage::STATUS_MD);
        util::write(&root.join(coverage::LEDGER), &coverage::ledger(&m, &root)?)?;
        println!("wrote {}", coverage::LEDGER);
    } else {
        print!("{}", coverage::render_text(&m));
    }
    Ok(())
}

fn ci(release: bool, without_math_reference: bool) -> Result<()> {
    let root = util::root();
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    // `--release`: clippy and the tests build in the release profile; the
    // flag goes right after the subcommand of every cargo call but fmt's.
    let c = |args: &[&str]| {
        let mut cmd = Command::new(&cargo);
        cmd.current_dir(&root).arg(args[0]);
        if release && args[0] != "fmt" && !args.contains(&"--release") {
            cmd.arg("--release");
        }
        cmd.args(&args[1..]);
        util::run(&mut cmd)
    };
    c(&["fmt", "--all", "--", "--check"])?;
    if without_math_reference {
        // Skips the math-reference feature: its clippy lint and its two math_reference test runs.
        c(&["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"])?;
        c(&["test", "--workspace"])?;
    } else {
        c(&["clippy", "--workspace", "--all-targets", "--features", "crt/math-reference", "--", "-D", "warnings"])?;
        c(&["test", "--workspace"])?;
        // In release the debug-profile run below would build release too and
        // repeat the release run after it, so it runs only without the flag.
        if !release {
            c(&[
                "test",
                "-p",
                "crt",
                "--features",
                "math-reference",
                "--test",
                "math_reference",
                "--",
                "--test-threads=1",
            ])?;
        }
        c(&[
            "test",
            "-p",
            "crt",
            "--release",
            "--features",
            "math-reference",
            "--test",
            "math_reference",
            "--",
            "--test-threads=1",
        ])?;
    }
    report(checks::lints(&root, false), "check-lints")?;
    decisions::run(&root, &[])?;
    report(checks::guest_unsafe(&root), "check-guest-unsafe")?;
    report(checks::nt_layer_deps(&root), "check-nt-layer-deps")?;
    report(checks::platform_deps(&root), "check-platform-deps")?;
    report(faudio::check(&root)?, "faudio-check")?;
    bench::check(&root)?;
    targets::run(&root, &["--check".to_string()])?;
    apisets::check(&root)?;
    ctype::check(&root)?;
    collation::run(&root, true)?;
    xfrm::run(&root, xfrm::INPUT, true)?;
    keyboard::run(&root, keyboard::INPUT, true)?;
    api_status(vec!["--strict".into()])
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let cmd = args.remove(0);
    let root = util::root();
    let r = match cmd.as_str() {
        "help" | "-h" | "--help" => {
            print!("{HELP}");
            Ok(())
        }
        "api-status" => api_status(args),
        "decisions" => decisions::run(&root, &args),
        "api-ref" => match args.as_slice() {
            [sub, path] if sub == "import-mingw" => apiref::import_mingw(&PathBuf::from(path)),
            [sub, path] if sub == "import-syscalls" => apiref::import_syscalls(&PathBuf::from(path)),
            [sub, path] if sub == "import-apiset" => {
                apiref::import_apiset(&PathBuf::from(path)).and_then(|()| apisets::write(&root))
            }
            [sub, path] if sub == "import-apiset-observed" => {
                apiref::import_apiset_observed(&PathBuf::from(path)).and_then(|()| apisets::write(&root))
            }
            _ => Err("usage: api-ref import-mingw|import-syscalls <checkout> | import-apiset <apisetschema.dll> \
                      | import-apiset-observed <m9_version_probe stdout>"
                .into()),
        },
        "guest-dlls" => {
            let release = take_flag(&mut args, "--release");
            let build = if take_flag(&mut args, "--fill-freed") { guest::build_filled_dlls } else { guest::build_dlls };
            no_more(&args).and_then(|()| build(&root, release))
        }
        "guest-clippy" => {
            let target = take_value(&mut args, "--target").unwrap_or_else(|| "x86_64-unknown-linux-gnu".into());
            no_more(&args).and_then(|()| guest::clippy(&root, &target))
        }
        "guest-progs" => guest::build_progs(&root, &args).map(|_| ()),
        "oracle" => {
            let wine = take_value(&mut args, "--wine");
            oracle::run(&root, wine, &args)
        }
        "conformance" => {
            let corpus = take_flag(&mut args, "--corpus");
            let keep_prefix = take_flag(&mut args, "--keep-prefix");
            let repeat = take_value(&mut args, "--repeat")
                .map_or(Ok(1), |n| n.parse::<u32>().map_err(|_| format!("--repeat takes a number, not {n:?}")));
            if args.iter().any(|a| a.starts_with("--")) {
                Err(format!("unknown conformance option: {args:?}"))
            } else {
                repeat.and_then(|r| conformance::run(&root, r, &args, corpus, keep_prefix))
            }
        }
        "bench" => {
            let check = take_flag(&mut args, "--check");
            let smoke = take_flag(&mut args, "--smoke");
            if check {
                if smoke {
                    Err("bench --check and --smoke are separate modes".into())
                } else {
                    no_more(&args).and_then(|()| bench::check(&root))
                }
            } else if smoke {
                no_more(&args).and_then(|()| bench::smoke(&root))
            } else {
                let number = |args: &mut Vec<String>, flag: &str| -> Result<Option<u32>> {
                    take_value(args, flag)
                        .map(|v| v.parse().map_err(|_| format!("{flag} needs a number, not {v:?}")))
                        .transpose()
                };
                let engines = take_value(&mut args, "--engines").unwrap_or_else(|| "minwine,wine,proton".into());
                let wine = take_value(&mut args, "--wine");
                let proton = take_value(&mut args, "--proton");
                number(&mut args, "--warmups").and_then(|warmups| {
                    let samples = number(&mut args, "--samples")?;
                    if let Some(a) = args.iter().find(|a| a.starts_with('-')) {
                        return Err(format!("unknown bench option {a:?}"));
                    }
                    let engines = engines.split(',').map(str::to_string).collect();
                    bench::compare(&root, bench::Options { engines, wine, proton, warmups, samples, only: args })
                })
            }
        }
        "idle-window" => {
            let number = |args: &mut Vec<String>, flag: &str, default: u32| match take_value(args, flag) {
                Some(v) => v.parse().map_err(|_| format!("{flag} needs a number, not {v:?}")),
                None => Ok(default),
            };
            number(&mut args, "--seconds", 10).and_then(|seconds| {
                let samples = number(&mut args, "--samples", 3)?;
                no_more(&args)?;
                idle::run(&root, &idle::Options { seconds, samples })
            })
        }
        "input-delay" => {
            let samples = match take_value(&mut args, "--samples") {
                Some(v) => v.parse().map_err(|_| format!("--samples needs a number, not {v:?}")),
                None => Ok(200),
            };
            no_more(&args).and(samples).and_then(|samples| delay::run(&root, samples))
        }
        "scripted-desktop" => {
            let repeat = match take_value(&mut args, "--repeat") {
                Some(v) => v.parse().map_err(|_| format!("--repeat needs a number, not {v:?}")),
                None => Ok(1),
            };
            no_more(&args).and(repeat).and_then(|repeat| desktop::run(&root, repeat))
        }
        "window-cases" => {
            let windows = take_value(&mut args, "--windows");
            windowcases::run(&root, windows.as_deref(), &args)
        }
        "bench-engines" => no_more(&args).and_then(|()| bench::fetch_engines(&root)),
        "bench-publish" => match args.as_slice() {
            [] => bench::publish(&root, None),
            [run] if !run.starts_with('-') => bench::publish(&root, Some(run.into())),
            _ => Err(format!("usage: bench-publish [RUN_DIR], not {args:?}")),
        },
        "apiset-table" => {
            let check = take_flag(&mut args, "--check");
            no_more(&args).and_then(|()| if check { apisets::check(&root) } else { apisets::write(&root) })
        }
        "collation-table" => {
            let check = take_flag(&mut args, "--check");
            no_more(&args).and_then(|()| collation::run(&root, check))
        }
        "ctype-table" => {
            let check = take_flag(&mut args, "--check");
            no_more(&args).and_then(|()| if check { ctype::check(&root) } else { ctype::write(&root) })
        }
        "keyboard-tables" => {
            let check = take_flag(&mut args, "--check");
            match args.as_slice() {
                [] => keyboard::run(&root, keyboard::INPUT, check),
                [input] if !input.starts_with('-') => keyboard::run(&root, input, check),
                _ => Err(format!("usage: keyboard-tables [probe-stdout.txt] [--check], not {args:?}")),
            }
        }
        "xfrm-table" => {
            let check = take_flag(&mut args, "--check");
            match args.as_slice() {
                [] => xfrm::run(&root, xfrm::INPUT, check),
                [input] if !input.starts_with('-') => xfrm::run(&root, input, check),
                _ => Err(format!("usage: xfrm-table [probe-stdout.txt] [--check], not {args:?}")),
            }
        }
        "fetch-tools" => no_more(&args).and_then(|()| m9::fetch_tools(&root)),
        "dxvk-stage" => no_more(&args).and_then(|()| dxvk::stage(&root)),
        "vkd3d-stage" => no_more(&args).and_then(|()| vkd3d::stage(&root)),
        "nvapi-stage" => no_more(&args).and_then(|()| nvapi::stage(&root)),
        "mesa-stage" => no_more(&args).and_then(|()| mesa::stage(&root)),
        "mono-stage" => no_more(&args).and_then(|()| mono::stage(&root)),
        "nvapi-check" => no_more(&args).and_then(|()| nvapi::check(&root)),
        "gamepad-db" => gamepad_db::run(&root, &args),
        "message-table" => {
            let check = take_flag(&mut args, "--check");
            no_more(&args).and_then(|()| messages::run(&root, check))
        }
        "unicode-tables" => {
            let check = take_flag(&mut args, "--check");
            no_more(&args).and_then(|()| unicode::run(&root, check))
        }
        "cxx-names" => {
            let check = take_flag(&mut args, "--check");
            no_more(&args).and_then(|()| cxxnames::run(&root, check))
        }
        "vk-gen" => vkgen::run(&root, &args),
        "steam-gen" => steamgen::run(&root, &args),
        "steam-check" => steamcheck::run(&root, &args),
        "m9-host-check" => m9::host_check(&root, &args),
        "m9-check" => m9check::run(&root, &args),
        "targets" => targets::run(&root, &args),
        "keys" => wayland::keys_command(&args),
        "wayland-globals" => {
            let socket = take_value(&mut args, "--socket");
            no_more(&args).and_then(|()| wayland::globals_command(socket))
        }
        "compat-tool" => compattool::run(&root, &args),
        "package" => package::run(&root, &args),
        "package-check" => package::check(&root, &args),
        "private-sink" => privatesink::run(&args),
        "sdl-build" => no_more(&args).and_then(|()| m9::sdl_build(&root)),
        "nasm-build" => no_more(&args).and_then(|()| ffmpeg::nasm_build(&root)),
        "ffmpeg-build" => no_more(&args).and_then(|()| ffmpeg::ffmpeg_build(&root)),
        "faudio-check" => no_more(&args).and_then(|()| faudio::check(&root)).and_then(|e| report(e, "faudio-check")),
        "faudio-tests" => no_more(&args).and_then(|()| faudio::run_tests(&root)),
        "check-platform-deps" => {
            no_more(&args).and_then(|()| report(checks::platform_deps(&root), "check-platform-deps"))
        }
        "check-nt-layer-deps" => {
            no_more(&args).and_then(|()| report(checks::nt_layer_deps(&root), "check-nt-layer-deps"))
        }
        "check-lints" => {
            if take_flag(&mut args, "--record-raw-addresses") {
                return finish(rawaddr::record(&root, &args));
            }
            let list = take_flag(&mut args, "--list-warnings");
            no_more(&args).and_then(|()| report(checks::lints(&root, list), "check-lints"))
        }
        "check-guest-unsafe" => no_more(&args).and_then(|()| report(checks::guest_unsafe(&root), "check-guest-unsafe")),
        "check-guest-binaries" => {
            no_more(&args).and_then(|()| checks::guest_binaries(&root)).and_then(|e| report(e, "check-guest-binaries"))
        }
        "ci" => {
            let release = take_flag(&mut args, "--release");
            let without_math_reference = take_flag(&mut args, "--without-math-reference");
            no_more(&args).and_then(|()| ci(release, without_math_reference))
        }
        other => Err(format!("unknown command {other:?}; see `cargo xtask help`")),
    };
    finish(r)
}

fn finish(r: Result<()>) -> ExitCode {
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::FAILURE
        }
    }
}
