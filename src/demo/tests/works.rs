//! What agents have done by themselves in the demo, and what is left of it in work folders.

use uuid::Uuid;

use super::*;
use crate::domain::folder_changes::FolderOwner;
use crate::domain::half_merge::MergeAt;
use crate::domain::proof::{CriterionId, Opens, ProofFile, ProofPage, ProofState, Target};
use crate::domain::put_aside::{AsideId, AsideList};
use crate::domain::work::{HowEnded, Phase, Spent, Step, WorkId, WorkView};
use crate::domain::{ChangeBody, Changes, Content, Pr, PrState, RowKind, Subject};

async fn look(ports: &Ports, at: &Subject) -> Content {
    let content = ports.github.look(at).await;
    content.unwrap_or_else(|error| panic!("{at:?}: {error}"))
}

/// The one that is over, or the one that isn't.
fn work(ports: &Ports, is_over: bool) -> WorkView {
    let mut works = ports.agents.works_of_demo().into_iter();
    let work = works.find(|work| work.phase.is_over() == is_over);
    work.expect("a work")
}

async fn proofs(ports: &Ports, work: &WorkView) -> ProofPage {
    let Content::Proofs(page) = look(ports, &Subject::Proofs(work.id)).await else {
        panic!("other content");
    };
    page
}

async fn pr(ports: &Ports, work: &WorkView) -> Pr {
    let prs = github(ports).await.prs.into_iter();
    let mut its = prs.filter(|pr| Some(&pr.id) == work.pr.as_ref());
    its.next().expect("a pull request")
}

async fn saved(ports: &Ports) -> AsideList {
    let Content::PutAside(list) = look(ports, &Subject::PutAside).await else {
        panic!("other content");
    };
    list
}

#[tokio::test]
async fn each_work_of_the_demo_has_a_story_and_a_page() {
    let ports = ports(now());
    let stories = jira(&ports).await.stories;
    let works = ports.agents.works_of_demo();
    assert_eq!(works.len(), 2);
    for work in works {
        assert!(stories.iter().any(|story| story.key == work.story));
        assert!(work.branch.starts_with(&work.story.0), "{}", work.branch);
        let Content::Work(page) = look(&ports, &Subject::Work(work.id)).await else {
            panic!("other content");
        };
        assert!(!page.steps.is_empty());
        let spent = page
            .steps
            .iter()
            .filter_map(|step| step.end.as_ref()?.spent);
        let all = spent.fold(Spent::default(), Spent::plus);
        assert_eq!(work.spent, all);
    }
}

#[tokio::test]
async fn the_proofs_of_the_demo_are_about_the_story_and_its_newest_commit() {
    let ports = ports(now());
    let work = work(&ports, false);
    let pr = pr(&ports, &work).await;
    assert_eq!((&pr.branch, &pr.id.repo), (&work.branch, &work.repo));
    let page = proofs(&ports, &work).await;
    assert_eq!(page.commit, Some(pr.head));
    let stories = jira(&ports).await.stories;
    let story = stories.iter().find(|story| story.key == work.story);

    let criteria = page.criteria.expect("they are known");
    let texts: Vec<_> = criteria.iter().map(|proof| proof.text.clone()).collect();
    assert_eq!(texts, story.expect("its story").criteria);
    for proof in &criteria {
        assert_eq!(proof.criterion, CriterionId::of(&proof.text));
        assert!(proof.check.is_some());
    }
    let has = |state: fn(&ProofState) -> bool| criteria.iter().any(|proof| state(&proof.state));
    assert!(has(ProofState::holds));
    assert!(has(|state| matches!(state, ProofState::Missing(_))));
}

#[tokio::test]
async fn each_proof_of_the_demo_that_opens_a_file_leads_to_its_line() {
    let ports = ports(now());
    let work = work(&ports, false);
    let pr = pr(&ports, &work).await;
    let Content::Changes(changes) = look(&ports, &Subject::Changes(pr.id.clone())).await else {
        panic!("other content");
    };
    let mut opened = 0;
    for proof in proofs(&ports, &work).await.criteria.expect("criteria") {
        let at = Subject::Proof(work.id, proof.criterion.clone());
        if proof.opens != Some(Opens::File) {
            assert!(ports.github.look(&at).await.is_err());
            continue;
        }
        let Content::Proof(file) = look(&ports, &at).await else {
            panic!("other content");
        };
        assert_eq!(file.commit, pr.head);
        let line = file.line.expect("a line");
        let text = &file.lines[(line - file.before - 1) as usize];
        match proof.target.expect("a target") {
            Target::Test { path, name } => {
                assert_eq!(path, file.path);
                assert!(text.contains(&name), "{text}");
            }
            Target::Change { path, line: named } => {
                assert_eq!((&path, named), (&file.path, line));
            }
            Target::Check { .. } => panic!("a check has no file"),
        }
        assert!(is_added(&changes, &file, line), "{text}");
        opened += 1;
    }
    assert!(opened > 1);
}

fn is_added(changes: &Changes, file: &ProofFile, line: u32) -> bool {
    let mut files = changes.files.iter().filter(|x| x.path == file.path);
    let ChangeBody::Rows(hunks) = &files.next().expect("a changed file").body else {
        panic!("no lines");
    };
    let mut rows = hunks.iter().flat_map(|hunk| &hunk.lines);
    rows.any(|row| row.kind == RowKind::Added && row.new == Some(line))
}

#[tokio::test]
async fn a_merge_waits_in_the_work_folder_that_the_user_has_dropped() {
    let ports = ports(now());
    let work = work(&ports, true);
    assert_eq!(work.phase, Phase::Dropped);
    assert!(work.has_begun);
    let at = |branch: &str| {
        Subject::HalfMerge(MergeAt {
            repo: work.repo.clone(),
            branch: branch.into(),
        })
    };

    let Content::HalfMerge(Some(folder)) = look(&ports, &at(&work.branch)).await else {
        panic!("other content");
    };

    let merge = folder.waiting.expect("a merge");
    assert!(!merge.files.is_empty());
    assert_eq!(merge.in_the_way, None);
    let changed = Subject::FolderChanges(FolderOwner::Work(work.id));
    let Content::FolderChanges(Some(found)) = look(&ports, &changed).await else {
        panic!("other content");
    };
    assert_eq!((&found.repo, &found.branch), (&work.repo, &work.branch));
    let files = found.changes.files.iter().map(|file| &file.path);
    assert!(files.eq(&merge.files.first));
    // The marks name both commits, as Git writes them there.
    let ChangeBody::Rows(hunks) = &found.changes.files[0].body else {
        panic!("no lines");
    };
    let rows = hunks.iter().flat_map(|hunk| &hunk.lines);
    let texts: Vec<_> = rows.map(|row| row.text.clone()).collect();
    let its = pr(&ports, &work).await;
    assert!(
        texts.contains(&format!("<<<<<<< {}", its.head.0)),
        "{texts:?}"
    );
    assert!(
        texts.contains(&format!(">>>>>>> {}", found.from.0)),
        "{texts:?}"
    );
    let nothing = look(&ports, &at("main")).await;
    assert_eq!(nothing, Content::HalfMerge(None));
}

#[tokio::test]
async fn the_demo_has_saved_work_that_would_be_lost() {
    let ports = ports(now());
    let list = saved(&ports).await;
    let mut before = None;
    for entry in &list.entries {
        assert!(before.is_none_or(|before| before > entry.since));
        before = Some(entry.since);
        assert!(entry.stays_until.is_none_or(|end| end > now()));
        assert!(entry.story.is_some());
        let at = Subject::OnlyAside(entry.id.clone());
        let Content::OnlyAside(only) = look(&ports, &at).await else {
            panic!("other content");
        };
        assert!(!only.is_empty());
    }
    assert!(list.entries.len() > 1);
}

#[tokio::test]
async fn what_the_demo_does_not_have_is_refused() {
    let ports = ports(now());
    let unknown = WorkId(Uuid::nil());
    let work = work(&ports, false);
    let first = saved(&ports).await.entries.remove(0);
    let folder = "gone".into();
    for at in [
        Subject::Work(unknown),
        Subject::Proofs(unknown),
        Subject::Proof(unknown, CriterionId::of("Retry up to 5 times")),
        Subject::Proof(work.id, CriterionId::of("Something else")),
        Subject::OnlyAside(AsideId { folder, ..first.id }),
    ] {
        let answer = ports.github.look(&at).await;
        assert!(matches!(answer, Err(PortError::Refused(_))), "{answer:?}");
    }
}

/// cruisectl merges the main branch only after GitHub has said that a pull request is in conflict.
#[tokio::test]
async fn the_dropped_work_of_the_demo_had_a_pull_request_that_was_closed() {
    let ports = ports(now());
    let work = work(&ports, true);
    let its = pr(&ports, &work).await;
    assert_eq!(
        (&its.branch, &its.story),
        (&work.branch, &Some(work.story.clone()))
    );
    let PrState::Closed(closed) = its.state else {
        panic!("{:?}", its.state);
    };
    assert!(closed > work.since);
    let Content::Work(page) = look(&ports, &Subject::Work(work.id)).await else {
        panic!("other content");
    };
    let place = |step: Step| page.steps.iter().position(|past| past.step == step);
    assert!(place(Step::Open).expect("opened") < place(Step::MergeMain).expect("merged"));
    let last = page.steps.last().and_then(|step| step.end.as_ref());
    assert!(matches!(last.map(|end| &end.how), Some(HowEnded::Found(_))));
    let changes = look(&ports, &Subject::Changes(its.id)).await;
    assert!(matches!(changes, Content::Changes(_)), "{changes:?}");
}
