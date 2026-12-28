use super::*;

fn slide() -> Slide {
    Slide {
        better: "Refunds arrive on the same day\nNobody has to ask for them.".into(),
        for_whom: "customers".into(),
        details: vec!["No form any more".into(), "A mail says it".into()],
        picture: Some("/home/demo/refund.png".into()),
        show: "Pay\nAsk for a refund".into(),
        ..Slide::of(&done("PAY-1", "Refunds"))
    }
}

#[test]
fn a_text_that_nobody_changed_gives_the_same_slide() {
    for slide in [slide(), Slide::of(&done("PAY-1", "Refunds"))] {
        assert_eq!(slide.with_text(&slide.to_text()), slide);
    }
}

#[test]
fn every_part_can_be_changed() {
    let text = slide().to_text();
    let changes = [
        ("same day", "next day"),
        ("customers", "shops"),
        ("No form any more", "No call any more"),
        ("refund.png", "other.png"),
        ("Pay\n", "Buy\n"),
    ];
    for (was, now) in changes {
        let changed = slide().with_text(&text.replace(was, now));

        assert_ne!(changed, slide(), "{was}");
        assert_eq!(changed.to_text(), text.replace(was, now), "{was}");
    }
}

/// Whoever removes a name wants to keep what stands below it.
#[test]
fn no_line_of_the_user_gets_lost() {
    let text = slide().to_text();
    let names: Vec<&str> = text.lines().filter(|line| line.starts_with("# ")).collect();
    assert_eq!(names.len(), 5);
    for name in names {
        let changed = slide().with_text(&text.replace(name, ""));

        let all = changed.to_text();
        for line in text.lines().filter(|line| *line != name) {
            assert!(all.contains(line), "{name}: {line}");
        }
    }
    let changed = slide().with_text("Only this\nand that");
    assert_eq!(changed.better, "Only this\nand that");
    assert_eq!((changed.details, changed.picture), (Vec::new(), None));
}

#[test]
fn a_line_that_looks_like_a_name_is_only_text() {
    let own = Slide {
        better: "# Faster\n#1 of all".into(),
        ..slide()
    };

    assert_eq!(own.with_text(&own.to_text()), own);
}

/// The path of a picture can have spaces, and only one line of it can be a path.
#[test]
fn odd_texts_do_no_harm() {
    let text = slide().to_text().replace('\n', "\r\n");
    assert_eq!(slide().with_text(&text), slide());

    let text = slide()
        .to_text()
        .replace("/home/demo/refund.png", "  /home/demo/my refund.png  \n");
    let picture = slide().with_text(&text).picture;
    assert_eq!(picture.as_deref(), Some("/home/demo/my refund.png"));

    let empty = slide().with_text("");
    assert_eq!((empty.better.as_str(), empty.show.as_str()), ("", ""));
}
