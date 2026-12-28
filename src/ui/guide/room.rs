//! Which parts of the guide a window has room for.

/// A long list or message gives way to the rest, down to this many rows.
const ENOUGH: usize = 8;
/// With less nobody can see where the cursor goes, or read what is wrong.
const LEAST: usize = 3;

/// The rows for each part, from the top to the bottom. Between some of them one stays
/// empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Rooms {
    pub head: usize,
    /// The line below the head.
    pub line: usize,
    pub steps: usize,
    pub said: usize,
    pub question: usize,
    pub meaning: usize,
    pub answers: usize,
    pub ways: usize,
    /// That everything so far is saved.
    pub saved: usize,
    pub hints: usize,
    /// How many of the parts that could have an empty row behind them do.
    pub gaps: usize,
}

impl Rooms {
    fn sum(&self) -> usize {
        self.head
            + self.line
            + self.steps
            + self.said
            + self.question
            + self.meaning
            + self.answers
            + self.ways
            + self.saved
            + self.hints
            + self.gaps
    }

    /// Starts with what everything needs, and leaves out what matters least until the rest
    /// fits. The question and the answer under the cursor go last.
    pub fn fitted(self, height: usize) -> Self {
        let mut rooms = self;
        for (part, least) in [
            (Part::Answers, ENOUGH),
            (Part::Said, ENOUGH),
            (Part::Gaps, 0),
            (Part::Saved, 0),
            (Part::Steps, 1),
            (Part::Line, 0),
            (Part::Meaning, 0),
            (Part::Said, LEAST),
            (Part::Answers, LEAST),
            (Part::Ways, 0),
            (Part::Steps, 0),
            (Part::Said, 0),
            (Part::Head, 0),
            (Part::Answers, 1),
            (Part::Question, 1),
            (Part::Hints, 0),
            (Part::Question, 0),
        ] {
            let over = rooms.sum().saturating_sub(height);
            let rows = rooms.part(part);
            *rows = rows.saturating_sub(over).max(least.min(*rows));
        }
        rooms
    }

    fn part(&mut self, part: Part) -> &mut usize {
        match part {
            Part::Head => &mut self.head,
            Part::Line => &mut self.line,
            Part::Steps => &mut self.steps,
            Part::Said => &mut self.said,
            Part::Question => &mut self.question,
            Part::Meaning => &mut self.meaning,
            Part::Answers => &mut self.answers,
            Part::Ways => &mut self.ways,
            Part::Saved => &mut self.saved,
            Part::Hints => &mut self.hints,
            Part::Gaps => &mut self.gaps,
        }
    }
}

#[derive(Clone, Copy)]
enum Part {
    Head,
    Line,
    Steps,
    Said,
    Question,
    Meaning,
    Answers,
    Ways,
    Saved,
    Hints,
    Gaps,
}
