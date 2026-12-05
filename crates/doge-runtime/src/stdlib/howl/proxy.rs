//! Which proxy, if any, an HTTP request goes through, read from the
//! environment the way curl and Python read it.

use std::net::IpAddr;

use crate::display::Quoted;
use crate::error::{DogeError, DogeResult};

pub(super) const PROXY_HINT: &str = "set it like http://proxy.example:8080";

/// The proxy `url` goes through, from `HTTPS_PROXY` or `HTTP_PROXY` by its
/// scheme, unless `NO_PROXY` exempts its host; lower-case names win, as in curl
/// and Python. Loopback is never proxied. `HTTP_PROXY` in upper case is ignored
/// when `REQUEST_METHOD` is set: in a CGI script any client can set it (httpoxy).
pub(super) fn proxy_for(
    url: &str,
    env: &dyn Fn(&str) -> Option<String>,
) -> DogeResult<Option<String>> {
    let Some((scheme, rest)) = url.split_once("://") else {
        return Ok(None);
    };
    let cgi = env("REQUEST_METHOD").is_some();
    let names: &[&str] = match scheme.to_ascii_lowercase().as_str() {
        "https" => &["https_proxy", "HTTPS_PROXY"],
        "http" if cgi => &["http_proxy"],
        "http" => &["http_proxy", "HTTP_PROXY"],
        _ => return Ok(None),
    };
    let Some(proxy) = names
        .iter()
        .find_map(|name| env(name).filter(|value| !value.is_empty()))
    else {
        return Ok(None);
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let (host, port) = split_host_port(host_port);
    let default_port = if scheme.eq_ignore_ascii_case("https") {
        443
    } else {
        80
    };
    let port = port.unwrap_or(default_port);
    let no_proxy = env("no_proxy")
        .or_else(|| env("NO_PROXY"))
        .unwrap_or_default();
    if is_loopback(&host) || bypasses(&no_proxy, &host, port) {
        return Ok(None);
    }
    let scheme = proxy.split_once("://").map(|(scheme, _)| scheme);
    if let Some(scheme) = scheme.filter(|scheme| !scheme.eq_ignore_ascii_case("http")) {
        return Err(DogeError::value_error(format!(
            "howl can use only an http:// proxy, but the environment names {}",
            Quoted(&format!("{scheme}://"))
        ))
        .with_hint(PROXY_HINT));
    }
    Ok(Some(proxy))
}

/// `host` lower-cased and without IPv6 brackets, and the port if one is given.
fn split_host_port(host_port: &str) -> (String, Option<u16>) {
    let (host, port) = match host_port.strip_prefix('[') {
        Some(v6) => match v6.split_once(']') {
            Some((host, rest)) => (host, rest.strip_prefix(':')),
            None => (v6, None),
        },
        None => match host_port.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => (host, Some(port)),
            _ => (host_port, None),
        },
    };
    (
        host.trim_end_matches('.').to_ascii_lowercase(),
        port.and_then(|port| port.parse().ok()),
    )
}

fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Whether one comma-separated `NO_PROXY` entry covers `host:port`: `*` covers
/// every host, `example.com` the domain and its subdomains, `.example.com` the
/// subdomains only, an IP itself, `10.0.0.0/8` its block, and a `:port` suffix
/// narrows any of them to that port.
fn bypasses(no_proxy: &str, host: &str, port: u16) -> bool {
    no_proxy.split(',').map(str::trim).any(|entry| {
        if entry == "*" {
            return true;
        }
        let (pattern, entry_port) = if entry.contains('/') {
            (entry.to_ascii_lowercase(), None)
        } else {
            split_host_port(entry)
        };
        if pattern.is_empty() || entry_port.is_some_and(|wanted| wanted != port) {
            return false;
        }
        if let Some((net, bits)) = pattern.split_once('/') {
            return in_block(host, net, bits);
        }
        match pattern.strip_prefix('.') {
            Some(domain) => host.ends_with(&format!(".{domain}")),
            None => host == pattern || host.ends_with(&format!(".{pattern}")),
        }
    })
}

fn in_block(host: &str, net: &str, bits: &str) -> bool {
    let (Ok(host), Ok(net), Ok(bits)) = (
        host.parse::<IpAddr>(),
        net.parse::<IpAddr>(),
        bits.parse::<u32>(),
    ) else {
        return false;
    };
    let wide = |ip: IpAddr| -> (u128, u32) {
        match ip {
            IpAddr::V4(v4) => (u128::from(u32::from(v4)) << 96, 32),
            IpAddr::V6(v6) => (u128::from(v6), 128),
        }
    };
    let ((host, width), (net, net_width)) = (wide(host), wide(net));
    if width != net_width || bits > width {
        return false;
    }
    let mask = u128::MAX
        .checked_shl(u128::BITS.saturating_sub(bits))
        .unwrap_or(0);
    host & mask == net & mask
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    fn proxy(url: &str, pairs: &[(&str, &str)]) -> Option<String> {
        proxy_for(url, &env_of(pairs)).unwrap()
    }

    #[test]
    fn the_scheme_picks_the_proxy_variable() {
        let env = [
            ("HTTPS_PROXY", "http://secure:1"),
            ("HTTP_PROXY", "http://plain:2"),
        ];
        assert_eq!(
            proxy("https://example.com/", &env).as_deref(),
            Some("http://secure:1")
        );
        assert_eq!(
            proxy("http://example.com/", &env).as_deref(),
            Some("http://plain:2")
        );
        assert_eq!(proxy("http://example.com/", &[]), None);
        let both = [
            ("http_proxy", "http://lower:1"),
            ("HTTP_PROXY", "http://upper:2"),
        ];
        assert_eq!(
            proxy("http://example.com", &both).as_deref(),
            Some("http://lower:1")
        );
    }

    #[test]
    fn cgi_ignores_an_upper_case_http_proxy() {
        let env = [("HTTP_PROXY", "http://evil:1"), ("REQUEST_METHOD", "GET")];
        assert_eq!(proxy("http://example.com/", &env), None);
        let env = [("http_proxy", "http://ok:1"), ("REQUEST_METHOD", "GET")];
        assert_eq!(
            proxy("http://example.com/", &env).as_deref(),
            Some("http://ok:1")
        );
    }

    #[test]
    fn no_proxy_and_loopback_go_direct() {
        let with = |no_proxy: &'static str| [("HTTPS_PROXY", "http://p:1"), ("NO_PROXY", no_proxy)];
        let direct = |url: &str, no_proxy: &'static str| proxy(url, &with(no_proxy)).is_none();
        assert!(direct("https://example.com/", "*"));
        assert!(direct("https://example.com/", "example.com"));
        assert!(direct("https://api.Example.com/x", "example.com"));
        assert!(!direct("https://example.com/", ".example.com"));
        assert!(direct("https://a.example.com/", ".example.com"));
        assert!(!direct("https://notexample.com/", "example.com"));
        assert!(direct("https://example.com/", "other.org, example.com"));
        assert!(direct("https://10.1.2.3/", "10.0.0.0/8"));
        assert!(!direct("https://11.1.2.3/", "10.0.0.0/8"));
        assert!(direct("https://[fd00::1]:8443/", "fd00::/8"));
        assert!(direct("https://example.com:8443/", "example.com:8443"));
        assert!(!direct("https://example.com/", "example.com:8443"));
        assert!(direct("https://user@example.com/", "example.com"));
        for loopback in [
            "http://localhost:1/",
            "https://127.0.0.1/",
            "https://[::1]/",
            "http://a.localhost/",
        ] {
            assert!(direct(loopback, ""), "{loopback}");
        }
    }

    #[test]
    fn only_an_http_proxy_is_usable() {
        let env = [("HTTPS_PROXY", "socks5://p:1")];
        let err = proxy_for("https://example.com/", &env_of(&env)).unwrap_err();
        assert_eq!(
            err.message,
            "howl can use only an http:// proxy, but the environment names \"socks5://\""
        );
        assert_eq!(err.hint(), Some(PROXY_HINT));
        assert_eq!(
            proxy(
                "https://example.com/",
                &[("HTTPS_PROXY", "proxy.local:3128")]
            )
            .as_deref(),
            Some("proxy.local:3128")
        );
    }
}
