//! What somebody looks at, for as long as they do.

use super::Engine;
use super::review_story::in_time;
use super::sync::{Feed, fetch};
use super::trouble::Source;
use crate::domain::{Content, NewPr, Subject};
use crate::ports::{LOOK_LIMIT, PortError};

pub(super) const LOGIN_CHANGED: &str = "The login changed meanwhile.";

impl Engine {
    /// Works and what agents noticed are here, and what a proof needs is in their folder and in
    /// the logs of GitHub.
    /// Jira knows where a story goes, and a report needs all of them. For the rest it asks
    /// GitHub, but not as long as for a sync: somebody waits for it. Nothing of it is kept
    /// but a plan for a merge, whose question needs it, and that nobody may ask now: an open
    /// view asks again and again. The error is for the user.
    pub async fn look_at(&self, at: Subject) -> Result<Box<Content>, String> {
        // The demo makes up what is on this computer too, beside its GitHub.
        if is_here(&at) && self.has_made_up_repos() {
            return self.look_on_github(at).await;
        }
        match &at {
            Subject::Work(work) => {
                let page = self.work_page(*work).await?;
                return Ok(Box::new(Content::Work(Box::new(page))));
            }
            Subject::Proofs(work) => {
                let page = self.work_proofs(*work).await?;
                return Ok(Box::new(Content::Proofs(page)));
            }
            Subject::Proof(work, criterion) => {
                let file = self.proof_file(*work, criterion).await?;
                return Ok(Box::new(Content::Proof(file)));
            }
            Subject::Hints(pr) => {
                let known = self.lock().said_about(pr).map(|saved| saved.told.clone());
                return Ok(Box::new(Content::Hints(known.map(Box::new))));
            }
            Subject::Replies(pr) => {
                let known = self.lock().said_about(pr).map(|saved| saved.told.clone());
                return Ok(Box::new(Content::Replies(known.map(Box::new))));
            }
            Subject::Split(pr) => {
                let known = self.lock().said_about(pr).map(|saved| saved.told.clone());
                return Ok(Box::new(Content::Split(known.map(Box::new))));
            }
            Subject::Noticed => {
                let page = self.noticed_page().await?;
                return Ok(Box::new(Content::Noticed(Box::new(page))));
            }
            Subject::Rules(repo) => {
                let page = self.rules_page(repo).await?;
                return Ok(Box::new(Content::Rules(Box::new(page))));
            }
            Subject::Numbers(filter) => {
                let page = self.numbers_page(filter.clone()).await?;
                return Ok(Box::new(Content::Numbers(Box::new(page))));
            }
            Subject::Repo(repo) => {
                let page = self.repo_page(repo).await?;
                return Ok(Box::new(Content::Repo(Box::new(page))));
            }
            Subject::Repos => {
                return Ok(Box::new(Content::Repos(self.names_of_repos().await?)));
            }
            _ => {}
        }
        if let Some(content) = self.look_into_folders(&at).await? {
            return Ok(Box::new(content));
        }
        if let Subject::ToReview { story, repo } = at {
            let to = self.story_to_review(story, repo).await?;
            return Ok(Box::new(Content::ToReview(to)));
        }
        if let Subject::ToTeam(pr) = at {
            let team = self.notes_for_team(pr).await?;
            return Ok(Box::new(Content::ToTeam(Box::new(team))));
        }
        if let Subject::Report(of) = at {
            let report = self.report_of(of).await?;
            return Ok(Box::new(Content::Report(Box::new(report))));
        }
        if let Subject::Slides(of) = at {
            let material = self.demo_material(of).await?;
            return Ok(Box::new(Content::Slides(Box::new(material))));
        }
        self.look_on_github(at).await
    }

    async fn look_on_github(&self, at: Subject) -> Result<Box<Content>, String> {
        let github = self.ports().github.clone();
        let login = *self.github_logins().borrow();
        let asked = at.clone();
        let since = self.lock().github.begins_look();
        let ask = async move { github.look(&asked).await };
        let content = self.ask_github_for_user(login, ask).await?;
        let content = {
            let mut state = self.lock();
            let is_same_login = *self.github_logins().borrow() == login;
            if let (Subject::MergePlan(id), Content::MergePlan(plan)) = (&at, &content)
                && is_same_login
            {
                state.github.keep_plan(id, plan, since);
            }
            state.github.with_answers(&at, content)
        };
        Ok(Box::new(match (&at, content) {
            (Subject::Talk(pr), Content::Talk(talk)) => {
                self.keep_comments(login, pr, &talk);
                Content::Talk(self.with_reasons(pr, talk).await)
            }
            (Subject::NewPr { repo, .. }, Content::NewPr(plan)) => {
                let (github, repo) = (self.ports().github.clone(), repo.clone());
                let hides_key = in_time(move || github.hides_key(&repo)).await;
                Content::NewPr(NewPr {
                    hides_key: hides_key.map_err(|why| why.to_string())?,
                    ..plan
                })
            }
            (_, content) => content,
        }))
    }

    /// What is in the folders of cruisectl. `None` if it is about something else.
    async fn look_into_folders(&self, at: &Subject) -> Result<Option<Content>, String> {
        let content = match at {
            Subject::PutAside => Content::PutAside(self.put_aside().await?),
            Subject::OnlyAside(id) => Content::OnlyAside(Box::new(self.only_aside(id).await?)),
            Subject::HalfMerge(at) => {
                Content::HalfMerge(self.merge_folder(at).await?.map(Box::new))
            }
            Subject::FolderChanges(of) => {
                Content::FolderChanges(self.folder_changes(*of).await?.map(Box::new))
            }
            _ => return Ok(None),
        };
        Ok(Some(content))
    }

    /// Asks something that somebody waits for, with this login. The error is for the user.
    pub(super) async fn ask_github_for_user<T: Send + 'static>(
        &self,
        login: u64,
        ask: impl Future<Output = Result<T, PortError>> + Send + 'static,
    ) -> Result<T, String> {
        if let Some(why) = self.sources().turns(Feed::GitHub).closed() {
            return Err(why.to_string());
        }
        let answer = tokio::select! {
            // First, so that nothing of an old login is ever told.
            biased;
            () = self.until_other_github_login(login) => return Err(LOGIN_CHANGED.into()),
            answer = fetch(LOOK_LIMIT, "GitHub", ask) => answer,
        };
        answer.map_err(|why| {
            if why.closes_service() {
                self.close_github(login, &why);
            }
            why.to_string()
        })
    }

    /// From here on nobody asks, and everybody sees why.
    pub(super) fn close_github(&self, login: u64, why: &PortError) {
        let mut state = self.lock();
        if state.stop.is_on || *self.github_logins().borrow() != login {
            return;
        }
        state
            .trouble
            .accept::<()>(Source::GitHub, "GitHub", Err(why.clone()));
        self.sources().turns(Feed::GitHub).close(why.clone());
        self.publish(&mut state);
    }
}

/// Whether only this computer knows it: the works, their folders and the settings.
fn is_here(at: &Subject) -> bool {
    matches!(
        at,
        Subject::Work(_)
            | Subject::Proofs(_)
            | Subject::Proof(..)
            | Subject::PutAside
            | Subject::OnlyAside(_)
            | Subject::HalfMerge(_)
            | Subject::FolderChanges(_)
            | Subject::Repo(_)
            | Subject::Repos
    )
}
