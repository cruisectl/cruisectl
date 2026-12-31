//! Each kind of question beside the names of its answers. With "Yes" and "No", none of them
//! could be wrong. Now somebody could approve what they wanted to refuse.

use std::collections::HashMap;
use std::path::PathBuf;

use uuid::Uuid;

use super::super::super::new_story::Yes;
use super::super::super::posts::PostYes;
use super::super::super::put_aside::AsideWish;
use super::super::super::{Leaving, sprints};
use super::super::{Answer, Question, Running, SecretsIn, ToShow, Unsaved};
use crate::domain::fixtures::lena;
use crate::domain::half_merge::{MergeAt, MergeEnd};
use crate::domain::samples::{
    self, deeds, doubt, errand, snapshot_of_deeds, sprint_facts, work_requests,
};
use crate::domain::work::{UserWish, WorkRequest};
use crate::domain::{
    Action, Ask, Deed, NotesOf, PostKind, PostNotice, PostRequest, SprintContents, SprintReport,
    SprintRequest, StatusId, StoryForm, StoryInput, StoryKey, StoryPage, StoryRequest,
    question_about,
};
use crate::ui::app::deeds::Asked;
use crate::ui::app::pasted::Texts;
use crate::ui::forms::tell_session::Giving;
use crate::ui::saving::{FileAbout, NewFile};
use crate::ui::screens::half_merge::MergeWish;

fn id() -> Uuid {
    Uuid::from_u128(7)
}

fn key(key: &str) -> StoryKey {
    StoryKey(key.into())
}

/// The sentence that asks, and the answers in their order on the screen.
fn row(question: &Question) -> String {
    let text = question.paragraphs.join(" ");
    let asks = text.rfind('?').map_or(text.len(), |end| end + 1);
    let sentence = text[..asks].rsplit_once(". ");
    let sentence = sentence.map_or(&text[..asks], |(_, last)| last).trim();
    let answers = question.all_replies().map(|(_, reply)| reply.what);
    let answers: Vec<_> = answers.collect();
    format!("{sentence}\n    {}", answers.join(" | "))
}

fn rows(questions: impl IntoIterator<Item = Question>) -> String {
    let rows: Vec<_> = questions.into_iter().map(|one| row(&one)).collect();
    rows.join("\n")
}

/// Those that the samples don't have.
fn more_deeds() -> Vec<Deed> {
    let other_way = |mut deed: Deed| {
        match &mut deed {
            Deed::Resolve { resolved: it, .. }
            | Deed::Cancel { force: it, .. }
            | Deed::Open { draft: it, .. } => *it = !*it,
            Deed::Merge { method, .. } => *method = None,
            _ => return None,
        }
        Some(deed)
    };
    deeds().into_iter().filter_map(other_way).collect()
}

/// For some, the user types a word instead.
#[test]
fn each_question_about_github_names_its_answers() {
    let snapshot = snapshot_of_deeds(|pr| pr);
    let mut all: Vec<String> = Vec::new();
    for deed in deeds().into_iter().chain(more_deeds()) {
        let shown = match question_about(&deed.clone().into(), &snapshot) {
            None => continue,
            Some(Ask::Word { question, word }) => {
                let first = question.lines().next().unwrap_or_default();
                format!("{first}\n    types {word}")
            }
            Some(Ask::Yes(text)) => {
                let asked = Asked {
                    id: 1,
                    me: None,
                    errand: deed.into(),
                    is_agreed: false,
                };
                row(&Question::deed(&text, asked))
            }
        };
        if !all.contains(&shown) {
            all.push(shown);
        }
    }
    insta::assert_snapshot!(all.join("\n"), @r#"
    Post this comment on shop/pay#12 "Add card form"?
        Not now | Post
    Post this answer on shop/pay#12 "Add card form"?
        Not now | Post
    Resolve this conversation on shop/pay#12 "Add card form"?
        Not now | Resolve
    Approve shop/pay#12 "Add card form" at a1b2c3 with 2 notes?
        Not now | Approve
    Request changes on shop/pay#12 "Add card form" at a1b2c3 with 2 notes?
        Not now | Request changes
    Send this review of shop/pay#12 "Add card form" at a1b2c3 with 2 notes?
        Not now | Send the review
    Open a draft in shop/pay, from "feat/card" into "main"?
        Not now | Open the draft
    Ask "lena" to review shop/pay#12 "Add card form" at a1b2c3?
        Not now | Ask for a review
    Change our part of the description of shop/pay#12 "Add card form"?
        Not now | Change the description
    Change the title of shop/pay#12 "Add card form" to "feat: add card form"?
        Not now | Change the title
    Merge shop/pay#12 "Add card form" at a1b2c3 into "main" as one commit?
        Not now | Merge
    Delete the branch "feat/card" of shop/pay#12 "Add card form" at a1b2c3?
        Not now | Delete the branch
    Ask Copilot to review shop/pay#12 "Add card form" at a1b2c3?
        Not now | Ask Copilot
    Turn shop/pay#12 "Add card form" back into a draft?
        Not now | Turn it into a draft
    Send shop/pay#12 "Add card form" at a1b2c3 to the team?
        Not now | Send to the team
    Cancel "deploy" in shop/pay on "main" (run 7, attempt 2) at c0?
        Not now | Cancel the run
    Start the workflow 3 in shop/pay on "main"?
        Not now | Start the workflow
    Run all jobs of "deploy" in shop/pay on "main" (run 7, attempt 2) again?
        Not now | Run again
    Run the failed jobs of "deploy" in shop/pay on "main" (run 7, attempt 2) again?
        Not now | Run again
    Run this job and those that need it of "deploy" in shop/pay on "main" (run 7, attempt 2) again?
        Not now | Run again
    Let "deploy" in shop/pay on "main" (run 7, attempt 2) at a1b2c3 go to "production"? Type production to go on.
        types production
    Reject "production" for "deploy" in shop/pay on "main" (run 7, attempt 2) at a1b2c3?
        Not now | Reject
    Reopen this conversation on shop/pay#12 "Add card form"?
        Not now | Reopen
    Open a pull request in shop/pay, from "feat/card" into "main"?
        Not now | Open the pull request
    Put shop/pay#12 "Add card form" at a1b2c3 into the merge queue of "main"?
        Not now | Put into the queue
    Force "deploy" in shop/pay on "main" (run 7, attempt 2) at c0 to end?
        Not now | Force it to end
    "#);
}

/// The words of the questions in `src/ui/app/works.rs`. The others are answered in a form, or
/// need no answer.
fn asks_a_work(wish: &UserWish) -> Option<&'static str> {
    match wish {
        UserWish::Go => Some("Go on?"),
        UserWish::GoAs(_) => Some("From now on, it acts as Lena. Go on as Lena?"),
        UserWish::CheckAgain => Some("Check the story again?"),
        UserWish::TakeOver => Some("Take over PAY-142 in shop/pay?"),
        UserWish::HandBack => Some("Hand PAY-142 in shop/pay back?"),
        UserWish::AskCopilot => Some("Ask Copilot for a review again?"),
        UserWish::WithoutCopilot => Some("Go on without Copilot?"),
        UserWish::Pick(_) => Some("Give this comment to the agent?"),
        UserWish::Drop => Some("Drop PAY-142 in shop/pay?"),
        UserWish::Forget { .. } => Some("Forget the work on PAY-142 in shop/pay?"),
        UserWish::Pause
        | UserWish::Accept { .. }
        | UserWish::Decide { .. }
        | UserWish::LeaveRest(_)
        | UserWish::DecideLoss { .. }
        | UserWish::SetCheck { .. }
        | UserWish::Undo
        | UserWish::SendBack(_)
        | UserWish::SendNotes { .. } => None,
    }
}

#[test]
fn each_question_about_a_work_names_its_answers() {
    let asked = |request: WorkRequest| {
        let text = match &request {
            WorkRequest::Tell { what, .. } => asks_a_work(what)?,
            WorkRequest::PutAway(away) if away.noticed.is_empty() => {
                "Hide that it isn't known what was noticed there?"
            }
            WorkRequest::PutAway(_) => "Delete this for good?",
            WorkRequest::Start(_) | WorkRequest::Move { .. } => return None,
        };
        let yes = Answer::Tell(Box::new(request));
        Some(Question::new(vec![text.into()], yes))
    };
    let nothing_noticed = work_requests()
        .into_iter()
        .filter_map(|request| match request {
            WorkRequest::PutAway(mut away) => {
                away.noticed.clear();
                Some(WorkRequest::PutAway(away))
            }
            _ => None,
        });
    let all = work_requests().into_iter().chain(nothing_noticed);
    insta::assert_snapshot!(rows(all.filter_map(asked)), @r#"
    Go on?
        Not now | Go on
    Go on as Lena?
        Not now | Go on
    Forget the work on PAY-142 in shop/pay?
        Keep it | Forget the work
    Take over PAY-142 in shop/pay?
        Not now | Take over
    Hand PAY-142 in shop/pay back?
        Not now | Hand back
    Ask Copilot for a review again?
        Not now | Ask Copilot
    Go on without Copilot?
        Not now | Go on without it
    Give this comment to the agent?
        Not now | Give to the agent
    Drop PAY-142 in shop/pay?
        Keep it | Drop the work
    Check the story again?
        Not now | Check again
    Delete this for good?
        Keep it | Delete
    Hide that it isn't known what was noticed there?
        Keep it | Hide it
    "#);
}

/// The words come from the engine, apart from those of the form itself.
fn asks_about_a_story(yes: &Yes) -> &'static str {
    match yes {
        Yes::Agree => "It has no description. Create the story anyway?",
        Yes::Confirm { edits: false } => "The whole team sees it at once. Create it?",
        Yes::Confirm { edits: true } => "Replace this with yours?",
        Yes::ThrowAway => "Throw this story away?",
        Yes::CreateAnyway(_) => "Jira may have this story by now. Create it again?",
        Yes::Send(request) => match **request {
            StoryRequest::Drop { .. } => "Nobody else has this text. Throw it away?",
            _ => "Open the story to see the rest. Call it ready as it is now?",
        },
        Yes::UseText => "Use what it saved?",
        Yes::EditAgain(_) => "Edit the story again to put something back?",
        Yes::GoOn => "What isn't saved yet is still in the form.",
        Yes::LetAi(_) => "May Claude Code write stories for PAY?",
        Yes::CheckStories(_) => "Check 5 stories with Claude Code?",
        Yes::TakeBack(_) => "Delete PAY-170 in Jira?",
        Yes::SaveImproved(..) => "Save this in Jira?",
    }
}

fn empty_page() -> StoryPage {
    let form = StoryForm {
        project: "PAY".into(),
        projects: Vec::new(),
        kinds: Vec::new(),
        kind: "Story".into(),
        fields: Vec::new(),
        cannot: Vec::new(),
        text: None,
        has_estimate: false,
        is_public: false,
        notes: Vec::new(),
    };
    StoryPage {
        id: id(),
        version: id(),
        form,
        input: StoryInput::default(),
        notes: Vec::new(),
        found: None,
        edit: None,
        is_kept: false,
        noticed: None,
    }
}

#[test]
fn each_question_about_a_story_names_its_answers() {
    let drop = StoryRequest::Drop {
        id: id(),
        seen: None,
        known: None,
        texts: Vec::new(),
    };
    let ready = StoryRequest::SayReady {
        key: key("PAY-142"),
        is_ready: true,
        seen: None,
    };
    let all = [
        Yes::Agree,
        Yes::Confirm { edits: false },
        Yes::Confirm { edits: true },
        Yes::ThrowAway,
        Yes::CreateAnyway(id()),
        Yes::Send(Box::new(drop)),
        Yes::Send(Box::new(ready)),
        Yes::UseText,
        Yes::EditAgain(key("PAY-142")),
        Yes::GoOn,
        Yes::LetAi(1),
        Yes::CheckStories(1),
        Yes::TakeBack(id()),
        Yes::SaveImproved(None, Box::new(empty_page())),
    ];
    let asked = all.map(|yes| {
        let has_notice = matches!(yes, Yes::EditAgain(_) | Yes::GoOn);
        let question = Question::story(asks_about_a_story(&yes), yes);
        if has_notice {
            question.with_notice(ToShow::Replaced(id()))
        } else {
            question
        }
    });
    insta::assert_snapshot!(rows(asked), @r#"
    Create the story anyway?
        Not now | Create the story
    Create it?
        Not now | Create the story
    Replace this with yours?
        Not now | Save mine
    Throw this story away?
        Keep it | Throw away
    Create it again?
        Not now | Create the story
    Throw it away?
        Keep it | Throw away
    Call it ready as it is now?
        Not now | Call it ready
    Use what it saved?
        Not now | Use it
    Edit the story again to put something back?
        Close | Edit the story
    What isn't saved yet is still in the form.
        Back to the form
    May Claude Code write stories for PAY?
        Not now | Allow it
    Check 5 stories with Claude Code?
        Not now | Allow the checks
    Delete PAY-170 in Jira?
        Keep it | Delete the story
    Save this in Jira?
        Not now | Save
    "#);
}

fn asks_about_a_comment(yes: &PostYes) -> &'static str {
    match yes {
        PostYes::Send(_, PostKind::Comment) => "Send this comment to PAY-142?",
        PostYes::Send(_, PostKind::Reply(_)) => "Send this answer to Lena on PAY-142?",
        PostYes::Send(_, PostKind::Edit(_)) => "Change your comment on PAY-142?",
        PostYes::Send(_, PostKind::Time) => "Log 2h on PAY-142, from Mon 9:00 on?",
        PostYes::ThrowAway => "Throw this text away?",
        PostYes::Drop(_) => "Nobody else has this text. Throw it away?",
        PostYes::TakeOut(_) => "Take it out of the report?",
        PostYes::UseText => "Use what it saved?",
        PostYes::Look(_) => "Open the story in your browser?",
    }
}

#[test]
fn each_question_about_a_comment_names_its_answers() {
    let kinds = [
        PostKind::Comment,
        PostKind::Reply("10".into()),
        PostKind::Edit("10".into()),
        PostKind::Time,
    ];
    let notice = PostNotice {
        id: id(),
        key: key("PAY-142"),
        comment: None,
        text: String::new(),
    };
    let others = [
        PostYes::ThrowAway,
        PostYes::Drop(Box::new(PostRequest::Shown { id: id() })),
        PostYes::TakeOut(id()),
        PostYes::UseText,
        PostYes::Look(Box::new(notice)),
    ];
    let all = kinds.map(|kind| PostYes::Send(id(), kind));
    let asked = all.into_iter().chain(others).map(|yes| {
        let has_notice = matches!(yes, PostYes::Look(_));
        let question = Question::post(asks_about_a_comment(&yes), yes);
        if has_notice {
            question.with_notice(ToShow::Readers(id()))
        } else {
            question
        }
    });
    insta::assert_snapshot!(rows(asked), @r#"
    Send this comment to PAY-142?
        Not now | Send
    Send this answer to Lena on PAY-142?
        Not now | Send
    Change your comment on PAY-142?
        Not now | Change the comment
    Log 2h on PAY-142, from Mon 9:00 on?
        Not now | Log the time
    Throw this text away?
        Keep it | Throw away
    Throw it away?
        Keep it | Throw away
    Take it out of the report?
        Keep it | Take out
    Use what it saved?
        Not now | Use it
    Open the story in your browser?
        Close | Open the browser
    "#);
}

fn about_moves() -> Vec<Question> {
    let act = |text: &str, action| Question::action(text, 1, action);
    let to_backlog = |keys: &[&str]| Action::SetSprint {
        keys: keys.iter().map(|one| key(one)).collect(),
        sprint: None,
    };
    let undo = Action::Undo {
        change: 1,
        via: None,
        fields: Vec::new(),
    };
    let done = Action::move_story(key("PAY-129"), StatusId("3".into()));
    let rank = Action::Rank {
        key: key("PAY-129"),
        before: None,
    };
    let merged = vec!["Move the story from “Review” to “Done”?".into()];
    vec![
        act("PAY-129 is Lena's story. Move it anyway?", done.clone()),
        act("PAY-129 is Lena's story. Move it anyway?", rank),
        act("Move PAY-3 to the backlog?", to_backlog(&["PAY-3"])),
        act(
            "PAY-3 and PAY-4 are stories of others. Move them anyway?",
            to_backlog(&["PAY-3", "PAY-4"]),
        ),
        act("Somebody else moved it since. Undo it anyway?", undo),
        Question::new(merged, Answer::Move(Box::new(done))),
    ]
}

fn about_sprints() -> Vec<Question> {
    let report = SprintReport::new(SprintContents {
        sprint: sprint_facts(),
        items: Vec::new(),
    });
    let start = SprintRequest::BeforeStart { sprint: 1 };
    let ask = |text: &str, yes| Question::sprint(&[text.to_owned()], yes);
    vec![
        ask("Go on?", sprints::Yes::GoOn(Box::new(report))),
        ask("Look at the sprint again?", sprints::Yes::Look(1)),
        ask("Start it?", sprints::Yes::Start(Box::new(start))),
    ]
}

fn about_programs() -> Vec<Question> {
    let running = || Running::Count(1);
    let giving = Giving {
        session: id(),
        of: NotesOf::Pr(samples::pr_id()),
        notes: Vec::new(),
        given: HashMap::new(),
    };
    let give = Answer::Give(Box::new(giving), None);
    let stop = Answer::Stop(id(), Unsaved::NotAsked);
    let command = Answer::Command("claude".into());
    let link = Question::link("https://example.com/a".into());
    vec![
        Question::shutdown(running(), None),
        Question::restart("0.0.1"),
        Question::replace("0.0.1", &running(), None),
        Question::paste(Texts::new("ls", vec![id()]), &["Shell".into()]),
        Question::new(vec!["Paste this into Claude Code?".into()], give),
        Question::copy(id(), "Shell", "ls".into()),
        link.expect("an address"),
        Question::new(vec!["Stop Shell?".into()], stop),
        Question::new(vec!["Copy this command?".into()], command),
        Question::leave("A text is on its way.", Leaving::ForGood),
        Question::leave("A text is on its way.", Leaving::ForSetup),
    ]
}

fn about_what_is_there() -> Vec<Question> {
    let file = NewFile {
        path: PathBuf::from("/tmp/report.md"),
        text: String::new(),
        about: FileAbout::Report {
            for_client: false,
            hours: Vec::new(),
        },
        replaces: false,
    };
    let end = |how| {
        let at = MergeAt {
            repo: "shop/pay".into(),
            branch: "feat/PAY-142".into(),
        };
        Answer::EndMerge(Box::new(MergeWish {
            at,
            path: "/work/feat-PAY-142".into(),
            commits: 0,
            how,
        }))
    };
    let undo = "Undo the merge in feat/PAY-142 in shop/pay?";
    let sorted = "Count the merge in feat/PAY-142 in shop/pay as sorted out?";
    let rescued = "Somebody wrote to files in feat/PAY-142 in shop/pay meanwhile.";
    let tell = work_requests().swap_remove(0);
    let aside = |deletes| Answer::Aside(Box::new(AsideWish::sample(deletes)));
    vec![
        Question::replace_file(file, None),
        Question::write_anew(),
        Question::new(vec!["Ask it anyway?".into()], Answer::SplitAnew(Vec::new())),
        Question::other_login(lena(), errand()),
        Question::drop_text(),
        Question::drop_unkept("Throw your text away?"),
        Question::with_secrets(SecretsIn::Text, Answer::TellAsItIs(Box::new(tell))),
        Question::with_secrets(SecretsIn::Notes, Answer::StartAsItIs(None)),
        Question::unguarded("Stay beside it.".into()),
        Question::new(vec!["Put back feat/PAY-142?".into()], aside(false)),
        Question::new(vec!["Delete feat/PAY-142 for good?".into()], aside(true)),
        Question::new(vec![undo.into()], end(MergeEnd::Undo)),
        Question::new(vec![sorted.into()], end(MergeEnd::Forget(None))),
        Question::new(vec![rescued.into()], Answer::Known),
        Question::seen(doubt()),
    ]
}

/// A new kind doesn't compile before it has a row here, and it needs one in its group too.
fn group(answer: &Answer) -> &'static str {
    match answer {
        Answer::Act(..) | Answer::Move(_) => "moves",
        Answer::Sprint(_) => "sprints",
        Answer::Shutdown(_)
        | Answer::Restart
        | Answer::Replace
        | Answer::Paste(_)
        | Answer::Give(..)
        | Answer::Copy(..)
        | Answer::Link(_)
        | Answer::Stop(..)
        | Answer::Command(_)
        | Answer::Leave(_) => "programs",
        Answer::ReplaceFile(_)
        | Answer::WriteAnew
        | Answer::SplitAnew(_)
        | Answer::OtherLogin(_)
        | Answer::DropText
        | Answer::DropWords
        | Answer::TellAsItIs(_)
        | Answer::StartAsItIs(_)
        | Answer::StartUnguarded(_)
        | Answer::Aside(_)
        | Answer::EndMerge(_)
        | Answer::Known
        | Answer::Seen(_) => "what is there",
        // They have tables of their own.
        Answer::Deed(_) | Answer::Tell(_) | Answer::Story(_) | Answer::Post(_) => "others",
    }
}

#[test]
fn each_other_question_names_its_answers() {
    let groups = [
        ("moves", about_moves()),
        ("sprints", about_sprints()),
        ("programs", about_programs()),
        ("what is there", about_what_is_there()),
    ];
    for (name, questions) in &groups {
        for question in questions {
            assert_eq!(group(&question.yes), *name, "{question:?}");
        }
    }
    let all = groups.into_iter().flat_map(|(_, questions)| questions);
    insta::assert_snapshot!(rows(all), @r#"
    Move it anyway?
        Not now | Move the story
    Move it anyway?
        Not now | Move the story
    Move PAY-3 to the backlog?
        Not now | Move the story
    Move them anyway?
        Not now | Move the stories
    Undo it anyway?
        Not now | Undo | Skip
    Move the story from “Review” to “Done”?
        Not now | Move the story
    Go on?
        Not now | Go on
    Look at the sprint again?
        Not now | Look again
    Start it?
        Not now | Start the sprint
    Stop the engine?
        Not now | Stop the engine
    Restart it?
        Not now | Restart
    Restart it?
        Keep it and quit | Not now | Restart
    Paste 1 line into Shell?
        Don't paste | Paste
    Paste this into Claude Code?
        Not now | Paste
    May Shell put texts into your clipboard until it ends?
        Don't allow | Allow
    Open a page of example.com in the browser?
        Not now | Open the browser
    Stop Shell?
        Not now | Stop
    Copy this command?
        Not now | Copy
    Quit anyway?
        Not now | Quit
    Open the setup anyway?
        Not now | Open the setup
    Replace it?
        Keep it | Replace
    Let an AI write it anew, without your changes?
        Keep it | Write it anew
    Ask it anyway?
        Keep my changes | Ask the AI anew
    Go on with this login?
        Not now | Go on
    Throw your text away?
        Keep it | Throw away
    Throw your text away?
        Keep it | Throw away
    Send it to the agent anyway?
        Not now | Send anyway
    Send your notes anyway?
        Not now | Send anyway
    Put back feat/PAY-142?
        Not now | Put back
    Delete feat/PAY-142 for good?
        Keep it | Delete
    Undo the merge in feat/PAY-142 in shop/pay?
        Not now | Undo the merge
    Count the merge in feat/PAY-142 in shop/pay as sorted out?
        Not now | Count as sorted out
    Somebody wrote to files in feat/PAY-142 in shop/pay meanwhile.
        I have read it
    Is it there?
        Not now | It is there | It isn't there
    "#);
}
