//! Keeps the logins of agents out of what they make. An agent can read the one that it
//! has, so whoever tricks it could have it put into a file or an answer.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;
use tokio::task::spawn_blocking;

use super::former;
use super::had::{self, Unknown, file_of};
use super::home::Folders;
use super::leak::{self, LoginValues, Seen};
use super::{AgentEnd, Runner};
use crate::ai::Program;
use crate::domain::work::{StepEnd, WorkId};

const IN_ANSWER: &str = "The agent's answer had your login for agents in it, so cruisectl threw \
     it away";

impl Runner {
    /// The values that nothing of this work may hold. **Ask before anything that an agent made
    /// is shown, committed or sent**, and treat an error like a yes: then nobody knows them.
    /// It is for the user, without a full stop. Never tell where a value was found together
    /// with the text there.
    ///
    /// They are those of the logins that agents of this work began with and made of them, also
    /// with an earlier engine, and those of now. So it helps nobody to log in anew or to
    /// replace the login. What an agent put there and nobody confirmed counts only for its own
    /// work.
    ///
    /// This is a net and no wall. It doesn't find a value that was split or encoded, nor one
    /// that came and went within moments, nor a login that the agent got from the service by
    /// itself and never had in its home. It reads files, so it may not be called where others
    /// wait.
    pub fn logins_of(&self, work: &WorkId) -> Result<LoginValues, String> {
        logins_of(&self.data_dir, &self.seen, work)
    }

    /// The same for several.
    pub fn logins_of_all(&self, works: &[WorkId]) -> Result<LoginValues, String> {
        let mut all = LoginValues::default();
        for work in works {
            all = all.and(self.logins_of(work)?);
        }
        Ok(all)
    }

    /// The same for a branch: all that agents of any work or conversation had. Several can have
    /// worked on it, and nobody knows any more which.
    ///
    /// Here a word that an agent has planted counts for all branches. That can hold up a push
    /// for no reason, but it lets nothing through.
    pub fn all_logins(&self) -> Result<LoginValues, String> {
        let mut all = LoginValues::default();
        for folders in homes(&self.data_dir) {
            let had = had::of_all(&folders).map_err(|unknown| match unknown {
                Unknown::Unreadable(file, error) => format!(
                    "Nobody can tell whether a login is in the commits, since cruisectl can't read \
                     which logins your agents had ({}). It is in the file {}. If you can't put that \
                     right, look through the commits yourself, and push them with Git",
                    error.kind(),
                    file.display()
                ),
                Unknown::NotNoted(folder) => format!(
                    "Nobody can tell whether a login is in the commits: there is a conversation \
                     with an agent, maybe an old one, and nothing says which login that agent had. \
                     Look through the commits yourself. If you don't need the conversation any \
                     more, delete the folder {}, then push again",
                    folder.display()
                ),
            })?;
            all = all.and(had).and(those_of_now(&folders));
        }
        // Last, since a step can begin or renew its login meanwhile.
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(all.and(seen.of_all()))
    }

    /// Takes away what the agent says if its login is in there, or if nobody can tell.
    pub(super) async fn without_login(&self, work: &WorkId, end: AgentEnd) -> AgentEnd {
        let (data_dir, seen, work) = (self.data_dir.clone(), Arc::clone(&self.seen), *work);
        let reading = spawn_blocking(move || logins_of(&data_dir, &seen, &work));
        let logins = reading.await.unwrap_or_else(|error| Err(error.to_string()));
        checked(end, logins)
    }
}

/// The end of a text that is about a work.
pub(crate) const OR_DROP_IT: &str =
    ". If you can't put that right, drop this work, and hand the story over again";

/// Also those of programs that can't be agents: they may have been, and nobody can forget a new
/// one.
fn homes(data_dir: &Path) -> impl Iterator<Item = Folders> {
    let now = Program::ALL.map(|program| Folders::new(data_dir, program));
    now.into_iter().chain(former::homes(data_dir))
}

fn logins_of(data_dir: &Path, seen: &Mutex<Seen>, work: &WorkId) -> Result<LoginValues, String> {
    let mut all = LoginValues::default();
    for folders in homes(data_dir) {
        let had = had::of_work(&folders, work).map_err(|error| {
            format!(
                "Nobody can tell whether a login is in the work, since cruisectl can't read which \
                 logins the agents of this work had ({}). It is in the file {}{OR_DROP_IT}",
                error.kind(),
                file_of(&folders, work).display()
            )
        })?;
        all = all.and(had).and(those_of_now(&folders));
    }
    // Last, since a step can begin or renew its login meanwhile.
    let seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(all.and(seen.of(work)))
}

/// As far as we know, no agent had these, unless they are noted too. So it does no harm if they
/// can't be read.
fn those_of_now(folders: &Folders) -> LoginValues {
    let now = leak::in_use(folders).unwrap_or_default();
    now.and(leak::waiting(folders).unwrap_or_default())
}

fn checked(end: AgentEnd, logins: Result<LoginValues, String>) -> AgentEnd {
    let why = match logins {
        Ok(logins) if !are_in(&logins, &end) => return end,
        Ok(_) => IN_ANSWER.into(),
        Err(why) => why,
    };
    // What we did to it still counts, and so does what the service said.
    let (words, step) = match end.end {
        StepEnd::Done(_)
        | StepEnd::Failed { .. }
        | StepEnd::WrongForm { .. }
        | StepEnd::GaveUp(_) => {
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
        StepEnd::GaveUp(words) => Some(words.as_str()),
        end => end.failure(),
    };
    let texts = own.into_iter().chain([end.words.as_str()]);
    let mut texts = texts.chain(end.refused.iter().chain(&end.blocked).map(String::as_str));
    let answer = end.answer.as_ref();
    texts.any(|text| logins.are_in_words(text))
        || answer.is_some_and(|answer| are_in_value(logins, answer))
}

fn are_in_value(logins: &LoginValues, value: &Value) -> bool {
    match value {
        Value::String(text) => logins.are_in_words(text),
        Value::Array(parts) => parts.iter().any(|part| are_in_value(logins, part)),
        Value::Object(parts) => parts
            .iter()
            .any(|(name, part)| logins.are_in_words(name) || are_in_value(logins, part)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::agent::samples::done;
    use crate::domain::work::LimitKind;

    const VALUE: &str = "made-up-value-0123456789";

    fn logins() -> LoginValues {
        LoginValues::of(VALUE)
    }

    fn with(change: impl FnOnce(&mut AgentEnd)) -> AgentEnd {
        let mut end = AgentEnd {
            words: "All is done.".into(),
            ..done()
        };
        change(&mut end);
        end
    }

    #[test]
    fn no_text_of_an_agent_shows_the_login() {
        let text = || format!("It is {VALUE}!");
        let ends = [
            with(|end| end.words = text()),
            with(|end| end.answer = Some(json!([text().replace("up", "u\u{200b}p")]))),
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
            with(|end| {
                end.end = StepEnd::WrongForm {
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
