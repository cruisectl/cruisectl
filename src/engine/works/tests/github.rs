//! GitHub in the made-up world.

use super::world::*;
use super::*;

#[async_trait]
impl GitHub for World {
    async fn fetch(&self, _: &GitHubAsk) -> Result<GitHubFetched, PortError> {
        panic!("a work reads the lists of all repos");
    }

    async fn pr(&self, id: &PrId) -> Result<Option<Pr>, PortError> {
        self.connected().await?;
        let mut truth = self.truth();
        if let Some(error) = truth.plan.bad_read.take() {
            return Err(error);
        }
        let known = truth.prs.iter().find(|pr| pr.id == *id).cloned();
        let known = known.filter(|_| !truth.plan.hides_prs);
        Ok(known.map(|known| {
            let mut pr = as_pr(&known);
            pr.draft = !truth.plan.is_sent;
            // Of a branch that is gone, GitHub still shows the last commit.
            if let Some(remote) = truth.remote.get(&known.branch) {
                pr.head = remote.sha.clone();
                let checks = truth.plan.checks.clone();
                pr.checks = checks.unwrap_or_else(|| truth.checks(&known.branch));
            }
            if truth.plan.has_other_base {
                pr.base = "release".into();
            }
            let copilot = truth.copilot_review(Some(&known), &pr.head);
            show_copilot(&mut pr, &copilot);
            pr
        }))
    }

    async fn about_repo(&self, _: &str) -> Result<AboutRepo, PortError> {
        self.connected().await?;
        if self.truth().plan.is_silent_about_repo {
            std::future::pending::<()>().await;
        }
        let truth = self.truth();
        let plan = &truth.plan;
        if plan.hides_repo {
            return Err(PortError::Refused("Not found.".into()));
        }
        if let Some(error) = &plan.bad_repo {
            return Err(error.clone());
        }
        let me = plan.people.me.as_deref().unwrap_or(ME);
        Ok(AboutRepo {
            me: Person {
                id: if plan.has_other_login { "other" } else { me }.into(),
                name: "alex".into(),
            },
            is_public: Some(plan.is_public),
            base: "main".into(),
            titles: plan.titles.clone(),
            templates: plan.owner_templates.clone(),
        })
    }

    async fn pr_with_evidence(&self, id: &PrId) -> Result<Option<(Pr, Evidence)>, PortError> {
        let pr = self.pr(id).await?;
        let mut truth = self.truth();
        Ok(pr.map(|pr| {
            // GitHub's words on Copilot are read together with the checks.
            let evidence = Evidence {
                gaps: pr.clean.gaps().to_vec(),
                ..truth.evidence(&pr.branch)
            };
            let pr = Pr {
                title: truth.pr(id).title.clone(),
                head: evidence.head.clone(),
                checks: evidence.checks.clone(),
                remarks: Some(truth.plan.talk.iter().flat_map(Talk::heads).collect()),
                repeats: truth.plan.talk.iter().flat_map(Talk::repeats).collect(),
                ..pr
            };
            (pr, evidence)
        }))
    }

    async fn look(&self, at: &Subject) -> Result<Content, PortError> {
        self.connected().await?;
        let mut truth = self.truth();
        truth.looked.push(at.clone());
        if let Some(error) = truth.plan.bad_looks.pop() {
            return Err(error);
        }
        if matches!(at, Subject::Log { .. })
            && let Some(error) = truth.plan.bad_logs.pop()
        {
            return Err(error);
        }
        if matches!(at, Subject::Talk(_)) {
            truth.logins += 1;
        }
        if matches!(at, Subject::Talk(_))
            && let Some(late) = truth.plan.people.late.take()
        {
            let talk = truth.plan.talk.as_mut().expect("a talk");
            talk.threads[0].remarks.push(late);
        }
        let plan = &truth.plan;
        let known = match at {
            Subject::Talk(_) => {
                let nothing = Talk {
                    threads: Vec::new(),
                    has_pending_review: false,
                    is_cut: false,
                    is_refused: false,
                    for_others: Vec::new(),
                };
                let talk = plan.talk.clone();
                let talk = talk.filter(|_| !plan.people.hides_talk);
                Some(Content::Talk(talk.unwrap_or(nothing)))
            }
            Subject::Failure { run, .. } => plan.failures.get(run).cloned().map(Content::Failure),
            Subject::Log { job, .. } => plan.logs.get(job).cloned().map(Content::Log),
            other => panic!("{other:?} is nothing for a work"),
        };
        known.ok_or_else(|| PortError::Refused("GitHub doesn't show it.".into()))
    }

    async fn may_write(&self, _: &str, person: &Person) -> Result<bool, PortError> {
        self.connected().await?;
        let mut truth = self.truth();
        truth.rights.push(person.id.clone());
        if let Some(error) = truth.plan.people.bad_rights.pop() {
            return Err(error);
        }
        if truth.plan.people.unknown.contains(&person.id) {
            return Err(PortError::Refused("GitHub doesn't show it.".into()));
        }
        Ok(!truth.plan.people.strangers.contains(&person.id))
    }

    async fn pr_commits(&self, _: &PrId) -> Result<PrCommits, PortError> {
        self.connected().await?;
        let mut truth = self.truth();
        truth.commit_looks += 1;
        let commits = truth.plan.commits.clone();
        commits.ok_or_else(|| PortError::Refused("GitHub doesn't show it.".into()))
    }

    async fn pr_texts(&self, pr: &PrId) -> Result<PrTexts, PortError> {
        self.connected().await?;
        let mut truth = self.truth();
        if let Some(error) = truth.plan.bad_texts.pop() {
            return Err(error);
        }
        if truth.plan.hides_texts {
            return Err(PortError::Refused("GitHub doesn't show it.".into()));
        }
        if let Some(times) = &mut truth.plan.shows_texts {
            *times = times
                .checked_sub(1)
                .ok_or_else(|| PortError::Refused("GitHub doesn't show it.".into()))?;
        }
        let pr = truth.pr(pr);
        Ok(PrTexts {
            title: pr.title.clone(),
            body: pr.body.clone(),
        })
    }
}

fn as_pr(pr: &FakePr) -> Pr {
    Pr {
        id: pr.id.clone(),
        branch: pr.branch.clone(),
        state: pr.state,
        clean: Cleanliness::Unknown(Vec::new()),
        remarks: Some(Vec::new()),
        ..fixtures::pr(pr.id.number)
    }
}

/// So that [`Pr::copilot_review`] says the same.
fn show_copilot(pr: &mut Pr, copilot: &CopilotReview) {
    let who = "Copilot";
    let person = Person {
        id: "77".into(),
        name: who.into(),
    };
    let review = |commit: &Sha, says: &str, effort| Review {
        verdict: Said::Commented,
        commit: Some(commit.clone()),
        ai: Some(AiReview {
            effort,
            first_line: says.into(),
        }),
        ..fixtures::review(person.clone(), 1)
    };
    let lite = || Some("lite".to_string());
    let gap = match copilot {
        CopilotReview::NotRead => Some(Gap::NotReadYet),
        CopilotReview::Waiting => Some(Gap::AiReviewPending(who.into())),
        CopilotReview::Old => Some(Gap::AiReviewOutdated(who.into())),
        CopilotReview::Refused(says)
        | CopilotReview::BrokeOff(says)
        | CopilotReview::Unclear(says) => Some(Gap::AiReviewUnclear {
            who: who.into(),
            says: says.clone(),
        }),
        CopilotReview::None | CopilotReview::Finished => None,
    };
    pr.clean = Cleanliness::Unknown(gap.into_iter().collect());
    pr.reviewers.extend(match copilot {
        CopilotReview::NotRead | CopilotReview::None | CopilotReview::Waiting => None,
        CopilotReview::Finished => Some(review(&pr.head, "Fine.", lite())),
        CopilotReview::Old => {
            let older = Sha("older".into());
            Some(review(&older, "Fine.", lite()))
        }
        CopilotReview::Refused(says)
        | CopilotReview::BrokeOff(says)
        | CopilotReview::Unclear(says) => Some(review(&pr.head, says, None)),
    });
}

impl World {
    /// Takes a moment to get through to GitHub.
    async fn connected(&self) -> Result<(), PortError> {
        self.point().await;
        sleep(SHORT).await;
        if self.truth().plan.is_offline {
            return Err(PortError::Offline);
        }
        Ok(())
    }

    /// Every deed is for one person.
    fn is_logged_in(&self, me: &str) -> bool {
        let truth = self.truth();
        assert_eq!(me, truth.plan.people.me.as_deref().unwrap_or(ME));
        !truth.plan.has_other_login
    }

    /// Whether the answer to a deed that was just made gets lost.
    fn loses_answer(&self) -> bool {
        std::mem::take(&mut self.truth().plan.loses_answer)
    }
}

#[async_trait]
impl Answers for World {
    async fn of(&self, _: &PrId) -> Result<HashMap<RemarkId, OwnAnswer>, Failure> {
        self.point().await;
        self.can_answer()?;
        Ok(self.truth().answers.clone())
    }

    fn login(&self) -> Option<u64> {
        Some(self.truth().logins)
    }

    fn heard(&self, login: u64, pr: &PrId, talk: &Talk) {
        self.truth().heard.push((login, pr.clone(), talk.clone()));
    }

    async fn change(&self, _: &PrId, changes: Vec<AnswerChange>) -> Result<(), Failure> {
        self.point().await;
        self.can_answer()?;
        for AnswerChange { remark, was, now } in changes {
            let mut truth = self.truth();
            if truth.answers.get(&remark) != was.as_ref() {
                continue;
            }
            truth.answered.push((remark.clone(), now.clone()));
            match now {
                Some(now) => truth.answers.insert(remark, now),
                None => truth.answers.remove(&remark),
            };
        }
        self.point().await;
        Ok(())
    }
}

impl World {
    fn can_answer(&self) -> Result<(), Failure> {
        let is_there = !self.truth().plan.hides_answers;
        is_there.then_some(()).ok_or_else(|| Failure {
            why: "The answers can't be read".into(),
            again: true,
        })
    }
}

#[async_trait]
impl LoopHands for World {
    async fn make(&self, me: &str, deed: &LoopDeed) -> Result<Made, PortError> {
        self.connected().await?;
        if !self.is_logged_in(me) {
            return Err(PortError::NotSent(other_login().to_string()));
        }
        if let Some(why) = self.truth().is_of_somebody(deed) {
            return Err(PortError::Theirs(why.into()));
        }
        if matches!(deed, LoopDeed::AskCopilot { .. })
            && let Some(error) = self.truth().plan.bad_requests.pop()
        {
            return Err(error);
        }
        if let LoopDeed::AskCopilot { pr, effort, .. } = deed {
            let request = (pr.clone(), me.to_string(), self.time());
            self.truth().requests.push(request);
            self.truth().efforts.push(*effort);
        }
        if let LoopDeed::Describe { pr, around, .. } = deed {
            let mut truth = self.truth();
            if let Some((from, to)) = truth.plan.late_edit.take() {
                truth.edit(pr, from, to);
            }
            if around.is_some() && std::mem::take(&mut truth.plan.loses_words) {
                return Err(PortError::NoAnswer("The connection broke off.".into()));
            }
        }
        let made = self.truth().make(me, deed);
        self.point().await;
        if self.loses_answer() {
            return Err(PortError::NoAnswer("The connection broke off.".into()));
        }
        Ok(made)
    }

    async fn find_out(&self, me: &str, deed: &LoopDeed, sent: &Sent) -> Result<Sought, PortError> {
        self.connected().await?;
        if !self.is_logged_in(me) {
            return Err(other_login());
        }
        if let Some(error) = self.truth().plan.bad_look.take() {
            return Err(error);
        }
        Ok(self.truth().find(me, deed, sent))
    }

    async fn now(&self) -> Option<Timestamp> {
        self.point().await;
        (!self.truth().plan.has_no_time).then(|| self.time())
    }
}

impl Truth {
    pub fn copilot_review(&self, pr: Option<&FakePr>, head: &Sha) -> CopilotReview {
        if self.plan.hides_reviewers {
            return CopilotReview::None;
        }
        let asked = pr.map_or(&[][..], |pr| &pr.asked);
        let is_told = |it: &CopilotReview| !asked.is_empty() || *it == CopilotReview::NotRead;
        let planned = self.plan.copilot.clone().filter(is_told);
        planned.unwrap_or(match asked {
            [] => CopilotReview::None,
            asked if asked.contains(head) => CopilotReview::Finished,
            _ => CopilotReview::Old,
        })
    }

    pub fn pr(&mut self, id: &PrId) -> &mut FakePr {
        let mut prs = self.prs.iter_mut();
        prs.find(|pr| pr.id == *id).expect("a pull request")
    }

    /// The only pull request, if a test begins after its opening.
    pub fn was_opened(&mut self) {
        self.prs = vec![FakePr {
            id: PrId {
                repo: "shop/pay".into(),
                number: 1,
            },
            by: ME.into(),
            branch: String::new(),
            title: String::new(),
            state: State::Open,
            body: String::new(),
            part: None,
            asked: Vec::new(),
            is_edited: false,
        }];
    }

    /// Somebody changes the description.
    pub fn edit(&mut self, id: &PrId, from: &str, to: &str) {
        let pr = self.pr(id);
        assert!(pr.body.contains(from), "{}", pr.body);
        pr.body = pr.body.replace(from, to);
        pr.is_edited = true;
    }

    /// GitHub starts the check for titles.
    fn check_title(&mut self, title: &str) {
        if self.plan.title_check.is_some() {
            let last = self.seen_titles.keys().next_back();
            let run = last.map_or(20, |last| last + 1);
            self.attempts.insert(run, 1);
            self.seen_titles.insert(run, title.into());
        }
    }

    /// Somebody gives the only pull request this title.
    pub fn rename(&mut self, title: &str) {
        self.prs[0].title = title.into();
        if self
            .plan
            .title_check
            .is_some_and(|check| check.is_for_edits)
        {
            self.check_title(title);
        }
    }

    fn make(&mut self, me: &str, deed: &LoopDeed) -> Made {
        let is_new = match deed {
            LoopDeed::Describe {
                pr, part, around, ..
            } => {
                let pr = self.pr(pr);
                let is_old = is_around_old(&pr.body, part, around.as_ref());
                pr.part.as_ref() != Some(part) || is_old
            }
            _ => true,
        };
        let done = match deed {
            LoopDeed::Describe { .. } if self.plan.has_busy_colleague => Made::DoneOver,
            _ => Made::Done,
        };
        // The same text once more changes nothing.
        self.deeds.extend(is_new.then(|| format!("{deed:?}")));
        match deed {
            LoopDeed::Open {
                repo,
                branch,
                title,
                body,
                ..
            } => {
                let is_same = |pr: &FakePr| pr.branch == *branch && pr.state == State::Open;
                assert!(!self.prs.iter().any(is_same), "a second pull request");
                let id = PrId {
                    repo: repo.clone(),
                    number: u32::try_from(self.prs.len() + 1).expect("few"),
                };
                let head = self.remote[branch].sha.clone();
                let is_asked = self.plan.has_review_rule;
                self.prs.push(FakePr {
                    id: id.clone(),
                    by: me.into(),
                    branch: branch.clone(),
                    title: title.clone(),
                    state: State::Open,
                    body: body.clone(),
                    part: own_part(body).ok().map(String::from),
                    asked: is_asked.then_some(head).into_iter().collect(),
                    is_edited: false,
                });
                self.check_title(title);
                return Made::Opened(id);
            }
            LoopDeed::Describe {
                pr,
                part,
                was,
                around,
            } => {
                let pr = self.pr(pr);
                let now = pr.part.as_deref().map_or(PartHash(None), part_hash);
                assert_eq!(now, *was, "somebody else changed it");
                // The body can be one that a test has written.
                if let Ok(body) = describe_anew(&pr.body, part, around.as_ref()) {
                    pr.body = body;
                }
                pr.part = Some(part.clone());
            }
            LoopDeed::AskCopilot { pr, head, .. } => {
                let may_repeat = matches!(
                    self.plan.copilot,
                    Some(CopilotReview::BrokeOff(_) | CopilotReview::Refused(_))
                );
                let pr = self.pr(pr);
                let is_new = !pr.asked.contains(head);
                assert!(is_new || may_repeat, "Copilot is asked twice");
                pr.asked.push(head.clone());
            }
            LoopDeed::Rerun { run, attempt, .. } => {
                let now = self.attempts.get_mut(run).expect("a run");
                assert_eq!(now, attempt, "it is started twice");
                *now += 1;
                let title = self.prs[0].title.clone();
                self.seen_titles
                    .entry(*run)
                    .and_modify(|seen| *seen = title);
            }
            LoopDeed::Retitle { pr, title, was } => {
                assert_eq!(self.pr(pr).title, *was, "somebody else changed it");
                self.rename(title);
            }
            LoopDeed::Answer { .. } => panic!("GitHub gets an answer"),
        }
        done
    }

    /// As the real one says it if our part isn't the one that we know.
    fn is_of_somebody(&mut self, deed: &LoopDeed) -> Option<&'static str> {
        if let LoopDeed::Retitle { pr, was, title } = deed {
            let is_sent = self.plan.is_sent;
            let now = &self.pr(pr).title;
            let is_theirs = now != was || is_sent;
            return (now != title && is_theirs).then_some("The title isn't ours any more.");
        }
        let LoopDeed::Describe { pr, was, part, .. } = deed else {
            return None;
        };
        if !self.plan.has_editors {
            return None;
        }
        let now = self.pr(pr).part.clone();
        let is_ours = now.as_deref().map_or(PartHash(None), part_hash) == *was;
        (!is_ours && now.as_ref() != Some(part)).then_some("Somebody changed it.")
    }

    fn find(&mut self, me: &str, deed: &LoopDeed, sent: &Sent) -> Sought {
        if Deed::from(deed.clone()).is_sought_by_time() && sent.since.is_none() {
            return Sought::Unclear;
        }
        // As the real one, it doesn't say that something wasn't made if a person can have
        // changed it since.
        if let LoopDeed::Describe { pr, part, was, .. } = deed {
            let is_edited = self.pr(pr).is_edited && sent.since.is_some();
            let now = self.pr(pr).part.clone();
            let hash = now.as_deref().map_or(PartHash(None), part_hash);
            if now.as_ref() != Some(part) && (hash != *was || is_edited) {
                return Sought::Unclear;
            }
        }
        if let LoopDeed::Retitle { pr, title, was } = deed {
            let now = &self.pr(pr).title;
            if now != title && now != was {
                return Sought::Unclear;
            }
        }
        let is_done = match deed {
            LoopDeed::Open { branch, .. } => {
                // GitHub shows those of other people too, and they are none of ours.
                let is_ours = |by: &String| by == me || sent.earlier.contains(by);
                // Without a time, a closed one can belong to something else.
                let counts = |pr: &&FakePr| match pr.state {
                    State::Open => true,
                    State::Merged(at) | State::Closed(at) => {
                        sent.since.is_some_and(|since| at >= since)
                    }
                };
                let mut prs = self.prs.iter().filter(|pr| pr.branch == *branch);
                let pr = prs.find(|pr| is_ours(&pr.by) && counts(pr));
                return pr.map_or(Sought::NotMade(None), |pr| {
                    Sought::Made(Made::Opened(pr.id.clone()))
                });
            }
            LoopDeed::Describe {
                pr, part, around, ..
            } => {
                let pr = self.pr(pr);
                let is_old = is_around_old(&pr.body, part, around.as_ref());
                pr.part.as_ref() == Some(part) && !is_old
            }
            // As the real one, it can't say that nothing is on its way.
            LoopDeed::AskCopilot { pr, .. } => {
                let is_ours = |by: &String| by == me || sent.earlier.contains(by);
                let is_new = |at: Timestamp| sent.since.is_some_and(|since| at >= since);
                let mut requests = self.requests.iter();
                let is_there = requests.any(|(id, by, at)| id == pr && is_ours(by) && is_new(*at));
                return if is_there {
                    Sought::Made(Made::Done)
                } else {
                    Sought::Unclear
                };
            }
            LoopDeed::Rerun { run, attempt, .. } => self.attempts[run] > *attempt,
            LoopDeed::Retitle { pr, title, .. } => self.pr(pr).title == *title,
            LoopDeed::Answer { .. } => panic!("GitHub is asked for an answer"),
        };
        if is_done {
            let is_over = matches!(deed, LoopDeed::Describe { .. }) && self.plan.has_busy_colleague;
            Sought::Made(if is_over { Made::DoneOver } else { Made::Done })
        } else {
            Sought::NotMade(None)
        }
    }
}
