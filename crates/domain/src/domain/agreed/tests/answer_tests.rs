use super::*;

fn no_checks(answer: &Value) -> NoAnswer {
    read_checks(answer, &list()).expect_err("no answer").why
}

/// What becomes of the list if the agent isn't asked again.
fn kept_of(read: Result<Answers, NotWhole>, list: Agreed, left: Left) -> Vec<State> {
    let said = read.expect_err("no whole answer").said;
    let answers = said.with_rest(&list, left);
    states(&list.with(&answers))
}

/// The answer after a change of one of its parts.
fn with_change(answer: &Value, change: impl FnOnce(&mut Value)) -> Value {
    let mut answer = answer.clone();
    change(&mut answer);
    answer
}

fn without_the_last(answer: &Value) -> Value {
    let mut entries = answer.as_array().expect("a list").clone();
    entries.pop();
    entries.into()
}

#[test]
fn a_criterion_can_not_be_dropped_joined_or_made_up() {
    let number = |index: usize, number: Value| {
        with_change(&checks(), |answer| answer[index]["number"] = number)
    };
    assert_eq!(no_checks(&json!([])), NoAnswer::LeftOut);
    assert_eq!(no_checks(&without_the_last(&checks())), NoAnswer::LeftOut);
    assert_eq!(no_checks(&number(2, json!(1))), NoAnswer::Twice);
    for made_up in [0, 4, u64::MAX] {
        assert_eq!(no_checks(&number(2, json!(made_up))), NoAnswer::NotAsked);
    }
    for unclear in [
        json!("3"),
        json!(3.0),
        json!(-3),
        json!([2, 3]),
        json!(null),
    ] {
        assert_eq!(no_checks(&number(2, unclear)), NoAnswer::Form);
    }
}

/// A plan costs money, and the reviewer reads each check anyway.
#[test]
fn the_good_checks_stay_if_another_one_is_missing() {
    let [visa, log, looks]: [State; 3] = states(&proposed()).try_into().expect("three");
    let kept = |answer: &Value| kept_of(read_checks(answer, &list()), list(), Left::Check);
    assert_eq!(
        kept(&without_the_last(&checks())),
        [visa.clone(), log, State::NotProposed]
    );
    let change = |change: fn(&mut Value)| with_change(&checks(), change);
    for bad in [
        change(|answer| answer[1]["check"]["what"] = json!(" ")),
        change(|answer| answer[1]["check"]["what"] = json!("long ".repeat(1_000))),
        change(|answer| answer[1]["check"] = json!({ "kind": "test", "what": "a", "path": null })),
        change(|answer| answer[1]["check"]["kind"] = json!("change")),
        change(|answer| answer[1]["check"] = json!(["run", "Secrets", null])),
        change(|answer| answer[1] = json!("Secrets")),
        change(|answer| answer[1]["number"] = json!("2")),
        // Nobody knows which of both counts.
        json!([checks()[0], checks()[1], checks()[1], checks()[2]]),
        json!([
            checks()[1],
            checks()[0],
            checks()[1],
            checks()[1],
            checks()[2]
        ]),
    ] {
        let expected = [visa.clone(), State::NotProposed, looks.clone()];
        assert_eq!(kept(&bad), expected, "{bad}");
    }
}

/// If the agent has counted in another way, each number can be that of another criterion.
#[test]
fn nothing_counts_from_an_answer_with_a_number_that_nobody_gave() {
    let shifted = with_change(&checks(), |answer| {
        for (number, entry) in answer
            .as_array_mut()
            .expect("a list")
            .iter_mut()
            .enumerate()
        {
            entry["number"] = json!(number);
        }
    });
    let not_whole = read_checks(&shifted, &list()).expect_err("no answer");
    assert_eq!(not_whole.why, NoAnswer::NotAsked);
    assert_eq!(not_whole.said, Answers::default());
    let bad_too = with_change(&shifted, |answer| answer[2]["check"]["what"] = json!(""));
    let not_whole = read_checks(&bad_too, &list()).expect_err("no answer");
    assert_eq!(not_whole.said, Answers::default());

    let one_more = with_change(&objections(), |answer| answer[2]["number"] = json!(4));
    let kept = kept_of(
        read_objections(&one_more, &proposed()),
        proposed(),
        Left::Reading,
    );
    assert_eq!(kept, states(&given_up(proposed(), Left::Reading)));
}

/// Nobody reads these checks again. If an agent leaves one out and counts on, each of the next
/// ones would stay at the wrong criterion.
#[test]
fn an_answer_to_the_words_of_the_user_only_counts_as_a_whole() {
    let list = given_up(list(), Left::Check);
    let list = list.clone().with(&told(&list));
    let counted_on = json!([
        checks()[0],
        { "number": 2, "check": checks()[2]["check"] },
    ]);
    for answer in [counted_on, without_the_last(&checks())] {
        let not_whole = read_checks(&answer, &list).expect_err("no answer");
        assert_eq!(not_whole.why, NoAnswer::LeftOut);
        assert_eq!(not_whole.said, Answers::default());
    }

    // The same if only one of them comes from the user.
    let one = Agreed::of(&criteria(&[LOG]));
    let one = given_up(one, Left::Check);
    let one = one.clone().with(&told(&one));
    let mixed = one.for_story(&criteria(&[VISA, LOG, LOOKS]));
    let read = read_checks(&without_the_last(&checks()), &mixed);
    assert_eq!(read.expect_err("no answer").said, Answers::default());
    assert!(read_checks(&checks(), &mixed).is_ok());
}

/// What the others say about the rest counts too.
#[test]
fn the_good_objections_and_replies_stay_as_well() {
    let missing = without_the_last(&objections());
    let read = read_objections(&missing, &proposed());
    let [visa, log, _]: [State; 3] = states(&objected()).try_into().expect("three");
    let unread = State::NotRead(look("the button to pay"));
    assert_eq!(
        kept_of(read, proposed(), Left::Reading),
        [visa, log, unread]
    );

    let all = with_change(&objections(), |answer| {
        answer[2]["objection"] = json!("Which one?");
    });
    let list = proposed();
    let list = list
        .clone()
        .with(&read_objections(&all, &list).expect("an answer"));
    let [_, _, looks]: [State; 3] = states(&given_up(list.clone(), Left::Reply))
        .try_into()
        .expect("three");
    let kept = states(&replied(&kept()));
    let read = read_replies(&super::kept(), &list);
    assert_eq!(
        kept_of(read, list, Left::Reply),
        [kept[0].clone(), kept[1].clone(), looks]
    );
}

#[test]
fn the_order_of_an_answer_does_not_matter() {
    let mut entries = checks().as_array().expect("a list").clone();
    entries.reverse();
    let list = list();
    let answers = read_checks(&entries.into(), &list).expect("an answer");
    assert_eq!(list.with(&answers), proposed());
}

/// Nobody may talk about what is agreed already.
#[test]
fn an_agent_only_speaks_about_what_it_was_asked() {
    let list = replied(&kept()).for_story(&criteria(&[VISA, LOG, LOOKS, "Amex works"]));
    let check = |number: u64| json!({ "number": number, "check": a_test("pays with Amex") });
    let read = |answer: Value| read_checks(&answer, &list);
    assert!(read(json!([check(4)])).is_ok());
    for other in [1, 2] {
        let answer = json!([check(4), check(other)]);
        let not_whole = read(answer).expect_err("no answer");
        assert_eq!(not_whole.why, NoAnswer::NotAsked);
    }

    let mine = decided(proposed(), LOG, look("the log"));
    let read = |answer: &Value| read_objections(answer, &mine);
    let not_whole = read(&objections()).expect_err("no answer");
    assert_eq!(not_whole.why, NoAnswer::NotAsked);
    let mut entries = objections().as_array().expect("a list").clone();
    entries.remove(1);
    assert!(read(&entries.into()).is_ok());

    let reply = json!([{ "number": 1, "check": null, "reason": "It is fine." }]);
    let not_whole = read_replies(&reply, &objected()).expect_err("no answer");
    assert_eq!(not_whole.why, NoAnswer::NotAsked);
}

/// An agent that repeats everything says nothing new about what is settled.
#[test]
fn a_repeated_check_only_counts_where_one_is_missing() {
    let list = replied(&kept()).for_story(&criteria(&[VISA, LOG, LOOKS, "Amex works"]));
    let amex = json!({ "number": 4, "check": a_test("pays with Amex") });
    let mut all = checks();
    all.as_array_mut().expect("a list").push(amex.clone());
    assert_eq!(
        read_repeated_checks(&all, &list),
        read_checks(&json!([amex]), &list)
    );
    assert!(read_repeated_checks(&json!([amex]), &list).is_ok());

    // The numbers can be from before the story changed.
    let other = with_change(&all, |answer| answer[0]["check"]["what"] = json!("pays"));
    let unknown = with_change(&all, |answer| answer[0]["number"] = json!(5));
    for bad in [other, unknown] {
        let not_whole = read_repeated_checks(&bad, &list).expect_err("no answer");
        assert_eq!(not_whole.why, NoAnswer::NotAsked);
        assert_eq!(not_whole.said, Answers::default());
    }
}

#[test]
fn a_check_needs_its_words_and_a_test_its_place() {
    let check = |index: usize, part: &str, value: Value| {
        with_change(&checks(), |answer| answer[index]["check"][part] = value)
    };
    for index in 0..3 {
        assert_eq!(
            no_checks(&check(index, "what", json!(" "))),
            NoAnswer::NoWords
        );
        let long = json!("long ".repeat(1_000));
        assert_eq!(no_checks(&check(index, "what", long)), NoAnswer::TooLong);
    }
    for nowhere in [json!(null), json!(""), json!("\u{200b}")] {
        assert_eq!(no_checks(&check(0, "path", nowhere)), NoAnswer::NoPlace);
    }
}

/// Never guess what an agent has meant.
#[test]
fn another_form_is_no_answer() {
    let with = |name: &str, value: Value| with_change(&checks(), |answer| answer[0][name] = value);
    let in_check = |name: &str, value: Value| {
        with_change(&checks(), |answer| answer[0]["check"][name] = value)
    };
    let wrong = [
        json!(null),
        json!({ "checks": checks() }),
        json!("Tests for all"),
        with_change(&checks(), |answer| answer[0] = json!([1, a_test("pays")])),
        with("check", json!(null)),
        with("check", json!(["test", "pays", "tests/pay.rs"])),
        with("criterion", json!("Visa works a bit")),
        in_check("kind", json!("change")),
        in_check("what", json!(null)),
        in_check("instead", json!("nothing")),
    ];
    for answer in wrong {
        assert_eq!(no_checks(&answer), NoAnswer::Form, "{answer}");
    }

    let with_doubt = with_change(&objections(), |answer| answer[0]["doubt"] = json!("Maybe"));
    for answer in [json!([[1, null], [2, null], [3, null]]), with_doubt] {
        let read = read_objections(&answer, &proposed());
        assert_eq!(read.expect_err("no answer").why, NoAnswer::Form, "{answer}");
    }
    let listed = json!([{ "number": 2, "check": ["run", "Logs", null], "reason": null }]);
    let with_doubt = with_change(&kept(), |answer| answer[0]["doubt"] = json!("Maybe"));
    for answer in [listed, with_doubt] {
        let read = read_replies(&answer, &objected());
        assert_eq!(read.expect_err("no answer").why, NoAnswer::Form, "{answer}");
    }
}

/// Silence is no yes.
#[test]
fn the_reviewer_has_a_word_about_each_check() {
    let read = |answer: &Value| {
        let read = read_objections(answer, &proposed());
        read.err().map(|not_whole| not_whole.why)
    };
    assert_eq!(
        read(&without_the_last(&objections())),
        Some(NoAnswer::LeftOut)
    );
    let missing = json!([{ "number": 1 }, { "number": 2 }, { "number": 3 }]);
    assert_eq!(read(&missing), Some(NoAnswer::Form));
    let blank = with_change(&objections(), |answer| answer[1]["objection"] = json!(" "));
    assert_eq!(read(&blank), Some(NoAnswer::NoReason));
}

#[test]
fn a_reply_keeps_the_check_with_a_reason_or_gives_another_one() {
    let read = |check: Value, reason: Value| {
        let list = objected();
        let answer = json!([{ "number": 2, "check": check, "reason": reason }]);
        let read = read_replies(&answer, &list).map_err(|not_whole| not_whole.why);
        read.map(|replies| state(&list.with(&replies), LOG))
    };
    let same = || json!({ "kind": "run", "what": " secrets. ", "path": null });
    for reason in [json!(null), json!(""), json!("-")] {
        let kept = read(json!(null), reason.clone());
        assert_eq!(kept, Err(NoAnswer::NoReason), "{reason}");
        // To repeat it is no answer to the objection.
        assert_eq!(read(same(), reason), Err(NoAnswer::NoReason));
    }
    let disputed = State::Disputed {
        way: run("Secrets"),
        objection: words("It never reads a log."),
        reason: Some(words("It does.")),
    };
    assert_eq!(read(json!(null), json!("It does.")), Ok(disputed.clone()));
    assert_eq!(read(same(), json!("It does.")), Ok(disputed));

    // Nobody else says whether the new one answers the objection.
    let other = || a_test("reads the log");
    let with = |reason| Ok(changed(test("reads the log"), reason));
    assert_eq!(
        read(other(), json!("This is clearer.")),
        with(Some("This is clearer."))
    );
    assert_eq!(read(other(), json!(null)), with(None));
    assert_eq!(read(other(), json!(" ")), with(None));

    let nowhere = json!({ "kind": "test", "what": "reads the log", "path": null });
    assert_eq!(read(nowhere, json!(null)), Err(NoAnswer::NoPlace));
}

/// It would answer an objection without a word about it.
#[test]
fn a_check_in_another_spelling_is_the_same() {
    let secrets = || run("Secrets");
    for same in [
        "Secrets.",
        "secrets",
        "\"Secrets\"",
        "`Secrets`",
        "Secrets !",
    ] {
        assert!(secrets().is_same(&run(same)), "{same}");
    }
    let shows = |shows| test(shows);
    assert!(shows("Pays, with a card.").is_same(&shows("pays with a (card)")));
    let at = |path| Way::test("pays", Some(path)).expect("a check");
    assert!(at("./tests/pay.rs").is_same(&at("tests/pay.rs")));

    // These signs mean something.
    for (one, other) in [
        ("takes < 5 s", "takes > 5 s"),
        ("a == b", "a != b"),
        ("C++ tests", "C# tests"),
        ("gives -5", "gives 5"),
        ("Secrets", "Secrets 2"),
    ] {
        assert!(!run(one).is_same(&run(other)), "{one}, {other}");
        assert!(!shows(one).is_same(&shows(other)), "{one}, {other}");
        assert!(!look(one).is_same(&look(other)), "{one}, {other}");
    }
    assert!(!at("tests/pay.rs").is_same(&at("tests/Pay.rs")));
    assert!(!run("Secrets").is_same(&look("Secrets")));
}

/// Some programs refuse a form in which a part isn't required or others are allowed.
#[test]
fn each_form_names_all_of_its_parts() {
    fn look_into(form: &Value) {
        let kinds = form["type"].as_array().cloned();
        let kinds = kinds.unwrap_or_else(|| vec![form["type"].clone()]);
        if kinds.contains(&json!("object")) {
            let parts = form["properties"].as_object().expect("parts");
            let names: Vec<&String> = parts.keys().collect();
            assert_eq!(form["required"], json!(names));
            assert_eq!(form["additionalProperties"], false);
            parts.values().for_each(look_into);
        } else if kinds.contains(&json!("array")) {
            look_into(&form["items"]);
        } else {
            assert!(
                form["type"].is_string() || form["type"].is_array(),
                "{form}"
            );
        }
    }
    let names = |form: &Value| {
        look_into(form);
        assert_eq!(form["type"], "array");
        form["items"]["required"].clone()
    };
    assert_eq!(names(&checks_shape()), json!(["check", "number"]));
    assert_eq!(names(&objections_shape()), json!(["number", "objection"]));
    assert_eq!(
        names(&replies_shape()),
        json!(["check", "number", "reason"])
    );
    let check = checks_shape()["items"]["properties"]["check"].clone();
    assert_eq!(check["type"], "object");
    assert_eq!(check["required"], json!(["kind", "path", "what"]));
    assert_eq!(
        check["properties"]["kind"]["enum"],
        json!(["test", "run", "look"])
    );
    // Only an answer to an objection can do without one.
    let reply = &replies_shape()["items"]["properties"]["check"];
    assert_eq!(reply["type"], json!(["object", "null"]));
}
