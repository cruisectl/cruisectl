//! Asks where the stories are, and for issues of GitHub whose issues they are.

use tokio::runtime::Runtime;

use super::super::background::{runtime, tell_of_login};
use super::super::{Context, say};
use super::github::{Look, OnGitHub, look};
use super::{
    IssuesAre, Now, Reached, TokenIs, agents, ask_repos, begin, count_of, current, end, github,
    saved_so_far, then_go_on,
};
use crate::config::IssuesConfig;
use crate::config::edit::{add_issues, close_login};
use crate::config::setup::{
    AboutQuestion, SetupError, SetupStep, StepEnd, TickOption, Ticked, Ticks, typed_project,
    typed_repo,
};
use crate::engine::github_account::repos_on_github;
use crate::github::Issues;
use crate::service::Service;

const ENTER_AGAIN: &str = "Correct it, or enter it again to take it as it is.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StoriesIn {
    Jira,
    GitHub,
}

/// Asked only if the settings don't say it.
pub(super) fn ask_source(context: &mut Context) -> Result<StoriesIn, SetupError> {
    const QUESTION: &str = "Where are your stories?";
    let places = [
        ("In Jira", StoriesIn::Jira),
        ("In issues on GitHub", StoriesIn::GitHub),
    ];
    let texts = places.map(|(text, _)| text.to_string());
    let chosen = context.talk(|talk| {
        if !talk.has_screen() {
            talk.say(QUESTION)?;
        }
        talk.explain(AboutQuestion {
            question: Some(QUESTION.into()),
            skip: Some("Not now"),
            ..AboutQuestion::meaning(
                "A profile shows one board, of Jira or of GitHub. For the other one, make a \
                 second profile with --profile.",
            )
        });
        talk.choose("your answer", &texts)
    })?;
    Ok(places[chosen].1)
}

/// All steps for a profile whose stories are issues. If it has repos already, only what the
/// issues need.
pub(super) fn set_up(
    context: &mut Context,
    now: &Now,
    wants_repos: bool,
) -> Result<Reached, String> {
    let steps = [
        (wants_repos, SetupStep::Repos),
        (true, SetupStep::GitHub),
        (true, SetupStep::Issues),
        (wants_repos, SetupStep::Agents),
        (wants_repos, SetupStep::Work),
    ];
    let steps = steps.into_iter().filter(|(is_wanted, _)| *is_wanted);
    let steps: Vec<_> = steps.map(|(_, step)| step).collect();
    context.talk(|talk| talk.plan(now.title(), &steps));
    let mut reached = Reached::without_jira(!now.is_new);
    if wants_repos {
        reached.has_settings |= ask_repos(context, None, TokenIs::NotNeeded)?;
    }
    let on_github = github::set_up(context, &reached)?;
    let runtime = runtime()?;
    begin(context, SetupStep::Issues);
    let choice = Choice {
        runtime: &runtime,
        reached: &reached,
        on_github: on_github.as_ref(),
        host: current(context)?.github.host,
        look: Look::Fine,
    };
    reached.issues = choice.ask_and_save(context)?;
    if wants_repos {
        agents::set_up(context, &reached)?;
    }
    Ok(reached)
}

/// The questions about the issues.
struct Choice<'a> {
    runtime: &'a Runtime,
    reached: &'a Reached,
    /// `None` if nobody is connected, so that no name can be checked.
    on_github: Option<&'a OnGitHub>,
    host: String,
    /// The worst of what came out for the names that were taken.
    look: Look,
}

struct RepoWithIssues {
    name: String,
    is_wanted: bool,
    look: Look,
}

/// `Err` is what the user hears before the end.
type Asked<T> = Result<Option<T>, String>;

impl Choice<'_> {
    fn ask_and_save(mut self, context: &mut Context) -> Result<IssuesAre, String> {
        let Some(repos) = self.ask_repos(context)? else {
            end(context, SetupStep::Issues, StepEnd::skipped());
            return Ok(IssuesAre::Missing);
        };
        let project = self.ask_project(context)?;
        let issues = IssuesConfig { repos, project };
        save(context, &issues)?;
        say(context, "Saved where your issues are.")?;
        tell_of_login(context, Service::Github)?;

        let mut what = format!("of {}", count_of(issues.repos.len(), "repo"));
        if issues.project.is_some() {
            what.push_str(" and a Project");
        }
        let but = match (self.on_github, self.look) {
            (None, _) => Some("not checked"),
            (_, Look::Unread) => Some("not all can be read"),
            (_, Look::Unchecked) => Some("not all are checked"),
            (_, Look::Fine) => None,
        };
        let reached = match but {
            Some(but) => StepEnd::Partly(format!("{what}, but {but}")),
            None => StepEnd::Done(what),
        };
        end(context, SetupStep::Issues, reached);
        Ok(match self.on_github {
            Some(_) => IssuesAre::Shown,
            None => IssuesAre::Unchecked,
        })
    }

    /// `None` if the user chose none.
    fn ask_repos(&mut self, context: &mut Context) -> Asked<Vec<String>> {
        let mut repos = self.suggested(context)?;
        let has_list = context.has_guide() && !repos.is_empty();
        let (mut typed, mut refused) = (String::new(), Vec::new());
        loop {
            let answer = if has_list {
                tick(context, &mut repos, &typed)
            } else {
                name_repos(context, &repos, &typed)
            };
            let Some(answer) = self.answered(context, answer)? else {
                return Ok(None);
            };
            if has_list && answer.is_empty() {
                break;
            }
            if answer.is_empty() {
                // Lines of text only ask on without a suggestion.
                return Ok(None);
            }
            let Some(names) = self.repos_in(&answer) else {
                say(
                    context,
                    "Type the owner and the name of each repo, like shop/pay, or its address.",
                )?;
                typed = kept(answer);
                continue;
            };
            let mut named = Vec::new();
            for name in &names {
                let mut known = repos.iter().filter(|repo| repo.look == Look::Fine);
                let is_fine = known.any(|repo| is_same(&repo.name, name));
                named.push(if is_fine {
                    Look::Fine
                } else {
                    self.look_at_repo(context, name)?
                });
            }
            if named.contains(&Look::Unread) && refused != names {
                say(context, ENTER_AGAIN)?;
                (refused, typed) = (names, kept(answer));
                continue;
            }
            if !has_list {
                // The answer stands for all of them.
                for repo in &mut repos {
                    repo.is_wanted = false;
                }
            }
            for (name, look) in names.into_iter().zip(named) {
                match repos.iter_mut().find(|repo| is_same(&repo.name, &name)) {
                    Some(repo) => (repo.is_wanted, repo.look) = (true, look),
                    None => repos.push(RepoWithIssues {
                        name,
                        is_wanted: true,
                        look,
                    }),
                }
            }
            if !has_list {
                break;
            }
            typed.clear();
        }
        repos.retain(|repo| repo.is_wanted);
        let looks = repos.iter().map(|repo| repo.look);
        self.look = looks.max().unwrap_or(Look::Fine);
        let names: Vec<_> = repos.into_iter().map(|repo| repo.name).collect();
        Ok((!names.is_empty()).then_some(names))
    }

    /// The repos of the settings. Those whose issues can be read are wanted, unless the user
    /// says something else, and those that nobody could check.
    fn suggested(&self, context: &mut Context) -> Result<Vec<RepoWithIssues>, String> {
        let mut repos = Vec::new();
        for name in repos_on_github(&current(context)?) {
            // The user has read about these a moment ago.
            let named = self.on_github.map_or(&[][..], |it| &it.unread);
            let look = if named.contains(&name) {
                Look::Unread
            } else {
                self.look_at_repo(context, &name)?
            };
            repos.push(RepoWithIssues {
                name,
                is_wanted: look != Look::Unread,
                look,
            });
        }
        Ok(repos)
    }

    /// `None` if one of them is no name.
    fn repos_in(&self, answer: &str) -> Option<Vec<String>> {
        let names = answer.split([',', ' ']).filter(|name| !name.is_empty());
        let mut repos: Vec<String> = Vec::new();
        for name in names {
            repos.push(typed_repo(name, &self.host)?);
        }
        (!repos.is_empty()).then_some(repos)
    }

    fn ask_project(&mut self, context: &mut Context) -> Asked<String> {
        let (mut typed, mut refused) = (String::new(), None);
        loop {
            let answer = name_project(context, &typed);
            let answer = self.answered(context, answer)?.unwrap_or_default();
            if answer.is_empty() {
                return Ok(None);
            }
            let Some(name) = typed_project(&answer, &self.host) else {
                say(
                    context,
                    "Type the owner and the number of the Project, like shop/7, or its address.",
                )?;
                typed = kept(answer);
                continue;
            };
            let look = self.look_at_project(context, &name)?;
            if look != Look::Unread || refused.as_ref() == Some(&name) {
                self.look = self.look.max(look);
                return Ok(Some(name));
            }
            say(context, ENTER_AGAIN)?;
            (refused, typed) = (Some(name), kept(answer));
        }
    }

    /// `None` if the user left the question.
    fn answered(&self, context: &Context, answer: Result<String, SetupError>) -> Asked<String> {
        match answer {
            Ok(answer) => Ok(Some(answer)),
            Err(SetupError::Skipped) => Ok(None),
            Err(error) => {
                let saved = saved_so_far(context, None, self.reached.token);
                let next = format!("To go on, run: cruisectl setup{}", context.flags);
                Err(format!("{error} {saved} {next}"))
            }
        }
    }

    /// Whether its issues can be read. Says why not.
    fn look_at_repo(&self, context: &mut Context, name: &str) -> Result<Look, String> {
        let Some(OnGitHub { client, .. }) = self.on_github else {
            return Ok(Look::Unchecked);
        };
        let issues = Issues::new(client.clone(), vec![name.into()]);
        let (what, reading) = (format!("The issues of {name}"), issues.check_repo(name));
        look(context, self.runtime, self.reached, &what, reading)
    }

    fn look_at_project(&self, context: &mut Context, name: &str) -> Result<Look, String> {
        let Some(OnGitHub { client, .. }) = self.on_github else {
            return Ok(Look::Unchecked);
        };
        let issues = Issues::new(client.clone(), Vec::new()).with_project(name.into());
        let (what, reading) = (format!("The Project {name}"), issues.check_project());
        look(context, self.runtime, self.reached, &what, reading)
    }
}

fn save(context: &mut Context, issues: &IssuesConfig) -> Result<(), String> {
    // With issues, the engine takes the login of gh, which needs a yes. With a repo on
    // GitHub that is settled already.
    let is_login_open = context.has_guide() && repos_on_github(&current(context)?).is_empty();
    let (file, home) = (&context.paths.config_file, context.home);
    let closed = if is_login_open {
        close_login(file, home)
    } else {
        Ok(())
    };
    let saved = closed.and_then(|()| add_issues(file, home, issues));
    saved.map_err(|error| {
        let saved = saved_so_far(context, None, TokenIs::NotNeeded);
        format!("{saved} {}", then_go_on(&error.to_string(), &context.flags))
    })
}

/// GitHub takes any case for the same repo.
fn is_same(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

/// What was typed, to correct it. Only a token has no slash, and it must not stay.
fn kept(typed: String) -> String {
    if typed.contains('/') {
        typed
    } else {
        String::new()
    }
}

/// Returns what was typed for others, and nothing if the list is as the user wants it.
fn tick(
    context: &mut Context,
    repos: &mut [RepoWithIssues],
    typed: &str,
) -> Result<String, SetupError> {
    let option = |repo: &RepoWithIssues| TickOption {
        text: repo.name.clone(),
        note: match repo.look {
            Look::Fine => "",
            Look::Unchecked => "not checked",
            Look::Unread => "can't be read",
        }
        .into(),
        is_ticked: repo.is_wanted,
    };
    let options: Vec<_> = repos.iter().map(option).collect();
    let Ticked { places, named } = context.talk(|talk| {
        talk.explain(about_repos(typed));
        talk.tick_or_name(&Ticks {
            question: "Repos with your issues",
            options: &options,
            noun: "repo",
            other: "Another repo",
            typed,
        })
    })?;
    for (at, repo) in repos.iter_mut().enumerate() {
        repo.is_wanted = places.contains(&at);
    }
    Ok(named.unwrap_or_default())
}

/// The same without a list. Lines of text suggest the wanted ones as the answer.
fn name_repos(
    context: &mut Context,
    repos: &[RepoWithIssues],
    typed: &str,
) -> Result<String, SetupError> {
    let wanted = repos.iter().filter(|repo| repo.is_wanted);
    let wanted: Vec<_> = wanted.map(|repo| repo.name.as_str()).collect();
    let wanted = wanted.join(", ");
    let question = "Repos whose issues are your stories, such as shop/pay, shop/web";
    context.talk(|talk| {
        talk.explain(AboutQuestion {
            can_be_empty: true,
            ..about_repos(typed)
        });
        if wanted.is_empty() {
            talk.ask(&format!("{question} (Enter to skip)"), None)
        } else {
            talk.ask(question, Some(&wanted))
        }
    })
}

fn about_repos(typed: &str) -> AboutQuestion {
    AboutQuestion {
        question: Some("Which repos have your stories as issues?".into()),
        typed: typed.into(),
        ..AboutQuestion::meaning(
            "Type them like shop/pay, or as an address. A comma separates several.",
        )
    }
}

fn name_project(context: &mut Context, typed: &str) -> Result<String, SetupError> {
    context.talk(|talk| {
        talk.explain(AboutQuestion {
            question: Some(
                "Do you use a Project? Type its address, or its owner and number.".into(),
            ),
            meaning: "Then the board has its columns, sprints and estimates. Without one, go on \
                      with nothing here."
                .into(),
            typed: typed.into(),
            can_be_empty: true,
            skip: Some("Go on without a Project"),
            ..AboutQuestion::default()
        });
        let question = "Your Project on GitHub, such as shop/7 (Enter for none)";
        talk.ask(question, None)
    })
}
