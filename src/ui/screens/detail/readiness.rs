//! Whether a story can be started, who says so, and what is still open.

use crate::ui::signs;
use ratatui::style::Style;
use ratatui::text::Span;

use super::doc::Doc;
use crate::domain::{Holds, Readiness, ReadyBy, Story, StoryMark};
use crate::ui::text::clean;
use crate::ui::theme::{Theme, Tone};

/// The story is read whenever it is open.
const SOON: &str = "Once the whole story is read, you see whether that still counts.";

/// The row in the overview, without a sign if nobody has checked it.
pub fn row(story: &Story) -> Option<((&'static str, Tone), String)> {
    let says = |mark: &StoryMark| format!(" ({})", who(&mark.by));
    let by = story.mark.as_deref().map(says).unwrap_or_default();
    let look = (signs::LOOK, Tone::Ask);
    Some(match (&story.readiness, story.mark.as_deref()) {
        (Readiness::Ready, _) => ((signs::DONE, Tone::Good), format!("Ready{by}")),
        (Readiness::Unclear(why), _) => (look, format!("Unclear{by}: {why}")),
        (Readiness::TooBig(why), _) => (look, format!("Too big{by}: {why}")),
        (Readiness::Unknown, Some(mark)) => ((signs::UNSURE, Tone::Ask), doubt(mark)),
        (Readiness::Unknown, None) => return None,
    })
}

fn who(by: &ReadyBy) -> String {
    match by {
        ReadyBy::Rules => "by the rules of cruisectl".into(),
        ReadyBy::Agent(name) => format!("says {}", clean(name)),
        ReadyBy::Me => "you said so".into(),
    }
}

/// Why the answer doesn't count at the moment, and what to do.
fn doubt(mark: &StoryMark) -> String {
    let is_mine = mark.by == ReadyBy::Me;
    match mark.holds {
        Holds::Yes | Holds::Changed if is_mine => "You called it ready, but its text has \
             changed since. Say :ready yes again, or check it with :ready."
            .into(),
        Holds::Yes | Holds::Changed => {
            "Changed since the last check. Check it again with :ready.".into()
        }
        Holds::Touched if is_mine => {
            format!("You called it ready, and something has changed since. {SOON}")
        }
        Holds::Touched => format!("Something has changed since the last check. {SOON}"),
        Holds::Unsure => format!("Something may have changed since the last check. {SOON}"),
    }
}

/// The start of the tab Story, if there is something to clear up.
pub fn draw(doc: &mut Doc, story: &Story, theme: Theme) {
    let mark = story.mark.as_deref();
    let old = mark.filter(|_| story.readiness == Readiness::Unknown);
    let style = theme.warning().bold();
    doc.part("readiness");
    if let Some(old) = old {
        doc.wrapped(
            Span::raw(""),
            &format!("{} {}", signs::UNSURE, doubt(old)),
            style,
        );
        doc.gap();
    }
    let answer = old.map_or(&story.readiness, |old| &old.answer.readiness);
    let by = mark.map(|mark| doc.dim(format!("  {}", who(&mark.by))));
    let (heading, why) = match answer {
        Readiness::Unclear(why) => ("Unclear", why),
        Readiness::TooBig(why) => ("Too big", why),
        Readiness::Ready if old.is_none() && by.is_some() => {
            let sign = Span::styled(format!("{} ", signs::DONE), theme.good());
            let ready = [sign, Span::raw("Ready")].into_iter();
            doc.line(ready.chain(by).collect());
            doc.gap();
            return;
        }
        Readiness::Unknown | Readiness::Ready => return,
    };
    let heading = match old {
        Some(_) => doc.dim(format!("Before: {}", heading.to_lowercase())),
        None => Span::styled(format!("{} {heading}", signs::LOOK), style),
    };
    doc.line([heading].into_iter().chain(by).collect());
    doc.prose(0, why);
    let questions = mark.map_or(&[][..], |mark| &mark.answer.questions);
    if !questions.is_empty() {
        doc.gap();
        let is_asked = mark.is_some_and(|mark| mark.is_asked);
        let asked = match (is_asked, &story.on_github) {
            (false, _) => "",
            (true, None) => "asked in Jira",
            (true, Some(_)) => "asked on GitHub",
        };
        doc.heading("Open questions", asked);
    }
    for (number, question) in (1..).zip(questions) {
        let number = doc.dim(format!("{number}  "));
        doc.wrapped(number, question, Style::new());
    }
    doc.gap();
}
