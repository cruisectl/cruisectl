//! Sites of Jira, and repos and Projects on GitHub, as somebody types or pastes them.

use super::find::on_github;
use crate::domain::{cloud_site, github_project, is_github_repo};

/// The host name of a site in Jira Cloud, also from any address there.
pub fn typed_site(text: &str) -> Option<String> {
    let host = without_scheme(text.trim()).split(['/', '?', '#']).next()?;
    cloud_site(host)
}

/// `owner/name` of a repo, also from an address of it on this host.
pub fn typed_repo(text: &str, host: &str) -> Option<String> {
    let text = text.trim();
    let name = match path_on(text, host) {
        Some(path) => {
            let mut parts = path.split('/');
            let (owner, name) = (parts.next()?, parts.next()?);
            // Addresses of people, companies and their Projects begin like this.
            if ["orgs", "users"].contains(&owner) {
                return None;
            }
            format!("{owner}/{}", name.strip_suffix(".git").unwrap_or(name))
        }
        None => match on_github(text, host) {
            Some(name) if !text.contains("://") => name,
            _ => text.trim_end_matches('/').to_string(),
        },
    };
    is_github_repo(&name).then_some(name)
}

/// Owner and number of a Project, such as `shop/7`, also from its address on this host.
pub fn typed_project(text: &str, host: &str) -> Option<String> {
    let text = text.trim();
    let name = match path_on(text, host) {
        Some(path) => {
            let parts: Vec<_> = path.split('/').collect();
            let ["orgs" | "users", owner, "projects", number, ..] = parts[..] else {
                return None;
            };
            format!("{owner}/{number}")
        }
        None => text.to_string(),
    };
    github_project(&name).is_some().then_some(name)
}

/// What comes behind the host in an address, without what only the browser needs.
fn path_on<'a>(text: &'a str, host: &str) -> Option<&'a str> {
    let (there, path) = without_scheme(text).split_once('/')?;
    let there = there.to_ascii_lowercase();
    if there.strip_prefix("www.").unwrap_or(&there) != host {
        return None;
    }
    path.split(['?', '#']).next()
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

    #[test]
    fn a_repo_has_a_name_and_an_address() {
        for text in [
            "shop/pay",
            " shop/pay ",
            "shop/pay/",
            "https://github.com/shop/pay",
            "https://GitHub.com/shop/pay.git",
            "https://www.github.com/shop/pay/",
            "github.com/shop/pay/issues",
            "http://github.com/shop/pay/issues/12",
            "https://github.com/shop/pay?tab=readme-ov-file",
            "https://github.com/shop/pay#install",
            "git@github.com:shop/pay.git",
        ] {
            let name = typed_repo(text, "github.com");
            assert_eq!(name.as_deref(), Some("shop/pay"), "{text}");
        }
        let of_a_company = typed_repo("https://shop.ghe.com/shop/pay", "shop.ghe.com");
        assert_eq!(of_a_company.as_deref(), Some("shop/pay"));
    }

    #[test]
    fn anything_else_is_no_repo() {
        for text in [
            "",
            "pay",
            "shop/",
            "/pay",
            "shop/pay#12",
            "shop/pay/issues",
            "shop/..",
            "shop pay",
            "https://github.com",
            "https://github.com/shop",
            "https://github.com/shop/",
            "https://github.com.example.com/shop/pay",
            "https://example.com/shop/pay",
            "https://alex@github.com/shop/pay",
            "github.com/orgs/shop/projects/7",
            "github.com/users/alex/projects/7",
        ] {
            assert_eq!(typed_repo(text, "github.com"), None, "{text}");
        }
        assert_eq!(typed_repo("github.com/shop/pay", "shop.ghe.com"), None);
    }

    #[test]
    fn a_project_has_a_name_and_an_address() {
        for text in [
            "shop/7",
            " shop/7 ",
            "https://github.com/orgs/shop/projects/7",
            "https://github.com/orgs/shop/projects/7/",
            "github.com/orgs/shop/projects/7/views/1",
            "https://github.com/users/shop/projects/7/views/2?layout=board",
        ] {
            let name = typed_project(text, "github.com");
            assert_eq!(name.as_deref(), Some("shop/7"), "{text}");
        }
        for text in [
            "",
            "7",
            "shop",
            "shop/pay",
            "shop/07",
            "https://github.com/shop/7",
            "https://github.com/orgs/shop/projects",
            "https://github.com/orgs/shop/projects/new",
            "https://github.com/orgs/shop/teams/7",
            "https://github.com/shop/pay/projects/7",
            "https://example.com/orgs/shop/projects/7",
        ] {
            assert_eq!(typed_project(text, "github.com"), None, "{text}");
        }
    }
}
