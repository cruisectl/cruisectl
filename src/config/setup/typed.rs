//! Sites of Jira, as somebody types or pastes them.

use crate::domain::cloud_site;

/// The host name of a site in Jira Cloud, also from any address there.
pub fn typed_site(text: &str) -> Option<String> {
    let host = without_scheme(text.trim()).split(['/', '?', '#']).next()?;
    cloud_site(host)
}

fn without_scheme(address: &str) -> &str {
    let is_web = |scheme: &str| {
        ["https", "http"]
            .iter()
            .any(|x| scheme.eq_ignore_ascii_case(x))
    };
    match address.split_once("://") {
        Some((scheme, rest)) if is_web(scheme) => rest,
        _ => address,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_taken_from_any_address_in_the_browser() {
        for text in [
            "example.atlassian.net",
            " Example.atlassian.net/ ",
            "https://example.atlassian.net",
            "HTTPS://example.atlassian.net/",
            "https://example.atlassian.net/jira/software/projects/PAY/boards/7",
            "https://example.atlassian.net/browse/PAY-12?filter=1#comment",
            "https://example.atlassian.net#top",
            "https://example.atlassian.net?x=https://example.com",
            "example.atlassian.net/login?next=https://example.com/",
        ] {
            let site = typed_site(text);
            assert_eq!(site.as_deref(), Some("example.atlassian.net"), "{text}");
        }
        // The login goes there, so nothing that only looks like it is one.
        for text in [
            "",
            "example",
            "https://",
            "https://jira.example.com/browse/PAY-12",
            "https://example.com/example.atlassian.net",
            "https://example.com?https://example.atlassian.net",
            "https://example.atlassian.net.example.com/",
            "https://alex@example.atlassian.net/",
            "https://example.com\\example.atlassian.net",
            "ftp://example.atlassian.net",
        ] {
            assert_eq!(typed_site(text), None, "{text}");
        }
    }
}
