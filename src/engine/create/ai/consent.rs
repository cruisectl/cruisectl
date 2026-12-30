//! Which program writes, and whether the user agreed that it gets their texts.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::rules::Rules;
use super::secrets::ShownSecrets;
use super::{Account, AiDesk};
use crate::ai::{AiError, Choice, Login, Place, Program, Service, Status};
use crate::domain::rule::MOST_COMMENTS;
use crate::domain::{AiTarget, StoryService};
use crate::engine::create::desk::on_disk;
use crate::files;

/// A program names its other services in up to this many steps.
const ROUNDS: usize = 4;

/// What the user said yes to. It counts for one account of Jira, since another
/// one can belong to another company.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Consent {
    account: Account,
    target: AiTarget,
    /// Before there were others, a yes was only about writing.
    #[serde(default, skip_serializing_if = "Purpose::is_write")]
    purpose: Purpose,
}

/// What a program gets the texts for. Each one shows it something else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Purpose {
    #[default]
    Write,
    /// Whether a story can be started.
    Check,
    Improve,
    /// What a reviewer should look at. This one and all below get code.
    Hints,
    /// Answers to the comments of colleagues.
    Replies,
    /// How to split a change that is too big.
    Split,
    /// Which rules would make review comments unnecessary.
    Rules,
    /// Sentences about what the user did.
    Report,
    /// What finished stories have made better, for a demo.
    Slides,
}

fn about_rules((name, project): (&str, &str), cost: &str) -> String {
    format!(
        "May {name} look for rules in the review comments of {project}? It gets up to \
         {MOST_COMMENTS} of those that cruisectl keeps on this computer, the names of the files \
         that they are about, the numbers of their pull requests, the texts of CLAUDE.md, \
         GEMINI.md and AGENTS.md in this repo, and the suggestions that you didn't want. \
         cruisectl leaves out who wrote them, tokens, and what looks like a key or a login, but \
         it doesn't recognize every password, and names can stay in the texts. A yes counts for \
         all repos that let {name} see their code.{cost}"
    )
}

impl Purpose {
    #[expect(clippy::trivially_copy_pass_by_ref, reason = "Serde calls it so")]
    fn is_write(&self) -> bool {
        *self == Self::Write
    }

    /// The start of the question, for a program and a project, or a repo for its code. A model
    /// on this computer (`is_here`) costs nothing.
    fn question(
        self,
        service: StoryService,
        (name, project): (&str, &str),
        is_here: bool,
    ) -> String {
        let from = service.says("from Jira");
        let cost = |each: &str| {
            if is_here {
                String::new()
            } else {
                format!(" Each {each} counts towards your usage.")
            }
        };
        match self {
            Self::Write => {
                let cost = cost("time");
                format!(
                    "May {name} write stories for {project}? It gets your note, your template, \
                     and titles and texts of stories from Jira.{cost}"
                )
            }
            Self::Check => {
                let cost = cost("check");
                format!(
                    "May {name} check whether stories of {project} are ready? It gets each story \
                     that you check {from}: its text, its comments, and the names of its \
                     files, subtasks and linked stories.{cost}"
                )
            }
            Self::Improve => {
                let cost = cost("time");
                format!(
                    "May {name} rewrite stories of {project}? It gets each story that you want \
                     to improve: its title and its description from Jira. It also gets your note \
                     and your template. You see each change before Jira gets it.{cost}"
                )
            }
            Self::Hints => {
                let cost = cost("look");
                format!(
                    "May {name} look at pull requests of {project} for you? It gets each one \
                     that you ask about: its title, its text, its changed lines with those \
                     around them, and the names of its files from GitHub, and the title, the \
                     description and the criteria of its story {from}, without the comments. \
                     cruisectl leaves out tokens and files that look like a key or a login, but \
                     it doesn't recognize every password. If you allow it, that counts for \
                     all repos that let {name} see their code.{cost}"
                )
            }
            Self::Replies => {
                let cost = cost("time");
                format!(
                    "May {name} prepare answers to the comments in your pull requests of \
                     {project}? It gets each pull request that you ask about from GitHub: its \
                     title, its text, its comments, the lines that they are about with those \
                     around them, and the names of their files. cruisectl leaves out tokens and \
                     lines of files that look like a key or a login, but it doesn't recognize \
                     every password, and names can stay in the texts. Only you see the answers. If \
                     you allow it, that counts for all repos that let {name} see their code.{cost}"
                )
            }
            Self::Split => {
                let cost = cost("time");
                format!(
                    "May {name} propose how to split pull requests of {project}? It gets each \
                     one that you ask about: its title, its text, its changed lines with those \
                     around them, and the names of its files from GitHub, and the title, the \
                     description and the criteria of its story {from}, without the comments. \
                     cruisectl leaves out tokens and files that look like a key or a login, but \
                     it doesn't recognize every password. Only you see the proposal. If \
                     you allow it, that counts for all repos that let {name} see their code.{cost}"
                )
            }
            Self::Slides => {
                let cost = cost("time");
                format!(
                    "May {name} write the slides of your demos? It gets the goal of the sprint, \
                     and of each story that has a slide its title, its description and its \
                     criteria {from}. It gets no comments, no code and no pull requests, and not \
                     who built it. cruisectl leaves out tokens, but it doesn't recognize every \
                     password. Only you see the slides until you give them to somebody.{cost}"
                )
            }
            Self::Report => {
                let cost = cost("time");
                format!(
                    "May {name} turn your reports into sentences? It gets the page that you ask \
                     about: the keys and titles of stories, the titles of commits and pull \
                     requests with the names of their repos, the names of statuses and \
                     environments, and which agent did what. It gets no hours, no code and no \
                     comments, and of a page for a client only what the client may see. \
                     cruisectl leaves out tokens, but it doesn't recognize every password. Only \
                     you see the text until you give it to somebody.{cost}"
                )
            }
            Self::Rules => about_rules((name, project), &cost("time")),
        }
    }

    /// Why no program of the settings may do it, if the rules don't know it better.
    fn refusal(self, project: &str) -> String {
        if matches!(
            self,
            Self::Hints | Self::Replies | Self::Split | Self::Rules
        ) {
            return format!(
                "Your settings don't let the program that you said yes to see the code of \
                 {project} any more, so nothing was sent. Ask again."
            );
        }
        format!(
            "Your settings allow no AI program for {project}. Look at \"programs\" under [ai], and \
             at \"agents\" of its repos."
        )
    }
}

pub(super) enum Chosen {
    Go {
        choice: Choice,
        /// Whether its model runs on this computer.
        is_here: bool,
    },
    /// The user has to say yes first.
    Ask(AskFirst),
}

pub(super) struct AskFirst {
    /// Why it isn't the user's first choice.
    pub problems: Vec<String>,
    pub question: String,
    pub target: AiTarget,
    /// Whether its model runs on this computer.
    pub is_here: bool,
}

impl AskFirst {
    pub fn text(&self) -> String {
        let lines = self.problems.iter().chain([&self.question]);
        lines.map(String::as_str).collect::<Vec<_>>().join("\n")
    }
}

impl AiDesk {
    /// Sends no text to any program. The first one that works is asked, but only
    /// the user's first choice without a question, and none if a text shows a secret.
    pub(super) async fn choose(
        &self,
        account: &Account,
        (project, purpose): (&str, Purpose),
        rules: &Rules,
        agreed: Option<&AiTarget>,
        secrets: &ShownSecrets,
    ) -> Result<Chosen, String> {
        let service = StoryService::of(account.as_ref());
        let allowed: Vec<Program> = rules.programs.iter().map(|(program, _)| *program).collect();
        let mut problems: Vec<String> = Vec::new();
        for (at, (program, model)) in rules.programs.iter().enumerate() {
            if agreed.is_some_and(|agreed| agreed.program != program.command()) {
                continue;
            }
            let choice = Choice {
                program: *program,
                model: model.clone(),
                allowed: allowed.clone(),
                services: Vec::new(),
                variables: rules.variables.clone(),
            };
            let (choice, status) = self.with_services(choice).await;
            if let Some(problem) = problem(&status) {
                problems.push(problem);
                continue;
            }
            if let Some(problem) = leaves(rules, &status) {
                problems.push(problem);
                continue;
            }
            let target = target(&choice);
            let is_here = matches!(status.place, Some(Place::Here { .. }));
            let consent = Consent {
                account: account.clone(),
                target: target.clone(),
                purpose,
            };
            if agreed.is_some_and(|agreed| is_same_place(agreed, &target) && secrets.are_in(agreed))
            {
                // Tomorrow the same words could stand for another place.
                if !matches!(status.place, Some(Place::Unknown { .. })) {
                    self.remember(consent).await;
                }
                return Ok(Chosen::Go { choice, is_here });
            }
            let is_known = at == 0 && self.has(consent).await;
            if is_known && secrets.is_empty() {
                return Ok(Chosen::Go { choice, is_here });
            }
            let ask = if is_known {
                secrets.question(program.name())
            } else {
                purpose.question(service, (program.name(), project), is_here)
            };
            let mut question = question(&choice, &status, &ask);
            if !is_known && !secrets.is_empty() {
                question = format!("{question}\n{}", secrets.warning());
            }
            let target = AiTarget {
                secrets: secrets.hashes(),
                ..target
            };
            return Ok(Chosen::Ask(AskFirst {
                problems,
                question,
                target,
                is_here,
            }));
        }
        if problems.is_empty() {
            let refusal = rules.refusal.clone();
            return Err(refusal.unwrap_or_else(|| purpose.refusal(project)));
        }
        Err(problems.join(" "))
    }

    /// With every service that the program would use, and with no other place of the model
    /// than the last one found. Nothing goes there before the user has agreed.
    async fn with_services(&self, mut choice: Choice) -> (Choice, Status) {
        let mut status = self.programs.status(&choice).await;
        for _ in 0..ROUNDS {
            let Some(AiError::OtherService { services, .. }) = &status.problem else {
                break;
            };
            choice.services.extend(services.iter().cloned());
            status = self.programs.status(&choice).await;
        }
        let place = status.place.as_ref().and_then(Place::service);
        choice.services.extend(place);
        (choice, status)
    }

    async fn has(&self, consent: Consent) -> bool {
        let file = self.consents.clone();
        let known = on_disk(move || read(&file)).await;
        known.is_ok_and(|known| known.contains(&consent))
    }

    /// Whether the user has said yes to any program for this.
    pub(super) async fn has_any(&self, account: &Account, purpose: Purpose) -> bool {
        let file = self.consents.clone();
        let known = on_disk(move || read(&file)).await.unwrap_or_default();
        let mut known = known.iter();
        known.any(|yes| yes.account == *account && yes.purpose == purpose)
    }

    /// If this fails, the user is only asked again.
    async fn remember(&self, consent: Consent) {
        let _turn = self.files.lock().await;
        let file = self.consents.clone();
        let saved = on_disk(move || {
            let mut all = read(&file);
            if all.contains(&consent) {
                return Ok(());
            }
            all.push(consent);
            files::replace(&file, serde_json::to_vec_pretty(&all)?)
        });
        match saved.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!("could not save a consent: {}", error.kind()),
            Err(why) => tracing::warn!("could not save a consent: {why}"),
        }
    }
}

/// What can't be read is no consent.
fn read(file: &Path) -> Vec<Consent> {
    let bytes = fs::read(file).unwrap_or_default();
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn problem(status: &Status) -> Option<String> {
    let program = status.program.name();
    if let Some(problem) = &status.problem {
        return Some(problem.to_string());
    }
    let command = &status.login_command;
    (status.login == Login::No)
        .then(|| format!("{program} isn't logged in. Run \"{command}\" in a terminal."))
}

/// Whatever the yes says about secrets.
fn is_same_place(agreed: &AiTarget, target: &AiTarget) -> bool {
    let place = AiTarget {
        secrets: Vec::new(),
        ..agreed.clone()
    };
    place == *target
}

/// Why the text may not go to this program, if it has to stay on this computer.
fn leaves(rules: &Rules, status: &Status) -> Option<String> {
    let reason = rules.stays_here.as_ref()?;
    let why = match &status.place {
        Some(Place::Here { .. }) => return None,
        Some(place) => place.note(),
        None => format!("{} asks an AI service.", status.program.name()),
    };
    Some(format!("{why} {reason}"))
}

pub(super) fn target(choice: &Choice) -> AiTarget {
    let mut services: Vec<String> = choice.services.iter().map(shown).collect();
    services.sort();
    AiTarget {
        program: choice.program.command().into(),
        provider: provider(choice).map(String::from),
        services,
        secrets: Vec::new(),
    }
}

fn shown(service: &Service) -> String {
    match &service.address {
        Some(address) => format!("{address} (from {})", service.setting),
        None => format!("the service of {}", service.setting),
    }
}

/// For some programs, only the model tells where the texts go.
fn provider(choice: &Choice) -> Option<&str> {
    let model = choice.model.as_deref()?;
    let provider = model.split('/').next()?;
    choice.program.has_providers().then_some(provider)
}

fn question(choice: &Choice, status: &Status, ask: &str) -> String {
    let mut places: Vec<String> = choice.services.iter().map(shown).collect();
    if let Some(provider) = provider(choice) {
        places.insert(0, format!("the provider {provider}"));
    }
    let place = if places.is_empty() {
        choice.program.receiver().to_string()
    } else {
        places.join(", ")
    };
    let mut lines = vec![format!("{ask} They go to: {place}.")];
    lines.extend(status.place.as_ref().map(Place::note));
    lines.extend(status.notes.iter().cloned());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::Purpose;
    use crate::domain::StoryService;

    #[test]
    fn each_question_says_that_a_service_counts_it() {
        for purpose in [
            Purpose::Write,
            Purpose::Check,
            Purpose::Improve,
            Purpose::Hints,
            Purpose::Replies,
            Purpose::Report,
            Purpose::Slides,
        ] {
            let question =
                |is_here| purpose.question(StoryService::Jira, ("OpenCode", "PAY"), is_here);
            assert!(
                question(false).contains("counts towards your usage."),
                "{purpose:?}"
            );
            assert!(
                !question(true).contains("usage"),
                "{purpose:?} costs nothing here"
            );
        }
    }
}
