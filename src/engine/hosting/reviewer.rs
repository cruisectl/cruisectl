//! Which program reviews what an agent has built.

use super::requests::{agent_of, model_for, model_of, program_of, repos_of};
use crate::ai::Program;
use crate::clean::clean;
use crate::config::{Config, RepoConfig};
use crate::domain::{Reviewer, StoryKey};

/// The program for the review of what `writer` has built, by its name in the settings. An
/// error is for the user.
///
/// Another one than the writer comes first, since an AI easily overlooks its own mistakes.
/// Without a story, it is the one for those that every agent of the repo may get.
pub(super) fn reviewer_of(
    config: &Config,
    repo: &RepoConfig,
    story: Option<&StoryKey>,
    writer: &str,
) -> Result<String, String> {
    let name = repo.github.as_deref().unwrap_or_default();
    let named = repos_of(config, name).filter_map(|repo| repo.reviewer.as_deref());
    // That means the one on GitHub, which reviews beside this one.
    let named = named.filter(|agent| *agent != Program::Copilot.command());
    let mut named: Vec<&str> = named.collect();
    named.sort_unstable();
    named.dedup();
    match named[..] {
        [] => {}
        [only] => {
            let able = agent_of(config, repo, Some(only)).and_then(|agent| {
                if let Some(why) = config.not_alone.get(&agent) {
                    return Err(why.clone());
                }
                // If it lacks a model, the user hears that later.
                if model_of(config, repo, &agent).is_ok() {
                    model_for(config, repo, story, &agent)?;
                }
                Ok(agent)
            });
            let named = clean(only);
            return able
                .map_err(|why| format!("{why} Your settings name {named} as the \"reviewer\"."));
        }
        _ => {
            return Err(format!(
                "Your settings name several reviewers for {}. Name the same \"reviewer\" in all \
                 folders of it.",
                clean(name)
            ));
        }
    }
    let may_review = |agent: &&str| {
        *agent != writer
            && !config.not_alone.contains_key(*agent)
            && agent_of(config, repo, Some(agent)).is_ok()
            && model_for(config, repo, story, agent).is_ok()
    };
    // The settings can't name Copilot for this review, so it never comes as a surprise.
    let others = Program::ALL.into_iter().map(Program::command);
    let mut others = others.filter(|agent| *agent != Program::Copilot.command());
    match others.find(may_review) {
        Some(other) => Ok(other.into()),
        None => agent_of(config, repo, Some(writer)),
    }
}

/// The same with its model, as the user agrees to it.
pub(super) fn review_after(
    config: &Config,
    repo: &RepoConfig,
    story: &StoryKey,
    writer: &str,
) -> Result<Reviewer, String> {
    let id = reviewer_of(config, repo, Some(story), writer)?;
    Ok(Reviewer {
        name: program_of(&id)?.name().into(),
        model: model_for(config, repo, Some(story), &id)?,
        id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE: &str = "agents = [\"claude\"]";
    const BOTH: &str = "agents = [\"claude\", \"opencode: openai/gpt-5\"]";

    /// The reviewer for these folders of one repo. Those named `gone` are missing.
    fn reviewer(writer: &str, folders: &[(&str, &str)]) -> Result<String, String> {
        reviewer_without(None, writer, folders)
    }

    /// The same on a computer where this program can't work by itself.
    fn reviewer_without(
        gone: Option<&str>,
        writer: &str,
        folders: &[(&str, &str)],
    ) -> Result<String, String> {
        let home = tempfile::tempdir().expect("temp dir");
        let repos = folders.iter().map(|(folder, rest)| {
            if !folder.starts_with("gone") {
                std::fs::create_dir(home.path().join(folder)).expect("create");
            }
            format!("[[repos]]\npath = \"~/{folder}\"\ngithub = \"shop/pay\"\n{rest}\n")
        });
        let text: String = repos.collect();
        let mut config = Config::parse(&text, Some(home.path())).expect("settings");
        let gone = gone.map(|program| (program.into(), "It can't work here.".into()));
        config.not_alone.extend(gone);
        reviewer_of(&config, &config.repos[0], None, writer)
    }

    #[test]
    fn another_program_than_the_writer_reviews_if_all_folders_allow_it() {
        let any_model = "agents = [\"claude\", \"opencode\"]";
        let with_codex = "agents = [\"codex\", \"claude\"]";
        let all = "agents = [\"codex\", \"opencode: openai/gpt-5\", \"claude\"]";
        let with_copilot = "agents = [\"claude\", \"copilot\"]";
        for (writer, folders, expected) in [
            ("claude", &[("pay", BOTH)][..], "opencode"),
            ("opencode", &[("pay", BOTH)], "claude"),
            ("claude", &[("pay", BOTH), ("again", BOTH)], "opencode"),
            ("claude", &[("pay", CLAUDE)], "claude"),
            // One folder doesn't allow it to see the code.
            ("claude", &[("pay", BOTH), ("again", CLAUDE)], "claude"),
            ("claude", &[("pay", BOTH), ("gone", CLAUDE)], "claude"),
            // It can't start without a model.
            ("claude", &[("pay", any_model)], "claude"),
            ("claude", &[("pay", with_codex)], "codex"),
            ("codex", &[("pay", with_codex)], "claude"),
            ("copilot", &[("pay", with_copilot)], "claude"),
            ("copilot", &[("pay", "agents = [\"copilot\"]")], "copilot"),
            (
                "claude",
                &[("pay", with_codex), ("again", CLAUDE)],
                "claude",
            ),
            // The newest one comes last.
            ("claude", &[("pay", all)], "opencode"),
            ("claude", &[("pay", with_copilot)], "claude"),
        ] {
            let found = reviewer(writer, folders);
            assert_eq!(found.as_deref(), Ok(expected), "{writer} {folders:?}");
        }
    }

    #[test]
    fn the_reviewer_of_the_settings_counts_most() {
        let same = format!("{BOTH}\nreviewer = \"claude\"");
        assert_eq!(reviewer("claude", &[("pay", &same)]), Ok("claude".into()));
        assert_eq!(reviewer("opencode", &[("pay", &same)]), Ok("claude".into()));
        let one_says_it = [("pay", BOTH), ("again", &*same)];
        assert_eq!(reviewer("claude", &one_says_it), Ok("claude".into()));
    }

    #[test]
    fn a_program_that_can_not_work_on_this_computer_reviews_nothing() {
        let without = |settings| reviewer_without(Some("opencode"), "claude", &[("pay", settings)]);
        assert_eq!(without(BOTH), Ok("claude".into()));
        let named = format!("{BOTH}\nreviewer = \"opencode\"");
        let why = "It can't work here. Your settings name opencode as the \"reviewer\".";
        assert_eq!(without(&named), Err(why.into()));
    }

    /// The one on GitHub reviews beside this one, never in place of it.
    #[test]
    fn copilot_as_the_reviewer_does_not_replace_this_review() {
        for (agents, expected) in [(CLAUDE, "claude"), (BOTH, "opencode")] {
            let settings = format!("{agents}\nreviewer = \"copilot\"");
            let found = reviewer("claude", &[("pay", &settings)]);
            assert_eq!(found.as_deref(), Ok(expected));
        }
    }

    /// Another one than the user wants must not get the code.
    #[test]
    fn a_reviewer_that_can_not_review_is_a_question() {
        let opencode = format!("{BOTH}\nreviewer = \"opencode\"");
        let claude = format!("{BOTH}\nreviewer = \"claude\"");
        let several = reviewer("claude", &[("pay", &*opencode), ("again", &*claude)]);
        let why = "Your settings name several reviewers for shop/pay. Name the same \"reviewer\" \
                   in all folders of it.";
        assert_eq!(several, Err(why.into()));
        let forbidden = reviewer("claude", &[("pay", &*opencode), ("gone", CLAUDE)]);
        let why = forbidden.expect_err("not allowed there");
        assert!(why.contains("don't allow opencode in"), "{why}");
        assert!(why.ends_with("name opencode as the \"reviewer\"."), "{why}");
    }
}
