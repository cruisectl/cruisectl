//! A page of the report as sentences. The window has the report, so it sends the page along,
//! and nothing of it stays here.

use std::collections::HashSet;
use std::hash::Hash;

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::check::needs_yes;
use super::consent::{Chosen, Purpose};
use super::rules::{NamedProjects, ReportPlaces};
use super::secrets::ShownSecrets;
use super::suggest::{LookKind, unless_stopped};
use super::{Account, Engine, STOPPED, in_background};
use crate::ai::{Answer, BadReport, MOST_TO_TELL, read_report, report_job};
use crate::domain::report::{PageToTell, ToldPage};
use crate::domain::{AiTarget, PrId, StoryAnswer, StoryKey};
use crate::engine::text::Label;
use crate::github::{issues_in_title, mentions};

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
        self.end_look(id);
        // What was paid for stays, also if the stop came a moment later.
        told.map_err(|why| {
            if cancel.is_cancelled() {
                self.lock().new_stories.why_stopped().into()
            } else {
                why
            }
        })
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
        // The question hides them.
        let none = ShownSecrets::default();
        // Whoever is logged in now may not know these stories.
        let is_same_login = || {
            let is_same = self.lock().whose.account == *account;
            is_same.then_some(()).ok_or(OTHER_LOGIN)
        };
        let choose = async || {
            let about = About::new(self, page);
            let mut rules = desk.rules_for_report(about.places).await?;
            if rules.stays_here.is_none() {
                let prs: Vec<&PrId> = about.prs.iter().collect();
                rules.stays_here = self.promise(account, &prs, &about.keys).await?;
            }
            if rules.stays_here.is_none() {
                rules.stays_here = self.promise_by_old_key(account, &about.keys).await?;
            }
            let what = ("this report", Purpose::Report);
            let chosen = ai.choose(account, what, &rules, agreed, &none).await?;
            // It can take some seconds until the program has said who gets the texts.
            is_same_login()?;
            Ok::<_, String>(chosen)
        };
        // Whoever has to say yes first doesn't wait for the questions before this one.
        if let Chosen::Ask(first) = unless_stopped(cancel, choose()).await? {
            return Ok(needs_yes(first));
        }
        let turn = async { Ok::<_, String>(ai.turn.lock().await) };
        let _turn = unless_stopped(cancel, turn).await?;
        // It can have waited for long, and the settings may be others by now.
        let choice = match unless_stopped(cancel, choose()).await? {
            Chosen::Go { choice, .. } => choice,
            Chosen::Ask(first) => return Ok(needs_yes(first)),
        };
        let program = choice.program.name();
        let (job, of) = {
            let page = page.clone();
            in_background(move || (report_job(&page), page)).await?
        };
        let reply = ai.programs.run(&choice, &job, cancel).await;
        if cancel.is_cancelled() {
            self.log_report(program, "stopped");
            return Err(STOPPED.into());
        }
        let read = match reply {
            Ok(reply) => match reply.answer {
                Answer::Checked(value) => {
                    let read = in_background(move || read_report(&value, &of)).await?;
                    read.map_err(|bad| bad.to_string())
                }
                Answer::Raw(_) => Err(BadReport.to_string()),
            },
            Err(error) => Err(error.to_string()),
        };
        let read = read.and_then(|(sentences, left_out)| {
            if sentences.is_empty() {
                return Err(NOT_READ.into());
            }
            Ok(ToldPage {
                by: program.into(),
                sentences,
                left_out,
            })
        });
        let result = match &read {
            Ok(_) => "ok",
            Err(_) => "the AI said nothing of use",
        };
        self.log_report(program, result);
        read.map(StoryAnswer::Told)
    }

    /// Without anything of the page or the AI, as the log is kept.
    fn log_report(&self, program: &str, result: &str) {
        let label = Label {
            what: format!("write a report with {program}"),
            target: None,
            done: String::new(),
        };
        self.change(|state| state.log_action(&label, result));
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
        let state = engine.lock();
        add(&mut places.own, page.sure.iter().filter_map(project_of));
        let mut named = page.named.clone();
        for (_, item) in page.entries() {
            let title = item.deed(page.detail).1.unwrap_or_default();
            let keys = mentions("", &title, "").into_iter();
            named.extend(keys.map(|mention| mention.key));
            named.extend(issues_in_title(
                &title,
                item.done.repo().unwrap_or_default(),
            ));
        }
        for of_pr in prs.iter().filter_map(|pr| state.named_by_pr(pr)) {
            add(&mut places.own, NamedProjects::of(&of_pr).of_story);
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
