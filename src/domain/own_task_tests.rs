use super::super::plain::plain;
use super::*;

const TITLE: &str = "Put the two sums together";
const TEXT: &str = "Both files add up the lines.\n\nKeep the one in src/sum.rs.";

fn criteria() -> Vec<String> {
    vec![
        "Only one of them is left".into(),
        "It behaves as before".into(),
    ]
}

pub fn own_task() -> OwnTask {
    OwnTask::of(TITLE, TEXT, &criteria()).expect("a task")
}

/// Also at the ends, and where an ID begins with a digit.
fn ids() -> impl Iterator<Item = Uuid> {
    let some = (0..128).map(|nth| Uuid::from_u128(0x0123_4567_89ab_cdef_u128.rotate_left(nth)));
    some.chain([Uuid::nil(), Uuid::max()])
}

#[test]
fn the_key_of_an_own_task_looks_like_no_other() {
    for kind in OwnTaskKind::ALL {
        for id in ids() {
            let key = kind.key(id);
            assert_eq!(key.own_task(), Some(kind), "{key}");
            assert_eq!(key.issue(), None, "{key}");
            assert_eq!(key.project(), None, "{key}");
        }
    }
}

#[test]
fn two_own_tasks_have_two_keys() {
    let keys: std::collections::HashSet<StoryKey> = (0..1000_u128)
        .map(|nth| Uuid::from_u128(nth << 104))
        .map(|id| OwnTaskKind::TidyUp.key(id))
        .collect();
    assert_eq!(keys.len(), 1000);
}

/// The more of them there are, the later two works get the same one.
#[test]
fn every_sign_of_the_key_comes_from_the_id() {
    let keys = ids().map(|id| OwnTaskKind::TidyUp.key(id).0);
    let names: Vec<Vec<char>> = keys.map(|key| key.chars().skip(5).collect()).collect();
    for at in 0..NAME {
        let signs: std::collections::HashSet<char> = names.iter().map(|name| name[at]).collect();
        let most = signs.len();
        assert!(most > 3, "sign {at} is one of {most}");
    }
}

/// `TIDY-12` can be a story of Jira, and so can `A3-2` in a branch that goes on with `-2-sums`.
/// People write both in lowercase, and `TIDY-3` is the start of `tidy-3f2a9c0b`.
#[test]
fn a_branch_of_an_own_task_names_no_story() {
    for id in ids() {
        let key = OwnTaskKind::TidyUp.key(id);
        let named = key.in_branch("shop/pay");
        let name = named.strip_prefix("tidy.").expect("its kind");
        assert_eq!(name.len(), NAME, "{named}");
        assert!(name.starts_with(|sign: char| sign.is_ascii_digit()));
        assert!(name.ends_with(|sign: char| sign.is_ascii_lowercase()));
        assert!(name.chars().all(|sign| sign.is_ascii_hexdigit()));
    }
}

#[test]
fn other_keys_are_no_own_task() {
    for other in [
        "PAY-12",
        "TIDY-12",
        "shop/pay#12",
        "tidy",
        "tidy:",
        "tidy-3bcdef0a",
        "tidy:3bcdefa",
        "tidy:3bcdef00a",
        "tidy:abcdef0a",
        "tidy:3bcdef01",
        "tidy:3bcdeg0a",
        "tidy:3BCDEF0a",
        "Tidy:3bcdef0a",
        "todo:3bcdef0a",
        "tidy:3bcdef0a ",
        "",
    ] {
        assert_eq!(StoryKey(other.into()).own_task(), None, "{other}");
    }
    let key = StoryKey("rule:3bcdef0a".into());
    assert_eq!(key.own_task(), Some(OwnTaskKind::Rule));
}

#[test]
fn an_own_task_is_read_like_a_story() {
    let key = OwnTaskKind::TidyUp.key(Uuid::nil());

    let story = own_task().details(&key);

    assert_eq!(story.key, key);
    assert_eq!(story.title, TITLE);
    assert_eq!(
        plain(&story.description),
        "Both files add up the lines.\nKeep the one in src/sum.rs."
    );
    assert_eq!(story.criteria, criteria());
}

#[test]
fn an_own_task_is_clean_and_whole() {
    let messy = OwnTask::of(
        " Put the two\n sums\u{202e} together ",
        "\n Both files add up the lines.\n\nKeep the one in src/sum.rs.\u{202e}\n",
        &[" Only one of them is left ".into(), criteria()[1].clone()],
    );
    assert_eq!(messy, Some(own_task()));
}

#[test]
fn an_own_task_that_says_too_little_or_too_much_is_none() {
    let long = |most: usize| "ä".repeat(most);
    let of = |title: &str, text: &str, criteria: &[String]| OwnTask::of(title, text, criteria);
    for nothing in ["", " \n", "\u{200b}"] {
        assert_eq!(of(nothing, TEXT, &criteria()), None);
        assert_eq!(of(TITLE, nothing, &criteria()), None);
        assert_eq!(of(TITLE, TEXT, &[nothing.into()]), None);
    }
    assert_eq!(of(TITLE, TEXT, &[]), None);

    let whole = of(
        &long(LONGEST_TITLE),
        &long(LONGEST_TEXT),
        &vec![long(LONGEST_CRITERION); MOST_CRITERIA],
    );
    assert_eq!(whole.expect("a task").title(), long(LONGEST_TITLE));
    assert_eq!(of(&long(LONGEST_TITLE + 1), TEXT, &criteria()), None);
    assert_eq!(of(TITLE, &long(LONGEST_TEXT + 1), &criteria()), None);
    assert_eq!(of(TITLE, TEXT, &[long(LONGEST_CRITERION + 1)]), None);
    let many = vec!["It behaves as before".into(); MOST_CRITERIA + 1];
    assert_eq!(of(TITLE, TEXT, &many), None);
}

#[test]
fn an_own_task_is_never_printed() {
    assert_eq!(format!("{:?}", own_task()), "OwnTask(***)");
}
