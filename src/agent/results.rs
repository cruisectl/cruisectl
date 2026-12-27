//! Keeps the logins of agents out of what they make. An agent can read the one that it
//! has, so whoever tricks it could have it put into a file or an answer.

use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;
use tokio::task::spawn_blocking;

use super::home::{Folders, login_command};
use super::leak::{self, LoginValues, Seen};
use super::{AgentEnd, Runner, opencode};
use crate::ai::Program;
use crate::domain::work::{StepEnd, WorkId};

/// Those that get a login of ours. An agent of another one has none that we could know.
const WITH_LOGIN: [Program; 3] = [Program::Claude, Program::OpenCode, Program::Codex];

const IN_ANSWER: &str = "The agent's answer had your login for agents in it, so cruisectl threw \
     it away";

impl Runner {
    /// The values that nothing of this work may hold. **Ask before anything that an agent made
    /// is shown, committed or sent**, and treat an error like a yes: then nobody knows them.
    /// It is for the user, without a full stop. Never tell where a value was found together
    /// with the text there.
    ///
    /// They are those of the logins of now, those with which steps of this runner began, and
    /// those that they renewed, so it helps an agent nothing to replace its login. What an
    /// agent put there and nobody confirmed counts only for its own work. Keep one runner for
    /// all steps: a new one knows only the logins of now. So look at the files as soon as an
    /// agent has ended, not only before a commit.
    ///
    /// This is a net and no wall. It doesn't find a value that was split or encoded, nor one
    /// that came and went within moments. It reads files, so it may not be called where others
    /// wait.
    pub fn logins_of(&self, work: &WorkId) -> Result<LoginValues, String> {
        logins_of(&self.data_dir, &self.seen, work)
    }

    /// Takes away what the agent says if its login is in there, or if nobody can tell.
    pub(super) async fn without_login(&self, work: &WorkId, end: AgentEnd) -> AgentEnd {
        let (data_dir, seen, work) = (self.data_dir.clone(), Arc::clone(&self.seen), *work);
        let reading = spawn_blocking(move || logins_of(&data_dir, &seen, &work));
        let logins = reading.await.unwrap_or_else(|error| Err(error.to_string()));
        checked(end, logins)
    }
}

fn logins_of(data_dir: &Path, seen: &Mutex<Seen>, work: &WorkId) -> Result<LoginValues, String> {
    let mut all = LoginValues::default();
    for program in WITH_LOGIN {
        let folders = Folders::new(data_dir, program);
        match leak::in_use(&folders) {
            Ok(values) => all = all.and(values),
            // Another program than the one of this work.
            Err(_) if !had_login(&folders, program, work).unwrap_or(true) => {}
            Err(_) => {
                let command = login_command(data_dir, program);
                return Err(format!(
                    "Log in for agents again: the login for {} can't be read, so nobody can \
                     tell whether it is in the work. Run {command}",
                    program.name()
                ));
            }
        }
        // No agent ever had one that still waits, so it does no harm if it can't be read.
        all = all.and(leak::waiting(&folders).unwrap_or_default());
    }
    // Last, since a step can begin or renew its login meanwhile.
    let seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(all.and(seen.of(work)))
}

/// Whether an agent of this work can have seen a login of this program, also with an earlier
/// engine.
fn had_login(folders: &Folders, program: Program, work: &WorkId) -> io::Result<bool> {
    let own = folders.of_work(work);
    if program == Program::OpenCode {
        // With a model on this computer it works without one.
        own.join(opencode::HAD_KEY).try_exists()
    } else {
        own.try_exists()
    }
}

fn checked(end: AgentEnd, logins: Result<LoginValues, String>) -> AgentEnd {
    let why = match logins {
        Ok(logins) if !are_in(&logins, &end) => return end,
        Ok(_) => IN_ANSWER.into(),
        Err(why) => why,
    };
    // What we did to it still counts, and so does what the service said.
    let (words, step) = match end.end {
        StepEnd::Done(_) | StepEnd::Failed { .. } | StepEnd::GaveUp(_) => {
            let again = false;
            (String::new(), StepEnd::Failed { why, again })
        }
        other => (format!("{why}."), other),
    };
    AgentEnd {
        end: step,
        answer: None,
        words,
        refused: Vec::new(),
        blocked: Vec::new(),
        ..end
    }
}

/// Whether one of the texts that can come from the agent has one of them.
fn are_in(logins: &LoginValues, end: &AgentEnd) -> bool {
    let own = match &end.end {
        StepEnd::Failed { why, .. } => Some(why),
        StepEnd::GaveUp(words) => Some(words),
        _ => None,
    };
    let texts = own.into_iter().chain([&end.words]);
    let mut texts = texts.chain(&end.refused).chain(&end.blocked);
    let answer = end.answer.as_ref();
    texts.any(|text| logins.are_in(text.as_bytes()))
        || answer.is_some_and(|answer| are_in_value(logins, answer))
}

fn are_in_value(logins: &LoginValues, value: &Value) -> bool {
    match value {
        Value::String(text) => logins.are_in(text.as_bytes()),
        Value::Array(parts) => parts.iter().any(|part| are_in_value(logins, part)),
        Value::Object(parts) => parts
            .iter()
            .any(|(name, part)| logins.are_in(name.as_bytes()) || are_in_value(logins, part)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::agent::Act;
    use crate::domain::work::LimitKind;

    const VALUE: &str = "made-up-value-0123456789";

    fn logins() -> LoginValues {
        leak::one(VALUE).expect("it looks like a real one")
    }

    fn with(change: impl FnOnce(&mut AgentEnd)) -> AgentEnd {
        let mut end = AgentEnd {
            words: "All is done.".into(),
            ..Act::done().end
        };
        change(&mut end);
        end
    }

    #[test]
    fn no_text_of_an_agent_shows_the_login() {
        let text = || format!("It is {VALUE}!");
        let ends = [
            with(|end| end.words = text()),
            with(|end| end.answer = Some(json!({"points": [{"why": text()}]}))),
            with(|end| end.answer = Some(json!({VALUE: 1}))),
            with(|end| end.refused = vec!["Edit".into(), text()]),
            with(|end| end.blocked = vec![text()]),
            with(|end| end.end = StepEnd::GaveUp(text())),
            with(|end| {
                end.end = StepEnd::Failed {
                    why: text(),
                    again: true,
                }
            }),
        ];
        for (at, end) in ends.into_iter().enumerate() {
            let end = checked(end, Ok(logins()));
            let failed = StepEnd::Failed {
                why: IN_ANSWER.into(),
                again: false,
            };
            assert_eq!(end.end, failed, "{at}");
            assert!(!are_in(&logins(), &end) && end.answer.is_none(), "{at}");
            assert_eq!(end.words, "", "{at}");
        }
    }

    #[test]
    fn harmless_texts_stay() {
        let end = || with(|end| end.answer = Some(json!({"plan": "Add it."})));
        assert_eq!(checked(end(), Ok(logins())), end());
        assert_eq!(checked(end(), Ok(LoginValues::default())), end());
    }

    /// Nobody may take silence for a no.
    #[test]
    fn nothing_is_shown_if_nobody_knows_the_login() {
        let end = checked(with(|_| {}), Err("Log in".into()));
        let failed = StepEnd::Failed {
            why: "Log in".into(),
            again: false,
        };
        assert_eq!((end.end, &*end.words), (failed, ""));
    }

    /// Or the work would stop for the wrong reason.
    #[test]
    fn a_step_that_was_ended_stays_so() {
        for how in [
            StepEnd::Stopped,
            StepEnd::Stalled,
            StepEnd::Limit(LimitKind::Time),
            StepEnd::UsageLimit { until: None },
        ] {
            let end = with(|end| {
                end.end = how.clone();
                end.words = VALUE.into();
            });
            let end = checked(end, Ok(logins()));
            assert_eq!(end.end, how);
            assert_eq!(end.words, format!("{IN_ANSWER}."));
        }
    }
}
