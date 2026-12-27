use super::*;
use crate::ai::{length, quote};
use crate::clean::clean_lines;

fn texts(data: &Value, thread: usize) -> Vec<&str> {
    let remarks = data["threads"][thread]["remarks"].as_array();
    let texts = remarks.expect("remarks").iter();
    texts
        .map(|one| one["text"].as_str().expect("a text"))
        .collect()
}

fn gaps(threads: Vec<Thread>) -> Vec<ReplyGap> {
    let count = threads.len();
    let answers: Vec<_> = (1..=count)
        .map(|n| said(&n.to_string(), "nothing", ""))
        .collect();
    read(threads, &answers).gaps
}

#[test]
fn a_comment_goes_out_with_its_place_and_lines() {
    let data = data(vec![asked("a", ANNA, "Why new?")]);

    assert_eq!(
        data,
        json!({
            "title": "Pay by card",
            "text": "Adds Visa.",
            "threads": [{
                "number": "1",
                "path": "src/pay.rs",
                "about": "11",
                "lines": ["10  fn pay() {", "-11 -    old();", "11 +    new();"],
                "lines_have_changed": false,
                "remarks": [{"who": "reviewer 1", "waits": true, "text": "Why new?"}],
                "left_out": [],
            }],
            "left_out": [],
        })
    );
}

#[test]
fn only_what_a_colleague_waits_for_is_asked() {
    let of = |change: fn(&mut Remark)| {
        let mut one = remark("x", ANNA, "Hello?");
        change(&mut one);
        thread("a", vec![one])
    };
    let mine = asked("a", ME, "A note to all");
    let threads = [
        mine,
        of(|one| one.open = false),
        of(|one| one.from_ai = true),
        of(|one| one.is_bot = true),
        of(|one| one.text = " \u{200b}\n".into()),
    ];
    for thread in threads {
        assert!(
            with(&talk(vec![thread.clone()]), replies_job).is_none(),
            "{thread:?}"
        );
    }
    // My own remark counts as mine even if it is marked as open.
    let mut mine = remark("x", ME, "Hello?");
    mine.open = true;
    assert!(with(&talk(vec![thread("a", vec![mine])]), replies_job).is_none());
}

#[test]
fn people_have_no_names_but_can_be_told_apart() {
    let ai = Remark {
        from_ai: true,
        ..remark("4", "copilot", "Use a loop")
    };
    let bot = Remark {
        is_bot: true,
        ..remark("5", "coverage", "80%")
    };
    let first = thread(
        "a",
        vec![
            remark("1", ANNA, "Why?"),
            remark("2", ME, "Because"),
            remark("3", ANNA, "I see"),
            remark("3b", LENA, "Hm"),
            ai,
            bot,
        ],
    );
    let data = data(vec![first, asked("b", LENA, "And here?")]);

    let who = |thread: usize| -> Vec<_> {
        let remarks = data["threads"][thread]["remarks"].as_array();
        remarks
            .expect("remarks")
            .iter()
            .map(|one| one["who"].clone())
            .collect()
    };
    assert_eq!(
        who(0),
        [
            "reviewer 1",
            "you",
            "reviewer 1",
            "reviewer 2",
            "an AI",
            "a bot"
        ]
    );
    let remarks = data["threads"][0]["remarks"].as_array().expect("remarks");
    let waits: Vec<_> = remarks.iter().map(|one| one["waits"].clone()).collect();
    assert_eq!(waits, [true, false, true, true, false, false]);
    assert_eq!(who(1), ["reviewer 2"]);
    let all = data.to_string();
    for name in [ANNA, LENA, "copilot", "coverage", "id-of"] {
        assert!(!all.contains(name), "{name}: {all}");
    }
}

#[test]
fn a_comment_below_the_pull_request_has_no_lines() {
    let below = Thread {
        kind: ThreadKind::Conversation,
        place: None,
        lines: Vec::new(),
        about: None,
        ..asked("a", ANNA, "When is it done?")
    };

    let data = data(vec![below]);

    let thread = &data["threads"][0];
    assert_eq!(thread["path"], Value::Null);
    assert_eq!(thread["about"], Value::Null);
    assert_eq!(thread["lines"], json!([]));
}

#[test]
fn the_ai_hears_that_the_lines_have_changed() {
    let old = Thread {
        is_outdated: true,
        about: Some((11, 14)),
        ..asked("a", ANNA, "Why?")
    };

    let data = data(vec![old]);

    assert_eq!(data["threads"][0]["lines_have_changed"], true);
    assert_eq!(data["threads"][0]["about"], "11 to 14");
}

#[test]
fn hidden_characters_do_not_reach_the_ai() {
    let data = data(vec![asked("a", ANNA, "Why\u{202e}\u{200b}?\r\nTell me")]);

    assert_eq!(texts(&data, 0), ["Why?\nTell me"]);
}

#[test]
fn a_thread_with_unread_remarks_is_left_out_and_named() {
    let long = Thread {
        unread: 3,
        ..asked("a", ANNA, "Why?")
    };
    let threads = vec![long.clone(), asked("b", ANNA, "And here?")];

    let data = data(threads.clone());
    assert_eq!(data["threads"].as_array().map(Vec::len), Some(1));
    // Numbers count only what the AI gets.
    assert_eq!(data["threads"][0]["number"], "1");
    assert_eq!(texts(&data, 0), ["And here?"]);
    let gap = ReplyGap::Thread(ThreadId("a".into()), ThreadGap::NewestUnread);
    assert_eq!(read(threads, &[said("1", "nothing", "")]).gaps, [gap]);
    assert!(with(&talk(vec![long]), replies_job).is_none());
}

#[test]
fn a_long_remark_is_cut_and_named() {
    let gap = |gap| ReplyGap::Thread(ThreadId("a".into()), gap);
    let fits = asked("a", ANNA, &"é".repeat(4_000));
    assert_eq!(gaps(vec![fits]), []);
    let long = asked("a", ANNA, &"é".repeat(4_001));

    let data = data(vec![long.clone()]);

    let text = texts(&data, 0)[0];
    assert!(text.ends_with("é\n[cut here]"), "{text}");
    assert_eq!(length(text), 4_000);
    assert_eq!(gaps(vec![long]), [gap(ThreadGap::LongRemark)]);
    assert_eq!(
        data["threads"][0]["left_out"],
        json!(["the end of a remark"])
    );
    // GitHub's reader has cut it already.
    let mut cut = remark("1", ANNA, "Why");
    cut.is_cut = true;
    let cut = thread("a", vec![cut]);
    assert_eq!(
        texts(&super::data(vec![cut.clone()]), 0),
        ["Why\n[cut here]"]
    );
    assert_eq!(gaps(vec![cut]), [gap(ThreadGap::LongRemark)]);
}

#[test]
fn a_long_thread_keeps_its_first_and_its_newest_remarks() {
    let text = |n: usize| format!("{n:02}{}", "x".repeat(2_998));
    let remarks = (0..10)
        .map(|n| remark(&n.to_string(), ANNA, &text(n)))
        .collect();
    let long = thread("a", remarks);

    let data = data(vec![long.clone()]);

    let starts: Vec<_> = texts(&data, 0).iter().map(|text| &text[..2]).collect();
    assert_eq!(starts, ["00", "05", "06", "07", "08", "09"]);
    assert_eq!(
        data["threads"][0]["left_out"],
        json!(["remarks after the first one"])
    );
    let gap = ReplyGap::Thread(ThreadId("a".into()), ThreadGap::OlderRemarks);
    assert_eq!(gaps(vec![long]), [gap]);
}

#[test]
fn signs_and_short_lines_take_no_more_room() {
    let at = "@".repeat(600);
    let remarks = (0..10).map(|n| remark(&n.to_string(), ANNA, &at)).collect();
    let rows = vec![row(RowKind::Same, Some(1), Some(1), ""); 1_500];
    let full = Thread {
        lines: rows,
        ..thread("a", remarks)
    };

    let data = data(vec![full]);

    // Each takes 3,600 characters of 20,000.
    assert_eq!(texts(&data, 0).len(), 5);
    let lines = quote(&data["threads"][0]["lines"], clean_lines);
    let length = lines.chars().count();
    assert!((3_900..4_020).contains(&length), "{length}");
}

#[test]
fn the_lines_next_to_the_comment_stay() {
    let line = |n: u32| row(RowKind::Added, None, Some(n), &"x".repeat(1_000));
    let long = Thread {
        lines: (1..=6).map(line).collect(),
        ..asked("a", ANNA, "Why?")
    };

    let data = data(vec![long.clone()]);

    let lines = data["threads"][0]["lines"].as_array().expect("lines");
    let starts: Vec<_> = lines
        .iter()
        .map(|line| &line.as_str().expect("text")[..3])
        .collect();
    assert_eq!(starts, ["4 +", "5 +", "6 +"]);
    let gap = ReplyGap::Thread(ThreadId("a".into()), ThreadGap::Lines);
    assert_eq!(gaps(vec![long]), [gap]);
}

#[test]
fn a_line_that_was_cut_says_so() {
    let mark = Thread {
        lines: vec![
            row(RowKind::Cut, None, None, "30 more lines"),
            row(RowKind::Added, None, Some(9), "a"),
            row(RowKind::NoNewline, None, None, "No newline at end of file"),
        ],
        ..asked("a", ANNA, "Why?")
    };

    assert_eq!(
        data(vec![mark.clone()])["threads"][0]["lines"],
        json!(["9 +a"])
    );
    let gap = ReplyGap::Thread(ThreadId("a".into()), ThreadGap::Lines);
    assert_eq!(gaps(vec![mark]), std::slice::from_ref(&gap));
    // GitHub's reader has cut this one, and its start is short once the token is hidden.
    let secret = format!("ghp_{}…", "a1B2".repeat(Row::MOST / 4 - 1));
    let long = Thread {
        lines: vec![row(RowKind::Added, None, Some(9), &secret)],
        ..asked("a", ANNA, "Why?")
    };
    assert_eq!(gaps(vec![long.clone()]), [gap]);
    let line = &data(vec![long])["threads"][0]["lines"][0];
    assert!(
        line.as_str()
            .is_some_and(|line| line.starts_with("9 +(hidden)")),
        "{line}"
    );
}

#[test]
fn a_thread_without_room_is_named_and_a_shorter_one_still_fits() {
    let big = |id: &str| {
        let remarks = (0..4).map(|n| remark(&format!("{id}{n}"), ANNA, &"x".repeat(4_000)));
        thread(id, remarks.collect())
    };
    let mut threads: Vec<_> = ["a", "b", "c", "d", "e", "f", "g"].map(big).into();
    threads.push(asked("z", ANNA, "Short?"));

    let data = data(threads.clone());

    let count = data["threads"].as_array().expect("threads").len();
    assert_eq!(count, 7);
    assert_eq!(texts(&data, 6), ["Short?"]);
    let gap = ReplyGap::Thread(ThreadId("g".into()), ThreadGap::NoRoom);
    assert_eq!(read(threads, &[said("7", "nothing", "")]).gaps, [gap]);
    assert_eq!(data["left_out"], json!(["1 thread with comments"]));
}

#[test]
fn very_many_short_threads_do_not_fit() {
    let threads: Vec<_> = (0..60)
        .map(|n| asked(&n.to_string(), ANNA, "Why?"))
        .collect();

    let data = data(threads);

    assert_eq!(data["threads"].as_array().map(Vec::len), Some(40));
    assert_eq!(data["left_out"], json!(["20 threads with comments"]));
}

#[test]
fn long_words_of_the_pull_request_are_cut_and_named() {
    let talk = Talk {
        is_cut: true,
        ..talk(vec![asked("a", ANNA, "Why?")])
    };
    let author = person(ME);
    let about = ToAnswer {
        title: &"t".repeat(501),
        text: &"x".repeat(10_001),
        author: &author,
        talk: &talk,
    };

    let data = replies_job(&about).expect("a job").data;
    let answer = json!({"answers": [said("1", "nothing", "")]});
    let read = read_replies(&answer, &about).expect("replies");

    assert_eq!(data["title"].as_str().map(length), Some(500));
    assert_eq!(data["text"].as_str().map(length), Some(10_000));
    assert_eq!(
        read.gaps,
        [ReplyGap::Title, ReplyGap::Text, ReplyGap::MoreComments]
    );
    let words = [
        "the end of the title",
        "the end of the text of the pull request",
        "some comments",
    ];
    assert_eq!(data["left_out"], json!(words));
}

#[test]
fn our_instructions_hold_nothing_of_the_pull_request() {
    let job = with(&talk(vec![asked("a", ANNA, "Why the zebra?")]), replies_job);

    let job = job.expect("a job");

    for foreign in ["zebra", "Pay by card", "Adds Visa", "src/pay.rs"] {
        assert!(!job.instructions.contains(foreign), "{foreign}");
    }
    // Some programs would read the file that is named after it.
    let mut names = job.instructions.split('@').skip(1);
    assert!(!names.any(|name| name.starts_with(char::is_alphanumeric)));
}

#[test]
fn a_token_is_hidden_wherever_it_stands() {
    // No scanner for secrets should find one in this file.
    let token = format!("ghp_{}", "a1B2".repeat(10));
    let one = Thread {
        place: Some(FilePlace {
            path: format!("keys/{token}\u{202e}/a.rs"),
            line: None,
        }),
        lines: vec![row(
            RowKind::Added,
            None,
            Some(1),
            &format!("COPY {token} /root/a"),
        )],
        ..asked("a", ANNA, &format!("Why {token}?"))
    };
    let talk = talk(vec![one]);
    let author = person(ME);
    let about = ToAnswer {
        title: &format!("feat: {token}"),
        text: &format!("Uses {token}"),
        author: &author,
        talk: &talk,
    };

    let data = replies_job(&about).expect("a job").data;

    let whole = data.to_string();
    assert!(!whole.contains(&token), "{whole}");
    assert_eq!(whole.matches("(hidden)").count(), 5, "{whole}");
    assert_eq!(data["threads"][0]["path"], "keys/(hidden)/a.rs");
    assert_eq!(
        data["threads"][0]["lines"],
        json!(["1 +COPY (hidden) /root/a"])
    );
}

#[test]
fn lines_that_look_like_a_key_stay_here() {
    let begin = format!("-----BEGIN {}-----", "PRIVATE KEY");
    let of = |path: &str, first: &str| Thread {
        place: Some(FilePlace {
            path: path.into(),
            line: None,
        }),
        lines: vec![
            row(RowKind::Added, None, Some(1), first),
            row(RowKind::Added, None, Some(2), "MIIabc"),
        ],
        ..asked("a", ANNA, "Why is it here?")
    };
    let gap = ReplyGap::Thread(ThreadId("a".into()), ThreadGap::PrivateLines);
    for thread in [
        of("app/.env", "PORT=1"),
        of("a.txt", &begin),
        of("a.rs", &format!("let key = \"{begin}")),
    ] {
        let data = data(vec![thread.clone()]);
        assert_eq!(data["threads"][0]["lines"], json!([]));
        assert_eq!(texts(&data, 0), ["Why is it here?"]);
        let told = json!(["the lines, which look like a key or a login"]);
        assert_eq!(data["threads"][0]["left_out"], told);
        assert_eq!(gaps(vec![thread]), std::slice::from_ref(&gap));
    }
}

/// Some signs are longer once they are sent, and each part has something around it.
#[test]
fn what_is_sent_never_takes_more_room() {
    let sent = |threads: Vec<Thread>| {
        let length = quote(&data(threads), clean_lines).chars().count();
        assert!((60_000..101_000).contains(&length), "{length}");
    };
    let long = |remarks: usize, text: &str, rows: usize, code: &str| -> Vec<_> {
        let of = |id: usize| Thread {
            place: Some(FilePlace {
                path: "@".repeat(200),
                line: None,
            }),
            lines: vec![row(RowKind::Added, None, Some(1), code); rows],
            ..thread(&id.to_string(), vec![remark("x", ANNA, text); remarks])
        };
        (0..40).map(of).collect()
    };
    for sign in ["x", "@", "\"", "\n@"] {
        sent(long(3, &sign.repeat(1_500), 1, "a"));
    }
    sent(long(500, "ok", 1, "a"));
    sent(long(1, "ok", 500, ""));
    sent(long(1, "ok", 500, "@@@"));
}
