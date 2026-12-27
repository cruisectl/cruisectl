//! What our log knows. It has the moves of agents and what was undone, which no service
//! can tell.
//!
//! The log is made for people, so this reads the texts of
//! [`Label`](crate::engine::text::Label) again. What it doesn't know is left out, since the
//! services tell it too.

use std::collections::HashMap;
use std::ops::Range;

use jiff::Timestamp;
use uuid::Uuid;

use super::board::Board;
use crate::domain::report::{Done, Item, Missing, Place, Source, To, Unread, Who};
use crate::domain::{Actor, LogEntry, PrId, Stage, StoryKey, Verdict};
use crate::engine::deeds::{is_open_end, on_github};
use crate::engine::text::NOTHING_CHANGED;

const NO_SITE: &str = "An older version has written this down without its site in Jira.";
const UNSURE: &str = "It's unclear whether this worked.";

#[derive(Debug, Default)]
pub struct Logged {
    pub items: Vec<Item>,
    /// Moves that were undone, and their undoing.
    pub undone: Vec<Item>,
    /// Agents that ran in a terminal of the user.
    pub live: Vec<Live>,
    pub unread: Vec<Unread>,
    /// It's unclear whether these worked. If the service tells everything, it knows.
    pub unsure_in_jira: Vec<Unread>,
    pub unsure_on_github: Vec<Unread>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Live {
    pub story: StoryKey,
    pub agent: String,
    pub from: Timestamp,
    /// `None` if it still runs.
    pub until: Option<Timestamp>,
}

/// How an action ended.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Worked,
    ChangedNothing,
    Unsure,
}

fn end(entry: &LogEntry) -> End {
    let result = entry.result.as_str();
    if entry.stage == Stage::Sent {
        End::Unsure
    } else if result == NOTHING_CHANGED {
        End::ChangedNothing
    // A comment can be there although nobody knows who sees it.
    } else if result == "ok" || result.starts_with("ok, ") {
        End::Worked
    } else if is_open_end(result) || result.contains("unclear") || result.starts_with("Only partly")
    {
        End::Unsure
    } else {
        End::ChangedNothing
    }
}

fn who(actor: &Actor) -> Who {
    match actor {
        Actor::Agent(agent) => Who::Agent(agent.clone()),
        Actor::Me | Actor::Engine => Who::Me,
    }
}

/// `log` is the whole one, the oldest entry first: the undoing can come after `time`, and an
/// agent can have started before it.
pub fn read(log: &[LogEntry], board: &Board, time: &Range<Timestamp>) -> Logged {
    let mut logged = Logged::default();
    let mut moves = Moves::default();
    // The sessions of nobody knows which site.
    let mut nowhere = Logged::default();
    for entry in log {
        if let Some(what) = on_github(&entry.what) {
            logged.add_deed(what, entry, time);
            continue;
        }
        let Some(act) = Act::of(&entry.what) else {
            continue;
        };
        let is_here = match (&entry.site, &board.site) {
            (Some(there), Some(here)) => there.eq_ignore_ascii_case(here),
            (there, here) => there == here,
        };
        if is_here {
            logged.add_act(act, entry, board, time, &mut moves);
        } else if entry.site.is_none() && matches!(act, Act::Start(_) | Act::End(_)) {
            nowhere.add_act(act, entry, board, time, &mut moves);
        } else if entry.site.is_none()
            && time.contains(&entry.at)
            && let Some(what) = act.missing(board)
        {
            logged.unread.push(unread(what, entry, NO_SITE));
        }
    }
    moves.tell(&mut logged, time);
    for live in nowhere.live {
        let is_later = live.until.is_none_or(|until| until > time.start);
        if live.from < time.end && is_later {
            logged.unread.push(Unread {
                what: Missing::WhoDidIt,
                place: Some(live.story.to_string()),
                why: format!("{NO_SITE} The log says: start {}.", live.agent),
            });
        }
    }
    logged
}

fn unread(what: Missing, entry: &LogEntry, why: &str) -> Unread {
    Unread {
        what,
        place: entry.target.clone(),
        why: format!("{why} The log says: {}.", entry.what),
    }
}

/// Something that was done in Jira or in a terminal.
#[derive(Clone, Copy)]
enum Act<'a> {
    /// Also into a sprint or to another place in the list, since each can be undone.
    Move {
        place: &'a str,
        is_undo: bool,
    },
    Answer,
    Start(&'a str),
    End(&'a str),
}

impl<'a> Act<'a> {
    fn of(what: &'a str) -> Option<Self> {
        if what == "answer a comment" {
            return Some(Self::Answer);
        }
        let after = |start: &str| what.strip_prefix(start);
        if let Some(place) = after("move ") {
            let is_undo = false;
            return Some(Self::Move { place, is_undo });
        }
        if let Some(place) = after("undo: move ") {
            let is_undo = true;
            return Some(Self::Move { place, is_undo });
        }
        let start = after("start ").or_else(|| after("resume "));
        let end = || after("end ").or_else(|| after("stop "));
        let act = start.map(Self::Start).or_else(|| end().map(Self::End));
        act.filter(|act| !matches!(act, Self::Start("a sprint")))
    }

    /// What a report lacks without this. `None` if it wouldn't have it anyway.
    fn missing(self, board: &Board) -> Option<Missing> {
        match self {
            Self::Move { place, .. } => column(place, board).map(|_| Missing::Moves),
            Self::Answer => Some(Missing::Answers),
            Self::Start(_) | Self::End(_) => None,
        }
    }
}

fn column(place: &str, board: &Board) -> Option<To> {
    board.place(place.strip_prefix("to ")?)
}

/// A move of one story.
struct Moved {
    /// The one of its entry.
    id: Option<Uuid>,
    story: StoryKey,
    at: Timestamp,
    who: Who,
    /// `None` if it wasn't to a column.
    to: Option<To>,
    is_undone: bool,
}

#[derive(Default)]
struct Moves {
    all: Vec<Moved>,
    /// The places in `all` of what can still be undone, with the newest one last. An old undo
    /// doesn't say which one it takes back, so it's the newest one of its kind: a story can
    /// also have moved into a sprint or in the list since then.
    open: HashMap<StoryKey, Vec<usize>>,
}

impl Moves {
    fn add(
        &mut self,
        story: StoryKey,
        entry: &LogEntry,
        place: &str,
        is_undo: bool,
        board: &Board,
    ) {
        let mut to = column(place, board);
        let open = self.open.entry(story.clone()).or_default();
        let before = if is_undo {
            let is_it = |place: &usize| {
                let moved = &self.all[*place];
                match entry.undoes {
                    Some(undone) => moved.id == Some(undone),
                    None => moved.to.is_some() == to.is_some(),
                }
            };
            // An old entry can have the name of a column that nobody knows any more.
            let newest = || open.len().checked_sub(1).filter(|_| entry.undoes.is_none());
            let found = open.iter().rposition(is_it).or_else(newest);
            found.map(|place| open.remove(place))
        } else {
            open.push(self.all.len());
            None
        };
        if let Some(before) = before.map(|before| &mut self.all[before]) {
            before.is_undone = true;
            // One of the two can have a name that nobody knows any more.
            let is_column = to.is_some() || before.to.is_some();
            let any = |name: &str| To::Column {
                name: name.trim_start_matches("to ").into(),
                statuses: Vec::new(),
            };
            if is_column {
                before.to.get_or_insert_with(|| any(""));
                to.get_or_insert_with(|| any(place));
            }
        }
        self.all.push(Moved {
            id: entry.id,
            story,
            at: entry.at,
            who: who(&entry.actor),
            to,
            is_undone: is_undo,
        });
    }

    fn tell(self, logged: &mut Logged, time: &Range<Timestamp>) {
        for moved in self.all {
            let Some(to) = moved.to.filter(|_| time.contains(&moved.at)) else {
                continue;
            };
            let list = if moved.is_undone {
                &mut logged.undone
            } else {
                &mut logged.items
            };
            list.push(Item {
                at: Some(moved.at),
                who: moved.who,
                story: Some(moved.story),
                done: Done::Moved(to),
                link: None,
                source: Source::Log,
            });
        }
    }
}

impl Logged {
    fn add_act(
        &mut self,
        act: Act<'_>,
        entry: &LogEntry,
        board: &Board,
        time: &Range<Timestamp>,
        moves: &mut Moves,
    ) {
        let stories = entry.target.iter().flat_map(|target| target.split(", "));
        let mut stories = stories.map(|key| StoryKey(key.into()));
        let end = match act {
            // How a session ended is no matter here.
            Act::Start(_) | Act::End(_) => End::Worked,
            Act::Move { .. } | Act::Answer => end(entry),
        };
        match (act, end) {
            (_, End::ChangedNothing) => {}
            (Act::Move { is_undo, .. }, End::Unsure) => {
                let is_lacking = time.contains(&entry.at);
                if let Some(what) = act.missing(board).filter(|_| is_lacking) {
                    let unread = unread(what, entry, UNSURE);
                    // Jira has a move and its undoing, but not that they belong together.
                    let list = if is_undo {
                        &mut self.unread
                    } else {
                        &mut self.unsure_in_jira
                    };
                    list.push(unread);
                }
            }
            (Act::Move { place, is_undo }, End::Worked) => {
                stories.for_each(|story| moves.add(story, entry, place, is_undo, board));
            }
            (Act::Answer, _) if !time.contains(&entry.at) => {}
            (Act::Answer, End::Unsure) => {
                let unread = unread(Missing::Answers, entry, UNSURE);
                self.unsure_in_jira.push(unread);
            }
            (Act::Answer, End::Worked) => self.items.push(Item {
                at: Some(entry.at),
                who: who(&entry.actor),
                story: stories.next(),
                done: Done::Answered(Place::Story),
                link: None,
                source: Source::Log,
            }),
            (Act::Start(agent), _) => self.live.extend(stories.next().map(|story| Live {
                story,
                agent: agent.into(),
                from: entry.at,
                until: None,
            })),
            (Act::End(agent), _) => {
                let story = stories.next();
                let mut live = self.live.iter_mut();
                let is_it = |live: &&mut Live| {
                    live.until.is_none()
                        && live.agent == agent
                        && Some(&live.story) == story.as_ref()
                };
                if let Some(live) = live.find(is_it) {
                    live.until = Some(entry.at);
                }
            }
        }
    }

    /// `what` is without the word that it was on GitHub.
    fn add_deed(&mut self, what: &str, entry: &LogEntry, time: &Range<Timestamp>) {
        let Some((done, missing)) = deed(what, entry) else {
            return;
        };
        let end = match (&done, end(entry)) {
            // The log says which one it was in place of "ok".
            (Some(Done::Opened { .. }), _) => End::Worked,
            (_, end) => end,
        };
        // GitHub doesn't say when something was approved. It can have been after the time, but
        // not before, since GitHub gives only what waited then: that was another attempt.
        let is_approval = missing == Missing::Deployments;
        let is_later = entry.at >= time.end;
        match end {
            End::Worked if time.contains(&entry.at) || (is_approval && is_later) => {
                self.items.extend(done.map(|done| Item {
                    at: Some(entry.at),
                    who: who(&entry.actor),
                    story: None,
                    done,
                    link: None,
                    source: Source::Log,
                }));
            }
            End::Unsure if time.contains(&entry.at) => {
                self.unsure_on_github.push(unread(missing, entry, UNSURE));
            }
            _ => {}
        }
    }
}

/// What a deed was, and what a report lacks if nobody knows how it ended. The log has no
/// titles.
fn deed(what: &str, entry: &LogEntry) -> Option<(Option<Done>, Missing)> {
    let target = entry.target.as_deref()?;
    let title = String::new();
    // The commit behind it says nothing new.
    let pr = || read_pr(target.split_once(" at ").map_or(target, |(pr, _)| pr));
    let review = |verdict| {
        let done = pr().map(|pr| Done::Reviewed {
            title: title.clone(),
            pr,
            verdict,
        });
        Some((done, Missing::Reviews))
    };
    match what {
        "answer" => {
            let done = pr().map(|pr| Done::Answered(Place::Pr(pr)));
            Some((done, Missing::Answers))
        }
        "merge" => {
            let done = pr().map(|pr| Done::Merged { title, pr });
            Some((done, Missing::PullRequests))
        }
        "approve" => review(Verdict::Approved),
        "request changes" => review(Verdict::ChangesRequested),
        "review" => review(Verdict::Commented),
        "open a draft" | "open a pull request" => {
            let opened = entry.result.strip_prefix("Opened ");
            let opened = opened.and_then(|pr| read_pr(pr.trim_end_matches('.')));
            let done = opened.map(|pr| Done::Opened { title, pr });
            Some((done, Missing::PullRequests))
        }
        _ => {
            let names = what.strip_prefix("approve ")?;
            let (run, rest) = target.strip_prefix("run ")?.split_once(" of ")?;
            let done = Done::Deployed {
                repo: rest.split_once(", attempt ")?.0.into(),
                run: run.parse().ok()?,
                // They can't be told apart before GitHub has named them.
                environments: vec![names.into()],
            };
            Some((Some(done), Missing::Deployments))
        }
    }
}

fn read_pr(text: &str) -> Option<PrId> {
    let (repo, number) = text.rsplit_once('#')?;
    Some(PrId {
        repo: repo.into(),
        number: number.parse().ok()?,
    })
}
