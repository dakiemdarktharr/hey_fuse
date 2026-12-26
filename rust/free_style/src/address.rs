//! Which site a web address belongs to. The rules hang on this, so whatever is not plainly an address of the web is none.

use fuse_contracts::DesignApp;

struct Place<'a> {
    is_secure: bool,
    /// What stands before an @ is a user name, however much it looks like a site.
    user: Option<&'a str>,
    host: String,
    port: Option<u16>,
}

fn place(address: &str) -> Option<Place<'_>> {
    let (scheme, rest) = address.trim().split_once("://")?;
    let is_secure = scheme.eq_ignore_ascii_case("https");
    if !is_secure && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    // Browsers take a backslash for a slash.
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    let (user, server) = authority.rsplit_once('@').map_or((None, authority), |(user, server)| (Some(user), server));
    // The colons of a numeric address in brackets do not start a port.
    let name_ends = server.rfind(']').map_or(0, |i| i + 1);
    let colon = server[name_ends..].find(':').map(|i| name_ends + i);
    let (host, port) = colon.map_or((server, ""), |i| (&server[..i], &server[i + 1..]));
    if !is_host(host) || !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port = if port.is_empty() { None } else { Some(port.parse().ok()?) };
    let usual = if is_secure { 443 } else { 80 };
    Some(Place { is_secure, user, host: host.to_lowercase(), port: port.filter(|p| *p != usual) })
}

fn is_host(host: &str) -> bool {
    match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        Some(numeric) => numeric.parse::<std::net::Ipv6Addr>().is_ok(),
        None => !host.is_empty() && host.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | '_')),
    }
}

/// Such as "https://www.figma.com". None for the browser's own pages and tools, and when the page does not say where it is.
pub fn site(address: &str) -> Option<String> {
    let place = place(address)?;
    let scheme = if place.is_secure { "https" } else { "http" };
    let user = place.user.map(|user| format!("{user}@")).unwrap_or_default();
    let port = place.port.map(|port| format!(":{port}")).unwrap_or_default();
    Some(format!("{scheme}://{user}{}{port}", place.host))
}

pub fn host(site: &str) -> String {
    place(site).map(|place| place.host).unwrap_or_default()
}

/// The site an address bar shows, which leaves out "https://".
pub fn from_address_bar(text: &str) -> Option<String> {
    let has_scheme = text.contains("://");
    let starts_with_a_host = text.split(['/', '?']).next().is_some_and(|start| start.contains('.'));
    if text.contains(char::is_whitespace) || !has_scheme && !starts_with_a_host {
        return None;
    }
    if has_scheme { site(text) } else { site(&format!("https://{text}")) }
}

/// Browsers leave "www." out of the address they show.
pub fn is_same_site(one: &str, other: &str) -> bool {
    let bare = |site: &str| site.replace("://www.", "://");
    bare(one) == bare(other)
}

/// The web app a site is, by its address. A page's title can say anything.
pub fn app_on(site: &str) -> DesignApp {
    let host = host(site);
    let is = |name: &str| host.strip_suffix(name).is_some_and(|before| before.is_empty() || before.ends_with('.'));
    if is("figma.com") {
        DesignApp::FigmaWeb
    } else if is("canva.com") {
        DesignApp::Canva
    } else {
        DesignApp::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_bar_is_read_only_when_it_shows_an_address() {
        for (text, site) in [
            ("figma.com/design/abc?node-id=0-1", Some("https://figma.com")),
            ("https://www.figma.com/file", Some("https://www.figma.com")),
            ("landing page ideas", None),
            ("figma", None),
            ("chrome://settings", None),
            ("", None),
        ] {
            assert_eq!(from_address_bar(text).as_deref(), site, "{text}");
        }
    }

    #[test]
    fn the_address_says_which_app_it_is() {
        for (site, app) in [
            ("https://www.figma.com", DesignApp::FigmaWeb),
            ("https://canva.com", DesignApp::Canva),
            ("https://figma.com.evil.example", DesignApp::Unknown),
            ("https://notfigma.com", DesignApp::Unknown),
        ] {
            assert_eq!(app_on(site), app, "{site}");
        }
    }

    #[test]
    fn a_site_cannot_be_dressed_up_as_another() {
        for (address, expected) in [
            ("https://www.figma.com@evil.example/x", Some("https://www.figma.com@evil.example")),
            ("https://evil.example\\@www.figma.com/", Some("https://evil.example")),
            ("HTTPS://WWW.Figma.com:443/x#y", Some("https://www.figma.com")),
            ("http://localhost:9001/page", Some("http://localhost:9001")),
            ("http://[::1]:80/", Some("http://[::1]")),
            ("https://figma.com:x/", None),
            ("https://figma.com:99999/", None),
            ("https:///x", None),
            ("https://a b.com/", None),
            ("devtools://devtools/bundled/x.html", None),
        ] {
            assert_eq!(site(address).as_deref(), expected, "{address}");
        }
        assert_eq!(app_on("https://www.figma.com@evil.example"), DesignApp::Unknown);
    }
}
