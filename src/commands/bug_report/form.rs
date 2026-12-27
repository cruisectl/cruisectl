//! The form for a new issue on GitHub, with the report in its address.

use reqwest::Url;

/// Without anything of the report.
pub(super) const EMPTY_FORM: &str =
    "https://github.com/cruisectl/cruisectl/issues/new?template=bug.yml";
/// So long may the address be inside of another one. GitHub does that if the user has to
/// log in first, and forgets an address of about 7,500 characters. Without a login, it
/// refuses one of about 8,000, which comes later than this.
const LONGEST: usize = 7_000;

/// The address of the form with the report in it, unless that would be too long. All that
/// it says stands in the report, so that it is what the user has seen.
pub(super) fn form_with(report: &str) -> Option<String> {
    let mut form = Url::parse(EMPTY_FORM).ok()?;
    let system = [("System", "System"), ("Terminal", "TERM")];
    let system: Vec<_> = system
        .into_iter()
        .filter_map(|(title, what)| said(report, title, what))
        .collect();
    let version = said(report, "cruisectl", "Version").unwrap_or_default();
    // These are the names of the fields in `.github/ISSUE_TEMPLATE/bug.yml`.
    let fields = [
        ("version", version),
        ("system", &system.join(", ")),
        ("more", report),
    ];
    for (name, value) in fields {
        if !value.is_empty() {
            form.query_pairs_mut().append_pair(name, value);
        }
    }
    let login = Url::parse_with_params("https://github.com/login", [("return_to", &form)]);
    let fits = login.is_ok_and(|login| login.as_str().len() <= LONGEST);
    fits.then(|| form.into())
}

/// What the report says about this below the heading.
fn said<'a>(report: &'a str, title: &str, what: &str) -> Option<&'a str> {
    let mut lines = report.lines();
    lines.find(|line| line.strip_prefix("## ") == Some(title))?;
    let mut part = lines.take_while(|line| !line.starts_with('#'));
    part.find_map(|line| {
        line.strip_prefix("- ")?
            .strip_prefix(what)?
            .strip_prefix(": ")
    })
}
