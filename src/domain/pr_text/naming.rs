//! What a change is called, in the title of its pull request and in its commits.

use super::keyless::{pattern_without_key, title_without_key, title_without_keys};
use super::private::Private;
use super::title::{TitleStory, is_only_type, title};

/// If the agent gives no name of its own.
const NAMELESS: &str = "Change by an agent";

#[derive(Clone, Copy)]
pub struct Naming<'a> {
    pub story: TitleStory<'a>,
    /// Where the story may be told, the change has its title. A public repository tells it to
    /// everybody.
    pub private: &'a Private<'a>,
    /// The title that the agent gives its change.
    pub said: Option<&'a str>,
    /// The setting and the last titles, as for [`title`].
    pub pattern: Option<&'a str>,
    pub habit: &'a [String],
}

/// The name has the title of the story, perhaps without its key, or else nothing of the story
/// at all.
///
/// What is private is taken out first, since [`title`] changes and cuts words, and nobody
/// would find it afterwards.
pub fn name(naming: &Naming<'_>) -> String {
    let (story, private) = (naming.story, naming.private);
    if private.tells_title() && private.key.is_none() {
        // Everybody can read it anyway, also if somebody has said the same elsewhere.
        let open = Private {
            story: None,
            ..*private
        };
        let own = open.taken_out(story.title);
        let story = TitleStory {
            title: &own,
            ..story
        };
        return title(story, naming.pattern, naming.habit);
    }
    let pattern = naming.pattern.and_then(pattern_without_key);
    let called = |title_of_change: &str| {
        let own = TitleStory {
            key: "",
            title: title_of_change,
            kind: story.kind,
        };
        title(own, pattern.as_deref(), naming.habit)
    };
    let nameless = called(NAMELESS);
    if private.tells_title() {
        let own = words_without_keys(&private.taken_out_but_key(story.title), story.key);
        return own.map_or(nameless, |own| called(&own));
    }
    let own = naming.said.filter(|said| !private.is_title_of_story(said));
    let own = own.and_then(|said| {
        let said = private.taken_out_but_key(said);
        // Only the setting is about the other stories of the project too.
        if private.key.is_some() {
            words_without_keys(&said, story.key)
        } else {
            words_of(&title_without_key(&said, story.key))
        }
    });
    let own = own.map(|said| called(&said));
    // The setting can have such words too, and the user wants those.
    let own = own.filter(|own| private.tells_the_same(own, &nameless));
    own.unwrap_or(nameless)
}

/// `None` if a title has nothing to say but keys and the type of the change.
pub(super) fn words_without_keys(title: &str, key: &str) -> Option<String> {
    words_of(&title_without_keys(title, key))
}

fn words_of(words: &str) -> Option<String> {
    let bare = words.trim_end_matches([':', ' ']);
    let is_type = bare.len() < words.len() && is_only_type(bare);
    (!is_type && bare.contains(char::is_alphanumeric)).then(|| bare.into())
}

#[cfg(test)]
mod tests {
    use super::super::private::{StoryNames, UntoldKey, nothing_private};
    use super::*;

    const SAID: Option<&str> = Some("Add a form for cards");

    /// The name of a change for a story in a public repo.
    fn named(said: Option<&str>, pattern: Option<&str>, habit: &[String]) -> String {
        let titles = ["Pay by card for Contoso".to_string()];
        let story = StoryNames {
            is_open: false,
            titles: &titles,
            texts: &[],
            site: Some("shop.atlassian.net"),
        };
        let private = Private {
            story: Some(story),
            ..nothing_private()
        };
        name(&Naming {
            story: story_with(&titles[0]),
            private: &private,
            said,
            pattern,
            habit,
        })
    }

    fn story_with(title: &str) -> TitleStory<'_> {
        TitleStory {
            key: "PAY-1",
            title,
            kind: "Story",
        }
    }

    fn conventional() -> Vec<String> {
        vec!["feat: a card".to_string(); 10]
    }

    #[test]
    fn where_the_story_may_be_told_it_names_the_change() {
        let name = name(&Naming {
            story: story_with("Pay by card for Contoso"),
            private: &nothing_private(),
            said: SAID,
            pattern: None,
            habit: &[],
        });
        assert_eq!(name, "PAY-1 Pay by card for Contoso");
    }

    /// The setting and the habit of the repo can ask for it.
    #[test]
    fn a_name_can_have_the_title_of_the_story_without_its_key() {
        let private = Private {
            key: Some(UntoldKey {
                key: "PAY-1",
                site: None,
            }),
            ..nothing_private()
        };
        for (title, pattern, habit, expected) in [
            ("Pay by card", None, vec![], "Pay by card"),
            ("Pay by card", None, conventional(), "feat: pay by card"),
            ("Pay by card", Some("{key} {title}"), vec![], "Pay by card"),
            ("PAY-1: Pay by card", None, vec![], "Pay by card"),
            (
                "After PAY-1 pay by card",
                None,
                vec![],
                "After the story pay by card",
            ),
            ("", None, vec![], "Change by an agent"),
            ("PAY-1", None, vec![], "Change by an agent"),
            (
                "feat: PAY-1",
                None,
                conventional(),
                "feat: change by an agent",
            ),
            ("fix(api)!: PAY-1", None, vec![], "Change by an agent"),
            ("Refund: PAY-1", None, vec![], "Refund"),
            ("fix!: PAY-1 Repair", None, vec![], "fix!: Repair"),
            ("PAY\u{2011}1: Pay by card", None, vec![], "Pay by card"),
            ("Pay by card (PAY\u{2013}1)", None, vec![], "Pay by card"),
            // It tells as much about the project.
            ("PAY-1, PAY-23: Pay by card", None, vec![], "Pay by card"),
            (
                "Pay like in PAY-23 now",
                None,
                vec![],
                "Pay like in another story now",
            ),
        ] {
            let name = name(&Naming {
                story: story_with(title),
                private: &private,
                said: None,
                pattern,
                habit: &habit,
            });
            assert_eq!(name, expected, "{title:?}");
        }
    }

    #[test]
    fn a_public_name_has_nothing_of_the_story() {
        assert_eq!(named(SAID, None, &[]), "Add a form for cards");
        for said in [
            None,
            Some(" \u{200b}"),
            Some("Pay by card for contoso"),
            Some("feat: Pay by card, for Contoso (PAY-1)"),
            Some("PAY-1"),
            Some("feat: PAY-1"),
            Some("See shop%2Eatlassian%2Enet"),
        ] {
            let name = named(said, None, &[]);
            assert_eq!(name, "Change by an agent", "{said:?}");
        }
        for (said, expected) in [
            ("[PAY-1] Add a form", "Add a form"),
            ("pay-1: Add a form", "Add a form"),
            ("Add PAY-12 (PAY-1)", "Add PAY-12"),
            ("Add a form (PAY-1), again", "Add a form, again"),
            ("Add a form - PAY-1", "Add a form"),
            ("feat: PAY-1 add a form", "feat: add a form"),
            ("feat(PAY-1): add a form", "feat: add a form"),
            ("Fix PAY-1's form", "Fix the story's form"),
            ("Add a form for PAY-1", "Add a form for the story"),
            (
                "See https://shop.atlassian.net/browse/PAY-1",
                "See (hidden)",
            ),
        ] {
            let name = named(Some(said), None, &[]);
            assert_eq!(name, expected);
        }
    }

    #[test]
    fn a_public_name_still_follows_the_rules_of_the_repo() {
        let habit = conventional();
        for (said, expected) in [
            ("Add a form for cards", "feat: add a form for cards"),
            ("fix(form): Round totals", "fix(form): round totals"),
        ] {
            assert_eq!(named(Some(said), None, &habit), expected);
        }
        for (pattern, expected) in [
            ("{type}: {title} ({key})", "feat: add a form for cards"),
            ("[{key}] {title}", "Add a form for cards"),
            ("{key}: {title}", "Add a form for cards"),
            ("{key}", "Add a form for cards"),
            ("{type}({key}): {title}", "feat: add a form for cards"),
            // What stood between the key and the rest goes with it.
            ("{key} - {title}", "Add a form for cards"),
            ("{key} | {title}", "Add a form for cards"),
            ("{key}/{title}", "Add a form for cards"),
            ("<{key}> {title}", "Add a form for cards"),
            ("{title} #{key}", "Add a form for cards"),
            ("{title} - {key}", "Add a form for cards"),
            ("{title}, {key}.", "Add a form for cards"),
            ("{type}/{key}: {title}", "feat: add a form for cards"),
            ("{type}: {key} - {title}", "feat: add a form for cards"),
            ("{type} [{key}] {title}", "feat Add a form for cards"),
            // Nobody can tell what this should be without its key.
            ("{title} (see {key})", "Add a form for cards"),
            ("{type} - {key} / {title}", "Add a form for cards"),
        ] {
            let name = named(SAID, Some(pattern), &[]);
            assert_eq!(name, expected, "{pattern}");
        }
    }

    /// It becomes the message of a commit too.
    #[test]
    fn a_name_of_an_agent_does_nothing() {
        let said = "Fixes #12 for @anna [skip ci]\nin /home/alex/a";
        let name = named(Some(said), None, &[]);
        assert_eq!(name, "Fixes # 12 for @ anna (skip ci) in ~/a");
    }
}
