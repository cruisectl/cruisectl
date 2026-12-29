//! Where in the repo an agent has found what a story is about, for the agents of the next steps.
//! Without it, each of them searches the whole repo again.
//!
//! All of it comes from an agent that has read a repo and a story, any of which can tell it what
//! to say. So a place only counts if the commit has it, and the next agent gets it as something
//! to look at, never as an order.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::noticed::{InCommit, path_in_repo};
use super::review::Said;
use super::{Fingerprint, Sha};
use crate::clean::clean;

/// Of one step. Any after them are left out, since a long list helps nobody.
pub const MOST_PLACES: usize = 20;
/// In characters.
pub const LONGEST_REASON: usize = 100;

/// The form of the list in an answer, as a JSON Schema.
pub fn shape(with_reasons: bool) -> Value {
    let line = json!({ "type": ["integer", "null"] });
    let mut place = json!({
        "type": "object",
        "properties": { "file": { "type": "string" }, "from": line, "to": line },
        "required": ["file", "from", "to"],
        "additionalProperties": false,
    });
    if with_reasons {
        place["properties"]["why"] = json!({ "type": "string" });
        place["required"] = json!(["file", "from", "to", "why"]);
    }
    json!({ "type": "array", "items": place })
}

/// One file, or some lines of it. What it has comes from an agent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundPlace {
    pub file: String,
    /// The first and the last line. `None` for the whole file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<(u32, u32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Said>,
}

/// What one step has found, and what it has looked at for that.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundPlaces {
    pub story: Fingerprint,
    pub commit: Sha,
    pub places: Vec<FoundPlace>,
}

impl FoundPlace {
    /// `hide` takes the secrets out of a text. Without `with_reasons`, the agent wasn't asked why,
    /// and what it says about that is left out.
    pub fn read_all(list: &Value, with_reasons: bool, hide: impl Fn(&str) -> String) -> Vec<Self> {
        let mut places: Vec<Self> = Vec::new();
        for claim in list.as_array().into_iter().flatten() {
            let Some(place) = Self::read(claim, with_reasons, &hide) else {
                continue;
            };
            let is_known = |known: &Self| known.file == place.file && known.lines == place.lines;
            if places.len() < MOST_PLACES && !places.iter().any(is_known) {
                places.push(place);
            }
        }
        places
    }

    fn read(claim: &Value, with_reasons: bool, hide: impl Fn(&str) -> String) -> Option<Self> {
        let file = path_in_repo(clean(claim["file"].as_str()?).trim())?;
        // Under another name, nobody finds it.
        if hide(&file) != file {
            return None;
        }
        let line = |name: &str| claim[name].as_u64().and_then(|it| u32::try_from(it).ok());
        let lines = match (line("from"), line("to")) {
            (None, None) => None,
            (Some(from), to) => Some((from, to.unwrap_or(from))),
            (None, Some(to)) => Some((to, to)),
        };
        let why = claim["why"].as_str().filter(|_| with_reasons);
        Some(Self {
            file,
            lines,
            why: why.and_then(|why| Said::hidden_and_cut_at(why, LONGEST_REASON, &hide)),
        })
    }

    /// Whether the commit has it. If nobody could look, it doesn't count.
    pub fn is_in(&self, file: InCommit) -> bool {
        match (file, self.lines) {
            (InCommit::No | InCommit::Unknown, _) => false,
            (InCommit::Yes { .. }, None) => true,
            (InCommit::Yes { lines: Some(all) }, Some((from, to))) => {
                let is_there = usize::try_from(to).is_ok_and(|to| to <= all);
                from > 0 && from <= to && is_there
            }
            (InCommit::Yes { lines: None }, Some(_)) => false,
        }
    }

    /// For the data of an order.
    pub fn told(&self) -> Value {
        let mut told = json!({
            "file": self.file,
            "from": self.lines.map(|(from, _)| from),
            "to": self.lines.map(|(_, to)| to),
        });
        if let Some(why) = &self.why {
            told["why"] = why.as_str().into();
        }
        told
    }
}

impl FoundPlaces {
    /// What still counts for this story and this commit. Once one of them has changed, the places
    /// can lead to the wrong lines, or past what matters now.
    pub fn for_now(&self, story: &Fingerprint, commit: &Sha) -> &[FoundPlace] {
        if self.story.has_same_text(story) && self.commit == *commit {
            &self.places
        } else {
            &[]
        }
    }
}

/// Leaves out the texts, because they come from an agent.
impl fmt::Debug for FoundPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FoundPlace")
            .field("lines", &self.lines)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::samples;

    fn place(file: &str, lines: Option<(u32, u32)>, why: Option<&str>) -> FoundPlace {
        FoundPlace {
            file: file.into(),
            lines,
            why: why.and_then(Said::of),
        }
    }

    fn read(list: &Value) -> Vec<FoundPlace> {
        FoundPlace::read_all(list, true, |text| text.replace("tok123", "***"))
    }

    #[test]
    fn only_places_in_the_repo_are_read() {
        let list = json!([
            { "file": "./src/pay.rs", "from": 3, "to": 9, "why": "Adds\nthe fee tok123" },
            { "file": "src/pay.rs", "from": 3, "to": 9, "why": "Again" },
            { "file": "src/pay.rs", "from": 12, "to": null, "why": "" },
            { "file": "src/form.rs" },
            { "file": "src/fo\u{202e}rm.rs", "from": null, "to": 4 },
            { "file": "/etc/passwd", "from": 1, "to": 2, "why": "x" },
            { "file": "../other/pay.rs", "from": 1, "to": 2, "why": "x" },
            { "file": "src/tok123.rs", "from": 1, "to": 2, "why": "x" },
            { "file": "", "why": "x" },
            { "file": 7 },
            "src/pay.rs",
        ]);
        let expected = [
            place("src/pay.rs", Some((3, 9)), Some("Adds the fee ***")),
            place("src/pay.rs", Some((12, 12)), None),
            place("src/form.rs", None, None),
            place("src/form.rs", Some((4, 4)), None),
        ];
        assert!(read(&list) == expected, "{:?}", read(&list));
        for odd in [json!(null), json!({}), json!("src/pay.rs")] {
            assert!(read(&odd).is_empty(), "{odd}");
        }
    }

    #[test]
    fn a_long_list_is_cut() {
        let one = |n: usize| json!({ "file": format!("{n}.rs"), "why": "a".repeat(500) });
        let list: Value = (0..50).map(one).collect();
        let places = read(&list);
        assert_eq!(places.len(), MOST_PLACES);
        assert_eq!(places[0].file, "0.rs");
        let why = places[0].why.as_ref().expect("a reason").as_str();
        assert!(why.chars().count() <= LONGEST_REASON + 1, "{why}");
    }

    /// Whoever judges a story reads comments that the next agent doesn't get.
    #[test]
    fn a_reason_that_nobody_asked_for_is_left_out() {
        let list = json!([{ "file": "a.rs", "from": 1, "to": 2, "why": "Alex wants it" }]);
        let places = FoundPlace::read_all(&list, false, str::to_owned);
        assert!(places == [place("a.rs", Some((1, 2)), None)]);
        assert_eq!(
            places[0].told(),
            json!({ "file": "a.rs", "from": 1, "to": 2 })
        );
        assert!(shape(false)["items"]["properties"].get("why").is_none());
        assert!(shape(true)["items"]["properties"].get("why").is_some());
    }

    #[test]
    fn a_place_counts_only_if_the_commit_has_it() {
        let ten = InCommit::Yes { lines: Some(10) };
        let uncounted = InCommit::Yes { lines: None };
        let is_in = |lines, file| place("a.rs", lines, None).is_in(file);
        for lines in [None, Some((1, 10)), Some((10, 10))] {
            assert!(is_in(lines, ten), "{lines:?}");
            assert!(!is_in(lines, InCommit::No), "{lines:?}");
            assert!(!is_in(lines, InCommit::Unknown), "{lines:?}");
        }
        for lines in [(0, 3), (5, 4), (1, 11), (11, 12)] {
            assert!(!is_in(Some(lines), ten), "{lines:?}");
        }
        assert!(is_in(None, uncounted));
        assert!(!is_in(Some((1, 2)), uncounted));
    }

    #[test]
    fn a_change_of_the_story_or_of_the_code_throws_them_away() {
        let story = samples::details();
        let print = Fingerprint::of_details(&story);
        let sha = |name: &str| Sha(name.into());
        let found = FoundPlaces {
            story: print.clone(),
            commit: sha("a1"),
            places: vec![place("a.rs", None, None)],
        };
        assert_eq!(found.for_now(&print, &sha("a1")).len(), 1);
        assert!(found.for_now(&print, &sha("b2")).is_empty());
        let mut other = story;
        other.title = "Pay by cash".into();
        let other = Fingerprint::of_details(&other);
        assert!(found.for_now(&other, &sha("a1")).is_empty());
    }
}
