//! What the user was told when they handed over a story: whether its code stays here.
//!
//! That stays true, whatever the settings say later, for as long as cruisectl knows the work.

use super::{Account, Engine};
use crate::domain::{PrId, StoryKey};
use crate::store::{LostWork, SavedWork, Store};

/// Where code goes that an AI should get.
struct Place<'a> {
    /// All keys that it names, whether they are stories or not.
    keys: &'a [StoryKey],
    has_work: &'a (dyn Fn(&SavedWork) -> bool + Sync),
    has_lost: &'a (dyn Fn(&LostWork) -> bool + Sync),
}

impl Engine {
    /// Why the code of this pull request goes to no AI service, if the user was told so about
    /// its story, or another one that it names.
    pub(super) async fn promise_about_pr(
        &self,
        account: &Account,
        pr: &PrId,
        keys: &[StoryKey],
    ) -> Result<Option<String>, String> {
        let branch = {
            let state = self.lock();
            let mut prs = state.github.data.prs.iter();
            prs.find(|known| known.id == *pr)
                .map(|pr| pr.branch.clone())
        };
        let is_its_branch = |repo: &str, of: &str| {
            repo.eq_ignore_ascii_case(&pr.repo) && branch.as_deref() == Some(of)
        };
        let place = Place {
            keys,
            has_work: &|SavedWork { work, .. }| {
                work.pr.as_ref() == Some(pr) || is_its_branch(&work.repo, &work.branch)
            },
            has_lost: &|lost| is_its_branch(&lost.repo, &lost.branch),
        };
        self.promise(account, &place).await
    }

    /// The same for what was said about the code of a whole repo. `keys` are those that its
    /// pull requests name.
    pub(super) async fn promise_about_repo(
        &self,
        account: &Account,
        repo: &str,
        keys: &[StoryKey],
    ) -> Result<Option<String>, String> {
        let is_it = |of: &str| of.eq_ignore_ascii_case(repo);
        let place = Place {
            keys,
            has_work: &|SavedWork { work, .. }| {
                is_it(&work.repo) || work.pr.as_ref().is_some_and(|pr| is_it(&pr.repo))
            },
            has_lost: &|lost| is_it(&lost.repo),
        };
        self.promise(account, &place).await
    }

    async fn promise(
        &self,
        account: &Account,
        place: &Place<'_>,
    ) -> Result<Option<String>, String> {
        let read = |store: &mut Store| Ok((store.works()?.items, store.lost_works()?));
        let (works, lost) = self.book().call(read).await.map_err(|error| {
            format!(
                "The stories that you handed over couldn't be read, so nothing was sent to an \
                 AI: {error}"
            )
        })?;
        let is_lost = |lost: &&LostWork| place.keys.contains(&lost.story) || (place.has_lost)(lost);
        if let Some(lost) = lost.iter().find(is_lost) {
            return Ok(Some(format!(
                "What you agreed to when you handed over {} can't be read any more, so its code \
                 goes to no AI service.",
                lost.story
            )));
        }
        let is_about_it = |saved: &&SavedWork| {
            // Another site can have a story with the same key.
            let is_same_site = saved.beside.account.as_ref().is_none_or(|whose| {
                let ours = account.as_ref();
                ours.is_some_and(|ours| ours.has_same_site(whose))
            });
            (place.has_work)(saved) || is_same_site && place.keys.contains(&saved.work.story)
        };
        let mut promised = works.iter().filter(|saved| saved.beside.only_here);
        Ok(promised.find(is_about_it).map(|saved| {
            format!(
                "When you handed over {}, cruisectl said that its code goes to no AI service, \
                 so nothing was sent.",
                saved.work.story
            )
        }))
    }
}
