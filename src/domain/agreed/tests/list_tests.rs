use super::*;

#[test]
fn each_criterion_of_the_story_is_open_at_first() {
    let list = list();
    let texts: Vec<&str> = list.points().iter().map(Point::criterion).collect();
    assert_eq!(texts, [VISA, LOG, LOOKS]);
    assert_eq!(states(&list), [State::Open, State::Open, State::Open]);
    assert_eq!(list.left(), Left::Check);
    assert_eq!(numbers(&list, Left::Check), [1, 2, 3]);
}

/// Proofs know a criterion by its text too, so two checks for one text could not both count.
#[test]
fn the_same_text_twice_is_one_criterion() {
    let list = Agreed::of(&criteria(&[VISA, LOG, " Visa  works\n"]));
    assert_eq!(numbers(&list, Left::Check), [1, 2]);
    assert_eq!(list.points()[0].criterion(), VISA);
}

#[test]
fn a_story_without_criteria_leaves_nothing_to_do() {
    assert_eq!(Agreed::of(&[]).left(), Left::Nothing);
}

#[test]
fn both_agents_agree_step_by_step() {
    let list = proposed();
    let (visa, secrets) = (test("pays with a Visa card"), run("Secrets"));
    let button = look("the button to pay");
    assert_eq!(
        states(&list),
        [&visa, &secrets, &button].map(|way| State::Proposed(way.clone()))
    );
    assert_eq!(list.left(), Left::Reading);

    let list = objected();
    let objection = words("It never reads a log.");
    assert_eq!(
        states(&list),
        [
            State::Settled(visa.clone()),
            State::Objected {
                way: secrets,
                objection: objection.clone()
            },
            State::Settled(button.clone())
        ]
    );
    assert_eq!(list.left(), Left::Reply);
    assert_eq!(numbers(&list, Left::Reply), [2]);

    let better = a_test("reads the log after a payment");
    let list = replied(&json!([{ "number": 2, "check": better, "reason": null }]));
    // Nobody has asked the reviewer about this one, so it isn't settled.
    let other = changed(test("reads the log after a payment"), None);
    assert_eq!(
        states(&list),
        [State::Settled(visa), other, State::Settled(button)]
    );
    assert_eq!(list.left(), Left::Nothing);
}

#[test]
fn the_user_decides_with_both_sides_when_the_agents_do_not_agree() {
    let list = replied(&kept());
    let disputed = State::Disputed {
        way: run("Secrets"),
        objection: words("It never reads a log."),
        reason: Some(words("The log is a file of the repo.")),
    };
    assert_eq!(state(&list, LOG), disputed);
    assert_eq!(list.left(), Left::Decision);
    assert_eq!(numbers(&list, Left::Decision), [2]);

    let list = decided(list, LOG, look("the log"));
    assert_eq!(state(&list, LOG), State::ByUser(look("the log")));
    assert_eq!(list.left(), Left::Nothing);
}

#[test]
fn an_objection_without_an_answer_goes_to_the_user() {
    let list = given_up(objected(), Left::Reply);
    let disputed = State::Disputed {
        way: run("Secrets"),
        objection: words("It never reads a log."),
        reason: None,
    };
    assert_eq!(state(&list, LOG), disputed);
    assert_eq!(
        state(&list, VISA),
        State::Settled(test("pays with a Visa card"))
    );
}

/// Otherwise the list would wait for an agent for ever.
#[test]
fn what_no_agent_did_goes_to_the_user() {
    let nobody_proposed = given_up(list(), Left::Check);
    assert_eq!(states(&nobody_proposed), vec![State::NotProposed; 3]);
    assert_eq!(numbers(&nobody_proposed, Left::Decision), [1, 2, 3]);
    assert_eq!(nobody_proposed.left(), Left::Decision);
    assert_eq!(nobody_proposed.points()[0].way(), None);

    let nobody_read = given_up(proposed(), Left::Reading);
    assert_eq!(state(&nobody_read, LOG), State::NotRead(run("Secrets")));
    assert_eq!(numbers(&nobody_read, Left::Decision), [1, 2, 3]);
    assert_eq!(nobody_read.points()[1].way(), Some(&run("Secrets")));

    // A late answer changes neither.
    let late = read_checks(&checks(), &list()).expect("an answer");
    assert_eq!(nobody_proposed.clone().with(&late), nobody_proposed);
    let late = read_objections(&objections(), &proposed()).expect("an answer");
    assert_eq!(nobody_read.clone().with(&late), nobody_read);
}

/// The story can change and the user can decide while an agent works.
#[test]
fn only_what_an_agent_was_asked_about_goes_to_the_user() {
    let mine = look("the log");
    let four = criteria(&["Amex works", VISA, LOG, LOOKS]);
    for (asked, left) in [
        (list(), Left::Check),
        (proposed(), Left::Reading),
        (objected(), Left::Reply),
    ] {
        let failed = unanswered(&asked, left);
        let now = decided(asked, LOG, mine.clone()).for_story(&four);
        let now = now.with(&failed);
        assert_eq!(state(&now, "Amex works"), State::Open, "{left:?}");
        assert_eq!(state(&now, LOG), State::ByUser(mine.clone()), "{left:?}");
    }

    // Nobody has read the new check of a criterion that came back.
    let failed = unanswered(&proposed(), Left::Reading);
    let mut other = checks();
    other[1]["check"]["what"] = "Another run".into();
    let now = list_with(&other).with(&failed);
    assert_eq!(state(&now, LOG), State::Proposed(run("Another run")));
    assert_eq!(numbers(&now, Left::Decision), [1, 3]);
}

#[test]
fn only_what_an_agent_failed_to_do_goes_to_the_user() {
    let others = [Left::Check, Left::Reading, Left::Reply, Left::Decision];
    for list in [list(), proposed(), objected()] {
        for left in others.into_iter().filter(|left| *left != list.left()) {
            assert_eq!(given_up(list.clone(), left), list, "{left:?}");
        }
    }

    let four = criteria(&[VISA, LOG, LOOKS, "Amex works"]);
    let list = replied(&kept()).for_story(&four);
    let list = given_up(list, Left::Check);
    assert_eq!(numbers(&list, Left::Decision), [2, 4]);
    assert_eq!(list.left(), Left::Decision);
}

/// The user gets one question about all that is left.
#[test]
fn the_user_comes_after_the_agents() {
    let list = replied(&kept()).for_story(&criteria(&[VISA, LOG, LOOKS, "Amex works"]));
    assert_eq!(numbers(&list, Left::Decision), [2]);
    assert_eq!(numbers(&list, Left::Check), [4]);
    assert_eq!(list.left(), Left::Check);

    let answer = json!([{ "number": 4, "check": a_test("pays with Amex") }]);
    let list = list
        .clone()
        .with(&read_checks(&answer, &list).expect("an answer"));
    assert_eq!(list.left(), Left::Reading);
    let answer = json!([{ "number": 4, "objection": "It only shows Visa." }]);
    let list = list
        .clone()
        .with(&read_objections(&answer, &list).expect("an answer"));
    assert_eq!(numbers(&list, Left::Decision), [2]);
    assert_eq!(list.left(), Left::Reply);
}

#[test]
fn the_check_of_the_user_counts_in_every_state() {
    let mine = || look("the log");
    let better = json!([{ "number": 2, "check": a_test("reads the log"), "reason": null }]);
    for list in [
        list(),
        given_up(list(), Left::Check),
        proposed(),
        given_up(proposed(), Left::Reading),
        objected(),
        replied(&kept()),
        replied(&better),
    ] {
        let list = decided(list, LOG, mine());
        assert_eq!(state(&list, LOG), State::ByUser(mine()));
        for left in [Left::Check, Left::Reading, Left::Reply, Left::Decision] {
            assert!(!numbers(&list, left).contains(&2), "{left:?}");
        }
        let list = given_up(list, Left::Nothing);
        assert_eq!(list.points()[1].way(), Some(&mine()));
    }
    let twice = decided(decided(list(), LOG, mine()), LOG, run("Logs"));
    assert_eq!(state(&twice, LOG), State::ByUser(run("Logs")));
}

#[test]
fn nobody_can_decide_about_a_criterion_that_is_gone() {
    let gone = CriterionId::of("Amex works");
    assert_eq!(list().decided(&gone, run("Tests")), None);
}

/// The agents work for minutes, and the user can decide meanwhile.
#[test]
fn an_answer_from_before_the_user_decided_changes_nothing() {
    let mine = || look("the log");
    let list = list();
    let late = read_checks(&checks(), &list).expect("an answer");
    let after = decided(list, LOG, mine()).with(&late);
    assert_eq!(state(&after, LOG), State::ByUser(mine()));
    assert_eq!(
        state(&after, VISA),
        State::Proposed(test("pays with a Visa card"))
    );

    let list = proposed();
    let late = read_objections(&objections(), &list).expect("an answer");
    let after = decided(list, LOG, mine()).with(&late);
    assert_eq!(state(&after, LOG), State::ByUser(mine()));

    let list = objected();
    let late = read_replies(&kept(), &list).expect("an answer");
    let after = decided(list, LOG, mine()).with(&late);
    assert_eq!(state(&after, LOG), State::ByUser(mine()));
}

/// Otherwise the reviewer could object again, or a late answer could be about another check.
#[test]
fn an_answer_counts_only_once_and_only_for_what_was_asked() {
    let asked = proposed();
    let objections = read_objections(&objections(), &asked).expect("an answer");
    let list = replied(&kept());
    assert_eq!(list.clone().with(&objections), list);

    let mut other = checks();
    other[1]["check"]["what"] = "Another run".into();
    let another = list_with(&other);
    assert_eq!(
        state(&another.with(&objections), LOG),
        State::Proposed(run("Another run"))
    );
}

fn list_with(checks: &Value) -> Agreed {
    let list = list();
    let answers = read_checks(checks, &list).expect("an answer");
    list.with(&answers)
}

#[test]
fn only_new_criteria_are_open_when_the_story_changes() {
    let was = replied(&kept());
    let now = criteria(&["The button is green", LOG, " Visa works ", "Amex works"]);
    let list = was.clone().for_story(&now);

    let texts: Vec<&str> = list.points().iter().map(Point::criterion).collect();
    assert_eq!(
        texts,
        ["The button is green", LOG, " Visa works ", "Amex works"]
    );
    assert_eq!(
        states(&list),
        [
            State::Open,
            state(&was, LOG),
            state(&was, VISA),
            State::Open
        ]
    );
    // An answer names them by their new numbers.
    assert_eq!(numbers(&list, Left::Check), [1, 4]);
}

#[test]
fn an_answer_finds_its_criterion_after_the_story_changed() {
    let list = list();
    let late = read_checks(&checks(), &list).expect("an answer");
    let list = list.for_story(&criteria(&["Amex works", LOG])).with(&late);
    assert_eq!(
        states(&list),
        [State::Open, State::Proposed(run("Secrets"))]
    );
}

/// Somebody can take back a change of the story, and nobody else knows the words of the user.
#[test]
fn the_check_of_the_user_comes_back_with_its_criterion() {
    let mine = look("the log");
    let list = decided(proposed(), LOG, mine.clone());
    let without = list.for_story(&criteria(&[VISA]));
    assert_eq!(without.points().len(), 1);
    let gone = CriterionId::of(LOG);
    assert_eq!(without.clone().decided(&gone, run("Tests")), None);

    let still = without.for_story(&criteria(&[LOOKS]));
    let back = still.for_story(&criteria(&[VISA, LOG]));
    assert_eq!(states(&back), [State::Open, State::ByUser(mine)]);

    // The newest word counts.
    let list = decided(back, LOG, run("Logs"));
    let back = list
        .for_story(&criteria(&[VISA]))
        .for_story(&criteria(&[LOG]));
    assert_eq!(states(&back), [State::ByUser(run("Logs"))]);
}

#[test]
fn a_point_tells_its_check() {
    assert_eq!(list().points()[0].way(), None);
    let secrets = run("Secrets");
    let better = json!([{ "number": 2, "check": a_test("reads the log"), "reason": null }]);
    assert_eq!(proposed().points()[1].way(), Some(&secrets));
    assert_eq!(objected().points()[1].way(), Some(&secrets));
    assert_eq!(replied(&kept()).points()[1].way(), Some(&secrets));
    assert_eq!(
        replied(&better).points()[1].way(),
        Some(&test("reads the log"))
    );
}

#[test]
fn a_list_never_prints_its_texts() {
    let list = decided(replied(&kept()), VISA, look("the page"));
    let list = list.for_story(&criteria(&[LOG]));
    let printed = format!("{list:?}");
    for text in ["Visa", "card", "Secrets", "reads", "file", "page"] {
        assert!(!printed.contains(text), "{text}: {printed}");
    }
}

/// Whoever goes on has read the list with both sides.
#[test]
fn going_on_takes_the_checks_of_the_agent_that_plans() {
    let list = replied(&kept());
    let list = list.clone().with(&accepted(&list));
    assert_eq!(state(&list, LOG), State::ByUser(run("Secrets")));
    assert_eq!(list.left(), Left::Nothing);
    let settled = State::Settled(test("pays with a Visa card"));
    assert_eq!(state(&list, VISA), settled);

    let list = given_up(proposed(), Left::Reading);
    let list = list.clone().with(&accepted(&list));
    assert_eq!(state(&list, LOG), State::ByUser(run("Secrets")));

    // There is nothing to take, and that is a decision too.
    let list = given_up(self::list(), Left::Check);
    let list = list.clone().with(&accepted(&list));
    assert_eq!(state(&list, LOG), State::Without);
    assert_eq!(list.left(), Left::Nothing);
    let all = criteria(&[VISA, LOG]);
    let back = list.for_story(&criteria(&[VISA])).for_story(&all);
    assert_eq!(state(&back, LOG), State::Without);
}

#[test]
fn what_the_user_says_in_words_becomes_a_check_that_nobody_asks_about_again() {
    for was in [
        given_up(list(), Left::Check),
        given_up(proposed(), Left::Reading),
        replied(&kept()),
        given_up(objected(), Left::Reply),
    ] {
        let told = was.clone().with(&told(&was));
        assert_eq!(told.left(), Left::Check);
        assert!(numbers(&told, Left::Check).contains(&2));
        assert_eq!(told.points()[1].way(), None);

        let entries = checks().as_array().expect("a list").clone();
        let open = numbers(&told, Left::Check);
        let is_open = |entry: &Value| open.contains(&entry["number"].as_u64().expect("a number"));
        let answer = Value::from_iter(entries.into_iter().filter(is_open));
        let list = told
            .clone()
            .with(&read_checks(&answer, &told).expect("an answer"));
        assert_eq!(state(&list, LOG), State::AsTold(run("Secrets")));
        assert_eq!(list.points()[1].way(), Some(&run("Secrets")));
        assert_eq!(list.left(), Left::Nothing);
        assert_eq!(list.clone().with(&self::told(&list)), list);

        let without = list.clone().for_story(&criteria(&[VISA]));
        let back = without.for_story(&criteria(&[VISA, LOG]));
        assert_eq!(state(&back, LOG), State::AsTold(run("Secrets")));
    }
}

/// The user sees again what they have seen before.
#[test]
fn words_that_no_agent_can_put_into_a_check_go_back_to_the_user() {
    for was in [
        given_up(list(), Left::Check),
        given_up(proposed(), Left::Reading),
        given_up(objected(), Left::Reply),
    ] {
        let told = was.clone().with(&told(&was));
        assert_eq!(given_up(told, Left::Check), was);
    }
}

/// The agent that plans should know what the words of the user are about.
#[test]
fn the_words_of_the_user_keep_what_they_are_about() {
    let list = replied(&kept());
    let list = list.clone().with(&told(&list));
    let told = State::Told {
        way: Some(run("Secrets")),
        objection: Some(words("It never reads a log.")),
    };
    assert_eq!(state(&list, LOG), told);
}
