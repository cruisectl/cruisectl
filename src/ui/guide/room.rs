//! Which parts of the guide a window has room for.

/// A long list or message gives way to the rest, down to this many rows.
const ENOUGH: usize = 8;
/// With less nobody can see where the cursor goes, or read what is wrong.
const LEAST: usize = 3;

/// The rows for each part, from the top to the bottom. Between some of them one stays
/// empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct GuideRooms {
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

impl GuideRooms {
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
        let rooms = self.shrunk(height);
        if rooms.steps <= 1 || rooms.steps == self.steps {
            return rooms;
        }
        // The steps have all their rows or one, and what that frees is for the rest.
        Self { steps: 1, ..self }.shrunk(height)
    }

    fn shrunk(self, height: usize) -> Self {
        let mut rooms = self;
        for (part, least) in [
            (GuidePart::Answers, ENOUGH),
            (GuidePart::Said, ENOUGH),
            (GuidePart::Gaps, 0),
            (GuidePart::Saved, 0),
            (GuidePart::Steps, 1),
            (GuidePart::Line, 0),
            (GuidePart::Meaning, 0),
            (GuidePart::Said, LEAST),
            (GuidePart::Answers, LEAST),
            (GuidePart::Ways, 0),
            (GuidePart::Steps, 0),
            (GuidePart::Said, 0),
            (GuidePart::Head, 0),
            (GuidePart::Answers, 1),
            (GuidePart::Question, 1),
            (GuidePart::Hints, 0),
            (GuidePart::Question, 0),
        ] {
            let over = rooms.sum().saturating_sub(height);
            let rows = rooms.part(part);
            *rows = rows.saturating_sub(over).max(least.min(*rows));
        }
        rooms
    }

    fn part(&mut self, part: GuidePart) -> &mut usize {
        match part {
            GuidePart::Head => &mut self.head,
            GuidePart::Line => &mut self.line,
            GuidePart::Steps => &mut self.steps,
            GuidePart::Said => &mut self.said,
            GuidePart::Question => &mut self.question,
            GuidePart::Meaning => &mut self.meaning,
            GuidePart::Answers => &mut self.answers,
            GuidePart::Ways => &mut self.ways,
            GuidePart::Saved => &mut self.saved,
            GuidePart::Hints => &mut self.hints,
            GuidePart::Gaps => &mut self.gaps,
        }
    }
}

#[derive(Clone, Copy)]
enum GuidePart {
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
