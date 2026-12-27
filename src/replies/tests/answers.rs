use super::*;

fn one(kind: &str, words: &str) -> Proposed {
    let mut read = read(vec![asked("a", ANNA, "Why?")], &[said("1", kind, words)]);
    read.proposals.remove(0).what
}

fn is_decide(what: &Proposed) -> bool {
    matches!(what, Proposed::Decide(_))
}

#[test]
fn each_kind_of_answer_is_read() {
    assert_eq!(
        one("reply", " It is faster.\n\nSee `pay`. "),
        Proposed::Reply("It is faster.\n\nSee `pay`.".into())
    );
    assert_eq!(
        one("change", "Handle\n an empty card"),
        Proposed::Change("Handle  an empty card".into())
    );
    assert_eq!(
        one("decide", "Two ways"),
        Proposed::Decide("Two ways".into())
    );
    assert_eq!(one("nothing", "They only say thanks"), Proposed::Nothing);
}

#[test]
fn answers_come_in_the_order_of_the_comments() {
    let threads = vec![asked("a", ANNA, "One?"), asked("b", LENA, "Two?")];

    let read = read(threads, &[said("2", "reply", "B"), said("1", "reply", "A")]);

    let found: Vec<_> = read
        .proposals
        .iter()
        .map(|one| (&*one.thread().0, &one.what))
        .collect();
    let reply = |text: &str| Proposed::Reply(text.into());
    assert_eq!(found, [("a", &reply("A")), ("b", &reply("B"))]);
    assert_eq!(read.made_up, 0);
}

#[test]
fn a_comment_without_an_answer_stays_with_the_user() {
    let threads = vec![asked("a", ANNA, "One?"), asked("b", LENA, "Two?")];

    let read = read(threads, &[said("2", "reply", "B")]);

    assert_eq!(read.proposals.len(), 2);
    assert!(is_decide(&read.proposals[0].what), "{read:?}");
}

#[test]
fn an_answer_without_words_stays_with_the_user() {
    for kind in ["reply", "change", "decide"] {
        let what = one(kind, " \u{200b}\u{202e}\n ");
        let Proposed::Decide(why) = &what else {
            panic!("{what:?}");
        };
        assert!(why.contains(char::is_alphabetic), "{why:?}");
    }
}

#[test]
fn two_answers_to_one_comment_stay_with_the_user() {
    let threads = || vec![asked("a", ANNA, "One?")];

    let both = read(
        threads(),
        &[said("1", "reply", "Yes"), said("1", "reply", "No")],
    );
    let same = read(
        threads(),
        &[said("1", "reply", "Yes"), said("1", "reply", "Yes")],
    );

    assert_eq!(both.proposals.len(), 1);
    assert!(is_decide(&both.proposals[0].what), "{both:?}");
    assert_eq!(same.proposals[0].what, Proposed::Reply("Yes".into()));
}

#[test]
fn an_answer_about_nothing_we_asked_is_counted_and_left_out() {
    let threads = vec![asked("a", ANNA, "One?")];

    let read = read(
        threads,
        &[
            said(" 1 ", "reply", "Yes"),
            said("2", "reply", "Made up"),
            said("0", "reply", "Made up"),
            said("a", "reply", "Made up"),
        ],
    );

    assert_eq!(read.made_up, 3);
    assert_eq!(read.proposals.len(), 1);
    assert_eq!(read.proposals[0].what, Proposed::Reply("Yes".into()));
}

#[test]
fn an_answer_of_another_shape_is_refused() {
    let ok = said("1", "reply", "Yes");
    let mut more = ok.clone();
    more["verdict"] = "approve".into();
    let bad = [
        json!([[ok]]),
        json!({}),
        json!({"answers": []}),
        json!({"answers": [more]}),
        json!({"answers": [ok], "summary": "x"}),
        json!({"answers": [said("9", "reply", "Made up")]}),
        json!({"answers": [said("1", "approve", "Yes")]}),
    ];
    let asked = question(vec![asked("a", ANNA, "One?")])
        .expect("a question")
        .asked;
    for answer in bad {
        let read = read_replies(&answer, &asked);
        assert_eq!(read, Err(BadReplies), "{answer}");
    }
}

#[test]
fn a_draft_calls_nobody() {
    let cases = [
        ("@copilot fix this", "@ copilot fix this"),
        ("Ask (@anna/team), please", "Ask (@ anna/team), please"),
        (
            "&commat;copilot and &#64;anna",
            "&commat; copilot and &#64; anna",
        ),
        (
            "Use `@Override` and a@b.example",
            "Use `@Override` and a@b.example",
        ),
        ("```\n@Test\n```\n@anna", "```\n@Test\n```\n@ anna"),
        ("R&D is 3 @ 4, It&#39;s", "R&D is 3 @ 4, It&#39;s"),
        (
            "https://www.npmjs.com/package/@types/node",
            "https://www.npmjs.com/package/@types/node",
        ),
        // Here a cell ends before the code does.
        (
            "| a | b |\n|---|---|\n| `x | @anna` |",
            "| a | b |\n|---|---|\n| `x | @ anna` |",
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(one("reply", text), Proposed::Reply(expected.into()));
    }
}

#[test]
fn a_draft_gives_no_order_to_a_bot() {
    let cases = [
        ("/merge", "/ merge"),
        (
            "Yes.\n  /approve no-issue\nBye",
            "Yes.\n  / approve no-issue\nBye",
        ),
        ("```\n/retest\n```", "```\n/ retest\n```"),
        ("/etc/hosts\n// a\n/", "/etc/hosts\n// a\n/"),
        ("Use a /merge b", "Use a /merge b"),
    ];
    for (text, expected) in cases {
        assert_eq!(one("reply", text), Proposed::Reply(expected.into()));
    }
}

#[test]
fn nothing_in_a_draft_is_hidden_from_the_user() {
    let what = one("reply", "Yes\u{202e}\u{1b}[31m\r\n\tno");

    assert_eq!(what, Proposed::Reply("Yes[31m\n    no".into()));
}

#[test]
fn a_draft_that_is_too_long_is_cut() {
    let long = "é".repeat(3_000);

    let Proposed::Reply(text) = one("reply", &long) else {
        panic!("no draft");
    };
    assert_eq!(text.chars().count(), 2_000);
    assert!(text.ends_with('…'));
    let Proposed::Change(text) = one("change", &long) else {
        panic!("nothing to change");
    };
    assert_eq!(text.chars().count(), 600);
    assert_eq!(
        one("reply", &"é".repeat(2_000)),
        Proposed::Reply("é".repeat(2_000))
    );
}

#[test]
fn a_proposal_fits_only_the_thread_that_the_ai_got() {
    let before = asked("a", ANNA, "Why?");
    let proposal = read(vec![before.clone()], &[said("1", "reply", "So")])
        .proposals
        .remove(0);
    let changed = |change: fn(&mut Thread)| {
        let mut thread = before.clone();
        change(&mut thread);
        thread
    };

    assert!(proposal.fits(&before));
    for thread in [
        changed(|it| it.id = ThreadId("b".into())),
        changed(|it| it.remarks[0].edited = Some(Timestamp::UNIX_EPOCH)),
        changed(|it| it.remarks.push(remark("new", ANNA, "Never mind"))),
        changed(|it| it.remarks[0].id = RemarkId("other".into())),
        changed(|it| it.is_resolved = true),
        changed(|it| it.unread = 1),
    ] {
        assert!(!proposal.fits(&thread), "{thread:?}");
    }
}

/// The talk goes on while the AI thinks.
#[test]
fn a_draft_stays_with_the_comment_that_it_is_about() {
    let (a, b) = (
        asked("a", ANNA, "Delete it?"),
        asked("b", LENA, "Is it fast?"),
    );
    let c = asked("c", ANNA, "Shall we drop the table?");
    let question = question(vec![a.clone(), b.clone()]).expect("a question");

    let answer =
        json!({"answers": [said("1", "reply", "Yes, please"), said("2", "reply", "Very")]});
    let read = read_replies(&answer, &question.asked).expect("replies");

    let fits = |thread: &Thread| -> Vec<_> {
        let fitting = read.proposals.iter().filter(|one| one.fits(thread));
        fitting.map(|one| &one.what).collect()
    };
    assert_eq!(fits(&a), [&Proposed::Reply("Yes, please".into())]);
    assert_eq!(fits(&b), [&Proposed::Reply("Very".into())]);
    assert!(fits(&c).is_empty());
}

#[test]
fn a_proposal_still_fits_once_a_remark_of_an_ai_is_settled() {
    let ai = Remark {
        from_ai: true,
        ..remark("ai", "copilot", "Use a loop")
    };
    let mut talk = thread("a", vec![remark("1", ANNA, "Why?"), ai]);
    let read = read(vec![talk.clone()], &[said("1", "reply", "So")]);

    talk.remarks[1].open = false;

    assert!(read.proposals[0].fits(&talk));
}

#[test]
fn a_proposal_no_longer_fits_once_nobody_waits() {
    let at = |second| Timestamp::from_second(second).expect("a time");
    let me = person(ME);
    let before = talk(vec![below("a", ANNA, "Why?")]).with_open(&me, &[]);
    let proposal = read(before.threads.clone(), &[said("1", "reply", "So")])
        .proposals
        .remove(0);
    let fits = |talk: Talk, approvals: &[(Person, Timestamp)]| {
        proposal.fits(&talk.with_open(&me, approvals).threads[0])
    };
    assert!(fits(before.clone(), &[]));

    let mut answered = before.clone();
    let mut answer = below("b", ME, "Because");
    answer.remarks[0].at = at(5);
    answered.threads.push(answer);
    let mut seen = before.clone();
    seen.threads[0].remarks[0].answer = Some(Answered::Seen);

    assert!(!fits(answered, &[]));
    assert!(!fits(before, &[(person(ANNA), at(5))]));
    assert!(!fits(seen, &[]));
}

#[test]
fn a_thread_that_was_opened_again_still_fits() {
    let again = Thread {
        is_resolved: true,
        ..asked("a", ANNA, "One more thing")
    };

    let read = read(vec![again.clone()], &[said("1", "reply", "So")]);

    assert!(read.proposals[0].fits(&again));
}

#[test]
fn saved_replies_can_be_read_again() {
    let read = read(
        vec![asked("a", ANNA, "Why?")],
        &[said("1", "change", "This")],
    );

    let saved = serde_json::to_string(&read).expect("JSON");

    assert_eq!(serde_json::from_str::<Replies>(&saved).ok(), Some(read));
}
