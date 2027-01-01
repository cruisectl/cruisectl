//! What a command does, whether it comes from a key, the prompt or the mouse.

use super::panes::LIST;
use super::posts::show_unsent;
use super::questions::Question;
use super::review_hints::Advice;
use super::way::not_here_yet;
use super::{App, Effect, Engine, Leaving, around};
use crate::domain::{BoardKind, Doubt, ItemRef, Snapshot, Unsaved};
use crate::ui::command::vim::{self, VimWord};
use crate::ui::command::{self, Cmd, ScreenId};
use crate::ui::hits::Target;
use crate::ui::layout::Direction;
use crate::ui::notices::CLOSE_FIRST;
use crate::ui::screens::detail::Detail;
use crate::ui::screens::help::Help;
use crate::ui::screens::prompt::{Kind, Prompt};
use crate::ui::unsaved::{behind, off_the_board};

const FOR_PANES: &str = "Use :sp for panes. :split is about a pull request that you open first.";

impl App {
    pub(super) fn run_typed(&mut self, text: &str) -> Vec<Effect> {
        if text.trim().is_empty() {
            return Vec::new();
        }
        if let Some(command) = command::ai(text) {
            self.help = None;
            return self.ask_ai(command);
        }
        if let Some(command) = command::report(text) {
            return self.run_typed_report(command);
        }
        if let Some(command) = command::slides(text) {
            return self.run_typed_slides(command);
        }
        match command::parse(text) {
            Ok(Cmd::Help) if self.help.is_some() => Vec::new(),
            Ok(Cmd::Close) => self.close_or_quit(),
            // They are for what lies behind the help.
            Ok(
                Cmd::Pane(_) | Cmd::Edit | Cmd::Undo | Cmd::NewStory | Cmd::LogTime | Cmd::Sprints,
            ) if self.help.is_some() => {
                self.front.messages.inform(CLOSE_FIRST);
                Vec::new()
            }
            Ok(Cmd::ProposeSplit) if self.is_among_panes() => {
                self.run_vim_word(VimWord::Hint(FOR_PANES))
            }
            Ok(cmd) => self.run(cmd),
            Err(problem) => {
                if let Some(word) = vim::read(text) {
                    return self.run_vim_word(word);
                }
                let help = Target::Typed(":help");
                let offer = command::meant(text).map_or(help, Target::Suggested);
                self.front.messages.fail_with(&problem, Some(offer));
                Vec::new()
            }
        }
    }

    pub(super) fn run(&mut self, cmd: Cmd) -> Vec<Effect> {
        self.panes.forget_way_out();
        self.front.messages.tip.on_command(cmd);
        if self.says_gap(cmd) {
            return Vec::new();
        }
        if cmd == Cmd::Rerun && self.can_restart() {
            return self.on_restart_key();
        }
        if cmd == Cmd::Rerun && self.front.engine == Engine::Starting {
            return Vec::new();
        }
        if let Some(effects) = self.run_on_top(cmd) {
            return effects;
        }
        if self.run_on_way(cmd) || self.run_on_tab_bar(cmd, None) {
            return Vec::new();
        }
        match cmd {
            Cmd::CommandPrompt => {
                let mut prompt = Prompt::new(Kind::Command, &self.typed_commands);
                prompt.story = self.story_to_comment();
                self.prompt = Some(prompt);
            }
            Cmd::Menu => self.open_all_actions(),
            Cmd::Show(ScreenId::Agents) => {
                let session = self.agent_of_open_story();
                self.show(ScreenId::Agents);
                self.go_to_session(session);
            }
            Cmd::Show(id) => self.show(id),
            Cmd::Sync => {
                self.say_when_it_syncs();
                return self.sync();
            }
            Cmd::Mute => return self.mute(),
            Cmd::OpenNews => self.open_last_news(),
            Cmd::NextNeed => self.go_to_next_need(),
            Cmd::Redraw => self.redraws += 1,
            Cmd::NewStory if self.help.is_none() => return self.write_story(),
            Cmd::Unsent => {
                self.help = None;
                let subject = self.subject();
                show_unsent(&mut around!(self), subject);
            }
            Cmd::Why => self.open_why(),
            Cmd::Sprints if self.help.is_none() => {
                let subject = self.subject();
                super::sprints::open(&mut around!(self), subject);
            }
            Cmd::Sprint(cmd) => {
                self.help = None;
                let subject = self.subject();
                return self.sprints.run(cmd, &mut around!(self), subject);
            }
            Cmd::Report(cmd) => return self.run_report(cmd),
            Cmd::Slides(cmd) => return self.run_slides(cmd),
            Cmd::Close => self.close(),
            Cmd::Quit => return self.ask_to_quit(),
            Cmd::Settings => return self.open_settings(),
            Cmd::Connect => return self.ask_to_leave(Leaving::ForSetup),
            Cmd::Pane(cmd) if self.help.is_none() => return self.run_on_panes(cmd, None),
            Cmd::Shutdown => return self.shut_down(false),
            Cmd::Improve => return self.ask_what_to_improve(),
            Cmd::Shell if self.is_for_work(cmd) => return self.open_shell_for_work(),
            Cmd::Shell => return self.open_shell(),
            Cmd::LeaveTyping => {
                if let Some(pane) = self.panes.open_mut() {
                    pane.leave_typing();
                }
                self.panes.follow_typing();
            }
            // Their forms take the keys, so there has to be something to look at.
            Cmd::Link
            | Cmd::Merge
            | Cmd::OpenPr
            | Cmd::StartRun
            | Cmd::Ready(_)
            | Cmd::Hints
            | Cmd::ProposeSplit
            | Cmd::ChangeSplit
            | Cmd::PrepareAnswers
                if self.shows_no_item() =>
            {
                self.front.messages.inform(CLOSE_FIRST);
            }
            Cmd::Help => self.open_or_close_help(),
            Cmd::Back if self.help.is_some() => self.help = None,
            _ => match &mut self.help {
                Some(help) => help.on_cmd(cmd),
                None if cmd == Cmd::Filter => {
                    if let Some(detail) = &mut self.detail {
                        detail.begin_search();
                    }
                    self.prompt = Some(Prompt::new(Kind::Filter, &self.typed_filters));
                }
                None => return self.run_on_screen(cmd),
            },
        }
        Vec::new()
    }

    fn open_or_close_help(&mut self) {
        self.help = match self.help {
            Some(_) => None,
            None => {
                let here = self.possible_here();
                let board = self.board();
                Some(Help::new(&self.keymap, board, self.service(), here))
            }
        }
    }

    /// What the board has. Until it is there, sprints are likely.
    pub(super) fn board(&self) -> BoardKind {
        let snapshot = self.snapshot.as_ref();
        snapshot.map(|s| s.board).unwrap_or_default()
    }

    /// What the cursor is on, if the user can say that it's settled.
    pub(super) fn doubt(&self) -> Option<Doubt> {
        let page = self
            .pages
            .get(self.open)
            .filter(|_| self.detail.is_none() && !self.is_covered() && self.panes.open().is_none());
        page?.screen.doubt(self.snapshot.as_ref()?)
    }

    pub(super) fn show(&mut self, id: ScreenId) {
        let Some(index) = self.pages.iter().position(|page| page.id == id) else {
            return;
        };
        self.uncover();
        let (was_shown, is_shown) = (self.panes.is_shown, id == ScreenId::Agents);
        if was_shown && is_shown {
            // Who asks for the list again wants to see it.
            return self.show_in_pane(LIST);
        }
        self.leave_for(index);
        self.enter_screen(index);
    }

    /// The panes keep their stories.
    pub(super) fn leave_screen(&mut self) {
        if self.panes.is_shown {
            self.follow_story();
            self.put_story_away();
            self.end_drag();
            self.panes.end_together(&mut self.front.messages);
        }
    }

    pub(super) fn enter_screen(&mut self, index: usize) {
        self.leave_stories();
        self.open = index;
        self.settle_told();
        let page = self.pages.get(index);
        self.panes.is_shown = page.is_some_and(|page| page.id == ScreenId::Agents);
        self.take_story_out();
        self.panes.settle();
        self.panes.follow_typing();
    }

    pub(super) fn quit(&mut self) -> Vec<Effect> {
        self.leave(Leaving::ForGood)
    }

    /// What is not kept yet, and the end.
    pub(super) fn leave(&mut self, leaving: Leaving) -> Vec<Effect> {
        self.end_drag();
        let panes = self.keep_panes().into_iter();
        panes
            .chain(self.tell_seen())
            .chain([leaving.effect()])
            .collect()
    }

    /// Whether the command writes something on the story.
    fn is_for_post(&self, cmd: Cmd) -> bool {
        match cmd {
            // Below what was said about a pull request, a comment is for that one, and on its
            // lines for those.
            Cmd::Comment => !self.is_in_talk() && !self.is_in_code(),
            // On a criterion, it is about its check.
            Cmd::EditComment => self.may_set_check().is_none(),
            Cmd::Answer | Cmd::LogTime => true,
            _ => false,
        }
    }

    fn run_on_screen(&mut self, cmd: Cmd) -> Vec<Effect> {
        if self.fell_back.get() {
            return Vec::new();
        }
        if self.run_around(cmd) {
            return Vec::new();
        }
        if let Some(effects) = self.run_on_session(cmd) {
            return effects;
        }
        let effects = self.run_on_works(cmd).or_else(|| self.run_on_list(cmd));
        if let Some(effects) = effects.or_else(|| self.run_on_told(cmd)) {
            return effects;
        }
        if self.is_for_post(cmd) {
            return self.write_post(cmd);
        }
        if cmd == Cmd::StartAgent {
            let given = self.give_comment();
            return given.unwrap_or_else(|| {
                let story = self.story_to_comment();
                self.agent_part().begin(story)
            });
        }
        if let Some(effects) = self.run_with_ai(cmd) {
            return effects;
        }
        let unsent = self.unsent_at_cursor().filter(|_| cmd == Cmd::Open);
        if let Some(id) = unsent {
            return self.posts.open_unsent(id, &mut around!(self));
        }
        if cmd == Cmd::Open && self.has_link_at_cursor() {
            return self.open_links();
        }
        if cmd == Cmd::Reload && self.has_failed_look() {
            return self.look_again();
        }
        if let Some(doubt) = self.doubt().filter(|_| cmd == Cmd::Approve) {
            self.front.dialogs.push_front(Question::seen(doubt).into());
            return Vec::new();
        }
        if let Some(effects) = self.run_on_github(cmd) {
            return effects;
        }
        if self.choose_way(cmd) {
            return Vec::new();
        }
        let (Some(snapshot), Some(page)) = (&self.snapshot, self.pages.get_mut(self.open)) else {
            return Vec::new();
        };
        if cmd == Cmd::Undo {
            return self.undo_latest();
        }
        if cmd == Cmd::Edit {
            return self.edit_at_cursor();
        }
        let (effects, notice) = match &mut self.detail {
            Some(detail) if cmd == Cmd::Back => {
                if !detail.end_search() {
                    self.go_back();
                }
                return Vec::new();
            }
            Some(_) if cmd == Cmd::Browser => return self.open_page(),
            Some(_) if cmd == Cmd::Reload => {
                self.read_again();
                return Vec::new();
            }
            Some(detail) => (detail.on_cmd(cmd, snapshot), detail.take_notice()),
            None => {
                let item = page.screen.current(snapshot).filter(|_| cmd == Cmd::Open);
                if let Some(ItemRef::Story(key)) = &item
                    && let Some(key) = off_the_board(key)
                {
                    return self.story_part().edit_story(&key);
                }
                if let Some(story) = item.as_ref().and_then(|item| unsaved_in(item, snapshot)) {
                    let story = story.clone();
                    let subject = self.subject();
                    return self.story_part().open_unsaved(&story, subject);
                }
                if let Some(item) = item {
                    match Detail::open(&item, snapshot) {
                        Ok(detail) => self.detail = Some(detail),
                        Err(gone) => match not_here_yet(&item, snapshot) {
                            Some(text) => self.front.ask_to_wait(&text),
                            None => self.front.messages.inform(&gone),
                        },
                    }
                    return Vec::new();
                }
                (page.screen.on_cmd(cmd, snapshot), page.screen.take_notice())
            }
        };
        if let Some(notice) = notice {
            let offer = self.offer_in(&notice);
            let text = self.with_keys(notice);
            self.front.messages.inform_with(&text, offer);
        }
        self.dispatch(effects)
    }

    /// `None` if the command is about nothing that only one list has.
    fn run_on_list(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let effects = self.run_on_noticed(cmd);
        let effects = effects.or_else(|| self.run_on_put_aside(cmd));
        let effects = effects.or_else(|| self.run_on_repos(cmd));
        effects.or_else(|| self.run_on_rules(cmd))
    }

    /// What an AI says about a story or a pull request, or has said. `None` if the command is for
    /// something else.
    fn run_with_ai(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        match cmd {
            Cmd::Ready(cmd) => Some(self.run_ready(cmd)),
            Cmd::Hints => Some(self.run_advice(Advice::Hints)),
            Cmd::ProposeSplit => Some(self.propose_split()),
            Cmd::ChangeSplit => Some(self.change_split()),
            Cmd::PrepareAnswers => Some(self.run_answers()),
            _ => self.turn_hint(cmd).or_else(|| self.turn_answer(cmd)),
        }
    }

    /// For the way to another pane or back to a screen, and for a pane whose story isn't there yet.
    /// `false` if the command is for something else.
    fn run_around(&mut self, cmd: Cmd) -> bool {
        if self.panes.is_shown
            && let Some(to) = direction(cmd)
        {
            self.go_to_pane(to);
            return true;
        }
        if cmd == Cmd::Back && self.detail.is_none() {
            // Nothing closes here that could end the round through what needs the user.
            self.way.seen_needs.clear();
        }
        if cmd == Cmd::Back && self.leads_to_screen() {
            self.go_back_to_screen();
            return true;
        }
        let awaits = self.panes.awaits_story();
        if awaits && cmd == Cmd::Back {
            self.await_no_story();
        }
        awaits
    }

    /// Shows the list where a story from the last time should come.
    pub(super) fn await_no_story(&mut self) {
        let focused = self.panes.focused();
        self.panes.awaited.remove(&focused);
        self.follow_story();
    }

    /// Fills in the key of an action that a notice names as `{action}`, because
    /// screens do not know the keys of the user. Without a key, it names the menu.
    pub(super) fn with_keys(&self, notice: String) -> String {
        let Some((name, cmd)) = self.named_in(&notice) else {
            return notice;
        };
        notice.replace(&name, &self.way_to(cmd))
    }

    /// The same for a reason in a form, where nobody can open the menu. If the user has no
    /// key for the action, only what stands before it is left.
    pub(super) fn reason_with_keys(&self, why: &str) -> String {
        let Some((name, cmd)) = self.named_in(why) else {
            return why.into();
        };
        let reason = || why.split(" Press ").next().unwrap_or(why).into();
        let keys = self.keys_for(cmd);
        keys.map_or_else(reason, |keys| why.replace(&name, &keys))
    }

    /// The action that a text names, and how it is written there.
    fn named_in(&self, text: &str) -> Option<(String, Cmd)> {
        let mut bindings = self.keymap.bindings().iter();
        bindings.find_map(|binding| {
            let name = format!("{{{}}}", binding.action.name);
            text.contains(&name).then_some((name, binding.action.cmd))
        })
    }

    /// What runs the command, for a sentence: its key, or its name in the menu, or else
    /// the command to type, as for the menu itself.
    pub(super) fn way_to(&self, cmd: Cmd) -> String {
        let in_menu = || Some(format!("\"{}\" in the menu", self.name_in_menu(cmd)?));
        let way = self.keys_for(cmd).or_else(in_menu);
        way.or_else(|| self.keys_or_command(cmd))
            .unwrap_or_default()
    }

    pub(super) fn inform_with_keys(&mut self, notice: &str) {
        self.inform_with_keys_and(notice, None);
    }

    pub(super) fn inform_with_keys_and(&mut self, notice: &str, offer: Option<Target>) {
        let text = self.with_keys(notice.into());
        self.front.messages.inform_with(&text, offer);
    }

    /// What a notice tells the user to use: the action that it names as
    /// `{action}`, or a command that opens something.
    pub(super) fn offer_in(&self, notice: &str) -> Option<Target> {
        let mut words = notice.split_whitespace();
        let screen = words.find_map(|word| {
            let name = word.strip_prefix(':')?.trim_end_matches('.');
            let cmd = command::parse(name).ok()?;
            matches!(cmd, Cmd::Show(_) | Cmd::Settings | Cmd::Shell).then_some(cmd)
        });
        let action = self.named_in(notice).map(|(_, cmd)| cmd);
        action.or(screen).map(Target::Cmd)
    }
}

pub(super) fn direction(cmd: Cmd) -> Option<Direction> {
    match cmd {
        Cmd::PaneLeft => Some(Direction::Left),
        Cmd::PaneDown => Some(Direction::Down),
        Cmd::PaneUp => Some(Direction::Up),
        Cmd::PaneRight => Some(Direction::Right),
        _ => None,
    }
}

/// The story behind an item that isn't in Jira yet.
fn unsaved_in<'a>(item: &ItemRef, s: &'a Snapshot) -> Option<&'a Unsaved> {
    match item {
        ItemRef::Story(key) => behind(key, s),
        _ => None,
    }
}
