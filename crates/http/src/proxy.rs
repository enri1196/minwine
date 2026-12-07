//! Which proxy a request goes through (D750 item 8, inferred): none, the
//! host's environment (`DEFAULT_PROXY`, `AUTOMATIC_PROXY`), or the
//! session's named list (`NAMED_PROXY`). Proxies are HTTP proxies.

use crate::url::Url;

/// One proxy server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    pub port: u16,
}

/// A session's proxy rule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Proxy {
    /// For `http` URLs.
    pub http: Option<Server>,
    /// For `https` URLs.
    pub https: Option<Server>,
    /// Hosts that go direct.
    bypass: Vec<String>,
    /// `<local>`: hosts without a dot go direct.
    local: bool,
}

/// `[http://]host[:port][/...]`, port 80 when none.
fn server(s: &str) -> Option<Server> {
    let s = s.trim();
    let s = s.strip_prefix("http://").or_else(|| s.strip_prefix("HTTP://")).unwrap_or(s);
    let s = s.split('/').next().unwrap_or("");
    let s = s.rsplit_once('@').map_or(s, |(_, h)| h);
    if s.is_empty() || s.contains("://") {
        return None;
    }
    let (host, port) = if let Some(v6) = s.strip_prefix('[') {
        let (h, after) = v6.split_once(']')?;
        (h, after.strip_prefix(':'))
    } else {
        match s.rsplit_once(':') {
            Some((h, p)) if !h.contains(':') => (h, Some(p)),
            _ => (s, None),
        }
    };
    let port = match port {
        Some(p) => p.parse().ok()?,
        None => 80,
    };
    (!host.is_empty()).then(|| Server { host: host.to_string(), port })
}

fn split_list(s: &str) -> impl Iterator<Item = &str> {
    s.split([' ', ';', ',', '\t']).map(str::trim).filter(|e| !e.is_empty())
}

fn wild(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((head, rest)) => {
            let Some(t) = text.strip_prefix(head) else { return false };
            (0..=t.len()).any(|i| t.is_char_boundary(i) && wild(rest, &t[i..]))
        }
    }
}

impl Proxy {
    /// Direct.
    pub fn direct() -> Proxy {
        Proxy::default()
    }

    /// `WINHTTP_ACCESS_TYPE_NAMED_PROXY`'s lists (Learn's format:
    /// `[<scheme>=][http://]<server>[:<port>]` entries; bypass entries with
    /// `*` and `<local>`). `None` if no entry is usable.
    pub fn named(list: &str, bypass: &str) -> Option<Proxy> {
        let mut p = Proxy::default();
        let (mut any, mut http, mut https) = (None, None, None);
        for e in split_list(list) {
            match e.split_once('=') {
                Some((scheme, v)) => match scheme.to_ascii_lowercase().as_str() {
                    "http" => http = server(v).or(http),
                    "https" => https = server(v).or(https),
                    _ => {}
                },
                None => any = server(e).or(any),
            }
        }
        p.http = http.or_else(|| any.clone());
        p.https = https.or(any);
        if p.http.is_none() && p.https.is_none() {
            return None;
        }
        p.set_bypass(bypass);
        Some(p)
    }

    /// The host's environment: `http_proxy`, `https_proxy`, `no_proxy`
    /// (each lower-case first, then upper-case), as `get` gives them.
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Proxy {
        let var = |n: &str| get(n).or_else(|| get(&n.to_ascii_uppercase())).filter(|v| !v.trim().is_empty());
        let mut p = Proxy {
            http: var("http_proxy").and_then(|v| server(&v)),
            https: var("https_proxy").and_then(|v| server(&v)),
            ..Proxy::default()
        };
        if let Some(n) = var("no_proxy") {
            for e in split_list(&n) {
                let e = e.trim_start_matches('.');
                if e == "*" {
                    p.bypass.push("*".into());
                } else {
                    p.bypass.push(e.to_ascii_lowercase());
                    p.bypass.push(format!("*.{}", e.to_ascii_lowercase()));
                }
            }
        }
        p
    }

    fn set_bypass(&mut self, list: &str) {
        for e in split_list(list) {
            if e.eq_ignore_ascii_case("<local>") {
                self.local = true;
            } else {
                let e = e.trim_start_matches("http://").trim_start_matches("https://");
                self.bypass.push(e.to_ascii_lowercase());
            }
        }
    }

    /// The proxy for `url`, or `None` to go direct.
    pub fn for_url(&self, url: &Url) -> Option<&Server> {
        let s = if url.secure { self.https.as_ref() } else { self.http.as_ref() }?;
        let host = url.host.to_ascii_lowercase();
        if self.local && !host.contains('.') {
            return None;
        }
        if self.bypass.iter().any(|b| wild(b, &host) || wild(b, &format!("{host}:{}", url.port))) {
            return None;
        }
        Some(s)
    }
}
