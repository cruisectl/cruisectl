use std::path::Path;

use super::*;
use crate::domain::Kind;

const KINDS: [(&str, Kind); 6] = [
    ("needs_me", Kind::NeedsMe),
    ("finished", Kind::Finished),
    ("failed", Kind::Failed),
    ("reviews", Kind::Review),
    ("comments", Kind::Comment),
    ("pipelines", Kind::Pipeline),
];

fn wanted(text: &str) -> Vec<Kind> {
    let config = Config::parse(text, None).expect("valid");
    let all = KINDS.map(|(_, kind)| kind).into_iter();
    all.filter(|kind| config.notifications.wants(*kind))
        .collect()
}

fn problem(text: &str) -> (usize, String) {
    let problems = Config::parse(text, None).expect_err("a mistake");
    let [problem] = &problems[..] else {
        panic!("{problems:?}");
    };
    (problem.line, problem.message.clone())
}

#[test]
fn the_user_hears_of_everything_or_of_nothing() {
    let all = KINDS.map(|(_, kind)| kind);
    for text in ["", "notifications = true", "[notifications]"] {
        assert_eq!(wanted(text), all, "{text}");
    }
    assert_eq!(wanted("notifications = false"), []);
}

#[test]
fn each_kind_can_be_turned_off_on_its_own() {
    for (name, kind) in KINDS {
        let left = wanted(&format!("[notifications]\n{name} = false"));
        let others: Vec<_> = KINDS.map(|(_, kind)| kind).into();
        let others: Vec<_> = others.into_iter().filter(|other| *other != kind).collect();
        assert_eq!(left, others, "{name}");
    }
}

#[test]
fn a_mistake_in_the_notifications_is_explained() {
    let either = "\"notifications\" must be true or false, or a table like [notifications].";
    assert_eq!(problem("\nnotifications = 1"), (2, either.into()));
    assert_eq!(
        problem("[notifications]\nreviews = \"off\""),
        (2, "\"reviews\" must be true or false.".into())
    );
    assert_eq!(
        problem("[notifications]\nreview = false"),
        (
            2,
            "\"review\" is not a setting. Did you mean \"reviews\"?".into()
        )
    );
}

fn sounds(text: &str) -> Sounds {
    let home = Some(Path::new("/home/me"));
    Config::parse(text, home).expect("valid").sounds
}

#[test]
fn nothing_makes_a_sound_unless_the_user_asks_for_it() {
    for text in [
        "",
        "notifications = true",
        "[notifications]",
        "[notifications]\nsounds = false",
    ] {
        assert_eq!(sounds(text), Sounds::default(), "{text}");
    }
    for text in [
        "[notifications]\nsounds = true",
        "[notifications.sounds]",
        "[notifications.sounds]\nfailed = true",
    ] {
        assert_eq!(sounds(text), Sounds::ours(), "{text}");
    }
}

#[test]
fn each_sound_can_be_an_own_one_or_none() {
    let some = sounds("[notifications.sounds]\nneeds_me = \"~/a.oga\"\nfinished = false");
    let expected = Sounds {
        needs_me: Sound::File("/home/me/a.oga".into()),
        finished: Sound::Off,
        failed: Sound::Ours,
    };
    assert_eq!(some, expected);
    let other = sounds("[notifications.sounds]\nfinished = \"/a.oga\"\nfailed = \"~/b.oga\"");
    let expected = Sounds {
        needs_me: Sound::Ours,
        finished: Sound::File("/a.oga".into()),
        failed: Sound::File("/home/me/b.oga".into()),
    };
    assert_eq!(other, expected);
}

#[test]
fn a_sound_that_is_missing_is_a_warning() {
    let folder = tempfile::tempdir().expect("temp dir");
    let warnings = |name: &str| {
        let text = format!("[notifications.sounds]\nfailed = \"~/{name}\"");
        let config = Config::parse(&text, Some(folder.path())).expect("valid");
        config.warnings
    };
    std::fs::write(folder.path().join("here.oga"), "").expect("write");

    assert_eq!(warnings("here.oga"), Vec::<String>::new());
    let missing = "The sound \"~/gone.oga\" is missing, so you hear the usual one instead.";
    assert_eq!(warnings("gone.oga"), [missing]);
}

#[test]
fn a_mistake_in_the_sounds_is_explained() {
    let either = "\"sounds\" must be true or false, or a table like [notifications.sounds].";
    assert_eq!(
        problem("[notifications]\nsounds = \"loud\""),
        (2, either.into())
    );
    let file = "\"failed\" must be a sound file, like ~/sounds/failed.oga, or false for no sound.";
    // The home folder isn't known here.
    for wrong in ["\"\"", "\"a.oga\"", "3", "\"~kim/a.oga\"", "\"~/a.oga\""] {
        let text = format!("[notifications.sounds]\nfailed = {wrong}");
        assert_eq!(problem(&text), (2, file.into()), "{wrong}");
    }
    let unknown = "\"fail\" is not a setting. Did you mean \"failed\"?";
    assert_eq!(
        problem("[notifications.sounds]\nfail = true"),
        (2, unknown.into())
    );
}

#[test]
fn the_most_urgent_sound_that_is_wanted_is_for_all() {
    let all = KINDS.map(|(_, kind)| kind);
    let tone = |sounds: &Sounds, kinds: &[Kind]| sounds.for_all(kinds).map(|play| play.tone);
    let ours = Sounds::ours();
    for (kind, expected) in all.into_iter().zip([
        Tone::NeedsMe,
        Tone::Finished,
        Tone::Failed,
        Tone::NeedsMe,
        Tone::NeedsMe,
        Tone::Failed,
    ]) {
        assert_eq!(tone(&ours, &[kind]), Some(expected), "{kind:?}");
    }
    assert_eq!(tone(&ours, &all), Some(Tone::Failed));
    assert_eq!(tone(&ours, &[]), None);
    let mut some = Sounds {
        failed: Sound::Off,
        ..Sounds::ours()
    };
    assert_eq!(tone(&some, &all), Some(Tone::NeedsMe));
    some.needs_me = Sound::File("/a.oga".into());
    let own = some.for_all(&all).and_then(|play| play.own);
    assert_eq!(own, Some("/a.oga".into()));
    assert_eq!(tone(&Sounds::default(), &all), None);
}

/// The table takes the place of a line that stood above them.
#[test]
fn a_setting_below_a_table_it_does_not_belong_to_is_explained() {
    for name in [
        "mouse",
        "leave_terminal",
        "continue_after_limit",
        "demo_template",
    ] {
        let expected =
            format!("\"{name}\" belongs to no table. Move it above the first line like [this].");
        let found = problem(&format!(
            "[notifications]\ncomments = false\n{name} = false"
        ));
        assert_eq!(found, (3, expected));
    }
    let below_another = problem("[loop]\nagents = 1\nnotifications = false");
    let expected =
        "\"notifications\" belongs to no table. Move it above the first line like [this].";
    assert_eq!(below_another, (3, expected.into()));
}

#[test]
fn the_user_has_quiet_hours_only_if_they_say_so() {
    let quiet = |text: &str| {
        let config = Config::parse(text, None).expect("valid");
        config.notifications.quiet
    };
    let night = "[notifications]\nquiet = \"22:00-07:00\"";
    assert_eq!(quiet(night), Quiet::parse("22:00-07:00"));
    assert_eq!(wanted(night), KINDS.map(|(_, kind)| kind));
    for text in ["", "notifications = true", "[notifications]"] {
        assert_eq!(quiet(text), None, "{text}");
    }
    let message = "\"quiet\" must be a time of the day from when to when, like \"22:00-07:00\".";
    for wrong in ["true", "\"night\"", "22"] {
        let text = format!("[notifications]\nquiet = {wrong}");
        assert_eq!(problem(&text), (2, message.into()), "{wrong}");
    }
}
