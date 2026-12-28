//! What the user has decided about the slides.

use std::mem;

use super::{DemoMaterial, Slide, suggest};
use crate::domain::StoryKey;
use crate::domain::report::{ReportOf, StoryLine};

/// Which stories get a slide, in which order, and with which texts. It only knows them, so
/// that newer facts can come from [`DemoMaterial`] at any time.
#[derive(Debug, Default)]
pub struct SlideChoice {
    /// The sprint or the days that `chosen` is from.
    of: Option<ReportOf>,
    /// Also those that aren't finished any more: they can be again before the demo.
    chosen: Vec<StoryLine>,
    /// Whether the user has chosen anything. Else the newest suggestion counts.
    is_own: bool,
    /// What the user has chosen for other sprints and days.
    others: Vec<(ReportOf, Vec<StoryLine>)>,
    /// With texts of the user, also those of stories without a slide.
    changed: Vec<Slide>,
    /// As they are in a file.
    saved: Vec<Slide>,
}

impl SlideChoice {
    /// The slides are about something else now. The texts are for a story, so they stay, and
    /// what the user has chosen is there again on the way back.
    pub fn turn_to(&mut self, of: &ReportOf) {
        if self.of.as_ref() == Some(of) {
            return;
        }
        let chosen = mem::take(&mut self.chosen);
        if let Some(before) = self.of.replace(of.clone()).filter(|_| self.is_own) {
            self.others.push((before, chosen));
        }
        let kept = self.others.iter().position(|(other, _)| other == of);
        let kept = kept.map(|place| self.others.remove(place).1);
        self.is_own = kept.is_some();
        self.chosen = kept.unwrap_or_default();
    }

    /// The usual days go on with each day, and what the user has chosen for them stays.
    pub fn go_on(&mut self, before: &ReportOf, now: &ReportOf) {
        let others = self.others.iter_mut().map(|(of, _)| of);
        let all = others.chain(&mut self.of);
        all.filter(|of| *of == before)
            .for_each(|of| *of = now.clone());
    }

    /// Whether the user has chosen anything for this.
    pub fn is_own_for(&self, of: &ReportOf) -> bool {
        let is_now = self.is_own && self.of.as_ref() == Some(of);
        is_now || self.others.iter().any(|(other, _)| other == of)
    }

    /// There is newer material.
    pub fn follow(&mut self, material: &DemoMaterial) {
        if self.is_own {
            return;
        }
        let picks = suggest(material).picks.into_iter();
        let lines = picks.filter_map(|pick| {
            let mut stories = material.stories.iter();
            let candidate = stories.find(|candidate| candidate.story.key == pick.key)?;
            Some(candidate.story.clone())
        });
        self.chosen = lines.collect();
    }

    fn place(&self, key: &StoryKey) -> Option<usize> {
        self.chosen.iter().position(|line| line.key == *key)
    }

    pub fn has(&self, key: &StoryKey) -> bool {
        self.place(key).is_some()
    }

    /// Gives the story a slide at the end, or takes its slide away. Its text stays.
    pub fn toggle(&mut self, story: &StoryLine) {
        self.is_own = true;
        match self.place(&story.key) {
            Some(place) => {
                self.chosen.remove(place);
            }
            None => self.chosen.push(story.clone()),
        }
    }

    /// Whether the slide could go there.
    pub fn move_by(&mut self, key: &StoryKey, steps: isize) -> bool {
        let Some(from) = self.place(key) else {
            return false;
        };
        let to = from.checked_add_signed(steps);
        let Some(to) = to.filter(|to| *to < self.chosen.len()) else {
            return false;
        };
        self.is_own = true;
        let line = self.chosen.remove(from);
        self.chosen.insert(to, line);
        true
    }

    /// Whether the first of these two has its slide before the other one.
    pub fn is_before(&self, first: &StoryKey, other: &StoryKey) -> bool {
        self.place(first) < self.place(other)
    }

    /// All that were chosen. [`deck`](super::deck) takes out what isn't finished any more.
    pub fn slides(&self, material: &DemoMaterial) -> Vec<Slide> {
        let slides = self.chosen.iter();
        slides.map(|story| self.slide(story, material)).collect()
    }

    /// The slide that the story has or would have.
    pub fn slide(&self, story: &StoryLine, material: &DemoMaterial) -> Slide {
        let mut changed = self.changed.iter();
        if let Some(slide) = changed.find(|slide| slide.story.key == story.key) {
            return slide.clone();
        }
        usual(story, material)
    }

    /// The user has written this. It also decides that the suggestion is the right one.
    pub fn edit(&mut self, slide: Slide, material: &DemoMaterial) {
        self.is_own = true;
        self.changed.retain(|old| old.story.key != slide.story.key);
        if !slide.has_same_text(&usual(&slide.story, material)) {
            self.changed.push(slide);
        }
    }

    pub fn is_changed(&self, key: &StoryKey) -> bool {
        self.changed.iter().any(|slide| slide.story.key == *key)
    }

    /// The keys of those whose text is only here.
    pub fn unsaved(&self) -> Vec<&str> {
        let is_saved = |slide: &Slide| {
            let mut saved = self.saved.iter();
            saved.any(|file| file.story.key == slide.story.key && file.has_same_text(slide))
        };
        let unsaved = self.changed.iter().filter(|slide| !is_saved(slide));
        unsaved.map(|slide| slide.story.key.0.as_str()).collect()
    }

    /// A file has these slides.
    pub fn saved(&mut self, slides: &[Slide]) {
        for slide in slides {
            self.saved.retain(|old| old.story.key != slide.story.key);
            self.saved.push(slide.clone());
        }
    }
}

/// Without any text of the user.
fn usual(story: &StoryLine, material: &DemoMaterial) -> Slide {
    let mut stories = material.stories.iter();
    let candidate = stories.find(|candidate| candidate.story.key == story.key);
    candidate.map_or_else(|| Slide::bare(story), Slide::of)
}
