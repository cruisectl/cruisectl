//! What the user was told when they handed over a story: whether its code stays here.
//!
//! That stays true, whatever the settings say later, for as long as cruisectl knows the work.
//! For comments of reviews, it stays true as long as cruisectl has them.

use std::collections::{BTreeMap, BTreeSet};

use super::{Account, Engine};
use crate::domain::{PrId, StoryKey};
use crate::engine::report::MOST_KEYS;
use crate::store::{LostWork, PromisedStory, SavedWork, Store, StoreError};

/// Where code goes that an AI should get.
struct Place<'a> {
    /// All keys that it names, whether they are stories or not.
    keys: &'a [StoryKey],
    has_work: &'a (dyn Fn(&SavedWork) -> bool + Sync),
    has_lost: &'a (dyn Fn(&LostWork) -> bool + Sync),
    /// Whose comments go along, and who has read them.
    comments: Option<&'a CommentPlaces>,
}

/// Where the comments come from that an AI should get.
pub(super) struct CommentPlaces {
    pub whose: String,
    pub repo: String,
    /// Their numbers.
    pub prs: BTreeSet<u32>,
    /// All that these pull requests have named so far, also by the keys that it has now.
    pub keys: Vec<StoryKey>,
    /// What else the texts name that the AI would get.
    pub in_texts: Vec<StoryKey>,
}

fn kept_promise(story: &StoryKey) -> String {
    format!(
        "When you handed over {story}, cruisectl said that its code goes to no AI service, so \
         nothing was sent."
    )
}

fn lost_promise(story: &StoryKey) -> String {
    format!(
        "What you agreed to when you handed over {story} can't be read any more, so its code goes \
         to no AI service."
    )
}

fn unknown_key(story: &StoryKey) -> String {
    format!(
        "{story} was handed over, and its code may go to no AI service. Nobody could look up now \
         whether this is about it, so nothing was sent. Try again."
    )
}

fn unreadable(error: &StoreError) -> String {
    format!(
        "The stories that you handed over couldn't be read, so nothing was sent to an AI: {error}"
    )
}

/// GitHub doesn't tell repos apart by capital letters, and a text can write them in any way.
fn has_key(keys: &[StoryKey], story: &StoryKey) -> bool {
    let mut keys = keys.iter();
    keys.any(|key| key.0.eq_ignore_ascii_case(&story.0))
}

/// Another site can have a story with the same key.
fn is_on_site_of(saved: &SavedWork, account: &Account) -> bool {
    let whose = saved.beside.account.as_ref();
    let ours = account.as_ref();
    whose.is_none_or(|whose| ours.is_some_and(|ours| ours.has_same_site(whose)))
}

impl CommentPlaces {
    pub fn projects(&self) -> impl Iterator<Item = String> {
        let keys = self.keys.iter();
        keys.filter_map(StoryKey::project).map(String::from)
    }

    pub fn all_keys(&self) -> Vec<StoryKey> {
        [&*self.keys, &*self.in_texts].concat()
    }
}

impl Engine {
    /// Why nothing of these pull requests goes to an AI service, if the user was told so about
    /// their story, or another one that they name.
    pub(super) async fn promise_about_prs(
        &self,
        account: &Account,
        prs: &[&PrId],
        keys: &[StoryKey],
    ) -> Result<Option<String>, String> {
        let branches: Vec<(String, String)> = {
            let state = self.lock();
            let known = state.github.data.prs.iter();
            let known = known.filter(|known| prs.contains(&&known.id));
            known
                .map(|pr| (pr.id.repo.clone(), pr.branch.clone()))
                .collect()
        };
        let is_its_branch = |repo: &str, of: &str| {
            let mut branches = branches.iter();
            branches.any(|(known, branch)| repo.eq_ignore_ascii_case(known) && branch == of)
        };
        let place = Place {
            keys,
            has_work: &|SavedWork { work, .. }| {
                work.pr.as_ref().is_some_and(|pr| prs.contains(&pr))
                    || is_its_branch(&work.repo, &work.branch)
            },
            has_lost: &|lost| is_its_branch(&lost.repo, &lost.branch),
            comments: None,
        };
        self.promise(account, &place).await
    }

    /// The same for what was said about the code of a whole repo, in these pull requests.
    pub(super) async fn promise_about_repo(
        &self,
        account: &Account,
        comments: &CommentPlaces,
    ) -> Result<Option<String>, String> {
        let is_it = |of: &str| of.eq_ignore_ascii_case(&comments.repo);
        let place = Place {
            keys: &comments.all_keys(),
            has_work: &|SavedWork { work, .. }| {
                is_it(&work.repo) || work.pr.as_ref().is_some_and(|pr| is_it(&pr.repo))
            },
            has_lost: &|lost| is_it(&lost.repo),
            comments: Some(comments),
        };
        self.promise(account, &place).await
    }

    async fn promise(
        &self,
        account: &Account,
        place: &Place<'_>,
    ) -> Result<Option<String>, String> {
        let of_comments = place.comments.map(|of| (of.whose.clone(), of.repo.clone()));
        let read = move |store: &mut Store| {
            let kept = match &of_comments {
                Some((whose, repo)) => store.commented_prs(whose, repo)?.items,
                None => Vec::new(),
            };
            Ok((store.works()?.items, store.lost_works()?, kept))
        };
        let (works, lost, kept) = self
            .book()
            .call(read)
            .await
            .map_err(|error| unreadable(&error))?;
        let is_lost = |lost: &&LostWork| has_key(place.keys, &lost.story) || (place.has_lost)(lost);
        if let Some(lost) = lost.iter().find(is_lost) {
            return Ok(Some(lost_promise(&lost.story)));
        }
        let is_about_it = |saved: &&SavedWork| {
            (place.has_work)(saved)
                || is_on_site_of(saved, account) && has_key(place.keys, &saved.work.story)
        };
        let mut promised = works.iter().filter(|saved| saved.beside.only_here);
        let of_work = promised.find(is_about_it).map(|saved| &saved.work.story);
        let go_along = |pr: &PrId| place.comments.is_some_and(|of| of.prs.contains(&pr.number));
        let mut kept = kept.iter().filter(|known| go_along(&known.pr));
        let story = of_work.or_else(|| kept.find_map(|known| known.stays_here.first()));
        Ok(story.map(kept_promise))
    }

    /// The same for stories that have another key now. The work keeps the one from the day when
    /// it was handed over, so Jira is asked what has become of it. A task of our own is no story
    /// there and never gets another key.
    pub(super) async fn promise_by_old_key(
        &self,
        account: &Account,
        keys: &[StoryKey],
    ) -> Result<Option<String>, String> {
        let read = |store: &mut Store| Ok((store.works()?.items, store.lost_works()?));
        let read = self.book().call(read).await;
        let (works, lost) = read.map_err(|error| unreadable(&error))?;
        let promised = works.into_iter();
        let promised = promised.filter(|saved| saved.beside.only_here);
        let promised = promised.filter(|saved| is_on_site_of(saved, account));
        let stories = promised.map(|saved| saved.work.story);
        let stories: BTreeSet<StoryKey> = stories
            .chain(lost.iter().map(|lost| lost.story.clone()))
            .filter(|key| key.own_task().is_none())
            .collect();
        Ok(match self.one_with_new_key(stories, keys).await {
            Ok(Some(old)) if lost.iter().any(|lost| lost.story == old) => Some(lost_promise(&old)),
            Ok(old) => old.as_ref().map(kept_promise),
            Err(story) => Some(unknown_key(&story)),
        })
    }

    /// The same for stories whose works cruisectl has forgotten. For the comments of pull
    /// requests that name such a story, what it said still counts, by whichever key they do.
    /// `keys_now` has what Jira has said so far, and gets the rest.
    pub(super) async fn promise_of_forgotten(
        &self,
        account: &Account,
        named: &[StoryKey],
        keys_now: &mut BTreeMap<StoryKey, StoryKey>,
    ) -> Result<Option<String>, String> {
        let read = self.book().call(|store| store.promised_stories()).await;
        let forgotten: Vec<PromisedStory> = read.map_err(|error| unreadable(&error))?;
        let forgotten = forgotten.into_iter();
        let forgotten = forgotten.filter(|known| known.is_on_site_of(account.as_ref()));
        let stories: BTreeSet<StoryKey> = forgotten.map(|known| known.story).collect();
        if let Some(story) = stories.iter().find(|story| has_key(named, story)) {
            return Ok(Some(kept_promise(story)));
        }
        if let Err(story) = self.learn_keys(&stories, keys_now).await {
            return Ok(Some(unknown_key(&story)));
        }
        let moved = |story: &&StoryKey| keys_now.get(story).is_some_and(|now| has_key(named, now));
        Ok(stories.iter().find(moved).map(kept_promise))
    }

    /// The first of these stories that has one of these keys by now, or the first whose key
    /// nobody knows.
    async fn one_with_new_key(
        &self,
        stories: BTreeSet<StoryKey>,
        keys: &[StoryKey],
    ) -> Result<Option<StoryKey>, StoryKey> {
        let stories: Vec<StoryKey> = stories.into_iter().collect();
        for some in stories.chunks(MOST_KEYS) {
            let (jira, login, _) = self.jira_of_now();
            let old = some.iter().cloned().collect();
            let (now, mut unknown) = self.keys_of_now(&jira, login, old).await;
            let mut now = now.into_iter();
            if let Some((old, _)) = now.find(|(_, now)| has_key(keys, now)) {
                return Ok(Some(old));
            }
            if let Some(story) = unknown.pop_first() {
                return Err(story);
            }
        }
        Ok(None)
    }
}
