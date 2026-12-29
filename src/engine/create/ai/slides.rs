//! What finished stories have made better, in plain words for the slides of a demo. The window
//! says which stories, and all texts are read anew.

use std::fmt::Write as _;
use std::sync::Arc;

use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::check::needs_yes;
use super::consent::{Chosen, Purpose};
use super::report::add;
use super::rules::ReportPlaces;
use super::secrets::ShownSecrets;
use super::suggest::{LookKind, unless_stopped};
use super::{Account, Engine, STOPPED, in_background};
use crate::ai::{Answer, BadSlides, MOST_SLIDES, StoryForSlide, read_slides, slides_job};
use crate::domain::slides::SlidesByAi;
use crate::domain::{AiTarget, StoryAnswer, StoryDetails, StoryKey, plain_without_names};
use crate::engine::text::Label;
use crate::github::{issues_in_title, mentions};
use crate::ports::Jira;

const NO_AI: &str = "No AI can write here. Each slide can be written by hand.";
const NOTHING: &str = "There is no slide whose text an AI could write.";
const OTHER_LOGIN: &str = "The login changed meanwhile, so nothing was sent. Open the slides \
                           again.";
const NOT_READ: &str = "The AI wrote nothing that these stories say too, so all slides are as they \
                        were. Try again, or write them by hand.";
/// How many stories are read at once.
const AT_ONCE: usize = 5;

/// What the user wants to have texts for.
pub(super) struct WantedSlides {
    pub goal: Option<String>,
    pub stories: Vec<StoryKey>,
}

impl Engine {
    /// The user can stop it from the first moment until there is an answer.
    pub(super) async fn write_slides(
        &self,
        account: &Account,
        id: Uuid,
        wanted: WantedSlides,
        agreed: Option<&AiTarget>,
    ) -> Result<StoryAnswer, String> {
        let cancel = self.begin_look(id, LookKind::Slides)?;
        let written = self.texts_for(account, wanted, agreed, &cancel).await;
        self.end_look(id);
        // What was paid for stays, also if the stop came a moment later.
        written.map_err(|why| {
            if cancel.is_cancelled() {
                self.lock().new_stories.why_stopped().into()
            } else {
                why
            }
        })
    }

    async fn texts_for(
        &self,
        account: &Account,
        wanted: WantedSlides,
        agreed: Option<&AiTarget>,
        cancel: &CancellationToken,
    ) -> Result<StoryAnswer, String> {
        let WantedSlides { goal, stories } = wanted;
        let mut keys = Vec::new();
        add(&mut keys, stories);
        match keys.len() {
            0 => return Err(NOTHING.into()),
            count if count > MOST_SLIDES => return Err(too_many(count)),
            _ => {}
        }
        let desk = self.desk().ok_or(NO_AI)?;
        let ai = desk.ai.as_ref().ok_or(NO_AI)?;
        // The question hides them.
        let none = ShownSecrets::default();
        // Whoever is logged in now may not know these stories.
        let is_same_login = || {
            let is_same = self.lock().whose.account == *account;
            is_same.then_some(()).ok_or(OTHER_LOGIN)
        };
        let choose = async |about: About| {
            let mut rules = desk.rules_for_slides(about.places).await?;
            if rules.stays_here.is_none() {
                rules.stays_here = self.promise(account, &[], &about.keys).await?;
            }
            if rules.stays_here.is_none() {
                rules.stays_here = self.promise_by_old_key(account, &about.keys).await?;
            }
            let what = ("these slides", Purpose::Slides);
            let chosen = ai.choose(account, what, &rules, agreed, &none).await?;
            // It can take some seconds until the program has said who gets the texts.
            is_same_login()?;
            Ok::<_, String>(chosen)
        };
        // Whoever has to say yes first doesn't wait for the questions before this one.
        let first = choose(About::new(&keys, &[], None));
        if let Chosen::Ask(first) = unless_stopped(cancel, first).await? {
            return Ok(needs_yes(first));
        }
        let turn = async { Ok::<_, String>(ai.turn.lock().await) };
        let _turn = unless_stopped(cancel, turn).await?;
        let read = unless_stopped(cancel, self.read_for_slides(account, &keys)).await?;
        // They can have moved to another project, and their texts can name others. The settings
        // may be others by now too.
        let about = About::new(&keys, &read, goal.as_deref());
        let choice = match unless_stopped(cancel, choose(about)).await? {
            Chosen::Go { choice, .. } => choice,
            Chosen::Ask(first) => return Ok(needs_yes(first)),
        };
        let program = choice.program.name();
        let stories: Vec<_> = keys.into_iter().zip(&read).map(for_slide).collect();
        let (job, goal, stories) = in_background(move || {
            let job = slides_job(goal.as_deref(), &stories);
            (job, goal, stories)
        })
        .await?;
        let reply = ai.programs.run(&choice, &job, cancel).await;
        if cancel.is_cancelled() {
            self.log_slides(program, "stopped");
            return Err(STOPPED.into());
        }
        let read = match reply {
            Ok(reply) => match reply.answer {
                Answer::Checked(value) => {
                    let read = move || read_slides(&value, goal.as_deref(), &stories);
                    in_background(read).await?.map_err(|bad| bad.to_string())
                }
                Answer::Raw(_) => Err(BadSlides.to_string()),
            },
            Err(error) => Err(error.to_string()),
        };
        let read = read.and_then(|read| {
            if read.texts.is_empty() {
                return Err(NOT_READ.into());
            }
            Ok(SlidesByAi {
                by: program.into(),
                texts: read.texts,
                left_out: read.left_out,
            })
        });
        let result = match &read {
            Ok(_) => "ok",
            Err(_) => "the AI said nothing of use",
        };
        self.log_slides(program, result);
        read.map(StoryAnswer::Slides)
    }

    /// All of them in this order, or why one can't be read. Without its text, an AI could only
    /// guess.
    async fn read_for_slides(
        &self,
        account: &Account,
        keys: &[StoryKey],
    ) -> Result<Vec<StoryDetails>, String> {
        let mut all = Vec::new();
        for some in keys.chunks(AT_ONCE) {
            let mut asking = JoinSet::new();
            for (at, key) in some.iter().cloned().enumerate() {
                let (engine, account) = (self.clone(), account.clone());
                asking.spawn(async move {
                    let asked = key.clone();
                    let read = async move |jira: Arc<dyn Jira>| jira.details(&asked, None).await;
                    let read = engine.ask_jira(&account, read).await;
                    let read = read.map_err(|error| {
                        format!("{key} couldn't be read, so nothing was sent to an AI: {error}")
                    });
                    (at, read)
                });
            }
            let mut read = asking.join_all().await;
            read.sort_by_key(|(at, _)| *at);
            for (_, details) in read {
                all.push(details?);
            }
        }
        Ok(all)
    }

    /// Without anything of the stories or the AI, as the log is kept.
    fn log_slides(&self, program: &str, result: &str) {
        let label = Label {
            what: format!("write slides with {program}"),
            target: None,
            done: String::new(),
        };
        self.change(|state| state.log_action(&label, result));
    }
}

/// Whose limits and promises hold.
struct About {
    places: ReportPlaces,
    /// The stories, with the keys that they have now, and those that they name.
    keys: Vec<StoryKey>,
}

impl About {
    /// As long as nothing was `read`, only the keys are known.
    fn new(keys: &[StoryKey], read: &[StoryDetails], goal: Option<&str>) -> Self {
        let mut keys = keys.to_vec();
        add(&mut keys, read.iter().map(|details| details.key.clone()));
        let project_of = |key: &StoryKey| key.project().map(String::from);
        let mut places = ReportPlaces::default();
        add(&mut places.own, keys.iter().filter_map(project_of));
        let mut named = Vec::new();
        let texts = read.iter().map(|details| {
            let repo = details.key.project().unwrap_or_default();
            (repo, format!("{}\n{}", details.title, text_of(details)))
        });
        let goal = goal.map(|goal| ("", goal.to_owned()));
        for (repo, text) in texts.chain(goal) {
            let mentions = mentions("", &text, "").into_iter();
            named.extend(mentions.map(|mention| mention.key));
            named.extend(issues_in_title(&text, repo));
        }
        add(&mut places.mentioned, named.iter().filter_map(project_of));
        add(&mut keys, named);
        Self { places, keys }
    }
}

/// Without comments, files and links. The names of people are no part of it.
fn for_slide((key, details): (StoryKey, &StoryDetails)) -> StoryForSlide {
    StoryForSlide {
        key,
        title: details.title.clone(),
        text: text_of(details),
    }
}

/// The description, and the criteria if they stand elsewhere.
fn text_of(details: &StoryDetails) -> String {
    let mut text = plain_without_names(&details.description);
    if !details.has_criteria_in_description() {
        for criterion in &details.criteria {
            let _ = write!(text, "\n- {criterion}");
        }
    }
    text
}

fn too_many(count: usize) -> String {
    format!(
        "There are {count} slides, and an AI gets {MOST_SLIDES} stories at most. Take some of the \
         slides away first."
    )
}
