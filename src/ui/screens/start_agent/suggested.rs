//! The row about the setup that a repo suggests, and what the user chooses there.

use super::AgentSheet;
use crate::clean::in_one_line;
use crate::domain::{Preparing, SetupAnswer, SetupIdea, SuggestedSetup};
use crate::ui::text::{clean, fit};

/// Of the command, as long as nobody has chosen it. The form shows all of it before a yes.
const LONGEST_HINT: usize = 40;

/// Otherwise the first setup fails, and with it each run of the tests.
const NO_SERVERS: &str = "It can't download anything until you name the servers for that as \
     \"package_servers\" in your settings.";

/// What the user wants with the suggestion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SetupChoice {
    /// Also until they have chosen: nothing of the repo may run without a yes.
    #[default]
    NotNow,
    Use,
    Never,
}

impl SetupChoice {
    pub fn next(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::NotNow, true) | (Self::Never, false) => Self::Use,
            (Self::Use, true) | (Self::NotNow, false) => Self::Never,
            (Self::Never, true) | (Self::Use, false) => Self::NotNow,
        }
    }
}

impl AgentSheet {
    /// The command that the user can choose for the chosen repo.
    pub(super) fn suggested(&self) -> Option<&SuggestedSetup> {
        match self.repo()?.idea.as_ref()? {
            SetupIdea::Command(setup) => Some(setup).filter(|setup| setup.can_be_shown()),
            SetupIdea::Unfit { .. } | SetupIdea::Unread(_) => None,
        }
    }

    /// What happens in the folder before the agent starts, with what the user has chosen.
    pub(super) fn preparing(&self) -> Preparing {
        let Some(repo) = self.repo() else {
            return Preparing::default();
        };
        let mut prepare = repo.prepare.clone();
        if let Some(setup) = self.suggested().filter(|_| self.setup == SetupChoice::Use) {
            prepare.setup = Some(setup.command.clone());
        }
        prepare
    }

    /// What the user says to the suggestion.
    pub(super) fn setup_answer(&self) -> Option<SetupAnswer> {
        let setup = self.suggested()?;
        match self.setup {
            SetupChoice::NotNow => None,
            SetupChoice::Use => Some(SetupAnswer::Use {
                setup: setup.clone(),
                instead_of: self.repo()?.prepare.setup.clone(),
            }),
            SetupChoice::Never => Some(SetupAnswer::Never),
        }
    }

    /// The text of the row, if there is something to say.
    pub(super) fn about_setup(&self) -> Option<String> {
        let repo = self.repo()?;
        let now = if repo.prepare.setup.is_some() {
            "as before"
        } else {
            "none"
        };
        let text = match repo.idea.as_ref()? {
            SetupIdea::Command(SuggestedSetup { file, command }) if self.suggested().is_some() => {
                let file = in_one_line(file);
                match self.setup {
                    SetupChoice::NotNow => {
                        let command = fit(&in_one_line(command), LONGEST_HINT);
                        format!("{now}, but {file} suggests: {command}")
                    }
                    SetupChoice::Use => {
                        let text = format!(
                            "as {file} suggests, and saved in your settings for all stories"
                        );
                        if repo.has_servers {
                            text
                        } else {
                            format!("{text}. {NO_SERVERS}")
                        }
                    }
                    SetupChoice::Never => format!("{now}, and suggest none for this repo again"),
                }
            }
            SetupIdea::Command(SuggestedSetup { file, .. }) => {
                format!(
                    "{now}. {} suggests one that can't be shown.",
                    in_one_line(file)
                )
            }
            SetupIdea::Unfit { file, why } => {
                format!("{now}. {} {}.", in_one_line(file), clean(why))
            }
            SetupIdea::Unread(why) => format!(
                "{now}. Nobody could look whether the repo suggests one: {}",
                clean(why)
            ),
        };
        Some(text)
    }
}
