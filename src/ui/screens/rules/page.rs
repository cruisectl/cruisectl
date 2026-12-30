//! The page of one repo: the suggestions, and all about the one under the cursor.

use std::collections::HashSet;

use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::rows::{self, comment, source, suggestion};
use super::{OpenRules, draw_above};
use crate::domain::rule::{
    CommentHand, CommentHands, GuideEntry, GuideRemoval, KeptComment, RuleSuggestion, RuleWay,
    RulesPage, SuggestedRule,
};
use crate::domain::{BAR, Subject};
use crate::ui::hits::RuleRow;
use crate::ui::screens::View;
use crate::ui::screens::looks::place;
use crate::ui::screens::table::{Column, Table};
use crate::ui::screens::words::{age, count};
use crate::ui::signs::LOOK;
use crate::ui::text::{chop, clean, width, wrap};
use crate::ui::theme::Theme;

const COLUMNS: [Column; 4] = [Column::Sign, Column::Left, Column::Title, Column::Right];
const NOT_ALL: &str = "Not all of it is here. The end of the list says what is missing.";
const UNREAD: &str = "What an AI suggested for it, and what you declined, can't be read.";
const MORE: &str = "A larger window shows more.";
const MORE_BEHIND: &str = "The rows behind it show more, and so does a larger window.";
/// So many rows of the list stay, however long the text below is.
const LEAST_ROWS: u16 = 4;
const STAYS_AS_IT_IS: &str =
    "cruisectl doesn't change the repo. If you want the rule, copy it and add it yourself.";
const REMOVE_IT_YOURSELF: &str =
    "Compare them yourself. cruisectl doesn't change the repo, so take the lines out yourself.";
const DECLINED: &str = "You declined this, so it isn't suggested again.";
const GONE: &str = "cruisectl doesn't have this comment any more. Its pull request may still show \
                    it.";

pub fn draw(frame: &mut Frame, area: Rect, view: &View, open: &OpenRules) {
    let theme = view.theme;
    let at = Subject::Rules(open.repo.clone());
    let [title, _, area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    frame.render_widget(Line::styled(clean(&open.repo), theme.title()), title);
    let mut above: Vec<_> = view.looks.state(&at, view.now, theme).into_iter().collect();
    let Some(page) = view.looks.rules(&open.repo) else {
        draw_above(frame, area, above);
        return;
    };
    above.push((who_looked(page, view.now), theme.dim()));
    if rows::lacks_something(page) {
        above.push((format!("{LOOK} {NOT_ALL}"), theme.warning()));
    }
    let area = draw_above(frame, area, above);
    let groups = open.groups(page);
    // Each has its name and then an empty row, or a line that says that there is nothing.
    let rows = groups.iter().map(|group| group.entries.len().max(1) + 2);
    let filter = usize::from(open.rows.is_filtered());
    let rows = (rows.sum::<usize>() + filter).saturating_sub(1);
    let mut height = u16::try_from(rows).unwrap_or(u16::MAX).min(area.height / 2);
    let mut text = Text {
        lines: vec![Line::default()],
        width: usize::from(area.width),
        now: view.now,
        theme,
    };
    // Drawing the list does that too, but the text needs the row before.
    open.rows
        .update(groups.iter().flat_map(|group| &group.entries));
    let row = open.rows.current();
    if let Some(row) = &row {
        text.about(page, row);
    }
    let mut lines = text.lines;
    // Only for these, since a list that moves under the mouse makes a second click hit
    // another row.
    if let Some(RuleRow::Behind(..) | RuleRow::Why(_)) = row {
        let needed = u16::try_from(lines.len()).unwrap_or(u16::MAX);
        let left = area.height.saturating_sub(needed).max(LEAST_ROWS);
        height = height.min(left);
    }
    let [list, below] =
        Layout::vertical([Constraint::Length(height), Constraint::Fill(1)]).areas(area);
    let table = Table {
        list: &open.rows,
        groups: &groups,
        columns: &COLUMNS,
        empty: None,
        wraps: false,
    };
    table.draw(frame, list, view, |row| row.cells(view.now, theme));
    let Some(row) = row else {
        return;
    };
    let room = usize::from(below.height);
    if lines.len() > room && room > 0 {
        lines.truncate(room - 1);
        let more = if rows::has_more(&row) {
            MORE_BEHIND
        } else {
            MORE
        };
        lines.push(Line::styled(more, theme.dim()));
    }
    frame.render_widget(Paragraph::new(lines), below);
}

fn ago(now: Timestamp, at: Timestamp) -> String {
    match age(now, at).as_str() {
        "now" => "just now".into(),
        age => format!("{age} ago"),
    }
}

fn who_looked(page: &RulesPage, now: Timestamp) -> String {
    let rules = &page.rules;
    let answer = rules.answer.as_ref();
    let first = match answer {
        _ if page.unread.is_some() => UNREAD.into(),
        Some(answer) => format!("{} looked {}.", clean(&answer.by), ago(now, answer.at)),
        // One can have looked and failed.
        None => "No AI has suggested rules for it yet.".into(),
    };
    // It got the comments, so they aren't new any more, but there is no answer to them.
    let tried = rules.tried.filter(|tried| {
        let answered = answer.map(|answer| answer.at);
        answered.is_none_or(|answered| *tried > answered)
    });
    let tried = tried.map_or_else(String::new, |tried| {
        let when = ago(now, tried);
        format!(" An AI got the comments {when}, and there is no answer to that.")
    });
    let new = match (page.new_comments, rules.asked_last()) {
        // There can be some that don't count.
        (0, Some(_)) => "No new comment counts since.".into(),
        (0, None) => "cruisectl has no comment that counts for it yet.".into(),
        (1, Some(_)) => "1 comment is new since.".into(),
        (new, Some(_)) => format!("{new} comments are new since."),
        (new, None) => format!("There {} for it.", are(new)),
    };
    format!("{first}{tried} {new}")
}

fn are(comments: usize) -> String {
    let verb = if comments == 1 { "is" } else { "are" };
    format!("{verb} {}", count(comments, "comment", "comments"))
}

/// What stands below the list.
struct Text {
    lines: Vec<Line<'static>>,
    width: usize,
    now: Timestamp,
    theme: Theme,
}

impl Text {
    fn say(&mut self, text: &str, style: Style) {
        let rows = wrap(text, self.width).into_iter();
        self.lines.extend(rows.map(|row| Line::styled(row, style)));
    }

    /// Words from outside. They could pass for ours without the bar.
    fn quote(&mut self, rows: impl IntoIterator<Item = String>) {
        let bar = Span::styled(BAR, self.theme.line());
        let line = |row| Line::from(vec![bar.clone(), Span::raw(row)]);
        self.lines.extend(rows.into_iter().map(line));
    }

    fn inside(&self) -> usize {
        self.width.saturating_sub(width(BAR))
    }

    fn quote_words(&mut self, words: &str) {
        let inside = self.inside();
        let rows = words.lines().flat_map(|line| {
            let rows = wrap(&clean(line), inside);
            if rows.is_empty() {
                vec![String::new()]
            } else {
                rows
            }
        });
        let rows: Vec<String> = rows.collect();
        self.quote(rows);
    }

    /// How far in a line begins can mean something, so all spaces stay.
    fn quote_entry(&mut self, entry: &GuideEntry) {
        let inside = self.inside();
        let lines = entry.lines.iter();
        let rows = lines.flat_map(|line| chop(&clean(line), inside));
        let rows: Vec<String> = rows.collect();
        self.quote(rows);
    }

    fn about(&mut self, page: &RulesPage, row: &RuleRow) {
        if *row == RuleRow::LastLook {
            if let Some(why) = rows::last_look(page) {
                let text = format!("The last look by itself came to nothing: {why}");
                self.say(&text, Style::new());
            }
            return;
        }
        if let RuleRow::Missing(nth) = row {
            if let Some(text) = rows::missing(page).get(*nth) {
                self.say(text, Style::new());
            }
            return;
        }
        if let (RuleRow::Why(_), Some(why)) = (row, suggestion(row).and_then(rows::reason)) {
            self.say("The reason, as the AI says:", self.theme.title());
            self.quote_words(why.as_str());
            return;
        }
        if let Some(from) = source(row) {
            let number = from.pr.number;
            return match comment(page, from) {
                Some(kept) => self.comment(kept),
                None => {
                    self.say(&format!("#{number}"), self.theme.title());
                    self.say(GONE, Style::new());
                }
            };
        }
        if let (RuleRow::Behind(..), Some(entry)) = (row, rows::entry(row)) {
            self.quote_entry(entry);
            return;
        }
        if matches!(row, RuleRow::Declined(_)) {
            self.say(DECLINED, self.theme.dim());
        }
        match suggestion(row) {
            Some(RuleSuggestion::Rule(rule)) => self.rule(rule),
            Some(RuleSuggestion::Removal(it)) => self.removal(it),
            None => {}
        }
    }

    fn rule(&mut self, rule: &SuggestedRule) {
        let title = match rule.way {
            RuleWay::Linter => "A linter could find this:",
            RuleWay::Test => "A test could notice this:",
            RuleWay::Sentence { .. } => "A sentence for the guide that people and agents read:",
        };
        self.say(title, self.theme.title());
        self.quote_words(rule.words.as_str());
        if let RuleWay::Sentence { why } = &rule.way {
            self.say(
                "Why no linter or test can do it, as the AI says:",
                Style::new(),
            );
            self.quote_words(why.as_str());
        }
        let prs = rule.comments.iter().map(|from| &from.pr);
        let prs = prs.map(|pr| (pr.repo.to_lowercase(), pr.number));
        let prs = prs.collect::<HashSet<_>>().len();
        let comments = count(rule.comments.len(), "comment", "comments");
        let prs = count(prs, "pull request", "pull requests");
        self.say(&format!("It comes from {comments} in {prs}."), Style::new());
        self.say(STAYS_AS_IT_IS, self.theme.dim());
    }

    fn removal(&mut self, it: &GuideRemoval) {
        let title = format!("{}, {}, could go.", clean(&it.file), lines_of(&it.entry));
        self.say(&title, self.theme.title());
        let says = it.same_as.as_ref().map_or_else(
            || "The AI says that it is out of date:".to_owned(),
            |same| {
                let verb = if same.lines.len() == 1 { "says" } else { "say" };
                let which = lines_of(same);
                format!("The AI says that {which} {verb} the same. Its reason:")
            },
        );
        self.say(&says, Style::new());
        // The rows behind it show the lines in a small window too, but not the reason.
        self.quote_words(it.why.as_str());
        self.say("This would go:", Style::new());
        self.quote_entry(&it.entry);
        if let Some(same) = &it.same_as {
            self.say("This would stay:", Style::new());
            self.quote_entry(same);
        }
        self.say(REMOVE_IT_YOURSELF, self.theme.dim());
    }

    fn comment(&mut self, kept: &KeptComment) {
        let number = kept.from.pr.number;
        let place = kept.place.as_ref().map(place);
        let place = place.map_or_else(String::new, |place| format!(", {place}"));
        self.say(&format!("#{number}{place}"), self.theme.title());
        let when = ago(self.now, kept.at);
        let name = |hand: &CommentHand| {
            let name = clean(&hand.who.name);
            if hand.is_bot {
                format!("{name} (a bot)")
            } else {
                name
            }
        };
        match &kept.hands {
            CommentHands::OwnReviewer => {
                self.say(&format!("The reviewer of cruisectl, {when}"), Style::new());
            }
            CommentHands::Known { author, others } => {
                self.say(&format!("{}, {when}", name(author)), Style::new());
                if !others.is_empty() {
                    let others: Vec<String> = others.iter().map(name).collect();
                    let text = format!("Words of others can be in it: {}.", others.join(", "));
                    self.say(&text, Style::new());
                }
            }
            CommentHands::Unknown => {
                let text = format!("{when}. cruisectl doesn't know whose words are in it.");
                self.say(&text, Style::new());
            }
        }
        if kept.is_rejected {
            self.say("You or an agent said that it isn't right.", Style::new());
        }
        self.quote_words(kept.words.as_str());
    }
}

fn lines_of(entry: &GuideEntry) -> String {
    let last = entry.first + entry.lines.len().saturating_sub(1);
    if last == entry.first {
        format!("line {last}")
    } else {
        format!("lines {} to {last}", entry.first)
    }
}
