//! What cruisectl has written into the pull request of a work, kept so that nothing is
//! written twice and nothing of a person is written over.
//!
//! The text is saved before it is sent. So after a crash, only exactly this text is looked
//! for, and one that was never saved was never sent.

use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::carry_out::stopped;
use super::deeds::{Answered, Asked, ask, github_failed, me};
use super::outside::Failure;
use super::shelf::Hub;
use super::words::unread;
use crate::domain::pr_text::{hash_around, hash_beside, own_part, part_hash};
use crate::domain::work::{Step, StepRecord, Work};
use crate::domain::{PartHash, TextAround};
use crate::ports::{Found, LoopDeed, Sent};
use crate::store::{Loaded, Note, NoteKind, SavedWork, StepPart};

/// There is only one for each work.
const ID: &str = "pr-text";
const VERSION: u32 = 1;
/// How long a text waits for the time of GitHub. Without it, one whose answer gets lost can
/// be harder to find.
const TIME_LIMIT: Duration = Duration::from_secs(10);
/// How far the clock of this computer may be ahead of the one of GitHub.
const CLOCKS: SignedDuration = SignedDuration::from_mins(5);
/// How many of our texts around our part are known. People hardly put back an older one.
const MOST_AROUND: usize = 5;

/// What becomes of the words around our part.
pub(super) enum Outside {
    /// Nothing is new, or nobody knows what we wrote there.
    Same,
    New(TextAround),
    /// There are newer ones, but somebody has changed those that are there.
    Old,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Kept {
    /// Our part of the description as GitHub has it, or `None` if it has none of ours.
    /// `draft` may have changed that.
    part: PartHash,
    /// What we wrote around it, the newest first, see [`hash_around`]. The newest may never
    /// have arrived, and people can put back an older one. Empty if nobody has kept it, as in
    /// works from before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    arounds: Vec<PartHash>,
    /// The title that we gave the pull request last. A person can have changed it since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    /// What was sent, or is about to be, if nobody knows yet whether it arrived.
    draft: Option<Draft>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Draft {
    /// The step that it is for.
    step: Uuid,
    /// By the clock of GitHub, right before it was sent. `None` if nobody knew it.
    since: Option<Timestamp>,
    text: Text,
    /// It surely never reached GitHub. The step still looks there first, so that it waits
    /// until GitHub can be reached.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    is_unsent: bool,
}

#[derive(Clone, Serialize, Deserialize)]
enum Text {
    Open {
        base: String,
        title: String,
        body: String,
    },
    Describe {
        part: String,
        was: PartHash,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        around: Option<TextAround>,
    },
    Retitle {
        title: String,
        was: String,
    },
}

impl Text {
    fn of(deed: &LoopDeed) -> Option<Self> {
        match deed.clone() {
            LoopDeed::Open {
                base, title, body, ..
            } => Some(Self::Open { base, title, body }),
            LoopDeed::Describe {
                part, was, around, ..
            } => Some(Self::Describe { part, was, around }),
            LoopDeed::Retitle { title, was, .. } => Some(Self::Retitle { title, was }),
            _ => None,
        }
    }

    fn deed(&self, work: &Work) -> Option<LoopDeed> {
        match self.clone() {
            Self::Open { base, title, body } => Some(LoopDeed::Open {
                repo: work.repo.clone(),
                branch: work.branch.clone(),
                base,
                title,
                body,
            }),
            Self::Describe { part, was, around } => {
                let pr = work.pr.clone()?;
                Some(LoopDeed::Describe {
                    pr,
                    part,
                    was,
                    around,
                })
            }
            Self::Retitle { title, was } => {
                let pr = work.pr.clone()?;
                Some(LoopDeed::Retitle { pr, title, was })
            }
        }
    }

    /// Our part of the description if this has arrived.
    fn part(&self) -> Option<&str> {
        match self {
            Self::Open { body, .. } => own_part(body).ok(),
            Self::Describe { part, .. } => Some(part),
            Self::Retitle { .. } => None,
        }
    }

    /// What is around our part if this has arrived. `None` if this doesn't change it, or if a
    /// person had changed it before.
    fn around(&self) -> Option<PartHash> {
        match self {
            Self::Open { body, .. } => hash_around(body),
            Self::Describe { around, .. } => hash_beside(&around.as_ref()?.text),
            Self::Retitle { .. } => None,
        }
    }

    /// Our title if this has arrived.
    fn title(&self) -> Option<&String> {
        match self {
            Self::Open { title, .. } | Self::Retitle { title, .. } => Some(title),
            Self::Describe { .. } => None,
        }
    }

    fn hash(&self) -> PartHash {
        self.part().map_or(PartHash(None), part_hash)
    }
}

impl Kept {
    /// If it can't be read, it is as if we had written nothing. Then our own part looks like
    /// one of somebody else, and stays as it is.
    pub fn of(notes: &Loaded<Note>) -> Self {
        let mut notes = notes.items.iter();
        let note = notes.find(|note| note.id == ID && note.version == VERSION);
        let kept = note.and_then(|note| serde_json::from_value(note.json.clone()).ok());
        kept.unwrap_or_default()
    }

    async fn read(hub: &Hub, saved: &SavedWork) -> Result<Self, Failure> {
        let notes = hub.outside.book.notes(NoteKind::Proof, saved.work.id).await;
        notes
            .map(|notes| Self::of(&notes))
            .map_err(|error| unread(&error))
    }

    fn note(&self) -> Note {
        Note {
            id: ID.into(),
            version: VERSION,
            json: json!(self),
        }
    }

    /// Our title before the last change of it. Whoever changes it compares it with the one on
    /// GitHub, since nobody knows here whether a draft has arrived.
    pub fn title(&self) -> Option<String> {
        let draft = self.draft.as_ref().and_then(|draft| match &draft.text {
            Text::Open { title, .. } => Some(title),
            Text::Retitle { was, .. } => Some(was),
            Text::Describe { .. } => None,
        });
        draft.or(self.title.as_ref()).cloned()
    }

    /// Whether our part of this description is still as we wrote it. No other text of ours can
    /// replace it otherwise. If nobody knows yet whether the last one has arrived, it may be
    /// that one too.
    pub fn is_ours(&self, description: &str) -> bool {
        let Ok(part) = own_part(description) else {
            return false;
        };
        let part = part_hash(part);
        let draft = self.draft.as_ref().map(|draft| draft.text.hash());
        self.part == part || draft == Some(part)
    }

    /// What becomes of the words around our part in this description if `text` is what we would
    /// write there now.
    ///
    /// Only hashes of our own texts are known, so no words of a person can look like ours.
    pub fn outside(&self, description: &str, text: String) -> Outside {
        let ours = self.arounds_with(self.draft.as_ref());
        let now = hash_around(description);
        let (Some(new), Some(newest), Some(now)) = (hash_beside(&text), ours.first(), now) else {
            return Outside::Same;
        };
        if ours.contains(&now) {
            return if now == new {
                Outside::Same
            } else {
                Outside::New(TextAround { text, was: now })
            };
        }
        let is_newer = *newest != new;
        let is_empty = Some(now) == hash_beside("");
        if is_newer && !is_empty {
            Outside::Old
        } else {
            Outside::Same
        }
    }

    /// All that we have written around our part if this has arrived too.
    fn arounds_with(&self, draft: Option<&Draft>) -> Vec<PartHash> {
        let draft = draft.filter(|draft| !draft.is_unsent);
        let mut all: Vec<PartHash> = draft
            .and_then(|draft| draft.text.around())
            .into_iter()
            .collect();
        for known in &self.arounds {
            if !all.contains(known) {
                all.push(known.clone());
            }
        }
        all.truncate(MOST_AROUND);
        all
    }

    fn draft_for(&self, record: &StepRecord) -> Option<&Draft> {
        let draft = self.draft.as_ref();
        draft.filter(|draft| draft.step == record.id)
    }

    /// What to keep once this answer has come, or `None` if nobody knows more than before.
    pub fn after(&self, answer: &Answered) -> Option<Note> {
        let mut arounds = self.arounds.clone();
        let (part, title) = match answer {
            Answered::Unclear => return None,
            Answered::NotSent => {
                let mut kept = self.clone();
                kept.draft.as_mut()?.is_unsent = true;
                return Some(kept.note());
            }
            Answered::Done(_) => {
                let draft = self.draft.as_ref()?;
                let text = &draft.text;
                let part = match text {
                    Text::Retitle { .. } => self.part.clone(),
                    _ => text.hash(),
                };
                arounds = self.arounds_with(Some(draft));
                (part, text.title().or(self.title.as_ref()).cloned())
            }
            // It surely changed nothing.
            Answered::Failed(_) | Answered::Theirs(_) => (self.part.clone(), self.title.clone()),
        };
        let kept = Self {
            part,
            arounds,
            title,
            draft: None,
        };
        Some(kept.note())
    }
}

/// The deed for a step that writes a text, once that is saved. The text can wait for minutes, so
/// it ends with `stop`.
pub(super) async fn prepare(
    hub: &Hub,
    saved: &SavedWork,
    record: &StepRecord,
    stop: &CancellationToken,
) -> Result<(Asked, Kept), Failure> {
    let kept = Kept::read(hub, saved).await?;
    let mut asked = tokio::select! {
        biased;
        () = stop.cancelled() => return Err(stopped()),
        asked = ask(hub, saved, record) => asked?,
    };
    let (part, arounds) = known_texts(hub, saved, &kept).await?;
    if let LoopDeed::Describe { was, .. } = &mut asked.deed {
        was.clone_from(&part);
    }
    let since = timeout(TIME_LIMIT, hub.outside.hands.now()).await;
    let draft = Text::of(&asked.deed).map(|text| Draft {
        step: record.id,
        since: since.ok().flatten(),
        text,
        is_unsent: false,
    });
    let title = kept.title();
    let kept = Kept {
        part,
        arounds,
        title,
        draft,
    };
    let book = &hub.outside.book;
    let saving = book.keep(saved.work.id, NoteKind::Proof, kept.note());
    saving.await.map_err(|error| unread(&error))?;
    Ok((asked, kept))
}

/// Our part as GitHub has it by now, and what we wrote around it. If the last text was sent
/// without an answer, only a look can tell.
async fn known_texts(
    hub: &Hub,
    saved: &SavedWork,
    kept: &Kept,
) -> Result<(PartHash, Vec<PartHash>), Failure> {
    let before = || (kept.part.clone(), kept.arounds.clone());
    let (Some(draft), Some(pr)) = (&kept.draft, &saved.work.pr) else {
        return Ok(before());
    };
    let Some(part) = draft.text.part().filter(|_| !draft.is_unsent) else {
        return Ok(before());
    };
    let deed = LoopDeed::Describe {
        pr: pr.clone(),
        part: part.into(),
        was: kept.part.clone(),
        // It can still be missing. The description itself shows that to `Kept::outside`.
        around: None,
    };
    let since = match draft.text {
        // Without its time, a text for an open one could be any of its versions. But an
        // opening is no version: as soon as there are two, somebody has changed what we opened.
        Text::Open { .. } => draft.since.or(Some(Timestamp::UNIX_EPOCH)),
        // If our part from before is there, it is ours. With the time, any two changes of the
        // description would look as if somebody had put it back.
        Text::Describe { .. } if kept.part.0.is_some() => None,
        Text::Describe { .. } | Text::Retitle { .. } => draft.since,
    };
    let sent = Sent {
        since,
        earlier: saved.beside.earlier.clone(),
        ..Sent::default()
    };
    let found = hub.outside.hands.find_out(&me(saved)?, &deed, &sent).await;
    Ok(match found.map_err(|error| github_failed(&error))? {
        Found::NotMade(_) => before(),
        // If a person changed it, it is another one than ours, and is left alone.
        Found::Made(_) | Found::Unclear => (draft.text.hash(), kept.arounds_with(Some(draft))),
    })
}

/// A text whose step has ended without an answer.
pub(super) struct Sought {
    pub asked: Asked,
    /// When it was sent, by the clock of GitHub.
    pub since: Option<Timestamp>,
    /// It surely never reached GitHub.
    pub is_unsent: bool,
}

/// What to look for after a step that writes a text. `None` if there never was one.
pub(super) async fn sought(
    hub: &Hub,
    saved: &SavedWork,
    record: &StepRecord,
) -> Result<Option<Sought>, Failure> {
    let kept = Kept::read(hub, saved).await?;
    if let Some(draft) = kept.draft_for(record)
        && let Some(deed) = draft.text.deed(&saved.work)
    {
        let me = me(saved)?;
        return Ok(Some(Sought {
            asked: Asked {
                me,
                deed,
                criteria: None,
            },
            since: draft.since,
            is_unsent: draft.is_unsent,
        }));
    }
    if record.step != Step::Open {
        return Ok(None);
    }
    // The user can have opened one, or an engine that is gone.
    let since = began(hub, saved).await?;
    Ok(Some(Sought {
        asked: ask(hub, saved, record).await?,
        since,
        is_unsent: false,
    }))
}

/// A pull request that was closed before this belongs to something else.
async fn began(hub: &Hub, saved: &SavedWork) -> Result<Option<Timestamp>, Failure> {
    let steps = hub.outside.book.steps(saved.work.id).await;
    let steps = steps.map_err(|error| unread(&error))?.items;
    let began = steps.iter().filter_map(|line| match &line.part {
        StepPart::Began(record) => Some(record.began),
        StepPart::Ended { .. } => None,
    });
    let began = began.min();
    Ok(began.and_then(|began| began.checked_sub(CLOCKS).ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::pr_text::add_part;
    use crate::domain::work::Yield;

    fn draft(text: &str) -> Draft {
        Draft {
            step: Uuid::nil(),
            since: None,
            text: Text::Describe {
                part: text.into(),
                was: PartHash(None),
                around: None,
            },
            is_unsent: false,
        }
    }

    /// As it is read again after this answer.
    fn after(kept: &Kept, answer: &Answered) -> Option<Kept> {
        let notes = Loaded {
            items: vec![kept.after(answer)?],
            problems: Vec::new(),
        };
        Some(Kept::of(&notes))
    }

    /// Without the text, the step would look for nothing, and use up its tries while the
    /// computer is offline.
    #[test]
    fn a_text_that_was_not_sent_stays_and_says_so() {
        let before = part_hash("before");
        let kept = Kept {
            part: before.clone(),
            arounds: Vec::new(),
            title: None,
            draft: Some(draft("now")),
        };

        let after = after(&kept, &Answered::NotSent).expect("a note");

        assert_eq!(after.part, before);
        let draft = after.draft.expect("the text");
        assert!(draft.is_unsent);
        assert_eq!(draft.text.part(), Some("now"));
    }

    /// Or the next text would replace the one of a person, or never replace ours.
    #[test]
    fn a_part_is_ours_only_once_it_has_arrived() {
        let before = part_hash("before");
        let kept = Kept {
            part: before.clone(),
            arounds: Vec::new(),
            title: None,
            draft: Some(draft("now")),
        };
        let after = |answer| {
            let kept = after(&kept, &answer)?;
            assert!(kept.draft.is_none());
            Some(kept.part)
        };
        assert_eq!(
            after(Answered::Done(Yield::Nothing)),
            Some(part_hash("now"))
        );
        assert_eq!(after(Answered::Theirs(String::new())), Some(before.clone()));
        let failure = Failure {
            why: String::new(),
            again: true,
        };
        assert_eq!(after(Answered::Failed(failure)), Some(before));
        assert_eq!(after(Answered::Unclear), None);
    }

    #[test]
    fn only_a_part_that_we_wrote_is_ours() {
        let with = |part: &str| add_part("Of others.", part);
        let kept = Kept {
            part: part_hash("before"),
            arounds: Vec::new(),
            title: None,
            draft: Some(draft("now")),
        };
        for (part, is_ours) in [("before", true), ("now", true), ("Of somebody", false)] {
            let description = with(part).expect("a place");
            assert_eq!(kept.is_ours(&description), is_ours, "{part}");
        }
        assert!(!kept.is_ours("Of others."));
        assert!(!Kept::default().is_ours("Of others."));
    }

    /// Our part with this text around it.
    fn words(text: &str) -> Draft {
        Draft {
            text: Text::Describe {
                part: "ours".into(),
                was: PartHash(None),
                around: Some(TextAround {
                    text: text.into(),
                    was: PartHash(None),
                }),
            },
            ..draft("")
        }
    }

    fn with_arounds(arounds: &[&str]) -> Kept {
        Kept {
            arounds: arounds
                .iter()
                .filter_map(|text| hash_beside(text))
                .collect(),
            ..Kept::default()
        }
    }

    #[test]
    fn only_words_of_ours_around_our_part_are_replaced() {
        let body = |text: &str| add_part(text, "ours").expect("a place");
        let kept = with_arounds(&["Second.", "First."]);
        let of = |kept: &Kept, now: &str, new: &str| match kept.outside(&body(now), new.into()) {
            Outside::Same => "same".into(),
            Outside::Old => "old".into(),
            Outside::New(around) => {
                assert_eq!(around.text, new);
                let of = |text: &&&str| hash_beside(text).as_ref() == Some(&around.was);
                let was = ["First.", "Second.", "Sent."];
                format!("for {}", was.iter().find(of).expect("a text of ours"))
            }
        };
        for (now, new, expected) in [
            ("Second.", "Third.", "for Second."),
            ("Second.", "Second.", "same"),
            // Somebody has put it back, or the second one never arrived.
            ("First.", "Third.", "for First."),
            ("First.", "Second.", "for First."),
            ("First.", "First.", "same"),
            ("Mine.", "Third.", "old"),
            // The agent has nothing newer than what somebody has changed.
            ("Mine.", "Second.", "same"),
            ("", "Third.", "same"),
        ] {
            assert_eq!(of(&kept, now, new), expected, "{now} {new}");
        }
        for now in ["First.", "Mine."] {
            assert_eq!(of(&Kept::default(), now, "Third."), "same");
        }
        // Then nobody knows where our part is.
        assert!(matches!(
            kept.outside("Second.", "Third.".into()),
            Outside::Same
        ));

        let sent = |is_unsent| Kept {
            draft: Some(Draft {
                is_unsent,
                ..words("Sent.")
            }),
            ..kept.clone()
        };
        // Nobody knows yet whether it has arrived.
        assert_eq!(of(&sent(false), "Sent.", "Third."), "for Sent.");
        assert_eq!(of(&sent(false), "Second.", "Third."), "for Second.");
        assert_eq!(of(&sent(true), "Sent.", "Third."), "old");
    }

    /// Otherwise the note would grow with each repair.
    #[test]
    fn only_the_newest_texts_around_our_part_are_kept() {
        let mut kept = Kept::default();
        for number in 0..9 {
            kept.draft = Some(words(&format!("Text {}", number / 2)));
            kept = after(&kept, &Answered::Done(Yield::Nothing)).expect("a note");
        }
        let newest = [4, 3, 2, 1, 0].map(|number| format!("Text {number}"));
        let newest = newest.iter().filter_map(|text| hash_beside(text));
        assert_eq!(kept.arounds, newest.collect::<Vec<_>>());

        kept.draft = Some(words("Text 9"));
        let kept = after(&kept, &Answered::Done(Yield::Nothing)).expect("a note");
        assert_eq!(kept.arounds.len(), MOST_AROUND);
        assert_eq!(kept.arounds.first(), hash_beside("Text 9").as_ref());
    }

    /// Then whatever is in the description looks like the words of somebody else.
    #[test]
    fn without_a_readable_note_nothing_is_ours() {
        let kept = Kept {
            part: part_hash("before"),
            arounds: Vec::new(),
            title: None,
            draft: Some(draft("now")),
        };
        for note in [
            Note {
                version: VERSION + 1,
                ..kept.note()
            },
            Note {
                json: json!("?"),
                ..kept.note()
            },
        ] {
            let notes = Loaded {
                items: vec![note],
                problems: Vec::new(),
            };
            let read = Kept::of(&notes);
            assert_eq!(read.part, PartHash(None));
            assert!(read.draft.is_none());
        }
    }

    /// A change of the title says nothing about our part, and the other way round.
    #[test]
    fn a_title_and_a_part_are_known_side_by_side() {
        let done = || Answered::Done(Yield::Nothing);
        let title = |kept: &Kept, title: &str| Kept {
            draft: Some(Draft {
                text: Text::Retitle {
                    title: title.into(),
                    was: "Pay".into(),
                },
                ..draft("")
            }),
            ..kept.clone()
        };
        let before = Kept {
            part: part_hash("before"),
            arounds: Vec::new(),
            title: Some("Pay".into()),
            draft: None,
        };

        let renamed = after(&title(&before, "feat: pay"), &done()).expect("a note");
        assert_eq!(renamed.title().as_deref(), Some("feat: pay"));
        assert_eq!(renamed.part, before.part);

        let theirs = Answered::Theirs(String::new());
        let refused = after(&title(&before, "feat: pay"), &theirs).expect("a note");
        assert_eq!(refused.title().as_deref(), Some("Pay"));

        let described = Kept {
            draft: Some(draft("now")),
            ..renamed
        };
        let described = after(&described, &done()).expect("a note");
        assert_eq!(described.title().as_deref(), Some("feat: pay"));
        assert_eq!(described.part, part_hash("now"));
    }
}
