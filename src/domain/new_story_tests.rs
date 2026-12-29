use super::*;

fn field(kind: FormKind) -> FormField {
    FormField {
        id: "x".into(),
        name: "Team".into(),
        kind,
        is_required: true,
    }
}

fn options() -> Vec<Choice> {
    [("1", "Cards"), ("2", "Refunds")]
        .map(|(via, label)| Choice {
            via: via.into(),
            label: label.into(),
        })
        .into()
}

#[test]
fn values_have_the_form_that_jira_wants_and_can_be_read_again() {
    let cases = [
        (FormKind::Text, " a b ", json!("a b"), "a b"),
        (
            FormKind::LongText,
            "# A\n\nb",
            json!("# A\n\nb"),
            "# A\n\nb",
        ),
        (FormKind::Number, "2.5", json!(2.5), "2.5"),
        (
            FormKind::Date,
            "2026-12-31",
            json!("2026-12-31"),
            "2026-12-31",
        ),
        (FormKind::One(options()), "2", json!({"id": "2"}), "Refunds"),
        (
            FormKind::Many(options()),
            "1",
            json!([{"id": "1"}]),
            "Cards",
        ),
        (
            FormKind::Person(options()),
            "1",
            json!({"accountId": "1"}),
            "Cards",
        ),
        (FormKind::Labels, "a  b", json!(["a", "b"]), "a b"),
        (
            FormKind::Labels,
            "a, b,c ,",
            json!(["a", "b", "c"]),
            "a b c",
        ),
        (
            FormKind::Parent,
            "pay-12",
            json!({"key": "PAY-12"}),
            "PAY-12",
        ),
    ];
    for (kind, typed, value, shown) in cases {
        let field = field(kind);
        assert_eq!(field.value(typed, None), Ok(Some(value.clone())), "{typed}");
        assert_eq!(field.shown(&value), shown, "{typed}");
    }
}

#[test]
fn all_people_are_shown() {
    let person = field(FormKind::Person(options()));
    let several = json!({"accountId": "2", "others": ["1"]});
    assert_eq!(person.shown(&several), "Refunds, Cards");
}

#[test]
fn a_label_that_has_a_comma_already_stays_whole() {
    let labels = field(FormKind::Labels);
    let before = json!(["a,b", "c", "a,b,x"]);
    for (typed, expected) in [
        ("a,b c,d", json!(["a,b", "c", "d"])),
        ("a,b, web", json!(["a,b", "web"])),
        ("web,a,b,c", json!(["web", "a,b", "c"])),
        (",a,b,x,", json!(["a,b,x"])),
        ("a,bc", json!(["a", "bc"])),
    ] {
        let value = labels.value(typed, Some(&before));
        assert_eq!(value, Ok(Some(expected)), "{typed}");
    }
}

/// Two commas alone are no label.
#[test]
fn only_commas_are_no_labels() {
    let labels = field(FormKind::Labels);
    assert_eq!(labels.value(" , ,", None), Ok(Some(json!([]))));
}

#[test]
fn a_wrong_value_is_explained() {
    let cases = [
        (
            FormKind::Number,
            "many",
            "Team has to be a number, such as 2.5.",
        ),
        (
            FormKind::Number,
            "NaN",
            "Team has to be a number, such as 2.5.",
        ),
        (
            FormKind::Date,
            "31.12.",
            "Team has to be a date, such as 2026-12-31.",
        ),
        (
            FormKind::One(options()),
            "3",
            "Team has to be one of the options.",
        ),
        (
            FormKind::Parent,
            "epic",
            "Team has to be the key of an epic, such as PAY-12.",
        ),
    ];
    for (kind, typed, text) in cases {
        assert_eq!(field(kind).value(typed, None), Err(text.into()));
    }
}

#[test]
fn an_empty_text_is_no_value() {
    assert_eq!(field(FormKind::Number).value("  ", None), Ok(None));
    for value in [json!(null), json!(" "), json!([])] {
        assert!(is_empty(&value), "{value}");
    }
    assert!(!is_empty(&json!({"id": "1"})));
}

#[test]
fn only_required_fields_are_missing() {
    let optional = FormField {
        id: "labels".into(),
        is_required: false,
        ..field(FormKind::Labels)
    };
    let form = StoryForm {
        projects: Vec::new(),
        is_public: false,
        notes: Vec::new(),
        project: "PAY".into(),
        kinds: vec!["Story".into()],
        kind: "Story".into(),
        fields: vec![field(FormKind::Text), optional],
        cannot: Vec::new(),
        text: None,
        has_estimate: true,
    };

    assert_eq!(form.missing(&BTreeMap::new()), ["Team"]);
    let filled = BTreeMap::from([("x".to_string(), json!("a"))]);
    assert_eq!(form.missing(&filled), [] as [&str; 0]);
    assert_eq!(form.refusal(), None);
}

/// Labels of GitHub can have spaces.
#[test]
fn names_have_a_comma_between_them() {
    let names = field(FormKind::Names);
    let value = names.value(" bug, good first issue ,,", None);
    let value = value.expect("good").expect("a value");
    assert_eq!(value, json!(["bug", "good first issue"]));
    assert_eq!(names.shown(&value), "bug, good first issue");
    assert_eq!(names.value(" , ", None), Ok(None));
}

/// GitHub takes a comma in a name, and nobody typed this one here.
#[test]
fn a_name_that_was_there_keeps_its_comma() {
    let names = field(FormKind::Names);
    let before = json!(["bug, urgent", "bug"]);
    for (typed, wanted) in [
        ("bug, urgent, bug, tax", vec!["bug, urgent", "bug", "tax"]),
        ("tax ,bug, urgent ", vec!["tax", "bug, urgent"]),
        // Another name that only begins like it.
        ("bug, urgently", vec!["bug", "urgently"]),
        ("urgent, bug", vec!["urgent", "bug"]),
    ] {
        let value = names.value(typed, Some(&before));
        assert_eq!(value, Ok(Some(json!(wanted))), "{typed}");
    }
    let shown = names.shown(&before);
    assert_eq!(names.value(&shown, Some(&before)), Ok(Some(before)));
}
