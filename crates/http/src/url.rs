//! The absolute `http`/`https` URLs a request follows (D750 items 5 and
//! 10): its target, a redirect's `Location` resolved against it (RFC 3986
//! §5.2), and the request target escaped as WinHTTP escapes an object
//! name.

/// An absolute `http` or `https` URL without its fragment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub secure: bool,
    /// Without brackets for an IPv6 literal.
    pub host: String,
    pub port: u16,
    /// Path and query, starting with `/`.
    pub target: String,
}

fn default_port(secure: bool) -> u16 {
    if secure { 443 } else { 80 }
}

fn strip_fragment(s: &str) -> &str {
    s.split('#').next().unwrap_or("")
}

impl Url {
    /// Parse an absolute `http` or `https` URL; `None` for anything else.
    /// User information is dropped.
    pub fn parse(s: &str) -> Option<Url> {
        let s = strip_fragment(s.trim());
        let colon = s.find(':')?;
        let secure = match s[..colon].to_ascii_lowercase().as_str() {
            "http" => false,
            "https" => true,
            _ => return None,
        };
        let rest = s[colon + 1..].strip_prefix("//")?;
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (auth, target) = rest.split_at(end);
        let auth = auth.rsplit_once('@').map_or(auth, |(_, h)| h);
        let (host, port) = if let Some(v6) = auth.strip_prefix('[') {
            let (h, after) = v6.split_once(']')?;
            let port = if after.is_empty() || after == ":" {
                default_port(secure)
            } else {
                after.strip_prefix(':')?.parse().ok()?
            };
            (h.to_string(), port)
        } else {
            match auth.split_once(':') {
                Some((h, "")) => (h.to_string(), default_port(secure)),
                Some((h, p)) => (h.to_string(), p.parse().ok()?),
                None => (auth.to_string(), default_port(secure)),
            }
        };
        if host.is_empty() {
            return None;
        }
        let target = if target.starts_with('/') { target.to_string() } else { format!("/{target}") };
        Some(Url { secure, host, port, target })
    }

    /// `host[:port]`, the port left out when it is the scheme's default;
    /// an IPv6 literal in brackets. The `Host` header's value.
    pub fn authority(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == default_port(self.secure) { host } else { format!("{host}:{}", self.port) }
    }

    /// `host:port` always: a `CONNECT` target.
    pub fn host_port(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        format!("{host}:{}", self.port)
    }

    pub fn scheme(&self) -> &'static str {
        if self.secure { "https" } else { "http" }
    }

    /// The URL as text.
    pub fn text(&self) -> String {
        format!("{}://{}{}", self.scheme(), self.authority(), self.target)
    }

    /// `reference` resolved against this URL (RFC 3986 §5.2), when the
    /// result is an `http` or `https` URL.
    pub fn join(&self, reference: &str) -> Option<Url> {
        let r = strip_fragment(reference.trim());
        let has_scheme = r
            .find(':')
            .is_some_and(|c| c > 0 && r[..c].bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b)))
            && !r.starts_with('/');
        if has_scheme {
            return Url::parse(r);
        }
        if let Some(net) = r.strip_prefix("//") {
            return Url::parse(&format!("{}://{net}", self.scheme()));
        }
        let (base_path, base_query) = match self.target.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (self.target.as_str(), None),
        };
        let target = if r.is_empty() {
            match base_query {
                Some(q) => format!("{base_path}?{q}"),
                None => base_path.to_string(),
            }
        } else if r.starts_with('?') {
            format!("{base_path}{r}")
        } else {
            let (path, query) = match r.split_once('?') {
                Some((p, q)) => (p, Some(q)),
                None => (r, None),
            };
            let merged = if path.starts_with('/') {
                path.to_string()
            } else {
                let dir = base_path.rfind('/').map_or("/", |i| &base_path[..=i]);
                format!("{dir}{path}")
            };
            let clean = remove_dot_segments(&merged);
            match query {
                Some(q) => format!("{clean}?{q}"),
                None => clean,
            }
        };
        Some(Url { target, ..self.clone() })
    }
}

/// RFC 3986 §5.2.4.
fn remove_dot_segments(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let segs: Vec<&str> = path.split('/').collect();
    let last = segs.len() - 1;
    for (i, s) in segs.iter().enumerate() {
        match *s {
            "." => {
                if i == last {
                    out.push("");
                }
            }
            ".." => {
                if out.len() > 1 {
                    out.pop();
                }
                if i == last {
                    out.push("");
                }
            }
            _ => out.push(s),
        }
    }
    let j = out.join("/");
    if j.starts_with('/') { j } else { format!("/{j}") }
}

/// The request target's escaping, from `WinHttpOpenRequest`'s flags (D750
/// item 10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Escape {
    /// `WINHTTP_FLAG_ESCAPE_PERCENT`: `%` is escaped too.
    pub percent: bool,
    /// `WINHTTP_FLAG_ESCAPE_DISABLE`: nothing is escaped.
    pub disable: bool,
    /// `WINHTTP_FLAG_ESCAPE_DISABLE_QUERY`: nothing after `?` is.
    pub disable_query: bool,
}

/// Whether `b` may stand in a request target as it is.
fn safe(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/?%".contains(&b)
}

/// `object` as a request target: unsafe bytes (spaces, controls, non-ASCII
/// as UTF-8, `"<>\^`{|}`) become `%XX` unless `esc` says otherwise; a
/// leading `/` is added when missing; `None` if the result still has a
/// byte a target cannot hold.
pub fn request_target(object: &str, esc: Escape) -> Option<String> {
    let mut out = String::new();
    if !object.starts_with('/') && !object.starts_with('*') {
        out.push('/');
    }
    let mut in_query = false;
    for &b in object.as_bytes() {
        if b == b'?' {
            in_query = true;
        }
        let keep = esc.disable || (in_query && esc.disable_query) || (safe(b) && !(b == b'%' && esc.percent));
        if keep {
            if b <= 0x20 || b >= 0x7f {
                return None;
            }
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Some(out)
}
