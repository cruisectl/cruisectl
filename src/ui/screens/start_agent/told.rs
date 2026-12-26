//! What the user writes for the agent, once for each way to work.

use crate::ui::screens::post::Area;

/// One in a terminal begins with instructions of ours that the user can change. One that works
/// by itself has others, so its text begins empty.
///
/// What the user has written for one of them comes along to the other, unless they have
/// written there too.
#[derive(Clone, Debug)]
pub(in crate::ui) struct Told {
    instructions: String,
    live: Field,
    alone: Field,
}

#[derive(Clone, Debug)]
struct Field {
    area: Area,
    /// The text as the user has found it.
    found: String,
}

impl Field {
    fn new(text: String) -> Self {
        Self {
            area: Area::new(text.clone()),
            found: text,
        }
    }

    fn text(&self) -> &str {
        self.area.text()
    }
}

impl Told {
    pub fn new(instructions: String) -> Self {
        Self {
            live: Field::new(instructions.clone()),
            alone: Field::new(String::new()),
            instructions,
        }
    }

    pub fn area(&self, is_alone: bool) -> &Area {
        &self.field(is_alone).area
    }

    pub fn area_mut(&mut self, is_alone: bool) -> &mut Area {
        &mut self.field_mut(is_alone).area
    }

    fn field(&self, is_alone: bool) -> &Field {
        if is_alone { &self.alone } else { &self.live }
    }

    fn field_mut(&mut self, is_alone: bool) -> &mut Field {
        if is_alone {
            &mut self.alone
        } else {
            &mut self.live
        }
    }

    /// The agent works this way from now on.
    pub fn go_to(&mut self, is_alone: bool) {
        let own = self.own(!is_alone, self.field(!is_alone).text());
        let now = self.field(is_alone);
        if now.text() != now.found {
            return;
        }
        let text = match (is_alone, own.is_empty()) {
            (true, _) => own,
            (false, true) => self.instructions.clone(),
            (false, false) => format!("{}\n\n{own}", self.instructions),
        };
        if text != now.text() {
            *self.field_mut(is_alone) = Field::new(text);
        }
    }

    /// The part of a text that isn't ours.
    fn own(&self, is_alone: bool, text: &str) -> String {
        if is_alone {
            return text.trim().into();
        }
        let ours = || self.instructions.lines().filter(|line| !line.is_empty());
        let own = text.lines().map(|line| {
            let rest = ours().find_map(|ours| line.strip_prefix(ours));
            // An empty line of the user stays one.
            rest.map_or(Some(line), |rest| {
                Some(rest.trim_start()).filter(|rest| !rest.is_empty())
            })
        });
        own.flatten().collect::<Vec<_>>().join("\n").trim().into()
    }

    /// Whether the user has written something that isn't used yet.
    pub fn has_own(&self) -> bool {
        self.live.text() != self.instructions || !self.alone.text().trim().is_empty()
    }

    /// An agent that works this way has got the text. What the user has written only for the
    /// other one stays.
    pub fn forget(&mut self, is_alone: bool, sent: &str) {
        let own = self.own(is_alone, sent);
        let other = self.own(!is_alone, self.field(!is_alone).text());
        let only_came_along = self.field(!is_alone).text() == self.field(!is_alone).found;
        let is_in_it = !other.is_empty() && own.contains(&other);
        let new = Self::new(self.instructions.clone());
        if self.field(is_alone).text().trim() == sent.trim() {
            *self.field_mut(is_alone) = new.field(is_alone).clone();
        }
        if only_came_along || is_in_it {
            *self.field_mut(!is_alone) = new.field(!is_alone).clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OURS: &str = "Work on it.\n\n- Don't push.";

    fn told() -> Told {
        Told::new(OURS.into())
    }

    fn write(told: &mut Told, is_alone: bool, text: &str) {
        *told.area_mut(is_alone) = Area::new(text.into());
    }

    fn text(told: &Told, is_alone: bool) -> &str {
        told.area(is_alone).text()
    }

    #[test]
    fn only_what_the_user_wrote_comes_along() {
        for (live, own) in [
            (OURS.to_owned(), ""),
            // They have only taken something out.
            ("Work on it.".into(), ""),
            (
                format!("{OURS}\n\nOnly Visa.\n\nNo form."),
                "Only Visa.\n\nNo form.",
            ),
            (format!("{OURS} Never."), "Never."),
            ("Only read it.".into(), "Only read it."),
        ] {
            let mut told = told();
            write(&mut told, false, &live);
            told.go_to(true);
            assert_eq!(text(&told, true), own, "{live:?}");
            told.go_to(false);
            assert_eq!(text(&told, false), live, "it stays as they wrote it");
        }
    }

    #[test]
    fn later_words_come_along_too_until_the_user_writes_there() {
        let mut told = told();
        write(&mut told, true, "One");
        told.go_to(false);
        assert_eq!(text(&told, false), format!("{OURS}\n\nOne"));
        told.go_to(true);
        write(&mut told, true, "Two");
        told.go_to(false);
        assert_eq!(text(&told, false), format!("{OURS}\n\nTwo"));
        told.go_to(true);
        write(&mut told, true, "");
        told.go_to(false);
        assert_eq!(text(&told, false), OURS);

        write(&mut told, false, "Three");
        told.go_to(true);
        // Nothing is there that could get lost.
        assert_eq!(text(&told, true), "Three");
        write(&mut told, true, "");
        told.go_to(false);
        told.go_to(true);
        assert_eq!(text(&told, true), "", "they have emptied it");
    }

    #[test]
    fn only_used_words_are_forgotten() {
        let mut both = told();
        write(&mut both, true, "One");
        both.go_to(false);
        assert!(both.has_own());
        let mut other = both.clone();
        both.forget(true, "One");
        assert!(!both.has_own());
        other.forget(false, &format!("{OURS}\n\nOne"));
        assert!(!other.has_own());

        // Without own words for this agent, those for the other one are still unused.
        let mut told = told();
        write(&mut told, false, "Only read it.");
        told.forget(true, "");
        assert_eq!(text(&told, false), "Only read it.");
        // The same if they have only taken something out.
        let mut shorter = Told::new(OURS.into());
        write(&mut shorter, false, "Work on it.");
        shorter.forget(true, "");
        assert_eq!(text(&shorter, false), "Work on it.");
        // They went on writing after the form was sent.
        told.forget(false, "Only read");
        assert_eq!(text(&told, false), "Only read it.");
    }

    /// An older version of them would only be in the way.
    #[test]
    fn what_is_in_the_used_words_is_forgotten_too() {
        for is_alone in [true, false] {
            let mut told = told();
            write(&mut told, !is_alone, "One");
            told.go_to(is_alone);
            let sent = format!("{} and two", text(&told, is_alone));
            write(&mut told, is_alone, &sent);
            told.forget(is_alone, &sent);
            assert!(!told.has_own(), "{is_alone}: {told:?}");
        }
        // They have taken their words out for this agent alone.
        let mut told = told();
        write(&mut told, false, "Only read it.");
        told.go_to(true);
        write(&mut told, true, "");
        told.forget(true, "");
        assert_eq!(text(&told, false), "Only read it.");
    }
}
