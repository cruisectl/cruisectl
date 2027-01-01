//! The texts of a work that others get to read: the messages of its commits and its pull
//! request.
//!
//! In a public repository, they tell nothing about the story unless the settings allow it.
//! One that nobody could look at counts as public.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, OwnedMutexGuard};
use tokio::task::spawn_blocking;
use tokio::time::{Instant, timeout};
use tokio_util::sync::CancellationToken;

use super::carry_out::unknown;
use super::deeds::github_failed;
use super::findings::Findings;
use super::outside::{Failure, RepoTemplate, Written};
use super::proofs::{Eyes, Wanted, proofs_for_text};
use super::saying::Saying;
use super::sent::{Kept, Outside};
use super::test_run;
use super::words::{LOOK, Words, unread};
use crate::agent::LoginValues;
use crate::clean::hidden_behind_colors;
use crate::domain::pr_text::{
    AgentWords, AppTrial, Criteria, Filled, Filling, Hiding, Naming, PartFacts, Places, Private,
    SecondReview, Section, Shown, StoryNames, SummaryFacts, Template, TemplateAt, TextBeside,
    TitleStory, UntoldKey, accepted, add_part, choose_template, describe_anew, fill, headings,
    name, our_part, own_part, proven, reason, replace_part, reviewed, safe_words, stricter,
    stricter_without_keys, summary, summary_heading,
};
use crate::domain::proof::{CriterionId, Proof, Proposal};
use crate::domain::review::ReviewAnswer;
use crate::domain::weakened::SeenChange;
use crate::domain::work::{StepRecord, Why};
use crate::domain::{Effort, PartHash, Sha, StoryKey};
use crate::ports::{AboutRepo, LoopDeed, PrTexts};
use crate::secrets::Hidden;
use crate::store::{Loaded, Note, NoteKind, SavedWork};

/// Stands for a reason of the user in which something private could still be read.
const NO_REASON: &str = "(left out, since it tells something that isn't public)";

/// A question shows no more than 100 characters of a reason.
const NO_KIND: &str =
    "Jira hasn't told the type of the story yet. Check your connection and your login to Jira";

pub(in crate::engine) fn no_kind(story: &StoryKey) -> String {
    story.service().says(NO_KIND)
}

/// How long a text for people waits until everything about the proofs is read.
const LONGEST_TEXT: Duration = Duration::from_secs(120);

const IN_TEXT: &str = "one of your logins would be in a text for GitHub, so nothing was sent. Drop \
    this work, and hand the story over again";
const NO_TITLE: &str = "there is no other title to try";

/// Another title of the pull request, and the one before it.
pub(super) struct Retitled {
    pub title: String,
    pub was: String,
}

/// Why nobody can tell whether there is another title.
pub(super) struct NoTitle {
    pub failure: Failure,
    /// What the work waits for if another try may help.
    pub waits_for: Why,
}

fn without(waits_for: Why) -> impl Fn(Failure) -> NoTitle {
    move |failure| NoTitle { failure, waits_for }
}

/// What the settings and Jira say for the pull request of a work.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrMeans {
    /// The pattern of its title.
    pub pattern: Option<String>,
    /// The path of its template in the repo.
    pub template: Option<String>,
    /// Whether everybody may read about the story in a public repo.
    pub public_story: bool,
    /// Whether nobody may read the key of the story, also in a repo that isn't public.
    pub hides_key: bool,
    /// How thoroughly Copilot reviews it, if it should.
    pub copilot: Option<Effort>,
    /// The model that writes the change, if the settings name one.
    pub model: Option<String>,
}

/// What the agent can write something below.
#[derive(Default)]
pub(super) struct TemplateHeadings {
    pub all: Vec<String>,
    /// The one that gets the summary without asking the agent for more.
    pub for_summary: Option<String>,
}

/// All that the texts of one step need.
struct Facts<'a> {
    words: &'a Words,
    saved: &'a SavedWork,
    /// `None` if GitHub didn't tell.
    about: Option<AboutRepo>,
    means: PrMeans,
    places: Places,
    /// Those that the agents of this work had.
    logins: LoginValues,
    proof: Loaded<Note>,
    review: Option<Review>,
    trial: AppTrial,
}

/// All that a text must not tell, also for another thread.
struct KeptPrivate {
    places: Places,
    titles: Vec<String>,
    texts: Vec<String>,
    site: Option<String>,
    tells_story: bool,
    /// If nobody may read it.
    key: Option<String>,
    hidden: Hidden,
    logins: LoginValues,
}

impl KeptPrivate {
    /// Without those that cruisectl knows, and those of its agents.
    fn without_logins(&self, text: &str) -> String {
        without_known(text, &self.hidden, &self.logins)
    }

    fn with<T>(&self, write: impl FnOnce(&Private<'_>) -> T) -> T {
        let story = StoryNames {
            titles: &self.titles,
            texts: &self.texts,
            site: self.site.as_deref(),
        };
        write(&Private {
            places: &self.places,
            story: (!self.tells_story).then_some(story),
            key: self.key.as_deref().map(|key| UntoldKey {
                key,
                site: self.site.as_deref(),
            }),
            without_logins: &|text| self.without_logins(text),
        })
    }
}

/// Also where the rest of a color parts one of them.
fn without_known(text: &str, hidden: &Hidden, logins: &LoginValues) -> String {
    hidden_behind_colors(text, |text| logins.without(&hidden.redact(text)))
}

/// Lets only one write the reasons for others at a time. Clones wait for each other.
#[derive(Clone, Default)]
pub struct ReasonTurn(Arc<Mutex<()>>);

impl ReasonTurn {
    /// It is over with what this returns.
    pub(super) async fn take(&self) -> OwnedMutexGuard<()> {
        self.0.clone().lock_owned().await
    }

    /// How many have it, wait for it or could take it.
    #[cfg(test)]
    pub(super) fn users(&self) -> usize {
        Arc::strong_count(&self.0)
    }
}

/// What a second agent says about the commit.
struct Review {
    answer: ReviewAnswer,
    /// The criteria of the story as it is now. `None` if nobody could read it.
    criteria: Option<Vec<String>>,
    /// For each of these criteria, or else for those that the review had.
    proofs: Vec<Proof>,
}

impl Words {
    async fn facts_for<'a>(
        &'a self,
        saved: &'a SavedWork,
        about: Option<AboutRepo>,
    ) -> Result<Facts<'a>, Failure> {
        let proof = self.book.notes(NoteKind::Proof, saved.work.id).await;
        Ok(Facts {
            words: self,
            saved,
            about,
            means: self.sources.pr(saved).await?,
            places: self.folders.places(&saved.work.place()).await?,
            logins: self.folders.logins_of(&saved.work.place()).await?,
            proof: proof.map_err(|error| unread(&error))?,
            review: None,
            trial: AppTrial::Unknown,
        })
    }

    /// `None` if nobody has reviewed the commit, or if the review can't be read whole.
    async fn review_for(&self, facts: &Facts<'_>, head: &Sha) -> Result<Option<Review>, Failure> {
        let (saved, work) = (facts.saved, &facts.saved.work);
        let notes = self.book.notes(NoteKind::Finding, work.id).await;
        let known = Findings::of(&notes.map_err(|error| unread(&error))?, work);
        let Some(answer) = known.whole_review(head).cloned() else {
            return Ok(None);
        };
        let end = Instant::now() + LONGEST_TEXT;
        let criteria = self.criteria_for_text(saved).await;
        let proposals = answer.criteria.iter().map(|it| it.proposal.clone());
        let proposals: Vec<Proposal> = proposals.collect();
        let ids = match &criteria {
            Some(now) => CriterionId::of_all(now),
            None => proposals.iter().map(|it| it.criterion.clone()).collect(),
        };
        let pr = match &work.pr {
            Some(id) => self.github.pr_with_evidence(id).await,
            None => Ok(None),
        };
        let pr = pr.map_err(|error| github_failed(&error))?;
        let eyes = Eyes {
            folders: self.folders.clone(),
            github: self.github.clone(),
        };
        let wanted = Wanted {
            work,
            head: Some(head.clone()),
            pr: pr.as_ref().map(|(pr, _)| pr),
            criteria: ids,
            proposals,
            runs: &facts.proof,
        };
        Ok(Some(Review {
            proofs: proofs_for_text(&eyes, &wanted, end).await,
            answer,
            criteria,
        }))
    }

    /// If Jira is silent, those that were read before still count as long as the board knows of
    /// no change.
    async fn criteria_for_text(&self, saved: &SavedWork) -> Option<Vec<String>> {
        let story = timeout(LOOK, self.sources.story(saved)).await;
        if let Ok(Ok(story)) = story {
            return Some(story.criteria);
        }
        let known = timeout(LOOK, self.sources.criteria(saved)).await;
        known.ok()?.ok()
    }

    /// Nothing waits long for this, since the step can do without it.
    async fn about_soon(&self, saved: &SavedWork) -> Option<AboutRepo> {
        let about = timeout(LOOK, self.github.about_repo(&saved.work.repo)).await;
        about.ok()?.ok()
    }

    /// The headings that the agent can write something for. Without them, the template
    /// stays empty.
    pub(super) async fn headings(&self, saved: &SavedWork) -> TemplateHeadings {
        let Ok(means) = self.sources.pr(saved).await else {
            return TemplateHeadings::default();
        };
        let about = self.about_soon(saved).await;
        match self.template(saved, &means, about.as_ref()).await {
            Ok(RepoTemplate::Text(text)) => TemplateHeadings {
                all: headings(&text),
                for_summary: summary_heading(&text),
            },
            _ => TemplateHeadings::default(),
        }
    }

    /// A step on GitHub can't be stopped while it is prepared, and it is tried again later.
    async fn kind_soon(&self, saved: &SavedWork) -> Result<String, Failure> {
        let kind = timeout(LOOK, self.sources.kind(saved)).await;
        kind.unwrap_or_else(|_| {
            Err(Failure {
                why: no_kind(&saved.work.story),
                again: true,
            })
        })
    }

    /// The template of the repo, or else the one of its owner for all repos.
    async fn template(
        &self,
        saved: &SavedWork,
        means: &PrMeans,
        about: Option<&AboutRepo>,
    ) -> Result<RepoTemplate, Failure> {
        let place = saved.work.place();
        let wanted = means.template.as_deref();
        let own = self.folders.template(&place, wanted).await?;
        Ok(match (own, about) {
            (RepoTemplate::None, Some(about)) => of_owner(about),
            (own, _) => own,
        })
    }

    pub(super) async fn commit_message(&self, saved: &SavedWork) -> Result<String, Failure> {
        let about = self.about_soon(saved).await;
        let facts = self.facts_for(saved, about).await?;
        facts.last_look(facts.name(&self.sources.kind(saved).await?))
    }

    /// The pull request to open, always as a draft.
    pub(super) async fn opened(
        &self,
        saved: &SavedWork,
        record: &StepRecord,
    ) -> Result<LoopDeed, Failure> {
        let about = self.about(saved).await?;
        let kind = self.kind_soon(saved).await?;
        let base = about.base.clone();
        let mut facts = self.facts_for(saved, Some(about)).await?;
        if let Some(head) = &record.before.head {
            facts.trial = self.trial_for_text(saved, head).await;
        }
        let template = self
            .template(saved, &facts.means, facts.about.as_ref())
            .await?;
        let body = facts.harmless(|saying| {
            let Filled { text, state, .. } = facts.filled(&template, saying);
            let beside = TextBeside::First(&state);
            let part = facts.part(record, beside, (&text, &template), saying)?;
            let body = add_part(&text, &part);
            body.map_err(|why| last(why.to_string().trim_end_matches('.')))
        })?;
        Ok(LoopDeed::Open {
            repo: saved.work.repo.clone(),
            branch: saved.work.branch.clone(),
            base,
            title: facts.last_look(facts.name(&kind))?,
            body: facts.last_look(body)?,
        })
    }

    /// Our part of the description, and what belongs around it. Whoever sends it knows which part
    /// it replaces. `now` is the description as people read it, if somebody has just read it.
    pub(super) async fn described(
        &self,
        saved: &SavedWork,
        record: &StepRecord,
        now: Option<&str>,
    ) -> Result<Written, Failure> {
        let pr = saved.work.pr.clone();
        let pr = pr.ok_or_else(|| unknown("pull request"))?;
        let about = self.about(saved).await?;
        let mut facts = self.facts_for(saved, Some(about)).await?;
        if let Some(head) = &record.before.head {
            facts.review = self.review_for(&facts, head).await?;
            facts.trial = self.trial_for_text(saved, head).await;
        }
        let criteria = match &facts.review {
            Some(review) => review.criteria.as_deref().map(CriterionId::of_all),
            // It names none, so other ones change nothing about it.
            None => self.criteria_of(saved).await,
        };
        let template = self.template(saved, &facts.means, facts.about.as_ref());
        // Without it, the words around our part stay as they are.
        let template = template.await.unwrap_or(RepoTemplate::Unread);
        let now = match now {
            Some(now) => now.to_owned(),
            // As late as possible, since people can change it meanwhile.
            None => {
                let texts = self.github.pr_texts(&pr).await;
                texts.map_err(|error| github_failed(&error))?.body
            }
        };
        let text = facts.outside(&template, &Saying::of(&facts.proof));
        let outside = text.map_or(Outside::Same, |text| {
            Kept::of(&facts.proof).outside(&now, text)
        });
        let beside = if matches!(outside, Outside::Old) {
            TextBeside::Old
        } else {
            TextBeside::Known
        };
        // The old summary in our part goes, so it doesn't count.
        let around_now = replace_part(&now, "").unwrap_or_default();
        let part_below = |text: &str| {
            let part =
                facts.harmless(|saying| facts.part(record, beside, (text, &template), saying))?;
            facts.last_look(part)
        };
        let (part, around) = match outside {
            Outside::New(around) => {
                let part = part_below(&around.text)?;
                if facts.may_stand_beside(&around.text, &template, &part) {
                    (part, Some(around))
                } else {
                    (part_below(&around_now)?, None)
                }
            }
            Outside::Same | Outside::Old => (part_below(&around_now)?, None),
        };
        let deed = LoopDeed::Describe {
            pr,
            around,
            part,
            was: PartHash(None),
        };
        Ok(Written { deed, criteria })
    }

    /// What people read once the text of this step has arrived. A review looks at this one,
    /// or it would find fault with words that are about to go.
    pub(super) async fn read_soon(
        &self,
        saved: &SavedWork,
        record: &StepRecord,
        now: PrTexts,
    ) -> PrTexts {
        let Ok(proof) = self.book.notes(NoteKind::Proof, saved.work.id).await else {
            return now;
        };
        let kept = Kept::of(&proof);
        if !kept.is_ours(&now.body) {
            return now;
        }
        let Ok(Written {
            deed: LoopDeed::Describe { part, around, .. },
            ..
        }) = self.described(saved, record, Some(&now.body)).await
        else {
            return now;
        };
        let body = describe_anew(&now.body, &part, around.as_ref());
        let body = body.unwrap_or_else(|_| now.body.clone());
        PrTexts { body, ..now }
    }

    /// Whether these words of the agent would change anything outside of our part. `None` if
    /// nobody can tell.
    pub(super) async fn changes_outside(&self, saved: &SavedWork, saying: &Saying) -> Option<bool> {
        let now = self.github.pr_texts(saved.work.pr.as_ref()?).await.ok()?;
        let about = self.about_soon(saved).await?;
        let facts = self.facts_for(saved, Some(about)).await.ok()?;
        let template = self.template(saved, &facts.means, facts.about.as_ref());
        let template = template.await.ok()?;
        let Some(text) = facts.outside(&template, saying) else {
            return Some(false);
        };
        let part = own_part(&now.body).ok()?;
        let outside = Kept::of(&facts.proof).outside(&now.body, text);
        Some(match outside {
            Outside::New(around) => facts.may_stand_beside(&around.text, &template, part),
            Outside::Same | Outside::Old => false,
        })
    }

    /// Another title for the pull request, after a check has refused ours. `None` if we don't
    /// know ours, or if there is no other one to try.
    pub(super) async fn retitled(&self, saved: &SavedWork) -> Result<Option<Retitled>, NoTitle> {
        let about = self.about(saved).await;
        let about = about.map_err(without(Why::Unreachable))?;
        let facts = self.facts_for(saved, Some(about)).await;
        let facts = facts.map_err(without(Why::OwnData))?;
        // Whoever sets a pattern wants exactly that.
        let was = Kept::of(&facts.proof).title();
        let Some(was) = was.filter(|_| facts.means.pattern.is_none()) else {
            return Ok(None);
        };
        let key = facts.key().filter(|_| facts.tells_story());
        let kind = self.kind_soon(saved).await;
        let kind = kind.map_err(without(Why::Jira))?;
        let title = if facts.means.hides_key {
            stricter_without_keys(&was, &saved.work.story.0, &kind)
        } else {
            stricter(&was, key, &kind)
        };
        // The repo can have been a private one when the first title was written.
        let is_fine = |title: &String| {
            facts.with_private(|private| {
                !private.is_title_of_story(title) && !private.tells_login(title)
            })
        };
        let title = title.filter(is_fine);
        Ok(title.map(|title| Retitled { title, was }))
    }

    pub(super) async fn retitle(&self, saved: &SavedWork) -> Result<LoopDeed, Failure> {
        let pr = saved
            .work
            .pr
            .clone()
            .ok_or_else(|| unknown("pull request"))?;
        let new = self.retitled(saved).await.map_err(|none| none.failure)?;
        let Retitled { title, was } = new.ok_or_else(|| last(NO_TITLE))?;
        Ok(LoopDeed::Retitle { pr, title, was })
    }

    /// See [`Script::for_others`](super::outside::Script::for_others).
    pub(super) async fn reasons(
        &self,
        saved: &SavedWork,
        reasons: &[String],
    ) -> Vec<Option<String>> {
        let none = vec![None; reasons.len()];
        let about = self.about_soon(saved).await;
        let Ok(facts) = self.facts_for(saved, about).await else {
            return none;
        };
        // Then nobody can tell what is from the story.
        if !facts.tells_story() && saved.beside.told.is_none() {
            return none;
        }
        let (private, reasons) = (facts.private(), reasons.to_vec());
        let turn = self.reasons.take().await;
        let is_over = CancellationToken::new();
        // If nobody waits for them any more, the rest isn't written.
        let _over = is_over.clone().drop_guard();
        let write = move || {
            let _turn = turn;
            private.with(|private| {
                let texts = reasons.iter().map(|text| {
                    let is_wanted = !is_over.is_cancelled();
                    is_wanted.then(|| reason(text, private)).flatten()
                });
                texts.collect()
            })
        };
        // A long story takes a while, and this thread also answers the windows.
        spawn_blocking(write).await.unwrap_or(none)
    }

    async fn about(&self, saved: &SavedWork) -> Result<AboutRepo, Failure> {
        let about = self.github.about_repo(&saved.work.repo).await;
        about.map_err(|error| github_failed(&error))
    }
}

/// Each line with its end, but without blank space, since GitHub and people can change that.
fn lines_alone(text: &str) -> String {
    let lines = text.lines().map(|line| line.split_whitespace().collect());
    let lines = lines.filter(|line: &String| !line.is_empty());
    lines.fold("\n".into(), |all, line| all + &line + "\n")
}

/// Another try would bring the same.
fn last(why: &str) -> Failure {
    Failure {
        why: why.into(),
        again: false,
    }
}

fn of_owner(about: &AboutRepo) -> RepoTemplate {
    let names: Vec<&str> = about.templates.iter().map(|one| &*one.name).collect();
    match choose_template(&names) {
        TemplateAt::None => RepoTemplate::None,
        TemplateAt::Several => RepoTemplate::Several,
        TemplateAt::Lost => RepoTemplate::Unread,
        TemplateAt::Path(chosen) => {
            let mut all = about.templates.iter();
            let text = all.find(|one| one.name == chosen);
            let text = text.and_then(|one| one.text.clone());
            text.map_or(RepoTemplate::Unread, RepoTemplate::Text)
        }
    }
}

impl Facts<'_> {
    fn tells_story(&self) -> bool {
        let is_public = self.about.as_ref().and_then(|about| about.is_public);
        is_public == Some(false) || self.means.public_story
    }

    /// `None` if nobody may read it.
    fn key(&self) -> Option<&str> {
        (!self.means.hides_key).then_some(&*self.saved.work.story.0)
    }

    fn site(&self) -> Option<&str> {
        let account = self.saved.beside.account.as_ref();
        account.map(|account| account.site.as_str())
    }

    /// The title that the story had for the agent.
    fn story_title(&self) -> &str {
        let told = self.saved.beside.told.as_ref();
        told.map_or("", |told| &told.title)
    }

    /// Without those that cruisectl knows, and those of its agents.
    fn without_logins(&self, text: &str) -> String {
        without_known(text, &self.words.hidden, &self.logins)
    }

    /// For each text right before it goes out. All words in it were looked at before, but only
    /// now do they stand together. What is on GitHub can't be taken back.
    fn last_look(&self, text: String) -> Result<String, Failure> {
        if self.with_private(|private| private.tells_login(&text)) {
            return Err(last(IN_TEXT));
        }
        Ok(text)
    }

    /// What the texts must not tell.
    fn private(&self) -> KeptPrivate {
        let told = self.saved.beside.told.as_ref();
        let titles = told.iter();
        let titles = titles.flat_map(|told| told.other_titles.iter().chain([&told.title]));
        // The agent knows them with marks, and it can repeat them like that.
        let hiding = Hiding::new(&self.words.hidden.for_agents());
        let titles = titles.flat_map(|title| [title.clone(), hiding.safe(title)]);
        KeptPrivate {
            places: self.places.clone(),
            titles: titles.collect(),
            texts: told.map_or_else(Vec::new, |told| told.texts.clone()),
            site: self.site().map(str::to_owned),
            tells_story: self.tells_story(),
            key: match self.key() {
                Some(_) => None,
                None => Some(self.saved.work.story.0.clone()),
            },
            hidden: self.words.hidden.clone(),
            logins: self.logins.clone(),
        }
    }

    fn with_private<T>(&self, write: impl FnOnce(&Private<'_>) -> T) -> T {
        self.private().with(write)
    }

    /// The text with the words of the agents. If they bring something private along, the text
    /// comes without them: what is on GitHub can't be taken back. What a repo has in its own
    /// template is there anyway.
    fn harmless(
        &self,
        write: impl Fn(Option<&Saying>) -> Result<String, Failure>,
    ) -> Result<String, Failure> {
        let with_words = write(Some(&Saying::of(&self.proof)))?;
        let without = write(None)?;
        let is_harmless =
            self.with_private(|private| private.tells_the_same(&with_words, &without));
        Ok(if is_harmless { with_words } else { without })
    }

    /// The same for the pull request and the commits. `kind` is the work type of the story.
    fn name(&self, kind: &str) -> String {
        let said = Saying::of(&self.proof).title;
        let habit = self.about.as_ref().map(|about| about.titles.as_slice());
        let story = TitleStory {
            key: &self.saved.work.story.0,
            title: self.story_title(),
            kind,
        };
        let name = self.with_private(|private| {
            name(&Naming {
                story,
                private,
                said: said.as_deref(),
                pattern: self.means.pattern.as_deref(),
                habit: habit.unwrap_or_default(),
            })
        });
        self.without_logins(&name)
    }

    /// The template with the words of the agent, if anybody may get them.
    fn filled(&self, template: &RepoTemplate, saying: Option<&Saying>) -> Filled {
        let template = match template {
            RepoTemplate::None => Template::None,
            RepoTemplate::Text(text) => Template::Text(text),
            RepoTemplate::Several => Template::Several,
            RepoTemplate::Unread => Template::Unread,
        };
        let heading = match template {
            Template::Text(text) => summary_heading(text),
            _ => None,
        };
        let sections = saying.map(|saying| saying.sections_with(heading.as_deref()));
        let sections = sections.unwrap_or_default();
        self.fill(template, &sections)
    }

    fn fill(&self, template: Template<'_>, sections: &[Section]) -> Filled {
        let mut filled = self.with_private(|private| fill(template, sections, private));
        for section in &mut filled.below {
            section.text = self.without_logins(&section.text);
        }
        filled.text = self.without_logins(&filled.text);
        filled
    }

    /// Whether the summary stands in this text around our part, with all that is taken out of
    /// it there. In a long template it can be cut earlier than elsewhere.
    fn has_summary(&self, around: &str, template: &RepoTemplate, saying: &Saying) -> bool {
        const ALONE: &str = "Summary";
        let Some(summary) = &saying.summary else {
            return false;
        };
        let alone = Section {
            heading: ALONE.into(),
            text: summary.clone(),
        };
        let alone = self.fill(Template::Text(&format!("# {ALONE}\n")), &[alone]);
        let heading = match template {
            RepoTemplate::Text(text) => summary_heading(text),
            _ => None,
        };
        let in_place = self.filled(template, Some(saying)).below.into_iter();
        let in_place = in_place.filter(|section| Some(&section.heading) == heading.as_ref());
        let around = lines_alone(around);
        let mut words = in_place.chain(alone.below);
        words.any(|section| around.contains(&lines_alone(&section.text)))
    }

    /// What belongs around our part with these words of the agent. `None` if it has none for the
    /// template, or if nobody could read that: then the words that are there stay.
    fn outside(&self, template: &RepoTemplate, saying: &Saying) -> Option<String> {
        let filled = self.filled(template, Some(saying));
        let is_known = match filled.state {
            Filling::Filled { .. } => true,
            // The agent has taken all of its words away.
            Filling::Empty { .. } => saying.has_sections(),
            Filling::NoTemplate | Filling::Several | Filling::Unread | Filling::TooLong => false,
        };
        is_known.then_some(filled.text)
    }

    /// Whether anybody may read this text of the agent around our part. In the end, the two
    /// stand together.
    fn may_stand_beside(&self, text: &str, template: &RepoTemplate, part: &str) -> bool {
        let [with_words, without] =
            [text, &self.filled(template, None).text].map(|text| format!("{text}\n\n{part}"));
        self.with_private(|private| {
            private.tells_the_same(&with_words, &without) && !private.tells_login(&with_words)
        })
    }

    /// Our own part below or between this text, which was made of this template. `saying` is
    /// missing if nobody may get the words of the agents.
    fn part(
        &self,
        record: &StepRecord,
        beside: TextBeside<'_>,
        (around, template): (&str, &RepoTemplate),
        saying: Option<&Saying>,
    ) -> Result<String, Failure> {
        let said = match saying {
            None => AgentWords::Withheld,
            Some(saying) if self.has_summary(around, template, saying) => AgentWords::Around,
            Some(saying) => match saying.summary.as_deref() {
                Some(summary) => AgentWords::Here(summary),
                None => AgentWords::Nothing,
            },
        };
        let work = &self.saved.work;
        let head = record.before.head.as_ref();
        let head = head.ok_or_else(|| unknown("commit"))?;
        let files = work.files.committed.as_ref();
        let summary = self.with_private(|private| {
            let review = self.review.as_ref();
            let told = |text: &str| private.taken_out(text);
            let shown = if self.tells_story() {
                Shown::Words
            } else {
                Shown::Places
            };
            let proven = review.and_then(|review| {
                let criteria = Criteria {
                    // Without the words of the agents, only what was found is left.
                    shown: saying.map_or(Shown::Places, |_| shown),
                    now: review.criteria.as_deref(),
                };
                proven(&review.proofs, criteria, private)
            });
            let review = review.map(|review| reviewed(&review.answer, shown, &told));
            let state = match &review {
                Some(review) => review.review(),
                None if work.reviewed.as_ref() == Some(head) => SecondReview::Unknown,
                None => SecondReview::NotYet,
            };
            let words = review.as_ref().map(|review| review.text.as_str());
            let facts = SummaryFacts {
                commit: head,
                tests: test_run::state(&self.proof, files),
                review: state,
                proven: proven.as_ref(),
                trial: self.trial,
                // In public, it has no words of anybody.
                reviewed: words.filter(|_| saying.is_some() || !self.tells_story()),
                lacks_copilot: work.copilot.is_missing(head),
                is_clean: work.described.as_ref() == Some(head),
                said,
            };
            summary(&facts, private)
        });
        let seen = self.saved.beside.weakened.as_ref();
        let seen: Option<Vec<SeenChange>> =
            seen.map(|seen| seen.iter().map(|one| self.agreed(one)).collect());
        let key = self.key();
        let address = self.site().filter(|_| self.tells_story()).zip(key);
        let address = address.map(|(site, key)| format!("https://{site}/browse/{key}"));
        let user = self.about.as_ref().map(|about| about.me.name.as_str());
        let part = our_part(&PartFacts {
            key,
            address: address.as_deref(),
            agent: self.saved.beside.agent.as_deref().unwrap_or_default(),
            model: self.means.model.as_deref(),
            user: user.unwrap_or_default(),
            beside,
            summary: &summary,
            accepted: accepted(seen.as_deref()).as_deref(),
            left_out: &work.left_out,
        });
        Ok(self.without_logins(&part))
    }

    /// With a reason of the user that others may read.
    fn agreed(&self, seen: &SeenChange) -> SeenChange {
        let mut seen = seen.clone();
        if let Some(agreed) = &mut seen.agreed {
            agreed.reason = self.with_private(|private| {
                let reason = safe_words(&private.taken_out(&agreed.reason));
                match private.count_in(&reason) {
                    0 => reason,
                    _ => NO_REASON.into(),
                }
            });
        }
        seen
    }
}
