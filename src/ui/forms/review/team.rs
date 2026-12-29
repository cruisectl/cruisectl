//! Sends a pull request to the team: no draft any more, with reviewers, and with its
//! story where the team looks for it.

use std::mem;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span, Text};

use crate::domain::{
    BoardKind, Cleanliness, Content, Deed, Effort, Errand, Link, Pr, PrId, Review, ReviewTrip, Sha,
    Snapshot, Story, StoryKey, StoryService, Subject, ToReview, ToTeam, by_itself, in_quotes,
    is_copilot, is_done, left_alone,
};
use crate::ui::app::hints::Hint;
use crate::ui::forms::fields::{Fields, beside_margin};
use crate::ui::forms::merge::{MOST_REASONS, doubts};
use crate::ui::forms::start::page::{Page, at_most, hint, that_fit};
use crate::ui::forms::{After, Form, FormStep, Opened};
use crate::ui::hits::Target;
use crate::ui::screens::View;
use crate::ui::text::{clean, width, wrap};

const PEOPLE: &str = "Reviewers";
const COPILOT: &str = "Copilot";
const STORY: &str = "Story";
const VERB: &str = "Send";
const MOVE: usize = 0;
const STORY_CHOICES: [&str; 2] = ["Move to review", "Leave it"];
const EFFORTS: [(Option<Effort>, &str); 4] = [
    (None, "No"),
    (Some(Effort::Lite), "Lite"),
    (Some(Effort::Balanced), "Balanced"),
    (Some(Effort::Max), "Max"),
];
/// More names don't help to find one.
const MOST_NAMES: usize = 8;
const HOW: &str = "Names of people or teams, such as lena or shop/payments, with commas between \
    them. A review by Copilot can cost money, so it has a question of its own.";
const NOT_HERE: &str = "Choose Copilot below, it can cost money.";
const NOBODY: &str = "Name a reviewer first.";
const WAIT_FOR_NOTES: &str = "Wait until it's clear who gets a message and how big the change is.";
const WAIT: &str = "Wait until Jira says where the story goes, or choose to leave it.";

pub fn open(pr: &Pr, head: &Sha, s: &Snapshot) -> Opened {
    Opened::Form(Box::new(TeamForm::new(pr, head, s)))
}

/// What is known about the story of the pull request.
#[derive(Debug)]
enum Its {
    /// There is none to move, and perhaps the user has to know why.
    Nothing(Option<String>),
    /// Its service hasn't said yet where it goes.
    Asked(StoryKey),
    Known(ToReview),
}

impl Its {
    fn of(pr: &Pr, s: &Snapshot) -> Self {
        let Some(key) = &pr.story else {
            return Self::Nothing(None);
        };
        // The issue is only open or closed then, so it can't wait for a review anywhere.
        if s.service == StoryService::GitHub && s.board == BoardKind::Columns {
            return Self::Nothing(None);
        }
        if !pr.link.is_sure() {
            let why = match pr.link {
                Link::Number => format!("Only the number in the branch fits {key}"),
                _ => format!("Only the text of the pull request names {key}"),
            };
            return Self::Nothing(Some(format!(
                "{why}, so the story stays where it is. To have it moved, link them first."
            )));
        }
        if s.stories.iter().all(|story| story.key != *key) {
            let why = format!("The board doesn't show {key}, so the story stays where it is.");
            let why = why + by_itself(key, s);
            return Self::Nothing(Some(why));
        }
        Self::Asked(key.clone())
    }

    fn key(&self) -> Option<&StoryKey> {
        match self {
            Self::Nothing(_) => None,
            Self::Asked(key) => Some(key),
            Self::Known(to) => Some(to.key()),
        }
    }

    /// Whether the user can choose what becomes of it.
    fn is_open(&self) -> bool {
        matches!(self, Self::Asked(_) | Self::Known(ToReview::Goes(_)))
    }
}

#[derive(Debug)]
struct TeamForm {
    pr: PrId,
    name: String,
    head: Sha,
    is_draft: bool,
    clean: Cleanliness,
    /// Who has to do with the repo, without those who are asked already.
    known: Vec<String>,
    /// Who was asked for the last pull request, as they are in the field, and its number.
    last: Option<(String, u32)>,
    story: Its,
    /// Where its story is.
    service: StoryService,
    /// What the user has chosen for it, for when the choice isn't there.
    story_choice: usize,
    /// Who else gets a message, as soon as that is known.
    team: Option<ToTeam>,
    /// Whether the last answer says something else than the screen.
    is_news: bool,
    fields: Fields,
    problem: Option<String>,
}

impl TeamForm {
    fn new(pr: &Pr, head: &Sha, s: &Snapshot) -> Self {
        let copilot = EFFORTS.map(|(_, name)| name).into();
        let last = last_asked(pr, s);
        let people = last.as_ref().map_or("", |(people, _)| people);
        let fields = Fields::default()
            .line(PEOPLE, people)
            .choice(COPILOT, copilot, 0)
            .and_send();
        let mut form = Self {
            pr: pr.id.clone(),
            name: in_quotes(&pr.title),
            head: head.clone(),
            is_draft: pr.draft,
            clean: pr.clean.clone(),
            known: known(pr, s),
            last,
            story: Its::of(pr, s),
            service: s.service,
            story_choice: MOVE,
            team: None,
            is_news: false,
            fields,
            problem: None,
        };
        form.fit_choice();
        form
    }

    /// The choice is only there while the story can move, or it would say the opposite of the
    /// text below it.
    fn fit_choice(&mut self) {
        match (self.story.is_open(), self.fields.chosen(STORY)) {
            (true, None) => {
                let fields = mem::take(&mut self.fields);
                self.fields = fields.choice(STORY, STORY_CHOICES.into(), self.story_choice);
            }
            (false, Some(_)) => {
                let chosen = self.fields.take_choice(STORY);
                self.story_choice = chosen.unwrap_or(MOVE);
            }
            _ => {}
        }
    }

    fn people(&self) -> Vec<String> {
        let mut people: Vec<String> = Vec::new();
        let names = self.fields.text(PEOPLE).split([',', ' ']);
        for name in names.map(|name| name.trim().trim_start_matches('@')) {
            let is_there = people.iter().any(|known| known.eq_ignore_ascii_case(name));
            if !name.is_empty() && !is_there {
                people.push(name.into());
            }
        }
        people
    }

    fn effort(&self) -> Option<Effort> {
        EFFORTS.get(self.fields.chosen(COPILOT)?)?.0
    }

    fn copilot(&self) -> Option<Deed> {
        let (pr, head) = (self.pr.clone(), self.head.clone());
        let effort = self.effort()?;
        Some(Deed::AskCopilot { pr, head, effort })
    }

    fn errand(&self) -> Option<Errand> {
        let (pr, head) = (self.pr.clone(), self.head.clone());
        let ready = self.is_draft.then(|| Deed::SetDraft {
            pr: pr.clone(),
            head: head.clone(),
            draft: false,
        });
        let people = self.people();
        let ask = (!people.is_empty()).then_some(Deed::AskReviewers { pr, head, people });
        match (ready, ask) {
            (Some(deed), then) => Some(Errand {
                then,
                team: self.team.clone(),
                ..deed.into()
            }),
            (None, Some(deed)) => Some(deed.into()),
            (None, None) => self.copilot().map(Into::into),
        }
    }

    fn moves_story(&self) -> bool {
        self.fields.chosen(STORY).unwrap_or(self.story_choice) == MOVE
    }

    /// What the question has to say about the story, or why that isn't known yet.
    fn to_review(&self) -> Result<Option<ToReview>, String> {
        match &self.story {
            _ if !self.moves_story() => Ok(None),
            Its::Asked(_) => Err(self.service.says(WAIT)),
            Its::Nothing(_)
            | Its::Known(ToReview::There { .. } | ToReview::OnlyOpenOrClosed(_)) => Ok(None),
            Its::Known(to) => Ok(Some(to.clone())),
        }
    }

    fn decided(&self) -> Result<FormStep, String> {
        if self.people().iter().any(|name| is_copilot(name)) {
            return Err(NOT_HERE.into());
        }
        let story = self.to_review()?;
        if self.is_draft && self.team.is_none() {
            return Err(WAIT_FOR_NOTES.into());
        }
        match (self.errand(), story) {
            (Some(errand), story) => Ok(FormStep::Send(Box::new(Errand { story, ..errand }))),
            (None, Some(ToReview::Goes(trip))) => Ok(FormStep::Move(trip)),
            (None, _) => Err(NOBODY.into()),
        }
    }

    fn send(&mut self) -> FormStep {
        self.decided().unwrap_or_else(|why| {
            self.problem = Some(why);
            FormStep::Stay
        })
    }

    /// What becomes of the story, as far as that is known.
    fn about_story(&self, s: &Snapshot) -> Option<String> {
        match &self.story {
            Its::Nothing(why) => why.clone(),
            its if !self.moves_story() => left_alone(&[its.key()?], s),
            Its::Asked(key) => Some(format!(
                "{} is asked where {key} goes.",
                self.service.name()
            )),
            Its::Known(to) => {
                let Some(trip) = to.trip() else {
                    return Some(to.text(s));
                };
                let others = [self.other_issues(trip, s), self.other_drafts(&trip.key, s)];
                let others = others.into_iter().flatten();
                Some(others.fold(to.text(s), |text, other| format!("{text} {other}")))
            }
        }
    }

    /// A pull request often closes several issues, and only the first one goes along.
    fn other_issues(&self, trip: &ReviewTrip, s: &Snapshot) -> Option<String> {
        if self.service != StoryService::GitHub {
            return None;
        }
        let pr = s.prs.iter().find(|pr| pr.id == self.pr)?;
        // One column can join the statuses of several owners.
        let review = s.column_with(&trip.to.id);
        let is_there = |story: &Story| {
            story.status.id == trip.to.id || (review.is_some() && s.column_of(story) == review)
        };
        let has_to_go = |key: &&StoryKey| {
            let story = s.stories.iter().find(|story| story.key == **key);
            story.is_some_and(|it| !is_there(it) && !is_done(s, it))
        };
        let others: Vec<_> = pr.also.iter().filter(has_to_go).collect();
        let text = left_alone(&others, s)?;
        let (they, them) = match others[..] {
            [_] => ("it", "it"),
            _ => ("they", "them"),
        };
        Some(format!(
            "{text} If {they} should go too, move {them} on the board."
        ))
    }

    /// The team would look for all of the story.
    fn other_drafts(&self, key: &StoryKey, s: &Snapshot) -> Option<String> {
        let is_other = |pr: &&Pr| pr.is_open() && pr.draft && pr.id != self.pr;
        let others = s.prs.iter().filter(is_other);
        let mut others = others.filter(|pr| pr.story.as_ref() == Some(key));
        let other = others.next()?;
        Some(format!(
            "Another of its pull requests is still a draft: {}.",
            other.id
        ))
    }

    /// Adds the name, or takes it out again.
    fn turn(&mut self, name: &str) {
        let mut people = self.people();
        let place = people.iter().position(|known| known == name);
        match place {
            Some(at) => {
                people.remove(at);
            }
            None => people.push(name.into()),
        }
        self.fields.set(PEOPLE, &people.join(", "));
    }

    /// A list shows so many reasons at the most.
    fn about(&self, most: usize) -> Vec<String> {
        let what = if self.is_draft {
            "It is a draft now. Others get a message once it isn't."
        } else {
            "It is no draft any more."
        };
        let mut about = vec![format!("Commit {}. {what}", self.head.short())];
        about.extend(doubts(&self.clean, &self.head, most));
        if let Some((people, number)) = &self.last
            && self.fields.text(PEOPLE) == people
        {
            about.push(format!("The reviewers are those of #{number}."));
        }
        about.push(HOW.into());
        about
    }

    fn below(&self, area: Rect, s: &Snapshot) -> Below<'_> {
        let [_, column] = beside_margin(area);
        let rows = |text: String| wrap(&clean(&text), usize::from(column.width));
        let owners = self.team.iter().flat_map(|team| team.owners.lines());
        Below {
            story: self.about_story(s).map(rows).unwrap_or_default(),
            known: &self.known,
            owners: owners.flat_map(rows).collect(),
        }
    }

    fn hints(&self) -> Vec<Hint> {
        let send = self.fields.send_hint(VERB);
        let close = hint("Esc", "Cancel", KeyCode::Esc);
        let fields = self.fields.hints().into_iter();
        send.into_iter().chain(fields).chain([close]).collect()
    }
}

/// The logins of those who wrote or reviewed something in the repo. An AI among the
/// authors can't be told from a person here, and GitHub refuses what it can't ask.
fn known(pr: &Pr, s: &Snapshot) -> Vec<String> {
    let me = s.github_me.as_ref();
    let mut known: Vec<String> = Vec::new();
    for other in s.prs.iter().filter(|other| other.id.repo == pr.id.repo) {
        let people = other.reviewers.iter().filter(|review| review.ai.is_none());
        let reviewers = people.map(|review| (&review.person, name_of(review, &pr.id)));
        let author = (&other.author, clean(&other.author.name));
        for (person, name) in [author].into_iter().chain(reviewers) {
            let is_out = person.id == pr.author.id || me.is_some_and(|me| me.id == person.id);
            let is_asked = pr
                .reviewers
                .iter()
                .any(|review| review.person.id == person.id);
            if !is_out && !is_asked && !is_copilot(&name) && !known.contains(&name) {
                known.push(name);
            }
        }
    }
    known.sort_by_key(|name| name.to_lowercase());
    known.truncate(MOST_NAMES);
    known
}

/// As GitHub is asked for them. A team needs the name of its owner.
fn name_of(review: &Review, pr: &PrId) -> String {
    let name = clean(&review.person.name);
    match pr.repo.split_once('/') {
        Some((owner, _)) if review.is_team => format!("{owner}/{name}"),
        _ => name,
    }
}

/// Whom the user asked for their last pull request in the repo, with its number. `None` if
/// somebody is asked for this one already.
fn last_asked(pr: &Pr, s: &Snapshot) -> Option<(String, u32)> {
    let me = &s.github_me.as_ref()?.id;
    // The loop asks Copilot by itself, and whoever answers a comment is among them too.
    let is_asked = |review: &&Review| {
        let is_ai = review.ai.is_some() || is_copilot(&review.person.name);
        !is_ai && (review.is_team || review.person.id != pr.author.id)
    };
    let has_some = pr.reviewers.iter().any(|review| is_asked(&review));
    if !pr.draft || has_some || pr.author.id != *me {
        return None;
    }
    let people = |other: &Pr| {
        let people = other.reviewers.iter().filter(is_asked);
        let mut people: Vec<_> = people.map(|review| name_of(review, &pr.id)).collect();
        people.dedup();
        people
    };
    let is_mine =
        |other: &&Pr| other.author.id == *me && other.id.repo == pr.id.repo && other.id != pr.id;
    let others = s.prs.iter().filter(is_mine);
    let others = others.map(|other| (people(other), other.id.number));
    let asked = others.filter(|(people, _)| !people.is_empty());
    let (people, number) = asked.max_by_key(|(_, number)| *number)?;
    // The user goes on with the next name.
    Some((format!("{}, ", people.join(", ")), number))
}

/// What stands below the fields: what becomes of the story, names to click and the owners.
struct Below<'a> {
    story: Vec<String>,
    known: &'a [String],
    owners: Vec<String>,
}

impl Below<'_> {
    /// The gap above the names, and them.
    fn for_names(&self) -> usize {
        1 + usize::from(!self.known.is_empty())
    }

    fn rows(&self) -> u16 {
        to_u16(self.story.len() + self.for_names() + self.owners.len())
    }

    /// Each text has a row then, which says if there is more.
    fn least_rows(&self) -> u16 {
        to_u16(self.story.len().min(1) + self.for_names() + self.owners.len().min(1))
    }

    fn draw(self, frame: &mut Frame, area: Rect, view: &View) {
        let columns = usize::from(area.width);
        let used = self.for_names() + self.owners.len().min(1);
        let story = at_most(
            self.story,
            usize::from(area.height).saturating_sub(used),
            columns,
        );
        let rows = [
            Constraint::Length(to_u16(story.len())),
            Constraint::Length(1),
            Constraint::Length(u16::from(!self.known.is_empty())),
            Constraint::Fill(1),
        ];
        let [for_story, _, names, others] = Layout::vertical(rows).areas(area);
        let owners = at_most(self.owners, usize::from(others.height), columns);
        let story = story
            .into_iter()
            .map(|row| Line::styled(row, view.theme.dim()));
        frame.render_widget(Text::from_iter(story), for_story);
        frame.render_widget(Text::from_iter(owners.into_iter().map(Line::from)), others);
        if self.known.is_empty() {
            return;
        }
        let title = "Known here: ";
        let mut line = vec![Span::styled(title, view.theme.dim())];
        let mut parts = vec![(width(title), None)];
        for name in self.known {
            line.extend([Span::styled(name.clone(), view.theme.key()), "  ".into()]);
            parts.extend([(width(name), Some(Target::Choice(name.clone()))), (2, None)]);
        }
        frame.render_widget(Line::from(line), names);
        if let Some(row) = names.rows().next() {
            view.hits.add_row(row, parts);
        }
    }
}

fn to_u16(rows: usize) -> u16 {
    u16::try_from(rows).unwrap_or(u16::MAX)
}

impl Form for TeamForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let below = self.below(area, view.snapshot);
        let for_fields = self.fields.least_rows();
        // With the row that sends them.
        let room = below.rows().saturating_add(for_fields + 1);
        let page = Page {
            title: &format!("Send {} {} to the team", self.pr, self.name),
            about: &that_fit(area, room, MOST_REASONS, |most| self.about(most)),
            least_inside: for_fields + below.least_rows(),
            problem: self.problem.as_deref(),
            send: self.fields.send_row(VERB),
            hints: &self.hints(),
        };
        let inside = page.draw(frame, area, view);
        let rows = [Constraint::Length(for_fields), Constraint::Fill(1)];
        let [fields, rest] = Layout::vertical(rows).areas(inside);
        self.fields.draw(frame, fields, view);
        let [_, rest] = beside_margin(rest);
        below.draw(frame, rest, view);
    }

    fn is_answer(&self, key: KeyEvent) -> bool {
        self.fields.sends(key)
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        self.problem = None;
        if key.code == KeyCode::Esc {
            return FormStep::Close;
        } else if self.fields.sends(key) {
            return self.send();
        }
        self.problem = self.fields.stops_enter(key).map(Into::into);
        self.fields.on_key(key);
        FormStep::Stay
    }

    fn on_choice(&mut self, id: &str, _: bool) -> FormStep {
        if !self.fields.on_choice(id) && self.known.iter().any(|name| name == id) {
            self.turn(id);
        }
        FormStep::Stay
    }

    fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        self.fields.on_point(text, limit, column);
    }

    fn fields(&mut self) -> Option<&mut Fields> {
        Some(&mut self.fields)
    }

    fn on_paste(&mut self, text: &str) {
        self.fields.on_paste(text);
    }

    fn first_look(&self) -> Option<Subject> {
        let story = self.story.key()?.clone();
        let repo = self.pr.repo.clone();
        Some(Subject::ToReview { story, repo })
    }

    fn also_looks(&self) -> Vec<Subject> {
        let owners = self.is_draft.then(|| Subject::ToTeam(self.pr.clone()));
        owners.into_iter().collect()
    }

    fn on_look(&mut self, content: &Content) {
        // The same answer comes again and again, and must not hold up a key.
        match content {
            Content::ToReview(to) => {
                self.is_news |= !matches!(&self.story, Its::Known(known) if known == to);
                self.story = Its::Known(to.clone());
                self.fit_choice();
            }
            Content::ToTeam(team) => {
                // The question after the key says it too.
                self.team = Some((**team).clone());
            }
            _ => {}
        }
    }

    /// If only the story moves, no question comes after the key.
    fn asks_anew(&mut self) -> bool {
        mem::take(&mut self.is_news)
    }

    /// Copilot is asked after the others, with a question of its own.
    fn after(&self) -> Vec<After> {
        let is_alone = self
            .errand()
            .is_some_and(|errand| matches!(errand.deed, Deed::AskCopilot { .. }));
        let copilot = self.copilot().filter(|_| !is_alone);
        copilot.into_iter().map(After::Deed).collect()
    }
}
