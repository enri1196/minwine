//! Rendering of the host report: JSON for `minwine doctor --json` and
//! `cargo xtask m9-host-check`, and plain text otherwise. The JSON is written
//! by hand (no serialisation dependency, D10).

use std::fmt::Write;

use crate::capability::{MINIMUM_KERNEL, REFERENCE_KERNEL, Report};

/// Schema tag of the JSON document. Bump it when a field changes meaning.
pub const SCHEMA: &str = "minwine-doctor/1";

/// Quote and escape a string as a JSON string literal.
pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_opt(s: Option<&str>) -> String {
    s.map_or_else(|| "null".to_owned(), json_string)
}

fn json_list(items: &[String]) -> String {
    let parts: Vec<String> = items.iter().map(|s| json_string(s)).collect();
    format!("[{}]", parts.join(", "))
}

/// The report as one JSON document.
pub fn to_json(r: &Report, requested: crate::capability::ProbeRequest) -> String {
    let meets_minimum = r.kernel_version.map_or("null".to_owned(), |v| (v >= MINIMUM_KERNEL).to_string());
    let matches_reference = r.kernel_version.map_or("null".to_owned(), |v| (v == REFERENCE_KERNEL).to_string());
    let mut out = String::new();
    out.push_str("{\n");
    let _ = writeln!(out, "  \"schema\": {},", json_string(SCHEMA));
    let _ = writeln!(
        out,
        "  \"kernel\": {{\"release\": {}, \"version\": {}, \"minimum\": {}, \"reference\": {}, \"meets_minimum\": {meets_minimum}, \"matches_reference\": {matches_reference}}},",
        json_opt(r.kernel_release.as_deref()),
        json_opt(r.kernel_version.map(|v| v.to_string()).as_deref()),
        json_string(&MINIMUM_KERNEL.to_string()),
        json_string(&REFERENCE_KERNEL.to_string()),
    );
    let _ = writeln!(
        out,
        "  \"sdl\": {{\"built\": {}, \"version\": {}, \"pinned\": {}, \"reason\": {}}},",
        r.sdl.built,
        json_opt(r.sdl.version.as_deref()),
        json_string(r.sdl.pinned),
        json_opt(r.sdl.reason.as_deref()),
    );
    let _ = writeln!(out, "  \"requested\": {{\"display\": {}, \"audio\": {}}},", requested.display, requested.audio);
    out.push_str("  \"checks\": [\n");
    for (i, c) in r.checks.iter().enumerate() {
        let sep = if i + 1 == r.checks.len() { "" } else { "," };
        let _ = writeln!(
            out,
            "    {{\"id\": {}, \"layer\": {}, \"requirement\": {}, \"outcome\": {}, \"detail\": {}}}{sep}",
            json_string(c.id),
            json_string(c.layer.label()),
            json_string(c.requirement.label()),
            json_string(c.outcome.label()),
            json_string(c.outcome.detail()),
        );
    }
    out.push_str("  ],\n");
    out.push_str("  \"profiles\": [\n");
    for (i, p) in r.profiles.iter().enumerate() {
        let sep = if i + 1 == r.profiles.len() { "" } else { "," };
        let _ = writeln!(
            out,
            "    {{\"name\": {}, \"purpose\": {}, \"supported\": {}, \"missing\": {}}}{sep}",
            json_string(p.name),
            json_string(p.purpose),
            p.supported,
            json_list(&p.missing),
        );
    }
    out.push_str("  ],\n");
    let _ = writeln!(out, "  \"linux_core_supported\": {}", r.linux_core_supported());
    out.push_str("}\n");
    out
}

/// The report for a person reading a terminal.
pub fn to_text(r: &Report) -> String {
    let mut out = String::new();
    let kernel = r.kernel_release.as_deref().unwrap_or("unknown");
    let _ = writeln!(out, "kernel {kernel} (minimum {MINIMUM_KERNEL}, reference {REFERENCE_KERNEL})");
    let _ = writeln!(
        out,
        "sdl    {} (pin {})",
        if r.sdl.built {
            format!("built, {}", r.sdl.version.as_deref().unwrap_or("?"))
        } else {
            "not built".to_owned()
        },
        r.sdl.pinned
    );
    out.push_str("checks\n");
    for c in &r.checks {
        let _ = writeln!(
            out,
            "  {:<24} {:<9} {:<15} {:<9} {}",
            c.id,
            c.requirement.label(),
            c.layer.label(),
            c.outcome.label(),
            c.outcome.detail()
        );
    }
    out.push_str("profiles\n");
    for p in &r.profiles {
        let _ = writeln!(out, "  {:<16} {}", p.name, if p.supported { "supported" } else { "not supported" });
        for m in &p.missing {
            let _ = writeln!(out, "      - {m}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capability::{ProbeRequest, evaluate, healthy_facts};

    #[test]
    fn strings_are_escaped_for_json() {
        assert_eq!(json_string("a\"b\\c\n\u{1}"), "\"a\\\"b\\\\c\\n\\u0001\"");
    }

    #[test]
    fn the_document_has_the_schema_and_the_core_verdict() {
        let facts = healthy_facts();
        let report = evaluate(&facts);
        let json = to_json(&report, ProbeRequest { display: false, audio: false });
        assert!(json.contains("\"schema\": \"minwine-doctor/1\""));
        assert!(json.contains("\"linux_core_supported\": true"));
        assert!(json.contains("\"id\": \"io_uring.setup\""));
        assert!(json.contains("\"name\": \"gui-wayland\""));
        assert!(json.trim_end().ends_with('}'));
    }

    #[test]
    fn the_text_report_lists_unsupported_profiles_with_reasons() {
        let mut facts = healthy_facts();
        facts.wayland_socket = crate::capability::Outcome::Missing("WAYLAND_DISPLAY is not set".into());
        let text = to_text(&evaluate(&facts));
        assert!(text.contains("gui-wayland"));
        assert!(
            text.contains("wayland.socket: missing WAYLAND_DISPLAY is not set")
                || text.contains("WAYLAND_DISPLAY is not set")
        );
    }
}
