//! Guards the format of the messages between different versions.

#[path = "agent_sample_tests.rs"]
mod agent;
#[path = "post_sample_tests.rs"]
mod post;
#[path = "sprint_sample_tests.rs"]
mod sprint;
#[path = "terminal_sample_tests.rs"]
mod terminal;

use serde_json::{Value, json};
use uuid::Uuid;

use super::*;
use crate::domain::noticed::{NoticedId, NoticedPart};
use crate::domain::put_aside::AsideKind;
use crate::domain::replies::{Proposed, PutReplyAway};
use crate::domain::report::{Detail, PageToTell, StoryToTell, ToldPage, ToldSentence};
use crate::domain::samples::*;
use crate::domain::slides::{SlideText, SlidesByAi};
use crate::domain::*;

const WHAT_TO_DO: &str = "The format of the messages changed, so other versions no longer \
    understand them. Replace src/protocol/sample.json with this, and PROTOCOL \
    changes by itself:";

/// Fails to compile when a variant is added. Then add it to the sample too.
fn check_that_the_sample_has_all_variants() {
    let _ = |request: StoryRequest, answer: StoryAnswer, stage: UnsavedStage, kind: FormKind| {
        match request {
            StoryRequest::Start { .. }
            | StoryRequest::FromNoticed { .. }
            | StoryRequest::ForGuide { .. }
            | StoryRequest::Kind { .. }
            | StoryRequest::Open { .. }
            | StoryRequest::Edit { .. }
            | StoryRequest::Keep { .. }
            | StoryRequest::Send { .. }
            | StoryRequest::LookAgain { .. }
            | StoryRequest::CreateAnyway { .. }
            | StoryRequest::Drop { .. }
            | StoryRequest::Shown { .. }
            | StoryRequest::SayReady { .. }
            | StoryRequest::Ai(_) => {}
        }
        match answer {
            StoryAnswer::Partly { .. }
            | StoryAnswer::Page(_)
            | StoryAnswer::Kept { .. }
            | StoryAnswer::NeedsAgreement(_)
            | StoryAnswer::NeedsConfirmation(_)
            | StoryAnswer::WouldLose { .. }
            | StoryAnswer::HasChanged { .. }
            | StoryAnswer::NeedsAiConsent { .. }
            | StoryAnswer::NeedsChecks { .. }
            | StoryAnswer::Stays(_)
            | StoryAnswer::AiEnded(_)
            | StoryAnswer::Ideas(_)
            | StoryAnswer::Told(_)
            | StoryAnswer::Slides(_)
            | StoryAnswer::Improved { .. }
            | StoryAnswer::NotSent { .. }
            | StoryAnswer::Done(_)
            | StoryAnswer::Replaced(_)
            | StoryAnswer::Failed(_) => {}
        }
        match stage {
            UnsavedStage::Writing
            | UnsavedStage::AiWrites(_)
            | UnsavedStage::AiStopped(_)
            | UnsavedStage::Saving
            | UnsavedStage::Unclear
            | UnsavedStage::NotFound
            | UnsavedStage::Refused(_)
            | UnsavedStage::Created(_) => {}
        }
        match kind {
            FormKind::Text
            | FormKind::LongText
            | FormKind::Number
            | FormKind::Date
            | FormKind::One(_)
            | FormKind::Many(_)
            | FormKind::Person(_)
            | FormKind::Labels
            | FormKind::Names
            | FormKind::Parent => {}
        }
    };
    let _ = |action: Action, outcome: ActionOutcome, block: Block, item: MadeItem| {
        match block {
            Block::Paragraph(_)
            | Block::Heading(..)
            | Block::Item { .. }
            | Block::Code { .. }
            | Block::Quote(_)
            | Block::Table(_)
            | Block::Expand { .. }
            | Block::Panel { .. }
            | Block::Rule
            | Block::Unknown(_)
            | Block::Label(_) => {}
        }
        match action {
            Action::MoveStory { .. }
            | Action::Rank { .. }
            | Action::SetSprint { .. }
            | Action::Undo { .. }
            | Action::SkipUndo => {}
        }
        match item {
            MadeItem::Pr(_) | MadeItem::Run { .. } | MadeItem::Comment { .. } => {}
        }
        match outcome {
            ActionOutcome::Done(_)
            | ActionOutcome::Replaced { .. }
            | ActionOutcome::Failed(_)
            | ActionOutcome::NeedsConfirmation(_)
            | ActionOutcome::Made { .. }
            | ActionOutcome::Taken { .. }
            | ActionOutcome::NeedsTyped { .. }
            | ActionOutcome::Choose { .. }
            | ActionOutcome::NeedsFields(_)
            | ActionOutcome::Busy(_) => {}
        }
    };
}

fn check_that_the_sample_has_all_ai_requests() {
    let _ = |request: AiRequest| match request {
        AiRequest::Write { .. }
        | AiRequest::Check { .. }
        | AiRequest::CountChecks { .. }
        | AiRequest::CheckMany { .. }
        | AiRequest::StopChecks
        | AiRequest::Improve { .. }
        | AiRequest::Hints { .. }
        | AiRequest::Replies { .. }
        | AiRequest::Split { .. }
        | AiRequest::Rules { .. }
        | AiRequest::DeclineRule { .. }
        | AiRequest::TakeBackRule { .. }
        | AiRequest::Report { .. }
        | AiRequest::Slides { .. }
        | AiRequest::Suggest { .. }
        | AiRequest::PutAway(_)
        | AiRequest::PutReplyAway(_)
        | AiRequest::ChangeSplit(_)
        | AiRequest::Reject { .. }
        | AiRequest::Restore { .. }
        | AiRequest::Stop { .. }
        | AiRequest::TakeBack { .. } => {}
    };
}

fn check_that_the_sample_has_all_drafts() {
    let _ = |draft: DraftRequest| match draft {
        DraftRequest::Read(_)
        | DraftRequest::Note { .. }
        | DraftRequest::Move { .. }
        | DraftRequest::Give { .. }
        | DraftRequest::Forget { .. }
        | DraftRequest::KeepText { .. }
        | DraftRequest::DropText(_) => {}
    };
}

fn snapshot() -> Snapshot {
    let undo = LogEntry {
        undoes: sent_entry().id,
        ..log()[0].clone()
    };
    Snapshot {
        revision: 3,
        demo: true,
        account: Some(account()),
        service: StoryService::Jira,
        me: alex(),
        board: BoardKind::Columns,
        sprints: vec![sprint()],
        columns: vec![
            column("To Do", &["To Do"]),
            column("Closed", &["Done", "Released"]),
        ],
        stories: stories(),
        unsaved: unsaved(),
        edits: edits(),
        posts: post::unsent(),
        elsewhere: 1,
        denied: [Right::Move, Right::Rank, Right::Plan, Right::Sprints]
            .map(|right| Denied {
                project: "PAY".into(),
                right,
            })
            .into(),
        github_me: Some(alex()),
        repos: repos(),
        prs: [prs(), vec![judged_pr()]].concat(),
        runs: runs(),
        sessions: sessions(),
        shells: vec![shell()],
        works: Some(work_views()),
        checks: Some(ChecksUnderWay { done: 1, all: 3 }),
        is_at_work: true,
        pending: vec![key()],
        putting_back: vec![key()],
        under_way: vec![ItemRef::Pr(pr_id()), ItemRef::Run(7), ItemRef::Story(key())],
        doubts: vec![doubt()],
        ended: vec![Ended {
            id: doubt().id,
            since: at(5),
            is_made: true,
        }],
        texts: vec![kept_text()],
        reviews: vec![
            review_draft(),
            folder_notes(),
            moved_notes(),
            notes_on_one_file(),
        ],
        last_looks: vec![last_look()],
        cancelled: vec![Cancelled {
            repo: "shop/pay".into(),
            run: 7,
            attempt: 2,
            at: at(5),
        }],
        log: [vec![undo, sent_entry(), entry_elsewhere()], log()].concat(),
        synced_at: Some(at(7)),
        problems: vec!["You're offline.".into()],
        pauses: [Some(at(8)), None].map(pause).into(),
        mute: Mute::On,
        is_cut: true,
    }
}

fn edits() -> Vec<UnsavedEdit> {
    let edit = |number: u32, stage| UnsavedEdit {
        story: IssueId(number.to_string()),
        key: StoryKey(format!("PAY-{number}")),
        title: "Pay by card".into(),
        stage,
        is_on_disk: number != 1,
    };
    vec![
        edit(1, EditStage::Writing),
        edit(2, EditStage::Saving),
        edit(3, EditStage::Unclear),
        edit(4, EditStage::Replaced),
    ]
}

fn unsaved() -> Vec<Unsaved> {
    let stages = [
        UnsavedStage::Writing,
        UnsavedStage::AiWrites("Claude Code".into()),
        UnsavedStage::AiStopped("No.".into()),
        UnsavedStage::Saving,
        UnsavedStage::Unclear,
        UnsavedStage::NotFound,
        UnsavedStage::Refused("No.".into()),
        UnsavedStage::Created(key()),
    ];
    let story = |stage| Unsaved {
        id: Uuid::from_u128(1),
        project: "PAY".into(),
        kind: "Story".into(),
        title: "Pay by card".into(),
        sprint: Some(1),
        estimate: Some(2.5),
        stage,
        is_on_disk: true,
        sought_until: Some(at(8)),
    };
    stages.map(story).into()
}

fn input() -> StoryInput {
    StoryInput {
        project: "PAY".into(),
        kind: "Story".into(),
        title: "Pay by card".into(),
        text: "## Why".into(),
        fields: [("labels".to_string(), json!(["cards"]))].into(),
        estimate: Some(2.5),
        sprint: Some(1),
    }
}

fn typing() -> Typing {
    Typing {
        seen: vec![Uuid::from_u128(2)],
        now: Uuid::from_u128(3),
        edited: vec![KnownText {
            file: Uuid::from_u128(4),
            version: 1,
        }],
        edits: Some(key()),
        noticed: Some(noticed_part()),
    }
}

fn noticed_part() -> NoticedPart {
    NoticedPart {
        notes: vec![NoticedId {
            step: Uuid::from_u128(5),
            nth: 0,
        }],
        stories: vec![key()],
    }
}

fn target() -> AiTarget {
    AiTarget {
        program: "opencode".into(),
        provider: Some("ollama".into()),
        services: vec!["https://ai.example.com (from baseURL)".into()],
        secrets: vec!["0a1b".into()],
    }
}

fn ai_requests() -> [AiRequest; 23] {
    let id = Uuid::from_u128(1);
    [
        AiRequest::Write {
            notes: vec![AiNote {
                id,
                text: "Pay by card".into(),
                epic: Some(StoryKey("PAY-9".into())),
            }],
            is_other_way: true,
            agreed: Some(target()),
        },
        AiRequest::Suggest {
            id,
            epic: Some(StoryKey("PAY-9".into())),
            agreed: Some(target()),
        },
        AiRequest::Check {
            id,
            story: key(),
            agreed: Some(target()),
        },
        AiRequest::CountChecks {
            id,
            of: ManyStories::Selected(vec![key()]),
        },
        AiRequest::CountChecks {
            id,
            of: ManyStories::Sprint(1),
        },
        AiRequest::CheckMany {
            id,
            stories: vec![key()],
            agreed: target(),
        },
        AiRequest::StopChecks,
        AiRequest::Improve {
            id,
            story: key(),
            note: Some("Shorter".into()),
            agreed: Some(target()),
        },
        AiRequest::Hints {
            id,
            pr: pr_id(),
            head: Sha("c0ffee".into()),
            agreed: Some(target()),
        },
        AiRequest::Replies {
            id,
            pr: pr_id(),
            agreed: Some(target()),
        },
        AiRequest::Split {
            id,
            pr: pr_id(),
            head: sha(),
            agreed: Some(target()),
            gives_up: Some(changed_split().said.parts),
        },
        AiRequest::Rules {
            id,
            repo: pr_id().repo,
            agreed: Some(target()),
        },
        AiRequest::DeclineRule {
            repo: pr_id().repo,
            rule: Box::new(repo_rules().declined.remove(0)),
        },
        AiRequest::TakeBackRule {
            repo: pr_id().repo,
            rule: Box::new(repo_rules().declined.remove(0)),
        },
        AiRequest::Report {
            id,
            page: Box::new(page_to_tell()),
            agreed: Some(target()),
        },
        AiRequest::Slides {
            id,
            goal: Some("Cards for everybody".into()),
            stories: vec![StoryKey("PAY-1".into())],
            agreed: Some(target()),
        },
        AiRequest::PutAway(Box::new(put_away())),
        AiRequest::PutReplyAway(Box::new(put_reply_away())),
        AiRequest::ChangeSplit(Box::new(split_change())),
        AiRequest::Reject {
            title: "Pay by card".into(),
        },
        AiRequest::Restore {
            title: "Pay by card".into(),
        },
        AiRequest::Stop { id },
        AiRequest::TakeBack {
            id,
            confirmed: true,
        },
    ]
}

fn put_away() -> PutAway {
    PutAway {
        pr: pr_id(),
        head: Sha("c0ffee".into()),
        place: hints_with_lines().said.places.remove(0),
        is_away: true,
    }
}

fn put_reply_away() -> PutReplyAway {
    PutReplyAway {
        pr: pr_id(),
        thread: ThreadId("PRRT_1".into()),
        what: Proposed::Reply("One call can fail.".into()),
        is_away: true,
    }
}

fn page_to_tell() -> PageToTell {
    let facts = report().facts;
    PageToTell {
        detail: Detail::ForClient,
        stories: vec![StoryToTell {
            story: facts.stories.into_iter().next(),
            items: facts.items,
        }],
        named: vec![key()],
        sure: vec![key()],
        is_unsure: true,
    }
}

fn story_requests() -> Vec<StoryRequest> {
    let id = Uuid::from_u128(1);
    let input = input();
    let requests = [
        StoryRequest::Start { sprint: Some(1) },
        StoryRequest::FromNoticed {
            noticed: vec![NoticedId { step: id, nth: 1 }],
        },
        StoryRequest::ForGuide {
            repo: "shop/web".into(),
        },
        StoryRequest::Kind {
            id,
            typing: typing(),
            input: input.clone(),
            kind: "Bug".into(),
        },
        StoryRequest::Open { id },
        StoryRequest::Edit { key: key() },
        StoryRequest::Keep {
            id,
            typing: typing(),
            input: input.clone(),
        },
        StoryRequest::Send {
            id,
            typing: typing(),
            input,
            agreed: true,
            confirmed: false,
        },
        StoryRequest::LookAgain { id },
        StoryRequest::CreateAnyway {
            id,
            confirmed: true,
        },
        StoryRequest::Drop {
            id,
            seen: Some(vec![id]),
            known: Some(KnownDraft {
                version: id,
                doubt: Some(DraftDoubt::Missing),
            }),
            texts: vec![KnownText {
                file: id,
                version: 1,
            }],
        },
        StoryRequest::Shown { notice: id },
        StoryRequest::SayReady {
            key: key(),
            is_ready: true,
            seen: Some(at(4)),
        },
    ];
    let ai = ai_requests().map(StoryRequest::Ai);
    requests.into_iter().chain(ai).collect()
}

fn notice() -> Notice {
    Notice {
        id: Uuid::from_u128(1),
        text: "Somebody saved this too.".into(),
    }
}

fn ideas() -> AiIdeas {
    AiIdeas {
        epic: Some(StoryKey("PAY-9".into())),
        creates: true,
        remark: Some("The backlog couldn't be read.".into()),
        ideas: vec![AiIdea {
            title: "Pay by invoice".into(),
            benefit: "Shops get paid.".into(),
            gap: "There is no invoice.".into(),
            nearest: Some(key()),
            similar: Some("PAY-1 Pay".into()),
            questions: vec!["Still empty: Why.".into()],
        }],
    }
}

fn needs_checks() -> StoryAnswer {
    StoryAnswer::NeedsChecks {
        question: "Check 1 story?".into(),
        target: Box::new(target()),
        stories: vec![key()],
    }
}

fn story_form() -> StoryForm {
    let options = || {
        vec![Choice {
            via: "1".into(),
            label: "Cards".into(),
        }]
    };
    let kinds = [
        FormKind::Text,
        FormKind::LongText,
        FormKind::Number,
        FormKind::Date,
        FormKind::One(options()),
        FormKind::Many(options()),
        FormKind::Person(options()),
        FormKind::Labels,
        FormKind::Names,
        FormKind::Parent,
    ];
    let field = |kind| FormField {
        id: "customfield_1".into(),
        name: "Team".into(),
        kind,
        is_required: true,
    };
    StoryForm {
        projects: vec!["PAY".into(), "WEB".into()],
        is_public: true,
        project: "PAY".into(),
        kinds: vec!["Story".into()],
        kind: "Story".into(),
        fields: kinds.map(field).into(),
        cannot: vec!["Region".into()],
        text: Some("## Why".into()),
        has_estimate: true,
        notes: vec!["The list is short.".into()],
    }
}

fn story_answers() -> [StoryAnswer; 19] {
    let id = Uuid::from_u128(1);
    let page = StoryPage {
        id,
        version: Uuid::from_u128(2),
        form: story_form(),
        input: input(),
        notes: vec!["A note.".into()],
        found: Some(FoundText {
            file: Uuid::from_u128(4),
            field: Some("customfield_1".into()),
            text: "Found".into(),
        }),
        edit: Some(EditPart {
            key: key(),
            url: "https://example.com/browse/PAY-1".into(),
            locked: [("summary".to_string(), "No.".to_string())].into(),
            held_back: vec!["summary".into()],
            is_changed: true,
            may_arrive: true,
        }),
        is_kept: true,
        noticed: Some(noticed_part()),
    };
    let texts = || vec!["Still empty: Why.".to_string()];
    [
        StoryAnswer::Partly {
            page: Box::new(page.clone()),
            replaced: Some(notice()),
        },
        StoryAnswer::Told(ToldPage {
            by: "Claude Code".into(),
            sentences: vec![ToldSentence {
                text: "Customers can pay by card.".into(),
                from: vec![1],
            }],
            left_out: 1,
        }),
        StoryAnswer::Slides(SlidesByAi {
            by: "Claude Code".into(),
            texts: vec![SlideText {
                key: StoryKey("PAY-1".into()),
                better: "Customers can pay by card.".into(),
                for_whom: "Shops".into(),
                show: "Pay with a card".into(),
            }],
            left_out: vec![StoryKey("PAY-2".into())],
        }),
        StoryAnswer::Improved {
            question: "Save this in Jira?".into(),
            page: Box::new(page.clone()),
        },
        StoryAnswer::Page(Box::new(page)),
        StoryAnswer::Kept {
            id,
            version: Uuid::from_u128(2),
            remarks: texts(),
            moved: Some("Why.".into()),
        },
        StoryAnswer::NeedsAgreement(texts()),
        StoryAnswer::NeedsConfirmation("Create it?".into()),
        StoryAnswer::WouldLose {
            question: "Throw it away?".into(),
            yes: Box::new(StoryRequest::Open { id }),
        },
        StoryAnswer::HasChanged {
            question: "Is it ready?".into(),
            yes: Box::new(StoryRequest::Open { id }),
        },
        StoryAnswer::NotSent {
            id,
            why: "No.".into(),
        },
        StoryAnswer::Done("Created PAY-1.".into()),
        StoryAnswer::Failed("No.".into()),
        StoryAnswer::Replaced(notice()),
        StoryAnswer::NeedsAiConsent {
            question: "May it?".into(),
            target: Box::new(target()),
            unsaved: vec![id],
        },
        needs_checks(),
        StoryAnswer::AiEnded(AiResult {
            made: vec![AiStory { id, key: key() }],
            text: "Created PAY-1.".into(),
            is_ok: true,
            unsaved: vec![id],
        }),
        StoryAnswer::Stays("Somebody changed it.".into()),
        StoryAnswer::Ideas(ideas()),
    ]
}

fn actions() -> [Action; 6] {
    [
        Action::move_exactly(key(), status("In Progress"), status("In Review")),
        Action::MoveStory {
            key: key(),
            to: status("Done").id,
            via: Some("31".into()),
            fields: vec![FieldAnswer {
                id: "resolution".into(),
                value: "1".into(),
            }],
            exactly: None,
        },
        Action::Rank {
            key: key(),
            before: Some(StoryKey("PAY-2".into())),
        },
        Action::SetSprint {
            keys: vec![key()],
            sprint: Some(1),
        },
        Action::Undo {
            change: 7,
            via: Some("41".into()),
            fields: Vec::new(),
        },
        Action::SkipUndo,
    ]
}

fn undo_offers() -> [ToUi; 2] {
    let offer = UndoOffer {
        change: 7,
        request: 1,
        what: "PAY-1 to Done".into(),
    };
    [Some(offer), None].map(ToUi::CanUndo)
}

fn news() -> impl Iterator<Item = ToUi> {
    let callers = [
        Caller::Session(Uuid::from_u128(5)),
        Caller::Work(work::WorkId(Uuid::from_u128(6))),
        Caller::Pr(pr_id()),
        Caller::DefaultBranch("shop/billing-api".into()),
    ];
    let reasons = [
        Reason::Asks,
        Reason::Turn,
        Reason::Limit,
        Reason::LimitOver,
        Reason::Failed,
        Reason::Stalled,
        Reason::Finished,
        Reason::YourReview,
        Reason::Changes,
        Reason::Approved,
        Reason::Comment,
        Reason::Pipeline,
    ];
    let of_all = callers.into_iter().map(|from| (from, Reason::Asks));
    let for_all = reasons.map(|why| (Caller::Session(Uuid::from_u128(5)), why));
    let causes = of_all.chain(for_all).map(|(from, why)| Cause { from, why });
    let causes = causes.map(Some).chain([None]);
    causes.map(|cause| ToUi::News {
        text: "PAY-1: claude asks you".into(),
        account: Some(Box::new(account())),
        cause,
    })
}

fn outcomes() -> Vec<ToUi> {
    let option = Choice {
        via: "31".into(),
        label: "Approve".into(),
    };
    let field = FieldAsk {
        id: "resolution".into(),
        name: "Resolution".into(),
        options: vec![option.clone()],
    };
    let outcomes = [
        ActionOutcome::Done("Moved.".into()),
        ActionOutcome::Replaced {
            key: key(),
            notice: notice(),
        },
        ActionOutcome::NeedsConfirmation("Move it?".into()),
        ActionOutcome::NeedsTyped {
            question: "Go to production?".into(),
            word: "production".into(),
        },
        ActionOutcome::Choose {
            question: "Which way?".into(),
            options: vec![option],
        },
        ActionOutcome::NeedsFields(vec![field]),
        ActionOutcome::Made {
            text: "Merged.".into(),
            item: None,
            is_whole: true,
        },
        ActionOutcome::Taken {
            text: "GitHub took this.".into(),
            since: at(5),
        },
        ActionOutcome::Busy("Try again.".into()),
        ActionOutcome::Failed("No.".into()),
    ];
    let items = [
        MadeItem::Pr(pr_id()),
        MadeItem::Run {
            repo: "shop/pay".into(),
            id: 7,
        },
        MadeItem::Comment {
            pr: pr_id(),
            id: RemarkId("IC_1".into()),
        },
    ];
    let made = items.map(|item| ActionOutcome::Made {
        text: "Done.".into(),
        item: Some(item),
        is_whole: false,
    });
    let outcomes = outcomes.into_iter().chain(made);
    let outcomes = outcomes.map(|outcome| ToUi::Outcome { id: 1, outcome });
    outcomes.collect()
}

fn deeds_to_do() -> Vec<ToEngine> {
    let consents = consents().into_iter().cycle();
    let does = deeds().into_iter().zip(consents);
    let does = does.map(|(deed, consent)| ToEngine::Do {
        id: 1,
        me: Some(alex().id),
        errand: Box::new(deed.into()),
        consent,
    });
    let whole = [errand(), start_errand(), team_errand()].map(|errand| ToEngine::Do {
        id: 1,
        me: Some(alex().id),
        errand: Box::new(errand),
        consent: Consent::Yes,
    });
    does.chain(whole).collect()
}

fn drafts() -> ([ToEngine; 9], [ToUi; 4]) {
    let drafts = [
        DraftRequest::Read(pr_id().into()),
        DraftRequest::Read(folder_notes().of),
        DraftRequest::Note {
            of: pr_id().into(),
            head: sha(),
            was: None,
            now: Some(Box::new(review_draft().lines[0].clone())),
            is_lost: false,
        },
        DraftRequest::Note {
            of: pr_id().into(),
            head: sha(),
            was: Some(Box::new(review_draft().lines[1].clone())),
            now: None,
            is_lost: false,
        },
        DraftRequest::Move {
            was: Box::new(review_draft()),
            now: Box::new(review_draft()),
        },
        DraftRequest::KeepText {
            text: TextRef {
                id: Uuid::nil(),
                instead: vec![Uuid::nil()],
                notes: review_draft().lost,
            },
            me: Some("101".into()),
            deed: Box::new(kept_text().deed),
        },
        DraftRequest::DropText(Uuid::nil().into()),
        DraftRequest::Give {
            of: pr_id().into(),
            session: Uuid::nil(),
            notes: vec![work::Noted {
                note: review_draft().lost.remove(0),
                commit: Some(sha()),
                may_not_fit: true,
                is_wanted: false,
            }],
        },
        DraftRequest::Forget {
            of: pr_id().into(),
            note: Uuid::nil(),
        },
    ];
    let drafts = drafts.map(|request| ToEngine::Draft { ask: 1, request });
    let drafted = [
        Ok(Some(Box::new(review_draft()))),
        Ok(Some(Box::new(given_draft()))),
        Ok(None),
        Err("The disk is full.".into()),
    ];
    (drafts, drafted.map(|answer| ToUi::Draft { ask: 1, answer }))
}

/// What the UI says and asks about the code of a pull request.
fn for_code() -> [ToEngine; 3] {
    let wish = FileWish {
        pr: pr_id(),
        head: sha(),
        path: "src/tax.rs".into(),
        line: 45,
        text: Some("let tax = net * rate;".into()),
    };
    [
        ToEngine::Seen {
            pr: pr_id(),
            head: sha(),
        },
        ToEngine::OpenFile {
            ask: 1,
            wish: Box::new(wish),
        },
        ToEngine::OpenPicture {
            ask: 1,
            work: work::WorkId(Uuid::from_u128(1)),
            name: "total.png".into(),
        },
    ]
}

fn found_pictures() -> [ToUi; 2] {
    let answers = [Ok("/data/total.png".into()), Err("It's gone.".into())];
    answers.map(|answer| ToUi::Picture { ask: 1, answer })
}

fn found_files() -> [ToUi; 2] {
    let found = FoundFile {
        path: "/work/src/tax.rs".into(),
        line: 45,
        copy: Some("This is a copy.".into()),
    };
    [Ok(found), Err("You're offline.".into())].map(|answer| ToUi::File { ask: 1, answer })
}

fn wishes_for_folders() -> Vec<ToEngine> {
    let id = || aside_id(AsideKind::WorkFolder);
    let back = ToEngine::PutBack { ask: 1, id: id() };
    let deletions = [None, Some(aside_mark())].map(|agreed| ToEngine::DeleteAside {
        ask: 1,
        id: id(),
        agreed,
    });
    let ends = merge_ends().map(|how| ToEngine::EndMerge {
        ask: 1,
        at: merge_at(),
        how,
    });
    [back].into_iter().chain(deletions).chain(ends).collect()
}

fn answers_to_put_back() -> Vec<ToUi> {
    let back = put_back().map(|back| Ok(Box::new(back)));
    let back = back.into_iter().chain([Err("It isn't there.".into())]);
    back.map(|answer| ToUi::PutBack { ask: 1, answer })
        .collect()
}

fn answers_to_end_merge() -> Vec<ToUi> {
    let ended = ended_merges().map(|ended| Ok(Box::new(ended)));
    let ended = ended.into_iter().chain([Err("It isn't there.".into())]);
    ended
        .map(|answer| ToUi::EndMerge { ask: 1, answer })
        .collect()
}

fn answers_to_delete_aside() -> Vec<ToUi> {
    let deletions = aside_deletions().map(|deletion| Ok(Box::new(deletion)));
    let deletions = deletions.into_iter().chain([Err("It isn't there.".into())]);
    deletions
        .map(|answer| ToUi::DeleteAside { ask: 1, answer })
        .collect()
}

#[test]
fn a_changed_format_needs_a_new_sample() {
    check_that_the_sample_has_all_variants();
    check_that_the_sample_has_all_ai_requests();
    check_that_the_sample_has_all_drafts();
    let acts = actions().map(|action| ToEngine::Act {
        id: 1,
        account: Some(account()),
        action,
        confirmed: true,
    });
    let answers = [
        Ok(Box::new(details())),
        Err(Unread::for_now("You're offline.")),
    ];
    let answers = answers.into_iter();
    let answers = answers.chain(details_by_author().map(|details| Ok(Box::new(details))));
    let answers = answers.map(|answer| ToUi::Details {
        ask: 1,
        key: key(),
        answer,
    });
    let answers: Vec<_> = answers.collect();
    let ask = ToEngine::Details {
        ask: 1,
        key: key(),
        known_comments: Some(4),
    };
    let (drafts, drafted) = drafts();
    let screens = [Some(ItemRef::Pr(pr_id())), None].map(ToEngine::OnScreen);
    let look = |at| ToEngine::Look { ask: 1, at };
    let looks: Vec<_> = subjects().into_iter().map(look).collect();
    let contents = contents().into_iter().map(|content| Ok(Box::new(content)));
    let contents = contents.chain([Err("You're offline.".into())]);
    let seen = contents.map(|answer| ToUi::Look {
        ask: 1,
        at: Subject::Talk(pr_id()),
        answer,
    });
    let now = json!({
        // One line for each message that kept its shape but means something else
        // now. Other versions must not mistake it for the old one.
        "new_meanings": [
            "SendBack after an answer form rejection guides the retry of that step.",
            "Step history can identify an automatic continuation after an unchanged build or repair."
        ],
        "to_engine": [
            json!(acts),
            json!(ask),
            json!(story_requests().into_iter().map(|request| ToEngine::NewStory {
                ask: 1,
                account: Some(account()),
                request: Box::new(request),
            }).collect::<Vec<_>>()),
            json!(sprint::to_engine()),
            json!(looks),
            json!(wishes_for_folders()),
            json!(deeds_to_do()),
            json!(ToEngine::Settle {
                id: doubt().id,
                at: doubt().at,
                is_there: true,
            }),
            json!(work_requests().into_iter().map(|request| ToEngine::Work {
                id: 1,
                request: Box::new(request),
            }).collect::<Vec<_>>()),
            json!(repo_requests().map(|request| ToEngine::Repo { id: 1, request })),
            json!(drafts),
            json!(for_code()),
            json!(screens),
            json!(ToEngine::Sync),
            json!(ToEngine::Mute(true)),
            json!([Service::Jira, Service::Github].map(ToEngine::LoginChanged)),
            json!([Service::Jira, Service::Github].map(ToEngine::LoggedOut)),
            json!(terminal::to_engine()),
            json!(post::to_engine()),
            json!(agent::to_engine()),
        ],
        "to_ui": [
            json!(ToUi::Snapshot(Box::new(snapshot()))),
            json!(ToUi::Synced(snapshot().ages())),
            json!(ToUi::Running(running())),
            json!(outcomes()),
            json!(undo_offers()),
            json!(news().collect::<Vec<_>>()),
            json!(answers),
            json!(seen.collect::<Vec<_>>()),
            json!(answers_to_put_back()),
            json!(answers_to_delete_aside()),
            json!(answers_to_end_merge()),
            json!(drafted),
            json!(found_files()),
            json!(found_pictures()),
            json!(terminal::to_ui()),
            json!(story_answers().map(|answer| ToUi::NewStory { ask: 1, answer })),
            json!(post::to_ui()),
            json!(sprint::to_ui()),
            json!(agent::to_ui()),
        ],
    });

    let stored: Value = serde_json::from_str(include_str!("sample.json")).expect("JSON");

    let text = serde_json::to_string_pretty(&now).expect("JSON");
    assert!(now == stored, "{WHAT_TO_DO}\n{text}");
}

#[test]
fn every_change_of_the_sample_changes_the_protocol_number() {
    let sample = include_bytes!("sample.json");
    assert_eq!(number_of(sample), PROTOCOL);
    // Whole blocks and what is left over are read in different ways.
    let places = (0..64).chain(sample.len() - 64..sample.len());

    for place in places {
        for bit in 0..8 {
            let mut changed = sample.to_vec();
            changed[place] ^= 1 << bit;
            assert_ne!(number_of(&changed), PROTOCOL, "bit {bit} at {place}");
        }
    }
    assert_ne!(number_of(&sample[1..]), PROTOCOL);
    assert_ne!(number_of(&[sample, &[0][..]].concat()), PROTOCOL);
}

/// Two changes that Git puts together make a third format.
#[test]
fn two_changes_together_have_a_number_of_their_own() {
    let [neither, one, other, both] =
        ["a b", "a1 b", "a b2", "a1 b2"].map(|sample| number_of(sample.repeat(9).as_bytes()));

    assert_ne!(both, one);
    assert_ne!(both, other);
    assert_ne!(one, other);
    assert_ne!(both, neither);
}
