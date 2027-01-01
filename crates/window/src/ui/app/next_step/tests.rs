use jiff::Timestamp;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;
use crate::domain::fixtures::{
    alex, at, key, lena, pr, pr_id, remark, review, run, session, snapshot, started, story, work,
};
use crate::domain::work::{Hold, Need, Phase, Step, WorkView};
use crate::domain::{
    BoardKind, Cleanliness, Flaw, Holds, How, ItemRef, Limit, MergeBlock, MergeState, OwnTaskKind,
    Pr, Readiness, ReadyAnswer, ReadyBy, Review, Run, RunState, SessionState, Snapshot, Story,
    StoryMark, Verdict, Wants, Why, samples,
};
use crate::protocol::{PROTOCOL, ToUi};
use crate::ui::ScreenId;
use crate::ui::command::ReadyCmd;
use crate::ui::keymap::KeyMap;
use crate::ui::screens::detail::Tab;
use crate::ui::signs;

const NAME: &str = "PAY-1";

fn now() -> Timestamp {
    at(10_000)
}

/// With an engine that takes everything.
fn app(s: Snapshot) -> App {
    let mut app = App::new(KeyMap::default());
    app.on_message(ToUi::Welcome {
        protocol: PROTOCOL,
        version: env!("CARGO_PKG_VERSION").into(),
        busy: 0,
    });
    app.on_message(ToUi::Snapshot(Box::new(s)));
    draw(&mut app);
    app
}

fn draw(app: &mut App) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).expect("test terminal");
    let frame = terminal.draw(|frame| app.draw(frame, now())).expect("draw");
    let row = |y| (0..100).map(move |x| frame.buffer[(x, y)].symbol());
    (0..30).map(|y| row(y).collect()).collect()
}

/// With the cursor on the only story of the board.
fn on_board(s: Snapshot) -> App {
    let mut app = app(s);
    app.show(ScreenId::Board);
    draw(&mut app);
    app
}

/// With the item open, on the tab that it opens with or on this one.
fn opened(s: Snapshot, item: &ItemRef, tab: Option<Tab>) -> App {
    let mut app = app(s);
    assert!(app.open_item(item));
    if let Some(tab) = tab {
        app.run(number(tab));
    }
    draw(&mut app);
    app
}

fn number(tab: Tab) -> Cmd {
    Cmd::Tab(u8::try_from(tab.index() + 1).expect("few tabs"))
}

fn its_story() -> ItemRef {
    ItemRef::Story(key(NAME))
}

fn step(app: &App) -> Option<(Cmd, &'static str)> {
    app.next_step().map(|next| (next.cmd, next.what))
}

fn with_story(story: Story) -> Snapshot {
    Snapshot {
        github_me: Some(alex()),
        board: BoardKind::Columns,
        stories: vec![story],
        ..snapshot()
    }
}

fn with_session(state: SessionState) -> Snapshot {
    Snapshot {
        sessions: vec![session(NAME, state, 5)],
        ..with_story(started(NAME))
    }
}

fn with_work(work: WorkView) -> Snapshot {
    Snapshot {
        works: Some(vec![work]),
        ..with_story(started(NAME))
    }
}

fn held(hold: Hold) -> Snapshot {
    with_work(WorkView {
        hold: Some(hold),
        ..work(NAME, Phase::Doing(Step::Build), 5)
    })
}

fn its_pr() -> Pr {
    Pr {
        story: Some(key(NAME)),
        ..pr(87)
    }
}

fn with_pr(pr: Pr) -> Snapshot {
    Snapshot {
        prs: vec![pr],
        ..with_story(started(NAME))
    }
}

fn clean() -> Pr {
    Pr {
        clean: Cleanliness::Clean(its_pr().head),
        ..its_pr()
    }
}

fn failed() -> Snapshot {
    let run = crate::domain::Run {
        pr: Some(pr_id(87)),
        head: its_pr().head,
        ..run(4, RunState::Failed)
    };
    Snapshot {
        runs: vec![run],
        ..with_pr(its_pr())
    }
}

fn asks(wants: Wants) -> SessionState {
    SessionState::Waiting(Why {
        wants,
        text: "Which one?".into(),
    })
}

fn by_lena(verdict: Verdict) -> Review {
    Review {
        verdict,
        ..review(lena(), 5)
    }
}

/// The sign on the only card.
fn sign(app: &mut App) -> String {
    let rows = draw(app);
    let row = rows.iter().find_map(|row| row.split_once(NAME));
    let (before, _) = row.unwrap_or_else(|| panic!("no card in\n{}", rows.join("\n")));
    let sign = before.trim_end().chars().last();
    sign.map(String::from).unwrap_or_default()
}

/// What is offered on the board, and then in the tab where it is to be seen.
#[track_caller]
fn leads(s: &Snapshot, what: &str, tab: Tab, there: Option<(Cmd, &'static str)>) {
    let board = on_board(s.clone());
    let offered = step(&board).unwrap_or_else(|| panic!("nothing, but {what}"));
    assert_eq!(offered, (Cmd::Open, offered.1), "on the board");
    assert_eq!(offered.1, what, "on the board");

    let other = if tab == Tab::Overview {
        Tab::Story
    } else {
        Tab::Overview
    };
    let app = opened(s.clone(), &its_story(), Some(other));
    assert_eq!(step(&app), Some((number(tab), offered.1)), "elsewhere");

    let app = opened(s.clone(), &its_story(), Some(tab));
    assert_eq!(step(&app), there, "in the tab");
}

#[test]
fn an_agent_that_asks_is_answered_after_a_look_at_its_question() {
    let what = "See what the agent asks";
    let go_on = Some((Cmd::Approve, "Go on"));
    let answer = Some((Cmd::Answer, "Answer it"));

    let gave_up = Hold::Needs(Need::GaveUp("Which shop?".into()));
    leads(&held(gave_up), what, Tab::Agent, answer);
    leads(&held(Hold::AskPush), what, Tab::Agent, go_on);
    let weakened = Hold::Weakened(Vec::new());
    let settle = Some((Cmd::Approve, "Decide"));
    leads(&held(weakened), what, Tab::Agent, settle);

    let in_terminal = Some((Cmd::Show(ScreenId::Agents), "Go to the terminals"));
    for wants in [Wants::Answer, Wants::Permission, Wants::Login] {
        leads(&with_session(asks(wants)), what, Tab::Agent, in_terminal);
    }
}

#[test]
fn a_failed_agent_offers_to_show_why() {
    let what = "See why the agent stopped";
    let again = Some((Cmd::StartAgent, "Start an agent again"));
    let failed = SessionState::Failed("No network.".into());
    leads(&with_session(failed), what, Tab::Agent, again);
    let lost = SessionState::Ended(How::EngineLost);
    leads(&with_session(lost), what, Tab::Agent, again);

    let broken = Hold::Needs(Need::StepFailed {
        step: Step::Build,
        why: "No network.".into(),
    });
    let go_on = Some((Cmd::Approve, "Go on"));
    leads(&held(broken), what, Tab::Agent, go_on);
}

#[test]
fn failed_checks_offer_to_show_why() {
    let reason = Some((Cmd::Open, "See the reason"));
    leads(&failed(), "See what failed", Tab::Checks, reason);
}

#[test]
fn a_review_begins_with_the_changes() {
    let s = with_pr(Pr {
        author: lena(),
        reviewers: vec![review(alex(), 5)],
        ..its_pr()
    });
    let verdict = Some((Cmd::Approve, "Give your review"));
    leads(&s, "See the changes", Tab::Changes, verdict);
}

#[test]
fn what_colleagues_say_is_read_first() {
    let commented = with_pr(Pr {
        remarks: Some(vec![remark(lena(), 5)]),
        ..its_pr()
    });
    leads(&commented, "Read the comments", Tab::Review, None);
    let refused = with_pr(Pr {
        reviewers: vec![by_lena(Verdict::ChangesRequested)],
        ..its_pr()
    });
    leads(&refused, "Read the comments", Tab::Review, None);
}

#[test]
fn a_clean_pull_request_goes_to_the_team() {
    let send = Some((Cmd::SendToTeam, "Send to the team"));
    let finished = Snapshot {
        sessions: vec![session(NAME, SessionState::Finished, 5)],
        ..with_pr(clean())
    };
    let of_work = Snapshot {
        works: Some(vec![WorkView {
            pr: Some(pr_id(87)),
            ..work(NAME, Phase::Clean, 5)
        }]),
        ..with_pr(clean())
    };
    for s in [with_pr(clean()), finished, of_work] {
        let board = on_board(s.clone());
        assert_eq!(step(&board), Some((Cmd::Open, "See what is finished")));
        assert_eq!(step(&opened(s, &its_story(), None)), send);
    }
}

#[test]
fn what_the_team_has_already_is_not_sent_again() {
    let s = with_pr(Pr {
        reviewers: vec![by_lena(Verdict::Waiting)],
        ..clean()
    });
    assert_eq!(step(&on_board(s.clone())), None);
    assert_eq!(step(&opened(s, &its_story(), None)), None);
}

#[test]
fn a_draft_of_a_colleague_is_not_sent_for_them() {
    let s = with_pr(Pr {
        author: lena(),
        ..clean()
    });
    assert_eq!(step(&opened(s, &its_story(), None)), None);
}

#[test]
fn an_approved_pull_request_is_merged() {
    let s = with_pr(Pr {
        reviewers: vec![by_lena(Verdict::Approved)],
        merge: MergeState::Ready,
        ..clean()
    });
    let board = on_board(s.clone());
    assert_eq!(step(&board), Some((Cmd::Open, "See what can be merged")));
    let app = opened(s, &its_story(), None);
    assert_eq!(step(&app), Some((Cmd::Merge, "Merge it")));
}

#[test]
fn finished_work_that_is_not_clean_is_looked_at() {
    let s = Snapshot {
        sessions: vec![session(NAME, SessionState::Finished, 5)],
        ..with_pr(its_pr())
    };
    leads(&s, "See the changes", Tab::Changes, None);
    let without_pr = with_session(SessionState::Finished);
    leads(&without_pr, "See what the agent did", Tab::Agent, None);
}

#[test]
fn a_ready_story_that_nobody_works_on_gets_an_agent() {
    let ready = Story {
        readiness: Readiness::Ready,
        ..story(NAME)
    };
    let start = Some((Cmd::StartAgent, "Start an agent"));
    let s = with_story(ready.clone());
    assert_eq!(step(&on_board(s.clone())), start);
    assert_eq!(step(&opened(s, &its_story(), None)), start);

    let free = Story {
        assignee: None,
        ..ready.clone()
    };
    assert_eq!(step(&on_board(with_story(free))), start);
    let of_lena = Story {
        assignee: Some(lena()),
        ..ready
    };
    assert_eq!(step(&on_board(with_story(of_lena))), None);
}

#[test]
fn an_unclear_story_offers_its_questions() {
    let readiness = Readiness::Unclear("Which cards?".into());
    let unclear = |questions, is_asked| {
        let mark = StoryMark {
            answer: ReadyAnswer {
                readiness: readiness.clone(),
                questions,
            },
            by: ReadyBy::Me,
            at: at(5),
            holds: Holds::Yes,
            is_asked,
        };
        with_story(Story {
            readiness: readiness.clone(),
            mark: Some(Box::new(mark)),
            ..story(NAME)
        })
    };
    let questions = vec!["Which cards?".to_string()];
    let what = "See what is unclear";
    let ask = Some((Cmd::Ready(ReadyCmd::Ask), "Ask in Jira"));
    let new = unclear(questions.clone(), false);
    leads(&new, what, Tab::Story, ask);
    leads(&unclear(questions, true), what, Tab::Story, None);
    leads(&unclear(Vec::new(), false), what, Tab::Story, None);
}

#[test]
fn nothing_is_offered_while_an_agent_is_at_work_or_nothing_is_known() {
    let doing = work(NAME, Phase::Doing(Step::Build), 5);
    let limited = SessionState::Limited(Limit {
        text: String::new(),
        goes_on: true,
    });
    let ready = Snapshot {
        works: Some(vec![doing.clone()]),
        ..with_story(Story {
            readiness: Readiness::Ready,
            ..story(NAME)
        })
    };
    let failing = Snapshot {
        works: Some(vec![doing.clone()]),
        ..failed()
    };
    let idle = [
        with_work(doing),
        with_session(SessionState::Working),
        with_session(limited),
        with_session(SessionState::Ended(How::Stopped)),
        with_story(story(NAME)),
        with_story(started(NAME)),
        ready,
        failing,
    ];
    for (number, s) in idle.into_iter().enumerate() {
        assert_eq!(step(&on_board(s.clone())), None, "{number}");
        let app = opened(s, &its_story(), None);
        assert_eq!(step(&app), None, "{number}, opened");
    }
}

#[test]
fn a_run_that_waits_or_failed_offers_what_to_do() {
    let with_run = |state| Snapshot {
        runs: vec![run(4, state)],
        ..with_story(started(NAME))
    };
    let at_run = |state, is_open: bool| {
        if is_open {
            return step(&opened(with_run(state), &ItemRef::Run(4), None));
        }
        let mut app = app(with_run(state));
        app.show(ScreenId::Pipelines);
        draw(&mut app);
        step(&app)
    };
    let waits = RunState::WaitingForApproval;
    assert_eq!(
        at_run(waits, false),
        Some((Cmd::Open, "See what waits for you"))
    );
    assert_eq!(
        at_run(waits, true),
        Some((Cmd::Approve, "Approve the deployment"))
    );
    assert_eq!(
        at_run(RunState::Failed, false),
        Some((Cmd::Open, "See what failed"))
    );
    assert_eq!(
        at_run(RunState::Failed, true),
        Some((Cmd::Open, "See the reason"))
    );
    assert_eq!(at_run(RunState::Passed, false), None);
    assert_eq!(at_run(RunState::Passed, true), None);
}

#[test]
fn in_the_list_of_agents_it_is_about_the_agent() {
    let at_agent = |state, can_resume| {
        let mut s = with_session(state);
        s.sessions[0].can_resume = can_resume;
        let mut app = app(s);
        app.show(ScreenId::Agents);
        draw(&mut app);
        step(&app)
    };
    let failed = || SessionState::Failed("No network.".into());
    let answer = Some((Cmd::Type, "Answer it"));
    assert_eq!(at_agent(asks(Wants::Answer), false), answer);
    assert_eq!(at_agent(asks(Wants::Turn), false), answer);
    assert_eq!(at_agent(failed(), true), Some((Cmd::Rerun, "Go on")));
    assert_eq!(
        at_agent(failed(), false),
        Some((Cmd::Open, "See why the agent stopped"))
    );
    let finished = at_agent(SessionState::Finished, false);
    assert_eq!(finished, Some((Cmd::Story, "Go to its story")));
    // There has to be something to do.
    let mut done = with_session(SessionState::Finished);
    done.stories[0].status = crate::domain::samples::status("Done");
    let mut app = app(done);
    app.show(ScreenId::Agents);
    draw(&mut app);
    assert_eq!(step(&app), None);
    assert_eq!(at_agent(SessionState::Working, false), None);
}

#[test]
fn without_the_engine_only_looking_is_offered() {
    let ready = with_story(Story {
        readiness: Readiness::Ready,
        ..story(NAME)
    });
    let mut app = on_board(ready);
    app.on_message(ToUi::Bye);
    assert_eq!(step(&app), None);
    let mut app = on_board(failed());
    app.on_message(ToUi::Bye);
    assert_eq!(step(&app), Some((Cmd::Open, "See what failed")));
}

#[test]
fn nothing_is_offered_behind_the_help() {
    let mut app = on_board(failed());
    app.run(Cmd::Help);
    draw(&mut app);
    assert_eq!(step(&app), None);
}

/// It belongs to no account of Jira, so its question is there with every login.
#[test]
fn a_work_without_a_story_has_its_next_step_on_every_site() {
    let story = OwnTaskKind::TidyUp.key(uuid::Uuid::nil());
    let held = WorkView {
        hold: Some(Hold::AskPush),
        ..work(&story.0, Phase::Doing(Step::Push), 5)
    };
    let steps = [None, Some(samples::account())].map(|account| {
        let s = Snapshot {
            account,
            ..with_work(held.clone())
        };
        step(&opened(s, &ItemRef::Work(held.id), None))
    });
    assert!(steps[0].is_some());
    assert_eq!(steps[0], steps[1]);
}

/// Every state of an agent, and of a work, of the story. The first one has none.
fn agents() -> Vec<(Vec<Session>, Vec<WorkView>)> {
    let stopped = |goes_on| {
        SessionState::Limited(Limit {
            text: String::new(),
            goes_on,
        })
    };
    let sessions = [
        SessionState::Working,
        SessionState::Running {
            quiet_since: Some(at(3)),
        },
        asks(Wants::Answer),
        asks(Wants::Turn),
        asks(Wants::GoOn),
        stopped(true),
        stopped(false),
        SessionState::Finished,
        SessionState::Failed("No network.".into()),
        SessionState::Stalled,
        SessionState::Ended(How::Stopped),
        SessionState::Ended(How::EngineLost),
    ];
    let held = |hold| WorkView {
        hold: Some(hold),
        ..work(NAME, Phase::Doing(Step::Build), 5)
    };
    let works = [
        work(NAME, Phase::Queued, 5),
        work(NAME, Phase::Doing(Step::Build), 5),
        work(NAME, Phase::Checking, 5),
        work(NAME, Phase::Clean, 5),
        work(NAME, Phase::WithTeam, 5),
        work(NAME, Phase::Merged, 5),
        held(Hold::Paused),
        held(Hold::TakenOver),
        held(Hold::AskPush),
        held(Hold::Needs(Need::TestsRed)),
        WorkView {
            trouble: Some("The folder is gone.".into()),
            ..work(NAME, Phase::Checking, 5)
        },
    ];
    let of_session = |state| (vec![session(NAME, state, 5)], Vec::new());
    [(Vec::new(), Vec::new())]
        .into_iter()
        .chain(sessions.map(of_session))
        .chain(works.map(|work| (Vec::new(), vec![work])))
        .collect()
}

/// A pull request of its author and of somebody else in every state, some with a run that
/// failed. The first one has none.
fn prs() -> Vec<(Vec<Pr>, Vec<Run>)> {
    let not_clean = |flaw| Cleanliness::NotClean {
        flaws: vec![flaw],
        gaps: Vec::new(),
    };
    let with_reviewer = |person, verdict| Pr {
        reviewers: vec![Review {
            verdict,
            ..review(person, 5)
        }],
        ..its_pr()
    };
    let prs = [
        its_pr(),
        clean(),
        with_reviewer(lena(), Verdict::Waiting),
        with_reviewer(lena(), Verdict::ChangesRequested),
        with_reviewer(alex(), Verdict::Waiting),
        Pr {
            remarks: Some(vec![remark(lena(), 5)]),
            ..its_pr()
        },
        Pr {
            clean: not_clean(Flaw::Conflict),
            merge: MergeState::Blocked {
                by: vec![MergeBlock::Conflict],
                gaps: Vec::new(),
            },
            ..its_pr()
        },
        Pr {
            clean: not_clean(Flaw::CheckFailed("test".into())),
            ..its_pr()
        },
        Pr {
            merge: MergeState::Ready,
            ..clean()
        },
    ];
    let of_lena = prs.clone().map(|pr| Pr {
        author: lena(),
        ..pr
    });
    let prs = prs
        .into_iter()
        .chain(of_lena)
        .map(|pr| (vec![pr], Vec::new()));
    let with_failed_run = [its_pr(), clean()].map(|pr| (vec![pr], failed().runs));
    let none = (Vec::new(), Vec::new());
    [none]
        .into_iter()
        .chain(prs)
        .chain(with_failed_run)
        .collect()
}

#[test]
fn the_step_and_the_sign_on_the_card_say_the_same() {
    let prs = prs();
    let stories = [
        story(NAME),
        started(NAME),
        Story {
            assignee: Some(lena()),
            ..started(NAME)
        },
        Story {
            status: crate::domain::samples::status("Done"),
            ..story(NAME)
        },
    ];
    let mut wrong = Vec::new();
    for (agent, (sessions, works)) in agents().into_iter().enumerate() {
        for (number, (prs, runs)) in prs.iter().enumerate() {
            for (place, story) in stories.iter().enumerate() {
                let mut app = on_board(Snapshot {
                    sessions: sessions.clone(),
                    works: Some(works.clone()),
                    prs: prs.clone(),
                    runs: runs.clone(),
                    ..with_story(story.clone())
                });
                let (sign, next) = (sign(&mut app), step(&app));
                let is_right = match sign.as_str() {
                    signs::ASKS | signs::LOOK | signs::FAILED => {
                        next.is_some_and(|(cmd, _)| cmd == Cmd::Open)
                    }
                    signs::AT_WORK | signs::DONE => next.is_none(),
                    signs::WAITS | signs::UNSURE => next.is_none_or(|(_, what)| {
                        !what.contains("asks")
                            && !what.contains("stopped")
                            && !what.contains("fail")
                    }),
                    _ => false,
                };
                if !is_right {
                    wrong.push(format!(
                        "{sign} but {next:?}: agent {agent}, pull request {number}, story {place}"
                    ));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
