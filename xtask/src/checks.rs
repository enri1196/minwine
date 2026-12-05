//! Static repository checks run in CI.

use std::collections::BTreeSet;
use std::path::Path;

use crate::defs;
use crate::util::{self, Result};

/// Plan §3: every host crate except `sys` uses the workspace lints
/// (`unsafe_code = "forbid"`), and so does every guest DLL crate (the guest
/// workspace has its own lint table). `sys` must not.
///
/// A warning rule prints one summary line; `list_warnings` prints each
/// warning instead.
pub fn lints(root: &Path, list_warnings: bool) -> Vec<String> {
    let mut errs = Vec::new();
    let mut manifests = vec![root.join("xtask/Cargo.toml")];
    for dir in ["crates", "guest-dlls"] {
        if let Ok(rd) = std::fs::read_dir(root.join(dir)) {
            let mut v: Vec<_> = rd.flatten().map(|e| e.path().join("Cargo.toml")).filter(|p| p.is_file()).collect();
            v.sort();
            manifests.extend(v);
        }
    }
    for m in manifests {
        let Ok(text) = util::read(&m) else { continue };
        let uses_workspace =
            text.lines().map(str::trim).collect::<Vec<_>>().windows(2).any(|w| w == ["[lints]", "workspace = true"]);
        let is_sys = m.parent().is_some_and(|p| p.ends_with("crates/sys"));
        if is_sys {
            if uses_workspace {
                errs.push(format!("{}: sys must not inherit unsafe_code = forbid", m.display()));
            }
            if !text.contains("undocumented_unsafe_blocks = \"deny\"") {
                errs.push(format!("{}: sys must deny clippy::undocumented_unsafe_blocks", m.display()));
            }
        } else if !uses_workspace {
            errs.push(format!("{}: missing `[lints]\\nworkspace = true`", m.display()));
        }
    }
    errs.extend(source_findings(root, &SOURCE_RULES, list_warnings));
    errs
}

/// The errors of `rules`. Each rule's warnings print as one summary line,
/// or one line each with `list_warnings`.
fn source_findings(root: &Path, rules: &[SourceRule], list_warnings: bool) -> Vec<String> {
    let mut errs = Vec::new();
    for rule in rules {
        let mut warnings = Vec::new();
        for (rel, finding) in rule.findings(root) {
            if rule.denies(&rel) {
                errs.push(finding);
            } else {
                warnings.push((rel, finding));
            }
        }
        if list_warnings {
            warnings.iter().for_each(|(_, w)| eprintln!("warning: {w}"));
        } else if !warnings.is_empty() {
            let files = warnings.iter().map(|(rel, _)| rel).collect::<BTreeSet<_>>().len();
            let guest = warnings.iter().filter(|(rel, _)| rel.starts_with("guest-dlls/")).count();
            eprintln!(
                "warning: {}: {} finding(s) in {files} file(s) (guest-dlls {guest}, crates {}); \
                 `cargo xtask check-lints --list-warnings` lists them",
                rule.name,
                warnings.len(),
                warnings.len() - guest
            );
        }
    }
    errs
}

/// A line-based rule over the Rust sources of `guest-dlls/` and `crates/`.
struct SourceRule {
    /// The rule's name in the warning summary.
    name: &'static str,
    /// Whether a finding fails `check-lints` or only warns (D682 item 7: a
    /// rule warns until the step that removes its last violation).
    deny: bool,
    /// Files where a finding is an error although the rule warns elsewhere
    /// (D688 rule 13: a rule becomes an error file by file).
    deny_in: &'static [&'static str],
    /// The finding on a line of code (comments stripped), if any.
    check: fn(rel: &str, code: &str) -> Option<String>,
}

impl SourceRule {
    /// Whether a finding in `rel` is an error.
    fn denies(&self, rel: &str) -> bool {
        self.deny || self.deny_in.contains(&rel)
    }

    /// Each finding, with the file it is in.
    fn findings(&self, root: &Path) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for dir in ["guest-dlls", "crates"] {
            let mut files: Vec<_> =
                util::walk(&root.join(dir)).into_iter().filter(|p| p.extension().is_some_and(|e| e == "rs")).collect();
            files.sort();
            for p in files {
                let Ok(text) = util::read(&p) else { continue };
                let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                for (i, line) in text.lines().enumerate() {
                    let code = line.split("//").next().unwrap_or("");
                    if let Some(f) = (self.check)(&rel, code) {
                        out.push((rel.clone(), format!("{rel}:{}: {f}", i + 1)));
                    }
                }
            }
        }
        out
    }
}

/// D682's source rules, in the order of the plan's steps, then D688's.
const SOURCE_RULES: [SourceRule; 3] = [
    SourceRule { name: "path-outside-crate", deny: true, deny_in: &[], check: path_outside_crate },
    SourceRule { name: "raw-allocation", deny: true, deny_in: &[], check: raw_allocation },
    SourceRule { name: "computed-address", deny: false, deny_in: &COMPUTED_ADDRESS_DENIED, check: computed_address },
];

/// D682 item 5: a `#[path]` that leaves its own crate shares source by
/// copying it; shared code is a crate. A sibling file of the same crate
/// (test modules, generated tables) is not sharing.
fn path_outside_crate(_rel: &str, code: &str) -> Option<String> {
    let at = code.find("#[path")?;
    let value = code[at..].split('"').nth(1).unwrap_or("");
    value.split(['/', '\\']).any(|c| c == "..").then(|| {
        format!("`#[path = \"{value}\"]` shares source across crates; depend on a crate instead (D682 item 5)")
    })
}

/// The allocation functions of D682 item 7, matched as a call (`Name(`)
/// that is not the function's own definition or declaration. A name
/// ending in `*` matches every name with that prefix.
const RAW_ALLOCATIONS: [&str; 22] = [
    "RtlAllocateHeap",
    "RtlReAllocateHeap",
    "RtlFreeHeap",
    "HeapAlloc",
    "HeapReAlloc",
    "HeapFree",
    "LocalAlloc",
    "LocalReAlloc",
    "LocalFree",
    "GlobalAlloc",
    "GlobalReAlloc",
    "GlobalFree",
    "CoTaskMemAlloc",
    "CoTaskMemRealloc",
    "CoTaskMemFree",
    "SysAllocString*",
    "SysReAllocString*",
    "SysFreeString",
    "VirtualAlloc",
    "VirtualFree",
    "NtAllocateVirtualMemory",
    "NtFreeVirtualMemory",
];

/// Where those calls belong (D682 item 7): the owner types, and the
/// allocator implementations, which are those functions.
const RAW_ALLOCATION_HOMES: [&str; 8] = [
    "guest-dlls/guest-common/src/heap.rs",
    "guest-dlls/ntdll/src/heap.rs",
    "guest-dlls/ntdll/src/stubs.rs",
    "guest-dlls/kernelbase/src/memory.rs",
    "guest-dlls/ucrtbase/src/heap.rs",
    "guest-dlls/msvcrt/src/heap.rs",
    "guest-dlls/combase/src/memory.rs",
    "guest-dlls/oleaut32/src/bstr.rs",
];

/// D682 items 1 and 7: a raw allocation call outside its homes.
fn raw_allocation(rel: &str, code: &str) -> Option<String> {
    if !rel.starts_with("guest-dlls/") || rel.ends_with("/imports.rs") || RAW_ALLOCATION_HOMES.contains(&rel) {
        return None;
    }
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut rest = code;
    while let Some(i) = rest.find(|c: char| c.is_ascii_uppercase()) {
        let before = &code[..code.len() - rest.len() + i];
        let tail = &rest[i..];
        let len = tail.find(|c: char| !ident(c)).unwrap_or(tail.len());
        let (name, after) = tail.split_at(len);
        rest = after;
        let word_start = !before.ends_with(ident);
        let called = after.starts_with('(');
        let defined = before.trim_end().ends_with("fn");
        let listed =
            RAW_ALLOCATIONS.iter().any(|r| r.strip_suffix('*').map_or(*r == name, |prefix| name.starts_with(prefix)));
        if word_start && called && !defined && listed {
            return Some(format!(
                "raw allocation call `{name}` outside guest-common::heap and the allocator implementations (D682 item 7)"
            ));
        }
    }
    None
}

/// D688 rule 13: the files where a computed-address access is an error. A
/// file joins when its area's unit removes its last one.
const COMPUTED_ADDRESS_DENIED: [&str; 402] = [
    // Unit U1: the public `lconv` through `GuestPtr<Lconv>`.
    "guest-dlls/guest-common/src/locale.rs",
    // §D unit 1: ntdll strings and conversions through `GuestPtr`/`GuestSlice`.
    "guest-dlls/ntdll/src/convert.rs",
    "guest-dlls/ntdll/src/message.rs",
    "guest-dlls/ntdll/src/misc.rs",
    "guest-dlls/ntdll/src/path.rs",
    "guest-dlls/ntdll/src/strings.rs",
    // §D unit 2 with §G unit 1: the PE headers through `pe_core::image`'s view.
    "crates/crt/src/cxxeh/mod.rs",
    "crates/pe-core/src/image.rs",
    "crates/pe-core/src/resource_file.rs",
    // §D unit 4 (D689): the activation-context and thread-creation structs.
    "crates/nt-types/src/abi/actctx.rs",
    "crates/nt-types/src/abi/actctx/tests.rs",
    // §D unit 5: ntdll's small ABI (TLS bitmaps, version, CONTEXT_EX,
    // SLIST_HEADER, the UI-language blocks, the delay-load name and MBI).
    "crates/nt-types/src/abi/registry.rs",
    "crates/nt-types/src/abi/rtl.rs",
    "guest-dlls/ntdll/src/delayload.rs",
    "guest-dlls/ntdll/src/slist.rs",
    "guest-dlls/ntdll/src/uilang.rs",
    // §D unit 6: the CRTs' lock tables of `CriticalSectionStorage`.
    "guest-dlls/msvcp140/src/lock.rs",
    "guest-dlls/msvcrt/src/lock.rs",
    // §D unit 7: the exception records, dispatcher context, extended
    // context and the `CONTEXT` on `nt_types::abi`'s structs.
    "crates/nt-types/src/abi/except.rs",
    "guest-dlls/ntdll/src/stubs.rs",
    "guest-dlls/ntdll/src/xstate.rs",
    // §D unit 8: the dynamic function tables on `DynamicFunctionTable`.
    "guest-dlls/ntdll/src/functable.rs",
    // §D unit 9 (D690): C++ EH on `ExceptionRecord`, `DispatcherContext`
    // and `crt::abi`'s thread block, consolidation parameters, catch
    // record and `StdExceptionData`.
    "crates/crt/src/abi.rs",
    "crates/crt/src/cxxeh/chain.rs",
    "guest-dlls/vcruntime140/src/state.rs",
    "guest-dlls/vcruntime140/src/std.rs",
    "guest-dlls/vcruntime140/src/throw.rs",
    "guest-dlls/vcruntime140_1/src/lib.rs",
    // §D unit 10 (D691): the thread pool and timer queues on `TpObject`
    // and their private structs, kernelbase's wrappers included.
    "guest-dlls/guest-common/src/pool.rs",
    "guest-dlls/kernelbase/src/pool.rs",
    "guest-dlls/ntdll/src/pool.rs",
    "guest-dlls/ntdll/src/tqueue.rs",
    // §D unit 11: the FLS arrays on `FlsArray`.
    "guest-dlls/ntdll/src/fls.rs",
    // §C unit 2: the named-pipe control buffers, and `OVERLAPPED` in
    // kernelbase's directory notifications.
    "crates/nt-types/src/abi/file.rs",
    "guest-dlls/kernelbase/src/notify.rs",
    // §C unit 4: the `COPYFILE2_MESSAGE` arms.
    "guest-dlls/kernelbase/src/copy.rs",
    // §C unit 8 with §H unit 9: the registry information classes and
    // `KEY_VALUE_ENTRY`, written by nt-layer through their structs.
    "crates/nt-layer/src/registry/calls.rs",
    "crates/nt-layer/src/registry/info.rs",
    // §C unit 11: kernel32's resource-update key names and data copied in
    // through `GuestSlice`.
    "guest-dlls/kernel32/src/resupdate.rs",
    // §E unit E4: ucrtbase's per-thread block through `GuestPtr<Ptd>`.
    "guest-dlls/ucrtbase/src/errno.rs",
    "guest-dlls/ucrtbase/src/invalid.rs",
    "guest-dlls/ucrtbase/src/utility.rs",
    // §E unit E5: msvcrt's per-thread block through `GuestPtr<Ptd>`, and
    // `_beginthreadex`'s `ThreadStart`.
    "guest-dlls/msvcrt/src/errno.rs",
    "guest-dlls/msvcrt/src/locale.rs",
    "guest-dlls/msvcrt/src/utility.rs",
    // §E unit E6: msvcrt's descriptor table through `GuestPtr<FdEntry>`.
    "guest-dlls/msvcrt/src/lowio.rs",
    // §E unit E7: ucrtbase's `_beginthread` block (`ThreadStart`), `fenv_t`
    // (`FEnv`) and the inherited `STARTUPINFOW` (`StartupInfoW`).
    "guest-dlls/ucrtbase/src/fp_control.rs",
    "guest-dlls/ucrtbase/src/lowio.rs",
    "guest-dlls/ucrtbase/src/thread.rs",
    // §E unit E8: msvcp140's STL classes (`layout.rs`'s structs, the
    // vftable slot enums read through `vfn`).
    "guest-dlls/msvcp140/src/except.rs",
    "guest-dlls/msvcp140/src/fiopen.rs",
    "guest-dlls/msvcp140/src/ios.rs",
    "guest-dlls/msvcp140/src/istream.rs",
    "guest-dlls/msvcp140/src/layout.rs",
    "guest-dlls/msvcp140/src/locale.rs",
    "guest-dlls/msvcp140/src/ostream.rs",
    "guest-dlls/msvcp140/src/ptr.rs",
    "guest-dlls/msvcp140/src/stdstream.rs",
    "guest-dlls/msvcp140/src/streambuf.rs",
    "guest-dlls/msvcp140/src/thread.rs",
    // §E unit E9: ucrtbase's element strides through `GuestPtr::add`/`GuestSlice`.
    "guest-dlls/ucrtbase/src/conio.rs",
    "guest-dlls/ucrtbase/src/convert.rs",
    "guest-dlls/ucrtbase/src/files.rs",
    "guest-dlls/ucrtbase/src/fsops.rs",
    "guest-dlls/ucrtbase/src/locale.rs",
    "guest-dlls/ucrtbase/src/math/primitive_exports.rs",
    "guest-dlls/ucrtbase/src/printf.rs",
    "guest-dlls/ucrtbase/src/process.rs",
    "guest-dlls/ucrtbase/src/scanf.rs",
    "guest-dlls/ucrtbase/src/secure.rs",
    "guest-dlls/ucrtbase/src/startup.rs",
    "guest-dlls/ucrtbase/src/stdio.rs",
    "guest-dlls/ucrtbase/src/string.rs",
    "guest-dlls/ucrtbase/src/time.rs",
    // §E unit E9: msvcrt's element strides through `GuestPtr::add`/`GuestSlice`.
    "guest-dlls/msvcrt/src/exit.rs",
    "guest-dlls/msvcrt/src/files.rs",
    "guest-dlls/msvcrt/src/printf.rs",
    "guest-dlls/msvcrt/src/startup.rs",
    "guest-dlls/msvcrt/src/stdio.rs",
    "guest-dlls/msvcrt/src/string.rs",
    "guest-dlls/msvcrt/src/time.rs",
    // §B unit 1: oleaut32's SAFEARRAY, VARIANT and BSTR typed (D693).
    "guest-dlls/oleaut32/src/bstr.rs",
    "guest-dlls/oleaut32/src/safearray.rs",
    "guest-dlls/oleaut32/src/variant.rs",
    // §B unit 2: ole32's STGMEDIUM, MSG and COM methods by name (D693).
    "guest-dlls/ole32/src/dragdrop.rs",
    "guest-dlls/ole32/src/lib.rs",
    // §B unit 3: combase's PROPVARIANT, CLIPDATA and VERSIONEDSTREAM typed.
    "guest-dlls/combase/src/propvariant.rs",
    // §B unit 4: combase's thread state and call records typed.
    "guest-dlls/combase/src/activate.rs",
    "guest-dlls/combase/src/apt.rs",
    // §B unit 5: combase's error objects, streams, proxy managers and free-threaded
    // marshaler typed; COM methods by name (D693).
    "guest-dlls/combase/src/errorinfo.rs",
    "guest-dlls/combase/src/marshal.rs",
    "guest-dlls/combase/src/stream.rs",
    // §B unit 6: comctl32's control block head, CREATESTRUCTW, RECT, NMHDR,
    // NMMOUSE, NMCUSTOMDRAW, TTTOOLINFOW and MSG typed.
    "guest-dlls/comctl32/src/ctl.rs",
    // §B unit 7: comctl32's subclass header, entries and frames typed.
    "guest-dlls/comctl32/src/subclass.rs",
    // §B unit 8: comctl32's tooltip block, tools, NMTTDISPINFOA/W,
    // TTHITTESTINFOW and TTGETTITLE typed.
    "guest-dlls/comctl32/src/tooltip.rs",
    // §B unit 9: comctl32's status bar block, parts and DRAWITEMSTRUCT
    // typed.
    "guest-dlls/comctl32/src/status.rs",
    // §B unit 11: comctl32's toolbar block, buttons, TBBUTTON(INFO), the
    // NMTB* notifications, TBINSERTMARK and TBMETRICS typed.
    "guest-dlls/comctl32/src/toolbar.rs",
    // §B unit 12: comctl32's rebar block, bands, REBARBANDINFOW,
    // REBARINFO, NMREBAR(CHEVRON) and RBHITTESTINFO typed.
    "guest-dlls/comctl32/src/rebar.rs",
    // §B unit 14: comctl32's image list block and IMAGEINFO typed.
    "guest-dlls/comctl32/src/imagelist.rs",
    // §A unit 1: user32's RECT helpers and uxtheme's RECT and BP_* structs
    // typed.
    "guest-dlls/user32/src/rect.rs",
    "guest-dlls/uxtheme/src/lib.rs",
    // §A unit 2: user32's window structures typed (WNDCLASSEXW, WINDOWPOS,
    // TRACKMOUSEEVENT, MSG, ...).
    "guest-dlls/user32/src/controls.rs",
    "guest-dlls/user32/src/menu.rs",
    "guest-dlls/user32/src/mouse.rs",
    // §A unit 3: user32's control structures typed (SCROLLINFO,
    // SCROLLBARINFO, ACCEL, ...).
    "guest-dlls/user32/src/scroll.rs",
    "guest-dlls/user32/src/accel.rs",
    // §A unit 5: user32's edit state block, text, undo store and tab stops
    // typed.
    "guest-dlls/user32/src/edit.rs",
    // §A unit 6: user32's DrawText scratch, clipboard conversions and IME
    // path typed.
    "guest-dlls/user32/src/draw.rs",
    "guest-dlls/user32/src/clipboard.rs",
    "guest-dlls/user32/src/keyboard.rs",
    // §A unit 7: user32's hook forward block typed (`HookForward`).
    "guest-dlls/user32/src/hooks.rs",
    // §A unit 8 with §I unit 5 (D694): the window bridge's envelope,
    // property entries and window lists typed on both sides; user32's
    // HDWP and SetWindowPos arguments (unit 7) in geometry.rs.
    "crates/nt-abi/src/window.rs",
    "guest-dlls/user32/src/focus.rs",
    "guest-dlls/user32/src/geometry.rs",
    "guest-dlls/user32/src/lib.rs",
    "guest-dlls/user32/src/props.rs",
    // §A unit 9: user32's WCHAR and INT program buffers through
    // `GuestPtr::add`/`GuestSlice` (rawinput.rs and shape.rs had none).
    "guest-dlls/user32/src/combo.rs",
    "guest-dlls/user32/src/listbox.rs",
    "guest-dlls/user32/src/msgbox.rs",
    "guest-dlls/user32/src/proc.rs",
    "guest-dlls/user32/src/rawinput.rs",
    "guest-dlls/user32/src/shape.rs",
    "guest-dlls/user32/src/state.rs",
    "guest-dlls/user32/src/text.rs",
    // §A unit 10 (D695): gdi32's LOGBRUSH, MAT2, LOGFONTW and the font
    // enumeration records typed (lib.rs had none).
    "guest-dlls/gdi32/src/dc.rs",
    "guest-dlls/gdi32/src/font.rs",
    "guest-dlls/gdi32/src/lib.rs",
    "guest-dlls/gdi32/src/text.rs",
    // §A unit 11 with §H unit 3 (D696): the IMM block, its forms and
    // fonts typed on both sides.
    "crates/nt-layer/src/imm.rs",
    "crates/runtime/src/imm.rs",
    "guest-dlls/imm32/src/lib.rs",
    // §A unit 12: shell32's DROPFILES, ID list items, shell items and
    // buffers and shcore's argv block typed (shcore's lib.rs had none).
    "guest-dlls/shcore/src/argv.rs",
    "guest-dlls/shcore/src/lib.rs",
    "guest-dlls/shell32/src/drop.rs",
    "guest-dlls/shell32/src/idl.rs",
    "guest-dlls/shell32/src/lib.rs",
    // §F unit 2 with §H unit 6: DirectInput's structures typed on both
    // sides, dinput-core's object and factory heads typed (guid.rs, lib.rs
    // and the two DLLs' lib.rs had none).
    "crates/nt-layer/src/dinput.rs",
    "crates/nt-layer/src/dinput/controller_tests.rs",
    "crates/nt-layer/src/dinput/objects.rs",
    "crates/nt-layer/src/dinput/props.rs",
    "crates/nt-layer/src/dinput/tests.rs",
    "crates/runtime/src/dinput.rs",
    "crates/runtime/src/dinput_tests.rs",
    "crates/runtime/src/dispatch/tests/dinput.rs",
    "guest-dlls/dinput-core/src/base.rs",
    "guest-dlls/dinput-core/src/device.rs",
    "guest-dlls/dinput-core/src/di.rs",
    "guest-dlls/dinput-core/src/factory.rs",
    "guest-dlls/dinput-core/src/guid.rs",
    "guest-dlls/dinput-core/src/lib.rs",
    "guest-dlls/dinput-core/src/obj.rs",
    "guest-dlls/dinput/src/lib.rs",
    "guest-dlls/dinput8/src/lib.rs",
    // §F unit 3 with §H unit 5: XInput's and raw input's structures typed
    // on both sides (user32's rawinput.rs had none).
    "crates/nt-layer/src/gamepad.rs",
    "crates/nt-layer/src/gamepad/tests.rs",
    "crates/nt-layer/src/rawinput.rs",
    "crates/nt-layer/src/rawinput_tests.rs",
    "crates/runtime/src/dispatch/tests/gamepad.rs",
    "crates/runtime/src/rawinput.rs",
    "guest-dlls/user32/src/rawinput.rs",
    "guest-dlls/xinput1_4/src/lib.rs",
    // §G unit 13: cng's object header typed (bcrypt's hash objects).
    "guest-dlls/bcrypt/src/hash.rs",
    // §G unit 14: cng's key objects typed (bcrypt's cipher keys).
    "guest-dlls/bcrypt/src/key.rs",
    // §G unit 15: the router's wrapper and forwarder typed in cng.
    "guest-dlls/bcrypt/src/router.rs",
    // §C U13(d): bcrypt's element strides through `GuestPtr`/`GuestSlice`
    // (imports.rs and ptr.rs had none).
    "guest-dlls/bcrypt/src/asym.rs",
    "guest-dlls/bcrypt/src/config.rs",
    "guest-dlls/bcrypt/src/imports.rs",
    "guest-dlls/bcrypt/src/kdf.rs",
    "guest-dlls/bcrypt/src/lib.rs",
    "guest-dlls/bcrypt/src/ptr.rs",
    // Part 2's §I unit 6: the TEB, PEB, process parameters and
    // `KUSER_SHARED_DATA`'s static part typed on both sides.
    "crates/loader/src/process.rs",
    "crates/loader/src/process/tests.rs",
    "crates/nt-types/src/abi/process.rs",
    "crates/runtime/src/ctrl.rs",
    "crates/runtime/src/ctrl/tests.rs",
    "crates/runtime/src/process.rs",
    "crates/runtime/src/process/tests.rs",
    "guest-dlls/comctl32/src/lib.rs",
    "guest-dlls/kernelbase/src/actctx.rs",
    "guest-dlls/kernelbase/src/process.rs",
    "guest-dlls/kernelbase/src/thread.rs",
    "guest-dlls/kernelbase/src/tls.rs",
    "guest-dlls/ntdll/src/actctx.rs",
    "guest-dlls/ntdll/src/critsec.rs",
    "guest-dlls/ntdll/src/env.rs",
    "guest-dlls/ntdll/src/except.rs",
    "guest-dlls/ntdll/src/heap.rs",
    "guest-dlls/ntdll/src/lib.rs",
    "guest-dlls/ntdll/src/sync.rs",
    "guest-dlls/ntdll/src/thread.rs",
    "guest-dlls/vcruntime-eh/src/eh.rs",
    // Part 2's §I unit 7: `PEB_LDR_DATA` and `LDR_DATA_TABLE_ENTRY` typed
    // on both sides, the loader's slot and the runtime's region with them.
    "crates/loader/src/ldr.rs",
    "crates/nt-types/src/abi/ldr.rs",
    "crates/runtime/src/modules.rs",
    "crates/runtime/src/modules/tests.rs",
    "guest-dlls/ntdll/src/image.rs",
    "guest-dlls/ntdll/src/process.rs",
    "guest-dlls/ntdll/src/resource.rs",
    // Part 2's §I unit 8 (D697): the KUSD clock fields as `KSystemTime`
    // and the counter mapping as `MinwineQpc` (runtime `clock.rs` keeps one,
    // a test's split `u64` read).
    "guest-dlls/guest-common/src/fastsync.rs",
    "guest-dlls/kernelbase/src/time.rs",
    "guest-dlls/ntdll/src/time.rs",
    // Part 2's §H unit 8 (in part): `SYSTEM_BASIC_INFORMATION` typed on
    // both sides.
    "guest-dlls/kernelbase/src/memory.rs",
    // Part 2's §G unit 3: `RUNTIME_FUNCTION`, `UNWIND_INFO`'s head and the
    // scope table read as `nt_types::abi` values (unwind.rs keeps its
    // epilog's instruction bytes).
    "crates/rtl/src/except.rs",
    "crates/rtl/src/except/tests.rs",
    "crates/rtl/src/unwind/tests.rs",
    // Part 2's §G unit 5: the FH3 tables read whole as `crt::abi` structs
    // (throw.rs keeps the name's bytes and the PMD's program reads).
    "crates/crt/src/cxxeh/fh3.rs",
    // ucrtbase's aligned-block header through `GuestPtr<Header>`.
    "guest-dlls/ucrtbase/src/aligned.rs",
    // Part 2's §H unit 7: the file, directory, volume, pipe, FSCTL and
    // change-notification classes as `nt_types::abi` structs.
    "crates/nt-layer/src/dirnotify.rs",
    "crates/nt-layer/src/files.rs",
    "crates/nt-layer/src/fsctl.rs",
    "crates/nt-layer/src/pending.rs",
    "crates/nt-layer/src/pipes.rs",
    "crates/nt-layer/src/tests/m9_pipe_quota.rs",
    "guest-dlls/kernelbase/src/iocp.rs",
    // Part 2's §H unit 8: the process, thread, object, sync, section and
    // token classes as `nt_types::abi` structs, one self-relative
    // `UNICODE_STRING` writer.
    "crates/nt-layer/src/info.rs",
    "crates/nt-layer/src/objects.rs",
    "crates/nt-layer/src/ports.rs",
    "crates/nt-layer/src/process.rs",
    "crates/nt-layer/src/sections.rs",
    "crates/nt-layer/src/threads.rs",
    "crates/nt-layer/src/tokens.rs",
    "crates/nt-layer/src/waits.rs",
    "guest-dlls/kernelbase/src/mapping.rs",
    // Part 2's §H unit 13: nt-layer's tests read and write
    // `IO_STATUS_BLOCK`, `OBJECT_ATTRIBUTES`, `UNICODE_STRING`, `CLIENT_ID`
    // and the information classes through `read_pod`/`write_pod`/`field!`.
    "crates/nt-layer/src/tests/m9_cng.rs",
    "crates/nt-layer/src/tests/m9_dirnotify.rs",
    "crates/nt-layer/src/tests/m9_io.rs",
    "crates/nt-layer/src/tests/m9_named_pipes.rs",
    "crates/nt-layer/src/tests/m9_ports.rs",
    "crates/nt-layer/src/tests/m9_registry.rs",
    "crates/nt-layer/src/tests/sections.rs",
    "crates/nt-layer/tests/named_prefix.rs",
    // Part 2's §I unit 2: nt-abi's string, object-attribute and client-id
    // reads, the runtime client's scratch and the gateway tests on
    // `nt_types::abi`.
    "crates/gateway/src/lib.rs",
    "crates/gateway/src/tests/requests.rs",
    "crates/nt-abi/src/lib.rs",
    "crates/runtime/src/client.rs",
    "crates/runtime/src/spawn.rs",
    // Part 2's §I unit 3 (D700): `RawCall`'s `argc` and the fail-closed
    // stub's displacements from the struct.
    "crates/loader/src/thunks.rs",
    "crates/runtime/src/dispatch.rs",
    // Part 2's §I unit 12: the timer classes, the security descriptor's
    // and ACL's heads and `MEMORY_BASIC_INFORMATION` in the tests.
    "crates/nt-abi/src/local.rs",
    "crates/nt-abi/src/registry.rs",
    "crates/runtime/src/dispatch/tests/sections.rs",
    "crates/runtime/src/timers.rs",
    // Part 2's §H unit 10 (D702): the console record's offsets from
    // `RecordLayout`, `RecordHeader` and `Slot`.
    "crates/nt-layer/src/console.rs",
    "crates/nt-layer/src/console/input.rs",
    "crates/nt-layer/src/console/output.rs",
    // Part 2's §H unit 11 (D703): the family arena's offsets from `Arena`
    // and its entry structs.
    "crates/nt-layer/src/family.rs",
    // Part 2's §H unit 12 (D704): the share catalog's, the pipe lock
    // file's and the hint file's offsets from their structs.
    "crates/nt-layer/src/locks.rs",
    "crates/nt-layer/src/named.rs",
    "crates/nt-layer/src/share.rs",
    // Part 2's §H unit 4: `WNDCLASSEXW`, `MSG`, `ACCEL` and
    // `SYSTEM_POWER_STATUS` as `nt_types::abi` structs, kernelbase's
    // power status too.
    "crates/nt-layer/src/accels.rs",
    "crates/nt-layer/src/messages.rs",
    "crates/nt-layer/src/power.rs",
    "crates/nt-layer/src/windows.rs",
    "guest-dlls/kernelbase/src/power.rs",
    // Part 2's §I unit 4 (D705): the user APC record as `UserApcRecord`.
    "crates/runtime/src/apc.rs",
    // Part 2's §I unit 5 (D694): the window bridge record's arms as
    // `MessageRecord`, `HookStep`, `FocusStep` and `PaintRecord`.
    "crates/runtime/src/focus.rs",
    "crates/runtime/src/hooks.rs",
    "crates/runtime/src/paint.rs",
    // Part 2's §I unit 15(c): `XFORM` and `LOGPALETTE` as `nt_types::abi`
    // structs (with `PAINTSTRUCT` in paint.rs).
    "crates/runtime/src/gdi_dc.rs",
    // Part 2's §I unit 15(b): `MENUITEMINFOW` (both forms), `MENUINFO` and
    // `MENUBARINFO` as `nt_types::abi` structs.
    "crates/runtime/src/menu.rs",
    // Part 2's §I unit 15(d): `ICONINFO` and `CHANGEFILTERSTRUCT` as
    // `nt_types::abi` structs (with `KBDLLHOOKSTRUCT` and `MSLLHOOKSTRUCT`
    // in hooks.rs).
    "crates/runtime/src/cursor.rs",
    "crates/runtime/src/shape.rs",
    // Part 2's §I unit 16 (D694, D706): the geometry answers, the monitor
    // entry and the scroll state as `nt_types::window` structs.
    "crates/runtime/src/geometry.rs",
    "crates/runtime/src/scroll.rs",
    // Part 2's §I unit 16 (D706): the clipboard's and mouse tracking's
    // records as `nt_types::window` structs (the caret's, IME event's, GDI
    // and layered records are in files listed above).
    "crates/runtime/src/clipboard.rs",
    "crates/runtime/src/mouse.rs",
    // Part 2's §I unit 13 (D707): the platform request, its completion and
    // the callback frame as `nt_types::platform` structs.
    "crates/nt-abi/src/platform.rs",
    "crates/runtime/src/platform.rs",
    // Part 2's §G unit 8: `_FPIEEE_RECORD` as `crt::abi::FpieeeRecord`, and
    // `TIME_ZONE_INFORMATION` read as `nt_types::abi::TimeZoneInformation`.
    "crates/crt/src/calendar.rs",
    "crates/crt/src/math/fpieee.rs",
    // Part 2's §G unit 10 (D708): the compiled context's records as structs.
    "crates/manifest/src/blob.rs",
    "crates/manifest/src/compile.rs",
    "crates/manifest/src/policy.rs",
    // Part 2's §G unit 18 (part): PROPVARIANT's size is `nt_types::abi`'s.
    "crates/com/src/propvariant.rs",
    // Part 2's §G unit 18: the OBJREF marshal data as parser structs.
    "crates/com/src/objref.rs",
    // Part 2's §G unit 19 (part): the theme parameter sizes are `nt_types::abi`'s.
    "crates/controls/src/theme.rs",
    // Part 2's §G unit 19: the dialog templates' fixed heads as parser structs.
    "crates/controls/src/dialog.rs",
    // Part 2's §G unit 24: `registry/shared` as `SharedHead` and `Slot`.
    "crates/registry/src/store.rs",
    // Part 2's §G unit 25: one GUID byte codec, `nt_types::abi::Guid`'s.
    "crates/com/src/guid.rs",
    "crates/manifest/src/schema.rs",
    "crates/platform/src/audio.rs",
    "crates/shell/src/known.rs",
    // Part 2's §G unit 20: RECT and LOGFONT on the host through `nt_types::abi`.
    "crates/display/src/lib.rs",
    "crates/gdi/src/objects/text.rs",
    "crates/gdi/src/rect.rs",
    "crates/text/src/lib.rs",
    // Part 2's §G unit 21: the host's text metrics, enumeration and glyph records.
    "crates/text/src/glyph.rs",
    // Part 2's §G unit 22 (part): NONCLIENTMETRICSW/A on the host.
    "crates/display/src/metrics.rs",
    // Part 2's §G unit 22: BITMAPINFOHEADER, BITMAP and DIBSECTION on the host.
    "crates/gdi/src/dib.rs",
    "crates/gdi/src/objects.rs",
    // Part 2's §I unit 17 (part): the PE signature check and the
    // synthesized module's header page at pe-core's header structs.
    "crates/pe/src/headers.rs",
    "crates/runtime/src/launch.rs",
    // §C U13(a, c): kernelbase's string, NLS, message, environment,
    // registry and console element strides through `GuestPtr`/`GuestSlice`.
    "guest-dlls/kernelbase/src/base.rs",
    "guest-dlls/kernelbase/src/console.rs",
    "guest-dlls/kernelbase/src/env.rs",
    "guest-dlls/kernelbase/src/error.rs",
    "guest-dlls/kernelbase/src/except.rs",
    "guest-dlls/kernelbase/src/mui.rs",
    "guest-dlls/kernelbase/src/nls.rs",
    "guest-dlls/kernelbase/src/registry.rs",
    "guest-dlls/kernelbase/src/registry_a.rs",
    "guest-dlls/kernelbase/src/resource.rs",
    "guest-dlls/kernelbase/src/security.rs",
    "guest-dlls/kernelbase/src/string.rs",
    "guest-dlls/kernelbase/src/sync.rs",
    "guest-dlls/kernelbase/src/uilang.rs",
    "guest-dlls/kernelbase/src/version.rs",
    // §C U13(b, c): kernelbase's path, file, module, volume, pipe and
    // process-creation element strides (ansi.rs, imports.rs, lib.rs and
    // shlwapi.rs had none).
    "guest-dlls/kernelbase/src/ansi.rs",
    "guest-dlls/kernelbase/src/create.rs",
    "guest-dlls/kernelbase/src/file.rs",
    "guest-dlls/kernelbase/src/file_version.rs",
    "guest-dlls/kernelbase/src/fileops.rs",
    "guest-dlls/kernelbase/src/find.rs",
    "guest-dlls/kernelbase/src/imports.rs",
    "guest-dlls/kernelbase/src/lib.rs",
    "guest-dlls/kernelbase/src/module.rs",
    "guest-dlls/kernelbase/src/pathcch.rs",
    "guest-dlls/kernelbase/src/pipe.rs",
    "guest-dlls/kernelbase/src/shlwapi.rs",
    "guest-dlls/kernelbase/src/volume.rs",
    // §C U13 and §A/§B strides: advapi32, combase, comctl32's task dialog,
    // dwmapi, guest-common, kernel32, user32's dialog templates and uxtheme
    // through `GuestPtr`/`GuestSlice` (the imports.rs and ptr.rs files,
    // combase's memory.rs and guest-common's others had none).
    "guest-dlls/advapi32/src/imports.rs",
    "guest-dlls/advapi32/src/lib.rs",
    "guest-dlls/combase/src/base.rs",
    "guest-dlls/combase/src/call.rs",
    "guest-dlls/combase/src/guid.rs",
    "guest-dlls/combase/src/imports.rs",
    "guest-dlls/combase/src/lib.rs",
    "guest-dlls/combase/src/memory.rs",
    "guest-dlls/combase/src/ptr.rs",
    "guest-dlls/comctl32/src/taskdialog.rs",
    "guest-dlls/dwmapi/src/imports.rs",
    "guest-dlls/dwmapi/src/lib.rs",
    "guest-dlls/guest-common/src/handles.rs",
    "guest-dlls/guest-common/src/heap.rs",
    "guest-dlls/guest-common/src/imports.rs",
    "guest-dlls/guest-common/src/intrinsics.rs",
    "guest-dlls/guest-common/src/lib.rs",
    "guest-dlls/guest-common/src/log.rs",
    "guest-dlls/guest-common/src/math.rs",
    "guest-dlls/guest-common/src/platform.rs",
    "guest-dlls/guest-common/src/rt.rs",
    "guest-dlls/guest-common/src/sync.rs",
    "guest-dlls/kernel32/src/imports.rs",
    "guest-dlls/kernel32/src/lib.rs",
    "guest-dlls/kernel32/src/uilang.rs",
    "guest-dlls/user32/src/dialog.rs",
    "guest-dlls/uxtheme/src/imports.rs",
    // D688 rule 12: icon and cursor directories as `controls::icons` parser
    // structs over copies (comctl32's and user32's imports.rs and ptr.rs
    // had none).
    "crates/controls/src/icons.rs",
    "guest-dlls/comctl32/src/icon.rs",
    "guest-dlls/comctl32/src/imports.rs",
    "guest-dlls/comctl32/src/ptr.rs",
    "guest-dlls/user32/src/cursor.rs",
    "guest-dlls/user32/src/imports.rs",
    "guest-dlls/user32/src/ptr.rs",
    // §E E9 (rest): ucrtbase's polynomial tables and workspace through
    // `GuestPtr`, after math_polynomial; ucrtbase has no finding left (the
    // other files here had none).
    "guest-dlls/ucrtbase/src/exit.rs",
    "guest-dlls/ucrtbase/src/heap.rs",
    "guest-dlls/ucrtbase/src/imports.rs",
    "guest-dlls/ucrtbase/src/lib.rs",
    "guest-dlls/ucrtbase/src/math.rs",
    "guest-dlls/ucrtbase/src/math/abi_exports.rs",
    "guest-dlls/ucrtbase/src/math/analytic_exports.rs",
    "guest-dlls/ucrtbase/src/math/bessel_exports.rs",
    "guest-dlls/ucrtbase/src/math/bessel_order_exports.rs",
    "guest-dlls/ucrtbase/src/math/os_descriptors.rs",
    "guest-dlls/ucrtbase/src/math/os_exports.rs",
    "guest-dlls/ucrtbase/src/math/polynomial_exports.rs",
    "guest-dlls/ucrtbase/src/ptr.rs",
    "guest-dlls/ucrtbase/src/signal.rs",
    // Step 7's test scratch: each scratch region a private `#[repr(C)]` layout
    // (`field!`, `GuestPtr::add`) in nt-layer's, gateway's and nt-abi's tests.
    "crates/gateway/src/tests/apc.rs",
    "crates/gateway/src/tests/transfer.rs",
    "crates/gateway/src/tests/waits.rs",
    "crates/nt-abi/src/tests.rs",
    "crates/nt-layer/src/tests.rs",
    "crates/nt-layer/src/tests/inherit.rs",
    "crates/nt-layer/src/tests/m4.rs",
    "crates/nt-layer/src/tests/m6.rs",
    "crates/nt-layer/src/tests/m9_async.rs",
    "crates/nt-layer/src/tests/m9_console.rs",
    "crates/nt-layer/src/tests/m9_console_alloc.rs",
    "crates/nt-layer/src/tests/m9_fsctl.rs",
    "crates/nt-layer/src/tests/m9_pipes.rs",
    "crates/nt-layer/src/tests/m9_process.rs",
    "crates/nt-layer/tests/locks_prefix.rs",
    "crates/nt-layer/tests/share_prefix.rs",
    // Step 7's test scratch: runtime's tests (dispatch, io, local, bootstrap and
    // clock's QPC read through `SharedPage::load_u64`).
    "crates/runtime/src/clock.rs",
    "crates/runtime/src/dispatch/tests.rs",
    "crates/runtime/src/dispatch/tests/apc.rs",
    "crates/runtime/src/dispatch/tests/windows.rs",
    "crates/runtime/src/io/tests.rs",
    "crates/runtime/src/local/tests.rs",
    "crates/runtime/tests/bootstrap.rs",
    // Step 7: element strides through `GuestPtr::add`/`BuffPtr::add` (runtime's
    // handle list and KLID, rtl's import tables and names, crt's names and PMD
    // displacements, the dispFrame slot) and heap-core's over-aligned header.
    "crates/crt/src/cxxeh/frame.rs",
    "crates/crt/src/cxxeh/throw.rs",
    "crates/heap-core/src/lib.rs",
    "crates/rtl/src/delayload.rs",
    "crates/rtl/src/heap.rs",
    "crates/runtime/src/keyboard.rs",
    "crates/runtime/src/windows.rs",
    // Step 7, D688 rule 12: rtl's epilog decoder over the `Code` parser and crt's
    // FH4 `Reader` reading its compressed integers byte by byte through itself.
    "crates/crt/src/cxxeh/fh4.rs",
    "crates/rtl/src/unwind.rs",
    // Part 2's §I 17, D688 rule 12: children's hand-off records (hello, batch,
    // ack, metadata and section headers, the fixed sections) as parser structs.
    "crates/runtime/src/children.rs",
    // Part 2's §I 17, D688 rule 12: identity's version blocks, icon directory
    // (`controls::icons`) and PNG writer as bounded codecs.
    "crates/runtime/src/identity.rs",
];

/// The accessors of D688 rule 13 (guest-common's `ptr.rs`, guest-mem's
/// `GuestMemoryExt`, and the host's own memory traits): a name with one of
/// these prefixes and one of these widths as a component, such as
/// `read_u32`, `store_u64_release`, `fetch_add_u32` or `atomic_add_i32`.
/// `teb_read_u32` takes a TEB offset, `write_u64s` an array: neither matches.
const ACCESSOR_PREFIXES: [&str; 9] =
    ["read_", "write_", "load_", "store_", "cas_", "swap_", "fetch_", "compare_exchange_", "atomic_"];
const ACCESSOR_WIDTHS: [&str; 12] =
    ["u8", "u16", "u32", "u64", "u128", "i8", "i16", "i32", "i64", "i128", "usize", "isize"];

/// Where the accessors are implemented, on raw addresses: guest-common's
/// `ptr.rs` (its `strlen` loops), guest-mem (its tests probe unaligned
/// addresses) and `sys` (the host's mappings, such as the KUSD page).
const COMPUTED_ADDRESS_HOMES: [&str; 3] = ["guest-dlls/guest-common/src/ptr.rs", "crates/guest-mem/", "crates/sys/"];

/// Where a free accessor takes the memory first and the address second
/// (`read_u32(m, at + 4)`): crt's C++ EH tables and rtl's unwinder, read by
/// rtl's `except.rs` too. A method call there takes the address first.
const ADDRESS_SECOND: [&str; 2] = ["crates/crt/src/cxxeh/", "crates/rtl/src/"];

/// D688 rule 13: an accessor call whose address is computed, as in
/// `read_u32(p + 8)`, `mem.write_u64(addr + OFF, v)`, `read_u64(p - 16)`
/// or `store_u32(x.wrapping_add(4), 1)`. Only the address argument counts,
/// so `write_u32(p, n + 1)` and `read_u32(&b[o + 4..])` pass. An address
/// built with `offset_of!` passes: rule 10's ordered stores keep field
/// stores at offsets a struct supplies. Calls that span lines are not seen.
fn computed_address(rel: &str, code: &str) -> Option<String> {
    if COMPUTED_ADDRESS_HOMES.iter().any(|h| rel.starts_with(h)) {
        return None;
    }
    let address_second = ADDRESS_SECOND.iter().any(|p| rel.starts_with(p));
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut rest = code;
    while let Some(i) = rest.find(|c: char| c.is_ascii_alphabetic() || c == '_') {
        let before = &code[..code.len() - rest.len() + i];
        let tail = &rest[i..];
        let len = tail.find(|c: char| !ident(c)).unwrap_or(tail.len());
        let (name, after) = tail.split_at(len);
        rest = after;
        let accessor = ACCESSOR_PREFIXES.iter().any(|p| name.starts_with(p))
            && name.split('_').any(|c| ACCESSOR_WIDTHS.contains(&c));
        let word_start = !before.ends_with(ident);
        let defined = before.trim_end().ends_with("fn");
        let Some(args) = after.strip_prefix('(') else { continue };
        if !accessor || !word_start || defined {
            continue;
        }
        let args = arguments(args);
        let free = !before.ends_with('.');
        let address = if address_second && free { args.get(1) } else { args.first() };
        if let Some(a) = address.filter(|a| computed(a)) {
            return Some(format!(
                "`{name}` on the computed address `{}`; use a typed field or element (D688 rule 13)",
                a.trim()
            ));
        }
    }
    None
}

/// The top-level arguments of a call, from just after its `(` to its `)` or
/// the end of the line.
fn arguments(s: &str) -> Vec<&str> {
    let (mut depth, mut from, mut out) = (0usize, 0, Vec::new());
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => {
                out.push(&s[from..i]);
                return out;
            }
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[from..]);
    out
}

/// Whether an address argument is arithmetic at its top level: a binary
/// `+` or `-`, or a wrapping or checked add or sub.
fn computed(arg: &str) -> bool {
    if arg.contains("offset_of!") {
        return false;
    }
    let mut depth = 0usize;
    for (i, c) in arg.char_indices() {
        let next = arg[i + 1..].chars().next();
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            '+' if next != Some('=') => return true,
            '-' if !matches!(next, Some('=' | '>')) => {
                let prev = arg[..i].trim_end().chars().last();
                if prev.is_some_and(|p| p.is_ascii_alphanumeric() || matches!(p, '_' | ')' | ']')) {
                    return true;
                }
            }
            '.' if ["wrapping_add(", "wrapping_sub(", "checked_add(", "checked_sub("]
                .iter()
                .any(|m| arg[i + 1..].starts_with(m)) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Keep PE parsing/module loading out of NT object and file semantics.
/// This is a layering rule, not a security boundary (D90).
const NT_LAYER_FORBIDDEN: [&str; 3] = ["loader", "pe", "goblin"];

/// Names in the `[dependencies]` table of a manifest (dev- and
/// build-dependencies are not part of the shipped NT layer).
fn dependencies(manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_deps = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_deps = line == "[dependencies]";
            continue;
        }
        if in_deps && let Some(name) = line.split(['.', '=', ' ']).next().filter(|n| !n.is_empty()) {
            out.push(name.to_string());
        }
    }
    out
}

/// `check-nt-layer-deps`: walk the NT layer's host-crate dependency closure.
pub fn nt_layer_deps(root: &Path) -> Vec<String> {
    let mut errs = Vec::new();
    let mut seen = BTreeSet::new();
    let mut stack = vec![("nt-layer".to_string(), "nt-layer".to_string())];
    while let Some((krate, via)) = stack.pop() {
        if !seen.insert(krate.clone()) {
            continue;
        }
        if NT_LAYER_FORBIDDEN.contains(&krate.as_str()) {
            errs.push(format!("nt-layer depends on {krate} (via {via})"));
            continue;
        }
        // Only workspace crates have manifests here; external crates other
        // than the forbidden ones are leaves for this check.
        let manifest = root.join("crates").join(&krate).join("Cargo.toml");
        let text = match util::read(&manifest) {
            Ok(text) => text,
            Err(e) => {
                if krate == "nt-layer" || manifest.exists() {
                    errs.push(e);
                }
                continue;
            }
        };
        for d in dependencies(&text) {
            stack.push((d.clone(), format!("{via} -> {d}")));
        }
    }
    errs
}

/// Crates the platform layer may not reach (plan §4: `cli -> runtime ->
/// platform -> sys`). `sys` is a leaf for this check: its own dependency on
/// the NT data crate is governed by `sys`'s rules, not by platform's.
const PLATFORM_FORBIDDEN: [&str; 11] =
    ["runtime", "nt-layer", "nt-abi", "nt-types", "gateway", "loader", "pe", "guest-mem", "rtl", "crt", "cli"];
const PLATFORM_LEAVES: [&str; 1] = ["sys"];

/// `check-platform-deps`: walk the platform crate's dependency closure.
pub fn platform_deps(root: &Path) -> Vec<String> {
    let mut errs = Vec::new();
    let mut seen = BTreeSet::new();
    let mut stack = vec![("platform".to_string(), "platform".to_string())];
    while let Some((krate, via)) = stack.pop() {
        if !seen.insert(krate.clone()) {
            continue;
        }
        if PLATFORM_FORBIDDEN.contains(&krate.as_str()) {
            errs.push(format!("platform depends on {krate} (via {via})"));
            continue;
        }
        if krate != "platform" && PLATFORM_LEAVES.contains(&krate.as_str()) {
            continue;
        }
        let manifest = root.join("crates").join(&krate).join("Cargo.toml");
        let text = match util::read(&manifest) {
            Ok(text) => text,
            Err(e) => {
                if krate == "platform" || manifest.exists() {
                    errs.push(e);
                }
                continue;
            }
        };
        for d in dependencies(&text) {
            stack.push((d.clone(), format!("{via} -> {d}")));
        }
    }
    errs
}

/// The guest sources that may name a Rust `#[global_allocator]`:
/// bcrypt.dll's real one (D623), and guest-common's `heap.rs`, which
/// defines the refusing one every other DLL that uses `alloc` installs
/// (D682 item 3).
const GLOBAL_ALLOCATOR: &str = "guest-dlls/bcrypt/src/lib.rs";
const GLOBAL_ALLOCATOR_MACRO: &str = "guest-dlls/guest-common/src/heap.rs";

/// Guest DLL `unsafe` confinement (plan §2, principle 4, D14 as amended
/// by D682 item 4): unsafe blocks, unsafe fns, unsafe impls and extern
/// blocks are allowed only in `ptr.rs` and `imports.rs` of each DLL, and in
/// `rt.rs`, `intrinsics.rs`, `heap.rs`, `handles.rs` and `sync.rs` of
/// guest-common. Export attributes (`#[unsafe(no_mangle)]`,
/// `#[unsafe(export_name = ..)]`) are allowed anywhere. A
/// `#[global_allocator]` is allowed only in [`GLOBAL_ALLOCATOR`] and
/// [`GLOBAL_ALLOCATOR_MACRO`].
pub fn guest_unsafe(root: &Path) -> Vec<String> {
    const ALLOWED_FILES: [&str; 2] = ["ptr.rs", "imports.rs"];
    const ALLOWED_COMMON: [&str; 5] = ["rt.rs", "intrinsics.rs", "heap.rs", "handles.rs", "sync.rs"];
    let mut errs = Vec::new();
    for p in util::walk(&root.join("guest-dlls")) {
        if p.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let Ok(text) = util::read(&p) else { continue };
        if p != root.join(GLOBAL_ALLOCATOR) && p != root.join(GLOBAL_ALLOCATOR_MACRO) {
            for (i, line) in text.lines().enumerate() {
                if line.split("//").next().unwrap_or("").contains("global_allocator") {
                    errs.push(format!("{}:{}: `#[global_allocator]` outside {GLOBAL_ALLOCATOR}", p.display(), i + 1));
                }
            }
        }
        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let in_common = p.components().any(|c| c.as_os_str() == "guest-common");
        if ALLOWED_FILES.contains(&fname) || (in_common && ALLOWED_COMMON.contains(&fname)) {
            continue;
        }
        for (i, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            let stripped = code.replace("#[unsafe(no_mangle)]", "").replace("#[unsafe(export_name", "");
            if stripped.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == "unsafe") {
                errs.push(format!("{}:{}: `unsafe` outside ptr.rs/imports.rs", p.display(), i + 1));
            }
        }
    }
    errs
}

/// Each guest DLL's preferred base (`docs/abi.md`) and the DLLs it may
/// import from (the import direction of D103; vcruntime140 per D164). A
/// new guest DLL must be added here.
const GUEST_DLLS: [(&str, u64, &[&str]); 30] = [
    ("ntdll.dll", 0x3ff8_0000_0000, &[]),
    ("kernelbase.dll", 0x3ff8_0100_0000, &["ntdll.dll"]),
    ("kernel32.dll", 0x3ff8_0200_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("ucrtbase.dll", 0x3ff8_0300_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("vcruntime140.dll", 0x3ff8_0400_0000, &["ntdll.dll", "ucrtbase.dll"]),
    ("msvcrt.dll", 0x3ff8_0500_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("vcruntime140_1.dll", 0x3ff8_0600_0000, &["ntdll.dll", "vcruntime140.dll"]),
    ("msvcp140.dll", 0x3ff8_0700_0000, &["ntdll.dll", "ucrtbase.dll", "vcruntime140.dll"]),
    ("user32.dll", 0x3ff8_0800_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("advapi32.dll", 0x3ff8_0900_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("combase.dll", 0x3ff8_0a00_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("ole32.dll", 0x3ff8_0b00_0000, &["ntdll.dll", "kernelbase.dll", "combase.dll", "user32.dll"]),
    ("oleaut32.dll", 0x3ff8_0c00_0000, &["ntdll.dll", "kernelbase.dll", "combase.dll"]),
    ("shlwapi.dll", 0x3ff8_0d00_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("shell32.dll", 0x3ff8_0e00_0000, &["ntdll.dll", "kernelbase.dll", "combase.dll", "user32.dll"]),
    ("gdi32.dll", 0x3ff8_0f00_0000, &["ntdll.dll"]),
    ("shcore.dll", 0x3ff8_1000_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("comctl32.dll", 0x3ff8_1100_0000, &["ntdll.dll", "kernelbase.dll", "user32.dll", "gdi32.dll"]),
    ("imm32.dll", 0x3ff8_1200_0000, &["ntdll.dll", "kernelbase.dll", "user32.dll"]),
    ("uxtheme.dll", 0x3ff8_1300_0000, &["ntdll.dll", "user32.dll", "gdi32.dll"]),
    ("dwmapi.dll", 0x3ff8_1400_0000, &["ntdll.dll", "user32.dll"]),
    ("dbghelp.dll", 0x3ff8_1500_0000, &["ntdll.dll"]),
    ("xinput1_4.dll", 0x3ff8_1600_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("dinput8.dll", 0x3ff8_1700_0000, &["ntdll.dll", "kernelbase.dll", "user32.dll"]),
    ("dinput.dll", 0x3ff8_1800_0000, &["ntdll.dll", "kernelbase.dll", "user32.dll"]),
    ("mmdevapi.dll", 0x3ff8_1900_0000, &["ntdll.dll", "kernelbase.dll", "combase.dll"]),
    ("winmm.dll", 0x3ff8_1a00_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("xaudio2_9.dll", 0x3ff8_1b00_0000, &["ntdll.dll", "kernelbase.dll"]),
    ("bcrypt.dll", 0x3ff8_1c00_0000, &["ntdll.dll"]),
    ("version.dll", 0x3ff8_1d00_0000, &["ntdll.dll"]),
];

/// After `guest-dlls` is built: each DLL imports only from the DLLs
/// [`GUEST_DLLS`] allows it (ntdll from none), has its preferred base,
/// and its exports equal its `exports.def` exactly, with each forwarder
/// of the `.def` a forwarder to the same target in the binary.
pub fn guest_binaries(root: &Path) -> Result<Vec<String>> {
    let sys32 = root.join("target/guest/system32");
    let mut errs = Vec::new();
    let mut defs_by_dll = std::collections::BTreeMap::new();
    for p in util::walk(&root.join("guest-dlls")) {
        if p.file_name().is_some_and(|n| n == "exports.def") {
            let d = defs::parse(&util::read(&p)?);
            if let Some(lib) = d.library.clone() {
                defs_by_dll.insert(lib, d);
            }
        }
    }
    let ours: BTreeSet<String> = defs_by_dll.keys().cloned().collect();
    if ours.is_empty() {
        return Err("no guest-dlls/*/exports.def found".into());
    }
    for (dll, def) in &defs_by_dll {
        let path = sys32.join(dll);
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("{}: {e} (run `cargo xtask guest-dlls` first)", path.display()))?;
        let pe = goblin::pe::PE::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let Some(&(_, base, allowed)) = GUEST_DLLS.iter().find(|(name, _, _)| name == dll) else {
            errs.push(format!("{dll} has no preferred base or import direction in xtask's GUEST_DLLS"));
            continue;
        };
        if pe.image_base != base {
            errs.push(format!("{dll} has image base {:#x}, not {base:#x} (docs/abi.md)", pe.image_base));
        }
        for imp in &pe.imports {
            let idll = defs::dll_name(imp.dll);
            if dll == "ntdll.dll" {
                errs.push(format!("ntdll.dll imports {}!{} (ntdll must import nothing)", idll, imp.name));
            } else if !ours.contains(&idll) {
                errs.push(format!("{dll} imports {idll}!{} which is not one of our DLLs", imp.name));
            } else if !allowed.contains(&idll.as_str()) {
                errs.push(format!("{dll} imports {idll}!{}, outside its import direction {allowed:?}", imp.name));
            }
        }
        for e in def.exports.iter().filter(|e| e.forward.is_some()) {
            let want = e.forward.as_deref().unwrap_or("");
            let got = pe.exports.iter().find(|x| x.name == Some(e.name.as_str())).and_then(|x| x.reexport.as_ref());
            let got = match got {
                Some(goblin::pe::export::Reexport::DLLName { export, lib }) => format!("{lib}.{export}"),
                Some(goblin::pe::export::Reexport::DLLOrdinal { ordinal, lib }) => format!("{lib}.#{ordinal}"),
                None => String::new(),
            };
            if !got.eq_ignore_ascii_case(want) {
                errs.push(format!("{dll} exports {} forwarded to {got:?}, but its exports.def says {want}", e.name));
            }
        }
        // An explicit ordinal (`Name @N`, oleaut32's, D321) must be the
        // ordinal the binary exports the name at. An ordinal-only export
        // (`Name @N NONAME`, xinput1_4's, D453) must be at its ordinal
        // without a name, and every nameless entry of the binary must be
        // one of those.
        if let Some(ed) = &pe.export_data {
            let base = ed.export_directory_table.ordinal_base;
            let entry =
                |ordinal: u32| match ordinal.checked_sub(base).and_then(|i| ed.export_address_table.get(i as usize)) {
                    Some(goblin::pe::export::ExportAddressTableEntry::ExportRVA(r)) if *r != 0 => Some(*r),
                    _ => None,
                };
            for e in def.exports.iter().filter(|e| e.forward.is_none()) {
                let Some(want) = e.ordinal else { continue };
                let rva = pe.exports.iter().find(|x| x.name == Some(e.name.as_str())).map(|x| x.rva as u32);
                if e.noname {
                    if rva.is_some() || entry(want).is_none() {
                        errs.push(format!(
                            "{dll} does not export ordinal {want} without a name, as its exports.def says"
                        ));
                    }
                } else if rva.is_none() || rva != entry(want) {
                    errs.push(format!("{dll} does not export {} at ordinal {want}, as its exports.def says", e.name));
                }
            }
            let named: BTreeSet<usize> = ed.export_ordinal_table.iter().map(|&i| usize::from(i)).collect();
            for (i, _) in ed.export_address_table.iter().enumerate() {
                let ordinal = base + i as u32;
                if named.contains(&i) || entry(ordinal).is_none() {
                    continue;
                }
                if !def.exports.iter().any(|e| e.noname && e.ordinal == Some(ordinal)) {
                    errs.push(format!("{dll} exports ordinal {ordinal} without a name, which its exports.def lacks"));
                }
            }
        }
        let built: BTreeSet<String> = pe.exports.iter().filter_map(|e| e.name.map(String::from)).collect();
        let declared: BTreeSet<String> = def.exports.iter().filter(|e| !e.noname).map(|e| e.name.clone()).collect();
        for extra in built.difference(&declared) {
            errs.push(format!("{dll} exports {extra}, which is not in its exports.def"));
        }
        for missing in declared.difference(&built) {
            errs.push(format!("{dll} does not export {missing}, but its exports.def lists it"));
        }
    }
    Ok(errs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str) -> Self {
            let path = util::root().join("target/nt-layer-deps-tests").join(format!("{}-{name}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn manifest(&self, name: &str, text: &str) {
            util::write(&self.0.join("crates").join(name).join("Cargo.toml"), text).unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    /// `GUEST_DLLS` and the preferred-base table of `docs/abi.md` agree.
    #[test]
    fn guest_dll_bases_match_the_abi_document() {
        let abi = util::read(&util::root().join("docs/abi.md")).unwrap();
        let section = abi.split("## Guest DLL preferred bases").nth(1).unwrap().split("\n## ").next().unwrap();
        let mut documented = Vec::new();
        for line in section.lines().filter(|l| l.starts_with("| ") && l.contains(".dll")) {
            let mut cells = line.split('|').map(str::trim).filter(|c| !c.is_empty());
            let dll = cells.next().unwrap().split_whitespace().next().unwrap().to_string();
            let base = cells.next().unwrap().trim_matches('`').trim_start_matches("0x").replace('_', "");
            documented.push((dll, u64::from_str_radix(&base, 16).unwrap()));
        }
        let ours: Vec<(String, u64)> = GUEST_DLLS.iter().map(|(d, b, _)| ((*d).to_string(), *b)).collect();
        assert_eq!(documented, ours);
    }

    /// A `#[global_allocator]` passes only in bcrypt.dll's `lib.rs`.
    #[test]
    fn guest_global_allocator_only_in_bcrypt() {
        let f = Fixture::new("allocator");
        let put = |rel: &str, text: &str| util::write(&f.0.join(rel), text).unwrap();
        put(GLOBAL_ALLOCATOR, "#[global_allocator]\nstatic HEAP: ptr::Heap = ptr::Heap;\n");
        put("guest-dlls/bcrypt/src/ptr.rs", "// not a #[global_allocator]\n");
        assert_eq!(guest_unsafe(&f.0), Vec::<String>::new());
        put("guest-dlls/ntdll/src/ptr.rs", "#[global_allocator]\n");
        let path = f.0.join("guest-dlls/ntdll/src/ptr.rs");
        assert_eq!(
            guest_unsafe(&f.0),
            vec![format!("{}:1: `#[global_allocator]` outside {GLOBAL_ALLOCATOR}", path.display())]
        );
    }

    /// guest-common's `heap.rs` may define the refusing global allocator
    /// (D682 item 3), and its `heap.rs`, `handles.rs` and `sync.rs` may
    /// hold `unsafe` (item 4); a DLL's file of the same name may not.
    #[test]
    fn guest_common_heap_handles_and_sync_may_hold_unsafe() {
        let f = Fixture::new("common");
        let put = |rel: &str, text: &str| util::write(&f.0.join(rel), text).unwrap();
        for name in ["heap.rs", "handles.rs", "sync.rs"] {
            put(&format!("guest-dlls/guest-common/src/{name}"), "unsafe impl Send for X {}\n#[global_allocator]\n");
        }
        let errs = guest_unsafe(&f.0);
        assert_eq!(errs.len(), 2, "{errs:?}");
        assert!(errs.iter().all(|e| e.contains("global_allocator") && !e.contains("heap.rs")), "{errs:?}");
        put("guest-dlls/ntdll/src/heap.rs", "unsafe fn f() {}\n");
        assert_eq!(guest_unsafe(&f.0).len(), 3);
    }

    #[test]
    fn path_rule_rejects_only_paths_that_leave_the_crate() {
        assert!(path_outside_crate("x", "#[path = \"../../../crates/pe/src/resource_file.rs\"]").is_some());
        assert!(path_outside_crate("x", "#[path = \"..\\\\other\\\\eh.rs\"]").is_some());
        assert_eq!(path_outside_crate("x", "#[path = \"audio_tests.rs\"]"), None);
        assert_eq!(path_outside_crate("x", "#[path = \"math_reference/bessel.rs\"]"), None);
        assert_eq!(path_outside_crate("x", "mod tests;"), None);
    }

    #[test]
    fn raw_allocation_rule_finds_calls_outside_their_homes() {
        let dll = "guest-dlls/user32/src/edit.rs";
        assert!(raw_allocation(dll, "    k::RtlAllocateHeap(heap(), 0, n)").is_some());
        assert!(raw_allocation(dll, "let p = imports::HeapAlloc(h, 0, 8);").is_some());
        assert!(raw_allocation(dll, "SysAllocStringLen(p, n)").is_some());
        assert!(raw_allocation(dll, "if x { GlobalFree(m) } else { 0 }").is_some());
        // Not a call, a definition, another name, or a home.
        assert_eq!(raw_allocation(dll, "pub extern \"system\" fn HeapAlloc(h: u64) -> u64 {"), None);
        assert_eq!(raw_allocation(dll, "fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;"), None);
        assert_eq!(raw_allocation(dll, "MyHeapAlloc(1)"), None);
        assert_eq!(raw_allocation(dll, "let f = HeapAlloc;"), None);
        assert_eq!(raw_allocation(dll, "HeapAllocEx(1)"), None);
        assert_eq!(raw_allocation("guest-dlls/user32/src/imports.rs", "RtlAllocateHeap(a, b, c)"), None);
        assert_eq!(raw_allocation("guest-dlls/guest-common/src/heap.rs", "RtlAllocateHeap(a, b, c)"), None);
        assert_eq!(raw_allocation("crates/rtl/src/lib.rs", "RtlAllocateHeap(a, b, c)"), None);
    }

    #[test]
    fn computed_address_rule_finds_accessors_on_computed_addresses() {
        let dll = "guest-dlls/user32/src/edit.rs";
        let host = "crates/runtime/src/geometry.rs";
        assert!(computed_address(dll, "let v = read_u32(p + 8);").is_some());
        assert!(computed_address(dll, "    ptr::write_u64(base + OFF_X, v);").is_some());
        assert!(computed_address(dll, "store_u32(x.wrapping_add(4), 1)").is_some());
        assert!(computed_address(dll, "ptr::read_u64(p - 16) != align").is_some());
        assert!(computed_address(dll, "write_u16(dst + 2 * n as u64, 0)").is_some());
        assert!(computed_address(dll, "fetch_add_u32(this + REFS, 1)").is_some());
        assert!(computed_address(dll, "ptr::write_u32(lp, ptr::read_u32(a.at(i) + B_ID));").is_some());
        assert!(computed_address(dll, "if read_u32(at) == 0 && load_u64(at + 8) == 0 {").is_some());
        assert!(computed_address(host, "let mm = self.mem.read_u64(addr + 0x10)?;").is_some());
        assert!(computed_address(host, "mem.read_u64(p.checked_add(8).ok_or(E)?)").is_some());
        // crt and rtl pass the memory first to their free accessors.
        assert!(computed_address("crates/crt/src/cxxeh/fh3.rs", "read_u32(m, at + 12)?").is_some());
        assert!(computed_address("crates/rtl/src/except.rs", "write_u32(env, dc + d::SCOPE, i + 1)?;").is_some());
        assert!(computed_address("crates/rtl/src/heap.rs", "m.write_u64(seg + 8, size);").is_some());
    }

    #[test]
    fn computed_address_rule_passes_other_calls() {
        let dll = "guest-dlls/user32/src/edit.rs";
        // Definitions, plain addresses, value arithmetic, slices.
        assert_eq!(computed_address(dll, "pub fn read_u32(addr: u64) -> u32 {"), None);
        assert_eq!(computed_address(dll, "fn write_u64(&self, addr: u64, v: u64) {"), None);
        assert_eq!(computed_address(dll, "let v = read_u32(p);"), None);
        assert_eq!(computed_address(dll, "write_u32(addr, a + b);"), None);
        assert_eq!(computed_address(dll, "ptr::write_u64(count_at, count + 1);"), None);
        assert_eq!(computed_address(dll, "let v = read_u32(&b[o + 4..o + 8]);"), None);
        assert_eq!(computed_address(dll, "read_u32(field(c, OFF + 4))"), None);
        assert_eq!(computed_address(dll, "read_u64(-8i64 as u64)"), None);
        // Not an accessor, not a call, another name.
        assert_eq!(computed_address(dll, "teb_read_u32(off + 8)"), None);
        assert_eq!(computed_address(dll, "h.write_u64s(at + 8, &v)"), None);
        assert_eq!(computed_address(dll, "read_file(p + 8)"), None);
        assert_eq!(computed_address(dll, "let f = read_u32; f(p + 8)"), None);
        // Rule 10's ordered stores take their offsets from a struct.
        assert_eq!(computed_address(dll, "store_u32(at + offset_of!(KSystemTime, high2), h)"), None);
        // The accessors' homes, and crt's address in second place.
        assert_eq!(computed_address("guest-dlls/guest-common/src/ptr.rs", "read_u8(addr + n)"), None);
        assert_eq!(computed_address("crates/guest-mem/tests/direct.rs", "m.read_u64(addr + 1)"), None);
        assert_eq!(computed_address("crates/crt/src/cxxeh/fh3.rs", "read_u32(m, at)? + 1"), None);
    }

    /// A warning rule is an error in the files of its deny list only.
    #[test]
    fn warning_rule_is_an_error_in_its_deny_list() {
        let f = Fixture::new("deny-in");
        let put = |rel: &str, text: &str| util::write(&f.0.join(rel), text).unwrap();
        put("guest-dlls/user32/src/a.rs", "read_u32(p + 8);\n");
        put("guest-dlls/user32/src/b.rs", "// read_u32(p + 8)\nread_u32(p);\nwrite_u64(q + 16, 0);\n");
        put("crates/runtime/src/c.rs", "mem.read_u32(p + 8)?;\n");
        let rule = |deny_in: &'static [&'static str]| {
            [SourceRule { name: "computed-address", deny: false, deny_in, check: computed_address }]
        };
        assert!(source_findings(&f.0, &rule(&[]), false).is_empty());
        let errs = source_findings(&f.0, &rule(&["guest-dlls/user32/src/b.rs"]), false);
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(errs[0].starts_with("guest-dlls/user32/src/b.rs:3: `write_u64`"), "{errs:?}");
        assert_eq!(SOURCE_RULES[2].deny_in, &COMPUTED_ADDRESS_DENIED);
        assert!(SOURCE_RULES[..2].iter().all(|r| r.deny && r.deny_in.is_empty()));
    }

    #[test]
    fn nt_layer_dependency_check_requires_its_root_manifest() {
        let f = Fixture::new("missing");
        assert_eq!(nt_layer_deps(&f.0).len(), 1);
    }

    #[test]
    fn nt_layer_dependency_check_rejects_each_forbidden_crate() {
        let f = Fixture::new("direct");
        for name in NT_LAYER_FORBIDDEN {
            f.manifest("nt-layer", &format!("[dependencies]\n{name}.workspace = true\n"));
            assert_eq!(nt_layer_deps(&f.0), vec![format!("nt-layer depends on {name} (via nt-layer -> {name})")]);
        }
    }

    #[test]
    fn nt_layer_dependency_check_walks_transitive_dependencies() {
        let f = Fixture::new("transitive");
        f.manifest("nt-layer", "[dependencies]\nnt-abi.workspace = true\n");
        f.manifest("nt-abi", "[dependencies]\npe.workspace = true\n");
        assert_eq!(nt_layer_deps(&f.0), vec!["nt-layer depends on pe (via nt-layer -> nt-abi -> pe)"]);
    }

    #[test]
    fn nt_layer_dependency_check_handles_cycles_and_external_leaves() {
        let f = Fixture::new("cycle");
        f.manifest("nt-layer", "[dependencies]\nnt-abi.workspace = true\nexternal = \"1\"\n");
        f.manifest("nt-abi", "[dependencies]\nnt-layer.workspace = true\n");
        assert!(nt_layer_deps(&f.0).is_empty());
    }

    #[test]
    fn nt_layer_dependency_check_ignores_nonproduction_dependencies() {
        let f = Fixture::new("dev");
        f.manifest(
            "nt-layer",
            "[dev-dependencies]\nloader.workspace = true\n[build-dependencies]\npe.workspace = true\n",
        );
        assert!(nt_layer_deps(&f.0).is_empty());
    }
}
