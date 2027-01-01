//! Opens pages of Jira and GitHub in the browser of the user.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use reqwest::Url;

use crate::domain::{Pr, StoryKey};

#[cfg(target_os = "macos")]
const OPENER: &str = "open";
#[cfg(not(target_os = "macos"))]
const OPENER: &str = "xdg-open";

/// One of these names the display. Without one, `xdg-open` takes a browser that
/// runs in the terminal.
#[cfg(target_os = "linux")]
const DISPLAYS: &[&str] = &["DISPLAY", "WAYLAND_DISPLAY"];
#[cfg(not(target_os = "linux"))]
const DISPLAYS: &[&str] = &[];

/// An opener that fails later than this has shown a browser before.
const AT_ONCE: Duration = Duration::from_secs(10);

/// The address in its normal form, if it is a page of the site and nothing else.
/// It comes from outside and goes to another program.
pub fn address(text: &str, site: &str) -> Option<String> {
    let is_odd = |c: char| c.is_whitespace() || c.is_control();
    let url = Url::parse(text).ok().filter(|_| !text.contains(is_odd))?;
    let is_plain = url.username().is_empty() && url.password().is_none() && url.port().is_none();
    let is_ours = url.scheme() == "https" && url.domain() == Some(&site.to_lowercase());
    (is_plain && is_ours).then(|| url.into())
}

/// Where its site shows the story, for as long as it has not said so itself.
pub fn page_of(key: &StoryKey, site: &str) -> Option<String> {
    address(&key.page_on(site)?, site)
}

/// The same with one of its comments in view, if its ID is known.
pub fn page_of_comment(key: &StoryKey, comment: Option<&str>, site: &str) -> Option<String> {
    let page = page_of(key, site)?;
    let is_number = |id: &&str| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit());
    let Some(id) = comment.filter(is_number) else {
        return Some(page);
    };
    Some(if key.issue().is_some() {
        format!("{page}#issuecomment-{id}")
    } else {
        format!("{page}?focusedCommentId={id}")
    })
}

/// Whether pages of GitHub are there: on its own site or on a company's part of `ghe.com`.
fn is_github(site: &str) -> bool {
    site == "github.com" || site.ends_with(".ghe.com")
}

/// The address in its normal form, if it is a page of GitHub.
pub fn page_on_github(text: &str) -> Option<String> {
    let site = Url::parse(text).ok()?.domain()?.to_string();
    address(text, &site).filter(|_| is_github(&site))
}

/// Where GitHub shows the pull request or its changes, if the address in it is
/// that page on `github.com` or on a company's own part of `ghe.com`.
pub fn page_of_pr(pr: &Pr, has_changes: bool) -> Option<String> {
    let site = Url::parse(&pr.url).ok()?.domain()?.to_string();
    let expected = format!("https://{site}/{}/pull/{}", pr.id.repo, pr.id.number);
    let page = address(&pr.url, &site).filter(|page| {
        // GitHub takes both, and the settings can have either.
        is_github(&site) && page.eq_ignore_ascii_case(&expected)
    })?;
    Some(page + if has_changes { "/files" } else { "" })
}

/// The program that opens addresses.
#[derive(Clone, Debug)]
pub struct Browser {
    /// `None` where only a browser for the terminal could start. It would write
    /// over the UI and take its keys.
    program: Option<PathBuf>,
}

impl Browser {
    /// The one that this system has for it. `variable` looks up a variable of the
    /// environment.
    pub fn of_system(variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let is_set = |name| variable(name).is_some_and(|value| !value.is_empty());
        let has_display = DISPLAYS.is_empty() || DISPLAYS.iter().copied().any(is_set);
        Self {
            program: has_display.then(|| OPENER.into()),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    #[doc(hidden)]
    pub fn with(program: PathBuf) -> Self {
        Self {
            program: Some(program),
        }
    }

    /// Opens an address from [`address`], or a picture by its whole path, and waits until that is
    /// done, which can be as long as the browser runs. No shell sees the address.
    pub fn open(&self, address: &str) -> io::Result<()> {
        let missing = || io::Error::from(io::ErrorKind::NotFound);
        run(self.program.as_deref().ok_or_else(missing)?, address)
    }
}

fn run(program: &Path, address: &str) -> io::Result<()> {
    let start = Instant::now();
    let mut command = Command::new(program);
    command
        .arg(address)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // A browser that starts here must not end with the terminal.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let status = command.status()?;
    if status.success() || start.elapsed() > AT_ONCE {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{} ended with {status}",
        program.display()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_has_an_address_of_its_own() {
        let key = StoryKey("PAY-1".into());
        let page = |comment| page_of_comment(&key, comment, "shop.example");
        let story = "https://shop.example/browse/PAY-1";
        assert_eq!(
            page(Some("10001")),
            Some(format!("{story}?focusedCommentId=10001"))
        );
        for odd in [None, Some(""), Some("1&x=2")] {
            assert_eq!(page(odd).as_deref(), Some(story));
        }
    }

    #[test]
    fn a_comment_on_an_issue_has_one_too() {
        let key = StoryKey("shop/pay#12".into());
        let page = |comment| page_of_comment(&key, comment, "github.com");
        let issue = "https://github.com/shop/pay/issues/12";
        assert_eq!(page(Some("502")), Some(format!("{issue}#issuecomment-502")));
        for odd in [None, Some(""), Some("502/../..")] {
            assert_eq!(page(odd).as_deref(), Some(issue));
        }
        assert_eq!(page_of_comment(&key, Some("502"), "shop.example"), None);
    }

    #[test]
    fn an_opener_that_fails_or_is_missing_is_an_error() {
        let page = "https://shop.example/browse/PAY-1";

        let open = |program: &str| Browser::with(program.into()).open(page);
        assert!(open("true").is_ok());
        assert!(open("false").is_err());
        assert!(open("no-such-program-anywhere").is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn without_a_display_no_program_starts_in_the_terminal() {
        let with = |set: &'static [(&str, &str)]| {
            Browser::of_system(move |name| {
                let found = set.iter().find(|(known, _)| *known == name);
                found.map(|(_, value)| value.into())
            })
        };

        for without in [&[][..], &[("DISPLAY", ""), ("WAYLAND_DISPLAY", "")]] {
            let browser = with(without);
            assert_eq!(browser.program, None, "{without:?}");
            let page = "https://shop.example/browse/PAY-1";
            assert!(browser.open(page).is_err(), "{without:?}");
        }
        for screen in [&[("DISPLAY", ":0")], &[("WAYLAND_DISPLAY", "wayland-1")]] {
            assert_eq!(with(screen).program, Some(OPENER.into()), "{screen:?}");
        }
    }

    #[test]
    fn a_page_is_only_made_of_a_plain_key() {
        let page = |key: &str| page_of(&StoryKey(key.into()), "shop.example");

        let expected = "https://shop.example/browse/PAY-1".to_string();
        assert_eq!(page("PAY-1"), Some(expected));
        for key in ["../admin", "PAY-1?x=1", "PAY 1", "PAY-1#a", "PÄY-1"] {
            assert_eq!(page(key), None, "{key}");
        }
        let issue = page_of(&StoryKey("shop/pay#12".into()), "github.com");
        let expected = "https://github.com/shop/pay/issues/12";
        assert_eq!(issue.as_deref(), Some(expected));
    }
}
