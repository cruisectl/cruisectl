//! What several parts of the window answer in the same case. A short reason stands beside a
//! command that isn't possible, a whole sentence answers its key.

use crate::ui::text::clean;

pub const CLOSE_FIRST: &str = "Close this first.";
pub const STORY_FIRST: &str = "Open a story first, or go to one in a list.";
pub const LINE_OF_CODE_FIRST: &str = "Go to a line of code in Changes first.";

pub const NOTHING_TO_OPEN: &str = "There is nothing to open here.";
pub const WHY_NOTHING_TO_OPEN: &str = "there is nothing to open";
pub const NOTHING_TO_COPY: &str = "There is nothing to copy here.";
pub const WHY_NOTHING_TO_COPY: &str = "nothing here is to copy";
pub const NOTHING_LATER: &str = "There is nothing later.";
pub const WHY_NOTHING_LATER: &str = "there is nothing later";
pub const NO_SEARCH: &str = "No search is on.";
pub const WHY_NO_SEARCH: &str = "search for something first";
pub const NO_PANE_THERE: &str = "There is no pane there.";
/// For the keys that move only the view.
pub const ALL_IN_VIEW: &str = "Everything is in view.";
pub const LARGER_WINDOW: &str = "A larger window shows more.";

pub const PR_IS_OVER: &str = "This pull request isn't open any more.";
pub const WHY_PR_IS_OVER: &str = "it isn't open any more";
pub const WHY_NO_PR: &str = "open a pull request first";
pub const ONLY_IN_CHANGES: &str = "Use this in the Changes tab.";
pub const WHY_ONLY_IN_CHANGES: &str = "only in the Changes tab";
pub const CHANGES_NOT_HERE: &str = "The changes aren't here yet. Try again in a moment.";

pub const OPENS_LINK: &str = "Opening the link in the browser.";
pub const OPENS_PAGE: &str = "Opening the page in the browser.";
pub const NO_PAGE_IN_DEMO: &str = "The pull requests of the demo have no page.";

pub const GOES_TO_JIRA: &str = "This is on its way to Jira.";
pub const GONE_FOR_GOOD: &str = "Nothing can bring it back.";
/// Above a page that an engine or an AI put together.
pub const HAS_GAPS: &str = "Not everything could be read.";
/// Where a page has a list of all repos.
pub const NO_REPOS: &str = "Your settings name no repo. Add one there, and it shows up here.";

/// For a list that the user filters.
pub fn nothing_matches(filter: &str) -> String {
    format!("Nothing matches \"{}\".", clean(filter))
}

/// In a question about a folder, since the same branch can be there more than once.
pub fn is_about(path: &str) -> String {
    format!("This is about {}.", clean(path))
}

#[cfg(test)]
mod tests {
    use crate::ui::sources;

    /// Otherwise somebody changes a sentence here, and a page goes on saying the old one.
    #[test]
    fn no_other_file_writes_these_sentences() {
        let files = [include_str!("notices.rs"), include_str!("forms/notices.rs")];
        let sentences: Vec<&str> = files
            .iter()
            .filter_map(|file| file.split("#[cfg(test)]").next())
            .flat_map(|code| code.split("&str =").skip(1))
            .filter_map(|rest| Some(rest.trim_start().split_once(';')?.0))
            .collect();
        assert!(sentences.len() > 30, "{sentences:?}");
        sources::each(|name, code| {
            if name.ends_with("/notices.rs") {
                return;
            }
            for sentence in &sentences {
                let has_it = code.contains(sentence);
                assert!(!has_it, "{name} has {sentence}, take it from notices.rs");
            }
        });
    }
}
