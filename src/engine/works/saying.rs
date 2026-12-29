//! What the agent that writes a change says about it. Its pull request and its commits get
//! it, so nothing here is trusted: whoever uses it has to make it harmless first.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::domain::pr_text::{Section, is_same_heading};
use crate::secrets::Hidden;
use crate::store::{Loaded, Note};

/// There is only one for each work: the last one counts.
const ID: &str = "agent-text";
const VERSION: u32 = 1;
/// In characters. Whoever writes the text cuts it again, but the database shouldn't keep
/// more than anybody reads.
const MOST_TITLE: usize = 300;
const MOST_TEXT: usize = 10_000;
const MOST_SECTIONS: usize = 40;

/// The part of an answer about the pull request.
pub(super) const TASK: &str = "`pull_request`: what colleagues read about the whole change since \
    the branch began, not only about this step. It belongs only in your answer, so write no file \
    for it. Strangers may read it too. So write what you changed in your own words, quote nothing from the story or from what the user has told you, and \
    never name the story, its title or its key, a person, a folder of this computer, a link, or anything that is confidential.\n\
    - `title`: the change in one line with at most 70 characters, like \"Add a form for cards\".\n\
    - `summary`: in a few short sentences what is different now, and what a reviewer should look \
    at. Say it plainly if something is missing or uncertain. Claim nothing that you haven't seen.\n\
    - `sections`: the words for the headings in `template_headings`, if there are any. Take only \
    those for which you know something true, each with its `heading` as it is there. A heading \
    that only asks for a summary or a description of the change gets your `summary` by itself, so \
    leave it out. Below one about tests, say how the whole change since the branch began was \
    tested, not only what you have done in this step: keep what is still true of the words from \
    before, and add what is new. A heading that you leave out keeps the words from before. So if \
    something there isn't true any more, write it anew, or take it away with an empty `text`. \
    Tick no boxes.\n\n";

/// The agent hears of a key in the story, and could name it in a comment or a test.
const KEYLESS: &str = "\n- Never write the key of the story or of another one into a file, a name in \
    the code or a comment, since colleagues who read this repo must not see it.";

/// What comes behind the rules for changing files.
pub(super) fn keyless(hides_key: bool) -> &'static str {
    if hides_key { KEYLESS } else { "" }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Saying {
    pub title: Option<String>,
    pub summary: Option<String>,
    /// An empty text takes the words from before away.
    #[serde(default)]
    sections: Vec<(String, String)>,
}

impl Saying {
    /// `None` if the answer has nothing about it. What was said before stays then.
    pub fn read(answer: &Value) -> Option<Self> {
        let said = &answer["pull_request"];
        let sections = said["sections"].as_array().into_iter().flatten();
        let sections = sections.filter_map(|section| {
            let heading = text(&section["heading"], MOST_TITLE)?;
            let words = section["text"].as_str()?;
            Some((heading, cut(words, MOST_TEXT)))
        });
        let saying = Self {
            title: text(&said["title"], MOST_TITLE),
            summary: text(&said["summary"], MOST_TEXT),
            sections: sections.take(MOST_SECTIONS).collect(),
        };
        (saying != Self::default()).then_some(saying)
    }

    pub fn has_new_summary(&self, old: &Self) -> bool {
        self.summary.is_some() && self.summary != old.summary
    }

    pub fn has_other_sections(&self, old: &Self) -> bool {
        self.sections != old.sections
    }

    pub fn has_sections(&self) -> bool {
        !self.sections.is_empty()
    }

    /// With the words from before for each heading that this has nothing for. Otherwise an
    /// agent that names only what is new would leave the others empty. Of headings with the same
    /// name, the first ones get the new words.
    #[must_use]
    pub fn with_older(mut self, old: &Self) -> Self {
        let count = |sections: &[(String, String)], heading: &str| {
            let same = |(known, _): &&(String, String)| is_same_heading(known, heading);
            sections.iter().filter(same).count()
        };
        let old = old
            .sections
            .iter()
            .enumerate()
            .filter(|(at, (heading, _))| {
                count(&old.sections[..*at], heading) >= count(&self.sections, heading)
            });
        let missing: Vec<_> = old.map(|(_, section)| section.clone()).collect();
        self.sections.extend(missing);
        self.sections.truncate(MOST_SECTIONS);
        self
    }

    pub fn note(&self) -> Note {
        Note {
            id: ID.into(),
            version: VERSION,
            json: json!(self),
        }
    }

    /// Without it, the texts have only what cruisectl knows, and don't look as if the agent
    /// had said something else.
    pub fn of(notes: &Loaded<Note>) -> Self {
        let mut notes = notes.items.iter();
        let note = notes.find(|note| note.id == ID && note.version == VERSION);
        let saying = note.and_then(|note| serde_json::from_value(note.json.clone()).ok());
        saying.unwrap_or_default()
    }

    /// The words below the headings for another agent, and whether that is all of them.
    pub fn shown(&self, hidden: &Hidden) -> (Vec<Value>, bool) {
        let mut left = MOST_TEXT;
        let mut is_whole = true;
        let mut shown = Vec::new();
        for (heading, text) in &self.sections {
            let [heading, text] = [heading, text].map(|text| hidden.redact(text));
            let size = text.chars().count();
            if size > left {
                is_whole = false;
                continue;
            }
            left -= size;
            shown.push(json!({ "heading": heading, "text": text }));
        }
        (shown, is_whole)
    }

    pub fn sections(&self) -> Vec<Section> {
        let sections = self.sections.iter().map(|(heading, text)| Section {
            heading: heading.clone(),
            text: text.clone(),
        });
        sections.collect()
    }

    /// The same, with the summary below the heading that asks for one, unless the agent has
    /// words of its own for it.
    pub fn sections_with(&self, summary_heading: Option<&str>) -> Vec<Section> {
        let mut sections = self.sections();
        if let Some((heading, summary)) = summary_heading.zip(self.summary.as_deref()) {
            let is_for_it = |section: &Section| is_same_heading(&section.heading, heading);
            if !sections
                .iter()
                .any(|section| is_for_it(section) && !section.text.is_empty())
            {
                sections.retain(|section| !is_for_it(section));
                sections.push(Section {
                    heading: heading.into(),
                    text: summary.into(),
                });
            }
        }
        sections
    }

    /// The summary, unless it already stands in this text around our part. The signs in it can
    /// be others there, since they were made harmless.
    pub fn summary_beside(&self, around: &str) -> Option<&str> {
        let letters = |text: &str| -> String {
            let letters = text.chars().filter(|c| c.is_alphanumeric());
            letters.collect()
        };
        let summary = self.summary.as_deref()?;
        let words = letters(summary);
        (words.is_empty() || !letters(around).contains(&words)).then_some(summary)
    }
}

fn text(value: &Value, most: usize) -> Option<String> {
    Some(cut(value.as_str()?, most)).filter(|text| !text.is_empty())
}

fn cut(text: &str, most: usize) -> String {
    text.trim().chars().take(most).collect()
}

/// The form of `pull_request`.
pub(super) fn shape() -> Value {
    let text = json!({ "type": "string" });
    json!({
        "type": "object",
        "properties": {
            "title": text,
            "summary": text,
            "sections": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": { "heading": text, "text": text },
                    "required": ["heading", "text"],
                    "additionalProperties": false,
                },
            },
        },
        "required": ["title", "summary", "sections"],
        "additionalProperties": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::Secret;

    /// A build is not repeated only because its text is strange.
    #[test]
    fn whatever_can_be_read_of_the_words_is_taken() {
        let answer = json!({ "pull_request": {
            "title": "  Add a form \n",
            "summary": 5,
            "sections": [
                { "heading": "Why", "text": "It was missing." },
                { "heading": "How", "text": " " },
                { "heading": "What" },
                "nothing",
            ],
        } });
        let saying = Saying::read(&answer).expect("words");
        assert_eq!(saying.title.as_deref(), Some("Add a form"));
        assert_eq!(saying.summary, None);
        // An empty text takes the words from before away, and a missing one says nothing.
        let sections = saying.sections().into_iter();
        let sections: Vec<_> = sections.map(|one| (one.heading, one.text)).collect();
        let [why, how] = [("Why", "It was missing."), ("How", "")]
            .map(|(heading, text)| (heading.to_string(), text.to_string()));
        assert_eq!(sections, [why, how]);

        for nothing in [
            json!({}),
            json!({ "pull_request": "Add a form" }),
            json!({ "pull_request": { "title": "", "sections": [] } }),
        ] {
            assert!(Saying::read(&nothing).is_none(), "{nothing}");
        }
    }

    #[test]
    fn words_without_an_end_are_cut() {
        let long = "é".repeat(MOST_TEXT + 5);
        let section = json!({ "heading": long, "text": long });
        let sections = vec![section; MOST_SECTIONS + 1];
        let answer = json!({ "pull_request":
            { "title": long, "summary": long, "sections": sections } });
        let saying = Saying::read(&answer).expect("words");
        let size = |text: &str| text.chars().count();
        assert_eq!(saying.title.as_deref().map(size), Some(MOST_TITLE));
        assert_eq!(saying.summary.as_deref().map(size), Some(MOST_TEXT));
        assert_eq!(saying.sections.len(), MOST_SECTIONS);
        let (heading, text) = &saying.sections[0];
        assert_eq!((size(heading), size(text)), (MOST_TITLE, MOST_TEXT));
    }

    /// They were written by an agent, and the next one can be another program.
    #[test]
    fn another_agent_gets_the_words_without_logins_and_not_without_an_end() {
        let of = |texts: &[&str]| Saying {
            sections: texts
                .iter()
                .map(|text| ("Why".into(), (*text).into()))
                .collect(),
            ..Saying::default()
        };
        let hidden = Hidden::default();
        hidden.add(vec![Secret::new("hunter22")]);

        let (shown, is_whole) = of(&["It has hunter22.", ""]).shown(&hidden);
        let expected = [
            json!({ "heading": "Why", "text": "It has ***." }),
            json!({ "heading": "Why", "text": "" }),
        ];
        assert_eq!((shown, is_whole), (expected.to_vec(), true));

        let long = "é".repeat(MOST_TEXT);
        let (shown, is_whole) = of(&["Short.", &long, "Last."]).shown(&hidden);
        assert_eq!((shown.len(), is_whole), (2, false));
    }

    #[test]
    fn a_note_that_nobody_can_read_says_nothing() {
        let answer = json!({ "pull_request": { "title": "Add a form" } });
        let note = Saying::read(&answer).expect("words").note();
        let of = |note: Note| {
            Saying::of(&Loaded {
                items: vec![note],
                problems: Vec::new(),
            })
            .title
        };
        assert_eq!(of(note.clone()).as_deref(), Some("Add a form"));
        assert_eq!(
            of(Note {
                version: VERSION + 1,
                ..note.clone()
            }),
            None
        );
        assert_eq!(
            of(Note {
                json: json!([1]),
                ..note
            }),
            None
        );
    }
}
