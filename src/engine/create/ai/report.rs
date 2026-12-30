//! A page of the report as sentences. The window has the report, so it sends the page along,
//! and nothing of it stays here.

use std::collections::{BTreeMap, HashSet};
use std::hash::Hash;

use serde_json::Value;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::consent::Purpose;
use super::rules::{NamedProjects, ReportPlaces};
use super::suggest::LookKind;
use super::turn::{AiQuestion, AiTurn, JustRead};
use super::{Account, Engine, in_background};
use crate::ai::{BadReport, MOST_TO_TELL, read_report, report_job, whole_texts_of_report};
use crate::domain::report::{PageToTell, ToldPage};
use crate::domain::{AiTarget, PrId, StoryAnswer, StoryKey};
use crate::github::every_story_in;

const NO_AI: &str = "No AI can write here. The list can be copied and saved as it is.";
const NOTHING: &str = "There is nothing on this page that an AI could tell.";
const OTHER_LOGIN: &str = "The login changed meanwhile, so nothing was sent. Open the report \
                           again.";
const NOT_READ: &str = "Nothing in the AI's answer stands on this page, so there is no text. Try \
                        again.";

impl Engine {
    /// The user can stop it from the first moment until there is an answer.
    pub(super) async fn tell_report(
        &self,
        account: &Account,
        id: Uuid,
        page: &PageToTell,
        agreed: Option<&AiTarget>,
    ) -> Result<StoryAnswer, String> {
        let cancel = self.begin_look(id, LookKind::Report)?;
        let told = self.tell_page(account, page, agreed, &cancel).await;
        self.ended_look(id, &cancel, told)
    }

    async fn tell_page(
        &self,
        account: &Account,
        page: &PageToTell,
        agreed: Option<&AiTarget>,
        cancel: &CancellationToken,
    ) -> Result<StoryAnswer, String> {
        match page.entries().count() {
            0 => return Err(NOTHING.into()),
            count if count > MOST_TO_TELL => return Err(too_much(count)),
            _ => {}
        }
        let desk = self.desk().ok_or(NO_AI)?;
        let ai = desk.ai.as_ref().ok_or(NO_AI)?;
        let question = AiQuestion {
            account,
            cancel,
            about: ("this report", Purpose::Report),
            other_login: OTHER_LOGIN,
            is_costly: false,
        };
        let read = || async {
            let About { places, prs, keys } = About::new(self, page);
            Ok(JustRead {
                texts: (),
                rules: desk.rules_for_report(places).await?,
                prs,
                keys,
                agreed,
            })
        };
        let allowed = match self.wait_for_ai(ai, &question, read).await? {
            AiTurn::Go(allowed, ()) => allowed,
            AiTurn::Ask(first) => return Ok(first),
        };
        let by = allowed.name();
        let (job, of) = {
            let page = page.clone();
            in_background(move || (report_job(&page), page)).await?
        };
        let read = move |answer: &Value| {
            let (sentences, left_out) = read_report(answer, &of).map_err(|bad| bad.to_string())?;
            if sentences.is_empty() {
                return Err(NOT_READ.into());
            }
            Ok(ToldPage {
                by: by.into(),
                sentences,
                left_out,
            })
        };
        let unreadable = BadReport.to_string();
        let told = self.answer_of(allowed, "write a report", &job, unreadable, read);
        told.await.map(StoryAnswer::Told)
    }
}

/// What a page is about, as far as somebody can have a say in it.
struct About {
    places: ReportPlaces,
    prs: Vec<PrId>,
    /// The stories on it, and those that it names.
    keys: Vec<StoryKey>,
}

impl About {
    fn new(engine: &Engine, page: &PageToTell) -> Self {
        let mut places = ReportPlaces {
            is_unsure: page.is_unsure,
            ..ReportPlaces::default()
        };
        let mut prs: Vec<PrId> = Vec::new();
        let mut keys: Vec<StoryKey> = Vec::new();
        let project_of = |key: &StoryKey| key.project().map(String::from);
        for (story, item) in page.entries() {
            add(&mut keys, story.map(|story| story.key.clone()));
            add(&mut places.own, item.done.repo().map(String::from));
            add(&mut prs, item.done.pr().cloned());
        }
        add(&mut places.own, keys.iter().filter_map(project_of));
        add(&mut places.own, page.sure.iter().filter_map(project_of));
        let mut named = page.named.clone();
        for (text, repos) in whole_texts_of_report(page) {
            named.extend(every_story_in(&text, &repos));
        }
        let state = engine.lock();
        for of_pr in prs.iter().filter_map(|pr| state.named_by_pr(pr)) {
            let projects = NamedProjects::of(&of_pr, &BTreeMap::new());
            add(&mut places.own, projects.of_story().cloned());
            named.extend(of_pr.keys);
        }
        add(&mut places.mentioned, named.iter().filter_map(project_of));
        add(&mut keys, named);
        Self { places, prs, keys }
    }
}

/// Everything only once.
pub(super) fn add<T: Clone + Eq + Hash>(all: &mut Vec<T>, more: impl IntoIterator<Item = T>) {
    // Long texts can name thousands.
    let mut known: HashSet<T> = all.iter().cloned().collect();
    all.extend(more.into_iter().filter(|one| known.insert(one.clone())));
}

fn too_much(count: usize) -> String {
    format!(
        "This page has {count} entries, and an AI gets {MOST_TO_TELL} at most. Go to a single \
         day, or choose fewer days."
    )
}
