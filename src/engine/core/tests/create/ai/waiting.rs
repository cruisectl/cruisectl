//! A question to an AI can wait long for the one before it. What held when it was asked may not
//! hold any more when its turn comes.

use tokio::task::JoinHandle;

use super::consent::consent;
use super::hints::failed;
use super::*;
use crate::domain::StoryKey;
use crate::domain::report::PageToTell;
use crate::domain::samples::account_on_github;

const FIRST: Uuid = Uuid::from_u128(31);
const SECOND: Uuid = Uuid::from_u128(32);

/// Everything that asks in the shared way.
const ALL: [Kind; 2] = [Kind::Report, Kind::Slides];

#[derive(Clone, Copy, Debug)]
enum Kind {
    Report,
    Slides,
}

impl Kind {
    fn asking(self, run: Uuid) -> AiRequest {
        let mut request = match self {
            Self::Report => report::asking(PageToTell {
                named: vec![StoryKey(self.story().into())],
                ..report::page()
            }),
            Self::Slides => slides::both(),
        };
        if let AiRequest::Report { id, .. } | AiRequest::Slides { id, .. } = &mut request {
            *id = run;
        }
        request
    }

    fn answer(self) -> Answer {
        match self {
            Self::Report => report::said("Payments are tried again.", &[1]),
            Self::Slides => slides::said(&[1, 2]),
        }
    }

    /// One of the stories that the AI would read about.
    fn story(self) -> &'static str {
        match self {
            Self::Report => "PAY-142",
            Self::Slides => "PAY-130",
        }
    }
}

/// One question is with the AI, and a second one waits for its turn. The user has agreed to
/// both.
struct Queue {
    a: Author,
    first: JoinHandle<StoryAnswer>,
    second: JoinHandle<StoryAnswer>,
}

impl Queue {
    async fn of(kind: Kind) -> Self {
        let a = author_with("").await;
        a.agree_to(&format!("{kind:?}"));
        a.ai.say(Ok(kind.answer()));
        a.ai.say(Ok(kind.answer()));
        a.ai.take(60);
        let first = a.start(kind.asking(FIRST)).await;
        let second = a.begin(kind.asking(SECOND));
        wait_ms(10_000).await;
        assert!(!first.is_finished() && !second.is_finished(), "{kind:?}");
        Self { a, first, second }
    }

    /// What becomes of the second one, which the AI never gets.
    async fn unsent(self) -> StoryAnswer {
        let first = self.first.await.expect("no panic");
        assert!(
            matches!(first, StoryAnswer::Told(_) | StoryAnswer::Slides(_)),
            "{first:?}"
        );
        let second = self.second.await.expect("no panic");
        assert_eq!(self.a.sent().len(), 1, "{second:?}");
        second
    }

    fn set(&self, settings: &str) {
        let file = self.a.w.t.dir.path().join("settings.toml");
        std::fs::write(file, settings).expect("write");
    }
}

#[tokio::test(start_paused = true)]
async fn what_waits_is_sent_if_nothing_has_changed() {
    for kind in ALL {
        let Queue { a, first, second } = Queue::of(kind).await;
        assert_eq!(a.sent().len(), 1, "{kind:?}");

        for task in [first, second] {
            let answer = task.await.expect("no panic");
            assert!(
                matches!(answer, StoryAnswer::Told(_) | StoryAnswer::Slides(_)),
                "{answer:?}"
            );
        }

        assert_eq!(a.sent().len(), 2, "{kind:?}");
        // They are over, so there is nothing to stop.
        for id in [FIRST, SECOND] {
            failed(a.ask(AiRequest::Stop { id }).await);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_program_that_is_turned_off_during_the_wait_gets_nothing() {
    for kind in ALL {
        let queue = Queue::of(kind).await;
        queue.set("[ai]\nprograms = []\n");

        let why = failed(queue.unsent().await);

        let begins = "Your settings turn off all AI programs";
        assert!(why.starts_with(begins), "{kind:?}: {why}");
    }
}

/// The yes was for the program that was the first choice before.
#[tokio::test(start_paused = true)]
async fn another_program_after_the_wait_needs_a_yes_of_its_own() {
    for kind in ALL {
        let queue = Queue::of(kind).await;
        queue.set("[ai]\nprograms = [\"codex\"]\n");

        let (question, asked) = consent(queue.unsent().await);

        assert_eq!(asked.program, "codex", "{kind:?}: {question}");
    }
}

#[tokio::test(start_paused = true)]
async fn another_login_during_the_wait_stops_the_sending() {
    for kind in ALL {
        let queue = Queue::of(kind).await;
        queue.a.w.t.engine.lock().whose.account = Some(account_on_github());

        failed(queue.unsent().await);
    }
}

#[tokio::test(start_paused = true)]
async fn a_promise_that_is_made_during_the_wait_is_kept() {
    for kind in ALL {
        let queue = Queue::of(kind).await;
        queue.a.hands_over(kind.story(), |saved| {
            saved.beside.only_here = true;
            saved.work.pr = None;
        });

        let why = failed(queue.unsent().await);

        let says = format!("When you handed over {}", kind.story());
        assert!(why.contains(&says), "{kind:?}: {why}");
    }
}

/// The story has another key by now, and only Jira knows that.
#[tokio::test(start_paused = true)]
async fn a_promise_under_an_old_key_is_kept_after_the_wait_too() {
    for kind in ALL {
        let queue = Queue::of(kind).await;
        queue.a.hands_over("OLD-1", |saved| {
            saved.beside.only_here = true;
            saved.work.pr = None;
        });
        let now = StoryKey(kind.story().into());
        *queue.a.w.t.fake.new_key.lock().expect("lock") = Some((StoryKey("OLD-1".into()), now));

        let why = failed(queue.unsent().await);

        assert!(
            why.contains("When you handed over OLD-1"),
            "{kind:?}: {why}"
        );
    }
}

/// Nobody has to wait for the question before it only to stop this one.
#[tokio::test(start_paused = true)]
async fn what_waits_can_be_stopped_at_once() {
    for kind in ALL {
        let Queue { a, first, second } = Queue::of(kind).await;

        let stop = a.ask(AiRequest::Stop { id: SECOND }).await;

        assert_eq!(stop, StoryAnswer::Done(String::new()));
        let why = failed(second.await.expect("no panic"));
        assert_eq!(why, "You stopped the AI.", "{kind:?}");
        assert!(!first.is_finished(), "{kind:?}");
        assert!(matches!(
            first.await.expect("no panic"),
            StoryAnswer::Told(_) | StoryAnswer::Slides(_)
        ));
        assert_eq!(a.sent().len(), 1, "{kind:?}");
        // It never began, so the log says nothing of it.
        assert_eq!(a.w.t.now().log[0].result, "ok", "{kind:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_ending_engine_stops_both() {
    for kind in ALL {
        let Queue { a, first, second } = Queue::of(kind).await;

        a.w.t.engine.lock().new_stories.end_ai();

        for task in [first, second] {
            let why = failed(task.await.expect("no panic"));
            assert_eq!(why, "cruisectl ended while the AI was at work.", "{kind:?}");
        }
        assert_eq!(a.sent().len(), 1, "{kind:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_nobody_can_read_leaves_only_a_line_in_the_log() {
    for kind in ALL {
        let raw = (
            Ok(Answer::Raw("Here you are".into())),
            "The AI's answer had no",
        );
        let useless = AiError::Unusable(Program::Claude);
        let why = useless.to_string();
        for (answer, begins) in [raw, (Err(useless), &*why)] {
            let a = author_with("").await;
            a.agree_to(&format!("{kind:?}"));
            a.ai.say(answer);

            let why = failed(a.ask(kind.asking(FIRST)).await);

            assert!(why.starts_with(begins), "{kind:?}: {why}");
            let log = &a.w.t.now().log[0];
            assert!(log.what.ends_with("with Claude Code"), "{}", log.what);
            assert_eq!(log.result, "the AI said nothing of use", "{kind:?}");
        }
    }
}
