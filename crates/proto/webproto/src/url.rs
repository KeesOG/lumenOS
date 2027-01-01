//! Web addresses (the WHATWG URL standard's web part): `https://host[:port]/path?query`. Plain `http` is not one: what
//! it carries anyone on the way can read and change.

use std::fmt;

/// An address in the one form it is sent in: host in lower case, the path and query escaped, no fragment.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Url {
    pub host: String,
    pub port: u16,
    /// Path and query, starting with `/`.
    pub target: String,
}

const MAX: usize = 8 * 1024;

impl Url {
    pub fn parse(s: &str) -> Option<Url> {
        let scheme = s.get(..8)?;
        if s.len() > MAX || !scheme.eq_ignore_ascii_case("https://") {
            return None;
        }
        let rest = s.get(8..)?.split('#').next()?;
        let end = rest.find(['/', '?', '\\']).unwrap_or(rest.len());
        let (site, target) = rest.split_at_checked(end)?;
        // A name and password before the host (`user@host`) is how a link hides where it goes: refused with the host.
        let (host, port) = match site.split_once(':') {
            Some((h, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => (h, p.parse().ok()?),
            Some(_) => return None,
            None => (site, 443),
        };
        let host = host.to_ascii_lowercase();
        (is_host(&host) && port != 0).then_some(())?;
        let mut t = String::with_capacity(target.len().saturating_add(1));
        if !target.starts_with('/') {
            t.push('/');
        }
        for b in target.bytes() {
            match b {
                b'!'..=b'~' if !b"\"<>\\^`{|}".contains(&b) => t.push(char::from(b)),
                _ => t += &format!("%{b:02X}"),
            }
        }
        Some(Url { host, port, target: t })
    }
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.port {
            443 => write!(f, "https://{}{}", self.host, self.target),
            p => write!(f, "https://{}:{p}{}", self.host, self.target),
        }
    }
}

/// Whether `h` is a name in DNS with a dot in it, not ending in a number: an address in digits is no site, and has
/// forms (`127.1`, `0x7f.1`) that different readers take differently.
pub fn is_host(h: &str) -> bool {
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
            && !l.starts_with('-')
            && !l.ends_with('-')
    };
    let last = h.rsplit('.').next().unwrap_or_default();
    h.len() <= 253 && h.contains('.') && h.split('.').all(label) && !last.starts_with(|c: char| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_in_one_form() {
        for (from, to) in [
            ("https://Example.COM", "https://example.com/"),
            ("HTTPS://example.com:443/a b?q=é#top", "https://example.com/a%20b?q=%C3%A9"),
            ("https://example.com:8443?x", "https://example.com:8443/?x"),
            ("https://a.b/%20%zz", "https://a.b/%20%zz"),
        ] {
            let u = Url::parse(from).unwrap();
            assert_eq!(u.to_string(), to);
            assert_eq!(Url::parse(to), Some(u), "the same again");
        }
    }

    #[test]
    fn what_is_no_web_address() {
        for s in [
            "",
            "https://",
            "http://example.com/",
            "https://localhost/",
            "https://192.168.1.1/",
            "https://0x7f.1/",
            "https://[::1]/",
            "https://user@example.com/",
            "https://good.com:80@evil.com/",
            "https://example.com:0/",
            "https://example.com:99999/",
            "https://example.com:/",
            "https://exa mple.com/",
            "https://ex\r\nample.com/",
            "https://-a.com/",
            "https://a..com/",
            "https://münchen.de/",
            "httpsé//a.com",
        ] {
            assert_eq!(Url::parse(s), None, "{s:?}");
        }
    }
}
