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
    Criteria, Filled, Filling, Naming, PartFacts, Places, Private, SecondReview, Shown, StoryNames,
    SummaryFacts, Template, TemplateAt, TextBeside, TitleStory, UntoldKey, accepted, add_part,
    choose_template, code_without_secrets, describe_anew, fill, headings, name, our_part, own_part,
    proven, reason, reviewed, safe_words, stricter, stricter_without_keys, summary,
};
use crate::domain::proof::{CriterionId, Proof, Proposal};
use crate::domain::review::ReviewAnswer;
use crate::domain::weakened::SeenChange;
use crate::domain::work::{StepRecord, Telling, Why, other_home};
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

const NO_PR: &str = "nobody knows which pull request it is about";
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

/// All that the texts of one step need.
struct Facts<'a> {
    words: &'a Words,
    saved: &'a SavedWork,
    /// `None` if GitHub didn't tell.
    about: Option<AboutRepo>,
    means: PrMeans,
    telling: Telling,
    places: Places,
    /// Those that the agents of this work had.
    logins: LoginValues,
    proof: Loaded<Note>,
    review: Option<Review>,
}

/// All that a text must not tell, also for another thread.
struct KeptPrivate {
    places: Places,
    titles: Vec<String>,
    texts: Vec<String>,
    site: Option<String>,
    telling: Telling,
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
            is_open: self.telling == Telling::Issue,
            titles: &self.titles,
            texts: &self.texts,
            site: self.site.as_deref(),
        };
        write(&Private {
            places: &self.places,
            story: (self.telling != Telling::All).then_some(story),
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
    /// `can_wait` if a later try may know more about the repo of the issue. Otherwise the texts
    /// tell nothing that isn't surely public.
    async fn facts_for<'a>(
        &'a self,
        saved: &'a SavedWork,
        about: Option<AboutRepo>,
        can_wait: bool,
    ) -> Result<Facts<'a>, Failure> {
        let proof = self.book.notes(NoteKind::Proof, saved.work.id).await;
        let means = self.sources.pr(saved).await?;
        let telling = if can_wait {
            self.telling(saved, &means, about.as_ref()).await?
        } else {
            self.telling_soon(saved, &means, about.as_ref()).await
        };
        Ok(Facts {
            words: self,
            saved,
            about,
            means,
            telling,
            places: self.folders.places(&saved.work.place()).await?,
            logins: self.folders.logins_of(&saved.work.place()).await?,
            proof: proof.map_err(|error| unread(&error))?,
            review: None,
        })
    }

    async fn telling(
        &self,
        saved: &SavedWork,
        means: &PrMeans,
        about: Option<&AboutRepo>,
    ) -> Result<Telling, Failure> {
        let (story, repo) = (&saved.work.story, &saved.work.repo);
        let is_private = about.and_then(|about| about.is_public) == Some(false);
        let may_tell = is_private || means.public_story;
        let is_home_public = match other_home(story, repo).filter(|_| !may_tell) {
            Some(home) => match self.github.about_repo(home).await {
                Ok(about) => about.is_public == Some(true),
                Err(error) => match github_failed(&error) {
                    failure if failure.again => return Err(failure),
                    _ => false,
                },
            },
            None => false,
        };
        Ok(Telling::of(story, repo, may_tell, is_home_public))
    }

    /// Nothing waits long for this. If GitHub is silent, the work tells less.
    async fn telling_soon(
        &self,
        saved: &SavedWork,
        means: &PrMeans,
        about: Option<&AboutRepo>,
    ) -> Telling {
        let telling = timeout(LOOK, self.telling(saved, means, about)).await;
        telling.ok().and_then(Result::ok).unwrap_or_else(|| {
            Telling::of(
                &saved.work.story,
                &saved.work.repo,
                means.public_story,
                false,
            )
        })
    }

    /// Whether the key of the story must not get into the repo because of where its issue is.
    pub(super) async fn hides_home(&self, saved: &SavedWork) -> bool {
        if other_home(&saved.work.story, &saved.work.repo).is_none() {
            return false;
        }
        let Ok(means) = self.sources.pr(saved).await else {
            return true;
        };
        let about = self.about_soon(saved).await;
        let telling = self.telling_soon(saved, &means, about.as_ref()).await;
        !telling.has_key()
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
    pub(super) async fn headings(&self, saved: &SavedWork) -> Vec<String> {
        let Ok(means) = self.sources.pr(saved).await else {
            return Vec::new();
        };
        let about = self.about_soon(saved).await;
        match self.template(saved, &means, about.as_ref()).await {
            Ok(RepoTemplate::Text(text)) => headings(&text),
            _ => Vec::new(),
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
        let facts = self.facts_for(saved, about, false).await?;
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
        let facts = self.facts_for(saved, Some(about), true).await?;
        let template = self
            .template(saved, &facts.means, facts.about.as_ref())
            .await?;
        let body = facts.harmless(|saying| {
            let Filled { text, state } = facts.filled(&template, saying);
            let part = facts.part(record, TextBeside::First(&state), saying)?;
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
        let pr = pr.ok_or_else(|| last(NO_PR))?;
        let about = self.about(saved).await?;
        let mut facts = self.facts_for(saved, Some(about), true).await?;
        if let Some(head) = &record.before.head {
            facts.review = self.review_for(&facts, head).await?;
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
        let part = facts.harmless(|saying| facts.part(record, beside, saying))?;
        let part = facts.last_look(part)?;
        let around = match outside {
            Outside::New(around) if facts.may_stand_beside(&around.text, &template, &part) => {
                Some(around)
            }
            _ => None,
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
        let facts = self.facts_for(saved, Some(about), false).await.ok()?;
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
        let facts = self.facts_for(saved, Some(about), true).await;
        let facts = facts.map_err(without(Why::OwnData))?;
        // Whoever sets a pattern wants exactly that.
        let was = Kept::of(&facts.proof).title();
        let Some(was) = was.filter(|_| facts.means.pattern.is_none()) else {
            return Ok(None);
        };
        let key = facts.named().filter(|_| facts.telling.has_title());
        let kind = self.kind_soon(saved).await;
        let kind = kind.map_err(without(Why::Jira))?;
        let title = if facts.key().is_none() {
            stricter_without_keys(&was, &saved.work.story.0, &kind)
        } else {
            stricter(&was, key.as_deref(), &kind)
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
        let pr = saved.work.pr.clone().ok_or_else(|| last(NO_PR))?;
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
        let Ok(facts) = self.facts_for(saved, about, false).await else {
            return none;
        };
        // Then nobody can tell what is from the story.
        if facts.telling != Telling::All && saved.beside.told.is_none() {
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
    /// `None` if nobody may read it.
    fn key(&self) -> Option<&str> {
        let is_hidden = self.means.hides_key || !self.telling.has_key();
        (!is_hidden).then_some(&*self.saved.work.story.0)
    }

    /// The key as people write it in this repo.
    fn named(&self) -> Option<String> {
        let work = &self.saved.work;
        self.key().map(|_| work.story.named_in(&work.repo))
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

    /// What an address of the story has in it.
    fn address(&self) -> Option<String> {
        let site = self.site()?;
        Some(match self.saved.work.story.issue() {
            None => site.into(),
            Some((home, _)) if !self.telling.has_key() => format!("{site}/{home}"),
            Some((home, number)) => format!("{site}/{home}/issues/{number}"),
        })
    }

    /// What the texts must not tell.
    fn private(&self) -> KeptPrivate {
        let told = self.saved.beside.told.as_ref();
        let is_open = self.telling == Telling::Issue;
        let titles = told.iter().filter(|_| !is_open);
        let titles = titles.flat_map(|told| told.other_titles.iter().chain([&told.title]));
        // The agent knows them with marks, and it can repeat them like that.
        let titles = titles.flat_map(|title| [title.clone(), code_without_secrets(title)]);
        let mut texts = match told {
            Some(told) if is_open => told.beside.clone(),
            Some(told) => told.texts.clone(),
            None => Vec::new(),
        };
        if !self.telling.has_key() {
            let home = self.saved.work.story.issue();
            texts.extend(home.map(|(home, _)| home.to_owned()));
        }
        KeptPrivate {
            places: self.places.clone(),
            titles: titles.collect(),
            texts,
            site: self.address().filter(|_| !is_open || self.key().is_none()),
            telling: self.telling,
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
        let named = self.named();
        let story = TitleStory {
            // Where nobody may read it, it is taken out of the words of others.
            key: named.as_deref().unwrap_or(&self.saved.work.story.0),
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
        let sections = saying.map(Saying::sections).unwrap_or_default();
        let filled = self.with_private(|private| fill(template, &sections, private));
        Filled {
            text: self.without_logins(&filled.text),
            ..filled
        }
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

    /// Our own part. `saying` is missing if nobody may get the words of the agents.
    fn part(
        &self,
        record: &StepRecord,
        beside: TextBeside<'_>,
        saying: Option<&Saying>,
    ) -> Result<String, Failure> {
        let work = &self.saved.work;
        let head = record.before.head.as_ref();
        let head = head.ok_or_else(|| last("nobody knows which commit it is about"))?;
        let files = work.files.committed.as_ref();
        let summary = self.with_private(|private| {
            let review = self.review.as_ref();
            let told = |text: &str| private.taken_out(text);
            let shown = if self.telling.has_title() {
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
                // In public, it has no words of anybody.
                reviewed: words.filter(|_| saying.is_some() || !self.telling.has_title()),
                lacks_copilot: work.copilot.is_missing(head),
                is_clean: work.described.as_ref() == Some(head),
                said: saying.and_then(|saying| saying.summary.as_deref()),
                is_withheld: saying.is_none(),
            };
            summary(&facts, private)
        });
        let seen = self.saved.beside.weakened.as_ref();
        let seen: Option<Vec<SeenChange>> =
            seen.map(|seen| seen.iter().map(|one| self.agreed(one)).collect());
        let key = self.named();
        let is_issue = work.story.issue().is_some();
        let has_address = self.telling.has_title() && !is_issue;
        let address = self.site().filter(|_| has_address).zip(key.as_deref());
        let address = address.map(|(site, key)| format!("https://{site}/browse/{key}"));
        let user = self.about.as_ref().map(|about| about.me.name.as_str());
        let part = our_part(&PartFacts {
            key: key.as_deref(),
            address: address.as_deref(),
            is_issue,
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
