//! Gives a comment of a person to the agent that has made the pull request.

use super::dialogs::Dialog;
use super::questions::{Answer, Question};
use super::{App, Effect};
use crate::domain::Person;
use crate::domain::work::{Hold, Phase, Picked, UserWish, WorkRequest, WorkView};
use crate::ui::forms::answer;
use crate::ui::screens::looks;
use crate::ui::text::clean;

const WHAT_HAPPENS: &str = "The agent changes the code if it agrees, and that goes into the pull \
    request. Otherwise it asks you. Nobody gets an answer on GitHub.";
const IS_CUT: &str = "The agent gets only what is here. The comment goes on.";
const LATER: &str = "It gets it once the step that runs now is done.";
const GOES_ON: &str = "It is paused, and goes on with this.";
const ANSWERS: &str = "This also answers what the agent asks:";

/// What the user would give, and to whom.
struct ToGive<'a> {
    work: &'a WorkView,
    author: Person,
    /// Exactly as the agent gets it.
    comment: Picked,
}

impl App {
    /// `None` if the cursor isn't on a comment that an agent can get.
    fn comment_to_give(&self) -> Option<ToGive<'_>> {
        let snapshot = self.snapshot.as_ref()?;
        let (pr, said) = self.detail.as_ref()?.comment_to_give(snapshot)?;
        let mut works = snapshot.works.iter().flatten();
        let work = works.find(|work| work.pr.as_ref() == Some(&pr) && work.takes_comments())?;
        let comment = Picked {
            remark: said.remark.id,
            text: said.remark.text,
            place: said.place,
            is_cut: said.remark.is_cut,
        };
        let comment = comment.tidy();
        let author = said.remark.author;
        let has_text = !comment.text.trim().is_empty();
        has_text.then_some(ToGive {
            work,
            author,
            comment,
        })
    }

    pub(super) fn can_give_comment(&self) -> bool {
        self.comment_to_give().is_some()
    }

    /// Asks before the agent gets the comment under the cursor. Returns `None` if none can.
    pub(super) fn give_comment(&mut self) -> Option<Vec<Effect>> {
        let ToGive {
            work,
            author,
            comment,
        } = self.comment_to_give()?;
        let lines = question(work, &author, &comment);
        let request = WorkRequest::Tell {
            work: work.id,
            seen: work.since,
            what: UserWish::Pick(comment),
        };
        let question = Question::new(lines, Answer::Tell(Box::new(request)));
        self.front.dialogs.push_front(Dialog::Question(question));
        Some(Vec::new())
    }
}

fn question(work: &WorkView, author: &Person, comment: &Picked) -> Vec<String> {
    let place = comment.place.as_ref().map(looks::place);
    let from = [Some(clean(&author.name)), place];
    let from = from.into_iter().flatten().collect::<Vec<_>>().join(", ");
    let mut lines = vec![
        "Give this comment to the agent?".into(),
        format!("From {from}:"),
    ];
    lines.extend(answer::marked(std::slice::from_ref(&comment.text)));
    lines.extend(comment.is_cut.then(|| IS_CUT.into()));
    lines.push(WHAT_HAPPENS.into());
    match &work.hold {
        Some(Hold::Paused) => lines.push(GOES_ON.into()),
        Some(_) => {
            lines.push(ANSWERS.into());
            lines.extend(answer::question(work));
        }
        None if matches!(work.phase, Phase::Doing(_)) => lines.push(LATER.into()),
        None => {}
    }
    lines
}
