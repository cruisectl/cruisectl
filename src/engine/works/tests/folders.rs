//! Git and our tests in the made-up world.

use super::world::Folder;
use super::world::*;
use super::*;
use crate::agent::{LoginValues, tests_in};
use crate::config::AppSettings;
use crate::domain::proof::{self, Form, Written};
use crate::domain::tidy_up::TidyChange;
use crate::engine::works::{
    AppFault, AppPlace, BrokenApp, ChangedFiles, FileStamps, ReadyApp, TrialRequest,
};
use crate::secrets::{Hidden, Secret};
use std::path::PathBuf;

/// Before the branch in the name of a copy.
pub const COPY: &str = "copy of ";
/// The only file that has changed.
const PAY: &str = "src/pay.rs";
/// It is in every commit, and is no text.
pub const LOGO: &str = "logo.png";

/// The text of the only file. `code` is what a test wants to stand in it.
fn text_of(code: Option<&String>, files: &str) -> Text {
    let own = || format!("{}\n", files.replace('+', "\n"));
    Text::Whole(code.cloned().unwrap_or_else(own))
}

fn missing() -> Failure {
    Failure {
        why: "there is no folder".into(),
        again: false,
    }
}

fn newest(folder: &world::Folder) -> &Commit {
    folder.commits.last().expect("a commit")
}

fn commit(parents: Vec<Sha>, files: &str) -> Commit {
    let sha = Sha(format!("commit of {files}"));
    let files = files.into();
    Commit {
        sha,
        parents,
        files,
    }
}

/// What the main branch adds.
fn main_branch() -> Sha {
    Sha("main".into())
}

fn test_run(is_fine: bool, plan: &Plan) -> TestRun {
    let blocked = plan.blocked.as_deref().unwrap_or("example.com");
    let another = plan.test_name.as_deref();
    let command = plan.test_command.as_deref();
    let (code, output, names) = if is_fine {
        (0, "2 passed", vec!["pays", "refunds"])
    } else {
        (101, "the form is missing", vec!["refunds"])
    };
    let names = names.into_iter().chain(another);
    let passed = |name: &str| Written {
        form: Form::Cargo,
        name: name.into(),
        time: 0,
        end: proof::TestEnd::Passed,
    };
    let lines = plan.test_lines.iter().flatten().map(String::as_str);
    let said = plan.test_lines.as_ref().map(|_| tests_in(lines));
    let full = plan.tests_out_of_memory;
    let end = TestEnd {
        how: full.map_or(TestStop::Ended, TestStop::OutOfMemory),
        code: full.is_none().then_some(code),
        output: output.into(),
        is_whole: said.as_ref().is_none_or(|said| !said.is_cut),
        tests: said.map_or_else(|| names.map(passed).collect(), |said| said.tests),
        is_memory_open: false,
        blocked: vec![format!("It wanted to reach {blocked}")],
    };
    TestRun {
        command: command.unwrap_or("just test").into(),
        is_setup: false,
        end,
    }
}

impl Truth {
    fn folder(&mut self, work: &WorkPlace) -> &mut world::Folder {
        self.folders.get_mut(&work.branch).expect("a folder")
    }

    fn take_place(&mut self, name: &str) {
        self.places += 1;
        if let Some(happens) = &mut self.at_place {
            happens(name);
        }
    }
}

/// Without a word about the folder.
pub fn readied(how: Cut<Prepared>) -> Readied {
    Readied {
        how: Ok(how),
        lost: None,
        notes: Vec::new(),
        new_secrets: Vec::new(),
    }
}

fn place_of_copy(truth: &mut Truth, work: &WorkPlace, files: String) -> AgentPlace {
    // Agents know a folder by the name of its branch.
    let name = format!("{COPY}{}", work.branch);
    let mut copy = Folder::default();
    copy.files = files;
    truth.folders.insert(name.clone(), copy);
    truth.take_place(&name);
    AgentPlace {
        folder: name.into(),
        git: "git".into(),
        covered: Vec::new(),
        reads: Vec::new(),
        tools: Vec::new(),
        temp: "temp".into(),
        network: Network::default(),
        variables: Vec::new(),
        most_memory: None,
        is_copy: true,
    }
}

impl World {
    fn folder_of_app(&self) -> PathBuf {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().to_owned();
        self.truth().app_folders.push(folder);
        path
    }

    async fn start_app(
        &self,
        work: &WorkPlace,
        request: &TrialRequest,
        stop: CancellationToken,
    ) -> Result<Cut<AppPlace>, Failure> {
        let Some(app) = self.truth().plan.app else {
            return Ok(Cut::Done(AppPlace::NoCommand));
        };
        let takes = {
            let mut truth = self.truth();
            truth.app_starts += 1;
            truth.trials.push(request.clone());
            truth.plan.app_takes
        };
        sleep(takes).await;
        if stop.is_cancelled() {
            return Ok(Cut::Stopped);
        }
        let given = Hidden::default();
        given.add(vec![Secret::new(APP_WORD)]);
        let settings = AppSettings {
            start: "just serve".into(),
            ready: None,
            limit: Duration::from_secs(20 * 60),
        };
        let is_known = !request.known_secrets.is_empty();
        Ok(Cut::Done(match app {
            AppPlan::HasSecret if !is_known => AppPlace::AsksFirst {
                why: "This may hold secrets by now: .env.test".into(),
                new_secrets: vec![".env.test".into()],
            },
            AppPlan::Starts | AppPlan::HasSecret => AppPlace::Ready(Box::new(ReadyApp {
                place: AgentPlace {
                    temp: self.folder_of_app(),
                    ..self.review_place(work, &request.commit).await?
                },
                app: settings,
                left: Duration::from_secs(15 * 60),
                given,
                files: FileStamps::new(),
            })),
            AppPlan::Ends => AppPlace::DoesNotStart(BrokenApp {
                command: settings.start,
                fault: AppFault::Ended(Some(7)),
                output: "no database".into(),
                blocked: vec!["It wanted to reach db.example.com".into()],
            }),
            AppPlan::Hangs => AppPlace::DoesNotStart(BrokenApp {
                command: settings.start,
                fault: AppFault::NotReady {
                    address: "http://localhost:3000/health".into(),
                    seconds: 300,
                    why: "it answers with 404".into(),
                },
                output: "listening".into(),
                blocked: Vec::new(),
            }),
            AppPlan::LacksSetup => AppPlace::NotSetUp(TestRun {
                command: "just setup".into(),
                is_setup: true,
                ..test_run(false, &Plan::default())
            }),
        }))
    }
}

#[async_trait]
impl FolderHands for World {
    async fn make(&self, work: &WorkPlace) -> Result<Start, Failure> {
        self.in_folder(work, |truth| {
            let folder = truth.folder(work);
            assert!(folder.commits.is_empty(), "the folder is made twice");
            let base = commit(Vec::new(), "start");
            folder.files.clone_from(&base.files);
            folder.commits.push(base);
        })
        .await;
        self.find(work).await?.ok_or_else(missing)
    }

    async fn make_part(&self, _: &WorkPlace, _: &Sha, _: &[String]) -> Result<PartStart, Failure> {
        unreachable!("no work here is a part")
    }

    async fn agent_place(&self, work: &WorkPlace) -> Result<AgentPlace, Failure> {
        self.truth().take_place(&work.branch);
        Ok(AgentPlace {
            folder: work.branch.clone().into(),
            git: "git".into(),
            covered: Vec::new(),
            reads: Vec::new(),
            tools: Vec::new(),
            temp: self.data.path().into(),
            network: Network::default(),
            variables: Vec::new(),
            most_memory: None,
            is_copy: false,
        })
    }

    async fn reading_place(&self, work: &WorkPlace) -> Result<AgentPlace, Failure> {
        let copy = |truth: &mut Truth| {
            let files = truth.folder(work).files.clone();
            place_of_copy(truth, work, files)
        };
        Ok(self.in_folder(work, copy).await)
    }

    async fn review_place(&self, work: &WorkPlace, commit: &Sha) -> Result<AgentPlace, Failure> {
        let copy = |truth: &mut Truth| {
            let commits = truth.folder(work).commits.iter();
            let its = commits.rev().find(|one| one.sha == *commit).cloned();
            let its = its.ok_or_else(missing)?;
            Ok(place_of_copy(truth, work, its.files))
        };
        self.in_folder(work, copy).await
    }

    async fn app_place(
        &self,
        work: &WorkPlace,
        request: &TrialRequest,
        stop: CancellationToken,
    ) -> Result<Cut<AppPlace>, Failure> {
        self.start_app(work, request, stop).await
    }

    async fn changed_in_app(
        &self,
        _: &AgentPlace,
        _: &FileStamps,
    ) -> Result<ChangedFiles, Failure> {
        let names = self.truth().plan.changed_in_app.clone();
        // Only the names that don't fit any more are counted.
        let more = if names.is_empty() { 0 } else { 3 };
        Ok(ChangedFiles { names, more })
    }

    async fn leave_place(&self, place: &AgentPlace) {
        self.point().await;
        let mut truth = self.truth();
        truth.places -= 1;
        let name = place.folder.to_str().expect("a name");
        if name.starts_with(COPY) {
            truth.folders.remove(name).expect("a copy");
        }
    }

    async fn clean_up(&self) {
        self.truth().cleaned += 1;
    }

    async fn prepare(
        &self,
        work: &WorkPlace,
        known_secrets: &[String],
        stop: CancellationToken,
    ) -> Result<Readied, Failure> {
        let prepared = self.in_folder(work, |truth| {
            truth.setups += 1;
            truth.known_secrets = known_secrets.to_vec();
            let nothing = Ok(readied(Cut::Done(Prepared::Nothing)));
            truth.plan.setup.clone().unwrap_or(nothing)
        });
        tokio::select! {
            biased;
            () = stop.cancelled() => Ok(readied(Cut::Stopped)),
            prepared = prepared => prepared,
        }
    }

    async fn told_of_lost(&self, _: &WorkPlace) -> Result<(), Failure> {
        self.truth().told_of_lost += 1;
        Ok(())
    }

    async fn test(
        &self,
        work: &WorkPlace,
        stop: CancellationToken,
    ) -> Result<Cut<Tested>, Failure> {
        let takes = self.truth().plan.test_run_takes;
        let end = self.in_folder(work, |truth| {
            let files = truth.folder(work).files.clone();
            let wants = truth.plan.tests_want.as_ref();
            let is_fine = !files.contains("conflict") && wants.is_none_or(|x| files.contains(x));
            Tested {
                run: (!truth.plan.has_no_tests).then(|| test_run(is_fine, &truth.plan)),
                tree: Tree(files),
            }
        });
        let tested = async {
            sleep(takes.unwrap_or_default()).await;
            end.await
        };
        tokio::select! {
            tested = tested => Ok(Cut::Done(tested)),
            () = stop.cancelled() => Ok(Cut::Stopped),
        }
    }

    async fn commit(
        &self,
        work: &WorkPlace,
        since: &Sha,
        files: &Tree,
        message: &str,
        agreed: &[AgreedLoss],
    ) -> Result<LoopCommit, Failure> {
        let lost = self.lost_now(work).await;
        let is_agreed = |lost: &LostChange| agreed.iter().any(|yes| yes.seal == lost.seal);
        if let Some(lost) = lost.as_ref().filter(|lost| !is_agreed(lost)) {
            return Ok(LoopCommit::Lacks {
                files: vec![lost.file.clone()],
                main: main_branch(),
            });
        }
        let expected = self.truth().plan.message.clone();
        let expected = expected.unwrap_or_else(|| "Pay by card".into());
        // The plan has the message for the first story.
        let key = work.branch.trim_start_matches("feat/pay-");
        let expected = expected.replace("PAY-1", &format!("PAY-{key}"));
        assert_eq!(message, expected);
        let commit_all = |truth: &mut Truth| {
            let folder = truth.folder(work);
            assert_eq!(folder.files, files.0, "other files than were tested");
            let is_merge = folder.half_merge.is_some();
            let is_over = is_merge && newest(folder).parents.contains(&main_branch());
            // The user can have made some since.
            let is_known = folder.commits.iter().any(|one| one.sha == *since);
            assert!(is_known, "the branch was rewritten");
            if newest(folder).files == folder.files {
                let tip = newest(folder).sha.clone();
                return Some(tip).filter(|tip| tip != since);
            }
            let merged = (is_merge && !is_over).then(main_branch);
            let parents = [newest(folder).sha.clone()].into_iter().chain(merged);
            let commit = commit(parents.collect(), &folder.files);
            folder.commits.push(commit.clone());
            Some(commit.sha)
        };
        let commit = self.in_folder(work, commit_all).await;
        // As in Git, the merge is only over some steps after its commit.
        self.in_folder(work, |truth| truth.folder(work).half_merge = None)
            .await;
        Ok(match (commit, lost) {
            (Some(commit), Some(lost)) => LoopCommit::MadeWithout {
                commit,
                left_out: vec![LeftOut {
                    name: lost.file.name,
                    lines: Some(1),
                }],
            },
            (commit, _) => LoopCommit::Made(commit),
        })
    }

    async fn push(&self, work: &WorkPlace, commit: &Sha) -> Result<(), Failure> {
        if self.truth().plan.is_offline {
            return Err(Failure {
                why: "You're offline".into(),
                again: true,
            });
        }
        let left = self.truth().plan.refused_pushes;
        if left > 0 {
            self.in_folder(work, |truth| truth.plan.refused_pushes = left - 1)
                .await;
            return Err(Failure {
                why: "a hook of the repo said no".into(),
                again: true,
            });
        }
        if self.truth().folder(work).half_merge.is_some() {
            return Err(Failure {
                why: "a merge is still open".into(),
                again: false,
            });
        }
        let takes = self.truth().plan.push_takes;
        sleep(takes.unwrap_or_default()).await;
        let push = |truth: &mut Truth| {
            let commits = truth.folder(work).commits.clone();
            let is_known = |remote: &Commit| commits.contains(remote);
            let remote = truth.remote.get(&work.branch);
            assert!(remote.is_none_or(is_known), "a push over a foreign commit");
            let new = commits.into_iter().find(|one| one.sha == *commit);
            let new = new.expect("the commit is there");
            assert_ne!(remote, Some(&new), "it is pushed twice");
            truth.deeds.push(format!("push {}", new.files));
            truth.remote.insert(work.branch.clone(), new);
        };
        self.in_folder(work, push).await;
        Ok(())
    }

    async fn merge_main(&self, work: &WorkPlace, since: &Sha) -> Result<Merged, Failure> {
        // It can be cut short in the middle.
        self.in_folder(work, |truth| {
            let folder = truth.folder(work);
            assert_eq!(folder.half_merge, None, "a merge into a half one");
            assert_eq!(newest(folder).sha, *since);
            folder.half_merge = Some(folder.files.clone());
            folder.files = format!("{}+conflict", folder.files);
        })
        .await;
        let end = |truth: &mut Truth| {
            let is_clean = truth.plan.merges_cleanly;
            let folder = truth.folder(work);
            if !is_clean {
                let tree = Tree(folder.files.clone());
                let files = vec!["a.rs".into()];
                return Merged::Conflict { files, tree };
            }
            folder.files = folder.files.replace("conflict", "main");
            folder.half_merge = None;
            let parents = vec![newest(folder).sha.clone(), main_branch()];
            let merge = commit(parents, &folder.files);
            folder.commits.push(merge.clone());
            Merged::Done {
                commit: merge.sha,
                tree: Tree(merge.files),
            }
        };
        Ok(self.in_folder(work, end).await)
    }

    async fn leave_merge(&self, work: &WorkPlace, head: Option<&Sha>) -> Result<(), Failure> {
        let leave = |truth: &mut Truth| {
            let folder = truth.folder(work);
            assert_eq!(Some(&newest(folder).sha), head);
            if let Some(files) = folder.half_merge.take() {
                folder.files = files;
            }
        };
        self.in_folder(work, leave).await;
        Ok(())
    }
}

#[async_trait]
impl Folders for World {
    async fn find(&self, work: &WorkPlace) -> Result<Option<Start>, Failure> {
        let find = |truth: &mut Truth| {
            let base = truth.folder(work).commits.first().cloned();
            base.map(|base| Start {
                base: base.sha,
                tree: Tree(base.files),
            })
        };
        Ok(self.in_folder(work, find).await)
    }

    async fn find_part(
        &self,
        _: &WorkPlace,
        _: &Sha,
        _: &[String],
    ) -> Result<Option<PartStart>, Failure> {
        unreachable!("no work here is a part")
    }

    async fn path(&self, work: &WorkPlace) -> Result<Option<PathBuf>, Failure> {
        let hidden = self.truth().plan.hides_folder_for;
        if let Some(time) = hidden {
            sleep(time).await;
            return Err(missing());
        }
        // Others can work in it meanwhile.
        let is_there = !self.truth().folder(work).commits.is_empty();
        // The name of a folder can hold anything.
        Ok(is_there.then(|| PathBuf::from("wo\u{202e}rk").join(&work.branch)))
    }

    async fn is_quiet(&self, _: &WorkPlace) -> Result<bool, Failure> {
        let _look = self.count_look();
        sleep(SHORT).await;
        self.point().await;
        Ok(!self.truth().plan.is_loud)
    }

    async fn tree(&self, work: &WorkPlace) -> Result<Tree, Failure> {
        if self.truth().is_rebasing {
            return Err(Failure {
                why: "The work folder is in the middle of a rebase".into(),
                again: false,
            });
        }
        let files = |truth: &mut Truth| Tree(truth.folder(work).files.clone());
        Ok(self.in_folder(work, files).await)
    }

    async fn tree_of_agent(&self, work: &WorkPlace) -> Result<Tree, Failure> {
        if self.truth().plan.agents_leak {
            return Err(Failure {
                why: "Your login for agents is in a file".into(),
                again: false,
            });
        }
        self.tree(work).await
    }

    async fn logins_of(&self, _: &WorkPlace) -> Result<LoginValues, Failure> {
        if self.truth().plan.hides_logins {
            return Err(Failure {
                why: "nobody knows the logins".into(),
                again: false,
            });
        }
        let login = self.truth().plan.agents_login;
        Ok(login.map(LoginValues::of).unwrap_or_default())
    }

    async fn given_back(&self, work: &WorkPlace, since: &Sha) -> Result<GivenBack, Failure> {
        let no = |why: &str| {
            Err(Failure {
                why: why.into(),
                again: false,
            })
        };
        if self.truth().has_visitor {
            return no("A terminal is still open there");
        }
        let has_it = |truth: &mut Truth| {
            let mut commits = truth.folder(work).commits.iter();
            commits.any(|one| one.sha == *since)
        };
        if !self.in_folder(work, has_it).await {
            return no("The branch was rewritten");
        }
        let commit = |truth: &mut Truth| Tree(newest(truth.folder(work)).files.clone());
        let commit = self.in_folder(work, commit).await;
        let files = self.tree(work).await?;
        Ok(GivenBack { files, commit })
    }

    async fn changed(&self, work: &WorkPlace, commit: &Sha) -> Result<Changed, Failure> {
        let look = |truth: &mut Truth| {
            let code = truth.plan.code.clone();
            let is_lost = truth.plan.loses_changes;
            let folder = truth.folder(work);
            if is_lost && newest(folder).sha != *commit {
                return Err(missing());
            }
            let text = |files: &str| Some(text_of(code.as_ref(), files));
            let was = Some(text_of(None, &folder.commits[0].files));
            let its = folder.commits.iter().rev().find(|one| one.sha == *commit);
            let its = its.ok_or_else(missing)?;
            Ok(Changed {
                tree: Tree(its.files.clone()),
                files: vec![FilePair {
                    path: PAY.into(),
                    old_path: None,
                    was,
                    now: text(&its.files),
                }],
            })
        };
        self.in_folder(work, look).await
    }

    async fn tests_at(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        proposals: &[Proposal],
    ) -> Result<HeadTests, Failure> {
        let time = {
            let mut truth = self.truth();
            truth.test_looks += 1;
            truth.plan.tests_take
        };
        sleep(time.unwrap_or(SHORT)).await;
        let text = self.text_at(work, commit, PAY).await?;
        let mut wanted = WantedFiles::new(commit, proposals, &[PAY.into()]);
        wanted.read(PAY, &text.ok_or_else(missing)?);
        Ok(wanted.done())
    }

    async fn text_at(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        path: &str,
    ) -> Result<Option<Text>, Failure> {
        sleep(SHORT).await;
        if self.truth().plan.slow_files.iter().any(|slow| slow == path) {
            sleep(Duration::from_secs(60)).await;
            return Err(missing());
        }
        let mut truth = self.truth();
        if truth.plan.has_no_commits {
            return Err(missing());
        }
        let code = truth.plan.code.clone();
        let old_file = truth.plan.old_file.filter(|(its, _)| *its == path);
        let mut commits = truth.folder(work).commits.iter();
        let its = commits.find(|one| one.sha == *commit).ok_or_else(missing)?;
        Ok(match path {
            PAY => Some(text_of(code.as_ref(), &its.files)),
            LOGO => Some(Text::NotText("its hash".into())),
            _ => old_file.map(|(_, text)| Text::Whole(text.into())),
        })
    }

    async fn texts_at(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        paths: &[String],
    ) -> Result<Vec<Option<Text>>, Failure> {
        self.truth().asked_texts.push(paths.to_vec());
        let mut texts = Vec::new();
        for path in paths {
            texts.push(self.text_at(work, commit, path).await?);
        }
        Ok(texts)
    }

    async fn is_before(&self, work: &WorkPlace, old: &Sha, new: &Sha) -> Result<bool, Failure> {
        sleep(SHORT).await;
        let mut truth = self.truth();
        truth.history_looks += 1;
        if truth.plan.has_no_commits {
            return Err(missing());
        }
        let commits = &truth.folder(work).commits;
        let place = |sha: &Sha| commits.iter().position(|one| one.sha == *sha);
        let new = place(new).ok_or_else(missing)?;
        Ok(place(old).is_some_and(|old| old < new))
    }

    async fn guide(&self, _: &WorkPlace) -> Result<Guide, Failure> {
        Ok(self.truth().plan.guide.clone())
    }

    async fn template(&self, _: &WorkPlace, _: Option<&str>) -> Result<RepoTemplate, Failure> {
        let text = self.truth().plan.template.clone();
        Ok(text.map_or(RepoTemplate::None, RepoTemplate::Text))
    }

    async fn places(&self, work: &WorkPlace) -> Result<Places, Failure> {
        if self.truth().plan.hides_places {
            return Err(Failure {
                why: "the folder can't be read".into(),
                again: true,
            });
        }
        if self.truth().plan.lacks_repo {
            return Err(Failure {
                why: "the repo is missing in your settings".into(),
                again: false,
            });
        }
        Ok(Places {
            work: vec![format!("/home/alex/works/{}", work.branch)],
            copies: vec!["/home/alex/temp".into()],
            home: vec!["/home/alex".into()],
        })
    }

    async fn newest(&self, work: &WorkPlace) -> Result<Newest, Failure> {
        if self.truth().plan.has_no_commits {
            return Err(missing());
        }
        let look = |truth: &mut Truth| {
            let folder = truth.folder(work);
            let Commit {
                sha,
                parents,
                files,
            } = newest(folder).clone();
            Newest {
                commit: sha,
                parents,
                tree: Tree(files),
                open_merge: folder
                    .half_merge
                    .as_ref()
                    .map(|files| Tree(format!("{files}+conflict"))),
            }
        };
        Ok(self.in_folder(work, look).await)
    }

    async fn lost(&self, work: &WorkPlace, agreed: &[AgreedLoss]) -> Result<LostInMerge, Failure> {
        if self.truth().plan.is_lost_unread {
            return Err(Failure {
                why: "Git can't compare the files".into(),
                again: false,
            });
        }
        let lost = self.lost_now(work).await;
        let is_agreed = |lost: &LostChange| agreed.iter().any(|yes| yes.seal == lost.seal);
        let (agreed, changes): (Vec<_>, Vec<_>) = lost.into_iter().partition(is_agreed);
        let look = |truth: &mut Truth| truth.folder(work).half_merge.is_some();
        let waits = self.in_folder(work, look).await;
        Ok(LostInMerge {
            main: waits.then(main_branch),
            changes,
            agreed: agreed.into_iter().map(|lost| lost.file).collect(),
        })
    }

    async fn inspect(&self, work: &WorkPlace, commit: &Sha) -> Result<Vec<WeakChange>, Failure> {
        let is_newest = |truth: &mut Truth| newest(truth.folder(work)).sha == *commit;
        if !self.in_folder(work, is_newest).await {
            return Err(Failure {
                why: "the branch has other commits".into(),
                again: false,
            });
        }
        let weak = |truth: &mut Truth| truth.plan.weakened.as_deref().map(weak_change);
        let weak = self.in_folder(work, weak).await;
        Ok(weak.into_iter().collect())
    }

    async fn judge_tidy_up(&self, _: &WorkPlace, _: &Sha) -> Result<TidyChange, Failure> {
        let mut truth = self.truth();
        truth.judged_tidy_ups += 1;
        Ok(truth.plan.tidied.pop().unwrap_or(TidyChange::Small))
    }

    async fn remote(&self, work: &WorkPlace) -> Result<Option<Sha>, Failure> {
        if self.truth().plan.is_offline {
            return Err(Failure {
                why: "You're offline".into(),
                again: true,
            });
        }
        let look = |truth: &mut Truth| {
            let remote = truth.remote.get(&work.branch);
            remote.map(|commit| commit.sha.clone())
        };
        Ok(self.in_folder(work, look).await)
    }
}

impl World {
    /// The line that main has and the half merge in the folder lacks.
    async fn lost_now(&self, work: &WorkPlace) -> Option<LostChange> {
        let look = |truth: &mut Truth| {
            let wanted = truth.plan.main_wants.clone();
            let folder = truth.folder(work);
            let waits = folder.half_merge.is_some();
            let is_lost = |wanted: &String| waits && !folder.files.contains(wanted);
            let lost = lost_line(&wanted.filter(is_lost)?);
            let seal = LostSeal(folder.files.clone());
            Some(LostChange { seal, ..lost })
        };
        self.in_folder(work, look).await
    }
}

/// The file `a.rs` lacks this line of the main branch.
pub fn lost_line(line: &str) -> LostChange {
    LostChange {
        file: LostFile {
            id: LostId(line.into()),
            name: "a.rs".into(),
        },
        seal: LostSeal("as it is".into()),
        what: LostWhat::Lines,
        places: vec![LostPlace {
            line: 1,
            was_in_conflict: true,
            missing: vec![line.into()],
            still_there: Vec::new(),
        }],
        more: 0,
        elsewhere: Vec::new(),
        is_gone: false,
    }
}
