//! What finished stories have made better, in plain words for the slides of a demo. The window
//! says which stories, and all texts are read anew.

use std::fmt::Write as _;
use std::sync::Arc;

use serde_json::Value;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::consent::Purpose;
use super::report::add;
use super::rules::ReportPlaces;
use super::suggest::LookKind;
use super::turn::{AiQuestion, AiTurn, JustRead};
use super::{Account, Engine, in_background};
use crate::ai::{
    BadSlides, MOST_SLIDES, StoryForSlide, read_slides, slides_job, whole_texts_of_slides,
};
use crate::domain::slides::SlidesByAi;
use crate::domain::{AiTarget, StoryAnswer, StoryDetails, StoryKey, plain_without_names};
use crate::github::every_story_in;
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
        self.ended_look(id, &cancel, written)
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
        let question = AiQuestion {
            account,
            cancel,
            about: ("these slides", Purpose::Slides),
            other_login: OTHER_LOGIN,
            is_costly: true,
        };
        // They can have moved to another project, and their texts can name others. So which
        // program may write is only known once they were read.
        let read = || async {
            let texts = self.read_for_slides(account, &keys).await?;
            let About { places, keys } = About::new(&keys, &texts, goal.as_deref());
            let rules = desk.rules_for_slides(places).await?;
            // The yes was for a program that may not read all of them any more. Another one
            // may, after a yes of its own.
            let agreed = agreed.filter(|agreed| {
                let mut programs = rules.programs.iter();
                programs.any(|(program, _)| program.command() == agreed.program)
            });
            Ok(JustRead {
                texts,
                rules,
                prs: Vec::new(),
                keys,
                agreed,
            })
        };
        let (allowed, texts) = match self.wait_for_ai(ai, &question, read).await? {
            AiTurn::Go(allowed, texts) => (allowed, texts),
            AiTurn::Ask(first) => return Ok(first),
        };
        let by = allowed.name();
        let stories: Vec<_> = keys.into_iter().zip(&texts).map(for_slide).collect();
        let (job, goal, stories) = in_background(move || {
            let job = slides_job(goal.as_deref(), &stories);
            (job, goal, stories)
        })
        .await?;
        let read = move |answer: &Value| {
            let read = read_slides(answer, goal.as_deref(), &stories);
            let read = read.map_err(|bad| bad.to_string())?;
            if read.texts.is_empty() {
                return Err(NOT_READ.into());
            }
            Ok(SlidesByAi {
                by: by.into(),
                texts: read.texts,
                left_out: read.left_out,
            })
        };
        let unreadable = BadSlides.to_string();
        let written = self.answer_of(allowed, "write slides", &job, unreadable, read);
        written.await.map(StoryAnswer::Slides)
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
}

/// Whose limits and promises hold.
struct About {
    places: ReportPlaces,
    /// The stories, with the keys that they have now, and those that they name.
    keys: Vec<StoryKey>,
}

impl About {
    fn new(keys: &[StoryKey], read: &[StoryDetails], goal: Option<&str>) -> Self {
        let mut keys = keys.to_vec();
        add(&mut keys, read.iter().map(|details| details.key.clone()));
        let project_of = |key: &StoryKey| key.project().map(String::from);
        let mut places = ReportPlaces::default();
        add(&mut places.own, keys.iter().filter_map(project_of));
        let mut named = Vec::new();
        let stories = read.iter().map(|details| (details.key.clone(), details));
        let stories: Vec<_> = stories.map(for_slide).collect();
        for (text, repos) in whole_texts_of_slides(goal, &stories) {
            named.extend(every_story_in(&text, &repos));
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
